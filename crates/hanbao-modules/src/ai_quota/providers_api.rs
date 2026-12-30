use super::common::{
    clamp_pct, empty_snapshot, make_window, parse_ts_flexible, FetchError, StoredAccount,
};
use super::crypto::vault_read;
use crate::winhttp::{self, HttpRequestOptions};
use hanbao_core::{
    AiQuotaRelayAmountDto, AiQuotaRelayDto, AiQuotaSnapshotDto, AiQuotaWalletBalanceDto,
    AiQuotaWalletDto,
};
use std::path::Path;

fn api_opts(timeout_ms: i32) -> HttpRequestOptions {
    HttpRequestOptions {
        timeout_ms,
        max_bytes: 1024 * 1024,
        follow_redirects: false,
        bypass_proxy: false,
    }
}

fn read_vault_json(base_dir: &Path, acc: &StoredAccount) -> Result<serde_json::Value, FetchError> {
    let slot = acc
        .slot
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| FetchError::reauth("缺少凭证槽位，请重新连接账号"))?;
    let plain = vault_read(base_dir, slot).map_err(|e| FetchError::reauth(e))?;
    serde_json::from_slice(&plain).map_err(|e| FetchError::reauth(format!("凭证损坏: {e}")))
}

fn read_api_key(base_dir: &Path, acc: &StoredAccount) -> Result<String, FetchError> {
    let v = read_vault_json(base_dir, acc)?;
    v.get("api_key")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| FetchError::reauth("凭证缺少 API Key"))
}

fn val_as_f64(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_i64().map(|n| n as f64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .filter(|x| x.is_finite())
}

/* ================================================================
   1. DEEPSEEK
   ================================================================ */

pub fn fetch_deepseek(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let key = read_api_key(base_dir, acc)?;
    let auth = format!("Bearer {}", key);
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let resp = winhttp::request(
        "GET",
        "https://api.deepseek.com/user/balance",
        &headers,
        None,
        &api_opts(12_000),
    )
    .map_err(FetchError::transient)?;

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("DeepSeek API Key 无效或已过期"));
    }
    if resp.status == 429 {
        return Err(FetchError::cooldown(
            "DeepSeek 请求限流",
            resp.retry_after_secs.unwrap_or(120),
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("DeepSeek HTTP {}", resp.status)));
    }
    parse_deepseek_balance(&resp.body).map_err(FetchError::transient)
}

pub fn parse_deepseek_balance(body: &str) -> Result<AiQuotaSnapshotDto, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("DeepSeek JSON 解析失败: {e}"))?;
    let available = val
        .get("is_available")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let mut balances = Vec::new();
    if let Some(arr) = val.get("balance_infos").and_then(|v| v.as_array()) {
        for item in arr {
            let currency = item
                .get("currency")
                .and_then(|v| v.as_str())
                .unwrap_or("CNY")
                .to_string();
            let total = item.get("total_balance").and_then(val_as_f64).unwrap_or(0.0);
            let granted = item
                .get("granted_balance")
                .and_then(val_as_f64)
                .unwrap_or(0.0);
            let topped_up = item
                .get("topped_up_balance")
                .and_then(val_as_f64)
                .unwrap_or(0.0);
            balances.push(AiQuotaWalletBalanceDto {
                currency,
                total,
                granted,
                topped_up,
            });
        }
    }
    balances.sort_by_key(|b| if b.currency == "CNY" { 0 } else { 1 });

    let mut snap = empty_snapshot("DeepSeek API");
    snap.wallet = Some(AiQuotaWalletDto {
        available,
        balances,
    });
    Ok(snap)
}

/* ================================================================
   2. OPENCODE GO
   ================================================================ */

pub fn fetch_opencode_go(
    base_dir: &Path,
    acc: &StoredAccount,
) -> Result<AiQuotaSnapshotDto, FetchError> {
    let key = read_api_key(base_dir, acc)?;
    let auth = format!("Bearer {}", key);
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let resp = winhttp::request(
        "GET",
        "https://opencode.ai/zen/go/v1/usage",
        &headers,
        None,
        &api_opts(12_000),
    )
    .map_err(FetchError::transient)?;

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("OpenCode Go API Key 无效或已失效"));
    }
    if resp.status == 429 {
        return Err(FetchError::cooldown(
            "OpenCode 请求限流",
            resp.retry_after_secs.unwrap_or(180),
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("OpenCode HTTP {}", resp.status)));
    }
    parse_opencode_go(&resp.body).map_err(FetchError::transient)
}

