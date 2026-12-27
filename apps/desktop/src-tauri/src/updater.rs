use crate::state::AppState;
use hanbao_core::{UpdateStateKind, UpdateStatusDto};
use hanbao_modules::winhttp::{download_file, request, HttpRequestOptions};
use serde::Deserialize;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use tracing::{info, warn};

pub const DEFAULT_GITHUB_RELEASES_URL: &str =
    "https://api.github.com/repos/LXWHX/hanbaodesktop/releases/latest";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRelease {
    pub version: String,
    pub notes: Option<String>,
    pub download_url: String,
    pub fallback_urls: Vec<String>,
    pub asset_name: String,
    pub asset_size: Option<u64>,
    pub sha256: Option<String>,
    pub require_sha256: bool,
}

static FALLBACK_DOWNLOAD_URLS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static EXPECTED_SHA256: OnceLock<Mutex<(Option<String>, bool)>> = OnceLock::new();

fn set_expected_sha256(sha256: Option<String>, required: bool) {
    let lock = EXPECTED_SHA256.get_or_init(|| Mutex::new((None, false)));
    if let Ok(mut g) = lock.lock() {
        *g = (sha256, required);
    }
}

fn get_expected_sha256() -> (Option<String>, bool) {
    let lock = EXPECTED_SHA256.get_or_init(|| Mutex::new((None, false)));
    lock.lock().map(|g| g.clone()).unwrap_or((None, false))
}

fn compute_file_sha256_hex(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("打开下载文件失败: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("读取下载文件失败: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

fn set_fallback_download_urls(urls: Vec<String>) {
    let lock = FALLBACK_DOWNLOAD_URLS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut g) = lock.lock() {
        *g = urls;
    }
}

fn get_fallback_download_urls() -> Vec<String> {
    let lock = FALLBACK_DOWNLOAD_URLS.get_or_init(|| Mutex::new(Vec::new()));
    lock.lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn parse_feed_urls(raw: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for part in raw.split(',') {
        let cleaned = part.trim();
        if !cleaned.is_empty() && !urls.iter().any(|u: &String| u == cleaned) {
            urls.push(cleaned.to_string());
        }
    }
    urls
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct CustomReleaseManifest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    url: String,
    #[serde(default)]
    fallback_urls: Vec<String>,
    #[serde(default)]
    asset_name: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    sha256: Option<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    if core.is_empty() {
        return None;
    }
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts
        .next()
        .map(|p| p.parse::<u64>())
        .transpose()
        .ok()?
        .unwrap_or(0);
    let patch = parts
        .next()
        .map(|p| p.parse::<u64>())
        .transpose()
        .ok()?
        .unwrap_or(0);
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

pub fn parse_release_manifest(body: &str) -> Result<ParsedRelease, String> {
    if let Ok(gh) = serde_json::from_str::<GithubRelease>(body) {
        let exe_assets: Vec<&GithubAsset> = gh
            .assets
            .iter()
            .filter(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
            .collect();
        let chosen = exe_assets
            .iter()
            .copied()
            .find(|a| {
                let lower = a.name.to_ascii_lowercase();
                lower.contains("setup") || lower.contains("installer")
            })
            .or_else(|| exe_assets.first().copied())
            .ok_or_else(|| "Release 中未找到 Windows (.exe) 安装包".to_string())?;
        let ver = gh
            .tag_name
            .trim()
            .trim_start_matches(['v', 'V'])
            .to_string();
        let notes = gh
            .body
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                gh.name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            });
        return Ok(ParsedRelease {
            version: ver,
            notes,
            download_url: chosen.browser_download_url.clone(),
            fallback_urls: Vec::new(),
            asset_name: chosen.name.clone(),
            asset_size: chosen.size,
            sha256: None,
            require_sha256: false,
        });
    }

    if let Ok(custom) = serde_json::from_str::<CustomReleaseManifest>(body) {
        let ver = custom
            .version
            .trim()
            .trim_start_matches(['v', 'V'])
            .to_string();
        let asset_name = custom
            .asset_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                custom
                    .url
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("hanbao-desktop-update.exe")
                    .to_string()
            });
        let fallback_urls: Vec<String> = custom
            .fallback_urls
            .into_iter()
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty() && u.starts_with("https://") && u != &custom.url)
            .collect();
        let sha256 = custom
            .sha256
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        return Ok(ParsedRelease {
            version: ver,
            notes: custom
                .notes
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            download_url: custom.url,
            fallback_urls,
            asset_name,
            asset_size: custom.size,
            sha256,
            require_sha256: true,
        });
    }

    Err("无法解析更新清单响应".to_string())
}

