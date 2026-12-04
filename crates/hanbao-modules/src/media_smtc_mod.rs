use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use crate::winhttp;
use base64::Engine as _;
use hanbao_core::{LyricLineDto, MediaSmtcPayload, ModuleCategory, ModuleManifest};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info};
use windows::core::RuntimeType;
use windows::Foundation::{AsyncStatus, IAsyncOperation};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::MediaPlaybackType;
use windows::Storage::Streams::{DataReader, InputStreamOptions};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

pub struct MediaSmtcModule {
    wake: Arc<Notify>,
}

impl MediaSmtcModule {
    pub fn new() -> Self {
        Self {
            wake: Arc::new(Notify::new()),
        }
    }

    pub fn wake_handle(&self) -> Arc<Notify> {
        self.wake.clone()
    }
}

impl Default for MediaSmtcModule {
    fn default() -> Self {
        Self::new()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct ComApartment;
impl ComApartment {
    fn new() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok()? };
        Some(Self)
    }
}
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}

fn wait_op<T: RuntimeType + 'static>(
    op: windows::core::Result<IAsyncOperation<T>>,
    abort: &AtomicBool,
    timeout_ms: u64,
) -> Option<T> {
    let op = op.ok()?;
    let started = Instant::now();
    loop {
        if abort.load(Ordering::Relaxed) || started.elapsed() > Duration::from_millis(timeout_ms) {
            let _ = op.Cancel();
            return None;
        }
        match op.Status().ok()? {
            AsyncStatus::Completed => return op.GetResults().ok(),
            AsyncStatus::Started => std::thread::sleep(Duration::from_millis(20)),
            _ => return None,
        }
    }
}

fn active_smtc_session(
    mgr: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    if let Ok(cur) = mgr.GetCurrentSession() {
        return Some(cur);
    }
    let list = mgr.GetSessions().ok()?;
    let n = list.Size().ok()?;
    for i in 0..n {
        if let Ok(sess) = list.GetAt(i) {
            return Some(sess);
        }
    }
    None
}

/// Send a transport command (`play_pause`, `next`, `prev`) to the active Windows SMTC session.
pub fn control_smtc_session(action: &str) -> Result<(), String> {
    let _com = ComApartment::new();
    let abort = AtomicBool::new(false);
    let mgr = wait_op(
        GlobalSystemMediaTransportControlsSessionManager::RequestAsync(),
        &abort,
        1500,
    )
    .ok_or_else(|| "SMTC manager unavailable".to_string())?;
    let session = active_smtc_session(&mgr).ok_or_else(|| "no active media session".to_string())?;
    let res = match action {
        "play_pause" => wait_op(session.TryTogglePlayPauseAsync(), &abort, 1000),
        "next" => wait_op(session.TrySkipNextAsync(), &abort, 1000),
        "prev" => wait_op(session.TrySkipPreviousAsync(), &abort, 1000),
        other => return Err(format!("unsupported media action: {}", other)),
    };
    if res.unwrap_or(false) {
        Ok(())
    } else {
        Err("SMTC command rejected by player".to_string())
    }
}

/// Seek the active Windows SMTC session to `position_secs`.
pub fn seek_smtc_session(position_secs: f64) -> Result<(), String> {
    let _com = ComApartment::new();
    let abort = AtomicBool::new(false);
    let mgr = wait_op(
        GlobalSystemMediaTransportControlsSessionManager::RequestAsync(),
        &abort,
        1500,
    )
    .ok_or_else(|| "SMTC manager unavailable".to_string())?;
    let session = active_smtc_session(&mgr).ok_or_else(|| "no active media session".to_string())?;
    let ticks = (position_secs.max(0.0) * 10_000_000.0).round() as i64;
    let res = wait_op(session.TryChangePlaybackPositionAsync(ticks), &abort, 1000);
    if res.unwrap_or(false) {
        Ok(())
    } else {
        Err("SMTC seek rejected by player".to_string())
    }
}

struct SmtcSnapshot {
    has_session: bool,
    title: String,
    artist: String,
    album: String,
    source_app: String,
    playing: bool,
    is_music: bool,
    position_secs: f64,
    duration_secs: f64,
    cover_data_url: Option<String>,
}

