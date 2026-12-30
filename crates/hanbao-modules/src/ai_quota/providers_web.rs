use super::common::{
    clamp_pct, empty_snapshot, make_window, now_unix_secs, parse_ts_flexible, FetchError,
    StoredAccount,
};
use super::crypto::{
    base64url_encode, decode_jwt_payload, decrypt_chromium_v10, random_bytes, random_hex,
    sha256_bytes, sha256_hex, vault_read, vault_write,
};
use crate::winhttp::{self, HttpRequestOptions};
use hanbao_core::{
    AiQuotaCreditsDto, AiQuotaDiscoveredDto, AiQuotaSnapshotDto,
};
use hanbao_storage::read_chromium_cookies;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn web_opts(timeout_ms: i32) -> HttpRequestOptions {
    HttpRequestOptions {
        timeout_ms,
        max_bytes: 2 * 1024 * 1024,
        follow_redirects: false,
        bypass_proxy: false,
    }
}

pub fn open_browser_url(url: &str) {
    unsafe {
        let op = HSTRING::from("open");
        let target = HSTRING::from(url);
        let _ = ShellExecuteW(None, &op, &target, None, None, SW_SHOWNORMAL);
    }
}

fn read_vault_json(base_dir: &Path, acc: &StoredAccount) -> Result<serde_json::Value, FetchError> {
    let slot = acc
        .slot
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| FetchError::reauth("缺少凭证槽位，请重新连接账号"))?;
    let plain = vault_read(base_dir, slot).map_err(FetchError::reauth)?;
    serde_json::from_slice(&plain).map_err(|e| FetchError::reauth(format!("凭证解析失败: {e}")))
}

fn appdata_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

fn localappdata_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/* ================================================================
   1. GEMINI WEB
   ================================================================ */

pub fn save_gemini_cookie(
    base_dir: &Path,
    email: &str,
    cookie: &str,
) -> Result<(String, String), String> {
    let clean_email = email.trim().to_string();
    let clean_cookie = cookie.trim().to_string();
    if clean_email.is_empty() || !clean_email.contains('@') {
        return Err("请输入关联的 Google 邮箱".to_string());
    }
    if !(clean_cookie.contains("SID=")
        || clean_cookie.contains("__Secure-1PSID=")
        || clean_cookie.contains("__Secure-3PSID="))
    {
        return Err("Cookie 中缺少 SID / __Secure-1PSID 字段".to_string());
    }
    let slot = format!("gemini-{}", &sha256_hex(clean_email.to_lowercase().as_bytes())[..24]);
    let payload = serde_json::json!({
        "email": clean_email,
        "cookie": clean_cookie,
    });
    let bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    vault_write(base_dir, &slot, &bytes)?;
    Ok((clean_email, slot))
}

pub fn fetch_gemini(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let cred = read_vault_json(base_dir, acc)?;
    let email = cred
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or(&acc.source);
    let cookie = cred
        .get("cookie")
        .and_then(|v| v.as_str())
        .ok_or_else(|| FetchError::reauth("Gemini Cookie 缺失"))?;

    let vars = r#"{"g1Request":{"entrypoints":["GEMINI_USAGE_SETTINGS_UPGRADE_BANNER"]},"workspaceRequest":{"recommendationsForSurfaceRequests":[]}}"#;
    let mut url = format!(
        "https://gemini.google.com/_/BardChatUi/graphql/schemas/GEMINI_WEB_GRAPHQL/executeQuery?query_signature={}&variables={}&authuser={}",
        winhttp::url_encode_component("2/oee4e7iJB+YlSRDtGuxpv36rfWVddgii370z2JvCuVM="),
        winhttp::url_encode_component(vars),
        winhttp::url_encode_component(email),
    );

    let headers = [
        ("Cookie", cookie),
        ("Accept", "application/json"),
        ("Referer", "https://gemini.google.com/usage"),
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Hanbao/0.1"),
    ];

    let mut resp = None;
    for _ in 0..=3 {
        let r = winhttp::request("GET", &url, &headers, None, &web_opts(15_000))
            .map_err(FetchError::transient)?;
        if (300..400).contains(&r.status) {
            if let Some(loc) = r.location.as_deref() {
                if loc.starts_with("https://gemini.google.com/") {
                    url = loc.to_string();
                    continue;
                } else if loc.starts_with('/') {
                    url = format!("https://gemini.google.com{}", loc);
                    continue;
                } else {
                    return Err(FetchError::reauth("Gemini 登录状态已失效（跳转到外部登录页）"));
                }
            }
        }
        resp = Some(r);
        break;
    }

    let r = resp.ok_or_else(|| FetchError::transient("Gemini 重定向次数过多"))?;
    if r.status == 401 || r.status == 403 {
        return Err(FetchError::reauth("Gemini Cookie 已失效，请重新粘贴"));
    }
    if !(200..300).contains(&r.status) {
        return Err(FetchError::transient(format!("Gemini HTTP {}", r.status)));
    }
    parse_gemini_usage(&r.body).map_err(FetchError::transient)
}