fn sanitize_asset_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "hanbao-desktop-update.exe".to_string()
    } else if !trimmed.to_ascii_lowercase().ends_with(".exe") {
        format!("{}.exe", trimmed)
    } else {
        trimmed.to_string()
    }
}

pub async fn check_for_updates(state: Arc<AppState>, silent: bool) {
    let prev = match state.update_status.lock() {
        Ok(guard) => guard.clone(),
        Err(_) => return,
    };
    if matches!(
        prev.status,
        UpdateStateKind::Checking | UpdateStateKind::Downloading | UpdateStateKind::Installing
    ) {
        return;
    }

    let current_version = state.distribution_meta.app_version.to_string();
    let feed_url = match state
        .config
        .lock()
        .map(|c| c.general.update_feed_url.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            state
                .distribution_meta
                .default_update_feed_url
                .map(|s| s.to_string())
        }) {
        Some(url) => url,
        None => {
            if !silent {
                state.set_update_status(UpdateStatusDto {
                    status: UpdateStateKind::UpToDate,
                    current_version,
                    checked_at_ms: Some(now_ms()),
                    ..Default::default()
                });
            }
            return;
        }
    };

    let feed_urls = parse_feed_urls(&feed_url);
    if feed_urls.is_empty() {
        if !silent {
            state.set_update_status(UpdateStatusDto {
                status: UpdateStateKind::UpToDate,
                current_version,
                checked_at_ms: Some(now_ms()),
                ..Default::default()
            });
        }
        return;
    }

    if !silent {
        state.set_update_status(UpdateStatusDto {
            status: UpdateStateKind::Checking,
            current_version: current_version.clone(),
            ..Default::default()
        });
    }

    let mut saw_not_found = false;
    let mut last_err: Option<String> = None;

    for url_candidate in feed_urls {
        let url_clone = url_candidate.clone();
        let res = tauri::async_runtime::spawn_blocking(move || {
            let opts = HttpRequestOptions {
                timeout_ms: 12_000,
                max_bytes: 512 * 1024,
                follow_redirects: true,
                bypass_proxy: false,
            };
            request(
                "GET",
                &url_clone,
                &[("Accept", "application/vnd.github+json")],
                None,
                &opts,
            )
        })
        .await;

        let checked_at = Some(now_ms());
        match res {
            Ok(Ok(resp)) => {
                if resp.status == 404 {
                    saw_not_found = true;
                    continue;
                }
                if !(200..300).contains(&resp.status) {
                    last_err = Some(format!("检查更新失败 (HTTP {})", resp.status));
                    continue;
                }
                match parse_release_manifest(&resp.body) {
                    Ok(rel) => {
                        if is_newer_version(&current_version, &rel.version) {
                            info!(
                                "update available: current={} latest={} asset={}",
                                current_version, rel.version, rel.asset_name
                            );
                            set_fallback_download_urls(rel.fallback_urls);
                            set_expected_sha256(rel.sha256, rel.require_sha256);
                            state.set_update_status(UpdateStatusDto {
                                status: UpdateStateKind::Available,
                                current_version,
                                latest_version: Some(rel.version),
                                release_notes: rel.notes,
                                download_url: Some(rel.download_url),
                                asset_name: Some(rel.asset_name),
                                asset_size: rel.asset_size,
                                downloaded_bytes: 0,
                                total_bytes: rel.asset_size.unwrap_or(0),
                                error: None,
                                checked_at_ms: checked_at,
                            });
                        } else {
                            set_fallback_download_urls(Vec::new());
                            set_expected_sha256(None, false);
                            if !silent {
                                state.set_update_status(UpdateStatusDto {
                                    status: UpdateStateKind::UpToDate,
                                    current_version,
                                    latest_version: Some(rel.version),
                                    checked_at_ms: checked_at,
                                    ..Default::default()
                                });
                            }
                        }
                        return;
                    }
                    Err(e) => {
                        warn!("parse release manifest failed from {}: {}", url_candidate, e);
                        last_err = Some(e);
                    }
                }
            }
            Ok(Err(e)) => {
                warn!("update check request failed from {}: {}", url_candidate, e);
                last_err = Some(format!("网络请求失败：{}", e));
            }
            Err(e) => {
                last_err = Some(format!("任务异常：{}", e));
            }
        }
    }

    if !silent {
        let checked_at = Some(now_ms());
        if let Some(err) = last_err {
            state.set_update_status(UpdateStatusDto {
                status: UpdateStateKind::Error,
                current_version,
                error: Some(err),
                checked_at_ms: checked_at,
                ..Default::default()
            });
        } else if saw_not_found {
            state.set_update_status(UpdateStatusDto {
                status: UpdateStateKind::UpToDate,
                current_version,
                checked_at_ms: checked_at,
                ..Default::default()
            });
        }
    }
}

