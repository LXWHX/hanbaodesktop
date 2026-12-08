use super::common::{
    atomic_write_bytes, clamp_pct, empty_snapshot, make_window, now_unix_secs, parse_ts_flexible,
    FetchError, StoredAccount,
};
use super::crypto::{decode_jwt_payload, sha256_hex};
use crate::winhttp::{self, HttpRequestOptions};
use hanbao_core::{
    AiQuotaAmountDto, AiQuotaAntigravityDto, AiQuotaDiscoveredDto, AiQuotaKiroPoolDto,
    AiQuotaSnapshotDto, AiQuotaWindowDto,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FIVE_HOURS: i64 = 5 * 60 * 60;
const SEVEN_DAYS: i64 = 7 * 24 * 60 * 60;

fn user_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

fn appdata_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

fn localappdata_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

fn window_label_from_secs(secs: Option<i64>, fallback: &str) -> String {
    match secs {
        Some(s) if (s - FIVE_HOURS).abs() <= 300 => "5 小时".to_string(),
        Some(s) if (s - SEVEN_DAYS).abs() <= 3600 => "本周".to_string(),
        Some(s) if s > 0 && s < 3600 => format!("{} 分钟", (s / 60).max(1)),
        Some(s) if s >= 3600 && s < 86400 => format!("{} 小时", s / 3600),
        Some(s) if s >= 86400 => format!("{} 天", s / 86400),
        _ => fallback.to_string(),
    }
}

/* ================================================================
   1. CODEX
   ================================================================ */

pub fn discover_codex(existing_slots: &HashSet<String>) -> Vec<AiQuotaDiscoveredDto> {
    let mut candidates = Vec::new();
    if let Ok(home) = std::env::var("CODEX_HOME") {
        let p = PathBuf::from(home).join("auth.json");
        if p.is_file() {
            candidates.push(p);
        }
    }
    if let Some(home) = user_home() {
        let p = home.join(".codex").join("auth.json");
        if p.is_file() && !candidates.contains(&p) {
            candidates.push(p);
        }
    }

    let mut out = Vec::new();
    for path in candidates {
        if let Ok((_tok, _acc_id, slot, email)) = read_codex_auth(&path) {
            let alias = email.unwrap_or_else(|| "Codex 本机".to_string());
            out.push(AiQuotaDiscoveredDto {
                provider: "codex".to_string(),
                alias,
                source: path.to_string_lossy().to_string(),
                slot: slot.clone(),
                already_added: existing_slots.contains(&slot),
                detail: format!("本机凭证 {}", path.display()),
            });
        }
    }
    out
}

pub fn read_codex_auth(path: &Path) -> Result<(String, Option<String>, String, Option<String>), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("读取 Codex 凭证失败: {e}"))?;
    let val: serde_json::Value = serde_json::from_str(&raw).map_err(|e| format!("解析 Codex JSON 失败: {e}"))?;
    let root = val.get("auth_json").unwrap_or(&val);

    let token = root
        .pointer("/tokens/access_token")
        .and_then(|v| v.as_str())
        .or_else(|| root.get("access_token").and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Codex auth.json 缺少 access_token")?
        .to_string();

    let jwt = decode_jwt_payload(&token);
    let account_id = root
        .pointer("/tokens/account_id")
        .and_then(|v| v.as_str())
        .or_else(|| root.get("account_id").and_then(|v| v.as_str()))
        .or_else(|| {
            jwt.as_ref()
                .and_then(|j| j.pointer("/https:~1~1api.openai.com~1auth/chatgpt_account_id"))
                .and_then(|v| v.as_str())
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let user_id = jwt
        .as_ref()
        .and_then(|j| {
            j.pointer("/https:~1~1api.openai.com~1auth/chatgpt_user_id")
                .and_then(|v| v.as_str())
                .or_else(|| j.get("sub").and_then(|v| v.as_str()))
        })
        .unwrap_or("unknown");

    let email = jwt
        .as_ref()
        .and_then(|j| {
            j.pointer("/https:~1~1api.openai.com~1profile/email")
                .and_then(|v| v.as_str())
                .or_else(|| j.get("email").and_then(|v| v.as_str()))
        })
        .map(|s| s.to_string());

    let identity = format!(
        "{}:{}",
        account_id.as_deref().unwrap_or("none"),
        user_id
    );
    let slot = format!("codex-{}", &sha256_hex(identity.as_bytes())[..24]);
    Ok((token, account_id, slot, email))
}

pub fn fetch_codex(acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let path = PathBuf::from(&acc.source);
    let mtime_before = fs::metadata(&path).and_then(|m| m.modified()).ok();
    let (token, account_id, _slot, _email) =
        read_codex_auth(&path).map_err(|e| FetchError::reauth(e))?;

    let mut headers = vec![
        ("Authorization", format!("Bearer {}", token)),
        ("Accept", "application/json".to_string()),
        ("User-Agent", "codex-cli/Hanbao".to_string()),
    ];
    if let Some(id) = account_id {
        headers.push(("ChatGPT-Account-Id", id));
    }
    let hdr_refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let resp = winhttp::request(
        "GET",
        "https://chatgpt.com/backend-api/wham/usage",
        &hdr_refs,
        None,
        &HttpRequestOptions::default(),
    )
    .map_err(FetchError::transient)?;

    let mtime_after = fs::metadata(&path).and_then(|m| m.modified()).ok();
    if mtime_before != mtime_after {
        return Err(FetchError::cooldown("Codex 凭证刚发生变更，等待下次刷新", 10));
    }

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth(format!(
            "Codex 授权已失效 (HTTP {})，请重新登录 Codex CLI",
            resp.status
        )));
    }
    if resp.status == 429 {
        return Err(FetchError::cooldown(
            "Codex 请求过于频繁 (429)",
            resp.retry_after_secs.unwrap_or(180),
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!(
            "Codex 查询失败 (HTTP {})",
            resp.status
        )));
    }

    parse_codex_usage(&resp.body).map_err(FetchError::transient)
}

