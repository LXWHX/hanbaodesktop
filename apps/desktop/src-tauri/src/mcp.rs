//! Hanbao Desktop local MCP bridge & `--mcp` stdio server.
//! Inspired by xiaotang-daozai (MIT): stdio child process forwards typed JSON-RPC tool calls
//! over loopback TCP authenticated with a per-session random token.

use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing::warn;

const MAX_FRAME: u64 = 128 * 1024;
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
const SOCKET_TIMEOUT: Duration = Duration::from_secs(3);
const PROTOCOL: &str = "2025-11-25";
const INACTIVE_MSG: &str = "请先启动汉堡桌宠，并在「设置 → AI Agent 联动」中开启「本地 MCP 服务接入」。";

type Outcome = Result<Value, String>;

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "tool", content = "arguments", rename_all = "snake_case")]
pub enum McpToolRequest {
    FocusTimer(FocusArgs),
    HealthReminder(HealthArgs),
    PetStatus(PetArgs),
    ClipboardRecent(ClipboardArgs),
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FocusArgs {
    pub action: FocusAction,
    pub minutes: Option<u32>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusAction {
    Status,
    Start,
    Pause,
    Reset,
    Skip,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HealthArgs {
    pub action: HealthAction,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthAction {
    Status,
    DrinkWater,
    StandUp,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PetArgs {
    pub action: PetAction,
    pub mood: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PetAction {
    Status,
    Emote,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClipboardArgs {
    pub limit: Option<usize>,
    pub query: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Endpoint {
    port: u16,
    token: String,
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    token: String,
    request: McpToolRequest,
}

pub struct McpBridge {
    path: PathBuf,
    address: SocketAddr,
    stopping: Arc<AtomicBool>,
}

impl McpBridge {
    pub fn start(state: Arc<AppState>) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let token = generate_session_token();
        let dir = state.storage.dir().to_path_buf();
        fs::create_dir_all(&dir)?;
        let path = session_file_in(&dir);
        write_session_atomic(&path, &Endpoint {
            port: address.port(),
            token: token.clone(),
        })?;

        let stopping = Arc::new(AtomicBool::new(false));
        let stop_flag = stopping.clone();
        let path_for_err = path.clone();

        std::thread::Builder::new()
            .name("hanbao-mcp-bridge".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop_flag.load(Ordering::Acquire) {
                        break;
                    }
                    if let Ok(stream) = stream {
                        if let Err(err) = handle_bridge_conn(stream, &token, &state) {
                            warn!("MCP bridge connection error: {}", err);
                        }
                    }
                }
            })
            .inspect_err(|_| {
                let _ = fs::remove_file(&path_for_err);
            })?;

        Ok(Self {
            path,
            address,
            stopping,
        })
    }
}

impl Drop for McpBridge {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(50));
        let _ = fs::remove_file(&self.path);
    }
}

fn generate_session_token() -> String {
    let mut out = String::with_capacity(64);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    for i in 0..4u64 {
        let rs = RandomState::new();
        let mut hasher = rs.build_hasher();
        hasher.write_u128(nanos);
        hasher.write_u32(pid);
        hasher.write_u64(i);
        let v = hasher.finish();
        out.push_str(&format!("{:016x}", v));
    }
    out
}

fn write_session_atomic(path: &Path, endpoint: &Endpoint) -> io::Result<()> {
    let bytes = serde_json::to_vec(endpoint)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &bytes)?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

fn default_data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("hanbao")
    } else {
        std::env::temp_dir().join("hanbao")
    }
}

fn session_file_in(dir: &Path) -> PathBuf {
    dir.join("mcp-session.json")
}

fn endpoint_path() -> PathBuf {
    session_file_in(&default_data_dir())
}

fn set_timeouts(stream: &TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(SOCKET_TIMEOUT))?;
    stream.set_write_timeout(Some(SOCKET_TIMEOUT))
}

fn read_frame(reader: &mut impl BufRead, bytes: &mut Vec<u8>) -> io::Result<bool> {
    bytes.clear();
    let size = reader.take(MAX_FRAME + 1).read_until(b'\n', bytes)?;
    if size as u64 > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "MCP 消息过长"));
    }
    Ok(size != 0)
}

