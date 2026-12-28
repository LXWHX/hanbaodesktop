use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use thiserror::Error;
use windows::core::w;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
const SQLITE_OPEN_READWRITE: c_int = 0x0000_0002;
const SQLITE_OPEN_CREATE: c_int = 0x0000_0004;
const SQLITE_OPEN_FULLMUTEX: c_int = 0x0001_0000;
const SQLITE_NULL: c_int = 5;
const SQLITE_TRANSIENT: isize = -1;

#[derive(Debug, Error)]
pub enum SqliteError {
    #[error("failed to load winsqlite3.dll: {0}")]
    LoadFailed(String),
    #[error("sqlite error ({code}): {message}")]
    Sqlite { code: c_int, message: String },
    #[error("invalid path or string contains NUL byte")]
    InvalidString,
    #[error("mutex poisoned")]
    Poisoned,
}

type FnOpenV2 = unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type FnCloseV2 = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnExec = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_void, *mut c_void, *mut *mut c_char) -> c_int;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnPrepareV2 = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int;
type FnStep = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnFinalize = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnBindInt64 = unsafe extern "C" fn(*mut c_void, c_int, i64) -> c_int;
type FnBindDouble = unsafe extern "C" fn(*mut c_void, c_int, f64) -> c_int;
type FnBindText = unsafe extern "C" fn(*mut c_void, c_int, *const c_char, c_int, isize) -> c_int;
type FnBindNull = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnColumnInt64 = unsafe extern "C" fn(*mut c_void, c_int) -> i64;
type FnColumnDouble = unsafe extern "C" fn(*mut c_void, c_int) -> f64;
type FnColumnText = unsafe extern "C" fn(*mut c_void, c_int) -> *const u8;
type FnColumnBlob = unsafe extern "C" fn(*mut c_void, c_int) -> *const u8;
type FnColumnBytes = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnColumnType = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnErrmsg = unsafe extern "C" fn(*mut c_void) -> *const c_char;

struct SqliteApi {
    _module: isize,
    open_v2: FnOpenV2,
    close_v2: FnCloseV2,
    exec: FnExec,
    free: FnFree,
    prepare_v2: FnPrepareV2,
    step: FnStep,
    finalize: FnFinalize,
    bind_int64: FnBindInt64,
    bind_double: FnBindDouble,
    bind_text: FnBindText,
    bind_null: FnBindNull,
    column_int64: FnColumnInt64,
    column_double: FnColumnDouble,
    column_text: FnColumnText,
    column_blob: FnColumnBlob,
    column_bytes: FnColumnBytes,
    column_type: FnColumnType,
    errmsg: FnErrmsg,
}

unsafe impl Send for SqliteApi {}
unsafe impl Sync for SqliteApi {}

static SQLITE_API: OnceLock<Result<SqliteApi, String>> = OnceLock::new();

unsafe fn load_sym<T>(module: HMODULE, name: &[u8]) -> Result<T, String> {
    let c_name = CStr::from_bytes_with_nul(name).map_err(|e| e.to_string())?;
    let ptr = GetProcAddress(module, windows::core::PCSTR(c_name.as_ptr() as *const u8))
        .ok_or_else(|| format!("missing symbol {:?}", c_name))?;
    Ok(std::mem::transmute_copy(&ptr))
}

fn api() -> Result<&'static SqliteApi, SqliteError> {
    let res = SQLITE_API.get_or_init(|| unsafe {
        let module = LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            .map_err(|e| format!("LoadLibraryExW winsqlite3.dll: {e}"))?;
        Ok(SqliteApi {
            _module: module.0 as isize,
            open_v2: load_sym(module, b"sqlite3_open_v2\0")?,
            close_v2: load_sym(module, b"sqlite3_close_v2\0")?,
            exec: load_sym(module, b"sqlite3_exec\0")?,
            free: load_sym(module, b"sqlite3_free\0")?,
            prepare_v2: load_sym(module, b"sqlite3_prepare_v2\0")?,
            step: load_sym(module, b"sqlite3_step\0")?,
            finalize: load_sym(module, b"sqlite3_finalize\0")?,
            bind_int64: load_sym(module, b"sqlite3_bind_int64\0")?,
            bind_double: load_sym(module, b"sqlite3_bind_double\0")?,
            bind_text: load_sym(module, b"sqlite3_bind_text\0")?,
            bind_null: load_sym(module, b"sqlite3_bind_null\0")?,
            column_int64: load_sym(module, b"sqlite3_column_int64\0")?,
            column_double: load_sym(module, b"sqlite3_column_double\0")?,
            column_text: load_sym(module, b"sqlite3_column_text\0")?,
            column_blob: load_sym(module, b"sqlite3_column_blob\0")?,
            column_bytes: load_sym(module, b"sqlite3_column_bytes\0")?,
            column_type: load_sym(module, b"sqlite3_column_type\0")?,
            errmsg: load_sym(module, b"sqlite3_errmsg\0")?,
        })
    });
    match res {
        Ok(api) => Ok(api),
        Err(err) => Err(SqliteError::LoadFailed(err.clone())),
    }
}

struct SqliteConn {
    db: *mut c_void,
    api: &'static SqliteApi,
}

unsafe impl Send for SqliteConn {}

impl Drop for SqliteConn {
    fn drop(&mut self) {
        if !self.db.is_null() {
            unsafe {
                let _ = (self.api.close_v2)(self.db);
            }
            self.db = std::ptr::null_mut();
        }
    }
}