pub fn parse_codex_usage(body: &str) -> Result<AiQuotaSnapshotDto, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Codex JSON 解析失败: {e}"))?;
    let plan = val
        .get("plan_type")
        .and_then(|v| v.as_str())
        .unwrap_or("Codex")
        .to_string();

    let parse_win = |w: &serde_json::Value, fallback: &str| -> Option<AiQuotaWindowDto> {
        let used_pct = w.get("used_percent").and_then(|v| v.as_f64())?;
        let secs = w.get("limit_window_seconds").and_then(|v| v.as_i64());
        let reset = w.get("reset_at").and_then(parse_ts_flexible);
        let label = window_label_from_secs(secs, fallback);
        Some(make_window(label, secs, clamp_pct(100.0 - used_pct), reset))
    };

    let mut snap = empty_snapshot(plan);
    if let Some(rl) = val.get("rate_limit") {
        if let Some(w) = rl.get("primary_window").and_then(|w| parse_win(w, "主窗口")) {
            snap.windows.push(w);
        }
        if let Some(w) = rl.get("secondary_window").and_then(|w| parse_win(w, "周窗口")) {
            snap.windows.push(w);
        }
    }
    if let Some(extras) = val.get("additional_rate_limits").and_then(|v| v.as_array()) {
        for item in extras {
            let name = item
                .get("limit_name")
                .or_else(|| item.get("limit_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("额外");
            if let Some(rl) = item.get("rate_limit") {
                if let Some(mut w) = rl.get("primary_window").and_then(|w| parse_win(w, name)) {
                    w.label = format!("{} · {}", name, w.label);
                    snap.extra.push(w);
                }
            }
        }
    }
    Ok(snap)
}

/* ================================================================
   2. KIMI CODE
   ================================================================ */

pub fn discover_kimi(existing_slots: &HashSet<String>) -> Vec<AiQuotaDiscoveredDto> {
    let mut out = Vec::new();
    let Some(home) = user_home() else { return out };
    let candidates = [
        home.join(".kimi").join("credentials").join("kimi-code.json"),
        home.join(".kimi-code").join("credentials").join("kimi-code.json"),
    ];
    for p in candidates {
        if p.is_file() {
            if let Ok((_tok, slot)) = read_kimi_auth(&p) {
                out.push(AiQuotaDiscoveredDto {
                    provider: "kimi".to_string(),
                    alias: "Kimi Code 本机".to_string(),
                    source: p.to_string_lossy().to_string(),
                    slot: slot.clone(),
                    already_added: existing_slots.contains(&slot),
                    detail: format!("本机凭证 {}", p.display()),
                });
            }
        }
    }
    out
}

fn read_kimi_auth(path: &Path) -> Result<(String, String), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("读取 Kimi 凭证失败: {e}"))?;
    let val: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("解析 Kimi JSON 失败: {e}"))?;
    let token = val
        .get("access_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Kimi 凭证缺少 access_token")?
        .to_string();

    let jwt = decode_jwt_payload(&token);
    let exp = val
        .get("expires_at")
        .and_then(parse_ts_flexible)
        .or_else(|| jwt.as_ref().and_then(|j| j.get("exp")).and_then(parse_ts_flexible));
    if let Some(exp_ts) = exp {
        if exp_ts > 0 && exp_ts <= now_unix_secs() + 10 {
            return Err("Kimi access_token 已过期，请在终端重新登录 kimi".to_string());
        }
    }

    let uid = jwt
        .as_ref()
        .and_then(|j| j.get("user_id").or_else(|| j.get("sub")).and_then(|v| v.as_str()))
        .unwrap_or("default");
    let slot = format!("kimi-{}", &sha256_hex(uid.as_bytes())[..24]);
    Ok((token, slot))
}