pub fn parse_gemini_usage(body: &str) -> Result<AiQuotaSnapshotDto, String> {
    let trimmed = body.trim_start();
    let clean = trimmed
        .strip_prefix(")]}'")
        .unwrap_or(trimmed)
        .trim_start();
    let val: serde_json::Value =
        serde_json::from_str(clean).map_err(|e| format!("Gemini JSON 解析失败: {e}"))?;

    let info = val
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find_map(|item| item.pointer("/data/viewer/rpcs/getUsageInfo"))
        })
        .or_else(|| val.pointer("/data/viewer/rpcs/getUsageInfo"))
        .ok_or("Gemini 响应缺少 getUsageInfo（Cookie 可能已过期）")?;

    let tier = info
        .get("subscriptionTier")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let plan = match tier {
        "TIER1" => "AI Pro".to_string(),
        "TIER2" => "AI Ultra".to_string(),
        "" => "Gemini".to_string(),
        other => other.to_string(),
    };
    let mut snap = empty_snapshot(plan);
    if let Some(pools) = info.get("pools").and_then(|v| v.as_array()) {
        for p in pools {
            let ptype = p.get("poolType").and_then(|v| v.as_str()).unwrap_or("");
            let used = p
                .get("percentageUsed")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let rem_pct = if used <= 1.0 {
                clamp_pct((1.0 - used) * 100.0)
            } else {
                clamp_pct(100.0 - used)
            };
            let reset = p
                .pointer("/gxu/windowRefreshesAt")
                .and_then(parse_ts_flexible);
            let (label, secs) = match ptype {
                "GXU_FIVE_HOURLY" => ("5 小时".to_string(), Some(5 * 3600)),
                "GXU_WEEKLY" => ("本周".to_string(), Some(7 * 86400)),
                _ => (ptype.to_string(), None),
            };
            snap.windows.push(make_window(label, secs, rem_pct, reset));
        }
    }
    Ok(snap)
}

/* ================================================================
   2. DOUBAO (Local App Cookie Import + Manual Cookie Paste)
   ================================================================ */

fn doubao_user_data_dirs() -> Vec<PathBuf> {
    let Some(lad) = localappdata_dir() else {
        return Vec::new();
    };
    ["Doubao", "DoubaoWork"]
        .into_iter()
        .map(|name| lad.join(name).join("User Data"))
        .filter(|p| p.is_dir())
        .collect()
}

