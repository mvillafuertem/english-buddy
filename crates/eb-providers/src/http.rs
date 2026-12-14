//! Shared HTTP plumbing for the in-process providers: base URL policy,
//! the `ureq` agent, status mapping and error excerpts.
//!
//! Nothing here ever puts a request body, a header value or a credential into
//! an error. Only status codes and a short excerpt of the provider's own error
//! body are reported.

use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use crate::provider::ProviderError;

/// Largest response body read from a provider.
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
/// Longest error excerpt, in characters.
pub(crate) const EXCERPT_CHARS: usize = 200;
const MIN_TIMEOUT_MS: u64 = 100;
const MAX_TIMEOUT_MS: u64 = 600_000;

/// A parsed, policy-checked base URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub scheme: &'static str,
    /// Host as written, without brackets for IPv6.
    pub host: String,
    pub port: Option<u16>,
    /// Path prefix without a trailing slash (may be empty).
    pub path: String,
    pub loopback: bool,
}

impl Endpoint {
    /// Parses `raw` and applies the transport rule: `https` everywhere,
    /// plain `http` only for loopback hosts. User info, queries and fragments
    /// are refused. Errors never repeat the URL, which may hold a secret.
    pub fn parse(raw: &str) -> Result<Endpoint, ProviderError> {
        let raw = raw.trim();
        let (scheme, rest) = if let Some(r) = strip_prefix_ci(raw, "https://") {
            ("https", r)
        } else if let Some(r) = strip_prefix_ci(raw, "http://") {
            ("http", r)
        } else {
            return Err(unavailable("base_url must start with https:// or http://"));
        };
        if rest.contains(['?', '#']) {
            return Err(unavailable("base_url must not contain a query or fragment"));
        }
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        if authority.contains('@') {
            return Err(unavailable(
                "base_url must not contain user info; supply credentials separately",
            ));
        }
        let (host, port) = split_host_port(authority)?;
        if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(unavailable("base_url has an invalid host"));
        }
        let loopback = is_loopback_host(&host);
        if scheme == "http" && !loopback {
            return Err(unavailable(
                "base_url must use https; plain http is allowed only for loopback hosts",
            ));
        }
        Ok(Endpoint {
            scheme,
            host,
            port,
            path: path.trim_end_matches('/').to_owned(),
            loopback,
        })
    }

    /// `host:port`, with the scheme's default port when none was written.
    pub fn host_port(&self) -> String {
        let port = self
            .port
            .unwrap_or(if self.scheme == "https" { 443 } else { 80 });
        format!("{}:{port}", self.display_host())
    }

    pub fn display_host(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        }
    }

    /// Full URL for `suffix` (which starts with `/`).
    pub fn url(&self, suffix: &str) -> String {
        let port = self.port.map(|p| format!(":{p}")).unwrap_or_default();
        format!(
            "{}://{}{port}{}{suffix}",
            self.scheme,
            self.display_host(),
            self.path
        )
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

fn split_host_port(authority: &str) -> Result<(String, Option<u16>), ProviderError> {
    let bad_port = || unavailable("base_url has an invalid port");
    if let Some(rest) = authority.strip_prefix('[') {
        let end = rest
            .find(']')
            .ok_or_else(|| unavailable("base_url has an invalid IPv6 host"))?;
        let host = &rest[..end];
        if host.parse::<Ipv6Addr>().is_err() {
            return Err(unavailable("base_url has an invalid IPv6 host"));
        }
        let after = &rest[end + 1..];
        let port = match after.strip_prefix(':') {
            Some(p) => Some(p.parse::<u16>().map_err(|_| bad_port())?),
            None if after.is_empty() => None,
            None => return Err(bad_port()),
        };
        return Ok((host.to_owned(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) => {
            let port = port.parse::<u16>().map_err(|_| bad_port())?;
            Ok((host.to_ascii_lowercase(), Some(port)))
        }
        None => Ok((authority.to_ascii_lowercase(), None)),
    }
}

/// `localhost`, 127.0.0.0/8 and `::1` (also IPv4-mapped loopback).
pub(crate) fn is_loopback_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if let Ok(v4) = host.parse::<Ipv4Addr>() {
        return v4.is_loopback();
    }
    if let Ok(v6) = host.parse::<Ipv6Addr>() {
        return v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback());
    }
    false
}

fn unavailable(msg: &str) -> ProviderError {
    ProviderError::Unavailable(msg.to_owned())
}

/// A credential that never shows up in `Debug` output.
#[derive(Clone)]
pub(crate) struct Secret(String);

impl Secret {
    pub fn new(value: String) -> Self {
        Secret(value)
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// Builds an agent for one call. No redirects are followed (a redirect could
/// carry the key elsewhere); loopback endpoints bypass any proxy so local text
/// never transits a proxy.
fn agent(endpoint: &Endpoint, timeout_ms: u64) -> ureq::Agent {
    let timeout = Duration::from_millis(timeout_ms.clamp(MIN_TIMEOUT_MS, MAX_TIMEOUT_MS));
    let mut builder = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent("english-buddy");
    if endpoint.loopback {
        builder = builder.proxy(None);
    }
    builder.build().into()
}

/// POSTs `body` as JSON and returns the parsed JSON of a 2xx reply.
/// Non-2xx statuses map to [`ProviderError`] variants.
pub(crate) fn post_json(
    endpoint: &Endpoint,
    suffix: &str,
    headers: &[(&str, &str)],
    body: &serde_json::Value,
    timeout_ms: u64,
) -> Result<serde_json::Value, ProviderError> {
    let agent = agent(endpoint, timeout_ms);
    let mut request = agent.post(endpoint.url(suffix));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut response = request.send_json(body).map_err(map_transport)?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_string()
        .map_err(map_transport)?;
    match status {
        200..=299 => serde_json::from_str(&text).map_err(|_| {
            ProviderError::InvalidResponse("the response body is not valid JSON".to_owned())
        }),
        401 | 403 => Err(ProviderError::Auth),
        429 => Err(ProviderError::RateLimited),
        _ => Err(ProviderError::Http {
            status,
            excerpt: excerpt(&text),
        }),
    }
}

fn map_transport(err: ureq::Error) -> ProviderError {
    match err {
        ureq::Error::Timeout(_) => ProviderError::Timeout,
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => ProviderError::Timeout,
        ureq::Error::Io(e) => ProviderError::Unavailable(format!("network error: {:?}", e.kind())),
        ureq::Error::HostNotFound => ProviderError::Unavailable("host not found".to_owned()),
        ureq::Error::ConnectionFailed => ProviderError::Unavailable("connection failed".to_owned()),
        ureq::Error::BodyExceedsLimit(_) => {
            ProviderError::InvalidResponse("the response body is too large".to_owned())
        }
        other => ProviderError::Unavailable(truncate_chars(&other.to_string(), EXCERPT_CHARS)),
    }
}

/// The provider's error message (`error.message` in both Anthropic and
/// OpenAI error bodies) or the raw body, single-line, at most 200 characters.
pub(crate) fn excerpt(body: &str) -> String {
    let message = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .and_then(|m| m.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| body.to_owned());
    let single_line: String = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = single_line.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, EXCERPT_CHARS)
}

/// Truncates to at most `max` characters, marking the cut with `…`.
pub(crate) fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_and_loopback_http_are_accepted() {
        // g i v e n
        let inputs = [
            "https://api.example.com/base/",
            "http://127.0.0.1:11434/v1",
            "http://localhost:8080",
            "http://[::1]:9000/v1",
            "http://127.8.9.10",
        ];
        // w h e n
        let parsed: Vec<Endpoint> = inputs.iter().map(|u| Endpoint::parse(u).unwrap()).collect();
        // t h e n
        assert_eq!(parsed[0].url("/x"), "https://api.example.com/base/x");
        assert!(!parsed[0].loopback);
        assert_eq!(parsed[1].host_port(), "127.0.0.1:11434");
        assert!(parsed[1].loopback && parsed[2].loopback && parsed[4].loopback);
        assert_eq!(parsed[3].host_port(), "[::1]:9000");
        assert_eq!(parsed[3].url("/y"), "http://[::1]:9000/v1/y");
    }

    #[test]
    fn remote_http_userinfo_and_junk_are_refused_without_echoing_the_url() {
        // g i v e n
        let inputs = [
            "http://example.com/v1",
            "http://10.0.0.5:11434/v1",
            "https://user:sk-secret@example.com",
            "ftp://example.com",
            "https://example.com/v1?key=sk-secret",
            "https://example.com:99999",
            "https:///nohost",
        ];
        // w h e n
        let errors: Vec<String> = inputs
            .iter()
            .map(|u| Endpoint::parse(u).unwrap_err().to_string())
            .collect();
        // t h e n
        assert!(errors[0].contains("https"), "{errors:?}");
        assert!(
            errors.iter().all(|e| !e.contains("sk-secret")),
            "{errors:?}"
        );
        assert!(
            errors.iter().all(|e| !e.contains("example.com")),
            "{errors:?}"
        );
    }

    #[test]
    fn excerpt_prefers_the_error_message_and_is_bounded() {
        // g i v e n
        let json =
            r#"{"type":"error","error":{"type":"overloaded","message":"Overloaded\nretry"}}"#;
        let long = "x".repeat(1000);
        // w h e n
        let a = excerpt(json);
        let b = excerpt(&long);
        // t h e n
        assert_eq!(a, "Overloaded retry");
        assert_eq!(b.chars().count(), EXCERPT_CHARS);
    }

    #[test]
    fn secrets_are_redacted_in_debug_output() {
        // g i v e n
        let secret = Secret::new("sk-ant-very-secret".into());
        // w h e n
        let shown = format!("{secret:?}");
        // t h e n
        assert!(!shown.contains("very-secret"));
        assert_eq!(secret.expose(), "sk-ant-very-secret");
    }
}
