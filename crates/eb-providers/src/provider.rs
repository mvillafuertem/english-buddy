//! The provider trait, its errors, honest destination reporting (AT-020) and
//! credential lookup.

use eb_domain::{ProviderInfo, ProviderKind, ProviderSettings};

use crate::anthropic::AnthropicProvider;
use crate::http::{Endpoint, Secret};
use crate::mock::MockProvider;
use crate::openai::OpenAiCompatibleProvider;
use crate::request::ModelRequest;

pub const DEFAULT_ANTHROPIC_BASE: &str = "https://api.anthropic.com";
/// Ollama's OpenAI-compatible endpoint.
pub const DEFAULT_OPENAI_BASE: &str = "http://127.0.0.1:11434/v1";

/// A model backend the core can call in-process.
pub trait Provider: Send + Sync {
    fn info(&self) -> ProviderInfo;
    /// Runs one request and returns the model's raw text reply.
    fn complete(&self, req: &ModelRequest) -> Result<String, ProviderError>;
}

/// Why a model call failed. Messages never contain credentials or prompt text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("the host runs this provider; use the two-phase prepare/finish flow")]
    HostDelegated,
    #[error("no credential found: set {0}")]
    MissingCredential(String),
    #[error("provider unavailable: {0}")]
    Unavailable(String),
    #[error("the provider rejected the credential")]
    Auth,
    #[error("the provider is rate limiting requests")]
    RateLimited,
    #[error("the provider did not answer in time")]
    Timeout,
    #[error("provider returned HTTP {status}: {excerpt}")]
    Http { status: u16, excerpt: String },
    #[error("invalid provider response: {0}")]
    InvalidResponse(String),
}

/// Where prompt text goes for these settings, and whether it leaves the device.
pub fn info_for(settings: &ProviderSettings) -> ProviderInfo {
    let (model, destination, remote) = match settings.kind {
        ProviderKind::Host => (
            settings.model.clone(),
            "the model endpoint of your Claude Code session (Anthropic API, or Bedrock, Vertex or a gateway if Claude Code is configured for one)".to_owned(),
            true,
        ),
        ProviderKind::Anthropic => {
            match Endpoint::parse(base_or(settings, DEFAULT_ANTHROPIC_BASE)) {
                Ok(ep) => (settings.model.clone(), ep.display_host(), true),
                Err(_) => (settings.model.clone(), invalid_destination(), true),
            }
        }
        ProviderKind::OpenaiCompatible => {
            match Endpoint::parse(base_or(settings, DEFAULT_OPENAI_BASE)) {
                Ok(ep) => (settings.model.clone(), ep.host_port(), !ep.loopback),
                Err(_) => (settings.model.clone(), invalid_destination(), true),
            }
        }
        ProviderKind::Mock => (
            "mock".to_owned(),
            "local mock (no data leaves the device)".to_owned(),
            false,
        ),
    };
    ProviderInfo {
        kind: settings.kind,
        model,
        destination,
        remote,
    }
}

fn invalid_destination() -> String {
    "invalid base_url (requests are refused)".to_owned()
}

pub(crate) fn base_or<'a>(settings: &'a ProviderSettings, default: &'a str) -> &'a str {
    settings
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .unwrap_or(default)
}

/// Builds the in-process provider for `settings`. `Host` is never built: the
/// adapter runs that call itself.
pub fn build(
    settings: &ProviderSettings,
    creds: &dyn CredentialSource,
) -> Result<Box<dyn Provider>, ProviderError> {
    match settings.kind {
        ProviderKind::Host => Err(ProviderError::HostDelegated),
        ProviderKind::Anthropic => {
            let endpoint = Endpoint::parse(base_or(settings, DEFAULT_ANTHROPIC_BASE))?;
            let key = creds.anthropic_key().ok_or_else(|| {
                ProviderError::MissingCredential(
                    "ANTHROPIC_API_KEY, or the Keychain item service `english-buddy` account `anthropic`"
                        .to_owned(),
                )
            })?;
            Ok(Box::new(AnthropicProvider::new(
                settings.clone(),
                endpoint,
                Secret::new(key),
            )))
        }
        ProviderKind::OpenaiCompatible => {
            let endpoint = Endpoint::parse(base_or(settings, DEFAULT_OPENAI_BASE))?;
            let key = creds.openai_key().map(Secret::new);
            Ok(Box::new(OpenAiCompatibleProvider::new(
                settings.clone(),
                endpoint,
                key,
            )))
        }
        ProviderKind::Mock => Ok(Box::new(MockProvider::from_env())),
    }
}

/// Where API keys come from.
pub trait CredentialSource {
    fn anthropic_key(&self) -> Option<String>;
    fn openai_key(&self) -> Option<String>;
}

/// Environment variables first, then (macOS only) English Buddy's own Keychain
/// items. Never reads another application's credentials: in particular not
/// Claude Code's (see `security/THIRD_PARTY_REVIEW.md`).
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemCredentials;

pub const KEYCHAIN_SERVICE: &str = "english-buddy";

impl CredentialSource for SystemCredentials {
    fn anthropic_key(&self) -> Option<String> {
        resolve(std::env::var("ANTHROPIC_API_KEY").ok(), || {
            keychain_lookup("anthropic")
        })
    }

    fn openai_key(&self) -> Option<String> {
        resolve(std::env::var("EB_OPENAI_API_KEY").ok(), || {
            keychain_lookup("openai")
        })
    }
}

