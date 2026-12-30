pub mod enrich;
pub mod lrc_parser;
pub mod normalizer;
pub mod providers;
#[cfg(windows)]
pub mod smtc;

use crate::media_smtc::enrich::{translate_lrc_to_zh, TranslateConfig};
use crate::media_smtc::lrc_parser::merge_three_tracks;
use crate::media_smtc::normalizer::{build_track_key, is_ad_or_podcast};
use crate::media_smtc::providers::{
    fetch_best_lyrics, fetch_by_candidate, search_candidates, FetchedLyrics,
};
use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use hanbao_core::{
    LyricCandidateDto, LyricLineDto, MediaSmtcPayload, MediaTimelineMode, ModuleCategory,
    ModuleManifest,
};
use hanbao_storage::LyricsCacheRecord;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

const MAX_CACHE_ENTRIES: usize = 500;

fn lookup_lyrics_cache_with_tolerance(
    db: &hanbao_storage::HistoryDb,
    track_key: &str,
    title: &str,
    artist: &str,
    duration_secs: f64,
    now_ms: i64,
) -> Option<LyricsCacheRecord> {
    if let Some(exact) = db.get_lyrics_cache(track_key, now_ms).ok().flatten() {
        return Some(exact);
    }
    // Only reuse positive synced-lyric hits across slight duration jitter (±3s).
    // Empty/unsynced records or unknown durations/artists must stay exact.
    if !(3.0..=86400.0).contains(&duration_secs) || artist.trim().is_empty() {
        return None;
    }
    let mut tried = vec![track_key.to_string()];
    for delta in [1.0, -1.0, 2.0, -2.0, 3.0, -3.0] {
        let candidate_dur = duration_secs + delta;
        if candidate_dur <= 1.0 {
            continue;
        }
        let candidate_key = build_track_key(title, artist, candidate_dur);
        if tried.contains(&candidate_key) {
            continue;
        }
        tried.push(candidate_key.clone());
        if let Some(rec) = db.get_lyrics_cache(&candidate_key, now_ms).ok().flatten() {
            let has_synced = !rec.raw_lrc.trim().is_empty() && rec.raw_lrc.contains('[');
            if has_synced {
                return Some(rec);
            }
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct MediaSettings {
    pub session_policy: String,
    pub capsule_lyrics_mode: String, // "compact" | "wide" | "stacked"
    pub capsule_lyrics_enabled: bool,
    pub hide_lyrics_when_paused: bool,
    pub show_trans: bool,
    pub show_roma: bool,
    pub auto_translate: bool,
    pub translate: TranslateConfig,
    pub overlay_enabled: bool,
    pub overlay_locked: bool,
    pub overlay_font_size: u32,
    pub overlay_opacity: f32,
    pub overlay_max_lines: u8,
    pub overlay_bg_style: String,
    pub overlay_bg_color: String,
    pub overlay_bg_opacity: f32,
    pub overlay_font_family: String,
    pub overlay_text_color: String,
    pub overlay_sub_color: String,
    pub overlay_stroke_width: f32,
    pub overlay_stroke_color: String,
}

impl Default for MediaSettings {
    fn default() -> Self {
        Self {
            session_policy: "music_first".to_string(),
            capsule_lyrics_mode: "compact".to_string(),
            capsule_lyrics_enabled: true,
            hide_lyrics_when_paused: false,
            show_trans: true,
            show_roma: true,
            auto_translate: false,
            translate: TranslateConfig::default(),
            overlay_enabled: false,
            overlay_locked: false,
            overlay_font_size: 24,
            overlay_opacity: 0.92,
            overlay_max_lines: 2,
            overlay_bg_style: "none".to_string(),
            overlay_bg_color: "#14181e".to_string(),
            overlay_bg_opacity: 0.62,
            overlay_font_family: "system".to_string(),
            overlay_text_color: "#ffffff".to_string(),
            overlay_sub_color: String::new(),
            overlay_stroke_width: 1.5,
            overlay_stroke_color: "#000000".to_string(),
        }
    }
}

impl MediaSettings {
    pub fn from_json(val: &serde_json::Value) -> Self {
        let mut s = Self::default();
        if let Some(v) = val.get("session_policy").and_then(|v| v.as_str()) {
            if matches!(v, "music_first" | "spotify_only" | "auto") {
                s.session_policy = v.to_string();
            }
        }
        if let Some(v) = val.get("capsule_lyrics_mode").and_then(|v| v.as_str()) {
            if matches!(v, "compact" | "wide" | "stacked") {
                s.capsule_lyrics_mode = v.to_string();
            }
        }
        if let Some(v) = val.get("capsule_lyrics_enabled").and_then(|v| v.as_bool()) {
            s.capsule_lyrics_enabled = v;
        }
        if let Some(v) = val.get("hide_lyrics_when_paused").and_then(|v| v.as_bool()) {
            s.hide_lyrics_when_paused = v;
        }
        if let Some(v) = val.get("show_trans").and_then(|v| v.as_bool()) {
            s.show_trans = v;
        }
        if let Some(v) = val.get("show_roma").and_then(|v| v.as_bool()) {
            s.show_roma = v;
        }
        if let Some(v) = val.get("auto_translate").and_then(|v| v.as_bool()) {
            s.auto_translate = v;
        }
        if let Some(v) = val.get("translate_engine").and_then(|v| v.as_str()) {
            if matches!(v, "free" | "openai_compat" | "deepl" | "off") {
                s.translate.engine = v.to_string();
            }
        }
        if let Some(v) = val.get("translate_endpoint").and_then(|v| v.as_str()) {
            s.translate.endpoint = v.to_string();
        }
        if let Some(v) = val.get("translate_api_key").and_then(|v| v.as_str()) {
            s.translate.api_key = v.to_string();
        }
        if let Some(v) = val.get("translate_model").and_then(|v| v.as_str()) {
            s.translate.model = v.to_string();
        }
        if let Some(v) = val.get("overlay_enabled").and_then(|v| v.as_bool()) {
            s.overlay_enabled = v;
        }
        if let Some(v) = val.get("overlay_locked").and_then(|v| v.as_bool()) {
            s.overlay_locked = v;
        }
        if let Some(v) = val.get("overlay_font_size").and_then(|v| v.as_u64()) {
            s.overlay_font_size = (v as u32).clamp(16, 48);
        }
        if let Some(v) = val.get("overlay_opacity").and_then(|v| v.as_f64()) {
            s.overlay_opacity = (v as f32).clamp(0.35, 1.0);
        }
        if let Some(v) = val.get("overlay_max_lines").and_then(|v| v.as_u64()) {
            s.overlay_max_lines = (v as u8).clamp(1, 3);
        }
        if let Some(v) = val.get("overlay_bg_style").and_then(|v| v.as_str()) {
            if matches!(v, "none" | "glass" | "solid") {
                s.overlay_bg_style = v.to_string();
            }
        }
        if let Some(v) = val.get("overlay_bg_color").and_then(|v| v.as_str()) {
            let t = v.trim();
            if t.starts_with('#') && (t.len() == 4 || t.len() == 7) {
                s.overlay_bg_color = t.to_string();
            }
        }
        if let Some(v) = val.get("overlay_bg_opacity").and_then(|v| v.as_f64()) {
            s.overlay_bg_opacity = (v as f32).clamp(0.1, 0.95);
        }
        if let Some(v) = val.get("overlay_font_family").and_then(|v| v.as_str()) {
            if matches!(
                v,
                "system" | "yahei" | "simhei" | "kaiti" | "songti" | "fangsong" | "rounded" | "mono"
            ) {
                s.overlay_font_family = v.to_string();
            }
        }
        if let Some(v) = val.get("overlay_text_color").and_then(|v| v.as_str()) {
            let t = v.trim();
            if t.starts_with('#') && (t.len() == 4 || t.len() == 7) {
                s.overlay_text_color = t.to_string();
            }
        }
        if let Some(v) = val.get("overlay_sub_color").and_then(|v| v.as_str()) {
            let t = v.trim();
            if t.is_empty() || (t.starts_with('#') && (t.len() == 4 || t.len() == 7)) {
                s.overlay_sub_color = t.to_string();
            }
        }
        if let Some(v) = val.get("overlay_stroke_width").and_then(|v| v.as_f64()) {
            s.overlay_stroke_width = (v as f32).clamp(0.0, 4.0);
        }
        if let Some(v) = val.get("overlay_stroke_color").and_then(|v| v.as_str()) {
            let t = v.trim();
            if t.starts_with('#') && (t.len() == 4 || t.len() == 7) {
                s.overlay_stroke_color = t.to_string();
            }
        }
        s
    }
}

pub enum MediaCommand {
    Control { action: String, value: Option<f64> },
    SetOffset { track_key: String, offset_ms: i32 },
    SelectCandidate { track_key: String, provider: String, provider_track_id: String },
    Refresh { force: bool },
    TranslateCurrent { track_key: String },
    ClearCache,
    UpdateSettings(MediaSettings),
}

enum InternalMsg {
    LyricsFetched {
        track_key: String,
        fetched: Option<FetchedLyrics>,
        candidates: Vec<LyricCandidateDto>,
        manual_pinned: bool,
    },
    Translated {
        track_key: String,
        result: Result<(String, String), String>,
    },
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Clone)]
struct ActiveTrackState {
    track_key: String,
    title: String,
    artist: String,
    album: String,
    source_app: String,
    playback_status: String,
    is_music: bool,
    is_ad_or_podcast: bool,
    cover_data_url: Option<String>,
    position_secs: f64,
    duration_secs: f64,
    position_updated_at_ms: u64,
    timeline_mode: MediaTimelineMode,
    offset_ms: i32,
    lyrics_status: String,
    lyrics_provider: Option<String>,
    provider_track_id: String,
    raw_lrc: String,
    trans_lrc: Option<String>,
    roma_lrc: Option<String>,
    trans_source: Option<String>,
    roma_source: Option<String>,
    manual_pinned: bool,
    lines: Vec<LyricLineDto>,
    candidates: Vec<LyricCandidateDto>,
}

impl Default for ActiveTrackState {
    fn default() -> Self {
        Self {
            track_key: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            source_app: String::new(),
            playback_status: "stopped".to_string(),
            is_music: false,
            is_ad_or_podcast: false,
            cover_data_url: None,
            position_secs: 0.0,
            duration_secs: 0.0,
            position_updated_at_ms: 0,
            timeline_mode: MediaTimelineMode::SmtcSynced,
            offset_ms: 0,
            lyrics_status: "idle".to_string(),
            lyrics_provider: None,
            provider_track_id: String::new(),
            raw_lrc: String::new(),
            trans_lrc: None,
            roma_lrc: None,
            trans_source: None,
            roma_source: None,
            manual_pinned: false,
            lines: Vec::new(),
            candidates: Vec::new(),
        }
    }
}

impl ActiveTrackState {
    fn clear_lyrics(&mut self, status: &str) {
        self.lyrics_status = status.to_string();
        self.lyrics_provider = None;
        self.provider_track_id.clear();
        self.raw_lrc.clear();
        self.trans_lrc = None;
        self.roma_lrc = None;
        self.trans_source = None;
        self.roma_source = None;
        self.manual_pinned = false;
        self.lines.clear();
        self.candidates.clear();
        self.offset_ms = 0;
    }

    fn apply_raw_tracks(&mut self) {
        if self.raw_lrc.trim().is_empty() {
            self.lines.clear();
            return;
        }
        let (synced, mut lines) = merge_three_tracks(
            &self.raw_lrc,
            self.trans_lrc.as_deref(),
            self.roma_lrc.as_deref(),
        );
        for line in &mut lines {
            if let Some(r) = line.roma.as_deref() {
                let rt = r.trim();
                if rt.is_empty() || rt.eq_ignore_ascii_case(line.text.trim()) {
                    line.roma = None;
                }
            }
        }
        self.lines = lines;
        self.lyrics_status = if synced {
            "synced".to_string()
        } else if !self.lines.is_empty() {
            "plain".to_string()
        } else {
            "not_found".to_string()
        };
    }

    fn to_payload(&self, has_session: bool, settings: &MediaSettings) -> MediaSmtcPayload {
        let has_trans = self.lines.iter().any(|l| l.trans.as_deref().is_some_and(|s| !s.is_empty()));
        let has_roma = self.lines.iter().any(|l| l.roma.as_deref().is_some_and(|s| !s.is_empty()));
        MediaSmtcPayload {
            has_session,
            track_key: self.track_key.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            source_app: self.source_app.clone(),
            playback_status: self.playback_status.clone(),
            is_music: self.is_music,
            is_ad_or_podcast: self.is_ad_or_podcast,
            cover_data_url: self.cover_data_url.clone(),
            position_secs: self.position_secs,
            duration_secs: self.duration_secs,
            position_updated_at_ms: self.position_updated_at_ms,
            timeline_mode: if self.lyrics_status == "plain" {
                MediaTimelineMode::Static
            } else {
                self.timeline_mode
            },
            offset_ms: self.offset_ms,
            lyrics_status: self.lyrics_status.clone(),
            lyrics_provider: self.lyrics_provider.clone(),
            trans_source: self.trans_source.clone(),
            roma_source: self.roma_source.clone(),
            has_trans,
            has_roma,
            lines: self.lines.clone(),
            candidates: self.candidates.clone(),
            show_trans: settings.show_trans,
            show_roma: settings.show_roma,
            capsule_lyrics_mode: settings.capsule_lyrics_mode.clone(),
            capsule_lyrics_enabled: settings.capsule_lyrics_enabled,
            hide_lyrics_when_paused: settings.hide_lyrics_when_paused,
            overlay_enabled: settings.overlay_enabled,
            overlay_locked: settings.overlay_locked,
            overlay_font_size: settings.overlay_font_size,
            overlay_opacity: settings.overlay_opacity,
            overlay_max_lines: settings.overlay_max_lines,
            overlay_bg_style: settings.overlay_bg_style.clone(),
            overlay_bg_color: settings.overlay_bg_color.clone(),
            overlay_bg_opacity: settings.overlay_bg_opacity,
            overlay_font_family: settings.overlay_font_family.clone(),
            overlay_text_color: settings.overlay_text_color.clone(),
            overlay_sub_color: settings.overlay_sub_color.clone(),
            overlay_stroke_width: settings.overlay_stroke_width,
            overlay_stroke_color: settings.overlay_stroke_color.clone(),
            updated_at_ms: now_ms(),
        }
    }

    fn to_cache_record(&self) -> LyricsCacheRecord {
        let now = now_ms() as i64;
        LyricsCacheRecord {
            track_key: self.track_key.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            duration_secs: self.duration_secs,
            provider: self.lyrics_provider.clone().unwrap_or_default(),
            provider_track_id: self.provider_track_id.clone(),
            raw_lrc: self.raw_lrc.clone(),
            trans_lrc: self.trans_lrc.clone(),
            roma_lrc: self.roma_lrc.clone(),
            trans_source: self.trans_source.clone(),
            roma_source: self.roma_source.clone(),
            offset_ms: self.offset_ms,
            manual_pinned: self.manual_pinned,
            updated_at_ms: now,
            last_accessed_ms: now,
        }
    }
}

pub struct MediaSmtcModule {
    cmd_tx: Arc<Mutex<Option<mpsc::UnboundedSender<MediaCommand>>>>,
    last_track_meta: Arc<Mutex<(String, String, f64)>>,
}

impl MediaSmtcModule {
    pub fn new() -> Self {
        Self {
            cmd_tx: Arc::new(Mutex::new(None)),
            last_track_meta: Arc::new(Mutex::new((String::new(), String::new(), 0.0))),
        }
    }

    fn send(&self, cmd: MediaCommand) {
        if let Ok(guard) = self.cmd_tx.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(cmd);
            }
        }
    }

    pub fn control(&self, action: String, value: Option<f64>) {
        self.send(MediaCommand::Control { action, value });
    }

    pub fn set_offset(&self, track_key: String, offset_ms: i32) {
        self.send(MediaCommand::SetOffset {
            track_key,
            offset_ms: offset_ms.clamp(-15_000, 15_000),
        });
    }

    pub async fn search_lyrics(&self, query: String) -> Vec<LyricCandidateDto> {
        let (title, artist, dur) = self
            .last_track_meta
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        search_candidates(query, title, artist, dur).await
    }

    pub fn select_candidate(&self, track_key: String, provider: String, provider_track_id: String) {
        self.send(MediaCommand::SelectCandidate {
            track_key,
            provider,
            provider_track_id,
        });
    }

    pub fn refresh(&self, force: bool) {
        self.send(MediaCommand::Refresh { force });
    }

    pub fn translate_current(&self, track_key: String) {
        self.send(MediaCommand::TranslateCurrent { track_key });
    }

    pub fn clear_cache(&self) {
        self.send(MediaCommand::ClearCache);
    }

    pub fn apply_settings(&self, settings_json: &serde_json::Value) {
        self.send(MediaCommand::UpdateSettings(MediaSettings::from_json(
            settings_json,
        )));
    }
}

