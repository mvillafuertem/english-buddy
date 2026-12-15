//! `ebuddy`: the English Buddy command line, and the `rpc` entry point host
//! adapters call (shared/contracts/RPC.md).

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use eb_core::challenge::{Step, parse_kind};
use eb_core::{CoreError, Engine, now, render, rpc};
use eb_domain::{LanguageTag, ProfessionalContext};

#[derive(Parser)]
#[command(
    name = "ebuddy",
    version,
    about = "English Buddy: multilingual writing assistant and language learning"
)]
struct Cli {
    /// Data directory (default: EB_DATA_DIR, XDG data dir, or the platform default).
    #[arg(long, global = true, env = "EB_DATA_DIR")]
    data_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Handle one JSON-RPC request from stdin (for host adapters).
    Rpc,
    /// Create or replace the profile with your languages.
    Init {
        /// Language prompts are rewritten into.
        #[arg(long, default_value = "en-GB")]
        target: String,
        /// Language explanations are written in.
        #[arg(long, default_value = "en-GB")]
        explain: String,
        /// Interface language.
        #[arg(long)]
        ui: Option<String>,
        /// A language you are learning (repeatable).
        #[arg(long = "learn")]
        learn: Vec<String>,
        /// host | anthropic | openai_compatible | mock
        #[arg(long, default_value = "host")]
        provider: String,
        /// Replace an existing profile.
        #[arg(long)]
        force: bool,
    },
    /// Show languages, mode, provider and where data goes.
    Status,
    /// Change one setting (`ebuddy set keys` lists them).
    Set { key: String, value: Vec<String> },
    /// Transform text from the argument or stdin with a provider the CLI runs
    /// itself (not `host`), printing the result and the diff.
    Transform {
        text: Option<String>,
        /// Print only the text to submit.
        #[arg(long)]
        quiet: bool,
    },
    /// Show the last processed prompt: original, rewrite, diff, explanations.
    Last,
    /// Progress per learning language.
    Progress { language: Option<String> },
    /// Most frequent recurring mistakes, explained.
    Explain {
        #[arg(long, default_value_t = 8)]
        limit: u32,
    },
    /// Start an exercise in Challenge mode.
    Challenge {
        #[arg(long)]
        language: Option<String>,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        topic: Option<String>,
    },
    /// Answer an exercise.
    Answer { exercise: i64, text: Vec<String> },
    /// What each language supports with the current provider.
    Capabilities { language: Option<String> },
    /// Manage professional contexts.
    Context {
        #[command(subcommand)]
        action: ContextAction,
    },
    /// Export all local data as JSON (stdout, or --out).
    Export {
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Delete all local data.
    Delete {
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Subcommand)]
enum ContextAction {
    /// List contexts.
    List,
    /// Add (or replace) a context from a JSON file.
    Add { file: PathBuf },
    /// Remove a context by id.
    Remove { id: String },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Command::Rpc = cli.command {
        return run_rpc(cli.data_dir);
    }
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ebuddy: {e}");
            ExitCode::FAILURE
        }
    }
}

fn open(dir: &Option<PathBuf>) -> Result<Engine, CoreError> {
    match dir {
        Some(d) => Engine::open(d),
        None => Engine::open_default(),
    }
}