fn write_frame(writer: &mut impl Write, payload: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, payload)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn handle_bridge_conn(
    mut stream: TcpStream,
    token: &str,
    state: &Arc<AppState>,
) -> io::Result<()> {
    set_timeouts(&stream)?;
    let mut bytes = Vec::new();
    if !read_frame(&mut BufReader::new(&mut stream), &mut bytes)? {
        return Ok(());
    }
    let envelope: Envelope = serde_json::from_slice(&bytes)?;
    if envelope.token != token {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "本机 MCP 凭据无效",
        ));
    }

    let (tx, rx) = mpsc::channel();
    let state_clone = state.clone();
    std::thread::Builder::new()
        .name("hanbao-mcp-exec".into())
        .spawn(move || {
            let outcome = handle_request(&state_clone, envelope.request);
            let _ = tx.send(outcome);
        })?;

    let response = rx
        .recv_timeout(CALL_TIMEOUT)
        .unwrap_or_else(|_| Err("汉堡桌宠响应超时，请重试。".to_string()));
    write_frame(&mut stream, &response)
}

pub fn handle_request(state: &Arc<AppState>, request: McpToolRequest) -> Outcome {
    let mcp_enabled = state
        .config
        .lock()
        .map(|c| c.general.mcp_enabled)
        .unwrap_or(false);
    if !mcp_enabled {
        return Err("本地 MCP 服务已关闭。".to_string());
    }

    match request {
        McpToolRequest::FocusTimer(args) => handle_focus_tool(state, args),
        McpToolRequest::HealthReminder(args) => handle_health_tool(state, args),
        McpToolRequest::PetStatus(args) => handle_pet_tool(state, args),
        McpToolRequest::ClipboardRecent(args) => handle_clipboard_tool(state, args),
    }
}

fn is_module_enabled(state: &Arc<AppState>, id: &str) -> bool {
    state
        .config
        .lock()
        .ok()
        .and_then(|c| c.modules.get(id).map(|m| m.enabled))
        .unwrap_or(false)
}

fn handle_focus_tool(state: &Arc<AppState>, args: FocusArgs) -> Outcome {
    if !is_module_enabled(state, "pomodoro-focus") {
        return Err("「番茄专注」模块尚未开启，请先在汉堡桌宠中启用该模块。".to_string());
    }
    if let Some(mins) = args.minutes {
        if args.action != FocusAction::Start || !(1..=180).contains(&mins) {
            return Err("仅 start 可带 minutes，范围为 1–180。".to_string());
        }
        state
            .pomodoro_mod
            .apply_action(&state.module_ctx, "set_durations", Some(mins), None)?;
        state
            .pomodoro_mod
            .apply_action(&state.module_ctx, "reset", None, None)?;
    }
    match args.action {
        FocusAction::Status => {}
        FocusAction::Start => {
            state
                .pomodoro_mod
                .apply_action(&state.module_ctx, "start", None, None)?;
        }
        FocusAction::Pause => {
            state
                .pomodoro_mod
                .apply_action(&state.module_ctx, "pause", None, None)?;
        }
        FocusAction::Reset => {
            state
                .pomodoro_mod
                .apply_action(&state.module_ctx, "reset", None, None)?;
        }
        FocusAction::Skip => {
            state
                .pomodoro_mod
                .apply_action(&state.module_ctx, "skip", None, None)?;
        }
    }
    let snap = state.snapshot();
    Ok(snap
        .module_data
        .get("pomodoro-focus")
        .cloned()
        .unwrap_or_else(|| json!({ "status": "ok" })))
}

fn handle_health_tool(state: &Arc<AppState>, args: HealthArgs) -> Outcome {
    if !is_module_enabled(state, "health-reminder") {
        return Err("「喝水与久坐提醒」模块尚未开启，请先在汉堡桌宠中启用该模块。".to_string());
    }
    let action_name = match args.action {
        HealthAction::Status => None,
        HealthAction::DrinkWater => Some("drink_water"),
        HealthAction::StandUp => Some("stand_up"),
    };
    if let Some(act) = action_name {
        state.health_mod.apply_action(
            &state.module_ctx,
            act,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )?;
    }
    let snap = state.snapshot();
    Ok(snap
        .module_data
        .get("health-reminder")
        .cloned()
        .unwrap_or_else(|| json!({ "status": "ok" })))
}

fn handle_pet_tool(state: &Arc<AppState>, args: PetArgs) -> Outcome {
    if args.action == PetAction::Emote {
        let mood = args
            .mood
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("happy");
        let allowed = [
            "happy", "excited", "proud", "curious", "alerting", "sending", "receiving",
            "thinking", "working",
        ];
        if !allowed.contains(&mood) {
            return Err(format!("不支持的宠物心情 `{mood}`，可选: {}", allowed.join(", ")));
        }
        state.module_ctx.trigger_transient_mood(mood);
    }

    let snap = state.snapshot();
    let enabled_modules: Vec<String> = snap
        .modules
        .iter()
        .filter(|m| m.enabled)
        .map(|m| m.manifest.id.clone())
        .collect();
    Ok(json!({
        "mood": snap.mood,
        "form": snap.form,
        "docked": snap.docked,
        "pet_visible": snap.pet_visible,
        "enabled_modules": enabled_modules,
        "sysinfo": snap.module_data.get("sysinfo"),
        "weather": snap.module_data.get("weather"),
        "wireless_battery": snap.module_data.get("wireless-battery"),
        "pomodoro": snap.module_data.get("pomodoro-focus"),
    }))
}