pub fn import_doubao_local_cookie() -> Result<(String, String), String> {
    for ud in doubao_user_data_dirs() {
        let local_state = ud.join("Local State");
        if !local_state.is_file() {
            continue;
        }
        let last_used = fs::read_to_string(&local_state)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| {
                v.pointer("/profile/last_used")
                    .and_then(|s| s.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "Default".to_string());
        let cookies_db = ud.join(&last_used).join("Network").join("Cookies");
        if !cookies_db.is_file() {
            continue;
        }
        let tmp_copy = std::env::temp_dir().join(format!(
            "hanbao_doubao_cookies_{}.db",
            random_hex(6)
        ));
        if fs::copy(&cookies_db, &tmp_copy).is_err() {
            continue;
        }
        let parsed = read_chromium_cookies(&tmp_copy);
        let _ = fs::remove_file(&tmp_copy);
        let Ok((meta_ver, rows)) = parsed else {
            continue;
        };

        let mut pairs = Vec::new();
        let mut sessionid = String::new();
        for row in rows {
            let val = if !row.encrypted_value.is_empty() && row.encrypted_value.starts_with(b"v10") {
                match decrypt_chromium_v10(&local_state, &row.encrypted_value) {
                    Ok(mut plain) => {
                        if meta_ver >= 24 && plain.len() > 32 {
                            plain.drain(..32);
                        }
                        String::from_utf8_lossy(&plain).to_string()
                    }
                    Err(_) => continue,
                }
            } else {
                row.value
            };
            if val.is_empty() {
                continue;
            }
            if row.name == "sessionid" {
                sessionid = val.clone();
            }
            pairs.push(format!("{}={}", row.name, val));
        }
        if !sessionid.is_empty() && !pairs.is_empty() {
            return Ok((pairs.join("; "), sessionid));
        }
    }
    Err("未在本地豆包桌面端检测到已登录的 Cookie".to_string())
}

pub fn discover_doubao(existing_slots: &HashSet<String>) -> Vec<AiQuotaDiscoveredDto> {
    if let Ok((_cookie, sid)) = import_doubao_local_cookie() {
        let slot = format!("doubao-{}", &sha256_hex(sid.as_bytes())[..20]);
        return vec![AiQuotaDiscoveredDto {
            provider: "doubao".to_string(),
            alias: "豆包本地客户端".to_string(),
            source: "local-app".to_string(),
            slot: slot.clone(),
            already_added: existing_slots.contains(&slot),
            detail: "已从本地豆包客户端提取登录会话".to_string(),
        }];
    }
    Vec::new()
}

pub fn save_doubao_cookie(base_dir: &Path, cookie_raw: &str) -> Result<(String, String), String> {
    let cookie = cookie_raw.trim().to_string();
    if cookie.is_empty() || !cookie.contains("sessionid=") {
        return Err("豆包 Cookie 中缺少 sessionid 字段".to_string());
    }
    let sid = cookie
        .split(';')
        .filter_map(|p| p.trim().strip_prefix("sessionid="))
        .next()
        .unwrap_or(&cookie);
    let slot = format!("doubao-{}", &sha256_hex(sid.as_bytes())[..20]);
    let bytes = serde_json::to_vec(&serde_json::json!({ "cookie": cookie }))
        .map_err(|e| e.to_string())?;
    vault_write(base_dir, &slot, &bytes)?;
    Ok(("local".to_string(), slot))
}

pub fn fetch_doubao(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let cred = read_vault_json(base_dir, acc)?;
    let cookie = cred
        .get("cookie")
        .and_then(|v| v.as_str())
        .ok_or_else(|| FetchError::reauth("豆包 Cookie 缺失"))?;

    let headers = [
        ("Cookie", cookie),
        ("Origin", "https://www.doubao.com"),
        ("Referer", "https://www.doubao.com/member/quota-management"),
        ("Accept", "application/json, text/plain, */*"),
        ("Content-Type", "application/json"),
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/134.0.0.0 Safari/537.36"),
    ];
    let resp = winhttp::request(
        "POST",
        "https://www.doubao.com/alice/commerce/sale/subscription/quota/summary/",
        &headers,
        Some(r#"{"product_line":"membership"}"#),
        &web_opts(15_000),
    )
    .map_err(FetchError::transient)?;

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("豆包登录态已过期，请重新导入或粘贴 Cookie"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("豆包 HTTP {}", resp.status)));
    }
    parse_doubao_summary(&resp.body)
}