impl Default for MediaSmtcModule {
    fn default() -> Self {
        Self::new()
    }
}

impl Module for MediaSmtcModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "media-smtc".to_string(),
            name: "媒体与歌词".to_string(),
            description: "Spotify / 系统 SMTC 实时播放控制、三轨歌词（原词/日文罗马音/中文翻译）与独立桌面歌词浮窗".to_string(),
            category: ModuleCategory::Productivity,
            icon: "lyrics".to_string(),
            default_enabled: false,
            requires_permissions: vec![],
            phase: "Phase 1".to_string(),
            coming_soon: false,
            overhead_hint: "事件驱动 + 按需检索".to_string(),
        }
    }

    fn start(
        &self,
        settings_val: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let cmd_slot = self.cmd_tx.clone();
        let meta_slot = self.last_track_meta.clone();

        Box::pin(async move {
            let mut settings = MediaSettings::from_json(&settings_val);
            let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<MediaCommand>();
            if let Ok(mut guard) = cmd_slot.lock() {
                *guard = Some(cmd_tx);
            }

            let (internal_tx, mut internal_rx) = mpsc::unbounded_channel::<InternalMsg>();

            #[cfg(windows)]
            let (smtc_action_tx, smtc_action_rx) = mpsc::unbounded_channel::<smtc::SmtcAction>();
            #[cfg(windows)]
            let (smtc_snap_tx, mut smtc_snap_rx) = mpsc::unbounded_channel::<smtc::SmtcSnapshot>();
            #[cfg(windows)]
            let smtc_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            #[cfg(windows)]
            let smtc_thread = {
                let policy = settings.session_policy.clone();
                let stop_flag = smtc_stop.clone();
                std::thread::Builder::new()
                    .name("hanbao-smtc".to_string())
                    .spawn(move || {
                        smtc::run_smtc_thread(policy, stop_flag, smtc_action_rx, smtc_snap_tx);
                    })
                    .ok()
            };

            let mut track = ActiveTrackState::default();
            let mut has_session = false;
            let mut fetch_cancel: Option<CancellationToken> = None;
            let mut pending_debounce: Option<(tokio::time::Instant, String, String, String, f64)> = None;

            let emit = |t: &ActiveTrackState, hs: bool, s: &MediaSettings| {
                let payload = t.to_payload(hs, s);
                if let Ok(json) = serde_json::to_value(&payload) {
                    ctx.emit_data("media-smtc", json);
                }
            };

            let spawn_fetch = |tk: String,
                               title: String,
                               artist: String,
                               dur: f64,
                               tx: mpsc::UnboundedSender<InternalMsg>,
                               fc: &mut Option<CancellationToken>| {
                if let Some(prev) = fc.take() {
                    prev.cancel();
                }
                let child = CancellationToken::new();
                *fc = Some(child.clone());
                tokio::spawn(async move {
                    let (fetched, candidates) = fetch_best_lyrics(title, artist, dur, child.clone()).await;
                    if !child.is_cancelled() {
                        let _ = tx.send(InternalMsg::LyricsFetched {
                            track_key: tk,
                            fetched,
                            candidates,
                            manual_pinned: false,
                        });
                    }
                });
            };

            // Emit initial idle payload so frontend has settings immediately.
            emit(&track, false, &settings);

            let mut tick = tokio::time::interval(Duration::from_millis(200));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        break;
                    }
                    _ = tick.tick() => {
                        if let Some((deadline, tk, title, artist, dur)) = pending_debounce.take() {
                            if tokio::time::Instant::now() >= deadline {
                                if tk == track.track_key && !track.is_ad_or_podcast {
                                    track.lyrics_status = "loading".to_string();
                                    emit(&track, has_session, &settings);
                                    spawn_fetch(tk, title, artist, dur, internal_tx.clone(), &mut fetch_cancel);
                                }
                            } else {
                                pending_debounce = Some((deadline, tk, title, artist, dur));
                            }
                        }
                    }
                    Some(cmd) = cmd_rx.recv() => {
                        match cmd {
                            MediaCommand::Control { action, value } => {
                                #[cfg(windows)]
                                {
                                    let mapped = match action.as_str() {
                                        "play_pause" | "toggle" => Some(smtc::SmtcAction::PlayPause),
                                        "next" => Some(smtc::SmtcAction::Next),
                                        "previous" | "prev" => Some(smtc::SmtcAction::Previous),
                                        "seek" => value.map(smtc::SmtcAction::Seek),
                                        _ => None,
                                    };
                                    if let Some(a) = mapped {
                                        let _ = smtc_action_tx.send(a);
                                    }
                                }
                            }
                            MediaCommand::SetOffset { track_key, offset_ms } => {
                                if track_key == track.track_key || track_key.is_empty() {
                                    track.offset_ms = offset_ms;
                                    if let Some(db) = &ctx.history_db {
                                        let _ = db.update_lyrics_offset(&track.track_key, offset_ms, now_ms() as i64);
                                    }
                                    emit(&track, has_session, &settings);
                                }
                            }
                            MediaCommand::SelectCandidate { track_key, provider, provider_track_id } => {
                                if track_key == track.track_key && !track_key.is_empty() {
                                    let title = track.title.clone();
                                    let artist = track.artist.clone();
                                    let dur = Some(track.duration_secs).filter(|d| *d > 0.0);
                                    let tx = internal_tx.clone();
                                    track.lyrics_status = "loading".to_string();
                                    emit(&track, has_session, &settings);
                                    if let Some(prev) = fetch_cancel.take() {
                                        prev.cancel();
                                    }
                                    let child = CancellationToken::new();
                                    fetch_cancel = Some(child.clone());
                                    tokio::spawn(async move {
                                        let fetched = fetch_by_candidate(provider, provider_track_id, title, artist, dur).await;
                                        if !child.is_cancelled() {
                                            let _ = tx.send(InternalMsg::LyricsFetched {
                                                track_key,
                                                fetched,
                                                candidates: Vec::new(),
                                                manual_pinned: true,
                                            });
                                        }
                                    });
                                }
                            }
                            MediaCommand::Refresh { force } => {
                                if !track.track_key.is_empty() && !track.is_ad_or_podcast {
                                    if force {
                                        if let Some(db) = &ctx.history_db {
                                            let _ = db.delete_lyrics_cache(&track.track_key);
                                        }
                                    }
                                    track.clear_lyrics("loading");
                                    emit(&track, has_session, &settings);
                                    spawn_fetch(
                                        track.track_key.clone(),
                                        track.title.clone(),
                                        track.artist.clone(),
                                        track.duration_secs,
                                        internal_tx.clone(),
                                        &mut fetch_cancel,
                                    );
                                }
                            }
                            MediaCommand::TranslateCurrent { track_key } => {
                                if track_key == track.track_key && !track.raw_lrc.trim().is_empty() {
                                    let raw = track.raw_lrc.clone();
                                    let cfg = settings.translate.clone();
                                    let tx = internal_tx.clone();
                                    tokio::spawn(async move {
                                        let result = tokio::task::spawn_blocking(move || {
                                            translate_lrc_to_zh(&raw, &cfg)
                                        })
                                        .await
                                        .unwrap_or_else(|e| Err(format!("translate task failed: {e}")));
                                        let _ = tx.send(InternalMsg::Translated { track_key, result });
                                    });
                                }
                            }
                            MediaCommand::ClearCache => {
                                if let Some(db) = &ctx.history_db {
                                    let _ = db.clear_lyrics_cache();
                                }
                                if !track.track_key.is_empty() && !track.is_ad_or_podcast {
                                    track.clear_lyrics("loading");
                                    emit(&track, has_session, &settings);
                                    spawn_fetch(
                                        track.track_key.clone(),
                                        track.title.clone(),
                                        track.artist.clone(),
                                        track.duration_secs,
                                        internal_tx.clone(),
                                        &mut fetch_cancel,
                                    );
                                }
                            }
                            MediaCommand::UpdateSettings(next) => {
                                let policy_changed = next.session_policy != settings.session_policy;
                                settings = next;
                                if policy_changed {
                                    #[cfg(windows)]
                                    let _ = smtc_action_tx.send(smtc::SmtcAction::SetPolicy(settings.session_policy.clone()));
                                }
                                emit(&track, has_session, &settings);
                            }
                        }
                    }
                    Some(msg) = internal_rx.recv() => {
                        match msg {
                            InternalMsg::LyricsFetched { track_key, fetched, candidates, manual_pinned } => {
                                if track_key != track.track_key {
                                    continue;
                                }
                                if !candidates.is_empty() {
                                    track.candidates = candidates;
                                }
                                if let Some(f) = fetched {
                                    track.lyrics_provider = Some(f.provider);
                                    track.provider_track_id = f.provider_track_id;
                                    track.raw_lrc = f.raw_lrc;
                                    track.trans_lrc = f.trans_lrc;
                                    track.roma_lrc = f.roma_lrc;
                                    track.trans_source = f.trans_source;
                                    track.roma_source = f.roma_source;
                                    track.manual_pinned = manual_pinned;
                                    track.apply_raw_tracks();

                                    if let Some(db) = &ctx.history_db {
                                        let _ = db.upsert_lyrics_cache(&track.to_cache_record());
                                        let _ = db.prune_lyrics_cache(MAX_CACHE_ENTRIES);
                                    }

                                    // Optional auto-translation (off by default per design decision B).
                                    if settings.auto_translate
                                        && track.trans_lrc.is_none()
                                        && settings.translate.engine != "off"
                                    {
                                        let raw = track.raw_lrc.clone();
                                        let cfg = settings.translate.clone();
                                        let tx = internal_tx.clone();
                                        let tk = track_key.clone();
                                        tokio::spawn(async move {
                                            let result = tokio::task::spawn_blocking(move || {
                                                translate_lrc_to_zh(&raw, &cfg)
                                            })
                                            .await
                                            .unwrap_or_else(|e| Err(format!("auto translate failed: {e}")));
                                            let _ = tx.send(InternalMsg::Translated { track_key: tk, result });
                                        });
                                    }
                                } else {
                                    track.lyrics_status = "not_found".to_string();
                                }
                                emit(&track, has_session, &settings);
                            }
                            InternalMsg::Translated { track_key, result } => {
                                if track_key != track.track_key {
                                    continue;
                                }
                                match result {
                                    Ok((trans_lrc, trans_source)) => {
                                        track.trans_lrc = Some(trans_lrc);
                                        track.trans_source = Some(trans_source);
                                        track.apply_raw_tracks();
                                        if let Some(db) = &ctx.history_db {
                                            let _ = db.upsert_lyrics_cache(&track.to_cache_record());
                                        }
                                        info!("media-smtc translated lyrics for {}", track.title);
                                        emit(&track, has_session, &settings);
                                    }
                                    Err(err) => {
                                        warn!("media-smtc translate failed: {}", err);
                                    }
                                }
                            }
                        }
                    }
                    Some(snap) = {
                        #[cfg(windows)]
                        { smtc_snap_rx.recv() }
                        #[cfg(not(windows))]
                        { std::future::pending::<Option<()>>() }
                    } => {
                        #[cfg(windows)]
                        {
                            let playing = snap.has_session && snap.playback_status == "playing";
                            ctx.set_media_state(playing, snap.is_music);

                            let track_changed = snap.track_key != track.track_key;
                            has_session = snap.has_session;
                            track.title = snap.title;
                            track.artist = snap.artist;
                            track.album = snap.album;
                            track.source_app = snap.source_app;
                            track.playback_status = snap.playback_status;
                            track.is_music = snap.is_music;
                            track.cover_data_url = snap.cover_data_url;
                            track.position_secs = snap.position_secs;
                            track.duration_secs = snap.duration_secs;
                            track.position_updated_at_ms = snap.position_updated_at_ms;
                            track.timeline_mode = snap.timeline_mode;

                            if track_changed {
                                track.track_key = snap.track_key.clone();
                                if let Ok(mut meta) = meta_slot.lock() {
                                    *meta = (track.title.clone(), track.artist.clone(), track.duration_secs);
                                }
                                if let Some(prev) = fetch_cancel.take() {
                                    prev.cancel();
                                }
                                pending_debounce = None;

                                if !has_session || track.track_key.is_empty() {
                                    track.clear_lyrics("idle");
                                } else {
                                    let skip = is_ad_or_podcast(
                                        &track.title,
                                        &track.artist,
                                        track.duration_secs,
                                        snap.is_video,
                                    );
                                    track.is_ad_or_podcast = skip;
                                    if skip {
                                        track.clear_lyrics("skipped");
                                    } else {
                                        track.clear_lyrics("loading");
                                        if playing && snap.is_music {
                                            ctx.trigger_pet_action_with_cd("media-track-hop", "jump", None, Some(0.5), 3);
                                        }
                                        // Try SQLite cache immediately first (with ±3s tolerance for positive synced hits).
                                        let cached = ctx.history_db.as_ref().and_then(|db| {
                                            lookup_lyrics_cache_with_tolerance(
                                                db,
                                                &track.track_key,
                                                &track.title,
                                                &track.artist,
                                                track.duration_secs,
                                                now_ms() as i64,
                                            )
                                        });
                                        if let Some(rec) = cached {
                                            track.lyrics_provider = Some(rec.provider);
                                            track.provider_track_id = rec.provider_track_id;
                                            track.raw_lrc = rec.raw_lrc;
                                            track.trans_lrc = rec.trans_lrc;
                                            if rec.roma_source.as_deref() == Some("local_engine") {
                                                track.roma_lrc = None;
                                                track.roma_source = None;
                                            } else {
                                                track.roma_lrc = rec.roma_lrc;
                                                track.roma_source = rec.roma_source;
                                            }
                                            track.trans_source = rec.trans_source;
                                            track.offset_ms = rec.offset_ms;
                                            track.manual_pinned = rec.manual_pinned;
                                            track.apply_raw_tracks();
                                        } else {
                                            // 600ms debounce before hitting remote lyric providers.
                                            pending_debounce = Some((
                                                tokio::time::Instant::now() + Duration::from_millis(600),
                                                track.track_key.clone(),
                                                track.title.clone(),
                                                track.artist.clone(),
                                                track.duration_secs,
                                            ));
                                        }
                                    }
                                }
                            }
                            emit(&track, has_session, &settings);
                        }
                    }
                }
            }

            if let Some(prev) = fetch_cancel.take() {
                prev.cancel();
            }
            #[cfg(windows)]
            {
                smtc_stop.store(true, std::sync::atomic::Ordering::Relaxed);
                if let Some(jh) = smtc_thread {
                    let _ = jh.join();
                }
            }
            if let Ok(mut guard) = cmd_slot.lock() {
                *guard = None;
            }
            ctx.set_media_state(false, false);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_identical_or_empty_provider_roma() {
        let mut track = ActiveTrackState::default();
        track.raw_lrc = "[00:01.00]I'm a superstar\n[00:04.00]光るなら\n".to_string();
        track.roma_lrc = Some("[00:01.00]I'm a superstar\n[00:04.00]hikaru nara\n".to_string());
        track.roma_source = Some("provider".to_string());

        track.apply_raw_tracks();

        assert_eq!(track.lines.len(), 2);
        assert!(track.lines[0].roma.is_none(), "identical English roma should be stripped");
        assert_eq!(track.lines[1].roma.as_deref(), Some("hikaru nara"));
    }

    #[test]
    fn lyrics_cache_tolerance_matches_nearby_positive_only() {
        let dir = std::env::temp_dir().join(format!(
            "hanbao_lyrics_tol_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let db = hanbao_storage::HistoryDb::open(&dir.join("h.db")).expect("open temp db");

        let exact_key = build_track_key("Track", "Artist", 120.0); // bucket 60
        let unsynced_key = build_track_key("Track", "Artist", 122.0); // bucket 61 (+2s)
        let near_key = build_track_key("Track", "Artist", 118.0); // bucket 59 (-2s)
        let far_key = build_track_key("Track", "Artist", 126.0); // bucket 63 (+6s)
        assert_ne!(exact_key, unsynced_key);
        assert_ne!(exact_key, near_key);
        assert_ne!(exact_key, far_key);

        let base = |key: &str, dur: f64, lrc: &str| LyricsCacheRecord {
            track_key: key.to_string(),
            title: "Track".to_string(),
            artist: "Artist".to_string(),
            duration_secs: dur,
            provider: "qq".to_string(),
            provider_track_id: "1".to_string(),
            raw_lrc: lrc.to_string(),
            trans_lrc: None,
            roma_lrc: None,
            trans_source: None,
            roma_source: None,
            offset_ms: 0,
            manual_pinned: false,
            updated_at_ms: 1000,
            last_accessed_ms: 1000,
        };

        // Unsynced / empty negative hit in adjacent bucket (+2s) must NOT be reused for 120s.
        db.upsert_lyrics_cache(&base(&unsynced_key, 122.0, "")).unwrap();
        // Far hit at +6s must NOT match.
        db.upsert_lyrics_cache(&base(&far_key, 126.0, "[00:01.00]far")).unwrap();
        assert!(lookup_lyrics_cache_with_tolerance(&db, &exact_key, "Track", "Artist", 120.0, 2000).is_none());

        // Positive synced hit at -2s MUST match.
        db.upsert_lyrics_cache(&base(&near_key, 118.0, "[00:01.00]near")).unwrap();
        let hit = lookup_lyrics_cache_with_tolerance(&db, &exact_key, "Track", "Artist", 120.0, 2000)
            .expect("should match -2s positive synced hit");
        assert_eq!(hit.raw_lrc, "[00:01.00]near");

        // Unknown duration skips tolerance.
        assert!(lookup_lyrics_cache_with_tolerance(&db, &exact_key, "Track", "Artist", 0.0, 2000).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
