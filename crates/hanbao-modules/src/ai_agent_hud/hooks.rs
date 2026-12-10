use crate::ai_quota::common::atomic_write_bytes;
use hanbao_core::{AgentIntegrationStatusDto, AgentKind};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const BRIDGE_SCRIPT_NAME: &str = "hanbao-agent-hook.ps1";
pub const PORT_FILE_NAME: &str = "agent-hud-port.txt";

pub fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

pub fn port_file_path(storage_dir: &Path) -> PathBuf {
    storage_dir.join(PORT_FILE_NAME)
}

pub fn bridge_script_path(storage_dir: &Path) -> PathBuf {
    storage_dir.join("hooks").join(BRIDGE_SCRIPT_NAME)
}

/// Write the lightweight PowerShell 5.1 hook bridge script used by Claude Code, Codex, and agy.
/// Always fails open (exits 0 quickly) if Hanbao is closed or unreachable so CLI sessions never hang.
pub fn write_hook_bridge_script(storage_dir: &Path) -> Result<PathBuf, String> {
    let script_path = bridge_script_path(storage_dir);
    let port_file = port_file_path(storage_dir)
        .to_string_lossy()
        .replace('\'', "''");

    let ps = format!(
        r#"param(
  [string]$Agent = "custom",
  [string]$Event = "event",
  [switch]$Approval
)
$ErrorActionPreference = 'SilentlyContinue'
function Exit-Hook([string]$OutText = '') {{
  if ($OutText) {{
    [Console]::Out.Write($OutText)
  }} elseif ($Agent -eq 'agy' -and -not $Approval) {{
    [Console]::Out.Write('{{}}')
  }}
  exit 0
}}

$portFile = '{port_file}'
if (-not (Test-Path -LiteralPath $portFile)) {{ Exit-Hook }}
$portText = [System.IO.File]::ReadAllText($portFile).Trim()
$port = 0
if (-not [int]::TryParse($portText, [ref]$port) -or $port -le 0) {{ Exit-Hook }}

$rawText = ''
try {{
  $rawText = [Console]::In.ReadToEnd()
}} catch {{}}

$rawObj = $null
if ($rawText -and $rawText.Trim().Length -gt 0) {{
  try {{
    $rawObj = $rawText | ConvertFrom-Json
  }} catch {{
    $rawObj = $rawText
  }}
}}

$payloadObj = @{{
  agent = $Agent
  event_name = $Event
  wt_session = $env:WT_SESSION
  term_session = $env:TERM_SESSION_ID
  raw = $rawObj
}}
$body = $payloadObj | ConvertTo-Json -Depth 12 -Compress
if (-not $body) {{ Exit-Hook }}

$endpoint = if ($Approval) {{ "http://127.0.0.1:$port/approval" }} else {{ "http://127.0.0.1:$port/event" }}
$timeoutMs = if ($Approval) {{ 120000 }} else {{ 1500 }}

try {{
  $req = [System.Net.HttpWebRequest]::Create($endpoint)
  $req.Method = 'POST'
  $req.ContentType = 'application/json; charset=utf-8'
  $req.Timeout = $timeoutMs
  $req.ReadWriteTimeout = $timeoutMs
  $bytes = [System.Text.Encoding]::UTF8.GetBytes($body)
  $req.ContentLength = $bytes.Length
  $reqStream = $req.GetRequestStream()
  $reqStream.Write($bytes, 0, $bytes.Length)
  $reqStream.Close()

  $resp = $req.GetResponse()
  $reader = New-Object System.IO.StreamReader($resp.GetResponseStream(), [System.Text.Encoding]::UTF8)
  $respText = $reader.ReadToEnd()
  $reader.Close()
  $resp.Close()

  if ($Approval -and $respText -and $respText.Trim().Length -gt 0 -and $respText.Trim() -ne '{{}}') {{
    Exit-Hook $respText
  }}
}} catch {{
  Exit-Hook
}}
Exit-Hook
"#
    );

    atomic_write_bytes(&script_path, ps.as_bytes())?;
    Ok(script_path)
}

fn read_json_object_or_empty(path: &Path) -> Result<Map<String, Value>, String> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let text = fs::read_to_string(path).map_err(|e| format!("读取 {:?} 失败: {e}", path))?;
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    let val: Value =
        serde_json::from_str(&text).map_err(|e| format!("解析 {:?} JSON 失败: {e}", path))?;
    val.as_object()
        .cloned()
        .ok_or_else(|| format!("{:?} 根节点必须是 JSON 对象", path))
}

fn write_json_pretty(path: &Path, obj: &Map<String, Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&Value::Object(obj.clone()))
        .map_err(|e| format!("序列化 JSON 失败: {e}"))?;
    atomic_write_bytes(path, format!("{text}\n").as_bytes())
}

fn entry_is_hanbao_hook(entry: &Value) -> bool {
    if let Some(hooks) = entry.get("hooks").and_then(|v| v.as_array()) {
        for h in hooks {
            if let Some(cmd) = h.get("command").and_then(|v| v.as_str()) {
                if cmd.contains(BRIDGE_SCRIPT_NAME) {
                    return true;
                }
            }
        }
    }
    false
}