pub fn parse_doubao_summary(body: &str) -> Result<AiQuotaSnapshotDto, FetchError> {
    let val: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| FetchError::transient(format!("豆包 JSON 解析失败: {e}")))?;
    let code = val.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
    if code == 710012001 {
        return Err(FetchError::reauth("豆包登录已过期 (710012001)，请重新连接"));
    }
    if code != 0 {
        let msg = val.get("msg").and_then(|v| v.as_str()).unwrap_or("未知错误");
        return Err(FetchError::transient(format!("豆包接口错误 ({code}): {msg}")));
    }

    let data = val.get("data").unwrap_or(&val);
    let plan = data
        .pointer("/current_subscription/display/short_name")
        .or_else(|| data.pointer("/current_subscription/display/product_name"))
        .and_then(|v| v.as_str())
        .unwrap_or("豆包会员")
        .to_string();

    let mut snap = empty_snapshot(plan);
    for (sec_key, is_extra) in [
        ("window_limit_section", false),
        ("incentive_quota_section", true),
    ] {
        let Some(groups) = data
            .get(sec_key)
            .and_then(|s| s.get("window_limit_groups"))
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        for grp in groups {
            let gname = grp
                .get("name")
                .or_else(|| grp.get("feature_group_name"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            let Some(limits) = grp.get("window_limits").and_then(|v| v.as_array()) else {
                continue;
            };
            for lim in limits {
                let wtype = lim.get("window_type").and_then(|v| v.as_i64()).unwrap_or(0);
                let (base_lbl, secs) = match wtype {
                    1 => ("5 小时", Some(5 * 3600)),
                    2 => ("本周", Some(7 * 86400)),
                    3 => ("活动额度", None),
                    _ => (if is_extra { "活动额度" } else { "周期" }, None),
                };
                let label = if !gname.is_empty() && is_extra {
                    if secs.is_none() && gname.ends_with("额度") {
                        gname.to_string()
                    } else {
                        format!("{} · {}", gname, base_lbl)
                    }
                } else {
                    base_lbl.to_string()
                };
                let exhausted = lim
                    .get("usage_exhausted")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let rem = if exhausted {
                    0.0
                } else if let Some(used_pct) = lim.get("used_percent").and_then(|v| v.as_f64()) {
                    clamp_pct(100.0 - used_pct)
                } else if let (Some(used_a), Some(tot_a)) = (
                    lim.get("used_amount").and_then(|v| v.as_f64()),
                    lim.get("total_amount").and_then(|v| v.as_f64()),
                ) {
                    if tot_a > 0.0 {
                        clamp_pct(((tot_a - used_a) / tot_a) * 100.0)
                    } else {
                        0.0
                    }
                } else {
                    100.0
                };
                let reset = lim.get("end_time").and_then(parse_ts_flexible);
                let w = make_window(label, secs, rem, reset);
                if is_extra {
                    snap.extra.push(w);
                } else {
                    snap.windows.push(w);
                }
            }
        }
    }
    Ok(snap)
}

/* ================================================================
   3. WORKBUDDY (Local Info + Browser OAuth + Credits)
   ================================================================ */

fn workbuddy_info_path() -> Option<PathBuf> {
    localappdata_dir().map(|lad| {
        lad.join("CodeBuddyExtension")
            .join("Data")
            .join("Public")
            .join("auth")
            .join("workbuddy-desktop-ai.info")
    })
}

pub fn discover_workbuddy(existing_slots: &HashSet<String>) -> Vec<AiQuotaDiscoveredDto> {
    let Some(p) = workbuddy_info_path() else {
        return Vec::new();
    };
    if !p.is_file() || p.with_extension("info.logged-out").is_file() {
        return Vec::new();
    }
    if let Ok(raw) = fs::read_to_string(&p) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if val
                .pointer("/account/isCurrentOneIdEnterprise")
                .and_then(|v| v.as_bool())
                == Some(true)
            {
                return Vec::new();
            }
            if let (Some(uid), Some(_tok)) = (
                val.pointer("/account/uid").and_then(|v| v.as_str()),
                val.pointer("/auth/accessToken").and_then(|v| v.as_str()),
            ) {
                let slot = format!("wb-{}", &sha256_hex(uid.as_bytes())[..22]);
                let nick = val
                    .pointer("/account/nickname")
                    .and_then(|v| v.as_str())
                    .unwrap_or("WorkBuddy 本机");
                return vec![AiQuotaDiscoveredDto {
                    provider: "workbuddy".to_string(),
                    alias: nick.to_string(),
                    source: "local".to_string(),
                    slot: slot.clone(),
                    already_added: existing_slots.contains(&slot),
                    detail: "已识别本地 CodeBuddy 登录信息".to_string(),
                }];
            }
        }
    }
    Vec::new()
}

