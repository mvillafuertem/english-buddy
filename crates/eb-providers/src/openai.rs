//! Any OpenAI-compatible chat completions endpoint (Ollama, llama.cpp
//! server, vLLM, LM Studio, hosted gateways).

use eb_domain::{ProviderInfo, ProviderSettings};
use serde_json::json;

use crate::http::{Endpoint, Secret, post_json};
use crate::provider::{Provider, ProviderError, info_for};
use crate::request::ModelRequest;

#[derive(Debug)]
pub struct OpenAiCompatibleProvider {
    settings: ProviderSettings,
    endpoint: Endpoint,
    key: Option<Secret>,
}

impl OpenAiCompatibleProvider {
    pub(crate) fn new(settings: ProviderSettings, endpoint: Endpoint, key: Option<Secret>) -> Self {
        Self {
            settings,
            endpoint,
            key,
        }
    }
}

impl Provider for OpenAiCompatibleProvider {
    fn info(&self) -> ProviderInfo {
        info_for(&self.settings)
    }

    fn complete(&self, req: &ModelRequest) -> Result<String, ProviderError> {
        let body = json!({
            "model": req.model,
            "max_tokens": req.max_tokens,
            "messages": [
                { "role": "system", "content": req.system },
                { "role": "user", "content": req.prompt },
            ],
        });
        let bearer = self.key.as_ref().map(|k| format!("Bearer {}", k.expose()));
        let mut headers = vec![("content-type", "application/json")];
        if let Some(b) = &bearer {
            headers.push(("authorization", b.as_str()));
        }
        let reply = post_json(
            &self.endpoint,
            "/chat/completions",
            &headers,
            &body,
            req.timeout_ms,
        )?;
        reply
            .pointer("/choices/0/message/content")
            .and_then(|c| c.as_str())
            .filter(|c| !c.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                ProviderError::InvalidResponse("missing choices[0].message.content".to_owned())
            })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use eb_domain::ProviderKind;

    use super::*;
    use crate::provider::{CredentialSource, build};
    use crate::testutil::{FixedCreds, NoCreds, serve_once, serve_once_delayed};

    const KEY: &str = "sk-openai-test-456";

    fn provider(base: &str, creds: &dyn CredentialSource) -> Box<dyn Provider> {
        let settings = ProviderSettings {
            kind: ProviderKind::OpenaiCompatible,
            base_url: Some(base.to_owned()),
            model: "llama3.1:8b".into(),
            ..ProviderSettings::default()
        };
        build(&settings, creds).unwrap()
    }

    fn request(timeout_ms: u64) -> ModelRequest {
        ModelRequest {
            system: "SYS".into(),
            prompt: "SECRET-PROMPT-TEXT".into(),
            max_tokens: 99,
            model: "llama3.1:8b".into(),
            timeout_ms,
        }
    }

    #[test]
    fn sends_chat_completions_with_bearer_key() {
        // g i v e n
        let reply = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"done"}}]}"#;
        let (base, server) = serve_once(200, reply);
        // w h e n
        let out = provider(&format!("{base}/v1"), &FixedCreds(KEY))
            .complete(&request(5_000))
            .unwrap();
        let seen = server.join().unwrap();
        // t h e n
        assert_eq!(out, "done");
        assert_eq!(seen.path, "/v1/chat/completions");
        assert_eq!(
            seen.header("authorization"),
            Some("Bearer sk-openai-test-456")
        );
        assert_eq!(
            seen.json(),
            serde_json::json!({
                "model": "llama3.1:8b",
                "max_tokens": 99,
                "messages": [
                    {"role": "system", "content": "SYS"},
                    {"role": "user", "content": "SECRET-PROMPT-TEXT"}
                ]
            })
        );
    }

    #[test]
    fn sends_no_authorization_header_without_a_key() {
        // g i v e n
        let (base, server) = serve_once(200, r#"{"choices":[{"message":{"content":"x"}}]}"#);
        // w h e n
        let out = provider(&base, &NoCreds).complete(&request(5_000));
        let seen = server.join().unwrap();
        // t h e n
        assert_eq!(out.unwrap(), "x");
        assert_eq!(seen.header("authorization"), None);
    }

    #[test]
    fn statuses_map_to_errors_without_leaking_secrets() {
        // g i v e n
        let cases = [
            (401, "{}"),
            (403, "{}"),
            (429, "{}"),
            (503, r#"{"error":{"message":"model is loading"}}"#),
        ];
        // w h e n
        let errors: Vec<ProviderError> = cases
            .iter()
            .map(|(status, body)| {
                let (base, server) = serve_once(*status, body);
                let err = provider(&base, &FixedCreds(KEY))
                    .complete(&request(5_000))
                    .unwrap_err();
                server.join().unwrap();
                err
            })
            .collect();
        // t h e n
        assert_eq!(errors[0], ProviderError::Auth);
        assert_eq!(errors[1], ProviderError::Auth);
        assert_eq!(errors[2], ProviderError::RateLimited);
        assert_eq!(
            errors[3],
            ProviderError::Http {
                status: 503,
                excerpt: "model is loading".into()
            }
        );
        for e in &errors {
            let shown = e.to_string();
            assert!(!shown.contains(KEY) && !shown.contains("SECRET-PROMPT-TEXT"));
        }
    }

    #[test]
    fn malformed_choices_map_to_invalid_response() {
        // g i v e n
        let (base, server) = serve_once(200, r#"{"choices":[]}"#);
        // w h e n
        let err = provider(&base, &NoCreds)
            .complete(&request(5_000))
            .unwrap_err();
        server.join().unwrap();
        // t h e n
        assert!(matches!(err, ProviderError::InvalidResponse(_)), "{err:?}");
    }

    #[test]
    fn slow_server_maps_to_timeout() {
        // g i v e n
        let (base, server) = serve_once_delayed(200, "{}", Duration::from_millis(1_500));
        // w h e n
        let err = provider(&base, &NoCreds)
            .complete(&request(300))
            .unwrap_err();
        server.join().unwrap();
        // t h e n
        assert_eq!(err, ProviderError::Timeout);
    }

    #[test]
    fn closed_port_maps_to_unavailable() {
        // g i v e n
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        // w h e n
        let err = provider(&base, &NoCreds)
            .complete(&request(2_000))
            .unwrap_err();
        // t h e n
        assert!(matches!(err, ProviderError::Unavailable(_)), "{err:?}");
    }
}
