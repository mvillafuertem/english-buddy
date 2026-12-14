//! Anthropic Messages API with the user's own key.

use eb_domain::{ProviderInfo, ProviderSettings};
use serde_json::json;

use crate::http::{Endpoint, Secret, post_json};
use crate::provider::{Provider, ProviderError, info_for};
use crate::request::ModelRequest;

pub const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Debug)]
pub struct AnthropicProvider {
    settings: ProviderSettings,
    endpoint: Endpoint,
    key: Secret,
}

impl AnthropicProvider {
    pub(crate) fn new(settings: ProviderSettings, endpoint: Endpoint, key: Secret) -> Self {
        Self {
            settings,
            endpoint,
            key,
        }
    }
}

impl Provider for AnthropicProvider {
    fn info(&self) -> ProviderInfo {
        info_for(&self.settings)
    }

    fn complete(&self, req: &ModelRequest) -> Result<String, ProviderError> {
        let body = json!({
            "model": api_model(&req.model),
            "max_tokens": req.max_tokens,
            "system": req.system,
            "messages": [{ "role": "user", "content": req.prompt }],
        });
        let headers = [
            ("x-api-key", self.key.expose()),
            ("anthropic-version", ANTHROPIC_VERSION),
            ("content-type", "application/json"),
        ];
        let reply = post_json(
            &self.endpoint,
            "/v1/messages",
            &headers,
            &body,
            req.timeout_ms,
        )?;
        let blocks = reply
            .get("content")
            .and_then(|c| c.as_array())
            .ok_or_else(|| ProviderError::InvalidResponse("missing `content` array".to_owned()))?;
        let text: String = blocks
            .iter()
            .filter(|b| b.get("type").and_then(|t| t.as_str()).unwrap_or("text") == "text")
            .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
            .collect();
        if text.is_empty() {
            return Err(ProviderError::InvalidResponse(
                "the reply has no text content".to_owned(),
            ));
        }
        Ok(text)
    }
}