pub fn parse_opencode_go(body: &str) -> Result<AiQuotaSnapshotDto, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("OpenCode JSON 解析失败: {e}"))?;
    let usage = val.get("usage").unwrap_or(&val);
    let mut snap = empty_snapshot("OpenCode Go");
    for (key, label, secs) in [
        ("rolling", "5 小时", 5 * 3600),
        ("weekly", "本周", 7 * 86400),
        ("monthly", "本月", 30 * 86400),
    ] {
        if let Some(obj) = usage.get(key) {
            if let Some(used_pct) = obj.get("percent").and_then(val_as_f64) {
                let reset = obj.get("resetsAt").and_then(parse_ts_flexible);
                snap.windows.push(make_window(
                    label,
                    Some(secs),
                    clamp_pct(100.0 - used_pct),
                    reset,
                ));
            }
        }
    }
    Ok(snap)
}

/* ================================================================
   3. MINIMAX CODING PLAN
   ================================================================ */

pub fn fetch_minimax(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let key = read_api_key(base_dir, acc)?;
    let url = if acc.source.eq_ignore_ascii_case("global") {
        "https://api.minimax.io/v1/token_plan/remains"
    } else {
        "https://api.minimax.cn/v1/token_plan/remains"
    };
    let auth = format!("Bearer {}", key);
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let resp = winhttp::request("GET", url, &headers, None, &api_opts(12_000))
        .map_err(FetchError::transient)?;

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("MiniMax API Key 无效或未开通 Coding Plan"));
    }
    if resp.status == 429 {
        return Err(FetchError::cooldown(
            "MiniMax 请求限流",
            resp.retry_after_secs.unwrap_or(180),
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("MiniMax HTTP {}", resp.status)));
    }
    parse_minimax_remains(&resp.body, &acc.source).map_err(FetchError::transient)
}

pub fn parse_minimax_remains(body: &str, region: &str) -> Result<AiQuotaSnapshotDto, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("MiniMax JSON 解析失败: {e}"))?;
    if let Some(code) = val.pointer("/base_resp/status_code").and_then(|v| v.as_i64()) {
        if code != 0 {
            let msg = val
                .pointer("/base_resp/status_msg")
                .and_then(|v| v.as_str())
                .unwrap_or("接口返回错误");
            return Err(format!("MiniMax 错误 ({code}): {msg}"));
        }
    }

    let arr = val
        .get("model_remains")
        .and_then(|v| v.as_array())
        .ok_or("MiniMax 响应缺少 model_remains")?;
    let entry = arr
        .iter()
        .find(|m| m.get("model_name").and_then(|v| v.as_str()) == Some("general"))
        .or_else(|| {
            arr.iter().find(|m| {
                m.get("model_name")
                    .and_then(|v| v.as_str())
                    .is_some_and(|n| n.starts_with("MiniMax-M"))
            })
        })
        .or_else(|| arr.first())
        .ok_or("MiniMax 无可用模型配额")?;

    if let Some(st) = entry.get("status").and_then(|v| v.as_i64()) {
        if st != 1 && st != 2 {
            return Err("当前 MiniMax 套餐状态暂不支持窗口展示".to_string());
        }
    }

    let plan = if region.eq_ignore_ascii_case("global") {
        "Coding Plan (Global)"
    } else {
        "Coding Plan (CN)"
    };
    let mut snap = empty_snapshot(plan);

    // 5-hour interval
    let interval_rem = entry
        .get("current_interval_remaining_percent")
        .and_then(val_as_f64)
        .or_else(|| {
            let rem = entry.get("current_interval_usage_count").and_then(val_as_f64)?;
            let total = entry.get("current_interval_total_count").and_then(val_as_f64)?;
            if total > 0.0 {
                Some((rem / total) * 100.0)
            } else {
                None
            }
        });
    if let Some(rem) = interval_rem {
        let reset = entry.get("end_time").and_then(parse_ts_flexible);
        snap.windows
            .push(make_window("5 小时", Some(5 * 3600), clamp_pct(rem), reset));
    }

    // Weekly interval (with optional weekly_boost_permille)
    let boost = entry
        .get("weekly_boost_permille")
        .and_then(val_as_f64)
        .map(|p| (p / 1000.0).max(0.0));
    let weekly_rem = entry
        .get("current_weekly_remaining_percent")
        .and_then(val_as_f64)
        .or_else(|| {
            let rem = entry.get("current_weekly_usage_count").and_then(val_as_f64)?;
            let total = entry.get("current_weekly_total_count").and_then(val_as_f64)?;
            if total > 0.0 {
                let eff_total = if let Some(b) = boost { total * (1.0 + b) } else { total };
                Some((rem / eff_total.max(1.0)) * 100.0)
            } else {
                None
            }
        });
    if let Some(rem) = weekly_rem {
        let reset = entry.get("weekly_end_time").and_then(parse_ts_flexible);
        snap.windows
            .push(make_window("本周", Some(7 * 86400), clamp_pct(rem), reset));
    }

    Ok(snap)
}

