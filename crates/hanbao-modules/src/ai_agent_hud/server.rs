use hanbao_core::AgentKind;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 512 * 1024;
const APPROVAL_TIMEOUT_SECS: u64 = 115;

#[derive(Debug, Clone)]
pub struct ApprovalDecision {
    pub allow: bool,
    pub reason: Option<String>,
}

pub trait HudBridgeHandler: Send + Sync + 'static {
    fn handle_event_json(&self, body: Value);
    fn register_approval(
        &self,
        body: Value,
    ) -> Option<(String, AgentKind, oneshot::Receiver<ApprovalDecision>)>;
    fn expire_approval(&self, approval_id: &str);
    fn health_json(&self) -> Value;
}

pub fn format_approval_response(agent: AgentKind, decision: &ApprovalDecision) -> Value {
    let behavior = if decision.allow { "allow" } else { "deny" };
    match agent {
        AgentKind::ClaudeCode
        | AgentKind::Codex
        | AgentKind::Workbuddy
        | AgentKind::Codebuddy
        | AgentKind::QwenCode => {
            if decision.allow {
                json!({
                    "hookSpecificOutput": {
                        "hookEventName": "PermissionRequest",
                        "decision": {
                            "behavior": "allow"
                        }
                    }
                })
            } else {
                json!({
                    "hookSpecificOutput": {
                        "hookEventName": "PermissionRequest",
                        "decision": {
                            "behavior": "deny",
                            "message": decision.reason.as_deref().unwrap_or("用户在汉堡桌宠中拒绝了该操作")
                        }
                    }
                })
            }
        }
        AgentKind::Agy => json!({
            "decision": behavior,
            "reason": decision.reason.as_deref().unwrap_or(if decision.allow {
                "用户在汉堡桌宠中允许了该操作"
            } else {
                "用户在汉堡桌宠中拒绝了该操作"
            }),
        }),
        AgentKind::Cursor => json!({
            "permission": behavior,
            "user_message": decision.reason.as_deref().unwrap_or(if decision.allow { "allowed" } else { "denied by user" }),
        }),
        _ => json!({
            "decision": behavior,
            "allow": decision.allow,
            "reason": decision.reason.as_deref().unwrap_or(if decision.allow { "allowed" } else { "denied by user" }),
        }),
    }
}

pub async fn bind_loopback(preferred_port: u16) -> Result<(TcpListener, u16), String> {
    if preferred_port > 0 {
        for attempt in 0..3 {
            if let Ok(listener) = TcpListener::bind(("127.0.0.1", preferred_port)).await {
                let port = listener
                    .local_addr()
                    .map(|a| a.port())
                    .unwrap_or(preferred_port);
                return Ok((listener, port));
            }
            if attempt < 2 {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| format!("绑定本地监听端口失败: {e}"))?;
    let port = listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| format!("读取本地端口失败: {e}"))?;
    Ok((listener, port))
}

pub async fn run_http_server(
    listener: TcpListener,
    handler: Arc<dyn HudBridgeHandler>,
    cancel: CancellationToken,
) {
    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                break;
            }
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _)) => {
                        let h = handler.clone();
                        let c = cancel.clone();
                        tokio::spawn(async move {
                            handle_connection(stream, h, c).await;
                        });
                    }
                    Err(_) => break,
                }
            }
        }
    }
}

async fn handle_connection<S>(
    mut stream: S,
    handler: Arc<dyn HudBridgeHandler>,
    cancel: CancellationToken,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let Ok((method, path, body_bytes)) = read_http_request(&mut stream).await else {
        let _ = write_http_response(&mut stream, 400, "Bad Request", &json!({"error": "bad request"})).await;
        return;
    };

    let clean_path = path.split('?').next().unwrap_or(&path);
    match (method.as_str(), clean_path) {
        ("GET", "/health") => {
            let payload = handler.health_json();
            let _ = write_http_response(&mut stream, 200, "OK", &payload).await;
        }
        ("POST", "/event") => {
            let val = serde_json::from_slice::<Value>(&body_bytes).unwrap_or(Value::Null);
            if !val.is_null() {
                handler.handle_event_json(val);
            }
            let _ = write_http_response(&mut stream, 200, "OK", &json!({"ok": true})).await;
        }
        ("POST", "/approval") => {
            let val = serde_json::from_slice::<Value>(&body_bytes).unwrap_or(Value::Null);
            let Some((approval_id, agent, rx)) = handler.register_approval(val) else {
                let _ = write_http_response(&mut stream, 200, "OK", &json!({})).await;
                return;
            };
            let reply = tokio::select! {
                res = rx => {
                    match res {
                        Ok(decision) => format_approval_response(agent, &decision),
                        Err(_) => json!({}),
                    }
                }
                _ = tokio::time::sleep(Duration::from_secs(APPROVAL_TIMEOUT_SECS)) => {
                    handler.expire_approval(&approval_id);
                    json!({})
                }
                _ = cancel.cancelled() => {
                    handler.expire_approval(&approval_id);
                    json!({})
                }
            };
            let _ = write_http_response(&mut stream, 200, "OK", &reply).await;
        }
        _ => {
            let _ = write_http_response(&mut stream, 404, "Not Found", &json!({"error": "not found"})).await;
        }
    }
}