/// An environment value wins when non-blank; otherwise the Keychain is asked.
fn resolve(env: Option<String>, keychain: impl FnOnce() -> Option<String>) -> Option<String> {
    clean(env).or_else(|| clean(keychain()))
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim_end_matches(['\n', '\r']).trim().to_owned())
        .filter(|v| !v.is_empty())
}

#[cfg(target_os = "macos")]
fn keychain_lookup(account: &str) -> Option<String> {
    use std::process::{Command, Stdio};
    let output = Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            account,
            "-w",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

#[cfg(not(target_os = "macos"))]
fn keychain_lookup(_account: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::NoCreds;

    fn settings(kind: ProviderKind, base: Option<&str>) -> ProviderSettings {
        ProviderSettings {
            kind,
            base_url: base.map(str::to_owned),
            ..ProviderSettings::default()
        }
    }

    #[test]
    fn host_destination_is_the_claude_code_session() {
        // g i v e n
        let s = settings(ProviderKind::Host, None);
        // w h e n
        let info = info_for(&s);
        // t h e n
        assert_eq!(
            info.destination,
            "the model endpoint of your Claude Code session (Anthropic API, or Bedrock, Vertex or a gateway if Claude Code is configured for one)"
        );
        assert!(info.remote);
        assert_eq!(info.model, "haiku");
    }

    #[test]
    fn anthropic_destination_is_the_api_host() {
        // g i v e n
        let default = settings(ProviderKind::Anthropic, None);
        let gateway = settings(
            ProviderKind::Anthropic,
            Some("https://llm-gw.corp.example/anthropic"),
        );
        // w h e n
        let a = info_for(&default);
        let b = info_for(&gateway);
        // t h e n
        assert_eq!(a.destination, "api.anthropic.com");
        assert_eq!(b.destination, "llm-gw.corp.example");
        assert!(a.remote && b.remote);
    }

    #[test]
    fn openai_compatible_is_local_only_on_loopback() {
        // g i v e n
        let ollama = settings(ProviderKind::OpenaiCompatible, None);
        let v6 = settings(ProviderKind::OpenaiCompatible, Some("http://[::1]:8000/v1"));
        let lan = settings(
            ProviderKind::OpenaiCompatible,
            Some("https://192.168.1.50:11434/v1"),
        );
        let remote_http = settings(
            ProviderKind::OpenaiCompatible,
            Some("http://192.168.1.50:11434/v1"),
        );
        // w h e n
        let infos = [&ollama, &v6, &lan, &remote_http].map(info_for);
        // t h e n
        assert_eq!(infos[0].destination, "127.0.0.1:11434");
        assert!(!infos[0].remote);
        assert_eq!(infos[1].destination, "[::1]:8000");
        assert!(!infos[1].remote);
        assert_eq!(infos[2].destination, "192.168.1.50:11434");
        assert!(infos[2].remote);
        assert!(infos[3].remote);
        assert!(infos[3].destination.contains("invalid"));
    }

    #[test]
    fn mock_destination_never_leaves_the_device() {
        // g i v e n
        let s = settings(ProviderKind::Mock, Some("https://ignored.example"));
        // w h e n
        let info = info_for(&s);
        // t h e n
        assert_eq!(info.destination, "local mock (no data leaves the device)");
        assert!(!info.remote);
    }

    #[test]
    fn build_refuses_host_and_missing_anthropic_key() {
        // g i v e n
        let host = settings(ProviderKind::Host, None);
        let anthropic = settings(ProviderKind::Anthropic, None);
        // w h e n
        let host_err = build(&host, &NoCreds).err();
        let key_err = build(&anthropic, &NoCreds).err();
        // t h e n
        assert_eq!(host_err, Some(ProviderError::HostDelegated));
        match key_err {
            Some(ProviderError::MissingCredential(what)) => {
                assert!(what.contains("ANTHROPIC_API_KEY"));
                assert!(what.contains("english-buddy"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn build_refuses_plain_http_to_a_remote_host() {
        // g i v e n
        let s = settings(
            ProviderKind::OpenaiCompatible,
            Some("http://llm.example.com/v1"),
        );
        // w h e n
        let err = build(&s, &NoCreds).err();
        // t h e n
        assert!(
            matches!(err, Some(ProviderError::Unavailable(_))),
            "{err:?}"
        );
    }

    #[test]
    fn build_openai_compatible_works_without_a_key() {
        // g i v e n
        let s = settings(ProviderKind::OpenaiCompatible, None);
        // w h e n
        let provider = build(&s, &NoCreds).unwrap();
        // t h e n
        assert_eq!(provider.info().destination, "127.0.0.1:11434");
    }

    #[test]
    fn environment_wins_over_keychain_and_blank_values_fall_through() {
        // g i v e n
        let mut asked = false;
        // w h e n
        let from_env = resolve(Some("sk-env\n".into()), || {
            asked = true;
            Some("sk-keychain".into())
        });
        let from_keychain = resolve(Some("   ".into()), || Some("sk-keychain\n".into()));
        let none = resolve(None, || None);
        // t h e n
        assert_eq!(from_env.as_deref(), Some("sk-env"));
        assert!(
            !asked,
            "the keychain must not be read when the env var is set"
        );
        assert_eq!(from_keychain.as_deref(), Some("sk-keychain"));
        assert_eq!(none, None);
    }
}