/* ================================================================
   4. ZHIPU GLM CODING PLAN
   ================================================================ */

fn map_glm_biz_error(code: i64, msg: &str) -> FetchError {
    match code {
        1000 | 1001 | 1003 | 1005 => {
            FetchError::reauth(format!("GLM 认证失败 ({code}): {msg}"))
        }
        1113 => FetchError::cooldown("GLM 账户余额不足或已欠费 (1113)", 300),
        1220 | 1309 | 1314 | 1315 => {
            FetchError::reauth(format!("GLM 无权访问或未开通 Coding Plan ({code})"))
        }
        1302 | 1305 | 1308 | 1310 | 1316..=1321 => {
            FetchError::cooldown(format!("GLM 触发限流 ({code}): {msg}"), 180)
        }
        1311 => FetchError::cooldown("GLM 模型暂不可用 (1311)", 120),
        _ => FetchError::transient(format!("GLM 错误 ({code}): {msg}")),
    }
}

pub fn fetch_glm(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let key = read_api_key(base_dir, acc)?;
    let url = if acc.source.eq_ignore_ascii_case("global") {
        "https://api.z.ai/api/monitor/usage/quota/limit"
    } else {
        "https://open.bigmodel.cn/api/monitor/usage/quota/limit"
    };
    // NOTE: GLM requires raw Authorization header WITHOUT "Bearer " prefix!
    let headers = [("Authorization", key.as_str()), ("Accept", "application/json")];
    let resp = winhttp::request("GET", url, &headers, None, &api_opts(12_000))
        .map_err(FetchError::transient)?;

    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp.body) {
        let code = v.get("code").and_then(|c| c.as_i64()).unwrap_or(200);
        let success = v.get("success").and_then(|s| s.as_bool()).unwrap_or(true);
        if !success || (code != 0 && code != 200) {
            let msg = v.get("msg").and_then(|m| m.as_str()).unwrap_or("请求失败");
            return Err(map_glm_biz_error(code, msg));
        }
    }
    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("GLM API Key 无效"));
    }
    if resp.status == 429 {
        return Err(FetchError::cooldown(
            "GLM 请求限流",
            resp.retry_after_secs.unwrap_or(180),
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("GLM HTTP {}", resp.status)));
    }
    parse_glm_limit(&resp.body, &acc.source).map_err(FetchError::transient)
}

pub fn parse_glm_limit(body: &str, region: &str) -> Result<AiQuotaSnapshotDto, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("GLM JSON 解析失败: {e}"))?;
    let data = val.get("data").unwrap_or(&val);
    let level = data
        .get("level")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(if region.eq_ignore_ascii_case("global") {
            "GLM Global"
        } else {
            "GLM CN"
        });
    let mut snap = empty_snapshot(level);

    if let Some(limits) = data.get("limits").and_then(|v| v.as_array()) {
        for item in limits {
            let ltype = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let used_pct = item.get("percentage").and_then(val_as_f64).unwrap_or(0.0);
            let unit = item.get("unit").and_then(|v| v.as_i64()).unwrap_or(3);
            let num = item.get("number").and_then(|v| v.as_i64()).unwrap_or(1).max(1);
            let secs = match unit {
                1 => Some(num * 86400),
                3 => Some(num * 3600),
                5 => Some(num * 60),
                6 => Some(num * 7 * 86400),
                _ => None,
            };
            let reset = item.get("nextResetTime").and_then(parse_ts_flexible);
            let period_name = match (unit, num) {
                (3, 5) => "5 小时".to_string(),
                (6, 1) => "本周".to_string(),
                (1, 7) => "本周".to_string(),
                (1, d) => format!("{} 天", d),
                (3, h) => format!("{} 小时", h),
                (5, m) => format!("{} 分钟", m),
                (6, w) => format!("{} 周", w),
                _ => "配额".to_string(),
            };
            if ltype == "TIME_LIMIT" {
                snap.extra.push(make_window(
                    format!("工具调用 ({})", period_name),
                    secs,
                    clamp_pct(100.0 - used_pct),
                    reset,
                ));
            } else {
                snap.windows.push(make_window(
                    period_name,
                    secs,
                    clamp_pct(100.0 - used_pct),
                    reset,
                ));
            }
        }
    }
    Ok(snap)
}

