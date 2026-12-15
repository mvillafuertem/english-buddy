//! The stdio RPC contract (shared/contracts/RPC.md): one request in, one
//! response out. Input is untrusted: size-limited, strictly typed, unknown
//! fields rejected (SECURITY_REQUIREMENTS: validated IPC).

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use eb_domain::{LanguageTag, ModeLayers, Timestamp, TransformMode};

use crate::challenge::{AssessmentPending, ExercisePending, Step, parse_kind};
use crate::engine::{CoreError, Engine};
use crate::render;
use crate::transform::{Completion, Origin, Pending, Prepared};

pub const MAX_REQUEST_BYTES: usize = 1024 * 1024;
pub const VERSION: u64 = 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    v: u64,
    #[serde(default)]
    id: Option<String>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug)]
pub struct RpcError {
    pub code: &'static str,
    pub message: String,
}

impl RpcError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        RpcError {
            code,
            message: message.into(),
        }
    }
}

impl From<CoreError> for RpcError {
    fn from(e: CoreError) -> Self {
        let code = match &e {
            CoreError::Storage(_) => "storage_error",
            CoreError::Provider(_) => "provider_error",
            CoreError::Invalid(_) | CoreError::NotFound(_) => "invalid_params",
        };
        RpcError::new(code, e.to_string())
    }
}

/// Handles one raw request. Always returns a JSON response string.
/// `open` is called only once the request is valid, so a malformed request
/// never touches the data directory.
pub fn handle(
    raw: &[u8],
    open: impl FnOnce() -> Result<Engine, CoreError>,
    now: Timestamp,
) -> String {
    let (id, result) = match parse_envelope(raw) {
        Err((id, e)) => (id, Err(e)),
        Ok(env) => {
            let id = env.id.clone();
            let result = match open() {
                Ok(mut engine) => dispatch(&mut engine, &env.method, env.params, now),
                Err(e) => Err(RpcError::from(e)),
            };
            (id, result)
        }
    };
    let body = match result {
        Ok(result) => json!({ "v": VERSION, "id": id, "result": result }),
        Err(e) => {
            json!({ "v": VERSION, "id": id, "error": { "code": e.code, "message": e.message } })
        }
    };
    body.to_string()
}

fn parse_envelope(raw: &[u8]) -> Result<Envelope, (Option<String>, RpcError)> {
    if raw.len() > MAX_REQUEST_BYTES {
        return Err((
            None,
            RpcError::new("invalid_request", "request larger than 1 MiB"),
        ));
    }
    let value: Value = serde_json::from_slice(raw).map_err(|e| {
        (
            None,
            RpcError::new("parse_error", format!("invalid JSON: {e}")),
        )
    })?;
    let id = value.get("id").and_then(Value::as_str).map(str::to_owned);
    let env: Envelope = serde_json::from_value(value)
        .map_err(|e| (id.clone(), RpcError::new("invalid_request", e.to_string())))?;
    if env.v != VERSION {
        return Err((
            id,
            RpcError::new(
                "unsupported_version",
                format!("version {} (supported: 1)", env.v),
            ),
        ));
    }
    if env.id.as_ref().is_some_and(|i| i.len() > 64) {
        return Err((
            None,
            RpcError::new("invalid_request", "id longer than 64 characters"),
        ));
    }
    Ok(env)
}