pub fn fetch_kimi(acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let path = PathBuf::from(&acc.source);
    let (token, _slot) = read_kimi_auth(&path).map_err(FetchError::reauth)?;
    let headers = [
        ("Authorization", format!("Bearer {}", token)),
        ("Accept", "application/json".to_string()),
        ("User-Agent", "Hanbao/0.1".to_string()),
    ];
    let hdr_refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let resp = winhttp::request(
        "GET",
        "https://api.kimi.com/coding/v1/usages",
        &hdr_refs,
        None,
        &HttpRequestOptions::default(),
    )
    .map_err(FetchError::transient)?;

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("Kimi 授权已过期，请重新登录"));
    }
    if resp.status == 429 {
        return Err(FetchError::cooldown(
            "Kimi 请求限流",
            resp.retry_after_secs.unwrap_or(180),
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("Kimi HTTP {}", resp.status)));
    }
    parse_kimi_usage(&resp.body).map_err(FetchError::transient)
}

pub fn parse_kimi_usage(body: &str) -> Result<AiQuotaSnapshotDto, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Kimi JSON 解析失败: {e}"))?;
    let mut snap = empty_snapshot("Kimi Code");

    if let Some(usages) = val.get("usages").and_then(|v| v.as_object()) {
        let defs = [
            ("limit_5h", "5 小时", Some(FIVE_HOURS), false),
            ("limit_7d", "本周", Some(SEVEN_DAYS), false),
            ("limit_month_total", "本月总额", Some(30 * 86400), true),
            ("limit_month_code", "本月代码", Some(30 * 86400), true),
        ];
        for (key, label, secs, is_extra) in defs {
            if let Some(obj) = usages.get(key) {
                if let Some(used_ratio) = obj.get("used_ratio").and_then(|v| v.as_f64()) {
                    let rem = clamp_pct((1.0 - used_ratio) * 100.0);
                    let reset = obj.get("reset_time").and_then(parse_ts_flexible);
                    let w = make_window(label, secs, rem, reset);
                    if is_extra {
                        snap.extra.push(w);
                    } else {
                        snap.windows.push(w);
                    }
                }
            }
        }
        if !snap.windows.is_empty() || !snap.extra.is_empty() {
            return Ok(snap);
        }
    }

    // Legacy schema: usage + limits[]
    if let Some(limits) = val.get("limits").and_then(|v| v.as_array()) {
        for lim in limits {
            let dur = lim.pointer("/window/duration").and_then(|v| v.as_i64()).unwrap_or(1);
            let unit = lim.pointer("/window/timeUnit").and_then(|v| v.as_str()).unwrap_or("");
            let secs = match unit {
                "TIME_UNIT_SECOND" => Some(dur),
                "TIME_UNIT_MINUTE" => Some(dur * 60),
                "TIME_UNIT_HOUR" => Some(dur * 3600),
                "TIME_UNIT_DAY" => Some(dur * 86400),
                _ => None,
            };
            if let Some(detail) = lim.get("detail") {
                let limit_n = detail.get("limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let rem_n = detail
                    .get("remaining")
                    .and_then(|v| v.as_f64())
                    .or_else(|| detail.get("used").and_then(|u| u.as_f64()).map(|u| (limit_n - u).max(0.0)));
                if limit_n > 0.0 {
                    if let Some(r) = rem_n {
                        let reset = detail.get("resetTime").and_then(parse_ts_flexible);
                        snap.windows.push(make_window(
                            window_label_from_secs(secs, "配额"),
                            secs,
                            clamp_pct((r / limit_n) * 100.0),
                            reset,
                        ));
                    }
                }
            }
        }
    }
    if snap.windows.is_empty() {
        if let Some(usage) = val.get("usage") {
            let limit_n = usage.get("limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let rem_n = usage
                .get("remaining")
                .and_then(|v| v.as_f64())
                .or_else(|| usage.get("used").and_then(|u| u.as_f64()).map(|u| (limit_n - u).max(0.0)));
            if limit_n > 0.0 {
                if let Some(r) = rem_n {
                    let reset = usage.get("resetTime").and_then(parse_ts_flexible);
                    snap.windows.push(make_window(
                        "本周",
                        Some(SEVEN_DAYS),
                        clamp_pct((r / limit_n) * 100.0),
                        reset,
                    ));
                }
            }
        }
    }
    Ok(snap)
}

/* ================================================================
   3. CLAUDE (LOCAL ONLY, ZERO NETWORK)
   ================================================================ */

fn claude_desktop_candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(ad) = appdata_dir() {
        list.push(ad.join("Claude").join("config.json"));
    }
    if let Some(lad) = localappdata_dir() {
        list.push(lad.join("Claude").join("config.json"));
        for sub in ["Claude-Data", "Packages"] {
            let base = lad.join(sub);
            if let Ok(entries) = fs::read_dir(&base) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    if name.starts_with("claude_") {
                        let p1 = entry.path().join("config.json");
                        if p1.is_file() {
                            list.push(p1);
                        }
                        let p2 = entry
                            .path()
                            .join("LocalCache")
                            .join("Roaming")
                            .join("Claude")
                            .join("config.json");
                        if p2.is_file() {
                            list.push(p2);
                        }
                    }
                }
            }
        }
    }
    list.into_iter().filter(|p| p.is_file()).collect()
}