struct Stmt<'a> {
    raw: *mut c_void,
    conn: &'a SqliteConn,
}

impl<'a> Drop for Stmt<'a> {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                let _ = (self.conn.api.finalize)(self.raw);
            }
            self.raw = std::ptr::null_mut();
        }
    }
}

impl SqliteConn {
    fn open_with_flags(path: &Path, flags: c_int) -> Result<Self, SqliteError> {
        let api = api()?;
        let path_str = path.to_str().ok_or(SqliteError::InvalidString)?;
        let c_path = CString::new(path_str).map_err(|_| SqliteError::InvalidString)?;
        let mut db: *mut c_void = std::ptr::null_mut();
        let rc = unsafe { (api.open_v2)(c_path.as_ptr(), &mut db, flags, std::ptr::null()) };
        if rc != SQLITE_OK {
            let message = if !db.is_null() {
                let msg = unsafe { CStr::from_ptr((api.errmsg)(db)) }
                    .to_string_lossy()
                    .to_string();
                unsafe {
                    let _ = (api.close_v2)(db);
                }
                msg
            } else {
                "failed to open database".to_string()
            };
            return Err(SqliteError::Sqlite { code: rc, message });
        }
        Ok(Self { db, api })
    }

    fn open(path: &Path) -> Result<Self, SqliteError> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Self::open_with_flags(
            path,
            SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX,
        )
    }

    fn open_readonly(path: &Path) -> Result<Self, SqliteError> {
        Self::open_with_flags(path, SQLITE_OPEN_READONLY | SQLITE_OPEN_FULLMUTEX)
    }

    fn err(&self, code: c_int) -> SqliteError {
        let message = unsafe {
            let ptr = (self.api.errmsg)(self.db);
            if ptr.is_null() {
                "unknown sqlite error".to_string()
            } else {
                CStr::from_ptr(ptr).to_string_lossy().to_string()
            }
        };
        SqliteError::Sqlite { code, message }
    }

    fn exec_batch(&self, sql: &str) -> Result<(), SqliteError> {
        let c_sql = CString::new(sql).map_err(|_| SqliteError::InvalidString)?;
        let mut errmsg: *mut c_char = std::ptr::null_mut();
        let rc = unsafe {
            (self.api.exec)(
                self.db,
                c_sql.as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut errmsg,
            )
        };
        if rc != SQLITE_OK {
            let message = if !errmsg.is_null() {
                let msg = unsafe { CStr::from_ptr(errmsg) }.to_string_lossy().to_string();
                unsafe { (self.api.free)(errmsg as *mut c_void) };
                msg
            } else {
                "sqlite3_exec failed".to_string()
            };
            return Err(SqliteError::Sqlite { code: rc, message });
        }
        Ok(())
    }

    fn prepare<'a>(&'a self, sql: &str) -> Result<Stmt<'a>, SqliteError> {
        let c_sql = CString::new(sql).map_err(|_| SqliteError::InvalidString)?;
        let mut raw: *mut c_void = std::ptr::null_mut();
        let rc = unsafe {
            (self.api.prepare_v2)(self.db, c_sql.as_ptr(), -1, &mut raw, std::ptr::null_mut())
        };
        if rc != SQLITE_OK {
            return Err(self.err(rc));
        }
        Ok(Stmt { raw, conn: self })
    }
}

impl<'a> Stmt<'a> {
    fn bind_i64(&self, idx: c_int, val: i64) -> Result<(), SqliteError> {
        let rc = unsafe { (self.conn.api.bind_int64)(self.raw, idx, val) };
        if rc != SQLITE_OK {
            return Err(self.conn.err(rc));
        }
        Ok(())
    }

    fn bind_f64(&self, idx: c_int, val: f64) -> Result<(), SqliteError> {
        let rc = unsafe { (self.conn.api.bind_double)(self.raw, idx, val) };
        if rc != SQLITE_OK {
            return Err(self.conn.err(rc));
        }
        Ok(())
    }

    fn bind_opt_str(&self, idx: c_int, val: Option<&str>) -> Result<(), SqliteError> {
        let rc = match val {
            Some(s) => {
                let bytes = s.as_bytes();
                let ptr = if bytes.is_empty() {
                    b"\0".as_ptr() as *const c_char
                } else {
                    bytes.as_ptr() as *const c_char
                };
                unsafe {
                    (self.conn.api.bind_text)(
                        self.raw,
                        idx,
                        ptr,
                        bytes.len() as c_int,
                        SQLITE_TRANSIENT,
                    )
                }
            }
            None => unsafe { (self.conn.api.bind_null)(self.raw, idx) },
        };
        if rc != SQLITE_OK {
            return Err(self.conn.err(rc));
        }
        Ok(())
    }

    fn step(&self) -> Result<bool, SqliteError> {
        let rc = unsafe { (self.conn.api.step)(self.raw) };
        match rc {
            SQLITE_ROW => Ok(true),
            SQLITE_DONE => Ok(false),
            other => Err(self.conn.err(other)),
        }
    }

    fn col_i64(&self, col: c_int) -> i64 {
        unsafe { (self.conn.api.column_int64)(self.raw, col) }
    }

    fn col_f64(&self, col: c_int) -> f64 {
        unsafe { (self.conn.api.column_double)(self.raw, col) }
    }