/// Reads at most MAX + 1 bytes, so an oversized request is rejected without
/// reading it all into memory.
fn run_rpc(dir: Option<PathBuf>) -> ExitCode {
    let mut raw = Vec::new();
    let limit = rpc::MAX_REQUEST_BYTES as u64 + 1;
    if io::stdin().take(limit).read_to_end(&mut raw).is_err() {
        eprintln!("ebuddy: cannot read stdin");
        return ExitCode::FAILURE;
    }
    let response = rpc::handle(&raw, || open(&dir), now());
    let mut out = io::stdout().lock();
    if out
        .write_all(response.as_bytes())
        .and_then(|_| out.flush())
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn tag(s: &str) -> Result<LanguageTag, CoreError> {
    LanguageTag::parse(s).map_err(|e| CoreError::Invalid(e.to_string()))
}

fn run(cli: Cli) -> Result<(), CoreError> {
    let mut engine = open(&cli.data_dir)?;
    let t = now();
    match cli.command {
        Command::Rpc => unreachable!("handled in main"),
        Command::Init {
            target,
            explain,
            ui,
            learn,
            provider,
            force,
        } => {
            if engine.profile_saved() && !force {
                return Err(CoreError::Invalid(
                    "a profile already exists; use --force to replace it".into(),
                ));
            }
            let mut p = eb_domain::Profile::starter();
            p.languages.writing_target = tag(&target)?;
            p.languages.explanation = tag(&explain)?;
            p.languages.ui = tag(ui.as_deref().unwrap_or(&explain))?;
            p.languages.learning = learn
                .iter()
                .map(|l| {
                    Ok(eb_domain::LearningLanguage {
                        tag: tag(l)?,
                        assistance: eb_domain::AssistanceLevel::Full,
                        goals: vec![],
                        declared_level: None,
                        paused: false,
                    })
                })
                .collect::<Result<_, CoreError>>()?;
            p.provider.kind =
                serde_json::from_value(serde_json::Value::String(provider.clone()))
                    .map_err(|_| CoreError::Invalid(format!("unknown provider `{provider}`")))?;
            engine.set_profile(p)?;
            println!(
                "{}",
                render::status(&engine, &eb_domain::ModeLayers::default())
            );
        }
        Command::Status => println!(
            "{}",
            render::status(&engine, &eb_domain::ModeLayers::default())
        ),
        Command::Set { key, value } if key == "keys" || value.is_empty() => {
            for (k, help) in eb_core::settings::KEYS {
                println!("{k:<16} {help}");
            }
        }
        Command::Set { key, value } => println!("{}", engine.set(&key, &value.join(" "))?),
        Command::Transform { text, quiet } => {
            let text = match text {
                Some(t) => t,
                None => {
                    let mut s = String::new();
                    io::stdin()
                        .take(eb_core::transform::MAX_PROMPT_BYTES as u64 + 1)
                        .read_to_string(&mut s)
                        .map_err(|e| CoreError::Invalid(format!("cannot read stdin: {e}")))?;
                    s
                }
            };
            if engine.is_host_delegated() {
                return Err(CoreError::Invalid(
                    "the provider is `host` (Claude Code runs the model). For the CLI choose another: \
                     `ebuddy set provider anthropic`, `openai_compatible` (e.g. local Ollama) or `mock`"
                        .into(),
                ));
            }
            let outcome = engine.transform_run(&text, t)?;
            if quiet {
                print!("{}", outcome.submit);
            } else {
                println!("{}", render::outcome(Some(&outcome)));
            }
        }
        Command::Last => println!(
            "{}",
            render::outcome(engine.store().last_transform()?.as_ref())
        ),
        Command::Progress { language } => {
            let lang = language.as_deref().map(tag).transpose()?;
            println!("{}", render::progress(&engine.progress(lang.as_ref(), t)?));
        }
        Command::Explain { limit } => println!(
            "{}",
            render::explain(&engine.recent_concepts(limit as usize)?)
        ),
        Command::Challenge {
            language,
            kind,
            topic,
        } => {
            let lang = language.as_deref().map(tag).transpose()?;
            let kind = kind.as_deref().map(parse_kind).transpose()?;
            let exercise =
                match engine.challenge_prepare(lang.as_ref(), kind, topic.as_deref(), t)? {
                    Step::Ready(e) => e,
                    Step::Complete { request, pending } => {
                        let completion = complete(&engine, &request)?;
                        engine.challenge_finish(pending, completion, t)?
                    }
                };
            println!(
                "{}\n\nAnswer with: ebuddy answer {} \"<your text>\"",
                render::exercise(&exercise),
                exercise.id
            );
        }
        Command::Answer { exercise, text } => {
            let answer = text.join(" ");
            let assessment = match engine.assess_prepare(exercise, &answer, t)? {
                Step::Ready(a) => a,
                Step::Complete { request, pending } => {
                    let completion = complete(&engine, &request)?;
                    engine.assess_finish(pending, completion, t)?
                }
            };
            println!("{}", render::assessment(&assessment));
        }
        Command::Capabilities { language } => {
            let lang = language.as_deref().map(tag).transpose()?;
            println!(
                "Provider: {}\n\n{}",
                engine.provider_info().destination,
                render::capabilities(&engine.capabilities(lang.as_ref()))
            );
        }
        Command::Context { action } => context(&mut engine, action)?,
        Command::Export { out } => {
            let export = engine.export()?;
            let body = serde_json::to_string_pretty(&export).unwrap_or_default();
            match out {
                Some(path) => {
                    // The export holds prompt text: private (0600), never overwriting.
                    let mut options = std::fs::OpenOptions::new();
                    options.write(true).create_new(true);
                    #[cfg(unix)]
                    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                    options
                        .open(&path)
                        .and_then(|mut f| f.write_all(body.as_bytes()))
                        .map_err(|e| CoreError::Invalid(format!("{}: {e}", path.display())))?;
                    eprintln!("Exported to {}", path.display());
                }
                None => println!("{body}"),
            }
        }
        Command::Delete { confirm } => {
            if !confirm {
                return Err(CoreError::Invalid(format!(
                    "this deletes all English Buddy data in {}; run again with --confirm",
                    engine.dir().display()
                )));
            }
            let dir = engine.dir().to_path_buf();
            engine.delete_all_data()?;
            println!("Deleted all English Buddy data in {}.", dir.display());
        }
    }
    Ok(())
}

fn complete(
    engine: &Engine,
    request: &eb_providers::ModelRequest,
) -> Result<eb_core::Completion, CoreError> {
    if engine.is_host_delegated() {
        return Err(CoreError::Invalid(
            "the provider is `host`: run this from Claude Code (/buddy challenge) or choose another provider".into(),
        ));
    }
    let provider = engine.provider()?;
    Ok(match provider.complete(request) {
        Ok(text) => eb_core::Completion::Answered { text },
        Err(e) => eb_core::Completion::Failed {
            reason: e.to_string(),
        },
    })
}

fn context(engine: &mut Engine, action: ContextAction) -> Result<(), CoreError> {
    let mut p = engine.profile().clone();
    match action {
        ContextAction::List => {
            if p.contexts.is_empty() {
                println!("No contexts. Add one with: ebuddy context add <file.json>");
            }
            for c in &p.contexts {
                let active = if p.active_context.as_deref() == Some(c.id.as_str()) {
                    " (active)"
                } else {
                    ""
                };
                println!(
                    "{}{active}: {} · {} glossary terms",
                    c.id,
                    c.name,
                    c.glossary.len()
                );
            }
            return Ok(());
        }
        ContextAction::Add { file } => {
            let raw = std::fs::read_to_string(&file)
                .map_err(|e| CoreError::Invalid(format!("{}: {e}", file.display())))?;
            let ctx: ProfessionalContext = serde_json::from_str(&raw)
                .map_err(|e| CoreError::Invalid(format!("{}: {e}", file.display())))?;
            p.contexts.retain(|c| c.id != ctx.id);
            println!("Context `{}` saved.", ctx.id);
            p.contexts.push(ctx);
        }
        ContextAction::Remove { id } => {
            p.contexts.retain(|c| c.id != id);
            if p.active_context.as_deref() == Some(id.as_str()) {
                p.active_context = None;
            }
            println!("Context `{id}` removed.");
        }
    }
    engine.set_profile(p)
}
