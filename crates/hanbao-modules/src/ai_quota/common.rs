use hanbao_core::{AiQuotaSnapshotDto, AiQuotaWindowDto};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct FetchError {
    pub message: String,
    pub cooldown_secs: u64,
    pub needs_reauth: bool,
}

impl FetchError {
    pub fn transient(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
            cooldown_secs: 60,
            needs_reauth: false,
        }
    }

    pub fn cooldown(msg: impl Into<String>, secs: u64) -> Self {
        Self {
            message: msg.into(),
            cooldown_secs: secs.clamp(15, 3600),
            needs_reauth: false,
        }
    }

    pub fn reauth(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
            cooldown_secs: 600,
            needs_reauth: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredAccount {
    pub id: String,
    pub provider: String,
    pub alias: String,
    pub source: String,
    #[serde(default)]
    pub slot: Option<String>,
    pub enabled: bool,
    pub pinned: bool,
}

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn parse_ts_flexible(val: &serde_json::Value) -> Option<i64> {
    if let Some(n) = val.as_i64() {
        return Some(if n > 10_000_000_000 { n / 1000 } else { n });
    }
    if let Some(f) = val.as_f64() {
        if f.is_finite() && f > 0.0 {
            let n = f.round() as i64;
            return Some(if n > 10_000_000_000 { n / 1000 } else { n });
        }
    }
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
            return Some(dt.timestamp());
        }
        if let Ok(n) = trimmed.parse::<i64>() {
            return Some(if n > 10_000_000_000 { n / 1000 } else { n });
        }
    }
    None
}

pub fn clamp_pct(v: f64) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    (v.clamp(0.0, 100.0)) as f32
}

pub fn make_window(
    label: impl Into<String>,
    seconds: Option<i64>,
    remaining: f32,
    reset: Option<i64>,
) -> AiQuotaWindowDto {
    AiQuotaWindowDto {
        label: label.into(),
        seconds,
        remaining: remaining.clamp(0.0, 100.0),
        reset: reset.filter(|&r| r > 0),
        amount: None,
    }
}

pub fn empty_snapshot(plan: impl Into<String>) -> AiQuotaSnapshotDto {
    AiQuotaSnapshotDto {
        plan: plan.into(),
        windows: Vec::new(),
        extra: Vec::new(),
        at: now_unix_secs(),
        stale: false,
        wallet: None,
        credits: None,
        relay: None,
        kiro_pools: Vec::new(),
        antigravity: None,
    }
}

pub fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {:?}: {}", parent, e))?;
    }
    let name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("data.json");
    let tmp = target.with_file_name(format!(".{}.{}.tmp", name, std::process::id()));
    {
        let mut file = fs::File::create(&tmp).map_err(|e| format!("create tmp: {e}"))?;
        file.write_all(bytes)
            .map_err(|e| format!("write tmp: {e}"))?;
        let _ = file.sync_all();
    }
    if fs::rename(&tmp, target).is_err() {
        if target.exists() {
            let _ = fs::remove_file(target);
            fs::rename(&tmp, target).map_err(|e| format!("rename: {e}"))?;
        } else {
            let _ = fs::remove_file(&tmp);
            return Err("atomic rename failed".to_string());
        }
    }
    Ok(())
}

pub fn service_group(provider: &str) -> usize {
    match provider {
        "codex" | "claude" | "kimi" | "grok_bot" | "gemini" | "doubao" => 0,
        "deepseek" => 1,
        "workbuddy" => 2,
        "opencode_go" => 3,
        "minimax" => 4,
        "glm" => 5,
        "new_api" | "relay_general" | "relay_custom" => 6,
        "one_api" => 7,
        "sub2api" => 8,
        "kiro" => 9,
        "antigravity" => 10,
        _ => 0,
    }
}