    fn col_opt_str(&self, col: c_int) -> Option<String> {
        unsafe {
            if (self.conn.api.column_type)(self.raw, col) == SQLITE_NULL {
                return None;
            }
            let ptr = (self.conn.api.column_text)(self.raw, col);
            let len = (self.conn.api.column_bytes)(self.raw, col).max(0) as usize;
            if ptr.is_null() {
                return Some(String::new());
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            Some(String::from_utf8_lossy(slice).to_string())
        }
    }

    fn col_str(&self, col: c_int) -> String {
        self.col_opt_str(col).unwrap_or_default()
    }

    fn col_blob(&self, col: c_int) -> Vec<u8> {
        unsafe {
            if (self.conn.api.column_type)(self.raw, col) == SQLITE_NULL {
                return Vec::new();
            }
            let ptr = (self.conn.api.column_blob)(self.raw, col);
            let len = (self.conn.api.column_bytes)(self.raw, col).max(0) as usize;
            if ptr.is_null() || len == 0 {
                return Vec::new();
            }
            std::slice::from_raw_parts(ptr, len).to_vec()
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChromiumCookieRow {
    pub host_key: String,
    pub name: String,
    pub encrypted_value: Vec<u8>,
    pub value: String,
}

/// Read cookies and Chromium meta `version` from a read-only copy of a Chromium/Electron `Cookies` SQLite DB.
pub fn read_chromium_cookies(db_path: &Path) -> Result<(i64, Vec<ChromiumCookieRow>), SqliteError> {
    let conn = SqliteConn::open_readonly(db_path)?;
    let meta_version = match conn.prepare("SELECT value FROM meta WHERE key = 'version' LIMIT 1") {
        Ok(stmt) => {
            if stmt.step()? {
                stmt.col_str(0).trim().parse::<i64>().unwrap_or(0)
            } else {
                0
            }
        }
        Err(_) => 0,
    };

    let stmt = conn.prepare(
        "SELECT host_key, name, encrypted_value, value FROM cookies WHERE host_key LIKE '%doubao.com%'",
    )?;
    let mut rows = Vec::new();
    while stmt.step()? {
        rows.push(ChromiumCookieRow {
            host_key: stmt.col_str(0),
            name: stmt.col_str(1),
            encrypted_value: stmt.col_blob(2),
            value: stmt.col_str(3),
        });
    }
    Ok((meta_version, rows))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BatteryHistoryPoint {
    pub ts_ms: i64,
    pub percent: u8,
    pub charging: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClipboardRecord {
    pub id: i64,
    pub kind: String,
    pub text_content: Option<String>,
    pub image_path: Option<String>,
    pub preview: String,
    pub pinned: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ShelfRecord {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub added_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FocusSummary {
    pub completed_today: u32,
    pub focus_minutes_today: u32,
    pub total_completed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricsCacheRecord {
    pub track_key: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: f64,
    pub provider: String,
    pub provider_track_id: String,
    pub raw_lrc: String,
    pub trans_lrc: Option<String>,
    pub roma_lrc: Option<String>,
    pub trans_source: Option<String>,
    pub roma_source: Option<String>,
    pub offset_ms: i32,
    pub manual_pinned: bool,
    pub updated_at_ms: i64,
    pub last_accessed_ms: i64,
}

#[derive(Clone)]
pub struct HistoryDb {
    path: PathBuf,
    conn: Arc<Mutex<SqliteConn>>,
}

impl HistoryDb {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, SqliteError> {
        let path = path.into();
        let conn = SqliteConn::open(&path)?;
        conn.exec_batch(
            "
            PRAGMA journal_mode=WAL;
            PRAGMA synchronous=NORMAL;
            PRAGMA busy_timeout=3000;

            CREATE TABLE IF NOT EXISTS battery_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts_ms INTEGER NOT NULL,
                device_id TEXT NOT NULL,
                device_name TEXT NOT NULL,
                percent INTEGER NOT NULL,
                charging INTEGER NOT NULL,
                source TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_battery_device_ts
                ON battery_history(device_id, ts_ms DESC);

            CREATE TABLE IF NOT EXISTS clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                text_content TEXT,
                image_path TEXT,
                preview TEXT NOT NULL,
                content_hash TEXT NOT NULL UNIQUE,
                pinned INTEGER NOT NULL DEFAULT 0,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_clipboard_order
                ON clipboard_history(pinned DESC, updated_at_ms DESC);

            CREATE TABLE IF NOT EXISTS shelf_items (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL UNIQUE,
                name TEXT NOT NULL,
                is_dir INTEGER NOT NULL,
                size_bytes INTEGER NOT NULL,
                added_at_ms INTEGER NOT NULL,
                sort_order INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_shelf_added
                ON shelf_items(added_at_ms DESC);

            CREATE TABLE IF NOT EXISTS focus_sessions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                mode TEXT NOT NULL,
                planned_secs INTEGER NOT NULL,
                elapsed_secs INTEGER NOT NULL,
                completed INTEGER NOT NULL,
                started_at_ms INTEGER NOT NULL,
                ended_at_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_focus_ended
                ON focus_sessions(ended_at_ms DESC);

            CREATE TABLE IF NOT EXISTS lyrics_cache (
                track_key TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                duration_secs REAL NOT NULL DEFAULT 0,
                provider TEXT NOT NULL,
                provider_track_id TEXT NOT NULL DEFAULT '',
                raw_lrc TEXT NOT NULL,
                trans_lrc TEXT,
                roma_lrc TEXT,
                trans_source TEXT,
                roma_source TEXT,
                offset_ms INTEGER NOT NULL DEFAULT 0,
                manual_pinned INTEGER NOT NULL DEFAULT 0,
                updated_at_ms INTEGER NOT NULL,
                last_accessed_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_lyrics_last_accessed
                ON lyrics_cache(last_accessed_ms DESC);
            ",
        )?;
        // Safe migration for existing databases created before sort_order existed.
        let _ = conn.exec_batch(
            "ALTER TABLE shelf_items ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;",
        );
        Ok(Self {
            path,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn record_battery_sample(
        &self,
        ts_ms: i64,
        device_id: &str,
        device_name: &str,
        percent: u8,
        charging: bool,
        source: &str,
    ) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        // Skip duplicate consecutive readings with identical level & charging state within 5 minutes
        {
            let check = conn.prepare(
                "SELECT ts_ms, percent, charging FROM battery_history WHERE device_id = ?1 ORDER BY ts_ms DESC LIMIT 1",
            )?;
            check.bind_opt_str(1, Some(device_id))?;
            if check.step()? {
                let prev_ts = check.col_i64(0);
                let prev_pct = check.col_i64(1) as u8;
                let prev_chg = check.col_i64(2) != 0;
                if prev_pct == percent && prev_chg == charging && (ts_ms - prev_ts).abs() < 300_000 {
                    return Ok(());
                }
            }
        }

        let stmt = conn.prepare(
            "INSERT INTO battery_history (ts_ms, device_id, device_name, percent, charging, source) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        stmt.bind_i64(1, ts_ms)?;
        stmt.bind_opt_str(2, Some(device_id))?;
        stmt.bind_opt_str(3, Some(device_name))?;
        stmt.bind_i64(4, percent as i64)?;
        stmt.bind_i64(5, if charging { 1 } else { 0 })?;
        stmt.bind_opt_str(6, Some(source))?;
        stmt.step()?;

        // Keep last 7 days per device (or prune old samples > 14 days)
        let cutoff = ts_ms - 14 * 24 * 3600 * 1000;
        let prune = conn.prepare("DELETE FROM battery_history WHERE ts_ms < ?1")?;
        prune.bind_i64(1, cutoff)?;
        prune.step()?;
        Ok(())
    }

    pub fn query_battery_history(
        &self,
        device_id: &str,
        limit: usize,
    ) -> Result<Vec<BatteryHistoryPoint>, SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare(
            "SELECT ts_ms, percent, charging FROM battery_history WHERE device_id = ?1 ORDER BY ts_ms DESC LIMIT ?2",
        )?;
        stmt.bind_opt_str(1, Some(device_id))?;
        stmt.bind_i64(2, limit.clamp(1, 500) as i64)?;
        let mut pts = Vec::new();
        while stmt.step()? {
            pts.push(BatteryHistoryPoint {
                ts_ms: stmt.col_i64(0),
                percent: stmt.col_i64(1).clamp(0, 100) as u8,
                charging: stmt.col_i64(2) != 0,
            });
        }
        pts.reverse();
        Ok(pts)
    }

    /// Estimate remaining discharging minutes from recent monotonic discharging samples.
    pub fn estimate_remaining_minutes(points: &[BatteryHistoryPoint], current_pct: u8, charging: bool) -> Option<u32> {
        if charging || current_pct == 0 || points.len() < 2 {
            return None;
        }
        // Walk backwards while not charging to find the longest recent discharge stretch.
        let mut start_idx = points.len() - 1;
        while start_idx > 0 && !points[start_idx - 1].charging && points[start_idx - 1].percent >= points[start_idx].percent {
            start_idx -= 1;
        }
        let first = &points[start_idx];
        let last = points.last()?;
        let dt_ms = last.ts_ms - first.ts_ms;
        let drop_pct = first.percent as i32 - last.percent as i32;
        if dt_ms < 60_000 || drop_pct <= 0 {
            return None;
        }
        let mins_elapsed = (dt_ms as f64) / 60_000.0;
        let mins_per_pct = mins_elapsed / (drop_pct as f64);
        let est = (current_pct as f64) * mins_per_pct;
        if est.is_finite() && est > 0.0 && est < 20_000.0 {
            Some(est.round() as u32)
        } else {
            None
        }
    }

    pub fn upsert_clipboard_item(
        &self,
        kind: &str,
        text_content: Option<&str>,
        image_path: Option<&str>,
        preview: &str,
        content_hash: &str,
        now_ms: i64,
        max_unpinned: usize,
    ) -> Result<i64, SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let existing_id = {
            let sel = conn.prepare("SELECT id FROM clipboard_history WHERE content_hash = ?1 LIMIT 1")?;
            sel.bind_opt_str(1, Some(content_hash))?;
            if sel.step()? {
                Some(sel.col_i64(0))
            } else {
                None
            }
        };

        let row_id = if let Some(id) = existing_id {
            let upd = conn.prepare(
                "UPDATE clipboard_history SET updated_at_ms = ?1, preview = ?2 WHERE id = ?3",
            )?;
            upd.bind_i64(1, now_ms)?;
            upd.bind_opt_str(2, Some(preview))?;
            upd.bind_i64(3, id)?;
            upd.step()?;
            id
        } else {
            let ins = conn.prepare(
                "INSERT INTO clipboard_history (kind, text_content, image_path, preview, content_hash, pinned, created_at_ms, updated_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?6)",
            )?;
            ins.bind_opt_str(1, Some(kind))?;
            ins.bind_opt_str(2, text_content)?;
            ins.bind_opt_str(3, image_path)?;
            ins.bind_opt_str(4, Some(preview))?;
            ins.bind_opt_str(5, Some(content_hash))?;
            ins.bind_i64(6, now_ms)?;
            ins.step()?;

            let last = conn.prepare("SELECT last_insert_rowid()")?;
            if last.step()? {
                last.col_i64(0)
            } else {
                0
            }
        };

        // Prune excess unpinned entries beyond max_unpinned and clean orphaned images
        let excess_stmt = conn.prepare(
            "SELECT id, image_path FROM clipboard_history WHERE pinned = 0 ORDER BY updated_at_ms DESC LIMIT -1 OFFSET ?1",
        )?;
        excess_stmt.bind_i64(1, max_unpinned as i64)?;
        let mut to_remove = Vec::new();
        while excess_stmt.step()? {
            to_remove.push((excess_stmt.col_i64(0), excess_stmt.col_opt_str(1)));
        }
        drop(excess_stmt);

        for (old_id, img_opt) in to_remove {
            let del = conn.prepare("DELETE FROM clipboard_history WHERE id = ?1")?;
            del.bind_i64(1, old_id)?;
            del.step()?;
            if let Some(img) = img_opt {
                let _ = std::fs::remove_file(img);
            }
        }

        Ok(row_id)
    }

    pub fn list_clipboard_items(&self, query: &str, limit: usize) -> Result<Vec<ClipboardRecord>, SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let q = query.trim();
        let mut items = Vec::new();
        if q.is_empty() {
            let stmt = conn.prepare(
                "SELECT id, kind, text_content, image_path, preview, pinned, created_at_ms, updated_at_ms FROM clipboard_history ORDER BY pinned DESC, updated_at_ms DESC LIMIT ?1",
            )?;
            stmt.bind_i64(1, limit.clamp(1, 200) as i64)?;
            while stmt.step()? {
                items.push(Self::row_to_clip(&stmt));
            }
        } else {
            let pattern = format!("%{}%", q);
            let stmt = conn.prepare(
                "SELECT id, kind, text_content, image_path, preview, pinned, created_at_ms, updated_at_ms FROM clipboard_history WHERE preview LIKE ?1 OR COALESCE(text_content, '') LIKE ?1 ORDER BY pinned DESC, updated_at_ms DESC LIMIT ?2",
            )?;
            stmt.bind_opt_str(1, Some(&pattern))?;
            stmt.bind_i64(2, limit.clamp(1, 200) as i64)?;
            while stmt.step()? {
                items.push(Self::row_to_clip(&stmt));
            }
        }
        Ok(items)
    }

    pub fn get_clipboard_item(&self, id: i64) -> Result<Option<ClipboardRecord>, SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare(
            "SELECT id, kind, text_content, image_path, preview, pinned, created_at_ms, updated_at_ms FROM clipboard_history WHERE id = ?1 LIMIT 1",
        )?;
        stmt.bind_i64(1, id)?;
        if stmt.step()? {
            Ok(Some(Self::row_to_clip(&stmt)))
        } else {
            Ok(None)
        }
    }

    fn row_to_clip(stmt: &Stmt<'_>) -> ClipboardRecord {
        ClipboardRecord {
            id: stmt.col_i64(0),
            kind: stmt.col_str(1),
            text_content: stmt.col_opt_str(2),
            image_path: stmt.col_opt_str(3),
            preview: stmt.col_str(4),
            pinned: stmt.col_i64(5) != 0,
            created_at_ms: stmt.col_i64(6),
            updated_at_ms: stmt.col_i64(7),
        }
    }

    pub fn toggle_clipboard_pin(&self, id: i64) -> Result<bool, SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let cur = {
            let sel = conn.prepare("SELECT pinned FROM clipboard_history WHERE id = ?1 LIMIT 1")?;
            sel.bind_i64(1, id)?;
            if sel.step()? {
                sel.col_i64(0) != 0
            } else {
                return Ok(false);
            }
        };
        let next = !cur;
        let upd = conn.prepare("UPDATE clipboard_history SET pinned = ?1 WHERE id = ?2")?;
        upd.bind_i64(1, if next { 1 } else { 0 })?;
        upd.bind_i64(2, id)?;
        upd.step()?;
        Ok(next)
    }

    pub fn delete_clipboard_item(&self, id: i64) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let img = {
            let sel = conn.prepare("SELECT image_path FROM clipboard_history WHERE id = ?1 LIMIT 1")?;
            sel.bind_i64(1, id)?;
            if sel.step()? {
                sel.col_opt_str(0)
            } else {
                None
            }
        };
        let del = conn.prepare("DELETE FROM clipboard_history WHERE id = ?1")?;
        del.bind_i64(1, id)?;
        del.step()?;
        if let Some(p) = img {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }

    pub fn clear_unpinned_clipboard(&self) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let mut imgs = Vec::new();
        {
            let sel = conn.prepare("SELECT image_path FROM clipboard_history WHERE pinned = 0 AND image_path IS NOT NULL")?;
            while sel.step()? {
                if let Some(p) = sel.col_opt_str(0) {
                    imgs.push(p);
                }
            }
        }
        conn.exec_batch("DELETE FROM clipboard_history WHERE pinned = 0")?;
        for p in imgs {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }

    pub fn upsert_shelf_item(
        &self,
        path: &str,
        name: &str,
        is_dir: bool,
        size_bytes: u64,
        added_at_ms: i64,
    ) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare(
            "INSERT INTO shelf_items (path, name, is_dir, size_bytes, added_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(path) DO UPDATE SET name = excluded.name, is_dir = excluded.is_dir, size_bytes = excluded.size_bytes, added_at_ms = excluded.added_at_ms",
        )?;
        stmt.bind_opt_str(1, Some(path))?;
        stmt.bind_opt_str(2, Some(name))?;
        stmt.bind_i64(3, if is_dir { 1 } else { 0 })?;
        stmt.bind_i64(4, size_bytes as i64)?;
        stmt.bind_i64(5, added_at_ms)?;
        stmt.step()?;
        Ok(())
    }

    pub fn list_shelf_items(&self, limit: usize) -> Result<Vec<ShelfRecord>, SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare(
            "SELECT id, path, name, is_dir, size_bytes, added_at_ms FROM shelf_items ORDER BY sort_order ASC, added_at_ms DESC LIMIT ?1",
        )?;
        stmt.bind_i64(1, limit.clamp(1, 200) as i64)?;
        let mut items = Vec::new();
        while stmt.step()? {
            items.push(ShelfRecord {
                id: stmt.col_i64(0),
                path: stmt.col_str(1),
                name: stmt.col_str(2),
                is_dir: stmt.col_i64(3) != 0,
                size_bytes: stmt.col_i64(4).max(0) as u64,
                added_at_ms: stmt.col_i64(5),
            });
        }
        Ok(items)
    }

    pub fn reorder_shelf_items(&self, ordered_ids: &[i64]) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        conn.exec_batch("BEGIN IMMEDIATE TRANSACTION;")?;
        let res = (|| -> Result<(), SqliteError> {
            for (idx, id) in ordered_ids.iter().enumerate() {
                let stmt = conn.prepare("UPDATE shelf_items SET sort_order = ?1 WHERE id = ?2")?;
                stmt.bind_i64(1, (idx + 1) as i64)?;
                stmt.bind_i64(2, *id)?;
                stmt.step()?;
            }
            Ok(())
        })();
        match res {
            Ok(()) => {
                let _ = conn.exec_batch("COMMIT;");
                Ok(())
            }
            Err(e) => {
                let _ = conn.exec_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    pub fn remove_shelf_item(&self, id: i64) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare("DELETE FROM shelf_items WHERE id = ?1")?;
        stmt.bind_i64(1, id)?;
        stmt.step()?;
        Ok(())
    }

    pub fn clear_shelf_items(&self) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare("DELETE FROM shelf_items")?;
        stmt.step()?;
        Ok(())
    }

    pub fn record_focus_session(
        &self,
        mode: &str,
        planned_secs: u32,
        elapsed_secs: u32,
        completed: bool,
        started_at_ms: i64,
        ended_at_ms: i64,
    ) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare(
            "INSERT INTO focus_sessions (mode, planned_secs, elapsed_secs, completed, started_at_ms, ended_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        stmt.bind_opt_str(1, Some(mode))?;
        stmt.bind_i64(2, planned_secs as i64)?;
        stmt.bind_i64(3, elapsed_secs as i64)?;
        stmt.bind_i64(4, if completed { 1 } else { 0 })?;
        stmt.bind_i64(5, started_at_ms)?;
        stmt.bind_i64(6, ended_at_ms)?;
        stmt.step()?;
        Ok(())
    }

    pub fn get_focus_summary(&self, today_start_ms: i64) -> Result<FocusSummary, SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let today_stmt = conn.prepare(
            "SELECT COUNT(*), COALESCE(SUM(elapsed_secs), 0) FROM focus_sessions WHERE mode = 'focus' AND completed = 1 AND ended_at_ms >= ?1",
        )?;
        today_stmt.bind_i64(1, today_start_ms)?;
        let (completed_today, secs_today) = if today_stmt.step()? {
            (today_stmt.col_i64(0) as u32, today_stmt.col_i64(1).max(0) as u32)
        } else {
            (0, 0)
        };
        drop(today_stmt);

        let all_stmt = conn.prepare(
            "SELECT COUNT(*) FROM focus_sessions WHERE mode = 'focus' AND completed = 1",
        )?;
        let total_completed = if all_stmt.step()? {
            all_stmt.col_i64(0) as u32
        } else {
            0
        };

        Ok(FocusSummary {
            completed_today,
            focus_minutes_today: secs_today / 60,
            total_completed,
        })
    }

    pub fn get_lyrics_cache(
        &self,
        track_key: &str,
        now_ms: i64,
    ) -> Result<Option<LyricsCacheRecord>, SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare(
            "SELECT track_key, title, artist, duration_secs, provider, provider_track_id,
                    raw_lrc, trans_lrc, roma_lrc, trans_source, roma_source,
                    offset_ms, manual_pinned, updated_at_ms, last_accessed_ms
             FROM lyrics_cache WHERE track_key = ?1",
        )?;
        stmt.bind_opt_str(1, Some(track_key))?;
        if !stmt.step()? {
            return Ok(None);
        }
        let rec = LyricsCacheRecord {
            track_key: stmt.col_str(0),
            title: stmt.col_str(1),
            artist: stmt.col_str(2),
            duration_secs: stmt.col_f64(3),
            provider: stmt.col_str(4),
            provider_track_id: stmt.col_str(5),
            raw_lrc: stmt.col_str(6),
            trans_lrc: stmt.col_opt_str(7),
            roma_lrc: stmt.col_opt_str(8),
            trans_source: stmt.col_opt_str(9),
            roma_source: stmt.col_opt_str(10),
            offset_ms: stmt.col_i64(11) as i32,
            manual_pinned: stmt.col_i64(12) != 0,
            updated_at_ms: stmt.col_i64(13),
            last_accessed_ms: now_ms,
        };
        drop(stmt);
        let touch = conn.prepare(
            "UPDATE lyrics_cache SET last_accessed_ms = ?1 WHERE track_key = ?2",
        )?;
        touch.bind_i64(1, now_ms)?;
        touch.bind_opt_str(2, Some(track_key))?;
        let _ = touch.step()?;
        Ok(Some(rec))
    }

    pub fn upsert_lyrics_cache(&self, rec: &LyricsCacheRecord) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare(
            "INSERT INTO lyrics_cache (
                track_key, title, artist, duration_secs, provider, provider_track_id,
                raw_lrc, trans_lrc, roma_lrc, trans_source, roma_source,
                offset_ms, manual_pinned, updated_at_ms, last_accessed_ms
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
            ON CONFLICT(track_key) DO UPDATE SET
                title = excluded.title,
                artist = excluded.artist,
                duration_secs = excluded.duration_secs,
                provider = excluded.provider,
                provider_track_id = excluded.provider_track_id,
                raw_lrc = excluded.raw_lrc,
                trans_lrc = excluded.trans_lrc,
                roma_lrc = excluded.roma_lrc,
                trans_source = excluded.trans_source,
                roma_source = excluded.roma_source,
                offset_ms = excluded.offset_ms,
                manual_pinned = excluded.manual_pinned,
                updated_at_ms = excluded.updated_at_ms,
                last_accessed_ms = excluded.last_accessed_ms",
        )?;
        stmt.bind_opt_str(1, Some(&rec.track_key))?;
        stmt.bind_opt_str(2, Some(&rec.title))?;
        stmt.bind_opt_str(3, Some(&rec.artist))?;
        stmt.bind_f64(4, rec.duration_secs)?;
        stmt.bind_opt_str(5, Some(&rec.provider))?;
        stmt.bind_opt_str(6, Some(&rec.provider_track_id))?;
        stmt.bind_opt_str(7, Some(&rec.raw_lrc))?;
        stmt.bind_opt_str(8, rec.trans_lrc.as_deref())?;
        stmt.bind_opt_str(9, rec.roma_lrc.as_deref())?;
        stmt.bind_opt_str(10, rec.trans_source.as_deref())?;
        stmt.bind_opt_str(11, rec.roma_source.as_deref())?;
        stmt.bind_i64(12, rec.offset_ms as i64)?;
        stmt.bind_i64(13, if rec.manual_pinned { 1 } else { 0 })?;
        stmt.bind_i64(14, rec.updated_at_ms)?;
        stmt.bind_i64(15, rec.last_accessed_ms)?;
        stmt.step()?;
        Ok(())
    }

    pub fn update_lyrics_offset(
        &self,
        track_key: &str,
        offset_ms: i32,
        now_ms: i64,
    ) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare(
            "UPDATE lyrics_cache SET offset_ms = ?1, updated_at_ms = ?2, last_accessed_ms = ?2 WHERE track_key = ?3",
        )?;
        stmt.bind_i64(1, offset_ms as i64)?;
        stmt.bind_i64(2, now_ms)?;
        stmt.bind_opt_str(3, Some(track_key))?;
        stmt.step()?;
        Ok(())
    }

    pub fn delete_lyrics_cache(&self, track_key: &str) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare("DELETE FROM lyrics_cache WHERE track_key = ?1")?;
        stmt.bind_opt_str(1, Some(track_key))?;
        stmt.step()?;
        Ok(())
    }

    pub fn clear_lyrics_cache(&self) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        conn.exec_batch("DELETE FROM lyrics_cache;")?;
        Ok(())
    }

    pub fn prune_lyrics_cache(&self, max_unpinned: usize) -> Result<(), SqliteError> {
        let conn = self.conn.lock().map_err(|_| SqliteError::Poisoned)?;
        let stmt = conn.prepare(
            "DELETE FROM lyrics_cache
             WHERE manual_pinned = 0
               AND track_key NOT IN (
                   SELECT track_key FROM lyrics_cache
                   WHERE manual_pinned = 0
                   ORDER BY last_accessed_ms DESC
                   LIMIT ?1
               )",
        )?;
        stmt.bind_i64(1, max_unpinned as i64)?;
        stmt.step()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> (PathBuf, HistoryDb) {
        let dir = std::env::temp_dir().join(format!(
            "hanbao_sqlite_test_{}_{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("history.db");
        let db = HistoryDb::open(&db_path).expect("open winsqlite3 db");
        (dir, db)
    }

    #[test]
    fn battery_history_and_estimation() {
        let (dir, db) = temp_db("battery");
        let base = 1_700_000_000_000i64;
        db.record_battery_sample(base, "dev1", "AirPods Pro", 90, false, "ble").unwrap();
        db.record_battery_sample(base + 30 * 60_000, "dev1", "AirPods Pro", 80, false, "ble").unwrap();
        db.record_battery_sample(base + 60 * 60_000, "dev1", "AirPods Pro", 70, false, "ble").unwrap();

        let pts = db.query_battery_history("dev1", 20).unwrap();
        assert_eq!(pts.len(), 3);
        let est = HistoryDb::estimate_remaining_minutes(&pts, 70, false);
        // 20% drop over 60 min => 3 min/% => ~210 min remaining
        assert_eq!(est, Some(210));
        assert_eq!(HistoryDb::estimate_remaining_minutes(&pts, 70, true), None);

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clipboard_shelf_and_focus_roundtrip() {
        let (dir, db) = temp_db("clip_shelf_focus");
        let id1 = db
            .upsert_clipboard_item("text", Some("hello hanbao"), None, "hello hanbao", "h1", 1000, 30)
            .unwrap();
        let id2 = db
            .upsert_clipboard_item("text", Some("rust sqlite"), None, "rust sqlite", "h2", 2000, 30)
            .unwrap();
        assert!(db.toggle_clipboard_pin(id1).unwrap());

        let search = db.list_clipboard_items("sqlite", 10).unwrap();
        assert_eq!(search.len(), 1);
        assert_eq!(search[0].id, id2);

        db.clear_unpinned_clipboard().unwrap();
        let after_clear = db.list_clipboard_items("", 10).unwrap();
        assert_eq!(after_clear.len(), 1);
        assert_eq!(after_clear[0].id, id1);

        db.upsert_shelf_item("C:\\temp\\demo.txt", "demo.txt", false, 512, 3000)
            .unwrap();
        let shelf = db.list_shelf_items(10).unwrap();
        assert_eq!(shelf.len(), 1);
        assert_eq!(shelf[0].name, "demo.txt");

        db.upsert_shelf_item("C:\\temp\\b.txt", "b.txt", false, 128, 4000)
            .unwrap();
        db.upsert_shelf_item("C:\\temp\\c.txt", "c.txt", false, 256, 5000)
            .unwrap();
        let before = db.list_shelf_items(10).unwrap();
        assert_eq!(before.len(), 3);
        let target_order = vec![before[2].id, before[0].id, before[1].id];
        db.reorder_shelf_items(&target_order).unwrap();
        let after = db.list_shelf_items(10).unwrap();
        let after_ids: Vec<i64> = after.iter().map(|r| r.id).collect();
        assert_eq!(after_ids, target_order);

        db.record_focus_session("focus", 1500, 1500, true, 1000, 1_501_000)
            .unwrap();
        let summary = db.get_focus_summary(0).unwrap();
        assert_eq!(summary.completed_today, 1);
        assert_eq!(summary.focus_minutes_today, 25);

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lyrics_cache_crud_offset_and_prune() {
        let (dir, db) = temp_db("lyrics_cache");
        let rec1 = LyricsCacheRecord {
            track_key: "t1".to_string(),
            title: "Nobody Knows".to_string(),
            artist: "milet".to_string(),
            duration_secs: 215.4,
            provider: "netease".to_string(),
            provider_track_id: "123".to_string(),
            raw_lrc: "[00:01.00]hello".to_string(),
            trans_lrc: Some("[00:01.00]你好".to_string()),
            roma_lrc: Some("[00:01.00]haro".to_string()),
            trans_source: Some("provider".to_string()),
            roma_source: Some("provider".to_string()),
            offset_ms: 0,
            manual_pinned: false,
            updated_at_ms: 1000,
            last_accessed_ms: 1000,
        };
        let mut rec2 = rec1.clone();
        rec2.track_key = "t2".to_string();
        rec2.last_accessed_ms = 2000;
        let mut rec3 = rec1.clone();
        rec3.track_key = "t3".to_string();
        rec3.manual_pinned = true;
        rec3.last_accessed_ms = 500;

        db.upsert_lyrics_cache(&rec1).unwrap();
        db.upsert_lyrics_cache(&rec2).unwrap();
        db.upsert_lyrics_cache(&rec3).unwrap();

        db.update_lyrics_offset("t1", -500, 3000).unwrap();
        let got = db.get_lyrics_cache("t1", 3100).unwrap().unwrap();
        assert_eq!(got.offset_ms, -500);
        assert_eq!(got.trans_lrc.as_deref(), Some("[00:01.00]你好"));

        db.prune_lyrics_cache(1).unwrap();
        assert!(db.get_lyrics_cache("t1", 4000).unwrap().is_some()); // newest unpinned
        assert!(db.get_lyrics_cache("t2", 4000).unwrap().is_none()); // pruned
        assert!(db.get_lyrics_cache("t3", 4000).unwrap().is_some()); // pinned kept

        db.delete_lyrics_cache("t1").unwrap();
        assert!(db.get_lyrics_cache("t1", 4000).unwrap().is_none());

        db.clear_lyrics_cache().unwrap();
        assert!(db.get_lyrics_cache("t3", 4000).unwrap().is_none());

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