pub fn import_workbuddy_local(base_dir: &Path) -> Result<(String, String), String> {
    let p = workbuddy_info_path().ok_or("未找到本地 WorkBuddy 凭证路径")?;
    let raw = fs::read_to_string(&p).map_err(|e| format!("读取 WorkBuddy 本地凭证失败: {e}"))?;
    let val: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let uid = val
        .pointer("/account/uid")
        .and_then(|v| v.as_str())
        .ok_or("缺少 uid")?;
    let access_token = val
        .pointer("/auth/accessToken")
        .and_then(|v| v.as_str())
        .ok_or("缺少 accessToken")?;
    let refresh_token = val
        .pointer("/auth/refreshToken")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let domain = val
        .pointer("/auth/domain")
        .and_then(|v| v.as_str())
        .unwrap_or("www.codebuddy.cn");
    let alias = val
        .pointer("/account/nickname")
        .and_then(|v| v.as_str())
        .unwrap_or("WorkBuddy")
        .to_string();

    let slot = format!("wb-{}", &sha256_hex(uid.as_bytes())[..22]);
    let secret = serde_json::json!({
        "uid": uid,
        "access_token": access_token,
        "refresh_token": refresh_token,
        "domain": domain,
    });
    vault_write(base_dir, &slot, &serde_json::to_vec(&secret).unwrap())?;
    Ok((alias, slot))
}

pub fn start_workbuddy_oauth_blocking(base_dir: &Path) -> Result<(String, String), String> {
    let headers = [
        ("X-No-Authorization", "true"),
        ("X-No-User-Id", "true"),
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
    ];
    let resp = winhttp::request(
        "POST",
        "https://www.codebuddy.cn/v2/plugin/auth/state?platform=daozai",
        &headers,
        Some("{}"),
        &web_opts(12_000),
    )?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("WorkBuddy OAuth 初始化失败 (HTTP {})", resp.status));
    }
    let st_val: serde_json::Value = serde_json::from_str(&resp.body).map_err(|e| e.to_string())?;
    let data = st_val.get("data").unwrap_or(&st_val);
    let state_id = data
        .get("state")
        .and_then(|v| v.as_str())
        .ok_or("OAuth 响应缺少 state")?
        .to_string();
    let auth_url = data
        .get("authUrl")
        .and_then(|v| v.as_str())
        .ok_or("OAuth 响应缺少 authUrl")?;

    open_browser_url(auth_url);

    let poll_url = format!(
        "https://www.codebuddy.cn/v2/plugin/auth/token?state={}",
        winhttp::url_encode_component(&state_id)
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
    while std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let Ok(pr) = winhttp::request("GET", &poll_url, &headers, None, &web_opts(10_000)) else {
            continue;
        };
        if let Ok(pv) = serde_json::from_str::<serde_json::Value>(&pr.body) {
            let code = pv.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
            if code == 11217 {
                continue;
            }
            if code == 0 {
                let d = pv.get("data").unwrap_or(&pv);
                let access_token = d
                    .get("accessToken")
                    .and_then(|v| v.as_str())
                    .ok_or("缺少 accessToken")?;
                let refresh_token = d.get("refreshToken").and_then(|v| v.as_str()).unwrap_or("");
                let domain = d.get("domain").and_then(|v| v.as_str()).unwrap_or("www.codebuddy.cn");
                // Fetch uid from /v2/plugin/accounts
                let auth_hdr = format!("Bearer {}", access_token);
                let acc_resp = winhttp::request(
                    "GET",
                    "https://www.codebuddy.cn/v2/plugin/accounts",
                    &[("Authorization", auth_hdr.as_str()), ("Accept", "application/json")],
                    None,
                    &web_opts(10_000),
                )?;
                let av: serde_json::Value =
                    serde_json::from_str(&acc_resp.body).unwrap_or_default();
                let first_acc = av
                    .pointer("/data")
                    .and_then(|x| x.as_array())
                    .and_then(|a| a.first());
                let uid = first_acc
                    .and_then(|a| a.get("uid").and_then(|v| v.as_str()))
                    .unwrap_or("workbuddy-user");
                let alias = first_acc
                    .and_then(|a| a.get("nickname").and_then(|v| v.as_str()))
                    .unwrap_or("WorkBuddy")
                    .to_string();

                let slot = format!("wb-{}", &sha256_hex(uid.as_bytes())[..22]);
                let secret = serde_json::json!({
                    "uid": uid,
                    "access_token": access_token,
                    "refresh_token": refresh_token,
                    "domain": domain,
                });
                vault_write(base_dir, &slot, &serde_json::to_vec(&secret).unwrap())?;
                return Ok((alias, slot));
            }
        }
    }
    Err("WorkBuddy 浏览器登录超时".to_string())
}

