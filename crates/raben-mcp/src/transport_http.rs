//! Loopback-only HTTP transport enforcing random Bearer token, `Origin`, and `Host`
//! validation against DNS rebinding (Contract 02 §2.1, ADR-0010).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

use raben_core::error::{ErrorCode, RabenError};
use serde_json::Value;

use crate::server::McpServer;

#[derive(Debug, Clone)]
pub struct HttpBindConfig {
    pub host: String,
    pub port: u16,
    pub bearer_token: String,
    pub allowed_origins: Vec<String>,
}

pub fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "::1" | "[::1]" | "localhost")
}

/// Validate bind address, Bearer token, `Origin`, and `Host` headers.
pub fn validate_http_headers(
    auth: Option<&str>,
    origin: Option<&str>,
    host: Option<&str>,
    cfg: &HttpBindConfig,
) -> Result<(), (u16, RabenError)> {
    let expected_auth = format!("Bearer {}", cfg.bearer_token);
    if auth != Some(expected_auth.as_str()) {
        return Err((
            401,
            RabenError::new(
                ErrorCode::ERR_IPC_UNAUTHORIZED,
                "missing or invalid Bearer token",
            ),
        ));
    }

    let Some(origin_val) = origin else {
        return Err((
            403,
            RabenError::new(
                ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN,
                "missing Origin header",
            ),
        ));
    };
    if !cfg.allowed_origins.iter().any(|o| o == origin_val) {
        return Err((
            403,
            RabenError::new(
                ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN,
                format!("Origin '{origin_val}' is not allowed"),
            ),
        ));
    }

    let Some(host_val) = host else {
        return Err((
            403,
            RabenError::new(ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN, "missing Host header"),
        ));
    };
    let ok_host = host_val == format!("127.0.0.1:{}", cfg.port)
        || host_val == format!("localhost:{}", cfg.port)
        || host_val == format!("[::1]:{}", cfg.port);
    if !ok_host {
        return Err((
            403,
            RabenError::new(
                ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN,
                format!("forbidden Host header: {host_val}"),
            ),
        ));
    }

    Ok(())
}

/// Bind a loopback-only HTTP listener (rejects non-loopback addresses immediately).
pub fn bind_loopback(cfg: &HttpBindConfig) -> Result<TcpListener, RabenError> {
    if !is_loopback_host(&cfg.host) {
        return Err(RabenError::new(
            ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN,
            format!(
                "HTTP transport only binds loopback hosts, refused: {}",
                cfg.host
            ),
        ));
    }
    let addr = if cfg.host == "::1" {
        format!("[::1]:{}", cfg.port)
    } else {
        format!("{}:{}", cfg.host, cfg.port)
    };
    TcpListener::bind(&addr).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN,
            format!("failed to bind {addr}: {e}"),
        )
    })
}

pub fn run_http(server: &mut McpServer, cfg: &HttpBindConfig) -> Result<(), RabenError> {
    let listener = bind_loopback(cfg)?;
    for stream in listener.incoming().flatten() {
        let mut reader = BufReader::new(&stream);
        let mut first_line = String::new();
        if reader.read_line(&mut first_line).is_err() || first_line.is_empty() {
            continue;
        }
        let mut auth = None;
        let mut origin = None;
        let mut host = None;
        let mut content_length = 0usize;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_string();
                match key.as_str() {
                    "authorization" => auth = Some(val),
                    "origin" => origin = Some(val),
                    "host" => host = Some(val),
                    "content-length" => content_length = val.parse().unwrap_or(0),
                    _ => {}
                }
            }
        }
        let mut body = vec![0u8; content_length];
        let _ = reader.read_exact(&mut body);
        let mut writer = &stream;

        if let Err((status, err)) =
            validate_http_headers(auth.as_deref(), origin.as_deref(), host.as_deref(), cfg)
        {
            let payload = serde_json::to_string(&err.to_envelope()).unwrap_or_default();
            let _ = write!(
                writer,
                "HTTP/1.1 {status} Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
                payload.len()
            );
            continue;
        }

        let resp_body = match serde_json::from_slice::<Value>(&body) {
            Ok(req) => {
                let resp = server.handle_json_rpc(req);
                // Drain queued progress notifications so HTTP sessions never accumulate them.
                let _ = server.drain_notifications();
                resp.map(|v| serde_json::to_string(&v).unwrap_or_default())
                    .unwrap_or_else(|| "{}".to_string())
            }
            Err(_) => "{}".to_string(),
        };
        let _ = write!(
            writer,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{resp_body}",
            resp_body.len()
        );
    }
    Ok(())
}