fn params<T: DeserializeOwned>(value: Value) -> Result<T, RpcError> {
    let value = if value.is_null() { json!({}) } else { value };
    serde_json::from_value(value).map_err(|e| RpcError::new("invalid_params", e.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FormatOnly {
    #[serde(default)]
    format: Option<String>,
}

fn wants_text(format: &Option<String>) -> Result<bool, RpcError> {
    match format.as_deref() {
        None | Some("json") => Ok(false),
        Some("text") => Ok(true),
        Some(other) => Err(RpcError::new(
            "invalid_params",
            format!("unknown format `{other}`"),
        )),
    }
}

/// Runs a model request with a provider the core holds itself, so text never
/// travels through the host when another provider is configured.
fn run_in_core(
    engine: &Engine,
    request: &eb_providers::ModelRequest,
) -> Result<Completion, RpcError> {
    let provider = engine.provider()?;
    Ok(match provider.complete(request) {
        Ok(text) => Completion::Answered { text },
        Err(e) => Completion::Failed {
            reason: e.to_string(),
        },
    })
}

fn dispatch(
    engine: &mut Engine,
    method: &str,
    raw: Value,
    now: Timestamp,
) -> Result<Value, RpcError> {
    match method {
        "status" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                #[serde(default)]
                layers: ModeLayers,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            if wants_text(&p.format)? {
                return Ok(json!({ "text": render::status(engine, &p.layers) }));
            }
            let profile = engine.profile();
            let (mode, source) = profile.effective_mode(&p.layers);
            Ok(json!({
                "version": env!("CARGO_PKG_VERSION"),
                "mode": mode,
                "mode_source": source,
                "provider": engine.provider_info(),
                "languages": profile.languages,
                "active_context": profile.active_context,
                "data_dir": engine.dir().display().to_string(),
                "store_text": profile.privacy.store_text,
                "telemetry": false,
            }))
        }
        "transform.prepare" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                text: String,
                #[serde(default)]
                origin: Option<String>,
                #[serde(default)]
                layers: ModeLayers,
            }
            let p: P = params(raw)?;
            let origin = match p.origin.as_deref() {
                None | Some("user") => Origin::User,
                Some("sdk") => Origin::Scripted,
                Some(other) => {
                    return Err(RpcError::new(
                        "invalid_params",
                        format!("unknown origin `{other}`"),
                    ));
                }
            };
            // Every answer names the mode in force, so an adapter can stay
            // silent while English Buddy is off (FR-011).
            let (mode, _) = engine.profile().effective_mode(&p.layers);
            // With a provider the core runs itself, the core does the whole
            // transformation here, so the host never sends the text anywhere
            // else and the outcome names the provider that really ran.
            if !engine.is_host_delegated() {
                let outcome = engine.transform_run_from(&p.text, origin, &p.layers, now)?;
                return Ok(json!({ "action": "done", "outcome": outcome, "mode": mode }));
            }
            Ok(
                match engine.transform_prepare_from(&p.text, origin, &p.layers, now)? {
                    Prepared::Skip(outcome) => {
                        json!({ "action": "skip", "outcome": outcome, "mode": mode })
                    }
                    Prepared::Complete { request, pending } => json!({
                        "action": "complete", "request": request, "pending": pending, "mode": mode
                    }),
                },
            )
        }
        "transform.finish" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                pending: Pending,
                completion: Value,
            }
            let p: P = params(raw)?;
            let completion = Completion::from_json(&p.completion)?;
            Ok(json!(engine.transform_finish(p.pending, completion, now)?))
        }
        "transform.run" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                text: String,
            }
            let p: P = params(raw)?;
            if engine.is_host_delegated() {
                return Err(RpcError::new(
                    "invalid_params",
                    "the provider is `host`: use transform.prepare and transform.finish",
                ));
            }
            Ok(json!(engine.transform_run(&p.text, now)?))
        }
        "last" => {
            let p: FormatOnly = params(raw)?;
            let last = engine.store().last_transform().map_err(CoreError::from)?;
            if wants_text(&p.format)? {
                return Ok(json!({ "text": render::outcome(last.as_ref()) }));
            }
            Ok(json!({ "outcome": last }))
        }
        "suggest.dictionary" => {
            let _: FormatOnly = params(raw)?;
            Ok(json!(engine.dictionary()?))
        }
        "progress.get" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                #[serde(default)]
                language: Option<LanguageTag>,
                #[serde(default)]
                layers: ModeLayers,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            let list = engine.progress(p.language.as_ref(), now)?;
            if wants_text(&p.format)? {
                return Ok(json!({ "text": render::progress(&list) }));
            }
            let (mode, _) = engine.profile().effective_mode(&p.layers);
            Ok(json!({ "languages": list, "mode": mode }))
        }
        "explain.recent" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                #[serde(default)]
                limit: Option<u32>,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            let items = engine.recent_concepts(p.limit.unwrap_or(8).min(50) as usize)?;
            if wants_text(&p.format)? {
                return Ok(json!({ "text": render::explain(&items) }));
            }
            Ok(json!({ "items": items }))
        }
        "capabilities" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                #[serde(default)]
                language: Option<LanguageTag>,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            let rows = engine.capabilities(p.language.as_ref());
            if wants_text(&p.format)? {
                return Ok(json!({ "text": format!(
                    "Provider: {}\n\n{}",
                    engine.provider_info().destination,
                    render::capabilities(&rows)
                ) }));
            }
            Ok(json!({ "provider": engine.provider_info(), "rows": rows }))
        }
        "profile.get" => {
            let _: FormatOnly = params(raw)?;
            Ok(json!(engine.profile()))
        }
        "mode.get" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                #[serde(default)]
                layers: ModeLayers,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            if wants_text(&p.format)? {
                return Ok(json!({ "text": render::mode(engine, &p.layers) }));
            }
            let profile = engine.profile();
            let (mode, source) = profile.effective_mode(&p.layers);
            let project = p
                .layers
                .project
                .as_ref()
                .and_then(|root| profile.project_modes.get(root));
            Ok(json!({
                "mode": mode,
                "source": source,
                "session": p.layers.session,
                "project": project,
                "user": p.layers.user,
                "profile": profile.mode,
            }))
        }
        "mode.set" => {
            // `scope` is `profile` (English Buddy's own setting, the default)
            // or `project`; `default` clears a project's mode (ADR-0003).
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                mode: String,
                #[serde(default)]
                scope: Option<String>,
                #[serde(default)]
                project: Option<String>,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            let chosen = match p.mode.as_str() {
                "default" => None,
                other => Some(
                    serde_json::from_value::<TransformMode>(json!(other)).map_err(|_| {
                        RpcError::new("invalid_params", format!("unknown mode `{other}`"))
                    })?,
                ),
            };
            let msg = match p.scope.as_deref() {
                None | Some("profile") => {
                    let mode = chosen.ok_or_else(|| {
                        RpcError::new(
                            "invalid_params",
                            "English Buddy's own mode needs auto, review or off",
                        )
                    })?;
                    let name = serde_json::to_value(mode).unwrap_or_default();
                    engine.set("mode", name.as_str().unwrap_or("auto"))?
                }
                Some("project") => {
                    let root = p.project.as_deref().ok_or_else(|| {
                        RpcError::new("invalid_params", "scope `project` needs `project`")
                    })?;
                    engine
                        .set_project_mode(root, chosen)
                        .map_err(|e| RpcError::new("invalid_params", e.to_string()))?
                }
                Some(other) => {
                    return Err(RpcError::new(
                        "invalid_params",
                        format!("unknown scope `{other}`"),
                    ));
                }
            };
            if wants_text(&p.format)? {
                return Ok(json!({ "text": msg }));
            }
            Ok(json!({ "mode": chosen }))
        }
        "settings.set" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                key: String,
                value: String,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            // Where text is sent is changed only from the CLI, so an adapter
            // can never redirect prompts or credentials (SEC-13).
            if matches!(p.key.as_str(), "provider" | "base_url") {
                return Err(RpcError::new(
                    "invalid_params",
                    format!(
                        "`{}` can only be changed with the CLI: ebuddy set {} <value>",
                        p.key, p.key
                    ),
                ));
            }
            let msg = engine.set(&p.key, &p.value)?;
            let _ = wants_text(&p.format)?;
            Ok(json!({ "text": msg }))
        }
        "challenge.prepare" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                #[serde(default)]
                language: Option<LanguageTag>,
                #[serde(default)]
                kind: Option<String>,
                #[serde(default)]
                topic: Option<String>,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            let kind = p.kind.as_deref().map(parse_kind).transpose()?;
            let text = wants_text(&p.format)?;
            match engine.challenge_prepare(p.language.as_ref(), kind, p.topic.as_deref(), now)? {
                Step::Ready(exercise) => Ok(json!({
                    "action": "ready",
                    "exercise": exercise,
                    "text": text.then(|| render::exercise(&exercise)),
                })),
                Step::Complete { request, pending } if !engine.is_host_delegated() => {
                    let completion = run_in_core(engine, &request)?;
                    let exercise = engine.challenge_finish(pending, completion, now)?;
                    Ok(json!({
                        "action": "ready",
                        "text": text.then(|| render::exercise(&exercise)),
                        "exercise": exercise,
                    }))
                }
                Step::Complete { request, pending } => {
                    Ok(json!({ "action": "complete", "request": request, "pending": pending }))
                }
            }
        }
        "challenge.finish" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                pending: ExercisePending,
                completion: Value,
            }
            let p: P = params(raw)?;
            let exercise =
                engine.challenge_finish(p.pending, Completion::from_json(&p.completion)?, now)?;
            Ok(json!({ "text": render::exercise(&exercise), "exercise": exercise }))
        }
        "challenge.assess.prepare" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                exercise_id: i64,
                answer: String,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            let text = wants_text(&p.format)?;
            match engine.assess_prepare(p.exercise_id, &p.answer, now)? {
                Step::Ready(a) => Ok(json!({
                    "action": "ready",
                    "assessment": a,
                    "text": text.then(|| render::assessment(&a)),
                })),
                Step::Complete { request, pending } if !engine.is_host_delegated() => {
                    let completion = run_in_core(engine, &request)?;
                    let a = engine.assess_finish(pending, completion, now)?;
                    Ok(json!({
                        "action": "ready",
                        "text": text.then(|| render::assessment(&a)),
                        "assessment": a,
                    }))
                }
                Step::Complete { request, pending } => {
                    Ok(json!({ "action": "complete", "request": request, "pending": pending }))
                }
            }
        }
        "challenge.assess.finish" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                pending: AssessmentPending,
                completion: Value,
            }
            let p: P = params(raw)?;
            let a = engine.assess_finish(p.pending, Completion::from_json(&p.completion)?, now)?;
            Ok(json!({ "text": render::assessment(&a), "assessment": a }))
        }
        "data.export" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                #[serde(default)]
                to_file: bool,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            let _ = wants_text(&p.format)?;
            let export = engine.export()?;
            if p.to_file {
                let path = engine.export_to_file(&export, now)?;
                return Ok(
                    json!({ "text": format!("Exported all local data to {}", path.display()), "path": path }),
                );
            }
            Ok(json!({ "export": export }))
        }
        "data.delete" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                confirm: String,
                #[serde(default)]
                format: Option<String>,
            }
            let p: P = params(raw)?;
            let _ = wants_text(&p.format)?;
            if p.confirm != "delete-all-local-data" {
                return Err(RpcError::new(
                    "invalid_params",
                    "confirm must be `delete-all-local-data`",
                ));
            }
            let dir = engine.dir().to_path_buf();
            engine.delete_all_data()?;
            Ok(
                json!({ "deleted": true, "text": format!("Deleted all English Buddy data in {}.", dir.display()) }),
            )
        }
        other => Err(RpcError::new(
            "unknown_method",
            format!("unknown method `{other}`"),
        )),
    }
}