pub fn fetch_workbuddy(
    base_dir: &Path,
    acc: &StoredAccount,
) -> Result<AiQuotaSnapshotDto, FetchError> {
    let mut cred = read_vault_json(base_dir, acc)?;
    let uid = cred
        .get("uid")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut token = cred
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let refresh_tok = cred
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let domain = cred
        .get("domain")
        .and_then(|v| v.as_str())
        .unwrap_or("www.codebuddy.cn")
        .to_string();

    if token.is_empty() || uid.is_empty() {
        return Err(FetchError::reauth("WorkBuddy 凭证不完整"));
    }

    let do_req = |tok: &str| {
        let auth = format!("Bearer {}", tok);
        let headers = [
            ("Authorization", auth.as_str()),
            ("X-User-Id", uid.as_str()),
            ("X-Domain", domain.as_str()),
            ("X-Client-Platform", "web"),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
        ];
        winhttp::request(
            "POST",
            "https://www.codebuddy.cn/billing/meter/get-user-resource-summary",
            &headers,
            Some("{}"),
            &web_opts(12_000),
        )
    };

    let mut resp = do_req(&token).map_err(FetchError::transient)?;
    if (resp.status == 401 || resp.status == 403) && !refresh_tok.is_empty() {
        let r_headers = [
            ("X-Refresh-Token", refresh_tok.as_str()),
            ("X-Auth-Refresh-Source", "plugin"),
            ("X-Domain", domain.as_str()),
            ("Accept", "application/json"),
        ];
        if let Ok(rr) = winhttp::request(
            "POST",
            "https://www.codebuddy.cn/v2/plugin/auth/token/refresh",
            &r_headers,
            Some("{}"),
            &web_opts(12_000),
        ) {
            if let Ok(rv) = serde_json::from_str::<serde_json::Value>(&rr.body) {
                if let Some(new_tok) = rv.pointer("/data/accessToken").and_then(|v| v.as_str()) {
                    token = new_tok.to_string();
                    if let Some(obj) = cred.as_object_mut() {
                        obj.insert("access_token".to_string(), serde_json::json!(token));
                        if let Some(nr) = rv.pointer("/data/refreshToken").and_then(|v| v.as_str()) {
                            obj.insert("refresh_token".to_string(), serde_json::json!(nr));
                        }
                    }
                    if let Some(slot) = &acc.slot {
                        let _ = vault_write(base_dir, slot, &serde_json::to_vec(&cred).unwrap());
                    }
                    resp = do_req(&token).map_err(FetchError::transient)?;
                }
            }
        }
    }

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("WorkBuddy 登录已失效，请重新连接"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("WorkBuddy HTTP {}", resp.status)));
    }
    let val: serde_json::Value = serde_json::from_str(&resp.body)
        .map_err(|e| FetchError::transient(format!("WorkBuddy JSON 失败: {e}")))?;
    if val.get("code").and_then(|v| v.as_i64()) != Some(0) {
        return Err(FetchError::transient("WorkBuddy 接口返回错误"));
    }

    let data = val.get("data").unwrap_or(&val);
    let plan = data
        .get("SubscriptionPackageName")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("WorkBuddy")
        .to_string();

    let mut total_rem = 0.0_f64;
    let mut pkgs = Vec::new();
    if let Some(arr) = data.get("Packages").and_then(|v| v.as_array()) {
        for p in arr {
            let cap = p
                .get("CycleRemainCapacity")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let name = p
                .get("PackageName")
                .or_else(|| p.get("Name"))
                .and_then(|v| v.as_str())
                .unwrap_or("积分包")
                .to_string();
            total_rem += cap;
            if cap > 0.0 {
                pkgs.push((name, cap));
            }
        }
    }

    let mut snap = empty_snapshot(plan);
    snap.credits = Some(AiQuotaCreditsDto {
        remaining: total_rem,
        packages: pkgs,
    });
    Ok(snap)
}

