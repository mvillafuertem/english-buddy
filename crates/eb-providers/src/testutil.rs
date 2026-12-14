//! Test helpers: fixed credentials and a one-shot HTTP server on 127.0.0.1.
//! Tests never touch the network beyond this loopback listener.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread::JoinHandle;
use std::time::Duration;

use crate::provider::CredentialSource;

pub(crate) struct NoCreds;

impl CredentialSource for NoCreds {
    fn anthropic_key(&self) -> Option<String> {
        None
    }
    fn openai_key(&self) -> Option<String> {
        None
    }
}

pub(crate) struct FixedCreds(pub &'static str);

impl CredentialSource for FixedCreds {
    fn anthropic_key(&self) -> Option<String> {
        Some(self.0.to_owned())
    }
    fn openai_key(&self) -> Option<String> {
        Some(self.0.to_owned())
    }
}

/// What the server received.
#[derive(Debug)]
pub(crate) struct Captured {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Captured {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).expect("request body is JSON")
    }
}

/// Serves exactly one request with `status` and `body`, then closes.
/// Returns the base URL (`http://127.0.0.1:port`) and a handle yielding what
/// was received.
pub(crate) fn serve_once(status: u16, body: &str) -> (String, JoinHandle<Captured>) {
    serve_once_delayed(status, body, Duration::ZERO)
}

/// As [`serve_once`], but waits `delay` before answering.
pub(crate) fn serve_once_delayed(
    status: u16,
    body: &str,
    delay: Duration,
) -> (String, JoinHandle<Captured>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let body = body.to_owned();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
        let mut line = String::new();
        reader.read_line(&mut line).expect("request line");
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or_default().to_owned();
        let path = parts.next().unwrap_or_default().to_owned();
        let mut headers = Vec::new();
        loop {
            let mut h = String::new();
            reader.read_line(&mut h).expect("header line");
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
            }
        }
        let find = |name: &str| {
            headers
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        };
        let raw_body = if let Some(len) = find("content-length") {
            let mut buf = vec![0; len.parse().expect("content-length")];
            reader.read_exact(&mut buf).expect("body");
            buf
        } else if find("transfer-encoding").is_some_and(|v| v.contains("chunked")) {
            read_chunked(&mut reader)
        } else {
            Vec::new()
        };
        std::thread::sleep(delay);
        let reason = match status {
            200 => "OK",
            401 => "Unauthorized",
            429 => "Too Many Requests",
            500 => "Internal Server Error",
            _ => "Status",
        };
        let response = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let mut stream = stream;
        // The client may have given up already (timeout tests).
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
        Captured {
            method,
            path,
            headers,
            body: String::from_utf8(raw_body).expect("utf-8 body"),
        }
    });
    (format!("http://{addr}"), handle)
}

fn read_chunked(reader: &mut impl BufRead) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut size = String::new();
        reader.read_line(&mut size).expect("chunk size");
        let size = usize::from_str_radix(size.trim(), 16).expect("hex chunk size");
        let mut chunk = vec![0; size + 2];
        reader.read_exact(&mut chunk).expect("chunk");
        if size == 0 {
            return out;
        }
        out.extend_from_slice(&chunk[..size]);
    }
}