/* ================================================================
   5. RELAYS (NewApi, OneApi, Sub2Api, RelayGeneral, RelayCustom)
   ================================================================ */

fn normalize_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("站点地址需以 https:// 或 http:// 开头".to_string());
    }
    Ok(trimmed.to_string())
}

fn is_loopback_url(url: &str) -> bool {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or("");
    let host = rest.split('/').next().unwrap_or("");
    host.starts_with("localhost")
        || host.starts_with("127.0.0.1")
        .then_some(true)
        .unwrap_or(false)
        || host.starts_with("[::1]")
}

fn relay_opts(url: &str, timeout_ms: i32) -> HttpRequestOptions {
    HttpRequestOptions {
        timeout_ms,
        max_bytes: 1024 * 1024,
        follow_redirects: false,
        bypass_proxy: is_loopback_url(url),
    }
}

pub fn fetch_relay_general(
    base_dir: &Path,
    acc: &StoredAccount,
) -> Result<AiQuotaSnapshotDto, FetchError> {
    let key = read_api_key(base_dir, acc)?;
    let base = normalize_base_url(&acc.source).map_err(FetchError::reauth)?;
    probe_relay_general(&base, &key, 12_000)
}

fn probe_relay_general(base: &str, key: &str, timeout_ms: i32) -> Result<AiQuotaSnapshotDto, FetchError> {
    let url = format!("{}/user/balance", base);
    let auth = format!("Bearer {}", key);
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let resp = winhttp::request("GET", &url, &headers, None, &relay_opts(&url, timeout_ms))
        .map_err(FetchError::transient)?;
    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("中转站凭证无效"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("Relay HTTP {}", resp.status)));
    }
    let val: serde_json::Value = serde_json::from_str(&resp.body)
        .map_err(|e| FetchError::transient(format!("Relay JSON 无效: {e}")))?;
    let bal = val
        .get("balance")
        .and_then(val_as_f64)
        .ok_or_else(|| FetchError::transient("缺少 balance 字段"))?;
    let unit = val
        .get("unit")
        .and_then(|v| v.as_str())
        .unwrap_or("USD")
        .to_string();
    let mut snap = empty_snapshot("通用中转");
    snap.relay = Some(AiQuotaRelayDto {
        source: "RelayGeneral".to_string(),
        amounts: vec![AiQuotaRelayAmountDto {
            label: Some("余额".to_string()),
            remaining: Some(bal),
            total: None,
            used: None,
            unit,
            unlimited: false,
        }],
        expires_at: None,
    });
    Ok(snap)
}

pub fn fetch_new_api(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let cred = read_vault_json(base_dir, acc)?;
    let base = normalize_base_url(&acc.source).map_err(FetchError::reauth)?;
    if let (Some(access_token), Some(user_id)) = (
        cred.get("access_token").and_then(|v| v.as_str()),
        cred.get("user_id").and_then(|v| v.as_str()),
    ) {
        return fetch_new_api_user_token(&base, access_token.trim(), user_id.trim());
    }
    let key = cred
        .get("api_key")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| FetchError::reauth("缺少 NewAPI 凭证"))?;
    probe_new_api_key(&base, key, 12_000)
}