/* ================================================================
   4. GROK BOT / CURSOR SAND
   ================================================================ */

fn grok_secrets_path() -> Option<PathBuf> {
    appdata_dir().map(|ad| ad.join("Grok Bot").join("sand-secrets.json"))
}

pub fn discover_grok_bot(existing_slots: &HashSet<String>) -> Vec<AiQuotaDiscoveredDto> {
    let Some(p) = grok_secrets_path() else {
        return Vec::new();
    };
    if !p.is_file() {
        return Vec::new();
    }
    if let Ok(tok) = read_grok_native_token(&p) {
        let sub = decode_jwt_payload(&tok)
            .and_then(|j| j.get("sub").and_then(|v| v.as_str()).map(str::to_string))
            .unwrap_or_else(|| "native".to_string());
        let slot = format!("grok-{}", &sha256_hex(sub.as_bytes())[..22]);
        return vec![AiQuotaDiscoveredDto {
            provider: "grok_bot".to_string(),
            alias: "Grok Bot 本机".to_string(),
            source: p.to_string_lossy().to_string(),
            slot: slot.clone(),
            already_added: existing_slots.contains(&slot),
            detail: "已识别本地 Grok Bot 登录凭证".to_string(),
        }];
    }
    Vec::new()
}

fn read_grok_native_token(path: &Path) -> Result<String, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("读取 Grok Bot 凭证失败: {e}"))?;
    let val: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let accounts = val
        .pointer("/cursor-accounts/accounts")
        .and_then(|v| v.as_object())
        .ok_or("sand-secrets.json 缺少 cursor-accounts.accounts")?;
    let local_state = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("Local State");

    for (_slot, acc) in accounts {
        let Some(enc_str) = acc.get("cursor-access-token").and_then(|v| v.as_str()) else {
            continue;
        };
        if enc_str.starts_with("eyJ") {
            return Ok(enc_str.to_string());
        }
        // Try hex or base64 encoded DPAPI/v10 Electron secret
        if let Ok(bytes) = base64::engine::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            enc_str.trim(),
        ) {
            if let Ok(plain) = decrypt_chromium_v10(&local_state, &bytes) {
                let s = String::from_utf8_lossy(&plain).trim().to_string();
                if let Some(idx) = s.find("eyJ") {
                    return Ok(s[idx..].to_string());
                }
            }
        }
    }
    Err("未能解密 Grok Bot 本地 Token（可改用浏览器 OAuth 登录）".to_string())
}

pub fn start_grok_oauth_blocking(base_dir: &Path) -> Result<(String, String), String> {
    let verifier_bytes = random_bytes(32)?;
    let verifier = base64url_encode(&verifier_bytes);
    let challenge = base64url_encode(&sha256_bytes(verifier.as_bytes()));
    let uuid = format!(
        "{}-{}-{}-{}-{}",
        random_hex(4),
        random_hex(2),
        random_hex(2),
        random_hex(2),
        random_hex(6)
    );
    let login_url = format!(
        "https://cursor.com/loginDeepControl?challenge={}&uuid={}&mode=login&redirectTarget=sand&supportsSelectedTeamLogin=true",
        winhttp::url_encode_component(&challenge),
        winhttp::url_encode_component(&uuid)
    );
    open_browser_url(&login_url);

    let poll_url = format!(
        "https://api2.cursor.sh/auth/poll?uuid={}&verifier={}",
        winhttp::url_encode_component(&uuid),
        winhttp::url_encode_component(&verifier)
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(240);
    while std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let Ok(resp) = winhttp::request("GET", &poll_url, &[("Accept", "application/json")], None, &web_opts(10_000)) else {
            continue;
        };
        if resp.status == 200 {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&resp.body) {
                if let Some(access_token) = val.get("accessToken").and_then(|v| v.as_str()) {
                    let refresh_token = val.get("refreshToken").and_then(|v| v.as_str()).unwrap_or("");
                    let sub = decode_jwt_payload(access_token)
                        .and_then(|j| j.get("sub").and_then(|v| v.as_str()).map(str::to_string))
                        .unwrap_or_else(|| random_hex(8));
                    let slot = format!("grok-{}", &sha256_hex(sub.as_bytes())[..22]);
                    let secret = serde_json::json!({
                        "access_token": access_token,
                        "refresh_token": refresh_token,
                    });
                    vault_write(base_dir, &slot, &serde_json::to_vec(&secret).unwrap())?;
                    return Ok(("Grok Bot".to_string(), slot));
                }
            }
        }
    }
    Err("Grok Bot 浏览器 OAuth 登录超时".to_string())
}