fn claude_code_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    user_home().map(|h| h.join(".claude")).filter(|p| p.is_dir())
}

pub fn discover_claude(existing_slots: &HashSet<String>) -> Vec<AiQuotaDiscoveredDto> {
    let mut out = Vec::new();
    for cfg_path in claude_desktop_candidates() {
        if let Ok(raw) = fs::read_to_string(&cfg_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let uuid = val
                    .get("lastKnownAccountUuid")
                    .and_then(|v| v.as_str())
                    .unwrap_or("desktop");
                let slot = format!("claude-desk-{}", &sha256_hex(uuid.as_bytes())[..20]);
                out.push(AiQuotaDiscoveredDto {
                    provider: "claude".to_string(),
                    alias: "Claude Desktop".to_string(),
                    source: cfg_path.to_string_lossy().to_string(),
                    slot: slot.clone(),
                    already_added: existing_slots.contains(&slot),
                    detail: "仅读取本地记录（不联网）".to_string(),
                });
            }
        }
    }
    if let Some(cc_dir) = claude_code_dir() {
        let dot_claude = cc_dir
            .parent()
            .map(|p| p.join(".claude.json"))
            .filter(|p| p.is_file())
            .or_else(|| user_home().map(|h| h.join(".claude.json")).filter(|p| p.is_file()));
        let identity = dot_claude
            .as_ref()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| {
                let acc = v.pointer("/oauthAccount/accountUuid").and_then(|x| x.as_str())?;
                let org = v.pointer("/oauthAccount/organizationUuid").and_then(|x| x.as_str()).unwrap_or("");
                Some(format!("{}|{}", acc, org))
            })
            .unwrap_or_else(|| cc_dir.to_string_lossy().to_string());
        let slot = format!("claude-code-{}", &sha256_hex(identity.as_bytes())[..20]);
        out.push(AiQuotaDiscoveredDto {
            provider: "claude".to_string(),
            alias: "Claude Code".to_string(),
            source: cc_dir.to_string_lossy().to_string(),
            slot: slot.clone(),
            already_added: existing_slots.contains(&slot),
            detail: "本地状态栏采集（不联网）".to_string(),
        });
    }
    out
}