fn handle_clipboard_tool(state: &Arc<AppState>, args: ClipboardArgs) -> Outcome {
    if !is_module_enabled(state, "clipboard-shelf") {
        return Err("「剪贴板与暂存架」模块尚未开启。".to_string());
    }
    let db = state
        .module_ctx
        .history_db
        .as_ref()
        .ok_or_else(|| "历史数据库不可用".to_string())?;
    let limit = args.limit.unwrap_or(5).clamp(1, 10);
    let query = args.query.as_deref().unwrap_or("").trim();
    let items = db
        .list_clipboard_items(query, limit)
        .map_err(|e| e.to_string())?;
    let entries: Vec<Value> = items
        .into_iter()
        .map(|item| {
            json!({
                "id": item.id,
                "kind": item.kind,
                "preview": item.preview,
                "pinned": item.pinned,
                "updated_at_ms": item.updated_at_ms,
            })
        })
        .collect();
    Ok(json!({
        "count": entries.len(),
        "items": entries,
    }))
}

fn call_hanbao(request: McpToolRequest) -> Outcome {
    fn send(request: McpToolRequest) -> io::Result<Outcome> {
        let endpoint: Endpoint =
            serde_json::from_reader(fs::File::open(endpoint_path())?.take(4096))?;
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port));
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(300))?;
        set_timeouts(&stream)?;
        write_frame(
            &mut stream,
            &Envelope {
                token: endpoint.token,
                request,
            },
        )?;
        let mut bytes = Vec::new();
        read_frame(&mut BufReader::new(stream), &mut bytes)?;
        Ok(serde_json::from_slice(&bytes)?)
    }
    send(request).unwrap_or_else(|_| Err(INACTIVE_MSG.to_string()))
}

pub fn client_config_snippet(codex: bool) -> String {
    let path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("hanbao-desktop.exe"));
    let path_str = path.to_string_lossy();
    if codex {
        format!(
            "[mcp_servers.hanbao]\ncommand = {}\nargs = [\"--mcp\"]\n",
            json!(path_str)
        )
    } else {
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "hanbao": {
                    "command": path_str,
                    "args": ["--mcp"]
                }
            }
        }))
        .unwrap_or_default()
    }
}

fn tool_list() -> Value {
    json!({
        "tools": [
            {
                "name": "focus_timer",
                "description": "查看、开始/继续、暂停、重置或跳过汉堡桌宠的番茄专注计时器。start 可指定 minutes (1-180) 开启一轮新专注。",
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["action"],
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "start", "pause", "reset", "skip"] },
                        "minutes": { "type": "integer", "minimum": 1, "maximum": 180, "description": "可选，仅用于 start" }
                    }
                },
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
            },
            {
                "name": "health_reminder",
                "description": "查询汉堡桌宠的喝水/久坐健康提醒状态，或打卡记录喝水/起身活动。",
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["action"],
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "drink_water", "stand_up"] }
                    }
                },
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
            },
            {
                "name": "pet_status",
                "description": "查询汉堡桌宠当前姿态、系统监控、天气、无线设备电量摘要，或触发桌宠一次性心情反应。",
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["action"],
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "emote"] },
                        "mood": { "type": "string", "description": "action 为 emote 时可选：happy / excited / proud / curious / alerting / thinking / working" }
                    }
                },
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
            },
            {
                "name": "clipboard_recent",
                "description": "查询汉堡桌宠近期剪贴板文本预览（不含敏感 API 密钥，最多返回 10 条）。",
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "limit": { "type": "integer", "minimum": 1, "maximum": 10 },
                        "query": { "type": "string", "description": "可选过滤关键词" }
                    }
                },
                "annotations": { "readOnlyHint": true, "openWorldHint": false }
            }
        ]
    })
}