fn grok_checksum() -> String {
    let ts_min = (now_unix_secs() / 60).to_string();
    let rnd = random_hex(8);
    format!("{}{}", base64url_encode(ts_min.as_bytes()), rnd)
}

pub fn fetch_grok_bot(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    let mut cred_json = None;
    let mut token = if !acc.source.trim().is_empty() && Path::new(&acc.source).is_file() {
        read_grok_native_token(Path::new(&acc.source)).map_err(FetchError::reauth)?
    } else {
        let v = read_vault_json(base_dir, acc)?;
        let tok = v
            .get("access_token")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        cred_json = Some(v);
        tok
    };

    if token.is_empty() {
        return Err(FetchError::reauth("Grok Bot Token 缺失"));
    }

    let do_req = |tok: &str| {
        let auth = format!("Bearer {}", tok);
        let req_id = random_hex(16);
        let checksum = grok_checksum();
        let headers = [
            ("Authorization", auth.as_str()),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
            ("Connect-Protocol-Version", "1"),
            ("x-cursor-client-type", "sand"),
            ("x-cursor-client-version", "0.1.0"),
            ("x-cursor-checksum", checksum.as_str()),
            ("x-request-id", req_id.as_str()),
            ("x-sand-box-namespace", "prod"),
            ("x-ghost-mode", "true"),
        ];
        winhttp::request(
            "POST",
            "https://api2.cursor.sh/aiserver.v1.DashboardService/GetSandUsageStatus",
            &headers,
            Some("{}"),
            &web_opts(12_000),
        )
    };

    let mut resp = do_req(&token).map_err(FetchError::transient)?;
    if (resp.status == 401 || resp.status == 403) && cred_json.is_some() {
        if let Some(ref mut v) = cred_json {
            let rt = v.get("refresh_token").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if !rt.is_empty() {
                let body = serde_json::json!({
                    "client_id": "KbZUR41cY7W6zRSdpSUJ7I7mLYBKOCmB",
                    "grant_type": "refresh_token",
                    "refresh_token": rt,
                })
                .to_string();
                if let Ok(rr) = winhttp::request(
                    "POST",
                    "https://api2.cursor.sh/oauth/token",
                    &[("Content-Type", "application/json"), ("Accept", "application/json")],
                    Some(&body),
                    &web_opts(12_000),
                ) {
                    if let Ok(rv) = serde_json::from_str::<serde_json::Value>(&rr.body) {
                        if let Some(new_tok) = rv.get("access_token").and_then(|x| x.as_str()) {
                            token = new_tok.to_string();
                            if let Some(obj) = v.as_object_mut() {
                                obj.insert("access_token".to_string(), serde_json::json!(token));
                            }
                            if let Some(slot) = &acc.slot {
                                let _ = vault_write(base_dir, slot, &serde_json::to_vec(&v).unwrap());
                            }
                            resp = do_req(&token).map_err(FetchError::transient)?;
                        }
                    }
                }
            }
        }
    }

    if resp.status == 401 || resp.status == 403 {
        return Err(FetchError::reauth("Grok Bot 登录已过期，请重新连接"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(FetchError::transient(format!("Grok Bot HTTP {}", resp.status)));
    }

    let val: serde_json::Value = serde_json::from_str(&resp.body)
        .map_err(|e| FetchError::transient(format!("Grok Bot JSON 失败: {e}")))?;
    let plan = val
        .get("grokPlanLabel")
        .or_else(|| val.get("cursorPlanName"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Grok Bot")
        .to_string();
    let used_pct = val.get("usagePercent").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let reset = val
        .get("nextResetTimestampUtc")
        .and_then(parse_ts_flexible);

    let mut snap = empty_snapshot(plan);
    snap.windows.push(make_window(
        "周期额度",
        Some(30 * 86400),
        clamp_pct(100.0 - used_pct),
        reset,
    ));
    Ok(snap)
}