pub fn install_claude_statusline(config_dir_override: Option<&str>) -> Result<String, String> {
    let dir = config_dir_override
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(claude_code_dir)
        .ok_or("未找到 Claude Code 配置目录 (~/.claude)")?;
    fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败: {e}"))?;

    let script_path = dir.join("hanbao-statusline.ps1");
    let usage_path = dir.join("hanbao-usage.json");
    let ps_script = format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
$raw = [Console]::In.ReadToEnd()
if (-not $raw) {{ exit 0 }}
$obj = $raw | ConvertFrom-Json
if ($obj -and $obj.rate_limits) {{
  $out = @{{
    version = 1
    updated_at = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    rate_limits = $obj.rate_limits
  }} | ConvertTo-Json -Depth 6 -Compress
  $tmp = "{tmp}"
  [System.IO.File]::WriteAllText($tmp, $out, [System.Text.UTF8Encoding]::new($false))
  Move-Item -LiteralPath $tmp -Destination "{dst}" -Force
}}
"#,
        tmp = usage_path.with_extension("json.tmp").to_string_lossy().replace('"', "`\""),
        dst = usage_path.to_string_lossy().replace('"', "`\"")
    );
    atomic_write_bytes(&script_path, ps_script.as_bytes())?;

    let settings_path = dir.join("settings.json");
    let mut settings: serde_json::Value = if settings_path.is_file() {
        let raw = fs::read_to_string(&settings_path).unwrap_or_else(|_| "{}".to_string());
        serde_json::from_str(&raw).map_err(|e| format!("解析 settings.json 失败: {e}"))?
    } else {
        serde_json::json!({})
    };
    if let Some(existing_cmd) = settings.pointer("/statusLine/command").and_then(|v| v.as_str()) {
        if !existing_cmd.contains("hanbao-statusline.ps1")
            && !existing_cmd.contains("daozai-statusline.ps1")
        {
            return Err("settings.json 已有自定义 statusLine，出于安全考虑未覆盖".to_string());
        }
    }
    let cmd = format!(
        "powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File \"{}\"",
        script_path.display()
    );
    if let Some(obj) = settings.as_object_mut() {
        obj.insert(
            "statusLine".to_string(),
            serde_json::json!({
                "type": "command",
                "command": cmd
            }),
        );
    }
    let formatted = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    atomic_write_bytes(&settings_path, &formatted)?;
    Ok(format!("已安装 Claude Code 状态栏采集脚本至 {}", script_path.display()))
}

pub fn fetch_claude(acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let src = PathBuf::from(&acc.source);
    let slot = acc.slot.as_deref().unwrap_or("");
    if slot.starts_with("claude-code-") || src.is_dir() {
        let usage_file = ["hanbao-usage.json", "daozai-usage.json"]
            .into_iter()
            .map(|n| src.join(n))
            .find(|p| p.is_file())
            .ok_or_else(|| {
                FetchError::cooldown(
                    "尚未收到 Claude Code 状态栏上报（可在设置中安装采集脚本并运行一次 Claude Code）",
                    60,
                )
            })?;
        let raw = fs::read_to_string(&usage_file)
            .map_err(|e| FetchError::transient(format!("读取 Claude Code 记录失败: {e}")))?;
        let val: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|e| FetchError::transient(format!("解析 Claude Code 记录失败: {e}")))?;
        let rl = val.get("rate_limits").unwrap_or(&val);
        let mut snap = empty_snapshot("Claude Code");
        if let Some(at) = val.get("updated_at").and_then(parse_ts_flexible) {
            snap.at = at;
        }
        for (key, label, secs) in [
            ("five_hour", "5 小时", FIVE_HOURS),
            ("seven_day", "本周", SEVEN_DAYS),
        ] {
            if let Some(obj) = rl.get(key) {
                if let Some(used) = obj
                    .get("used_percentage")
                    .or_else(|| obj.get("utilization"))
                    .and_then(|v| v.as_f64())
                {
                    let reset = obj.get("resets_at").and_then(parse_ts_flexible);
                    snap.windows
                        .push(make_window(label, Some(secs), clamp_pct(100.0 - used), reset));
                }
            }
        }
        return Ok(snap);
    }

    // Claude Desktop: sibling plan-usage-history.json
    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let history_path = parent.join("plan-usage-history.json");
    if !history_path.is_file() {
        return Err(FetchError::cooldown(
            "未找到 Claude Desktop 的 plan-usage-history.json 本地记录",
            120,
        ));
    }
    let raw = fs::read_to_string(&history_path)
        .map_err(|e| FetchError::transient(format!("读取 Claude Desktop 历史失败: {e}")))?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| FetchError::transient(format!("解析 Claude Desktop JSON 失败: {e}")))?;
    let latest = val
        .get("samples")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.last())
        .ok_or_else(|| FetchError::cooldown("Claude Desktop 暂无用量采样记录", 120))?;

    let mut snap = empty_snapshot("Claude Desktop");
    if let Some(t_ms) = latest.get("t").and_then(|v| v.as_i64()) {
        snap.at = if t_ms > 10_000_000_000 { t_ms / 1000 } else { t_ms };
    }
    if let Some(u) = latest.get("u") {
        if let Some(fh) = u.get("fh").and_then(|v| v.as_f64()) {
            snap.windows.push(make_window(
                "5 小时",
                Some(FIVE_HOURS),
                clamp_pct(100.0 - fh),
                None,
            ));
        }
        if let Some(sd) = u.get("sd").and_then(|v| v.as_f64()) {
            snap.windows.push(make_window(
                "本周",
                Some(SEVEN_DAYS),
                clamp_pct(100.0 - sd),
                None,
            ));
        }
    }
    Ok(snap)
}