fn fetch_new_api_user_token(
    base: &str,
    access_token: &str,
    user_id: &str,
) -> Result<AiQuotaSnapshotDto, FetchError> {
    let self_url = format!("{}/api/user/self", base);
    let auth = format!("Bearer {}", access_token);
    let headers = [
        ("Authorization", auth.as_str()),
        ("New-Api-User", user_id),
        ("Accept", "application/json"),
    ];
    let resp = winhttp::request("GET", &self_url, &headers, None, &relay_opts(&self_url, 12_000))
        .map_err(FetchError::transient)?;
    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("NewAPI 用户 Token 已失效"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("NewAPI HTTP {}", resp.status)));
    }
    let val: serde_json::Value = serde_json::from_str(&resp.body)
        .map_err(|e| FetchError::transient(format!("NewAPI JSON 失败: {e}")))?;
    let data = val.get("data").unwrap_or(&val);
    let raw_rem = data.get("quota").and_then(val_as_f64).unwrap_or(0.0);
    let raw_used = data.get("used_quota").and_then(val_as_f64).unwrap_or(0.0);

    // Query /api/status for currency conversion
    let status_url = format!("{}/api/status", base);
    let mut quota_per_unit = 500_000.0_f64;
    let mut unit = "USD".to_string();
    let mut rate = 1.0_f64;
    if let Ok(st_resp) = winhttp::request("GET", &status_url, &[("Accept", "application/json")], None, &relay_opts(&status_url, 6000)) {
        if let Ok(sv) = serde_json::from_str::<serde_json::Value>(&st_resp.body) {
            if let Some(sd) = sv.get("data") {
                if let Some(qpu) = sd.get("quota_per_unit").and_then(val_as_f64).filter(|&x| x > 0.0) {
                    quota_per_unit = qpu;
                }
                let dtype = sd.get("quota_display_type").and_then(|v| v.as_str()).unwrap_or("USD");
                if dtype == "CNY" {
                    unit = "CNY".to_string();
                    rate = sd.get("usd_exchange_rate").and_then(val_as_f64).unwrap_or(7.3);
                } else if dtype == "CUSTOM" {
                    unit = sd
                        .get("custom_currency_symbol")
                        .and_then(|v| v.as_str())
                        .unwrap_or("额度")
                        .to_string();
                    rate = sd
                        .get("custom_currency_exchange_rate")
                        .and_then(val_as_f64)
                        .unwrap_or(1.0);
                }
            }
        }
    }

    let rem = (raw_rem / quota_per_unit) * rate;
    let used = (raw_used / quota_per_unit) * rate;
    let mut snap = empty_snapshot("New API 账号");
    snap.relay = Some(AiQuotaRelayDto {
        source: "NewApi".to_string(),
        amounts: vec![AiQuotaRelayAmountDto {
            label: Some("账户余额".to_string()),
            remaining: Some(rem),
            total: Some(rem + used),
            used: Some(used),
            unit,
            unlimited: false,
        }],
        expires_at: None,
    });
    Ok(snap)
}

fn probe_new_api_key(base: &str, key: &str, timeout_ms: i32) -> Result<AiQuotaSnapshotDto, FetchError> {
    let url = format!("{}/api/usage/token/", base);
    let auth = format!("Bearer {}", key);
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let resp = winhttp::request("GET", &url, &headers, None, &relay_opts(&url, timeout_ms))
        .map_err(FetchError::transient)?;
    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("NewAPI Key 无效"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("NewAPI HTTP {}", resp.status)));
    }
    let val: serde_json::Value = serde_json::from_str(&resp.body)
        .map_err(|e| FetchError::transient(format!("NewAPI JSON 解析失败: {e}")))?;
    let data = val.get("data").unwrap_or(&val);
    if data.get("object").and_then(|v| v.as_str()) != Some("token_usage")
        && data.get("total_available").is_none()
    {
        return Err(FetchError::transient("非 NewAPI token_usage 响应"));
    }
    let unlimited = data
        .get("unlimited_quota")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let total_used = data.get("total_used").and_then(val_as_f64);
    let total_avail = data.get("total_available").and_then(val_as_f64);
    let total_granted = data.get("total_granted").and_then(val_as_f64);
    let expires_at = data.get("expires_at").and_then(parse_ts_flexible);

    let mut amounts = vec![AiQuotaRelayAmountDto {
        label: Some("令牌配额".to_string()),
        remaining: total_avail,
        total: total_granted,
        used: total_used,
        unit: "站点配额".to_string(),
        unlimited,
    }];
    if let Some(uq) = data.get("user_quota") {
        amounts.push(AiQuotaRelayAmountDto {
            label: Some("账号总额".to_string()),
            remaining: uq.get("total_available").and_then(val_as_f64),
            total: None,
            used: uq.get("total_used").and_then(val_as_f64),
            unit: "站点配额".to_string(),
            unlimited: false,
        });
    }
    let mut snap = empty_snapshot("New API");
    snap.relay = Some(AiQuotaRelayDto {
        source: "NewApi".to_string(),
        amounts,
        expires_at,
    });
    Ok(snap)
}