fn make_hook_command(script_path: &Path, agent: &str, event: &str, approval: bool) -> String {
    let escaped = script_path.to_string_lossy().replace('"', "`\"");
    if approval {
        format!(
            "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{escaped}\" -Agent {agent} -Event {event} -Approval"
        )
    } else {
        format!(
            "powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{escaped}\" -Agent {agent} -Event {event}"
        )
    }
}

fn flat_entry_is_hanbao_hook(entry: &Value) -> bool {
    entry
        .get("command")
        .and_then(|v| v.as_str())
        .map(|cmd| cmd.contains(BRIDGE_SCRIPT_NAME))
        .unwrap_or(false)
}

fn merge_flat_hook_map(
    root: &mut Map<String, Value>,
    script_path: &Path,
    agent: &str,
    events: &[(&str, bool, u32)],
) {
    if !root.contains_key("version") {
        root.insert("version".to_string(), json!(1));
    }
    let hooks_val = root
        .entry("hooks".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !hooks_val.is_object() {
        *hooks_val = Value::Object(Map::new());
    }
    let hooks_obj = hooks_val.as_object_mut().expect("object ensured");

    for &(event_name, is_approval, timeout_secs) in events {
        let arr_val = hooks_obj
            .entry(event_name.to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !arr_val.is_array() {
            *arr_val = Value::Array(Vec::new());
        }
        let arr = arr_val.as_array_mut().expect("array ensured");
        arr.retain(|item| !flat_entry_is_hanbao_hook(item));

        let cmd = make_hook_command(script_path, agent, event_name, is_approval);
        let mut item = Map::new();
        item.insert("command".to_string(), json!(cmd));
        item.insert("timeout".to_string(), json!(timeout_secs));
        item.insert("failClosed".to_string(), json!(false));
        arr.push(Value::Object(item));
    }
}

fn strip_hanbao_from_flat_hook_map(root: &mut Map<String, Value>) {
    let Some(hooks_obj) = root.get_mut("hooks").and_then(|v| v.as_object_mut()) else {
        return;
    };
    let keys: Vec<String> = hooks_obj.keys().cloned().collect();
    for k in keys {
        if let Some(arr) = hooks_obj.get_mut(&k).and_then(|v| v.as_array_mut()) {
            arr.retain(|item| !flat_entry_is_hanbao_hook(item));
            if arr.is_empty() {
                hooks_obj.remove(&k);
            }
        }
    }
    if hooks_obj.is_empty() {
        root.remove("hooks");
    }
}

fn has_hanbao_in_flat_hook_map(path: &Path) -> bool {
    let Ok(root) = read_json_object_or_empty(path) else {
        return false;
    };
    let Some(hooks_obj) = root.get("hooks").and_then(|v| v.as_object()) else {
        return false;
    };
    hooks_obj.values().any(|v| {
        v.as_array()
            .map(|arr| arr.iter().any(flat_entry_is_hanbao_hook))
            .unwrap_or(false)
    })
}

fn merge_event_hook_map_with_matcher(
    root: &mut Map<String, Value>,
    script_path: &Path,
    agent: &str,
    events: &[(&str, bool, u32, Option<&str>)],
) {
    let hooks_val = root
        .entry("hooks".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !hooks_val.is_object() {
        *hooks_val = Value::Object(Map::new());
    }
    let hooks_obj = hooks_val.as_object_mut().expect("object ensured");

    for &(event_name, is_approval, timeout_secs, matcher) in events {
        let arr_val = hooks_obj
            .entry(event_name.to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !arr_val.is_array() {
            *arr_val = Value::Array(Vec::new());
        }
        let arr = arr_val.as_array_mut().expect("array ensured");
        arr.retain(|item| !entry_is_hanbao_hook(item));

        let cmd = make_hook_command(script_path, agent, event_name, is_approval);
        let mut hook_item = Map::new();
        hook_item.insert("type".to_string(), json!("command"));
        hook_item.insert("command".to_string(), json!(cmd));
        hook_item.insert("timeout".to_string(), json!(timeout_secs));

        let mut wrapper = Map::new();
        if let Some(m) = matcher {
            wrapper.insert("matcher".to_string(), json!(m));
        }
        wrapper.insert("hooks".to_string(), Value::Array(vec![Value::Object(hook_item)]));
        arr.push(Value::Object(wrapper));
    }
}

fn merge_event_hook_map(
    root: &mut Map<String, Value>,
    script_path: &Path,
    agent: &str,
    events: &[(&str, bool, u32)],
) {
    let mapped: Vec<(&str, bool, u32, Option<&str>)> = events
        .iter()
        .map(|&(ev, apr, timeout)| {
            let m = if matches!(ev, "PreToolUse" | "PostToolUse" | "PermissionRequest") {
                Some("*")
            } else {
                None
            };
            (ev, apr, timeout, m)
        })
        .collect();
    merge_event_hook_map_with_matcher(root, script_path, agent, &mapped);
}

fn strip_hanbao_from_event_hook_map(root: &mut Map<String, Value>) {
    let Some(hooks_obj) = root.get_mut("hooks").and_then(|v| v.as_object_mut()) else {
        return;
    };
    let keys: Vec<String> = hooks_obj.keys().cloned().collect();
    for k in keys {
        if let Some(arr) = hooks_obj.get_mut(&k).and_then(|v| v.as_array_mut()) {
            arr.retain(|item| !entry_is_hanbao_hook(item));
            if arr.is_empty() {
                hooks_obj.remove(&k);
            }
        }
    }
    if hooks_obj.is_empty() {
        root.remove("hooks");
    }
}

fn has_hanbao_in_event_hook_map(path: &Path) -> bool {
    let Ok(root) = read_json_object_or_empty(path) else {
        return false;
    };
    let Some(hooks_obj) = root.get("hooks").and_then(|v| v.as_object()) else {
        return false;
    };
    hooks_obj.values().any(|v| {
        v.as_array()
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    })
}

fn claude_settings_path(home: &Path) -> PathBuf {
    home.join(".claude").join("settings.json")
}

fn codex_hooks_path(home: &Path) -> PathBuf {
    home.join(".codex").join("hooks.json")
}

fn agy_hooks_path(home: &Path) -> PathBuf {
    home.join(".gemini").join("config").join("hooks.json")
}

fn opencode_plugin_path(home: &Path) -> PathBuf {
    home.join(".config")
        .join("opencode")
        .join("plugins")
        .join("hanbao-agent-hud.js")
}

fn workbuddy_dir(home: &Path) -> PathBuf {
    let modern = home.join(".workbuddy-ai");
    let legacy = home.join(".workbuddy");
    if modern.exists() || !legacy.exists() {
        modern
    } else {
        legacy
    }
}

fn workbuddy_hooks_path(home: &Path) -> PathBuf {
    workbuddy_dir(home).join("hooks.json")
}

fn codebuddy_settings_path(home: &Path) -> PathBuf {
    home.join(".codebuddy").join("settings.json")
}

fn dsh_dir_with_env(home: &Path, use_env: bool) -> PathBuf {
    if use_env {
        if let Some(dsh) = std::env::var_os("DSH_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(dsh);
        }
    }
    home.join(".dsh")
}

fn dsh_hooks_path(home: &Path, use_env: bool) -> PathBuf {
    dsh_dir_with_env(home, use_env).join("hooks.json")
}

fn cursor_hooks_path(home: &Path) -> PathBuf {
    home.join(".cursor").join("hooks.json")
}

fn gemini_cli_settings_path(home: &Path) -> PathBuf {
    home.join(".gemini").join("settings.json")
}

fn qwen_settings_path(home: &Path) -> PathBuf {
    home.join(".qwen").join("settings.json")
}

fn trae_hooks_path(home: &Path) -> PathBuf {
    home.join(".trae").join("hooks.json")
}

fn build_opencode_plugin_js(storage_dir: &Path) -> String {
    let port_file = port_file_path(storage_dir)
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    format!(
        r#"import fs from "node:fs";

const PORT_FILE = "{port_file}";

function readPort() {{
  try {{
    const p = parseInt(fs.readFileSync(PORT_FILE, "utf8").trim(), 10);
    return Number.isFinite(p) && p > 0 ? p : 0;
  }} catch {{
    return 0;
  }}
}}

async function postHud(path, body, timeoutMs = 1500) {{
  const port = readPort();
  if (!port) return null;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {{
    const res = await fetch(`http://127.0.0.1:${{port}}${{path}}`, {{
      method: "POST",
      headers: {{ "Content-Type": "application/json" }},
      body: JSON.stringify(body),
      signal: controller.signal,
    }});
    if (!res.ok) return null;
    return await res.json().catch(() => null);
  }} catch {{
    return null;
  }} finally {{
    clearTimeout(timer);
  }}
}}

export const HanbaoAgentHudPlugin = async ({{ directory }}) => {{
  return {{
    "tool.execute.before": async (input, output) => {{
      await postHud("/event", {{
        agent: "opencode",
        event_name: "PreToolUse",
        raw: {{
          session_id: input?.sessionID || directory || "opencode-default",
          cwd: directory || "",
          tool_name: input?.tool || "tool",
          tool_input: output?.args || {{}},
        }},
      }});
    }},
    "tool.execute.after": async (input, output) => {{
      await postHud("/event", {{
        agent: "opencode",
        event_name: "PostToolUse",
        raw: {{
          session_id: input?.sessionID || directory || "opencode-default",
          cwd: directory || "",
          tool_name: input?.tool || "tool",
          output: output?.title || "",
        }},
      }});
    }},
    "permission.ask": async (input, output) => {{
      const decision = await postHud(
        "/approval",
        {{
          agent: "opencode",
          event_name: "PermissionRequest",
          raw: {{
            session_id: input?.sessionID || directory || "opencode-default",
            cwd: directory || "",
            tool_name: input?.type || input?.title || "permission",
            summary: input?.title || input?.pattern || "",
            detail: JSON.stringify(input?.metadata || input || {{}}),
          }},
        }},
        120000
      );
      if (decision && decision.decision === "allow") {{
        output.status = "allow";
      }} else if (decision && decision.decision === "deny") {{
        output.status = "deny";
      }}
    }},
    event: async ({{ event }}) => {{
      if (!event?.type) return;
      if (event.type === "session.idle" || event.type === "session.status") {{
        await postHud("/event", {{
          agent: "opencode",
          event_name: event.type === "session.idle" ? "Stop" : "SessionStatus",
          raw: {{
            session_id: event?.properties?.sessionID || directory || "opencode-default",
            cwd: directory || "",
            status: event?.properties?.status?.type || event.type,
          }},
        }});
      }}
    }},
  }};
}};
"#
    )
}

pub fn detect_integrations(storage_dir: &Path) -> Vec<AgentIntegrationStatusDto> {
    match user_home_dir() {
        Some(home) => detect_integrations_inner(storage_dir, &home, true),
        None => Vec::new(),
    }
}

pub fn detect_integrations_with_home(
    storage_dir: &Path,
    home: &Path,
) -> Vec<AgentIntegrationStatusDto> {
    detect_integrations_inner(storage_dir, home, false)
}

fn detect_integrations_inner(
    _storage_dir: &Path,
    home: &Path,
    use_dsh_env: bool,
) -> Vec<AgentIntegrationStatusDto> {
    let claude_path = claude_settings_path(home);
    let claude_detected = home.join(".claude").exists();
    let claude_installed = has_hanbao_in_event_hook_map(&claude_path);

    let codex_path = codex_hooks_path(home);
    let codex_detected = home.join(".codex").exists();
    let codex_installed = has_hanbao_in_event_hook_map(&codex_path);

    let agy_path = agy_hooks_path(home);
    let agy_detected =
        home.join(".gemini").join("config").exists() || home.join(".gemini").join("antigravity-cli").exists();
    let agy_installed = read_json_object_or_empty(&agy_path)
        .map(|obj| obj.contains_key("hanbao-agent-hud"))
        .unwrap_or(false);

    let oc_path = opencode_plugin_path(home);
    let oc_detected = home.join(".config").join("opencode").exists();
    let oc_installed = oc_path.exists();

    let wb_dir = workbuddy_dir(home);
    let wb_path = workbuddy_hooks_path(home);
    let wb_detected = wb_dir.exists();
    let wb_installed = has_hanbao_in_flat_hook_map(&wb_path);

    let cb_path = codebuddy_settings_path(home);
    let cb_detected = home.join(".codebuddy").exists();
    let cb_installed = has_hanbao_in_event_hook_map(&cb_path);

    let dsh_dir = dsh_dir_with_env(home, use_dsh_env);
    let dsh_path = dsh_hooks_path(home, use_dsh_env);
    let dsh_detected = dsh_dir.exists();
    let dsh_installed = has_hanbao_in_event_hook_map(&dsh_path);

    let cursor_path = cursor_hooks_path(home);
    let cursor_detected = home.join(".cursor").exists();
    let cursor_installed = has_hanbao_in_flat_hook_map(&cursor_path);

    let gemini_path = gemini_cli_settings_path(home);
    let gemini_detected = gemini_path.exists();
    let gemini_installed = has_hanbao_in_event_hook_map(&gemini_path);

    let qwen_path = qwen_settings_path(home);
    let qwen_detected = home.join(".qwen").exists();
    let qwen_installed = has_hanbao_in_event_hook_map(&qwen_path);

    let trae_path = trae_hooks_path(home);
    let trae_detected = home.join(".trae").exists();
    let trae_installed = has_hanbao_in_event_hook_map(&trae_path);

    let mut list = vec![
        AgentIntegrationStatusDto {
            agent: AgentKind::ClaudeCode,
            label: "Claude Code".to_string(),
            detected: claude_detected,
            hook_installed: claude_installed,
            config_path: claude_path.to_string_lossy().to_string(),
            mode: "Hooks + 实时审批".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Codex,
            label: "Codex CLI".to_string(),
            detected: codex_detected,
            hook_installed: codex_installed,
            config_path: codex_path.to_string_lossy().to_string(),
            mode: "Hooks + JSONL 监听".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Agy,
            label: "agy (Antigravity)".to_string(),
            detected: agy_detected,
            hook_installed: agy_installed,
            config_path: agy_path.to_string_lossy().to_string(),
            mode: "Hooks + Transcript 监听".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Opencode,
            label: "OpenCode".to_string(),
            detected: oc_detected,
            hook_installed: oc_installed,
            config_path: oc_path.to_string_lossy().to_string(),
            mode: "Plugin + 实时审批".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Workbuddy,
            label: "WorkBuddy (腾讯)".to_string(),
            detected: wb_detected,
            hook_installed: wb_installed,
            config_path: wb_path.to_string_lossy().to_string(),
            mode: "Hooks + 审批 + 会话监听".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Codebuddy,
            label: "CodeBuddy (腾讯)".to_string(),
            detected: cb_detected,
            hook_installed: cb_installed,
            config_path: cb_path.to_string_lossy().to_string(),
            mode: "Hooks + 实时审批".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::DeepseekHarness,
            label: "DeepSeek Harness".to_string(),
            detected: dsh_detected,
            hook_installed: dsh_installed,
            config_path: dsh_path.to_string_lossy().to_string(),
            mode: "DSH Hooks + 实时审批".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Cursor,
            label: "Cursor".to_string(),
            detected: cursor_detected,
            hook_installed: cursor_installed,
            config_path: cursor_path.to_string_lossy().to_string(),
            mode: "Hooks + 命令审批".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::GeminiCli,
            label: "Gemini CLI".to_string(),
            detected: gemini_detected,
            hook_installed: gemini_installed,
            config_path: gemini_path.to_string_lossy().to_string(),
            mode: "Hooks 实时状态".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::QwenCode,
            label: "Qwen Code (通义)".to_string(),
            detected: qwen_detected,
            hook_installed: qwen_installed,
            config_path: qwen_path.to_string_lossy().to_string(),
            mode: "Hooks + 实时审批".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Trae,
            label: "Trae (字节)".to_string(),
            detected: trae_detected,
            hook_installed: trae_installed,
            config_path: trae_path.to_string_lossy().to_string(),
            mode: "Hooks 实时状态".to_string(),
        },
    ];
    list.sort_by_key(|item| (!item.hook_installed, !item.detected));
    list
}

pub fn install_hook(storage_dir: &Path, agent: &str) -> Result<String, String> {
    let home = user_home_dir().ok_or_else(|| "无法解析用户目录 (USERPROFILE)".to_string())?;
    install_hook_inner(storage_dir, &home, agent, true)
}

pub fn uninstall_hook(storage_dir: &Path, agent: &str) -> Result<String, String> {
    let home = user_home_dir().ok_or_else(|| "无法解析用户目录 (USERPROFILE)".to_string())?;
    uninstall_hook_inner(storage_dir, &home, agent, true)
}

pub fn install_detected_hooks(storage_dir: &Path) -> Result<String, String> {
    let home = user_home_dir().ok_or_else(|| "无法解析用户目录 (USERPROFILE)".to_string())?;
    install_detected_hooks_with_home(storage_dir, &home, true)
}

fn install_detected_hooks_with_home(
    storage_dir: &Path,
    home: &Path,
    use_dsh_env: bool,
) -> Result<String, String> {
    let items = detect_integrations_inner(storage_dir, home, use_dsh_env);
    let mut installed_names = Vec::new();
    for item in items {
        if item.detected && !item.hook_installed {
            install_hook_inner(storage_dir, home, item.agent.as_str(), use_dsh_env)?;
            installed_names.push(item.label);
        }
    }
    if installed_names.is_empty() {
        Ok("所有已检测到的 Agent 均已接入，或本机暂未检测到新环境".to_string())
    } else {
        Ok(format!(
            "已一键接入 {} 个环境: {}",
            installed_names.len(),
            installed_names.join("、")
        ))
    }
}

pub fn install_hook_with_home(
    storage_dir: &Path,
    home: &Path,
    agent: &str,
) -> Result<String, String> {
    install_hook_inner(storage_dir, home, agent, false)
}

pub fn uninstall_hook_with_home(
    storage_dir: &Path,
    home: &Path,
    agent: &str,
) -> Result<String, String> {
    uninstall_hook_inner(storage_dir, home, agent, false)
}

pub fn refresh_installed_bridge_assets(storage_dir: &Path) {
    if bridge_script_path(storage_dir).exists() {
        let _ = write_hook_bridge_script(storage_dir);
    }
    let Some(home) = user_home_dir() else {
        return;
    };
    refresh_agy_hook_if_outdated(storage_dir, &home);
}

fn refresh_agy_hook_if_outdated(storage_dir: &Path, home: &Path) {
    let agy_path = agy_hooks_path(home);
    let Ok(root) = read_json_object_or_empty(&agy_path) else {
        return;
    };
    let Some(hook) = root.get("hanbao-agent-hud").and_then(|v| v.as_object()) else {
        return;
    };

    let session_start_wrapped = hook
        .get("SessionStart")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .map(|item| item.get("hooks").is_some())
        .unwrap_or(false);

    let pre_tool_has_approval = hook
        .get("PreToolUse")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter().any(|group| {
                group
                    .get("hooks")
                    .and_then(|h| h.as_array())
                    .map(|handlers| {
                        handlers.iter().any(|h| {
                            h.get("command")
                                .and_then(|c| c.as_str())
                                .map(|c| c.contains("-Approval"))
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);

    if session_start_wrapped || !pre_tool_has_approval {
        let _ = install_hook_inner(storage_dir, home, "agy", true);
    }
}

fn install_hook_inner(
    storage_dir: &Path,
    home: &Path,
    agent: &str,
    use_dsh_env: bool,
) -> Result<String, String> {
    let script_path = write_hook_bridge_script(storage_dir)?;
    match agent {
        "claude_code" => {
            let path = claude_settings_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_event_hook_map(
                &mut root,
                &script_path,
                "claude_code",
                &[
                    ("UserPromptSubmit", false, 5),
                    ("PreToolUse", false, 5),
                    ("PostToolUse", false, 5),
                    ("PermissionRequest", true, 120),
                    ("Stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 Claude Code 钩子: {}", path.display()))
        }
        "codex" => {
            let path = codex_hooks_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_event_hook_map(
                &mut root,
                &script_path,
                "codex",
                &[
                    ("SessionStart", false, 5),
                    ("PreToolUse", false, 5),
                    ("PermissionRequest", true, 120),
                    ("Stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 Codex 钩子: {}", path.display()))
        }
        "agy" => {
            let path = agy_hooks_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            let mut hanbao_hook = Map::new();

            for ev in ["SessionStart", "PreInvocation", "PostInvocation", "Stop"] {
                let cmd = make_hook_command(&script_path, "agy", ev, false);
                let mut h = Map::new();
                h.insert("type".to_string(), json!("command"));
                h.insert("command".to_string(), json!(cmd));
                h.insert("timeout".to_string(), json!(5));
                hanbao_hook.insert(ev.to_string(), Value::Array(vec![Value::Object(h)]));
            }

            let mut pre_tool_entries = Vec::new();
            {
                let status_cmd = make_hook_command(&script_path, "agy", "PreToolUse", false);
                let mut h_status = Map::new();
                h_status.insert("type".to_string(), json!("command"));
                h_status.insert("command".to_string(), json!(status_cmd));
                h_status.insert("timeout".to_string(), json!(5));
                pre_tool_entries.push(json!({
                    "matcher": "*",
                    "hooks": [Value::Object(h_status)]
                }));

                let apr_cmd = make_hook_command(&script_path, "agy", "PreToolUse", true);
                let mut h_apr = Map::new();
                h_apr.insert("type".to_string(), json!("command"));
                h_apr.insert("command".to_string(), json!(apr_cmd));
                h_apr.insert("timeout".to_string(), json!(120));
                pre_tool_entries.push(json!({
                    "matcher": "run_command",
                    "hooks": [Value::Object(h_apr)]
                }));
            }
            hanbao_hook.insert("PreToolUse".to_string(), Value::Array(pre_tool_entries));

            {
                let post_cmd = make_hook_command(&script_path, "agy", "PostToolUse", false);
                let mut h_post = Map::new();
                h_post.insert("type".to_string(), json!("command"));
                h_post.insert("command".to_string(), json!(post_cmd));
                h_post.insert("timeout".to_string(), json!(5));
                hanbao_hook.insert(
                    "PostToolUse".to_string(),
                    Value::Array(vec![json!({
                        "matcher": "*",
                        "hooks": [Value::Object(h_post)]
                    })]),
                );
            }

            root.insert("hanbao-agent-hud".to_string(), Value::Object(hanbao_hook));
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 agy 钩子: {}", path.display()))
        }
        "opencode" => {
            let path = opencode_plugin_path(home);
            let js = build_opencode_plugin_js(storage_dir);
            atomic_write_bytes(&path, js.as_bytes())?;
            Ok(format!("已写入 OpenCode 插件: {}", path.display()))
        }
        "workbuddy" => {
            let path = workbuddy_hooks_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_flat_hook_map(
                &mut root,
                &script_path,
                "workbuddy",
                &[
                    ("sessionStart", false, 5),
                    ("beforeShellExecution", true, 120),
                    ("preToolUse", false, 5),
                    ("postToolUse", false, 5),
                    ("stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 WorkBuddy 钩子: {}", path.display()))
        }
        "codebuddy" => {
            let path = codebuddy_settings_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_event_hook_map(
                &mut root,
                &script_path,
                "codebuddy",
                &[
                    ("UserPromptSubmit", false, 5),
                    ("PreToolUse", false, 5),
                    ("PostToolUse", false, 5),
                    ("PermissionRequest", true, 120),
                    ("Stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 CodeBuddy 钩子: {}", path.display()))
        }
        "deepseek_harness" => {
            let path = dsh_hooks_path(home, use_dsh_env);
            let mut root = read_json_object_or_empty(&path)?;
            merge_event_hook_map(
                &mut root,
                &script_path,
                "deepseek_harness",
                &[
                    ("SessionStart", false, 5),
                    ("UserPromptSubmit", false, 5),
                    ("PreToolUse", false, 5),
                    ("PostToolUse", false, 5),
                    ("PermissionRequest", true, 120),
                    ("Stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 DeepSeek Harness 钩子: {}", path.display()))
        }
        "cursor" => {
            let path = cursor_hooks_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_flat_hook_map(
                &mut root,
                &script_path,
                "cursor",
                &[
                    ("beforeShellExecution", true, 120),
                    ("preToolUse", false, 5),
                    ("postToolUse", false, 5),
                    ("stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 Cursor 钩子: {}", path.display()))
        }
        "gemini_cli" => {
            let path = gemini_cli_settings_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_event_hook_map_with_matcher(
                &mut root,
                &script_path,
                "gemini_cli",
                &[
                    ("BeforeAgent", false, 5, None),
                    ("BeforeTool", false, 5, Some(".*")),
                    ("AfterTool", false, 5, Some(".*")),
                    ("SessionEnd", false, 5, None),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 Gemini CLI 钩子: {}", path.display()))
        }
        "qwen_code" => {
            let path = qwen_settings_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_event_hook_map(
                &mut root,
                &script_path,
                "qwen_code",
                &[
                    ("UserPromptSubmit", false, 5),
                    ("PreToolUse", false, 5),
                    ("PostToolUse", false, 5),
                    ("PermissionRequest", true, 120),
                    ("Stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 Qwen Code 钩子: {}", path.display()))
        }
        "trae" => {
            let path = trae_hooks_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_event_hook_map(
                &mut root,
                &script_path,
                "trae",
                &[
                    ("SessionStart", false, 5),
                    ("UserPromptSubmit", false, 5),
                    ("PreToolUse", false, 5),
                    ("PostToolUse", false, 5),
                    ("SessionStop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 Trae 钩子: {}", path.display()))
        }
        other => Err(format!("不支持的 Agent 类型: {other}")),
    }
}

fn uninstall_hook_inner(
    _storage_dir: &Path,
    home: &Path,
    agent: &str,
    use_dsh_env: bool,
) -> Result<String, String> {
    match agent {
        "claude_code" => {
            let path = claude_settings_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_event_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 Claude Code 钩子".to_string())
        }
        "codex" => {
            let path = codex_hooks_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_event_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 Codex 钩子".to_string())
        }
        "agy" => {
            let path = agy_hooks_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                root.remove("hanbao-agent-hud");
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 agy 钩子".to_string())
        }
        "opencode" => {
            let path = opencode_plugin_path(home);
            if path.exists() {
                fs::remove_file(&path).map_err(|e| format!("移除 OpenCode 插件失败: {e}"))?;
            }
            Ok("已卸载 OpenCode 插件".to_string())
        }
        "workbuddy" => {
            let path = workbuddy_hooks_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_flat_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 WorkBuddy 钩子".to_string())
        }
        "codebuddy" => {
            let path = codebuddy_settings_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_event_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 CodeBuddy 钩子".to_string())
        }
        "deepseek_harness" => {
            let path = dsh_hooks_path(home, use_dsh_env);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_event_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 DeepSeek Harness 钩子".to_string())
        }
        "cursor" => {
            let path = cursor_hooks_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_flat_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 Cursor 钩子".to_string())
        }
        "gemini_cli" => {
            let path = gemini_cli_settings_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_event_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 Gemini CLI 钩子".to_string())
        }
        "qwen_code" => {
            let path = qwen_settings_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_event_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 Qwen Code 钩子".to_string())
        }
        "trae" => {
            let path = trae_hooks_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_event_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            Ok("已卸载 Trae 钩子".to_string())
        }
        other => Err(format!("不支持的 Agent 类型: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hanbao_agent_hooks_test_{}_{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn claude_hook_merge_preserves_statusline_and_user_hooks() {
        let dir = temp_test_dir("claude");
        let storage = dir.join("storage");
        let home = dir.join("home");
        let claude_dir = home.join(".claude");
        fs::create_dir_all(&claude_dir).unwrap();
        let settings_path = claude_dir.join("settings.json");

        let existing = json!({
            "statusLine": { "type": "command", "command": "existing-statusline.ps1" },
            "hooks": {
                "PreToolUse": [
                    { "matcher": "Bash", "hooks": [{ "type": "command", "command": "user-guard.ps1" }] }
                ]
            }
        });
        fs::write(&settings_path, serde_json::to_string_pretty(&existing).unwrap()).unwrap();

        install_hook_with_home(&storage, &home, "claude_code").unwrap();
        let after_install = read_json_object_or_empty(&settings_path).unwrap();
        assert!(after_install.contains_key("statusLine"));
        let pre_tools = after_install["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(pre_tools.len(), 2);
        assert!(has_hanbao_in_event_hook_map(&settings_path));

        uninstall_hook_with_home(&storage, &home, "claude_code").unwrap();
        let after_uninstall = read_json_object_or_empty(&settings_path).unwrap();
        assert!(after_uninstall.contains_key("statusLine"));
        let pre_tools_after = after_uninstall["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(pre_tools_after.len(), 1);
        assert!(!has_hanbao_in_event_hook_map(&settings_path));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn codex_and_agy_hooks_install_and_uninstall_cleanly() {
        let dir = temp_test_dir("codex_agy");
        let storage = dir.join("storage");
        let home = dir.join("home");
        fs::create_dir_all(home.join(".codex")).unwrap();
        fs::create_dir_all(home.join(".gemini").join("config")).unwrap();

        fs::write(
            agy_hooks_path(&home),
            serde_json::to_string_pretty(&json!({
                "user-linter": { "PostToolUse": [] }
            }))
            .unwrap(),
        )
        .unwrap();

        install_hook_with_home(&storage, &home, "codex").unwrap();
        install_hook_with_home(&storage, &home, "agy").unwrap();
        install_hook_with_home(&storage, &home, "opencode").unwrap();

        let agy_installed = read_json_object_or_empty(&agy_hooks_path(&home)).unwrap();
        let agy_hud = &agy_installed["hanbao-agent-hud"];
        // Flat lifecycle events must NOT use {"hooks":[...]} wrapper
        for flat_ev in ["SessionStart", "PreInvocation", "PostInvocation", "Stop"] {
            let first = &agy_hud[flat_ev].as_array().unwrap()[0];
            assert!(first.get("hooks").is_none(), "{flat_ev} should be flat handler");
            assert_eq!(first["type"], "command");
        }
        // PreToolUse must have status "*" and approval "run_command"
        let pre_tool = agy_hud["PreToolUse"].as_array().unwrap();
        assert_eq!(pre_tool.len(), 2);
        assert_eq!(pre_tool[0]["matcher"], "*");
        assert_eq!(pre_tool[1]["matcher"], "run_command");
        assert!(pre_tool[1]["hooks"][0]["command"].as_str().unwrap().contains("-Approval"));

        let statuses = detect_integrations_with_home(&storage, &home);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Codex).unwrap().hook_installed);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Agy).unwrap().hook_installed);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Opencode).unwrap().hook_installed);

        uninstall_hook_with_home(&storage, &home, "agy").unwrap();
        let agy_after = read_json_object_or_empty(&agy_hooks_path(&home)).unwrap();
        assert!(agy_after.contains_key("user-linter"));
        assert!(!agy_after.contains_key("hanbao-agent-hud"));

        uninstall_hook_with_home(&storage, &home, "codex").unwrap();
        uninstall_hook_with_home(&storage, &home, "opencode").unwrap();
        assert!(!opencode_plugin_path(&home).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cursor_and_workbuddy_flat_hooks_preserve_existing_entries() {
        let dir = temp_test_dir("cursor_wb");
        let storage = dir.join("storage");
        let home = dir.join("home");
        fs::create_dir_all(home.join(".cursor")).unwrap();
        fs::create_dir_all(home.join(".workbuddy-ai")).unwrap();

        fs::write(
            cursor_hooks_path(&home),
            serde_json::to_string_pretty(&json!({
                "version": 1,
                "hooks": {
                    "beforeShellExecution": [
                        { "command": "node custom-guard.js", "timeout": 10 }
                    ]
                }
            }))
            .unwrap(),
        )
        .unwrap();

        install_hook_with_home(&storage, &home, "cursor").unwrap();
        install_hook_with_home(&storage, &home, "workbuddy").unwrap();

        let cur_after = read_json_object_or_empty(&cursor_hooks_path(&home)).unwrap();
        assert_eq!(cur_after["hooks"]["beforeShellExecution"].as_array().unwrap().len(), 2);

        let statuses = detect_integrations_with_home(&storage, &home);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Cursor).unwrap().hook_installed);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Workbuddy).unwrap().hook_installed);

        uninstall_hook_with_home(&storage, &home, "cursor").unwrap();
        let cur_uninstalled = read_json_object_or_empty(&cursor_hooks_path(&home)).unwrap();
        assert_eq!(cur_uninstalled["hooks"]["beforeShellExecution"].as_array().unwrap().len(), 1);
        assert!(!has_hanbao_in_flat_hook_map(&cursor_hooks_path(&home)));

        uninstall_hook_with_home(&storage, &home, "workbuddy").unwrap();
        assert!(!has_hanbao_in_flat_hook_map(&workbuddy_hooks_path(&home)));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn domestic_and_cli_hooks_install_detect_and_uninstall_cleanly() {
        let dir = temp_test_dir("more_agents");
        let storage = dir.join("storage");
        let home = dir.join("home");
        fs::create_dir_all(home.join(".codebuddy")).unwrap();
        fs::create_dir_all(home.join(".dsh")).unwrap();
        fs::create_dir_all(home.join(".gemini")).unwrap();
        fs::create_dir_all(home.join(".qwen")).unwrap();
        fs::create_dir_all(home.join(".trae")).unwrap();

        fs::write(
            gemini_cli_settings_path(&home),
            serde_json::to_string_pretty(&json!({ "theme": "dark" })).unwrap(),
        )
        .unwrap();

        let batch_msg = install_detected_hooks_with_home(&storage, &home, false).unwrap();
        assert!(batch_msg.contains("5 个环境"));

        let statuses = detect_integrations_with_home(&storage, &home);
        for kind in [
            AgentKind::Codebuddy,
            AgentKind::DeepseekHarness,
            AgentKind::GeminiCli,
            AgentKind::QwenCode,
            AgentKind::Trae,
        ] {
            assert!(
                statuses.iter().find(|s| s.agent == kind).unwrap().hook_installed,
                "{:?} should be installed",
                kind
            );
        }

        let gem_after = read_json_object_or_empty(&gemini_cli_settings_path(&home)).unwrap();
        assert_eq!(gem_after["theme"], "dark");

        for id in ["codebuddy", "deepseek_harness", "gemini_cli", "qwen_code", "trae"] {
            uninstall_hook_with_home(&storage, &home, id).unwrap();
        }
        let gem_clean = read_json_object_or_empty(&gemini_cli_settings_path(&home)).unwrap();
        assert_eq!(gem_clean["theme"], "dark");
        assert!(!has_hanbao_in_event_hook_map(&gemini_cli_settings_path(&home)));

        let _ = fs::remove_dir_all(&dir);
    }
}