/* ================================================================
   4. KIRO (AWS CodeWhisperer / Q Developer)
   ================================================================ */

pub fn discover_kiro(existing_slots: &HashSet<String>) -> Vec<AiQuotaDiscoveredDto> {
    let mut out = Vec::new();
    if let Some(home) = user_home() {
        let p = home
            .join(".aws")
            .join("sso")
            .join("cache")
            .join("kiro-auth-token.json");
        if p.is_file() {
            if let Ok((_tok, _arn, _reg, slot)) = read_kiro_auth(&p) {
                out.push(AiQuotaDiscoveredDto {
                    provider: "kiro".to_string(),
                    alias: "Kiro 本机".to_string(),
                    source: p.to_string_lossy().to_string(),
                    slot: slot.clone(),
                    already_added: existing_slots.contains(&slot),
                    detail: format!("本机凭证 {}", p.display()),
                });
            }
        }
    }
    out
}

fn read_kiro_auth(path: &Path) -> Result<(String, Option<String>, String, String), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("读取 Kiro 凭证失败: {e}"))?;
    let val: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("解析 Kiro JSON 失败: {e}"))?;
    let token = val
        .get("accessToken")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Kiro 凭证缺少 accessToken")?
        .to_string();
    let profile_arn = val
        .get("profileArn")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let region = val
        .get("region")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("us-east-1")
        .to_string();
    let slot_seed = profile_arn.as_deref().unwrap_or(&token);
    let slot = format!("kiro-{}", &sha256_hex(slot_seed.as_bytes())[..24]);
    Ok((token, profile_arn, region, slot))
}

pub fn fetch_kiro(acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let path = PathBuf::from(&acc.source);
    let (token, profile_arn, region, _slot) =
        read_kiro_auth(&path).map_err(FetchError::reauth)?;
    let endpoint = match region.as_str() {
        "eu-central-1" => "https://q.eu-central-1.amazonaws.com/",
        _ => "https://codewhisperer.us-east-1.amazonaws.com/",
    };
    let req_body = if let Some(arn) = &profile_arn {
        serde_json::json!({ "profileArn": arn }).to_string()
    } else {
        "{}".to_string()
    };
    let headers = [
        ("Content-Type", "application/x-amz-json-1.0"),
        ("X-Amz-Target", "AmazonCodeWhispererService.GetUsageLimits"),
        ("Accept", "application/json"),
        ("Authorization", &format!("Bearer {}", token)),
    ];
    let resp = winhttp::request(
        "POST",
        endpoint,
        &headers,
        Some(&req_body),
        &HttpRequestOptions::default(),
    )
    .map_err(FetchError::transient)?;

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("Kiro Token 已过期，请在 Kiro IDE 重新登录"));
    }
    if resp.status == 429 {
        return Err(FetchError::cooldown(
            "Kiro 请求限流",
            resp.retry_after_secs.unwrap_or(180),
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("Kiro HTTP {}", resp.status)));
    }
    parse_kiro_usage(&resp.body).map_err(FetchError::transient)
}