pub fn fetch_sub2api(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let key = read_api_key(base_dir, acc)?;
    let base = normalize_base_url(&acc.source).map_err(FetchError::reauth)?;
    probe_sub2api(&base, &key, 12_000)
}

fn probe_sub2api(base: &str, key: &str, timeout_ms: i32) -> Result<AiQuotaSnapshotDto, FetchError> {
    let trimmed = base.strip_suffix("/v1").unwrap_or(base);
    let url = format!("{}/v1/usage", trimmed);
    let auth = format!("Bearer {}", key);
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let resp = winhttp::request("GET", &url, &headers, None, &relay_opts(&url, timeout_ms))
        .map_err(FetchError::transient)?;
    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("Sub2API Key 无效"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("Sub2API HTTP {}", resp.status)));
    }
    let val: serde_json::Value = serde_json::from_str(&resp.body)
        .map_err(|e| FetchError::transient(format!("Sub2API JSON 失败: {e}")))?;
    let mut snap = empty_snapshot("Sub2API");
    let mut amounts = Vec::new();
    let mode = val.get("mode").and_then(|v| v.as_str()).unwrap_or("");
    if mode == "quota_limited" {
        if let Some(q) = val.get("quota") {
            amounts.push(AiQuotaRelayAmountDto {
                label: Some("配额".to_string()),
                remaining: q.get("remaining").and_then(val_as_f64).or_else(|| val.get("remaining").and_then(val_as_f64)),
                total: q.get("limit").and_then(val_as_f64),
                used: q.get("used").and_then(val_as_f64),
                unit: "USD".to_string(),
                unlimited: false,
            });
        }
        if let Some(rls) = val.get("rate_limits").and_then(|v| v.as_array()) {
            for rl in rls {
                let win = rl.get("window").and_then(|v| v.as_str()).unwrap_or("窗口");
                let secs = match win {
                    "5h" => Some(5 * 3600),
                    "1d" => Some(86400),
                    "7d" => Some(7 * 86400),
                    _ => None,
                };
                if let (Some(lim), Some(rem)) = (
                    rl.get("limit").and_then(val_as_f64),
                    rl.get("remaining").and_then(val_as_f64),
                ) {
                    if lim > 0.0 {
                        let reset = rl.get("reset_at").and_then(parse_ts_flexible);
                        snap.windows.push(make_window(
                            win,
                            secs,
                            clamp_pct((rem / lim) * 100.0),
                            reset,
                        ));
                    }
                }
            }
            // Prioritize 5h and 7d period windows ahead of daily/other windows for dual rings.
            snap.windows.sort_by_key(|w| match w.seconds {
                Some(18_000) => 0,
                Some(604_800) => 1,
                Some(86_400) => 2,
                Some(_) => 3,
                None => 4,
            });
        }
    } else if mode == "unrestricted" {
        if let Some(sub) = val.get("subscription") {
            for (k, lbl) in [
                ("daily", "今日"),
                ("weekly", "本周"),
                ("monthly", "本月"),
            ] {
                let lim = sub.get(&format!("{}_limit_usd", k)).and_then(val_as_f64);
                let used = sub.get(&format!("{}_usage_usd", k)).and_then(val_as_f64);
                if lim.is_some() || used.is_some() {
                    let rem = match (lim, used) {
                        (Some(l), Some(u)) => Some((l - u).max(0.0)),
                        _ => None,
                    };
                    amounts.push(AiQuotaRelayAmountDto {
                        label: Some(lbl.to_string()),
                        remaining: rem,
                        total: lim,
                        used,
                        unit: "USD".to_string(),
                        unlimited: false,
                    });
                }
            }
        }
        if amounts.is_empty() {
            if let Some(bal) = val.get("balance").and_then(val_as_f64) {
                amounts.push(AiQuotaRelayAmountDto {
                    label: Some("余额".to_string()),
                    remaining: Some(bal),
                    total: None,
                    used: None,
                    unit: "USD".to_string(),
                    unlimited: false,
                });
            }
        }
    } else if let Some(rem) = val.get("remaining").and_then(val_as_f64) {
        let unit = val.get("unit").and_then(|v| v.as_str()).unwrap_or("USD").to_string();
        let total = val.get("quota").and_then(val_as_f64);
        amounts.push(AiQuotaRelayAmountDto {
            label: Some("剩余".to_string()),
            remaining: Some(rem),
            total,
            used: total.map(|t| (t - rem).max(0.0)),
            unit,
            unlimited: false,
        });
    } else {
        return Err(FetchError::transient("无法识别 Sub2API 响应格式"));
    }

    snap.relay = Some(AiQuotaRelayDto {
        source: "Sub2Api".to_string(),
        amounts,
        expires_at: None,
    });
    Ok(snap)
}