fn read_thumbnail_data_url(
    thumb_ref: &windows::Storage::Streams::IRandomAccessStreamReference,
    abort: &AtomicBool,
) -> Option<String> {
    let stream = wait_op(thumb_ref.OpenReadAsync(), abort, 1000)?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 1_500_000 {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let _ = reader.SetInputStreamOptions(InputStreamOptions::Partial);
    let loaded = {
        let op = reader.LoadAsync(size as u32).ok()?;
        let started = Instant::now();
        loop {
            if abort.load(Ordering::Relaxed) || started.elapsed() > Duration::from_millis(1000) {
                let _ = op.Cancel();
                return None;
            }
            match op.Status().ok()? {
                AsyncStatus::Completed => break op.GetResults().ok()?,
                AsyncStatus::Started => std::thread::sleep(Duration::from_millis(20)),
                _ => return None,
            }
        }
    };
    if loaded == 0 {
        return None;
    }
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let mime = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(b"RIFF") {
        "image/webp"
    } else {
        "image/jpeg"
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{};base64,{}", mime, b64))
}

fn read_smtc_snapshot(
    last_track_key: &mut String,
    cached_cover: &mut Option<String>,
    abort: &AtomicBool,
) -> SmtcSnapshot {
    let _com = ComApartment::new();
    let Some(mgr) = wait_op(
        GlobalSystemMediaTransportControlsSessionManager::RequestAsync(),
        abort,
        1200,
    ) else {
        return empty_snapshot();
    };
    let Some(session) = active_smtc_session(&mgr) else {
        last_track_key.clear();
        *cached_cover = None;
        return empty_snapshot();
    };

    let source_app = session
        .SourceAppUserModelId()
        .ok()
        .map(|s| s.to_string())
        .unwrap_or_default();

    let playback = session.GetPlaybackInfo().ok();
    let playing = playback
        .as_ref()
        .and_then(|p| p.PlaybackStatus().ok())
        .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let props = wait_op(session.TryGetMediaPropertiesAsync(), abort, 1200);
    let (title, artist, album, is_music, thumb_ref) = if let Some(p) = props {
        let title = p.Title().ok().map(|s| s.to_string()).unwrap_or_default();
        let artist = p.Artist().ok().map(|s| s.to_string()).unwrap_or_default();
        let album = p.AlbumTitle().ok().map(|s| s.to_string()).unwrap_or_default();
        let playback_type = p.PlaybackType().ok().and_then(|r| r.Value().ok());
        let is_video = playback_type == Some(MediaPlaybackType::Video)
            || title.to_lowercase().contains("youtube")
            || title.to_lowercase().contains("bilibili");
        let is_music = !title.trim().is_empty() && !is_video && !artist.trim().is_empty();
        let thumb = p.Thumbnail().ok();
        (title, artist, album, is_music, thumb)
    } else {
        (String::new(), String::new(), String::new(), false, None)
    };

    if title.trim().is_empty() {
        last_track_key.clear();
        *cached_cover = None;
        return empty_snapshot();
    }

    let track_key = format!("{}|{}|{}", title, artist, album);
    if track_key != *last_track_key {
        *last_track_key = track_key;
        *cached_cover = thumb_ref
            .as_ref()
            .and_then(|t| read_thumbnail_data_url(t, abort));
    }

    let (position_secs, duration_secs) = if let Ok(tl) = session.GetTimelineProperties() {
        let pos_100ns = tl.Position().ok().map(|t| t.Duration).unwrap_or(0);
        let end_100ns = tl.EndTime().ok().map(|t| t.Duration).unwrap_or(0);
        let start_100ns = tl.StartTime().ok().map(|t| t.Duration).unwrap_or(0);
        let mut pos = ((pos_100ns - start_100ns).max(0) as f64) / 10_000_000.0;
        let dur = ((end_100ns - start_100ns).max(0) as f64) / 10_000_000.0;
        if playing {
            if let Ok(last_upd) = tl.LastUpdatedTime() {
                // Windows FILETIME-like UniversalTime in 100ns ticks since 1601-01-01
                let unix_epoch_100ns: i64 = 116_444_736_000_000_000;
                let upd_unix_ms = (last_upd.UniversalTime - unix_epoch_100ns) / 10_000;
                let now = now_ms() as i64;
                let delta = ((now - upd_unix_ms).clamp(0, 120_000) as f64) / 1000.0;
                if dur <= 0.0 || pos + delta <= dur + 1.0 {
                    pos += delta;
                }
            }
        }
        (pos, dur)
    } else {
        (0.0, 0.0)
    };

    SmtcSnapshot {
        has_session: true,
        title,
        artist,
        album,
        source_app,
        playing,
        is_music,
        position_secs,
        duration_secs,
        cover_data_url: cached_cover.clone(),
    }
}

fn empty_snapshot() -> SmtcSnapshot {
    SmtcSnapshot {
        has_session: false,
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        source_app: String::new(),
        playing: false,
        is_music: false,
        position_secs: 0.0,
        duration_secs: 0.0,
        cover_data_url: None,
    }
}

pub fn parse_lrc(raw: &str) -> Vec<LyricLineDto> {
    let mut lines = Vec::new();
    for raw_line in raw.lines() {
        let mut rest = raw_line.trim();
        let mut timestamps = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else { break };
            let tag = &rest[1..close];
            if let Some(secs) = parse_lrc_time(tag) {
                timestamps.push(secs);
                rest = rest[close + 1..].trim_start();
            } else {
                break;
            }
        }
        if timestamps.is_empty() || rest.is_empty() {
            continue;
        }
        for t in timestamps {
            lines.push(LyricLineDto {
                time_secs: t,
                text: rest.to_string(),
            });
        }
    }
    lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    lines
}

fn parse_lrc_time(tag: &str) -> Option<f32> {
    let (m_str, s_str) = tag.split_once(':')?;
    let m: u32 = m_str.trim().parse().ok()?;
    let s: f32 = s_str.trim().replace(':', ".").parse().ok()?;
    if s.is_finite() && (0.0..60.0).contains(&s) {
        Some((m as f32) * 60.0 + s)
    } else {
        None
    }
}

#[derive(Clone)]
struct CachedLyrics {
    lines: Vec<LyricLineDto>,
    synced: bool,
}

fn fetch_lyrics_from_lrclib(title: &str, artist: &str, album: &str, duration_secs: f64) -> Option<CachedLyrics> {
    if title.trim().is_empty() || artist.trim().is_empty() {
        return None;
    }
    let mut url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}",
        winhttp::url_encode_component(title.trim()),
        winhttp::url_encode_component(artist.trim()),
    );
    if !album.trim().is_empty() {
        url.push_str("&album_name=");
        url.push_str(&winhttp::url_encode_component(album.trim()));
    }
    if duration_secs > 10.0 {
        url.push_str(&format!("&duration={}", duration_secs.round() as u64));
    }

    let (status, body) = winhttp::get_text(&url, 3500, 512 * 1024).ok()?;
    if status != 200 {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(&body).ok()?;
    if let Some(synced_lrc) = val.get("syncedLyrics").and_then(|v| v.as_str()) {
        let parsed = parse_lrc(synced_lrc);
        if !parsed.is_empty() {
            return Some(CachedLyrics {
                lines: parsed,
                synced: true,
            });
        }
    }
    if let Some(plain) = val.get("plainLyrics").and_then(|v| v.as_str()) {
        let lines: Vec<LyricLineDto> = plain
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .take(120)
            .enumerate()
            .map(|(i, text)| LyricLineDto {
                time_secs: i as f32 * 4.0,
                text: text.to_string(),
            })
            .collect();
        if !lines.is_empty() {
            return Some(CachedLyrics {
                lines,
                synced: false,
            });
        }
    }
    None
}

