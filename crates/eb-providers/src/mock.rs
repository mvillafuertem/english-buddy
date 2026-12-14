//! Deterministic offline provider for tests, demos and end-to-end runs.
//! It never performs network I/O; `from_env` only reads a local file.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::sync::Mutex;

use eb_domain::{ProviderInfo, ProviderKind, ProviderSettings};

use crate::prompts::{TEXT_CLOSE, TEXT_OPEN};
use crate::provider::{Provider, ProviderError, info_for};
use crate::request::ModelRequest;

/// Environment variable naming a JSON file with an array of canned replies.
pub const MOCK_REPLIES_VAR: &str = "EB_MOCK_REPLIES";

#[derive(Debug)]
enum Mode {
    Echo,
    Scripted(Mutex<VecDeque<String>>),
    /// Configuration was broken; every call reports why.
    Failing(String),
}

#[derive(Debug)]
pub struct MockProvider {
    mode: Mode,
}

impl MockProvider {
    /// Answers transform requests with the text between the `<text>` tags,
    /// unchanged: intent preserved, confidence 0.99, no findings.
    pub fn echo() -> Self {
        Self { mode: Mode::Echo }
    }

    /// Returns `replies` in order, then fails with `Unavailable`.
    pub fn scripted(replies: Vec<String>) -> Self {
        Self {
            mode: Mode::Scripted(Mutex::new(replies.into())),
        }
    }

    /// `EB_MOCK_REPLIES` = path to a JSON array of strings; echo when unset.
    /// A set but unreadable or invalid file does not silently fall back: every
    /// call then fails with the reason, so a broken e2e fixture is noticed.
    pub fn from_env() -> Self {
        Self::from_var(std::env::var_os(MOCK_REPLIES_VAR))
    }

    /// [`Self::from_env`] with the variable's value passed in (testable
    /// without mutating the process environment).
    pub fn from_var(value: Option<OsString>) -> Self {
        let Some(path) = value.filter(|v| !v.is_empty()) else {
            return Self::echo();
        };
        let loaded = std::fs::read_to_string(&path)
            .map_err(|e| format!("{MOCK_REPLIES_VAR}: cannot read the file ({:?})", e.kind()))
            .and_then(|raw| {
                serde_json::from_str::<Vec<String>>(&raw).map_err(|_| {
                    format!("{MOCK_REPLIES_VAR}: the file is not a JSON array of strings")
                })
            });
        match loaded {
            Ok(replies) => Self::scripted(replies),
            Err(reason) => Self {
                mode: Mode::Failing(reason),
            },
        }
    }
}

impl Provider for MockProvider {
    fn info(&self) -> ProviderInfo {
        info_for(&ProviderSettings {
            kind: ProviderKind::Mock,
            ..ProviderSettings::default()
        })
    }

    fn complete(&self, req: &ModelRequest) -> Result<String, ProviderError> {
        match &self.mode {
            Mode::Echo => echo_reply(&req.prompt),
            Mode::Scripted(queue) => queue
                .lock()
                .map_err(|_| ProviderError::Unavailable("mock state poisoned".to_owned()))?
                .pop_front()
                .ok_or_else(|| ProviderError::Unavailable("mock script exhausted".to_owned())),
            Mode::Failing(reason) => Err(ProviderError::Unavailable(reason.clone())),
        }
    }
}

fn echo_reply(prompt: &str) -> Result<String, ProviderError> {
    let text = extract_text_block(prompt).ok_or_else(|| {
        ProviderError::Unavailable("mock echo answers only transform requests".to_owned())
    })?;
    Ok(serde_json::json!({
        "text": text,
        "intent_preserved": true,
        "confidence": 0.99,
        "findings": [],
    })
    .to_string())
}

/// The text between the first `<text>` line and the last `</text>` line.
fn extract_text_block(prompt: &str) -> Option<&str> {
    let open = format!("{TEXT_OPEN}\n");
    let close = format!("\n{TEXT_CLOSE}");
    let start = prompt.find(&open)? + open.len();
    let end = prompt.rfind(&close)?;
    (end >= start).then(|| &prompt[start..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompts::parse_transform_reply;

    fn req(prompt: &str) -> ModelRequest {
        ModelRequest {
            system: String::new(),
            prompt: prompt.to_owned(),
            max_tokens: 10,
            model: "mock".into(),
            timeout_ms: 1,
        }
    }

    #[test]
    fn echo_returns_the_text_block_unchanged_as_a_valid_reply() {
        // g i v e n
        let body = "Fix  this ⟦EB0⟧\nsecond line with </text> inside";
        let prompt = format!("Target: x\n\n<text>\n{body}\n</text>");
        // w h e n
        let raw = MockProvider::echo().complete(&req(&prompt)).unwrap();
        let reply = parse_transform_reply(&raw).unwrap();
        // t h e n
        assert_eq!(reply.text, body);
        assert!(reply.intent_preserved);
        assert!((reply.confidence - 0.99).abs() < 1e-6);
        assert!(reply.findings.is_empty());
    }

    #[test]
    fn echo_refuses_prompts_without_a_text_block() {
        // g i v e n
        let mock = MockProvider::echo();
        // w h e n
        let err = mock.complete(&req("make an exercise")).unwrap_err();
        // t h e n
        assert!(matches!(err, ProviderError::Unavailable(_)));
    }

    #[test]
    fn scripted_replies_come_in_order_then_run_out() {
        // g i v e n
        let mock = MockProvider::scripted(vec!["one".into(), "two".into()]);
        // w h e n
        let a = mock.complete(&req("x"));
        let b = mock.complete(&req("x"));
        let c = mock.complete(&req("x"));
        // t h e n
        assert_eq!(a.unwrap(), "one");
        assert_eq!(b.unwrap(), "two");
        assert_eq!(
            c.unwrap_err(),
            ProviderError::Unavailable("mock script exhausted".into())
        );
    }

    #[test]
    fn from_var_reads_a_reply_file_or_falls_back_to_echo() {
        // g i v e n
        let dir = std::env::temp_dir().join(format!("eb-providers-mock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.json");
        let bad = dir.join("bad.json");
        std::fs::write(&good, r#"["first"]"#).unwrap();
        std::fs::write(&bad, r#"{"not":"an array"}"#).unwrap();
        // w h e n
        let scripted = MockProvider::from_var(Some(good.into_os_string()));
        let broken = MockProvider::from_var(Some(bad.into_os_string()));
        let missing = MockProvider::from_var(Some(dir.join("absent.json").into_os_string()));
        let unset = MockProvider::from_var(None);
        // t h e n
        assert_eq!(scripted.complete(&req("x")).unwrap(), "first");
        assert!(matches!(
            broken.complete(&req("x")),
            Err(ProviderError::Unavailable(m)) if m.contains("JSON array")
        ));
        assert!(matches!(
            missing.complete(&req("x")),
            Err(ProviderError::Unavailable(_))
        ));
        assert!(
            unset
                .complete(&req("<text>\nhi\n</text>"))
                .unwrap()
                .contains("\"hi\"")
        );
        assert!(!unset.info().remote);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