pub fn fetch_one_api(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let key = read_api_key(base_dir, acc)?;
    let base = normalize_base_url(&acc.source).map_err(FetchError::reauth)?;
    probe_one_api(&base, &key, 12_000)
}

fn probe_one_api(base: &str, key: &str, timeout_ms: i32) -> Result<AiQuotaSnapshotDto, FetchError> {
    let sub_url = format!("{}/dashboard/billing/subscription", base);
    let usage_url = format!("{}/dashboard/billing/usage", base);
    let auth = format!("Bearer {}", key);
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];

    let sub_resp = winhttp::request("GET", &sub_url, &headers, None, &relay_opts(&sub_url, timeout_ms))
        .map_err(FetchError::transient)?;
    if sub_resp.status == 401 || sub_resp.status == 403 {
        return Err(FetchError::reauth("One API Key 无效"));
    }
    if !(200..300).contains(&sub_resp.status) {
        return Err(FetchError::transient(format!("OneAPI HTTP {}", sub_resp.status)));
    }
    let sub_val: serde_json::Value = serde_json::from_str(&sub_resp.body)
        .map_err(|e| FetchError::transient(format!("OneAPI JSON 失败: {e}")))?;
    if sub_val.get("object").and_then(|v| v.as_str()) != Some("billing_subscription")
        && sub_val.get("hard_limit_usd").is_none()
    {
        return Err(FetchError::transient("非 OneAPI billing_subscription 响应"));
    }
    let hard_limit = sub_val.get("hard_limit_usd").and_then(val_as_f64);
    let unlimited = hard_limit.is_some_and(|v| v >= 99_999_999.0);
    let expires_at = sub_val.get("access_until").and_then(parse_ts_flexible);

    let mut total_used = None;
    if let Ok(u_resp) = winhttp::request("GET", &usage_url, &headers, None, &relay_opts(&usage_url, timeout_ms)) {
        if (200..300).contains(&u_resp.status) {
            if let Ok(uv) = serde_json::from_str::<serde_json::Value>(&u_resp.body) {
                if let Some(raw_u) = uv.get("total_usage").and_then(val_as_f64) {
                    total_used = Some(raw_u / 100.0);
                }
            }
        }
    }

    let remaining = if unlimited {
        None
    } else {
        match (hard_limit, total_used) {
            (Some(l), Some(u)) => Some((l - u).max(0.0)),
            (Some(l), None) => Some(l),
            _ => None,
        }
    };

    let mut snap = empty_snapshot("One API");
    snap.relay = Some(AiQuotaRelayDto {
        source: "OneApi".to_string(),
        amounts: vec![AiQuotaRelayAmountDto {
            label: Some("总额度".to_string()),
            remaining,
            total: if unlimited { None } else { hard_limit },
            used: total_used,
            unit: "USD".to_string(),
            unlimited,
        }],
        expires_at,
    });
    Ok(snap)
}

