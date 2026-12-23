use crate::ai_quota::common::atomic_write_bytes;
use hanbao_core::{AgentIntegrationStatusDto, AgentKind};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const BRIDGE_SCRIPT_NAME: &str = "hanbao-agent-hook.ps1";
pub const AGY_STATUSLINE_SCRIPT_NAME: &str = "hanbao-agy-statusline.ps1";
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

pub fn agy_statusline_script_path(storage_dir: &Path) -> PathBuf {
    storage_dir.join("hooks").join(AGY_STATUSLINE_SCRIPT_NAME)
}

/// Remove the edge-detection cache for `hanbao-agy-statusline.ps1` so the next
/// statusLine tick after Hanbao restarts re-emits the live agent state.
pub fn clear_agy_statusline_cache() {
    let cache_dir = std::env::temp_dir().join("hanbao-agy-statusline");
    if let Err(err) = fs::remove_dir_all(&cache_dir) {
        if err.kind() != std::io::ErrorKind::NotFound {
            tracing::debug!("failed to clear agy statusline cache: {}", err);
        }
    }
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
try {{ [Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false) }} catch {{}}
try {{ [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false) }} catch {{}}
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
function Exit-Hook([string]$OutText = '') {{
  if ($OutText) {{
    [Console]::Out.Write($OutText)
  }} elseif ($Agent -eq 'agy') {{
    if ($Event -eq 'PreToolUse') {{
      if ($Approval) {{
        [Console]::Out.Write('{{"decision":"ask"}}')
      }} else {{
        [Console]::Out.Write('{{"decision":"allow"}}')
      }}
    }} else {{
      [Console]::Out.Write('{{}}')
    }}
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
  caller_pid = $PID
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

/// Write the lightweight PowerShell 5.1 statusLine listener for agy (`~/.gemini/antigravity-cli/settings.json`).
/// Performs per-conversation edge detection on `tool_confirmation_pending` and `agent_state`,
/// emits nothing to stdout so `stack_with_default: true` preserves the native status bar,
/// and always exits 0 quickly so agy never disables it.
pub fn write_agy_statusline_script(storage_dir: &Path) -> Result<PathBuf, String> {
    let script_path = agy_statusline_script_path(storage_dir);
    let port_file = port_file_path(storage_dir)
        .to_string_lossy()
        .replace('\'', "''");

    let ps = format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
try {{ [Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false) }} catch {{}}
try {{ [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false) }} catch {{}}
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)

$portFile = '{port_file}'
if (-not (Test-Path -LiteralPath $portFile)) {{ exit 0 }}
$portText = [System.IO.File]::ReadAllText($portFile).Trim()
$port = 0
if (-not [int]::TryParse($portText, [ref]$port) -or $port -le 0) {{ exit 0 }}

$rawText = ''
try {{
  $rawText = [Console]::In.ReadToEnd()
}} catch {{}}
if (-not $rawText -or $rawText.Trim().Length -eq 0) {{ exit 0 }}

$rawObj = $null
try {{
  $rawObj = $rawText | ConvertFrom-Json
}} catch {{
  exit 0
}}
if (-not $rawObj) {{ exit 0 }}

$convId = $rawObj.conversation_id
if (-not $convId) {{ $convId = $rawObj.conversationId }}
if (-not $convId) {{ $convId = $rawObj.session_id }}
if (-not $convId) {{ $convId = $rawObj.sessionId }}
if (-not $convId) {{ $convId = $env:WT_SESSION }}
if (-not $convId) {{ $convId = 'default' }}
$convId = ([string]$convId).Trim()
if (-not $convId) {{ $convId = 'default' }}

$confirmPending = ($rawObj.tool_confirmation_pending -eq $true) -or ($rawObj.toolConfirmationPending -eq $true)
$confirmStr = if ($confirmPending) {{ '1' }} else {{ '0' }}

$stateVal = $rawObj.agent_state
if (-not $stateVal) {{ $stateVal = $rawObj.agentState }}
$stateStr = if ($stateVal) {{ ([string]$stateVal).Trim().ToLowerInvariant() }} else {{ '' }}
$stateKey = "$confirmStr|$stateStr"

$cacheDir = Join-Path ([System.IO.Path]::GetTempPath()) 'hanbao-agy-statusline'
if (-not (Test-Path -LiteralPath $cacheDir)) {{
  [System.IO.Directory]::CreateDirectory($cacheDir) | Out-Null
}}
$safeId = [System.Text.RegularExpressions.Regex]::Replace($convId, '[^a-zA-Z0-9._-]', '_')
if ($safeId.Length -gt 80) {{ $safeId = $safeId.Substring(0, 80) }}
$cacheFile = Join-Path $cacheDir "$safeId.state"

$prevKey = ''
if (Test-Path -LiteralPath $cacheFile) {{
  try {{
    $prevKey = [System.IO.File]::ReadAllText($cacheFile).Trim()
  }} catch {{}}
}}
if ($prevKey -eq $stateKey) {{ exit 0 }}

try {{
  [System.IO.File]::WriteAllText($cacheFile, $stateKey)
}} catch {{}}

$payloadObj = @{{
  agent = 'agy'
  event_name = 'StatusLine'
  caller_pid = $PID
  wt_session = $env:WT_SESSION
  term_session = $env:TERM_SESSION_ID
  raw = $rawObj
}}
$body = $payloadObj | ConvertTo-Json -Depth 12 -Compress
if (-not $body) {{ exit 0 }}

try {{
  $req = [System.Net.HttpWebRequest]::Create("http://127.0.0.1:$port/event")
  $req.Method = 'POST'
  $req.ContentType = 'application/json; charset=utf-8'
  $req.Timeout = 800
  $req.ReadWriteTimeout = 800
  $bytes = [System.Text.Encoding]::UTF8.GetBytes($body)
  $req.ContentLength = $bytes.Length
  $reqStream = $req.GetRequestStream()
  $reqStream.Write($bytes, 0, $bytes.Length)
  $reqStream.Close()
  $resp = $req.GetResponse()
  $resp.Close()
}} catch {{}}
exit 0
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

fn merge_event_hook_map_with_options(
    root: &mut Map<String, Value>,
    script_path: &Path,
    agent: &str,
    events: &[(&str, bool, u32, Option<&str>, bool)],
) {
    let hooks_val = root
        .entry("hooks".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !hooks_val.is_object() {
        *hooks_val = Value::Object(Map::new());
    }
    let hooks_obj = hooks_val.as_object_mut().expect("object ensured");

    for &(event_name, is_approval, timeout_secs, matcher, async_flag) in events {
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
        if async_flag {
            hook_item.insert("async".to_string(), json!(true));
        }

        let mut wrapper = Map::new();
        if let Some(m) = matcher {
            wrapper.insert("matcher".to_string(), json!(m));
        }
        wrapper.insert("hooks".to_string(), Value::Array(vec![Value::Object(hook_item)]));
        arr.push(Value::Object(wrapper));
    }
}

fn merge_event_hook_map_with_matcher(
    root: &mut Map<String, Value>,
    script_path: &Path,
    agent: &str,
    events: &[(&str, bool, u32, Option<&str>)],
) {
    let mapped: Vec<(&str, bool, u32, Option<&str>, bool)> = events
        .iter()
        .map(|&(ev, apr, timeout, matcher)| (ev, apr, timeout, matcher, false))
        .collect();
    merge_event_hook_map_with_options(root, script_path, agent, &mapped);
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
            let m = if matches!(
                ev,
                "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "PermissionRequest"
            ) {
                Some("*")
            } else {
                None
            };
            (ev, apr, timeout, m)
        })
        .collect();
    merge_event_hook_map_with_matcher(root, script_path, agent, &mapped);
}

/// Gemini CLI hook timeouts are milliseconds, unlike Claude Code/Codex/Qwen/
/// Trae/CodeBuddy which use seconds. Writing `5` here means a 5 ms timeout and
/// the hook is killed before PowerShell starts.
fn merge_gemini_hook_map(
    root: &mut Map<String, Value>,
    script_path: &Path,
    events: &[(&str, bool, u32)],
) {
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
        arr.retain(|item| !entry_is_hanbao_hook(item));

        let cmd = make_hook_command(script_path, "gemini_cli", event_name, is_approval);
        let mut hook_item = Map::new();
        hook_item.insert("type".to_string(), json!("command"));
        hook_item.insert(
            "name".to_string(),
            json!(format!("hanbao-agent-hud-{event_name}")),
        );
        hook_item.insert("command".to_string(), json!(cmd));
        hook_item.insert("timeout".to_string(), json!(timeout_secs.saturating_mul(1000)));

        let mut wrapper = Map::new();
        if matches!(event_name, "BeforeTool" | "AfterTool") {
            wrapper.insert("matcher".to_string(), json!(".*"));
        }
        wrapper.insert("hooks".to_string(), Value::Array(vec![Value::Object(hook_item)]));
        arr.push(Value::Object(wrapper));
    }
}

fn merge_trae_hook_map(
    root: &mut Map<String, Value>,
    script_path: &Path,
    events: &[(&str, bool, u32)],
) {
    let version = root.entry("version".to_string()).or_insert(json!(1));
    if version.as_u64() != Some(1) {
        *version = json!(1);
    }

    strip_hanbao_from_event_hook_map(root);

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

        let cmd = make_hook_command(script_path, "trae", event_name, is_approval);
        let mut item = Map::new();
        item.insert("type".to_string(), json!("command"));
        if matches!(event_name, "PreToolUse" | "PostToolUse" | "Notification") {
            item.insert("matcher".to_string(), json!("*"));
        }
        item.insert("command".to_string(), json!(cmd));
        item.insert("timeout".to_string(), json!(timeout_secs));
        arr.push(Value::Object(item));
    }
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

pub(crate) fn codex_home(home: &Path) -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"))
}

fn codex_hooks_path(home: &Path) -> PathBuf {
    codex_home(home).join("hooks.json")
}

fn agy_hooks_path(home: &Path) -> PathBuf {
    home.join(".gemini").join("config").join("hooks.json")
}

fn agy_settings_path(home: &Path) -> PathBuf {
    home.join(".gemini").join("antigravity-cli").join("settings.json")
}

fn make_agy_statusline_command(script_path: &Path) -> String {
    let raw = script_path.to_string_lossy();
    if !raw.chars().any(char::is_whitespace) && !raw.contains('"') && !raw.contains('\'') {
        format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -File {raw}")
    } else {
        // agy splits statusLine.command on whitespace without stripping quotes, so
        // `-File "..."` passes literal `"` into PowerShell's `-File` parameter and
        // fails with "Illegal characters in path". `-Command` joins remaining args
        // with spaces, so `.('<path>')` works even when the path contains spaces.
        let escaped = raw.replace('\'', "''");
        format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -Command .('{escaped}')")
    }
}

fn statusline_entry_is_hanbao(entry: &Value) -> bool {
    entry
        .get("command")
        .and_then(|v| v.as_str())
        .map(|cmd| cmd.contains(AGY_STATUSLINE_SCRIPT_NAME))
        .unwrap_or(false)
}

fn opencode_plugin_path(home: &Path) -> PathBuf {
    home.join(".config")
        .join("opencode")
        .join("plugins")
        .join("hanbao-agent-hud.js")
}

/// OpenCode 2 requires a default plugin definition with `id` and `setup`/`effect`.
/// A file left by an older Hanbao build only has the V1 named export, so treating
/// its mere existence as "installed" would hide a broken integration.
fn opencode_plugin_is_v2(path: &Path) -> bool {
    fs::read_to_string(path)
        .map(|text| text.contains("export default") && text.contains("setup(ctx)"))
        .unwrap_or(false)
}

pub(crate) fn workbuddy_dir(home: &Path) -> PathBuf {
    let modern = home.join(".workbuddy-ai");
    let legacy = home.join(".workbuddy");
    let launch_time = |dir: &Path| {
        fs::metadata(dir.join("last-launch.json"))
            .and_then(|meta| meta.modified())
            .ok()
    };

    match (launch_time(&modern), launch_time(&legacy)) {
        (Some(modern_time), Some(legacy_time)) => {
            // Both roots can coexist after an upgrade or downgrade. The root
            // whose last-launch record is newer is the edition currently used.
            if legacy_time > modern_time {
                legacy
            } else {
                modern
            }
        }
        (Some(_), None) => modern,
        (None, Some(_)) => legacy,
        (None, None) => {
            if modern.exists() || !legacy.exists() {
                modern
            } else {
                legacy
            }
        }
    }
}

/// WorkBuddy is a shell around the CodeBuddy engine. Keep its config dir env
/// var isolated from `CODEBUDDY_CONFIG_DIR` so setting the latter doesn't make
/// both integrations overwrite the same `settings.json`.
fn workbuddy_config_dir(home: &Path) -> PathBuf {
    std::env::var_os("WORKBUDDY_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".workbuddy"))
}

fn workbuddy_settings_path(home: &Path) -> PathBuf {
    workbuddy_config_dir(home).join("settings.json")
}

fn codebuddy_config_dir(home: &Path) -> PathBuf {
    std::env::var_os("CODEBUDDY_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codebuddy"))
}

fn codebuddy_settings_path(home: &Path) -> PathBuf {
    codebuddy_config_dir(home).join("settings.json")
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

/// TRAE CN uses `~/.trae-cn/hooks.json`; the international build uses
/// `~/.trae/hooks.json`. Prefer whichever directory already exists so an
/// install writes into the edition the user actually runs.
fn trae_dir(home: &Path) -> PathBuf {
    let cn = home.join(".trae-cn");
    let intl = home.join(".trae");
    if cn.join("hooks.json").exists() {
        return cn;
    }
    if intl.join("hooks.json").exists() {
        return intl;
    }
    if cn.exists() {
        cn
    } else {
        intl
    }
}

fn trae_hooks_path(home: &Path) -> PathBuf {
    trae_dir(home).join("hooks.json")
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

function sessionId(event, directory) {{
  return (
    event?.sessionID ||
    event?.data?.sessionID ||
    event?.properties?.sessionID ||
    event?.info?.id ||
    directory ||
    "opencode-default"
  );
}}

export default {{
  id: "hanbao.agent-hud",
  async setup(ctx) {{
    const directory = ctx.location?.directory || "";

    await ctx.tool.hook("execute.before", async (event) => {{
      await postHud("/event", {{
        agent: "opencode",
        event_name: "PreToolUse",
        caller_pid: process.pid,
        raw: {{
          session_id: sessionId(event, directory),
          cwd: directory,
          tool_name: event?.tool || "tool",
          tool_input: event?.input ?? {{}},
        }},
      }});
    }});

    await ctx.tool.hook("execute.after", async (event) => {{
      const output =
        event?.status === "completed"
          ? event?.result?.title || ""
          : event?.error?.message || "";
      await postHud("/event", {{
        agent: "opencode",
        event_name: "PostToolUse",
        caller_pid: process.pid,
        raw: {{
          session_id: sessionId(event, directory),
          cwd: directory,
          tool_name: event?.tool || "tool",
          output,
        }},
      }});
    }});

    await ctx.permission.hook("evaluate", async (event) => {{
      // V2 runs this hook for auto-allowed actions too; only mirror V1's
      // "permission.ask" behavior when OpenCode actually needs a decision.
      if (event.effect !== "ask") return;
      await postHud(
        "/approval",
        {{
          agent: "opencode",
          event_name: "PermissionRequest",
          caller_pid: process.pid,
          raw: {{
            session_id: sessionId(event, directory),
            cwd: directory,
            tool_name: event?.action || "permission",
            summary: (event?.resources || []).join(", "),
            detail: JSON.stringify(event?.metadata || event || {{}}),
          }},
        }},
        2000
      );
    }});

    const controller = new AbortController();
    void (async () => {{
      try {{
        for await (const event of ctx.event.subscribe({{ signal: controller.signal }})) {{
          if (!event || !event.type) continue;
          if (event.type === "session.idle") {{
            await postHud("/event", {{
              agent: "opencode",
              event_name: "Stop",
              caller_pid: process.pid,
              raw: {{
                session_id: sessionId(event, directory),
                cwd: directory,
              }},
            }});
          }} else if (event.type === "session.error") {{
            await postHud("/event", {{
              agent: "opencode",
              event_name: "SessionError",
              caller_pid: process.pid,
              raw: {{
                session_id: sessionId(event, directory),
                cwd: directory,
                error:
                  event.data?.error?.message ||
                  event.properties?.error?.message ||
                  "session error",
              }},
            }});
          }} else if (event.type === "session.status") {{
            await postHud("/event", {{
              agent: "opencode",
              event_name: "SessionStatus",
              caller_pid: process.pid,
              raw: {{
                session_id: sessionId(event, directory),
                cwd: directory,
                status: event.data?.status?.type || event.properties?.status?.type || event.type,
              }},
            }});
          }}
        }}
      }} catch {{
        // AbortError on plugin unload, or a transient stream failure.
      }}
    }})();

    return () => controller.abort();
  }},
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
    let codex_detected = codex_home(home).exists();
    let codex_installed = has_hanbao_in_event_hook_map(&codex_path);

    let agy_path = agy_hooks_path(home);
    let agy_detected =
        home.join(".gemini").join("config").exists() || home.join(".gemini").join("antigravity-cli").exists();
    let agy_installed = read_json_object_or_empty(&agy_path)
        .map(|obj| obj.contains_key("hanbao-agent-hud"))
        .unwrap_or(false);

    let oc_path = opencode_plugin_path(home);
    let oc_detected = home.join(".config").join("opencode").exists();
    let oc_installed = opencode_plugin_is_v2(&oc_path);

    let wb_path = workbuddy_settings_path(home);
    let wb_detected = workbuddy_config_dir(home).exists() || home.join(".workbuddy-ai").exists();
    let wb_installed = has_hanbao_in_event_hook_map(&wb_path);

    let cb_path = codebuddy_settings_path(home);
    let cb_detected = codebuddy_config_dir(home).exists();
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
    let trae_detected = home.join(".trae").exists() || home.join(".trae-cn").exists();
    let trae_installed = has_hanbao_in_flat_hook_map(&trae_path);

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
            mode: "Hooks + JSONL 监听 · 实验性".to_string(),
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
            mode: "Hooks + 审批 + 会话监听 · 实验性".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Codebuddy,
            label: "CodeBuddy (腾讯)".to_string(),
            detected: cb_detected,
            hook_installed: cb_installed,
            config_path: cb_path.to_string_lossy().to_string(),
            mode: "Hooks + 实时审批 · 实验性".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::DeepseekHarness,
            label: "DeepSeek Harness".to_string(),
            detected: dsh_detected,
            hook_installed: dsh_installed,
            config_path: dsh_path.to_string_lossy().to_string(),
            mode: "Hooks 实时状态（需 Claude 桥） · 实验性".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Cursor,
            label: "Cursor".to_string(),
            detected: cursor_detected,
            hook_installed: cursor_installed,
            config_path: cursor_path.to_string_lossy().to_string(),
            mode: "Hooks 实时状态 · 实验性".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::GeminiCli,
            label: "Gemini CLI".to_string(),
            detected: gemini_detected,
            hook_installed: gemini_installed,
            config_path: gemini_path.to_string_lossy().to_string(),
            mode: "Hooks 实时状态 · 实验性".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::QwenCode,
            label: "Qwen Code (通义)".to_string(),
            detected: qwen_detected,
            hook_installed: qwen_installed,
            config_path: qwen_path.to_string_lossy().to_string(),
            mode: "Hooks + 实时审批 · 实验性".to_string(),
        },
        AgentIntegrationStatusDto {
            agent: AgentKind::Trae,
            label: "Trae (字节)".to_string(),
            detected: trae_detected,
            hook_installed: trae_installed,
            config_path: trae_path.to_string_lossy().to_string(),
            mode: "Hooks 实时状态 · 实验性".to_string(),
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
    if agy_statusline_script_path(storage_dir).exists() {
        let _ = write_agy_statusline_script(storage_dir);
    }
    let Some(home) = user_home_dir() else {
        return;
    };
    refresh_claude_hook_if_outdated(storage_dir, &home);
    refresh_codex_hook_if_outdated(storage_dir, &home);
    refresh_agy_hook_if_outdated(storage_dir, &home);
    refresh_opencode_plugin_if_outdated(storage_dir, &home);
    refresh_workbuddy_hook_if_outdated(storage_dir, &home);
    refresh_codebuddy_hook_if_outdated(storage_dir, &home);
    refresh_qwen_hook_if_outdated(storage_dir, &home);
    refresh_cursor_hook_if_outdated(storage_dir, &home);
    refresh_gemini_hook_if_outdated(storage_dir, &home);
    refresh_trae_hook_if_outdated(storage_dir, &home);
    refresh_dsh_hook_if_outdated(storage_dir, &home, true);
}

fn nested_hanbao_matcher(hooks: &Map<String, Value>, event: &str) -> Option<String> {
    let arr = hooks.get(event)?.as_array()?;
    for group in arr {
        if entry_is_hanbao_hook(group) {
            return group
                .get("matcher")
                .and_then(|v| v.as_str())
                .map(str::to_string);
        }
    }
    None
}

fn refresh_claude_hook_if_outdated(storage_dir: &Path, home: &Path) {
    let path = claude_settings_path(home);
    let Ok(root) = read_json_object_or_empty(&path) else {
        return;
    };
    let Some(hooks) = root.get("hooks").and_then(|v| v.as_object()) else {
        return;
    };
    let installed = hooks.values().any(|v| {
        v.as_array()
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    });
    if !installed {
        return;
    }
    let has = |event: &str| {
        hooks
            .get(event)
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    };
    if has("Notification") && has("PostToolUseFailure") && has("SessionEnd") {
        return;
    }
    let mut cleaned = root;
    strip_hanbao_from_event_hook_map(&mut cleaned);
    let _ = write_json_pretty(&path, &cleaned);
    let _ = install_hook_inner(storage_dir, home, "claude_code", true);
}

fn refresh_codex_hook_if_outdated(storage_dir: &Path, home: &Path) {
    let path = codex_hooks_path(home);
    let Ok(root) = read_json_object_or_empty(&path) else {
        return;
    };
    let Some(hooks) = root.get("hooks").and_then(|v| v.as_object()) else {
        return;
    };
    let installed = hooks.values().any(|v| {
        v.as_array()
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    });
    if !installed {
        return;
    }
    let has = |event: &str| {
        hooks
            .get(event)
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    };
    let pre_matcher = nested_hanbao_matcher(hooks, "PreToolUse");
    if has("PostToolUse") && has("UserPromptSubmit") && pre_matcher.as_deref() != Some("*") {
        return;
    }
    let mut cleaned = root;
    strip_hanbao_from_event_hook_map(&mut cleaned);
    let _ = write_json_pretty(&path, &cleaned);
    let _ = install_hook_inner(storage_dir, home, "codex", true);
}

fn refresh_opencode_plugin_if_outdated(storage_dir: &Path, home: &Path) {
    let path = opencode_plugin_path(home);
    if !path.exists() {
        return;
    }

    let expected = build_opencode_plugin_js(storage_dir);
    if fs::read_to_string(&path)
        .map(|text| text == expected)
        .unwrap_or(false)
    {
        return;
    }

    let _ = atomic_write_bytes(&path, expected.as_bytes());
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

    let pre_tool_valid = match hook.get("PreToolUse").and_then(|v| v.as_array()) {
        Some(arr) if arr.len() == 1 => {
            let group = &arr[0];
            let matcher_ok = group.get("matcher").and_then(|v| v.as_str()) == Some("ask_question");
            let handlers = group.get("hooks").and_then(|v| v.as_array());
            let no_approval_flag = handlers
                .map(|list| {
                    list.len() == 1
                        && list[0]
                            .get("command")
                            .and_then(|v| v.as_str())
                            .map(|cmd| cmd.contains(BRIDGE_SCRIPT_NAME) && !cmd.contains("-Approval"))
                            .unwrap_or(false)
                })
                .unwrap_or(false);
            matcher_ok && no_approval_flag
        }
        _ => false,
    };
    let has_post_tool_use = hook.contains_key("PostToolUse");
    let settings_path = agy_settings_path(home);
    let expected_sl_cmd = make_agy_statusline_command(&agy_statusline_script_path(storage_dir));
    let needs_statusline_install = read_json_object_or_empty(&settings_path)
        .map(|obj| match obj.get("statusLine") {
            None => true,
            Some(entry) if statusline_entry_is_hanbao(entry) => {
                entry.get("command").and_then(|v| v.as_str()) != Some(expected_sl_cmd.as_str())
                    || entry.get("stack_with_default").and_then(|v| v.as_bool()) != Some(true)
            }
            Some(_) => false,
        })
        .unwrap_or(false);

    if session_start_wrapped || !pre_tool_valid || !has_post_tool_use || needs_statusline_install {
        let _ = install_hook_inner(storage_dir, home, "agy", true);
    }
}

fn cleanup_legacy_workbuddy_flat_hooks(home: &Path) -> bool {
    let mut removed = false;
    let mut paths = vec![
        home.join(".workbuddy").join("hooks.json"),
        home.join(".workbuddy-ai").join("hooks.json"),
        workbuddy_config_dir(home).join("hooks.json"),
    ];
    paths.sort();
    paths.dedup();
    for path in paths {
        if !path.exists() {
            continue;
        }
        let Ok(mut root) = read_json_object_or_empty(&path) else {
            continue;
        };
        let before = root.clone();
        strip_hanbao_from_flat_hook_map(&mut root);
        if root == before {
            continue;
        }
        removed = true;
        if root.len() <= 1 && root.get("version").is_some() {
            let _ = fs::remove_file(&path);
        } else {
            let _ = write_json_pretty(&path, &root);
        }
    }
    removed
}

fn nested_hanbao_timeout(hooks: &Map<String, Value>, event: &str) -> Option<u64> {
    let arr = hooks.get(event)?.as_array()?;
    for group in arr {
        let Some(handlers) = group.get("hooks").and_then(|v| v.as_array()) else {
            continue;
        };
        for handler in handlers {
            let is_hanbao = handler
                .get("command")
                .and_then(|v| v.as_str())
                .map(|cmd| cmd.contains(BRIDGE_SCRIPT_NAME))
                .unwrap_or(false);
            if is_hanbao {
                return handler.get("timeout").and_then(|v| v.as_u64());
            }
        }
    }
    None
}

fn refresh_nested_hook_if_outdated(
    storage_dir: &Path,
    home: &Path,
    agent: &str,
    path: &Path,
    event: &str,
    expected_timeout: u64,
    required_events: &[&str],
) {
    let Ok(root) = read_json_object_or_empty(path) else {
        return;
    };
    let Some(hooks) = root.get("hooks").and_then(|v| v.as_object()) else {
        return;
    };
    if nested_hanbao_timeout(hooks, event).is_none() {
        return;
    }
    let has = |ev: &str| {
        hooks
            .get(ev)
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    };
    if nested_hanbao_timeout(hooks, event) == Some(expected_timeout)
        && required_events.iter().all(|ev| has(ev))
    {
        return;
    }

    let mut cleaned = root;
    strip_hanbao_from_event_hook_map(&mut cleaned);
    let _ = write_json_pretty(path, &cleaned);
    let _ = install_hook_inner(storage_dir, home, agent, true);
}

fn refresh_codebuddy_hook_if_outdated(storage_dir: &Path, home: &Path) {
    refresh_nested_hook_if_outdated(
        storage_dir,
        home,
        "codebuddy",
        &codebuddy_settings_path(home),
        "PermissionRequest",
        55,
        &["Notification", "PostToolUseFailure"],
    );
}

fn refresh_qwen_hook_if_outdated(storage_dir: &Path, home: &Path) {
    refresh_nested_hook_if_outdated(
        storage_dir,
        home,
        "qwen_code",
        &qwen_settings_path(home),
        "PermissionRequest",
        55,
        &["Notification", "PostToolUseFailure"],
    );
}

fn refresh_cursor_hook_if_outdated(storage_dir: &Path, home: &Path) {
    let path = cursor_hooks_path(home);
    let Ok(root) = read_json_object_or_empty(&path) else {
        return;
    };
    let Some(hooks) = root.get("hooks").and_then(|v| v.as_object()) else {
        return;
    };
    let Some(entries) = hooks.get("beforeShellExecution").and_then(|v| v.as_array()) else {
        return;
    };
    let Some(entry) = entries.iter().find(|item| flat_entry_is_hanbao_hook(item)) else {
        return;
    };
    let timeout_ok = entry.get("timeout").and_then(|v| v.as_u64()) == Some(5);
    let no_approval_flag = entry
        .get("command")
        .and_then(|v| v.as_str())
        .map(|cmd| !cmd.contains("-Approval"))
        .unwrap_or(false);
    if timeout_ok && no_approval_flag {
        return;
    }

    let mut cleaned = root;
    strip_hanbao_from_flat_hook_map(&mut cleaned);
    let _ = write_json_pretty(&path, &cleaned);
    let _ = install_hook_inner(storage_dir, home, "cursor", true);
}

fn refresh_workbuddy_hook_if_outdated(storage_dir: &Path, home: &Path) {
    let had_legacy = cleanup_legacy_workbuddy_flat_hooks(home);
    let path = workbuddy_settings_path(home);
    let Ok(root) = read_json_object_or_empty(&path) else {
        if had_legacy {
            let _ = install_hook_inner(storage_dir, home, "workbuddy", true);
        }
        return;
    };
    let Some(hooks) = root.get("hooks").and_then(|v| v.as_object()) else {
        if had_legacy {
            let _ = install_hook_inner(storage_dir, home, "workbuddy", true);
        }
        return;
    };

    let has = |event: &str| {
        hooks
            .get(event)
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    };
    let installed = hooks.values().any(|v| {
        v.as_array()
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    });
    if !installed {
        if had_legacy {
            let _ = install_hook_inner(storage_dir, home, "workbuddy", true);
        }
        return;
    }

    if has("PreToolUse")
        && has("PostToolUse")
        && has("PostToolUseFailure")
        && has("Notification")
        && has("PermissionRequest")
        && has("Stop")
    {
        return;
    }

    let mut cleaned = root;
    strip_hanbao_from_event_hook_map(&mut cleaned);
    let _ = write_json_pretty(&path, &cleaned);
    let _ = install_hook_inner(storage_dir, home, "workbuddy", true);
}

fn refresh_gemini_hook_if_outdated(storage_dir: &Path, home: &Path) {
    let path = gemini_cli_settings_path(home);
    let Ok(root) = read_json_object_or_empty(&path) else {
        return;
    };
    let Some(hooks) = root.get("hooks").and_then(|v| v.as_object()) else {
        return;
    };
    let installed = hooks.values().any(|v| {
        v.as_array()
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    });
    if !installed {
        return;
    }

    let has_millisecond_timeout = hooks.values().any(|v| {
        v.as_array()
            .map(|arr| {
                arr.iter().any(|group| {
                    group
                        .get("hooks")
                        .and_then(|h| h.as_array())
                        .map(|handlers| {
                            handlers.iter().any(|h| {
                                let is_hanbao = h
                                    .get("command")
                                    .and_then(|c| c.as_str())
                                    .map(|c| c.contains(BRIDGE_SCRIPT_NAME))
                                    .unwrap_or(false);
                                let timeout = h.get("timeout").and_then(|t| t.as_u64()).unwrap_or(0);
                                is_hanbao && timeout < 1000
                            })
                        })
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    });

    if has_millisecond_timeout || !hooks.contains_key("AfterAgent") {
        let _ = install_hook_inner(storage_dir, home, "gemini_cli", true);
    }
}

fn refresh_trae_hook_if_outdated(storage_dir: &Path, home: &Path) {
    let path = trae_hooks_path(home);
    let Ok(root) = read_json_object_or_empty(&path) else {
        return;
    };
    let Some(hooks) = root.get("hooks").and_then(|v| v.as_object()) else {
        return;
    };
    let has_nested = hooks.values().any(|v| {
        v.as_array()
            .map(|arr| arr.iter().any(entry_is_hanbao_hook))
            .unwrap_or(false)
    });
    let has_flat = hooks.values().any(|v| {
        v.as_array()
            .map(|arr| arr.iter().any(flat_entry_is_hanbao_hook))
            .unwrap_or(false)
    });
    if !has_nested && !has_flat {
        return;
    }

    let version_ok = root.get("version").and_then(|v| v.as_u64()) == Some(1);
    let has_flat_event = |ev: &str| {
        hooks
            .get(ev)
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().any(flat_entry_is_hanbao_hook))
            .unwrap_or(false)
    };
    let has_legacy_session_stop = hooks.contains_key("SessionStop");
    if !has_nested
        && version_ok
        && has_flat_event("Stop")
        && has_flat_event("Notification")
        && !has_legacy_session_stop
    {
        return;
    }

    let mut cleaned = root;
    strip_hanbao_from_event_hook_map(&mut cleaned);
    strip_hanbao_from_flat_hook_map(&mut cleaned);
    let _ = write_json_pretty(&path, &cleaned);
    let _ = install_hook_inner(storage_dir, home, "trae", true);
}

fn refresh_dsh_hook_if_outdated(storage_dir: &Path, home: &Path, use_dsh_env: bool) {
    let path = dsh_hooks_path(home, use_dsh_env);
    let Ok(root) = read_json_object_or_empty(&path) else {
        return;
    };
    let Some(hooks) = root.get("hooks").and_then(|v| v.as_object()) else {
        return;
    };
    let has_hanbao_permission_request = hooks
        .get("PermissionRequest")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().any(entry_is_hanbao_hook))
        .unwrap_or(false);
    if !has_hanbao_permission_request {
        return;
    }

    let mut cleaned = root;
    strip_hanbao_from_event_hook_map(&mut cleaned);
    let _ = write_json_pretty(&path, &cleaned);
    let _ = install_hook_inner(storage_dir, home, "deepseek_harness", true);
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
            merge_event_hook_map_with_options(
                &mut root,
                &script_path,
                "claude_code",
                &[
                    ("UserPromptSubmit", false, 5, None, true),
                    ("PreToolUse", false, 5, Some(""), true),
                    ("PostToolUse", false, 5, Some(""), true),
                    ("PostToolUseFailure", false, 5, Some(""), true),
                    ("Notification", false, 5, Some(""), true),
                    ("PermissionRequest", true, 120, Some(""), false),
                    ("Stop", false, 5, None, true),
                    ("SessionEnd", false, 5, None, true),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 Claude Code 钩子: {}", path.display()))
        }
        "codex" => {
            let path = codex_hooks_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_event_hook_map_with_matcher(
                &mut root,
                &script_path,
                "codex",
                &[
                    ("SessionStart", false, 5, None),
                    ("UserPromptSubmit", false, 5, None),
                    ("PreToolUse", false, 5, Some(".*")),
                    ("PostToolUse", false, 5, Some(".*")),
                    ("PermissionRequest", true, 120, Some(".*")),
                    ("Stop", false, 5, None),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!(
                "已写入 Codex 钩子: {}（请在 Codex 中运行 /hooks 信任后生效）",
                path.display()
            ))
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

            // agy has no "would ask" signal for PreToolUse: every registered
            // PreToolUse hook must return allow/ask/deny for *every* matching
            // tool call. Never register run_command or "*" here so agy's own
            // command permission policy keeps working. Only observe `ask_question`
            // (non-approval, returning {"decision":"allow"}) so Hanbao pops up
            // a "待选择" reminder immediately when agy actually asks the user.
            {
                let ask_cmd = make_hook_command(&script_path, "agy", "PreToolUse", false);
                let mut h_ask = Map::new();
                h_ask.insert("type".to_string(), json!("command"));
                h_ask.insert("command".to_string(), json!(ask_cmd));
                h_ask.insert("timeout".to_string(), json!(5));
                hanbao_hook.insert(
                    "PreToolUse".to_string(),
                    Value::Array(vec![json!({
                        "matcher": "ask_question",
                        "hooks": [Value::Object(h_ask)]
                    })]),
                );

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

            let statusline_script = write_agy_statusline_script(storage_dir)?;
            let settings_path = agy_settings_path(home);
            let mut settings_root = read_json_object_or_empty(&settings_path)?;
            let preserved_custom = match settings_root.get("statusLine") {
                Some(existing) if !statusline_entry_is_hanbao(existing) => true,
                _ => {
                    settings_root.insert(
                        "statusLine".to_string(),
                        json!({
                            "type": "command",
                            "command": make_agy_statusline_command(&statusline_script),
                            "stack_with_default": true
                        }),
                    );
                    write_json_pretty(&settings_path, &settings_root)?;
                    false
                }
            };

            if preserved_custom {
                Ok(format!(
                    "已写入 agy 钩子: {}（保留了已有的自定义 statusLine）",
                    path.display()
                ))
            } else {
                Ok(format!(
                    "已写入 agy 钩子与 statusLine 监听: {}",
                    path.display()
                ))
            }
        }
        "opencode" => {
            let path = opencode_plugin_path(home);
            let js = build_opencode_plugin_js(storage_dir);
            atomic_write_bytes(&path, js.as_bytes())?;
            Ok(format!("已写入 OpenCode 插件: {}", path.display()))
        }
        "workbuddy" => {
            let path = workbuddy_settings_path(home);
            cleanup_legacy_workbuddy_flat_hooks(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_event_hook_map(
                &mut root,
                &script_path,
                "workbuddy",
                &[
                    ("SessionStart", false, 5),
                    ("UserPromptSubmit", false, 5),
                    ("PreToolUse", false, 5),
                    ("PostToolUse", false, 5),
                    ("PostToolUseFailure", false, 5),
                    ("PermissionRequest", true, 55),
                    ("Stop", false, 5),
                    ("Notification", false, 5),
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
                    ("PostToolUseFailure", false, 5),
                    ("Notification", false, 5),
                    ("PermissionRequest", true, 55),
                    ("Stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 CodeBuddy 钩子: {}", path.display()))
        }
        "deepseek_harness" => {
            let path = dsh_hooks_path(home, use_dsh_env);
            let mut root = read_json_object_or_empty(&path)?;
            // DSH's Claude bridge currently supports seven events and does not
            // include PermissionRequest, so registering it only creates a dead
            // hook. Status/context events are still useful.
            merge_event_hook_map(
                &mut root,
                &script_path,
                "deepseek_harness",
                &[
                    ("SessionStart", false, 5),
                    ("UserPromptSubmit", false, 5),
                    ("PreToolUse", false, 5),
                    ("PostToolUse", false, 5),
                    ("Stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!(
                "已写入 DeepSeek Harness 钩子: {}（需在 cordis.patch.yml 的 Claude 桥接插件中将 configPath 指向此文件）",
                path.display()
            ))
        }
        "cursor" => {
            let path = cursor_hooks_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_flat_hook_map(
                &mut root,
                &script_path,
                "cursor",
                &[
                    ("beforeShellExecution", false, 5),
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
            merge_gemini_hook_map(
                &mut root,
                &script_path,
                &[
                    ("BeforeAgent", false, 5),
                    ("BeforeTool", false, 5),
                    ("AfterTool", false, 5),
                    ("AfterAgent", false, 5),
                    ("Notification", false, 5),
                    ("SessionEnd", false, 5),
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
                    ("PostToolUseFailure", false, 5),
                    ("Notification", false, 5),
                    ("PermissionRequest", true, 55),
                    ("Stop", false, 5),
                ],
            );
            write_json_pretty(&path, &root)?;
            Ok(format!("已写入 Qwen Code 钩子: {}", path.display()))
        }
        "trae" => {
            let path = trae_hooks_path(home);
            let mut root = read_json_object_or_empty(&path)?;
            merge_trae_hook_map(
                &mut root,
                &script_path,
                &[
                    ("SessionStart", false, 5),
                    ("UserPromptSubmit", false, 5),
                    ("PreToolUse", false, 5),
                    ("PostToolUse", false, 5),
                    ("Stop", false, 5),
                    ("Notification", false, 5),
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
            let settings_path = agy_settings_path(home);
            if settings_path.exists() {
                let mut settings_root = read_json_object_or_empty(&settings_path)?;
                if settings_root
                    .get("statusLine")
                    .map(statusline_entry_is_hanbao)
                    .unwrap_or(false)
                {
                    settings_root.remove("statusLine");
                    write_json_pretty(&settings_path, &settings_root)?;
                }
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
            let path = workbuddy_settings_path(home);
            if path.exists() {
                let mut root = read_json_object_or_empty(&path)?;
                strip_hanbao_from_event_hook_map(&mut root);
                write_json_pretty(&path, &root)?;
            }
            cleanup_legacy_workbuddy_flat_hooks(home);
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
                strip_hanbao_from_flat_hook_map(&mut root);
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
        assert_eq!(pre_tools[1]["matcher"], "");
        assert_eq!(pre_tools[1]["hooks"][0]["async"], true);
        assert!(after_install["hooks"].get("Notification").is_some());
        assert!(after_install["hooks"].get("PostToolUseFailure").is_some());
        assert!(after_install["hooks"].get("SessionEnd").is_some());
        assert_eq!(
            after_install["hooks"]["PermissionRequest"][0]["hooks"][0].get("async"),
            None
        );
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

        let codex_installed = read_json_object_or_empty(&codex_hooks_path(&home)).unwrap();
        assert!(codex_installed["hooks"].get("UserPromptSubmit").is_some());
        assert!(codex_installed["hooks"].get("PostToolUse").is_some());
        assert_eq!(
            codex_installed["hooks"]["PreToolUse"][0]["matcher"],
            ".*"
        );
        assert_eq!(
            codex_installed["hooks"]["PermissionRequest"][0]["matcher"],
            ".*"
        );

        let oc_js = fs::read_to_string(opencode_plugin_path(&home)).unwrap();
        assert!(oc_js.contains("export default"));
        assert!(oc_js.contains("id: \"hanbao.agent-hud\""));
        assert!(oc_js.contains("setup(ctx)"));
        assert!(oc_js.contains("session.error"));
        assert!(oc_js.contains("SessionError"));
        assert!(!oc_js.contains("HanbaoAgentHudPlugin"));
        assert!(!oc_js.contains("120000"));

        let agy_installed = read_json_object_or_empty(&agy_hooks_path(&home)).unwrap();
        let agy_hud = &agy_installed["hanbao-agent-hud"];
        // Flat lifecycle events must NOT use {"hooks":[...]} wrapper
        for flat_ev in ["SessionStart", "PreInvocation", "PostInvocation", "Stop"] {
            let first = &agy_hud[flat_ev].as_array().unwrap()[0];
            assert!(first.get("hooks").is_none(), "{flat_ev} should be flat handler");
            assert_eq!(first["type"], "command");
        }
        // agy PreToolUse must only match ask_question (non-approval), never
        // run_command or "*", so native command permissions are preserved while
        // user questions still surface immediately in Hanbao.
        let pre_arr = agy_hud["PreToolUse"].as_array().unwrap();
        assert_eq!(pre_arr.len(), 1);
        assert_eq!(pre_arr[0]["matcher"], "ask_question");
        let pre_cmd = pre_arr[0]["hooks"][0]["command"].as_str().unwrap();
        assert!(!pre_cmd.contains("-Approval"));
        assert!(agy_hud.get("PostToolUse").is_some());

        let ps_script = fs::read_to_string(bridge_script_path(&storage)).unwrap();
        assert!(ps_script.contains(r#"{"decision":"ask"}"#));
        assert!(ps_script.contains(r#"{"decision":"allow"}"#));

        let agy_settings = read_json_object_or_empty(&agy_settings_path(&home)).unwrap();
        let sl = &agy_settings["statusLine"];
        assert_eq!(sl["type"], "command");
        assert_eq!(sl["stack_with_default"], true);
        assert!(sl["command"]
            .as_str()
            .unwrap()
            .contains(AGY_STATUSLINE_SCRIPT_NAME));
        assert!(agy_statusline_script_path(&storage).exists());

        let statuses = detect_integrations_with_home(&storage, &home);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Codex).unwrap().hook_installed);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Agy).unwrap().hook_installed);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Opencode).unwrap().hook_installed);

        uninstall_hook_with_home(&storage, &home, "agy").unwrap();
        let agy_after = read_json_object_or_empty(&agy_hooks_path(&home)).unwrap();
        assert!(agy_after.contains_key("user-linter"));
        assert!(!agy_after.contains_key("hanbao-agent-hud"));
        let agy_settings_after = read_json_object_or_empty(&agy_settings_path(&home)).unwrap();
        assert!(!agy_settings_after.contains_key("statusLine"));

        uninstall_hook_with_home(&storage, &home, "codex").unwrap();
        uninstall_hook_with_home(&storage, &home, "opencode").unwrap();
        assert!(!opencode_plugin_path(&home).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refresh_opencode_plugin_migrates_v1_file_to_v2() {
        let dir = temp_test_dir("opencode_refresh");
        let storage = dir.join("storage");
        let home = dir.join("home");
        let plugin_path = opencode_plugin_path(&home);
        fs::create_dir_all(plugin_path.parent().unwrap()).unwrap();

        let legacy = r#"export const HanbaoAgentHudPlugin = async ({ directory }) => ({
  "tool.execute.before": async () => {},
});"#;
        fs::write(&plugin_path, legacy).unwrap();
        assert!(!opencode_plugin_is_v2(&plugin_path));

        refresh_opencode_plugin_if_outdated(&storage, &home);

        let migrated = fs::read_to_string(&plugin_path).unwrap();
        assert!(opencode_plugin_is_v2(&plugin_path));
        assert!(migrated.contains("export default"));
        assert!(migrated.contains("id: \"hanbao.agent-hud\""));
        assert!(migrated.contains("setup(ctx)"));
        assert!(migrated.contains("if (event.effect !== \"ask\") return;"));
        assert!(!migrated.contains("HanbaoAgentHudPlugin"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cursor_and_workbuddy_flat_hooks_preserve_existing_entries() {
        let dir = temp_test_dir("cursor_wb");
        let storage = dir.join("storage");
        let home = dir.join("home");
        fs::create_dir_all(home.join(".cursor")).unwrap();
        fs::create_dir_all(home.join(".workbuddy")).unwrap();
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

        // Older Hanbao builds wrote Cursor-style hooks into a separate file;
        // installing/refreshing must migrate away from it.
        fs::write(
            home.join(".workbuddy-ai").join("hooks.json"),
            serde_json::to_string_pretty(&json!({
                "version": 1,
                "hooks": {
                    "sessionStart": [
                        { "command": "powershell.exe -File C:\\hanbao-agent-hook.ps1", "timeout": 5 }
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
        assert_eq!(cur_after["hooks"]["beforeShellExecution"][1]["timeout"], 5);
        assert!(!cur_after["hooks"]["beforeShellExecution"][1]["command"]
            .as_str()
            .unwrap()
            .contains("-Approval"));

        let wb_after = read_json_object_or_empty(&workbuddy_settings_path(&home)).unwrap();
        assert!(has_hanbao_in_event_hook_map(&workbuddy_settings_path(&home)));
        assert!(wb_after["hooks"].get("PermissionRequest").is_some());
        assert!(wb_after["hooks"].get("PreToolUse").is_some());
        assert!(wb_after["hooks"].get("PostToolUseFailure").is_some());
        assert!(wb_after["hooks"].get("Notification").is_some());

        let statuses = detect_integrations_with_home(&storage, &home);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Cursor).unwrap().hook_installed);
        assert!(statuses.iter().find(|s| s.agent == AgentKind::Workbuddy).unwrap().hook_installed);

        uninstall_hook_with_home(&storage, &home, "cursor").unwrap();
        let cur_uninstalled = read_json_object_or_empty(&cursor_hooks_path(&home)).unwrap();
        assert_eq!(cur_uninstalled["hooks"]["beforeShellExecution"].as_array().unwrap().len(), 1);
        assert!(!has_hanbao_in_flat_hook_map(&cursor_hooks_path(&home)));

        uninstall_hook_with_home(&storage, &home, "workbuddy").unwrap();
        assert!(!has_hanbao_in_event_hook_map(&workbuddy_settings_path(&home)));
        assert!(!home.join(".workbuddy-ai").join("hooks.json").exists());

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
        fs::create_dir_all(home.join(".trae-cn")).unwrap();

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
        assert_eq!(
            gem_after["hooks"]["BeforeTool"][0]["hooks"][0]["timeout"],
            5000
        );
        assert!(gem_after["hooks"].get("AfterAgent").is_some());
        assert!(gem_after["hooks"].get("Notification").is_some());

        let trae_after = read_json_object_or_empty(&trae_hooks_path(&home)).unwrap();
        assert_eq!(trae_after["version"], 1);
        assert!(trae_after["hooks"].get("Stop").is_some());
        assert!(trae_after["hooks"].get("SessionStop").is_none());
        assert!(trae_after["hooks"].get("Notification").is_some());
        assert!(trae_after["hooks"]["Stop"][0].get("hooks").is_none());
        assert_eq!(trae_after["hooks"]["Stop"][0]["type"], "command");
        assert_eq!(trae_after["hooks"]["PreToolUse"][0]["matcher"], "*");
        assert!(trae_after["hooks"]["PreToolUse"][0].get("hooks").is_none());

        let dsh_after = read_json_object_or_empty(&dsh_hooks_path(&home, false)).unwrap();
        assert!(dsh_after["hooks"].get("PermissionRequest").is_none());
        assert!(dsh_after["hooks"].get("PreToolUse").is_some());
        assert!(dsh_after["hooks"].get("Stop").is_some());

        for id in ["codebuddy", "deepseek_harness", "gemini_cli", "qwen_code", "trae"] {
            uninstall_hook_with_home(&storage, &home, id).unwrap();
        }
        let gem_clean = read_json_object_or_empty(&gemini_cli_settings_path(&home)).unwrap();
        assert_eq!(gem_clean["theme"], "dark");
        assert!(!has_hanbao_in_event_hook_map(&gemini_cli_settings_path(&home)));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refresh_migrates_gemini_timeout_trae_stop_and_dsh_permission_hook() {
        let dir = temp_test_dir("legacy_cli_hooks");
        let storage = dir.join("storage");
        let home = dir.join("home");
        fs::create_dir_all(home.join(".gemini")).unwrap();
        fs::create_dir_all(home.join(".trae-cn")).unwrap();
        fs::create_dir_all(home.join(".dsh")).unwrap();

        let script = "powershell.exe -File C:\\hanbao-agent-hook.ps1";
        let legacy_gemini = json!({
            "theme": "dark",
            "hooks": {
                "BeforeTool": [{
                    "matcher": ".*",
                    "hooks": [{ "type": "command", "command": script, "timeout": 5 }]
                }]
            }
        });
        fs::write(
            gemini_cli_settings_path(&home),
            serde_json::to_string_pretty(&legacy_gemini).unwrap(),
        )
        .unwrap();

        let legacy_trae = json!({
            "hooks": {
                "SessionStop": [{ "hooks": [{ "type": "command", "command": script, "timeout": 5 }] }]
            }
        });
        fs::write(
            trae_hooks_path(&home),
            serde_json::to_string_pretty(&legacy_trae).unwrap(),
        )
        .unwrap();

        let legacy_dsh = json!({
            "hooks": {
                "PreToolUse": [{ "hooks": [{ "type": "command", "command": script }] }],
                "PermissionRequest": [{ "hooks": [{ "type": "command", "command": script }] }]
            }
        });
        fs::write(
            dsh_hooks_path(&home, false),
            serde_json::to_string_pretty(&legacy_dsh).unwrap(),
        )
        .unwrap();

        refresh_gemini_hook_if_outdated(&storage, &home);
        refresh_trae_hook_if_outdated(&storage, &home);
        refresh_dsh_hook_if_outdated(&storage, &home, false);

        let gemini = read_json_object_or_empty(&gemini_cli_settings_path(&home)).unwrap();
        assert_eq!(gemini["theme"], "dark");
        assert_eq!(gemini["hooks"]["BeforeTool"][0]["hooks"][0]["timeout"], 5000);
        assert!(gemini["hooks"].get("AfterAgent").is_some());

        let trae = read_json_object_or_empty(&trae_hooks_path(&home)).unwrap();
        assert_eq!(trae["version"], 1);
        assert!(trae["hooks"].get("Stop").is_some());
        assert!(trae["hooks"].get("SessionStop").is_none());
        assert!(trae["hooks"]["Stop"][0].get("hooks").is_none());
        assert_eq!(trae["hooks"]["Stop"][0]["type"], "command");

        let dsh = read_json_object_or_empty(&dsh_hooks_path(&home, false)).unwrap();
        assert!(dsh["hooks"].get("PermissionRequest").is_none());
        assert!(dsh["hooks"].get("Stop").is_some());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refresh_shortens_approval_timeouts_for_sixty_second_hosts() {
        let dir = temp_test_dir("approval_timeout_refresh");
        let storage = dir.join("storage");
        let home = dir.join("home");
        fs::create_dir_all(home.join(".codebuddy")).unwrap();
        fs::create_dir_all(home.join(".qwen")).unwrap();
        fs::create_dir_all(home.join(".cursor")).unwrap();

        let script = "powershell.exe -File C:\\hanbao-agent-hook.ps1";
        let nested = json!({
            "hooks": {
                "PermissionRequest": [{
                    "matcher": "*",
                    "hooks": [{ "type": "command", "command": script, "timeout": 120 }]
                }]
            }
        });
        fs::write(
            codebuddy_settings_path(&home),
            serde_json::to_string_pretty(&nested).unwrap(),
        )
        .unwrap();
        fs::write(
            qwen_settings_path(&home),
            serde_json::to_string_pretty(&nested).unwrap(),
        )
        .unwrap();
        fs::write(
            cursor_hooks_path(&home),
            serde_json::to_string_pretty(&json!({
                "version": 1,
                "hooks": {
                    "beforeShellExecution": [
                        { "command": script, "timeout": 120, "failClosed": false }
                    ]
                }
            }))
            .unwrap(),
        )
        .unwrap();

        refresh_codebuddy_hook_if_outdated(&storage, &home);
        refresh_qwen_hook_if_outdated(&storage, &home);
        refresh_cursor_hook_if_outdated(&storage, &home);

        let cb = read_json_object_or_empty(&codebuddy_settings_path(&home)).unwrap();
        assert_eq!(
            nested_hanbao_timeout(cb["hooks"].as_object().unwrap(), "PermissionRequest"),
            Some(55)
        );
        assert!(cb["hooks"].get("Notification").is_some());
        assert!(cb["hooks"].get("PostToolUseFailure").is_some());
        let qwen = read_json_object_or_empty(&qwen_settings_path(&home)).unwrap();
        assert_eq!(
            nested_hanbao_timeout(qwen["hooks"].as_object().unwrap(), "PermissionRequest"),
            Some(55)
        );
        assert!(qwen["hooks"].get("Notification").is_some());
        assert!(qwen["hooks"].get("PostToolUseFailure").is_some());
        let cursor = read_json_object_or_empty(&cursor_hooks_path(&home)).unwrap();
        assert_eq!(
            cursor["hooks"]["beforeShellExecution"][0]["timeout"],
            5
        );
        assert!(!cursor["hooks"]["beforeShellExecution"][0]["command"]
            .as_str()
            .unwrap()
            .contains("-Approval"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refresh_migrates_claude_and_codex_legacy_hooks() {
        let dir = temp_test_dir("claude_codex_migrate");
        let storage = dir.join("storage");
        let home = dir.join("home");
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();

        let script = "powershell.exe -File C:\\hanbao-agent-hook.ps1";
        fs::write(
            claude_settings_path(&home),
            serde_json::to_string_pretty(&json!({
                "hooks": {
                    "PreToolUse": [{ "matcher": "*", "hooks": [{ "type": "command", "command": script, "timeout": 5 }] }]
                }
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            codex_hooks_path(&home),
            serde_json::to_string_pretty(&json!({
                "hooks": {
                    "PreToolUse": [{ "matcher": "*", "hooks": [{ "type": "command", "command": script, "timeout": 5 }] }]
                }
            }))
            .unwrap(),
        )
        .unwrap();

        refresh_claude_hook_if_outdated(&storage, &home);
        refresh_codex_hook_if_outdated(&storage, &home);

        let claude = read_json_object_or_empty(&claude_settings_path(&home)).unwrap();
        assert!(claude["hooks"].get("Notification").is_some());
        assert!(claude["hooks"].get("PostToolUseFailure").is_some());
        assert!(claude["hooks"].get("SessionEnd").is_some());
        assert_eq!(claude["hooks"]["PreToolUse"][0]["matcher"], "");
        assert_eq!(claude["hooks"]["PreToolUse"][0]["hooks"][0]["async"], true);

        let codex = read_json_object_or_empty(&codex_hooks_path(&home)).unwrap();
        assert!(codex["hooks"].get("UserPromptSubmit").is_some());
        assert!(codex["hooks"].get("PostToolUse").is_some());
        assert_eq!(codex["hooks"]["PreToolUse"][0]["matcher"], ".*");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refresh_agy_hook_migrates_to_ask_question_only_pretooluse() {
        let dir = temp_test_dir("agy_migrate");
        let storage = dir.join("storage");
        let home = dir.join("home");
        fs::create_dir_all(home.join(".gemini").join("config")).unwrap();

        let legacy = json!({
            "hanbao-agent-hud": {
                "SessionStart": [{ "type": "command", "command": "old.ps1", "timeout": 5 }],
                "PreToolUse": [
                    { "matcher": "*", "hooks": [{ "type": "command", "command": "old.ps1", "timeout": 5 }] },
                    { "matcher": "run_command", "hooks": [{ "type": "command", "command": "old.ps1 -Approval", "timeout": 120 }] }
                ],
                "Stop": [{ "type": "command", "command": "old.ps1", "timeout": 5 }]
            }
        });
        fs::write(agy_hooks_path(&home), serde_json::to_string_pretty(&legacy).unwrap()).unwrap();

        refresh_agy_hook_if_outdated(&storage, &home);

        let migrated = read_json_object_or_empty(&agy_hooks_path(&home)).unwrap();
        let hud = migrated["hanbao-agent-hud"].as_object().unwrap();
        let pre_arr = hud["PreToolUse"].as_array().unwrap();
        assert_eq!(pre_arr.len(), 1);
        assert_eq!(pre_arr[0]["matcher"], "ask_question");
        assert!(!pre_arr[0]["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .contains("-Approval"));
        assert!(hud.get("PostToolUse").is_some());
        assert!(hud.get("SessionStart").is_some());
        assert!(hud.get("Stop").is_some());

        let settings = read_json_object_or_empty(&agy_settings_path(&home)).unwrap();
        let sl = &settings["statusLine"];
        assert_eq!(sl["type"], "command");
        assert_eq!(sl["stack_with_default"], true);
        assert!(sl["command"]
            .as_str()
            .unwrap()
            .contains(AGY_STATUSLINE_SCRIPT_NAME));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_install_and_uninstall_preserve_custom_statusline() {
        let dir = temp_test_dir("agy_custom_sl");
        let storage = dir.join("storage");
        let home = dir.join("home");
        fs::create_dir_all(agy_settings_path(&home).parent().unwrap()).unwrap();
        fs::write(
            agy_settings_path(&home),
            serde_json::to_string_pretty(&json!({
                "statusLine": {
                    "type": "command",
                    "command": "my-custom-statusline.cmd",
                    "stack_with_default": false
                },
                "theme": "dark"
            }))
            .unwrap(),
        )
        .unwrap();

        let msg = install_hook_with_home(&storage, &home, "agy").unwrap();
        assert!(msg.contains("保留了已有的自定义 statusLine"));

        refresh_agy_hook_if_outdated(&storage, &home);

        let after_install = read_json_object_or_empty(&agy_settings_path(&home)).unwrap();
        assert_eq!(after_install["statusLine"]["command"], "my-custom-statusline.cmd");
        assert_eq!(after_install["theme"], "dark");

        uninstall_hook_with_home(&storage, &home, "agy").unwrap();
        let after_uninstall = read_json_object_or_empty(&agy_settings_path(&home)).unwrap();
        assert_eq!(after_uninstall["statusLine"]["command"], "my-custom-statusline.cmd");
        assert_eq!(after_uninstall["theme"], "dark");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_statusline_command_avoids_literal_quotes() {
        let plain = Path::new(r"C:\Users\TME\AppData\Roaming\hanbao\hooks\hanbao-agy-statusline.ps1");
        let cmd_plain = make_agy_statusline_command(plain);
        assert_eq!(
            cmd_plain,
            r"powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\Users\TME\AppData\Roaming\hanbao\hooks\hanbao-agy-statusline.ps1"
        );
        assert!(!cmd_plain.contains('"'));

        let spaced = Path::new(r"C:\Users\First Last\AppData\Roaming\hanbao\hooks\hanbao-agy-statusline.ps1");
        let cmd_spaced = make_agy_statusline_command(spaced);
        assert_eq!(
            cmd_spaced,
            r"powershell.exe -NoProfile -ExecutionPolicy Bypass -Command .('C:\Users\First Last\AppData\Roaming\hanbao\hooks\hanbao-agy-statusline.ps1')"
        );
        assert!(!cmd_spaced.contains('"'));
    }
}