impl Module for MediaSmtcModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "media-smtc".to_string(),
            name: "媒体控制与歌词".to_string(),
            description: "同步 Windows SMTC 播放状态、切歌控制、封面与实时滚动歌词".to_string(),
            category: ModuleCategory::Productivity,
            icon: "music".to_string(),
            default_enabled: false,
            requires_permissions: vec![],
            phase: "Phase 1".to_string(),
            coming_soon: false,
            overhead_hint: "1s 节拍 · 播歌唤醒".to_string(),
        }
    }

    fn start(
        &self,
        _settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let wake = self.wake.clone();

        Box::pin(async move {
            let abort_flag = Arc::new(AtomicBool::new(false));
            let lyrics_cache: Arc<Mutex<HashMap<String, Option<CachedLyrics>>>> =
                Arc::new(Mutex::new(HashMap::new()));
            let in_flight: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

            let track_key_state = Arc::new(Mutex::new(String::new()));
            let cover_state = Arc::new(Mutex::new(None::<String>));
            let mut prev_title: Option<String> = None;

            let mut ticker = tokio::time::interval(Duration::from_millis(900));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            info!("media-smtc module started");
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        abort_flag.store(true, Ordering::Relaxed);
                        ctx.set_media_mood(false);
                        info!("media-smtc module stopped");
                        break;
                    }
                    _ = wake.notified() => {}
                    _ = ticker.tick() => {}
                }

                if cancel.is_cancelled() {
                    break;
                }

                let abort_c = abort_flag.clone();
                let key_c = track_key_state.clone();
                let cov_c = cover_state.clone();
                let snap = tokio::task::spawn_blocking(move || {
                    let mut lk = key_c.lock().unwrap_or_else(|e| e.into_inner());
                    let mut lc = cov_c.lock().unwrap_or_else(|e| e.into_inner());
                    read_smtc_snapshot(&mut lk, &mut lc, &abort_c)
                })
                .await;

                let Ok(snap) = snap else { continue };
                ctx.set_media_state(snap.playing, snap.is_music);
                if snap.playing && !snap.title.trim().is_empty() {
                    if let Some(prev) = prev_title.as_deref() {
                        if prev != snap.title {
                            ctx.trigger_pet_action_with_cd(
                                "media_track_note",
                                "emote",
                                Some("note"),
                                None,
                                2,
                            );
                            ctx.trigger_pet_action_with_cd(
                                "media_track_hop",
                                "hop",
                                None,
                                Some(0.35),
                                2,
                            );
                        }
                    }
                    prev_title = Some(snap.title.clone());
                } else if !snap.has_session {
                    prev_title = None;
                }

                let lyrics_key = format!("{}|{}", snap.title.trim(), snap.artist.trim());
                let cached_lyrics = if snap.has_session && snap.is_music {
                    let existing = lyrics_cache
                        .lock()
                        .ok()
                        .and_then(|c| c.get(&lyrics_key).cloned());
                    match existing {
                        Some(hit) => hit,
                        None => {
                            let should_fetch = in_flight
                                .lock()
                                .map(|mut f| {
                                    if f.as_deref() == Some(&lyrics_key) {
                                        false
                                    } else {
                                        *f = Some(lyrics_key.clone());
                                        true
                                    }
                                })
                                .unwrap_or(false);
                            if should_fetch {
                                let t = snap.title.clone();
                                let a = snap.artist.clone();
                                let al = snap.album.clone();
                                let dur = snap.duration_secs;
                                let cache_c = lyrics_cache.clone();
                                let flight_c = in_flight.clone();
                                let key_clone = lyrics_key.clone();
                                tokio::task::spawn_blocking(move || {
                                    let fetched = fetch_lyrics_from_lrclib(&t, &a, &al, dur);
                                    if let Ok(mut c) = cache_c.lock() {
                                        if c.len() > 64 {
                                            c.clear();
                                        }
                                        c.insert(key_clone, fetched);
                                    }
                                    if let Ok(mut f) = flight_c.lock() {
                                        *f = None;
                                    }
                                });
                            }
                            None
                        }
                    }
                } else {
                    None
                };

                let (lyrics, synced_lyrics, active_lyric_index) = match cached_lyrics {
                    Some(ly) => {
                        let active = if ly.synced {
                            ly.lines
                                .iter()
                                .rposition(|l| (l.time_secs as f64) <= snap.position_secs + 0.25)
                        } else {
                            None
                        };
                        (ly.lines, ly.synced, active)
                    }
                    None => (Vec::new(), false, None),
                };

                let payload = MediaSmtcPayload {
                    has_session: snap.has_session,
                    title: snap.title,
                    artist: snap.artist,
                    album: snap.album,
                    source_app: snap.source_app,
                    playing: snap.playing,
                    is_music: snap.is_music,
                    position_secs: snap.position_secs,
                    duration_secs: snap.duration_secs,
                    cover_data_url: snap.cover_data_url,
                    lyrics,
                    active_lyric_index,
                    synced_lyrics,
                    updated_at_ms: now_ms(),
                };

                debug!("media-smtc active={} playing={}", payload.has_session, payload.playing);
                if let Ok(json) = serde_json::to_value(&payload) {
                    ctx.emit_data("media-smtc", json);
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_lrc_timestamps() {
        let lrc = "[00:12.50]First line\n[00:25.00][01:02.10]Chorus";
        let parsed = parse_lrc(lrc);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].text, "First line");
        assert!((parsed[0].time_secs - 12.5).abs() < 0.01);
        assert_eq!(parsed[2].text, "Chorus");
        assert!((parsed[2].time_secs - 62.1).abs() < 0.01);
    }
}
