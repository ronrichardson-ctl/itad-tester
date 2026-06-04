//! Single-attempt HTTP POST. Failure is recorded but never aborts the submit
//! flow — local write is the durable record.

use itad_core::ResultDocument;
use thiserror::Error;

use crate::config::{ApiAuth, ApiConfig};

#[derive(Debug, Error)]
pub enum RemoteError {
    #[error("no API endpoint configured")]
    NoApiConfigured,
    #[error("no network link available")]
    NotConnected,
    #[error("HTTP error: {0}")]
    Http(String),
    #[error("response status {0}: {1}")]
    Status(u16, String),
}

pub fn post_remote(doc: &ResultDocument, api: &ApiConfig) -> Result<(), RemoteError> {
    let agent = ureq::AgentBuilder::new()
        .timeout(api.timeout())
        .build();
    let mut req = agent
        .post(&api.url)
        .set("content-type", "application/json")
        .set("accept", "application/json");
    match &api.auth {
        ApiAuth::Bearer { token } => {
            req = req.set("authorization", &format!("Bearer {token}"));
        }
        ApiAuth::Basic { user, password } => {
            use base64::engine::general_purpose::STANDARD;
            use base64::Engine;
            let creds = STANDARD.encode(format!("{user}:{password}"));
            req = req.set("authorization", &format!("Basic {creds}"));
        }
        ApiAuth::None => {}
    }
    match req.send_json(doc) {
        Ok(resp) => {
            let code = resp.status();
            if (200..300).contains(&code) {
                Ok(())
            } else {
                let body = resp.into_string().unwrap_or_default();
                Err(RemoteError::Status(code, body))
            }
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(RemoteError::Status(code, body))
        }
        Err(e) => Err(RemoteError::Http(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use itad_core::{AgentMeta, IdConfidence, IdKind, IdSource, Inventory, SchemaVersion, UnitId, Verdict};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;
    use uuid::Uuid;

    fn doc() -> ResultDocument {
        ResultDocument {
            schema_version: SchemaVersion::default(),
            run_uuid: Uuid::new_v4(),
            agent: AgentMeta { name: "t".into(), version: "0".into(), iso_build: None },
            technician: None,
            started_at: Utc::now(),
            finished_at: Utc::now(),
            unit_id: UnitId {
                canonical: "X".into(),
                sources: vec![IdSource {
                    kind: IdKind::BiosSerial,
                    value: "X".into(),
                    confidence: IdConfidence::High,
                }],
                manually_overridden: false,
            },
            inventory: Inventory::default(),
            tests: vec![],
            issues: vec![],
            verdict: Verdict::Pass,
        }
    }

    /// One-shot HTTP/1.0 mock server. Sends `status` line and a tiny body. Returns
    /// the captured request body via the channel.
    fn mock_server(status: &'static str, body: &'static str) -> (u16, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel::<String>();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut content_length = 0usize;
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() { break; }
                    if line == "\r\n" || line.is_empty() { break; }
                    headers.push_str(&line);
                    let lower = line.to_ascii_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        content_length = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body_buf = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body_buf);
                let _ = tx.send(String::from_utf8_lossy(&body_buf).into_owned());
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}",
                    len = body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (port, rx)
    }

    #[test]
    fn posts_with_bearer_token() {
        let (port, rx) = mock_server("200 OK", "{}");
        let api = ApiConfig {
            url: format!("http://127.0.0.1:{port}/api/results"),
            auth: ApiAuth::Bearer { token: "secrettoken".into() },
            timeout_ms: 2000,
        };
        post_remote(&doc(), &api).unwrap();
        let body = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(body.contains("\"unit_id\""), "body was: {body}");
    }

    #[test]
    fn non_2xx_returns_status_error() {
        let (port, _rx) = mock_server("503 Service Unavailable", "down");
        let api = ApiConfig {
            url: format!("http://127.0.0.1:{port}/api/results"),
            auth: ApiAuth::None,
            timeout_ms: 2000,
        };
        let err = post_remote(&doc(), &api).unwrap_err();
        match err {
            RemoteError::Status(503, body) => assert!(body.contains("down")),
            other => panic!("unexpected error: {other:?}"),
        }
    }
}