fn build_apply_update_script(
    pid: u32,
    downloaded_path: &Path,
    current_exe: &Path,
    is_installer: bool,
) -> String {
    let dl = downloaded_path.display().to_string();
    let cur = current_exe.display().to_string();
    let cur_lower = cur.to_ascii_lowercase();
    let exe_name = current_exe
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("hanbao-desktop.exe");
    let parent_name = current_exe
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Hanbao Desktop");
    let in_standard_dir = cur_lower.contains("\\appdata\\local\\")
        || cur_lower.contains("\\program files\\")
        || cur_lower.contains("\\hanbao desktop\\");

    let mut lines = vec![
        "@echo off".to_string(),
        "setlocal enableextensions".to_string(),
        "set /a tries=0".to_string(),
        ":wait_loop".to_string(),
        format!(
            "tasklist /FI \"PID eq {pid}\" 2>NUL | find /I \" {pid} \" >NUL"
        ),
        "if errorlevel 1 goto apply_step".to_string(),
        "set /a tries+=1".to_string(),
        "if %tries% GEQ 40 goto apply_step".to_string(),
        "ping -n 1 -w 500 127.0.0.1 >NUL".to_string(),
        "goto wait_loop".to_string(),
        ":apply_step".to_string(),
        "ping -n 1 -w 300 127.0.0.1 >NUL".to_string(),
    ];

    if is_installer {
        lines.push(format!("start \"\" /wait \"{dl}\" /S"));
        if !in_standard_dir {
            lines.push(format!("if exist \"{cur}\" del /f /q \"{cur}\""));
        }
        lines.push(format!(
            "if exist \"%LOCALAPPDATA%\\{parent_name}\\{exe_name}\" (start \"\" \"%LOCALAPPDATA%\\{parent_name}\\{exe_name}\") else if exist \"%LOCALAPPDATA%\\Hanbao Pro\\{exe_name}\" (start \"\" \"%LOCALAPPDATA%\\Hanbao Pro\\{exe_name}\") else if exist \"%LOCALAPPDATA%\\Hanbao Desktop\\{exe_name}\" (start \"\" \"%LOCALAPPDATA%\\Hanbao Desktop\\{exe_name}\") else if exist \"%ProgramFiles%\\{parent_name}\\{exe_name}\" (start \"\" \"%ProgramFiles%\\{parent_name}\\{exe_name}\") else if exist \"{cur}\" (start \"\" \"{cur}\")"
        ));
        lines.push(format!("if exist \"{dl}\" del /f /q \"{dl}\""));
    } else {
        let old = format!("{cur}.old");
        lines.push(format!("if exist \"{old}\" del /f /q \"{old}\""));
        lines.push(format!("move /y \"{cur}\" \"{old}\" >NUL 2>&1"));
        lines.push(format!("move /y \"{dl}\" \"{cur}\" >NUL 2>&1"));
        lines.push("if errorlevel 1 (".to_string());
        lines.push(format!("  if exist \"{old}\" move /y \"{old}\" \"{cur}\" >NUL 2>&1"));
        lines.push(") else (".to_string());
        lines.push(format!("  if exist \"{old}\" del /f /q \"{old}\""));
        lines.push(")".to_string());
        lines.push(format!("if exist \"{cur}\" start \"\" \"{cur}\""));
    }

    lines.push("del /f /q \"%~f0\"".to_string());
    lines.join("\r\n")
}