pub fn detect_relay_protocol(base_url: &str, api_key: &str) -> Result<(String, AiQuotaSnapshotDto), String> {
    let base = normalize_base_url(base_url)?;
    let key = api_key.trim();
    if key.is_empty() {
        return Err("请输入 API Key".to_string());
    }
    if let Ok(snap) = probe_relay_general(&base, key, 5000) {
        return Ok(("relay_general".to_string(), snap));
    }
    if let Ok(snap) = probe_new_api_key(&base, key, 5000) {
        return Ok(("new_api".to_string(), snap));
    }
    if let Ok(snap) = probe_sub2api(&base, key, 5000) {
        return Ok(("sub2api".to_string(), snap));
    }
    if let Ok(snap) = probe_one_api(&base, key, 5000) {
        return Ok(("one_api".to_string(), snap));
    }
    Err("未能自动识别该中转站协议，请手动选择协议或使用自定义 JSON 路径".to_string())
}

fn json_by_dot_path<'a>(root: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let trimmed = path.trim().trim_start_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    let mut cur = root;
    for part in trimmed.split('.') {
        if let Ok(idx) = part.parse::<usize>() {
            cur = cur.get(idx)?;
        } else {
            cur = cur.get(part)?;
        }
    }
    Some(cur)
}

pub fn fetch_relay_custom(
    base_dir: &Path,
    acc: &StoredAccount,
) -> Result<AiQuotaSnapshotDto, FetchError> {
    let cfg = read_vault_json(base_dir, acc)?;
    let base = normalize_base_url(&acc.source).map_err(FetchError::reauth)?;
    let key = cfg.get("api_key").and_then(|v| v.as_str()).unwrap_or("");
    let raw_url = cfg
        .get("url")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&base);
    let url = raw_url
        .replace("{{baseUrl}}", &base)
        .replace("{{apiKey}}", key);
    let method = cfg
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let method = if method == "POST" { "POST" } else { "GET" };
    let body_owned = cfg
        .get("body")
        .and_then(|v| v.as_str())
        .map(|b| b.replace("{{baseUrl}}", &base).replace("{{apiKey}}", key));

    let mut headers: Vec<(String, String)> = vec![
        ("Accept".to_string(), "application/json".to_string()),
    ];
    if !key.is_empty() {
        headers.push(("Authorization".to_string(), format!("Bearer {}", key)));
    }
    if let Some(hdr_map) = cfg.get("headers").and_then(|v| v.as_object()) {
        for (k, v) in hdr_map {
            let kl = k.to_ascii_lowercase();
            if matches!(kl.as_str(), "host" | "content-length" | "transfer-encoding" | "connection") {
                continue;
            }
            if let Some(vs) = v.as_str() {
                headers.push((
                    k.clone(),
                    vs.replace("{{baseUrl}}", &base).replace("{{apiKey}}", key),
                ));
            }
        }
    }
    let hdr_refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let resp = winhttp::request(
        method,
        &url,
        &hdr_refs,
        body_owned.as_deref(),
        &relay_opts(&url, 12_000),
    )
    .map_err(FetchError::transient)?;

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("自定义中转凭证无效"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("Custom Relay HTTP {}", resp.status)));
    }
    let val: serde_json::Value = serde_json::from_str(&resp.body)
        .map_err(|e| FetchError::transient(format!("Custom JSON 失败: {e}")))?;

    let rem = cfg
        .get("remaining_path")
        .and_then(|v| v.as_str())
        .and_then(|p| json_by_dot_path(&val, p))
        .and_then(val_as_f64);
    let total = cfg
        .get("total_path")
        .and_then(|v| v.as_str())
        .and_then(|p| json_by_dot_path(&val, p))
        .and_then(val_as_f64);
    let used = cfg
        .get("used_path")
        .and_then(|v| v.as_str())
        .and_then(|p| json_by_dot_path(&val, p))
        .and_then(val_as_f64);
    let unit = cfg
        .get("unit")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("USD")
        .to_string();
    let plan = cfg
        .get("plan_path")
        .and_then(|v| v.as_str())
        .and_then(|p| json_by_dot_path(&val, p))
        .and_then(|v| v.as_str())
        .unwrap_or("自定义中转")
        .to_string();

    let mut snap = empty_snapshot(plan);
    snap.relay = Some(AiQuotaRelayDto {
        source: "RelayCustom".to_string(),
        amounts: vec![AiQuotaRelayAmountDto {
            label: Some("自定义配额".to_string()),
            remaining: rem.or_else(|| match (total, used) {
                (Some(t), Some(u)) => Some((t - u).max(0.0)),
                _ => None,
            }),
            total,
            used,
            unit,
            unlimited: false,
        }],
        expires_at: None,
    });
    Ok(snap)
}