pub fn parse_kiro_usage(body: &str) -> Result<AiQuotaSnapshotDto, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Kiro JSON 解析失败: {e}"))?;
    let plan = val
        .pointer("/subscriptionInfo/subscriptionTitle")
        .and_then(|v| v.as_str())
        .unwrap_or("Kiro")
        .to_string();

    let mut snap = empty_snapshot(plan);
    let mut base_rem = 0.0_f64;
    let mut base_lim = 0.0_f64;
    let mut bonus_rem = 0.0_f64;
    let mut bonus_lim = 0.0_f64;
    let mut next_reset = None;

    if let Some(list) = val.get("usageBreakdownList").and_then(|v| v.as_array()) {
        for item in list {
            if item.get("resourceType").and_then(|v| v.as_str()) != Some("CREDIT") {
                continue;
            }
            let lim = item
                .get("usageLimitWithPrecision")
                .or_else(|| item.get("usageLimit"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let used = item
                .get("currentUsageWithPrecision")
                .or_else(|| item.get("currentUsage"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let rem = (lim - used).max(0.0);
            base_lim += lim;
            base_rem += rem;
            if next_reset.is_none() {
                next_reset = item.get("nextDateReset").and_then(parse_ts_flexible);
            }

            if let Some(ft) = item.get("freeTrialInfo") {
                if ft.get("freeTrialStatus").and_then(|v| v.as_str()) == Some("ACTIVE") {
                    let fl = ft
                        .get("usageLimitWithPrecision")
                        .or_else(|| ft.get("usageLimit"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let fu = ft
                        .get("currentUsageWithPrecision")
                        .or_else(|| ft.get("currentUsage"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    bonus_lim += fl;
                    bonus_rem += (fl - fu).max(0.0);
                }
            }
            if let Some(bonuses) = item.get("bonuses") {
                let iter_vec: Vec<&serde_json::Value> = if let Some(arr) = bonuses.as_array() {
                    arr.iter().collect()
                } else if bonuses.is_object() {
                    vec![bonuses]
                } else {
                    Vec::new()
                };
                for b in iter_vec {
                    if b.get("status").and_then(|v| v.as_str()) == Some("ACTIVE") {
                        let bl = b.get("usageLimit").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let bu = b.get("currentUsage").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        bonus_lim += bl;
                        bonus_rem += (bl - bu).max(0.0);
                    }
                }
            }
        }
    }

    let total_lim = base_lim + bonus_lim;
    let total_rem = base_rem + bonus_rem;
    if total_lim > 0.0 {
        snap.windows.push(AiQuotaWindowDto {
            label: "Credits 额度".to_string(),
            seconds: Some(30 * 86400),
            remaining: clamp_pct((total_rem / total_lim) * 100.0),
            reset: next_reset,
            amount: Some(AiQuotaAmountDto {
                remaining: total_rem,
                limit: total_lim,
            }),
        });
    }
    if base_lim > 0.0 {
        snap.kiro_pools.push(AiQuotaKiroPoolDto {
            name: "基础额度".to_string(),
            remaining: base_rem,
            limit: base_lim,
            reset: next_reset,
        });
    }
    if bonus_lim > 0.0 {
        snap.kiro_pools.push(AiQuotaKiroPoolDto {
            name: "赠送/试用".to_string(),
            remaining: bonus_rem,
            limit: bonus_lim,
            reset: None,
        });
    }
    Ok(snap)
}

/* ================================================================
   5. ANTIGRAVITY (agy.exe local CLI subprocess)
   ================================================================ */

fn find_agy_exe() -> Option<PathBuf> {
    if let Some(lad) = localappdata_dir() {
        let p1 = lad.join("agy").join("bin").join("agy.exe");
        if p1.is_file() {
            return Some(p1);
        }
        let p2 = lad
            .join("Microsoft")
            .join("WinGet")
            .join("Links")
            .join("agy.exe");
        if p2.is_file() {
            return Some(p2);
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("agy.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn discover_antigravity(existing_slots: &HashSet<String>) -> Vec<AiQuotaDiscoveredDto> {
    let Some(exe) = find_agy_exe() else {
        return Vec::new();
    };
    let slot = format!(
        "agy-{}",
        &sha256_hex(exe.to_string_lossy().to_lowercase().as_bytes())[..20]
    );
    vec![AiQuotaDiscoveredDto {
        provider: "antigravity".to_string(),
        alias: "Antigravity CLI".to_string(),
        source: exe.to_string_lossy().to_string(),
        slot: slot.clone(),
        already_added: existing_slots.contains(&slot),
        detail: format!("本机 CLI {}", exe.display()),
    }]
}

fn run_agy_command(exe: &Path, args: &[&str], timeout: Duration) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut cmd = Command::new(exe);
    cmd.args(args)
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 agy.exe 失败: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => {
                let output = child
                    .wait_with_output()
                    .map_err(|e| format!("读取 agy 输出失败: {e}"))?;
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                if output.status.success() && !stdout.is_empty() {
                    return Ok(stdout);
                }
                let err_text = if !stderr.is_empty() { stderr } else { stdout };
                return Err(if err_text.is_empty() {
                    format!("agy 退出码 {:?}", output.status.code())
                } else {
                    err_text
                });
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("agy.exe 执行超时 (20s)".to_string());
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("等待 agy.exe 失败: {e}"));
            }
        }
    }
}

fn classify_agy_error(err: &str) -> (&'static str, String) {
    let lower = err.to_lowercase();
    if lower.contains("workspace") && (lower.contains("denied") || lower.contains("admin")) {
        ("workspace_denied", "Workspace 管理员未开启 CLI 额度查询权限".to_string())
    } else if lower.contains("workspace") {
        ("workspace", "Google Workspace 账号暂不支持此查询".to_string())
    } else if lower.contains("enterprise") {
        ("enterprise", "Enterprise 账号需通过企业控制台查看".to_string())
    } else if lower.contains("api_key") || lower.contains("api key") {
        ("api_key", "当前使用 API Key 模式，无订阅窗口额度".to_string())
    } else if lower.contains("cloud") {
        ("cloud", "Google Cloud 计费账号请前往 Cloud Console 查看".to_string())
    } else {
        ("error", err.chars().take(120).collect())
    }
}

pub fn fetch_antigravity(acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let exe = if !acc.source.trim().is_empty() && Path::new(&acc.source).is_file() {
        PathBuf::from(&acc.source)
    } else {
        find_agy_exe().ok_or_else(|| FetchError::cooldown("未找到 agy.exe，请先安装 Antigravity CLI", 300))?
    };

    let usage_out = run_agy_command(
        &exe,
        &["--disable-slash-commands=false", "-p", "/usage", "--output-format", "json"],
        Duration::from_secs(20),
    );
    let credits_out = run_agy_command(
        &exe,
        &["--disable-slash-commands=false", "-p", "/credits", "--output-format", "json"],
        Duration::from_secs(12),
    );

    let mut snap = empty_snapshot("Antigravity");
    let mut mode: Option<String> = None;
    let mut unavailable = false;

    match usage_out {
        Ok(raw) => {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if val["status"].as_str() == Some("SUCCESS")
                    && val.pointer("/command/name").and_then(|v| v.as_str()) == Some("usage")
                {
                    if let Some(groups) = val
                        .pointer("/command/data/groups")
                        .and_then(|v| v.as_array())
                    {
                        for group in groups {
                            let gname = group.get("name").and_then(|v| v.as_str()).unwrap_or("");
                            let Some(buckets) = group.get("buckets").and_then(|v| v.as_array()) else {
                                continue;
                            };
                            for b in buckets {
                                let id = b.get("id").and_then(|v| v.as_str()).unwrap_or("");
                                let bname = b.get("name").and_then(|v| v.as_str());
                                let cadence = b.get("window").and_then(|v| v.as_str());
                                let secs = match cadence {
                                    Some("5h") => Some(FIVE_HOURS),
                                    Some("weekly") => Some(SEVEN_DAYS),
                                    _ if id.ends_with("-5h") => Some(FIVE_HOURS),
                                    _ if id.ends_with("-weekly") => Some(SEVEN_DAYS),
                                    _ => None,
                                };
                                let label = if id == "gemini-5h" {
                                    "Gemini 5 小时".to_string()
                                } else if id == "gemini-weekly" {
                                    "Gemini 本周".to_string()
                                } else if id == "3p-5h" {
                                    "Claude/GPT 5 小时".to_string()
                                } else if id == "3p-weekly" {
                                    "Claude/GPT 本周".to_string()
                                } else if !gname.is_empty() {
                                    format!("{} · {}", gname, bname.unwrap_or(id))
                                } else {
                                    bname.unwrap_or(id).to_string()
                                };
                                let reset = b.get("reset_time").and_then(parse_ts_flexible);
                                let disabled = b.get("disabled").and_then(|v| v.as_bool()) == Some(true);
                                if let Some(frac) = b
                                    .get("remaining_fraction")
                                    .and_then(|v| v.as_f64())
                                    .filter(|f| !disabled && (0.0..=1.0).contains(f))
                                {
                                    snap.windows.push(make_window(
                                        label,
                                        secs,
                                        clamp_pct(frac * 100.0),
                                        reset,
                                    ));
                                } else {
                                    unavailable = true;
                                }
                            }
                        }
                    }
                    snap.windows.sort_by(|a, b| {
                        a.remaining
                            .total_cmp(&b.remaining)
                            .then_with(|| a.seconds.unwrap_or(i64::MAX).cmp(&b.seconds.unwrap_or(i64::MAX)))
                    });
                } else {
                    return Err(FetchError::transient("Antigravity CLI 未返回有效的 /usage 数据"));
                }
            } else {
                return Err(FetchError::transient("Antigravity /usage 输出非有效 JSON"));
            }
        }
        Err(err_text) => {
            let (m, msg) = classify_agy_error(&err_text);
            mode = Some(m.to_string());
            if m == "error" {
                return Err(FetchError::cooldown(msg, 120));
            }
            unavailable = true;
        }
    }

    let credits = credits_out.ok().and_then(|raw| {
        let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
        if val["status"].as_str() == Some("SUCCESS")
            && val.pointer("/command/name").and_then(|v| v.as_str()) == Some("credits")
        {
            val.pointer("/command/data/remaining_credits")
                .and_then(|v| v.as_f64())
                .filter(|c| c.is_finite() && *c >= 0.0)
        } else {
            None
        }
    });

    snap.antigravity = Some(AiQuotaAntigravityDto {
        credits,
        mode,
        unavailable,
    });
    Ok(snap)
}
