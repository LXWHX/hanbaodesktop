pub mod sqlite;

use hanbao_core::{AppConfig, AppRuntimeState};
use serde::{de::DeserializeOwned, Serialize};
pub use sqlite::{
    read_chromium_cookies, BatteryHistoryPoint, ChromiumCookieRow, ClipboardRecord, FocusSummary,
    HistoryDb, LyricsCacheRecord, ShelfRecord, SqliteError,
};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use thiserror::Error;
use tracing::{info, warn};

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("failed to resolve application data directory")]
    AppDataMissing,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Manages atomic JSON persistence in `%APPDATA%\hanbao\` (or a custom directory in tests).
#[derive(Debug, Clone)]
pub struct Storage {
    dir: PathBuf,
}

impl Storage {
    pub fn default_appdata() -> Result<Self, StorageError> {
        let appdata = std::env::var_os("APPDATA").ok_or(StorageError::AppDataMissing)?;
        let dir = PathBuf::from(appdata).join("hanbao");
        Self::new(dir)
    }

    pub fn new(dir: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn config_path(&self) -> PathBuf {
        self.dir.join("config.json")
    }

    pub fn state_path(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    pub fn history_db_path(&self) -> PathBuf {
        self.dir.join("history.db")
    }

    pub fn clips_dir(&self) -> PathBuf {
        self.dir.join("clips")
    }

    pub fn weather_cache_path(&self) -> PathBuf {
        self.dir.join("weather_cache.json")
    }

    pub fn open_history_db(&self) -> Result<HistoryDb, SqliteError> {
        HistoryDb::open(self.history_db_path())
    }

    pub fn load_config(&self) -> AppConfig {
        let mut cfg: AppConfig = self.load_or_default(&self.config_path());
        cfg.sanitize();
        cfg
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<(), StorageError> {
        let mut sanitized = config.clone();
        sanitized.sanitize();
        self.write_atomic(&self.config_path(), &sanitized)
    }

    pub fn load_state(&self) -> AppRuntimeState {
        self.load_or_default(&self.state_path())
    }

    pub fn save_state(&self, state: &AppRuntimeState) -> Result<(), StorageError> {
        self.write_atomic(&self.state_path(), state)
    }

    fn load_or_default<T: DeserializeOwned + Default>(&self, path: &Path) -> T {
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<T>(&raw) {
                Ok(parsed) => parsed,
                Err(err) => {
                    warn!("corrupt JSON at {:?}, falling back to default: {}", path, err);
                    T::default()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                info!("no file at {:?}, using default", path);
                T::default()
            }
            Err(err) => {
                warn!("failed to read {:?}: {}, using default", path, err);
                T::default()
            }
        }
    }

    /// Write to a sibling temporary file, flush, then atomically rename over target.
    fn write_atomic<T: Serialize>(&self, target: &Path, value: &T) -> Result<(), StorageError> {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let file_name = target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("data.json");
        let pid = std::process::id();
        let tmp_path = target.with_file_name(format!(".{}.{}.tmp", file_name, pid));

        let bytes = serde_json::to_vec_pretty(value)?;
        {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }

        if let Err(err) = fs::rename(&tmp_path, target) {
            // On Windows fs::rename replaces existing files in modern std,
            // but fallback remove + rename if needed for older filesystems.
            if target.exists() {
                let _ = fs::remove_file(target);
                fs::rename(&tmp_path, target)?;
            } else {
                let _ = fs::remove_file(&tmp_path);
                return Err(err.into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hanbao_core::{ModuleConfig, CONFIG_SCHEMA_VERSION};

    fn temp_storage(name: &str) -> Storage {
        let dir = std::env::temp_dir().join(format!("hanbao_storage_test_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Storage::new(dir).expect("create temp storage")
    }

    #[test]
    fn atomic_roundtrip_and_sanitization() {
        let store = temp_storage("roundtrip");
        let mut cfg = store.load_config();
        assert_eq!(cfg.schema_version, CONFIG_SCHEMA_VERSION);
        assert!(!cfg.onboarding_completed);

        cfg.onboarding_completed = true;
        cfg.pet.palette = "butter".to_string();
        cfg.pet.x = 340.5;
        cfg.pet.y = 220.25;
        cfg.modules.insert(
            "sysinfo".to_string(),
            ModuleConfig {
                enabled: false,
                settings: serde_json::json!({ "interval_ms": 2000 }),
            },
        );
        store.save_config(&cfg).expect("save config");

        let reloaded = store.load_config();
        assert_eq!(reloaded, cfg);

        // No stray .tmp files remain.
        let entries: Vec<_> = fs::read_dir(store.dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert!(!entries.iter().any(|n| n.ends_with(".tmp")));

        let _ = fs::remove_dir_all(store.dir());
    }

    #[test]
    fn old_schema_and_corrupt_json_compat() {
        let store = temp_storage("compat");

        // Partial legacy JSON missing newer fields should still deserialize cleanly.
        let legacy = r#"{ "pet": { "palette": "unknown_color", "x": 10.0, "y": 20.0 } }"#;
        fs::write(store.config_path(), legacy).unwrap();
        let cfg = store.load_config();
        assert_eq!(cfg.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(cfg.pet.palette, "teal"); // sanitized fallback
        assert_eq!(cfg.pet.x, 10.0);

        // Corrupt JSON falls back gracefully without panicking.
        fs::write(store.config_path(), "{ invalid json").unwrap();
        let fallback = store.load_config();
        assert_eq!(fallback, AppConfig::default());

        let _ = fs::remove_dir_all(store.dir());
    }
}