async fn read_http_request<S>(stream: &mut S) -> Result<(String, String, Vec<u8>), ()>
where
    S: AsyncRead + Unpin,
{
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk))
            .await
            .map_err(|_| ())?
            .map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(());
        }
    };

    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_str.split("\r\n");
    let request_line = lines.next().ok_or(())?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or(())?.to_ascii_uppercase();
    let path = parts.next().ok_or(())?.to_string();

    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = val.trim().parse::<usize>().map_err(|_| ())?;
            }
        }
    }
    if content_length > MAX_BODY_BYTES {
        return Err(());
    }

    let body_start = header_end + 4;
    let mut body = buf[body_start..].to_vec();
    while body.len() < content_length {
        let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk))
            .await
            .map_err(|_| ())?
            .map_err(|_| ())?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
        if body.len() > MAX_BODY_BYTES {
            return Err(());
        }
    }
    body.truncate(content_length);
    Ok((method, path, body))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn write_http_response<S>(
    stream: &mut S,
    status: u16,
    reason: &str,
    body: &Value,
) -> std::io::Result<()>
where
    S: AsyncWrite + Unpin,
{
    let json_bytes = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        json_bytes.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(&json_bytes).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct TestHandler {
        events: Mutex<Vec<Value>>,
        waiter: Mutex<Option<(String, oneshot::Sender<ApprovalDecision>)>>,
    }

    impl HudBridgeHandler for TestHandler {
        fn handle_event_json(&self, body: Value) {
            self.events.lock().unwrap().push(body);
        }

        fn register_approval(
            &self,
            _body: Value,
        ) -> Option<(String, AgentKind, oneshot::Receiver<ApprovalDecision>)> {
            let (tx, rx) = oneshot::channel();
            let id = "apr-1".to_string();
            *self.waiter.lock().unwrap() = Some((id.clone(), tx));
            Some((id, AgentKind::ClaudeCode, rx))
        }

        fn expire_approval(&self, _approval_id: &str) {}

        fn health_json(&self) -> Value {
            json!({ "ok": true })
        }
    }

    async fn send_duplex_http(
        handler: Arc<TestHandler>,
        cancel: CancellationToken,
        req: &str,
    ) -> String {
        let (mut client, server) = tokio::io::duplex(8192);
        let h = handler.clone();
        let c = cancel.clone();
        let srv = tokio::spawn(async move {
            handle_connection(server, h, c).await;
        });
        client.write_all(req.as_bytes()).await.unwrap();
        client.flush().await.unwrap();
        let mut resp = Vec::new();
        client.read_to_end(&mut resp).await.unwrap();
        let _ = srv.await;
        String::from_utf8_lossy(&resp).to_string()
    }

    #[tokio::test]
    async fn server_handles_health_event_and_approval_roundtrip() {
        let handler = Arc::new(TestHandler {
            events: Mutex::new(Vec::new()),
            waiter: Mutex::new(None),
        });
        let cancel = CancellationToken::new();

        let health = send_duplex_http(
            handler.clone(),
            cancel.clone(),
            "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(health.contains("200 OK"));
        assert!(health.contains("\"ok\":true"));

        let ev_body = r#"{"agent":"claude_code","event_name":"PreToolUse"}"#;
        let ev_req = format!(
            "POST /event HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            ev_body.len(),
            ev_body
        );
        let ev_resp = send_duplex_http(handler.clone(), cancel.clone(), &ev_req).await;
        assert!(ev_resp.contains("200 OK"));
        assert_eq!(handler.events.lock().unwrap().len(), 1);

        let apr_body = r#"{"agent":"claude_code","tool_name":"Bash"}"#;
        let apr_req = format!(
            "POST /approval HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            apr_body.len(),
            apr_body
        );
        let h_for_client = handler.clone();
        let c_for_client = cancel.clone();
        let apr_client =
            tokio::spawn(async move { send_duplex_http(h_for_client, c_for_client, &apr_req).await });

        tokio::time::sleep(Duration::from_millis(30)).await;
        if let Some((_, tx)) = handler.waiter.lock().unwrap().take() {
            let _ = tx.send(ApprovalDecision {
                allow: true,
                reason: None,
            });
        }

        let apr_resp = apr_client.await.unwrap();
        assert!(apr_resp.contains("\"behavior\":\"allow\""));

        cancel.cancel();
    }

    #[test]
    fn agy_approval_response_uses_strict_protojson_fields() {
        let allow_json = format_approval_response(
            AgentKind::Agy,
            &ApprovalDecision {
                allow: true,
                reason: None,
            },
        );
        assert_eq!(allow_json["decision"], "allow");
        assert!(allow_json.get("reason").and_then(|v| v.as_str()).is_some());
        assert!(allow_json.get("allow").is_none());

        let deny_json = format_approval_response(
            AgentKind::Agy,
            &ApprovalDecision {
                allow: false,
                reason: Some("blocked".to_string()),
            },
        );
        assert_eq!(deny_json["decision"], "deny");
        assert_eq!(deny_json["reason"], "blocked");
        assert!(deny_json.get("allow").is_none());
    }

    #[test]
    fn claude_compatible_permission_request_responses_use_hookspecificoutput() {
        for agent in [
            AgentKind::Codex,
            AgentKind::Workbuddy,
            AgentKind::Codebuddy,
            AgentKind::QwenCode,
        ] {
            let allow_json = format_approval_response(
                agent,
                &ApprovalDecision {
                    allow: true,
                    reason: None,
                },
            );
            assert_eq!(
                allow_json["hookSpecificOutput"]["hookEventName"],
                "PermissionRequest",
                "{agent:?}"
            );
            assert_eq!(
                allow_json["hookSpecificOutput"]["decision"]["behavior"],
                "allow",
                "{agent:?}"
            );

            let deny_json = format_approval_response(
                agent,
                &ApprovalDecision {
                    allow: false,
                    reason: Some("blocked".to_string()),
                },
            );
            assert_eq!(
                deny_json["hookSpecificOutput"]["decision"]["behavior"],
                "deny",
                "{agent:?}"
            );
            assert_eq!(
                deny_json["hookSpecificOutput"]["decision"]["message"],
                "blocked",
                "{agent:?}"
            );
        }
    }
}