pub async fn download_and_install_update(app: AppHandle, state: Arc<AppState>) {
    let snapshot = match state.update_status.lock() {
        Ok(guard) => guard.clone(),
        Err(_) => return,
    };
    if snapshot.status != UpdateStateKind::Available {
        return;
    }
    let Some(download_url) = snapshot.download_url.clone() else {
        return;
    };
    let asset_name = snapshot
        .asset_name
        .clone()
        .unwrap_or_else(|| "hanbao-desktop-update.exe".to_string());
    let safe_name = sanitize_asset_filename(&asset_name);

    let update_dir = std::env::temp_dir().join("hanbao-update");
    if let Err(e) = std::fs::create_dir_all(&update_dir) {
        state.set_update_status(UpdateStatusDto {
            status: UpdateStateKind::Error,
            error: Some(format!("创建临时目录失败：{}", e)),
            ..snapshot
        });
        return;
    }
    let dest_path: PathBuf = update_dir.join(&safe_name);

    let downloading_dto = UpdateStatusDto {
        status: UpdateStateKind::Downloading,
        downloaded_bytes: 0,
        total_bytes: snapshot.asset_size.unwrap_or(0),
        error: None,
        ..snapshot.clone()
    };
    state.set_update_status(downloading_dto.clone());

    if !download_url.starts_with("https://") {
        state.set_update_status(UpdateStatusDto {
            status: UpdateStateKind::Error,
            error: Some("拒绝不安全的更新下载地址（仅支持 HTTPS）".to_string()),
            ..snapshot
        });
        return;
    }

    let mut candidate_urls = vec![download_url.clone()];
    for fb in get_fallback_download_urls() {
        if fb.starts_with("https://") && !candidate_urls.iter().any(|u| u == &fb) {
            candidate_urls.push(fb);
        }
    }

    let mut dl_res: Result<Result<u64, String>, _> = Ok(Err("无可用下载地址".to_string()));
    for (idx, url_candidate) in candidate_urls.iter().enumerate() {
        let state_dl = state.clone();
        let dest_clone = dest_path.clone();
        let url_clone = url_candidate.clone();
        let dto_base = downloading_dto.clone();
        if idx > 0 {
            let mut retry_dto = dto_base.clone();
            retry_dto.downloaded_bytes = 0;
            state.set_update_status(retry_dto);
            let _ = std::fs::remove_file(&dest_path);
            info!("retrying update download via fallback URL: {}", url_candidate);
        }
        let attempt = tauri::async_runtime::spawn_blocking(move || {
            download_file(&url_clone, &dest_clone, 60_000, |downloaded, total| {
                let mut next = dto_base.clone();
                next.downloaded_bytes = downloaded;
                if total > 0 {
                    next.total_bytes = total;
                }
                state_dl.set_update_status(next);
            })
        })
        .await;
        match attempt {
            Ok(Ok(bytes)) => {
                dl_res = Ok(Ok(bytes));
                break;
            }
            other => {
                dl_res = other;
            }
        }
    }

    match dl_res {
        Ok(Ok(bytes)) => {
            let (expected_sha, sha_required) = get_expected_sha256();
            if let Some(ref exp) = expected_sha {
                match compute_file_sha256_hex(&dest_path) {
                    Ok(actual) if actual == *exp => {}
                    Ok(actual) => {
                        let _ = std::fs::remove_file(&dest_path);
                        warn!(expected = %exp, actual = %actual, "update installer sha256 mismatch");
                        state.set_update_status(UpdateStatusDto {
                            status: UpdateStateKind::Error,
                            downloaded_bytes: 0,
                            error: Some("安装包校验失败（SHA-256 不匹配），已取消安装".to_string()),
                            ..snapshot
                        });
                        return;
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&dest_path);
                        state.set_update_status(UpdateStatusDto {
                            status: UpdateStateKind::Error,
                            downloaded_bytes: 0,
                            error: Some(format!("安装包校验失败：{}", e)),
                            ..snapshot
                        });
                        return;
                    }
                }
            } else if sha_required {
                let _ = std::fs::remove_file(&dest_path);
                state.set_update_status(UpdateStatusDto {
                    status: UpdateStateKind::Error,
                    downloaded_bytes: 0,
                    error: Some("更新清单缺少 SHA-256 校验值，已取消安装".to_string()),
                    ..snapshot
                });
                return;
            }
            let installing_dto = UpdateStatusDto {
                status: UpdateStateKind::Installing,
                downloaded_bytes: bytes,
                total_bytes: snapshot.asset_size.unwrap_or(bytes),
                error: None,
                ..snapshot.clone()
            };
            state.set_update_status(installing_dto);

            let Ok(current_exe) = std::env::current_exe() else {
                state.set_update_status(UpdateStatusDto {
                    status: UpdateStateKind::Error,
                    error: Some("无法定位当前程序路径".to_string()),
                    ..snapshot
                });
                return;
            };

            let lower = safe_name.to_ascii_lowercase();
            let is_installer = lower.contains("setup") || lower.contains("installer");
            let script_body = build_apply_update_script(
                std::process::id(),
                &dest_path,
                &current_exe,
                is_installer,
            );
            let script_path = update_dir.join("apply-update.cmd");
            if let Err(e) = std::fs::write(&script_path, script_body) {
                state.set_update_status(UpdateStatusDto {
                    status: UpdateStateKind::Error,
                    error: Some(format!("写入更新脚本失败：{}", e)),
                    ..snapshot
                });
                return;
            }

            let spawn_res = Command::new("cmd.exe")
                .args(["/C", &script_path.display().to_string()])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
            if let Err(e) = spawn_res {
                state.set_update_status(UpdateStatusDto {
                    status: UpdateStateKind::Error,
                    error: Some(format!("启动更新程序失败：{}", e)),
                    ..snapshot
                });
                return;
            }

            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            app.exit(0);
        }
        Ok(Err(e)) => {
            let _ = std::fs::remove_file(&dest_path);
            state.set_update_status(UpdateStatusDto {
                status: UpdateStateKind::Available,
                downloaded_bytes: 0,
                error: Some(format!("下载更新包失败：{}", e)),
                ..snapshot
            });
        }
        Err(e) => {
            let _ = std::fs::remove_file(&dest_path);
            state.set_update_status(UpdateStatusDto {
                status: UpdateStateKind::Available,
                downloaded_bytes: 0,
                error: Some(format!("下载任务异常：{}", e)),
                ..snapshot
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_compare_works() {
        assert_eq!(parse_semver("v1.0.0"), Some((1, 0, 0)));
        assert_eq!(parse_semver("1.2.3-beta.1"), Some((1, 2, 3)));
        assert!(is_newer_version("1.0.0", "v1.0.1"));
        assert!(is_newer_version("1.0.0", "1.1.0"));
        assert!(is_newer_version("1.0.9", "2.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("1.2.0", "1.1.9"));
    }

    #[test]
    fn github_release_prefers_setup_exe() {
        let json = r#"{
            "tag_name": "v1.1.0",
            "body": "新功能与修复",
            "assets": [
                {
                    "name": "hanbao-desktop-portable.exe",
                    "browser_download_url": "https://example.com/portable.exe",
                    "size": 1000
                },
                {
                    "name": "Hanbao Desktop_1.1.0_x64-setup.exe",
                    "browser_download_url": "https://example.com/setup.exe",
                    "size": 2000
                }
            ]
        }"#;
        let parsed = parse_release_manifest(json).expect("parse github release");
        assert_eq!(parsed.version, "1.1.0");
        assert_eq!(parsed.asset_name, "Hanbao Desktop_1.1.0_x64-setup.exe");
        assert_eq!(parsed.download_url, "https://example.com/setup.exe");
        assert_eq!(parsed.asset_size, Some(2000));
        assert_eq!(parsed.notes.as_deref(), Some("新功能与修复"));
    }

    #[test]
    fn custom_manifest_parses() {
        let json = r#"{
            "version": "1.0.2",
            "notes": "Bug fixes",
            "url": "https://cdn.example.com/Hanbao_1.0.2_setup.exe",
            "size": 4567
        }"#;
        let parsed = parse_release_manifest(json).expect("parse custom manifest");
        assert_eq!(parsed.version, "1.0.2");
        assert_eq!(parsed.asset_name, "Hanbao_1.0.2_setup.exe");
        assert_eq!(parsed.asset_size, Some(4567));
    }

    #[test]
    fn distribution_meta_defaults_to_community() {
        let meta = crate::extension::DistributionMeta::default();
        assert_eq!(
            meta.autostart_app_name,
            hanbao_platform::autostart::AUTOSTART_APP_NAME
        );
        assert_eq!(
            meta.legacy_autostart_names,
            &[hanbao_platform::autostart::AUTOSTART_PRO_APP_NAME]
        );
        assert_eq!(meta.default_update_feed_url, Some(DEFAULT_GITHUB_RELEASES_URL));
    }

    #[test]
    fn apply_update_script_derives_exe_and_parent_name() {
        let script = build_apply_update_script(
            4242,
            Path::new(r"C:\Temp\Custom_1.2.0_setup.exe"),
            Path::new(r"C:\Users\Alice\AppData\Local\Custom App\custom-app.exe"),
            true,
        );
        assert!(script.contains(r#"%LOCALAPPDATA%\Custom App\custom-app.exe"#));
        assert!(script.contains(r#"%ProgramFiles%\Custom App\custom-app.exe"#));
        assert!(!script.contains("del /f /q \"C:\\Users\\Alice\\AppData\\Local\\Custom App\\custom-app.exe\""));
    }

    #[test]
    fn parse_feed_urls_splits_comma_list() {
        let urls = parse_feed_urls(
            " https://direct.example.com/latest , https://fallback.example.com/latest , , https://direct.example.com/latest ",
        );
        assert_eq!(
            urls,
            vec![
                "https://direct.example.com/latest",
                "https://fallback.example.com/latest",
            ]
        );
    }

    #[test]
    fn custom_manifest_parses_fallback_urls() {
        let json = r#"{
            "version": "1.1.3",
            "notes": "Direct + Tunnel",
            "url": "https://direct.example.com/releases/Hanbao-1.1.3-x64-setup.exe",
            "fallback_urls": [
                "https://fallback.example.com/releases/Hanbao-1.1.3-x64-setup.exe",
                "https://direct.example.com/releases/Hanbao-1.1.3-x64-setup.exe"
            ],
            "size": 12345
        }"#;
        let parsed = parse_release_manifest(json).expect("parse custom manifest with fallback");
        assert_eq!(
            parsed.fallback_urls,
            vec!["https://fallback.example.com/releases/Hanbao-1.1.3-x64-setup.exe"]
        );
    }
}