fn tool_call(params: &Value, dispatch: impl FnOnce(McpToolRequest) -> Outcome) -> Value {
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let parsed = match params["name"].as_str() {
        Some("focus_timer") => serde_json::from_value(args).map(McpToolRequest::FocusTimer),
        Some("health_reminder") => serde_json::from_value(args).map(McpToolRequest::HealthReminder),
        Some("pet_status") => serde_json::from_value(args).map(McpToolRequest::PetStatus),
        Some("clipboard_recent") => serde_json::from_value(args).map(McpToolRequest::ClipboardRecent),
        _ => return json!({ "content": [{ "type": "text", "text": "未知的汉堡桌宠工具。" }], "isError": true }),
    };
    let outcome = parsed
        .map_err(|_| "工具参数无效，请核对参数名、值和类型。".to_string())
        .and_then(dispatch);
    match outcome {
        Ok(value) => json!({
            "content": [{ "type": "text", "text": value.to_string() }],
            "structuredContent": value
        }),
        Err(message) => json!({
            "content": [{ "type": "text", "text": message }],
            "isError": true
        }),
    }
}

#[derive(Default)]
struct Session {
    negotiated: bool,
    ready: bool,
}

impl Session {
    fn message(&mut self, bytes: &[u8], dispatch: impl FnOnce(McpToolRequest) -> Outcome) -> Option<Value> {
        let error = |id, code, message| {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
        };
        let Ok(message) = serde_json::from_slice::<Value>(bytes) else {
            return Some(error(Value::Null, -32700, "Parse error"));
        };
        let id = message.get("id").cloned();
        let method = message["method"].as_str();
        if message["jsonrpc"] != "2.0"
            || method.is_none()
            || id
                .as_ref()
                .is_some_and(|id| !id.is_string() && id.as_i64().is_none() && id.as_u64().is_none())
        {
            return Some(error(Value::Null, -32600, "Invalid request"));
        }
        let method = method.unwrap();
        let Some(id) = id else {
            if self.negotiated && method == "notifications/initialized" {
                self.ready = true;
            }
            return None;
        };
        let result = match method {
            "initialize" => {
                let Some(version) = message["params"]["protocolVersion"].as_str() else {
                    return Some(error(id, -32602, "Missing protocol version"));
                };
                self.negotiated = true;
                let version = match version {
                    "2024-11-05" | "2025-03-26" | "2025-06-18" | PROTOCOL => version,
                    _ => PROTOCOL,
                };
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "hanbao-desktop",
                        "title": "汉堡桌宠",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                })
            }
            "ping" => json!({}),
            "tools/list" if self.ready => tool_list(),
            "tools/call" if self.ready => tool_call(&message["params"], dispatch),
            "tools/list" | "tools/call" => {
                return Some(error(id, -32002, "Server not initialized"));
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }
}

pub fn run_stdio() -> io::Result<()> {
    let mut input = BufReader::new(io::stdin().lock());
    let mut output = io::stdout().lock();
    let mut session = Session::default();
    let mut bytes = Vec::new();
    while read_frame(&mut input, &mut bytes)? {
        if let Some(reply) = session.message(&bytes, call_hanbao) {
            write_frame(&mut output, &reply)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdio_negotiates_and_routes_valid_tools() {
        let mut session = Session::default();
        let rejected = session
            .message(
                br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
                |_| unreachable!(),
            )
            .unwrap();
        assert_eq!(rejected["error"]["code"], -32002);

        let initialize = session
            .message(
                br#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
                |_| unreachable!(),
            )
            .unwrap();
        assert_eq!(initialize["result"]["protocolVersion"], "2025-06-18");

        assert!(session
            .message(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                |_| unreachable!(),
            )
            .is_none());

        let list = session
            .message(
                br#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
                |_| unreachable!(),
            )
            .unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 4);

        let call = session
            .message(
                br#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"focus_timer","arguments":{"action":"start","minutes":25}}}"#,
                |req| {
                    assert!(matches!(
                        req,
                        McpToolRequest::FocusTimer(FocusArgs {
                            action: FocusAction::Start,
                            minutes: Some(25)
                        })
                    ));
                    Ok(json!({ "running": true }))
                },
            )
            .unwrap();
        assert_eq!(call["result"]["structuredContent"]["running"], true);

        let invalid = session
            .message(
                br#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"focus_timer","arguments":{"action":"invalid"}}}"#,
                |_| unreachable!(),
            )
            .unwrap();
        assert_eq!(invalid["result"]["isError"], true);
    }

    #[test]
    fn generates_codex_and_json_client_snippets() {
        let toml = client_config_snippet(true);
        assert!(toml.contains("[mcp_servers.hanbao]"));
        assert!(toml.contains("\"--mcp\""));

        let json_str = client_config_snippet(false);
        let val: Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(val["mcpServers"]["hanbao"]["args"][0], "--mcp");
    }
}