/// Claude Code aliases (`haiku`, `sonnet`, `opus`) are not Messages API ids;
/// map them to current models. Anything else is sent as given.
pub fn api_model(model: &str) -> &str {
    match model {
        "haiku" => "claude-haiku-5-5",
        "sonnet" => "claude-sonnet-5-5",
        "opus" => "claude-opus-5-5",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn claude_code_aliases_map_to_api_ids() {
        // g i v e n
        let aliases = ["haiku", "sonnet", "opus", "claude-custom-1"];
        // w h e n
        let ids: Vec<&str> = aliases.iter().map(|a| super::api_model(a)).collect();
        // t h e n
        assert_eq!(
            ids,
            [
                "claude-haiku-5-5",
                "claude-sonnet-5-5",
                "claude-opus-5-5",
                "claude-custom-1"
            ]
        );
    }

    use std::time::Duration;

    use eb_domain::ProviderKind;

    use super::*;
    use crate::provider::build;
    use crate::testutil::{FixedCreds, serve_once, serve_once_delayed};

    const KEY: &str = "sk-ant-test-key-123";

    fn provider(base: &str) -> Box<dyn Provider> {
        let settings = ProviderSettings {
            kind: ProviderKind::Anthropic,
            base_url: Some(base.to_owned()),
            ..ProviderSettings::default()
        };
        build(&settings, &FixedCreds(KEY)).unwrap()
    }

    fn request(timeout_ms: u64) -> ModelRequest {
        ModelRequest {
            system: "SYSTEM-PROMPT".into(),
            prompt: "SECRET-PROMPT-TEXT".into(),
            max_tokens: 321,
            model: "claude-test".into(),
            timeout_ms,
        }
    }

    fn assert_clean(err: &ProviderError) {
        let shown = err.to_string();
        assert!(!shown.contains(KEY), "{shown}");
        assert!(!shown.contains("SECRET-PROMPT-TEXT"), "{shown}");
    }

    #[test]
    fn sends_the_messages_request_and_joins_text_blocks() {
        // g i v e n
        let reply = r#"{"content":[{"type":"text","text":"Hello, "},{"type":"tool_use","id":"x"},{"type":"text","text":"world"}],"stop_reason":"end_turn"}"#;
        let (base, server) = serve_once(200, reply);
        // w h e n
        let out = provider(&base).complete(&request(5_000)).unwrap();
        let seen = server.join().unwrap();
        // t h e n
        assert_eq!(out, "Hello, world");
        assert_eq!(seen.method, "POST");
        assert_eq!(seen.path, "/v1/messages");
        assert_eq!(seen.header("x-api-key"), Some(KEY));
        assert_eq!(seen.header("anthropic-version"), Some("2023-06-01"));
        assert!(
            seen.header("content-type")
                .unwrap()
                .starts_with("application/json")
        );
        assert_eq!(
            seen.json(),
            serde_json::json!({
                "model": "claude-test",
                "max_tokens": 321,
                "system": "SYSTEM-PROMPT",
                "messages": [{"role": "user", "content": "SECRET-PROMPT-TEXT"}]
            })
        );
    }

    #[test]
    fn base_url_path_prefix_is_kept() {
        // g i v e n
        let (base, server) = serve_once(200, r#"{"content":[{"type":"text","text":"ok"}]}"#);
        // w h e n
        let out = provider(&format!("{base}/gateway/")).complete(&request(5_000));
        let seen = server.join().unwrap();
        // t h e n
        assert_eq!(out.unwrap(), "ok");
        assert_eq!(seen.path, "/gateway/v1/messages");
    }

    #[test]
    fn unauthorised_maps_to_auth() {
        // g i v e n
        let (base, server) = serve_once(
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
        );
        // w h e n
        let err = provider(&base).complete(&request(5_000)).unwrap_err();
        server.join().unwrap();
        // t h e n
        assert_eq!(err, ProviderError::Auth);
        assert_clean(&err);
    }

    #[test]
    fn too_many_requests_maps_to_rate_limited() {
        // g i v e n
        let (base, server) = serve_once(429, r#"{"error":{"message":"slow down"}}"#);
        // w h e n
        let err = provider(&base).complete(&request(5_000)).unwrap_err();
        server.join().unwrap();
        // t h e n
        assert_eq!(err, ProviderError::RateLimited);
    }

    #[test]
    fn server_error_maps_to_http_with_an_excerpt() {
        // g i v e n
        let (base, server) = serve_once(
            500,
            r#"{"type":"error","error":{"type":"api_error","message":"Internal server error"}}"#,
        );
        // w h e n
        let err = provider(&base).complete(&request(5_000)).unwrap_err();
        server.join().unwrap();
        // t h e n
        assert_eq!(
            err,
            ProviderError::Http {
                status: 500,
                excerpt: "Internal server error".into()
            }
        );
        assert_clean(&err);
    }

    #[test]
    fn malformed_body_maps_to_invalid_response() {
        // g i v e n
        let (base, server) = serve_once(200, "<html>proxy login</html>");
        let (base2, server2) = serve_once(200, r#"{"content":[]}"#);
        // w h e n
        let err = provider(&base).complete(&request(5_000)).unwrap_err();
        let err2 = provider(&base2).complete(&request(5_000)).unwrap_err();
        server.join().unwrap();
        server2.join().unwrap();
        // t h e n
        assert!(matches!(err, ProviderError::InvalidResponse(_)), "{err:?}");
        assert!(
            matches!(err2, ProviderError::InvalidResponse(_)),
            "{err2:?}"
        );
    }

    #[test]
    fn slow_server_maps_to_timeout() {
        // g i v e n
        let (base, server) = serve_once_delayed(
            200,
            r#"{"content":[{"type":"text","text":"late"}]}"#,
            Duration::from_millis(1_500),
        );
        // w h e n
        let err = provider(&base).complete(&request(300)).unwrap_err();
        server.join().unwrap();
        // t h e n
        assert_eq!(err, ProviderError::Timeout);
    }
}
