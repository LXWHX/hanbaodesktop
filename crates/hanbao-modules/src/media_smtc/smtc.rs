use crate::media_smtc::normalizer::build_track_key;
use base64::Engine;
use hanbao_core::MediaTimelineMode;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use windows::Graphics::Imaging::{
    BitmapDecoder, BitmapEncoder, BitmapInterpolationMode, BitmapTransform,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::MediaPlaybackType;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
const MAX_COVER_BYTES: usize = 4 * 1024 * 1024;
const THUMB_MAX_DIM: u32 = 128;

const MUSIC_APP_KEYWORDS: &[&str] = &[
    "spotify",
    "cloudmusic",
    "netease",
    "orpheus",
    "qqmusic",
    "qq music",
    "qishui",
    "soda",
    "bodian",
    "anylisten",
    "any-listen",
    "billypro",
    "billy",
    "applemusic",
    "apple music",
    "musicbee",
    "foobar2000",
    "aimp",
    "lx-music",
    "yesplaymusic",
    "kugou",
    "kuwo",
    "kwmusic",
    "migu",
    "qianqian",
    "listen1",
    "splayer",
    "algermusic",
    "alger",
    "hyplayer",
    "saltplayer",
    "salt",
    "cider",
    "feishin",
    "dopamine",
    "roon",
    "audirvana",
    "qobuz",
    "tidal",
    "deezer",
    "groove",
    "zunemusic",
    "melon",
    "amazon music",
    "amazonmusic",
    "soundcloud",
    "youtube music",
    "youtubemusic",
    "bilibilimusic",
    "potplayer",
    "vlc",
];

#[derive(Debug, Clone)]
pub struct SmtcSnapshot {
    pub has_session: bool,
    pub track_key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub playback_status: String,
    pub is_music: bool,
    pub is_video: bool,
    pub cover_data_url: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub position_updated_at_ms: u64,
    pub timeline_mode: MediaTimelineMode,
}

impl Default for SmtcSnapshot {
    fn default() -> Self {
        Self {
            has_session: false,
            track_key: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            source_app: String::new(),
            playback_status: "stopped".to_string(),
            is_music: false,
            is_video: false,
            cover_data_url: None,
            position_secs: 0.0,
            duration_secs: 0.0,
            position_updated_at_ms: 0,
            timeline_mode: MediaTimelineMode::SmtcSynced,
        }
    }
}

#[derive(Debug, Clone)]
pub enum SmtcAction {
    PlayPause,
    Next,
    Previous,
    Seek(f64),
    SetPolicy(String),
}

struct WinRtGuard(bool);

impl WinRtGuard {
    fn init() -> Result<Self, String> {
        match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            Ok(()) => Ok(Self(true)),
            Err(err) if err.code() == RPC_E_CHANGED_MODE => Ok(Self(false)),
            Err(err) => Err(format!("RoInitialize failed: {err}")),
        }
    }
}

impl Drop for WinRtGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                RoUninitialize();
            }
        }
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn ticks_to_secs(ticks: i64) -> f64 {
    (ticks as f64 / 10_000_000.0).max(0.0)
}

fn filetime_ticks_to_unix_ms(universal_time: i64) -> Option<u64> {
    if universal_time <= UNIX_EPOCH_TICKS {
        return None;
    }
    Some(((universal_time - UNIX_EPOCH_TICKS) / 10_000) as u64)
}

fn is_music_app(source_app: &str) -> bool {
    let low = source_app.to_ascii_lowercase();
    MUSIC_APP_KEYWORDS.iter().any(|k| low.contains(k))
}

fn is_any_listen_app(source_app: &str) -> bool {
    let low = source_app.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "cn.toside.anylisten.desktop" | "any-listen.exe" | "any-listen" | "any listen"
    ) || low.contains("anylisten")
        || low.contains("any-listen")
}

/// Session-level prior sample used to preserve Any Listen track info and freeze paused timelines.
#[derive(Debug, Clone, Default)]
pub(crate) struct PrevSample {
    pub(crate) source_app: String,
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) album: String,
    pub(crate) duration_secs: f64,
    #[allow(dead_code)]
    pub(crate) is_music: bool,
    pub(crate) is_video: bool,
    pub(crate) playing: bool,
    pub(crate) raw_pos: Option<f64>,
    pub(crate) raw_updated_ms: u64,
    pub(crate) sampled_at_ms: u64,
    pub(crate) position_secs: f64,
}

impl PrevSample {
    /// Restore real (title, artist) when Any Listen writes rolling lyrics into Title
    /// and puts "Title - Artist" / "Artist - Title" into Artist.
    pub(crate) fn restore_any_listen_track(
        source_app: &str,
        title: &mut String,
        artist: &mut String,
        album: &str,
        duration_secs: f64,
        is_video: bool,
        playing: bool,
        raw_pos: Option<f64>,
        raw_updated_ms: u64,
        prev: &PrevSample,
    ) -> bool {
        if !is_any_listen_app(source_app)
            || source_app != prev.source_app
            || album != prev.album
            || is_video
            || prev.is_video
            || (duration_secs > 0.0
                && prev.duration_secs > 0.0
                && (duration_secs - prev.duration_secs).abs() > 1.0)
        {
            return false;
        }
        let joined = |a: &str, b: &str| {
            artist
                .strip_prefix(a)
                .and_then(|rest| rest.strip_prefix(" - "))
                == Some(b)
        };
        if !prev.artist.is_empty()
            && (joined(&prev.title, &prev.artist) || joined(&prev.artist, &prev.title))
        {
            *title = prev.title.clone();
            *artist = prev.artist.clone();
            return true;
        }
        // Joining mid-track: wait until the lyric line changes within the same timeline.
        if !playing
            || !prev.playing
            || *title == prev.title
            || *artist != prev.artist
            || duration_secs <= 0.0
            || duration_secs != prev.duration_secs
            || raw_updated_ms == 0
            || raw_updated_ms != prev.raw_updated_ms
            || !raw_pos.is_some_and(|s| (0.0..=duration_secs).contains(&s))
            || raw_pos != prev.raw_pos
        {
            return false;
        }
        let Some((real_title, real_artist)) = artist.split_once(" - ") else {
            return false;
        };
        if real_title.trim().is_empty()
            || real_artist.trim().is_empty()
            || real_artist.contains(" - ")
        {
            return false;
        }
        *title = real_title.trim().to_string();
        *artist = real_artist.trim().to_string();
        true
    }

    /// When a player only toggles play/pause without updating timeline event time or position,
    /// advance using the previous frame's playing state so pause duration doesn't leak into lyrics.
    pub(crate) fn continue_timeline(
        source_app: &str,
        title: &str,
        artist: &str,
        album: &str,
        duration_secs: f64,
        is_music: bool,
        raw_pos: Option<f64>,
        raw_updated_ms: u64,
        now_ms: u64,
        prev: &PrevSample,
    ) -> Option<f64> {
        let (raw, old) = (raw_pos?, prev.raw_pos?);
        if raw_updated_ms == 0
            || raw_updated_ms != prev.raw_updated_ms
            || !is_music
            || source_app != prev.source_app
            || title != prev.title
            || artist != prev.artist
            || album != prev.album
            || (duration_secs - prev.duration_secs).abs() > 0.5
        {
            return None;
        }
        let next = if (raw - old).abs() > 0.001 {
            raw
        } else if prev.playing {
            prev.position_secs + now_ms.saturating_sub(prev.sampled_at_ms) as f64 / 1000.0
        } else {
            prev.position_secs
        };
        Some(if duration_secs > 0.0 {
            next.clamp(0.0, duration_secs)
        } else {
            next.max(0.0)
        })
    }
}

fn is_spotify_app(source_app: &str) -> bool {
    source_app.to_ascii_lowercase().contains("spotify")
}

fn pick_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    policy: &str,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    // Current session may return Err(S_OK) when empty; treat cleanly as None.
    let current = manager.GetCurrentSession().ok();
    let sessions = manager.GetSessions().ok();

    if policy == "spotify_only" {
        if let Some(ref cur) = current {
            if cur
                .SourceAppUserModelId()
                .ok()
                .is_some_and(|s| is_spotify_app(&s.to_string_lossy()))
            {
                return Some(cur.clone());
            }
        }
        if let Some(list) = sessions {
            let count = list.Size().unwrap_or(0);
            for i in 0..count {
                if let Ok(sess) = list.GetAt(i) {
                    if sess
                        .SourceAppUserModelId()
                        .ok()
                        .is_some_and(|s| is_spotify_app(&s.to_string_lossy()))
                    {
                        return Some(sess);
                    }
                }
            }
        }
        return None;
    }

    if policy == "auto" {
        return current.or_else(|| sessions.and_then(|list| list.GetAt(0).ok()));
    }

    // Default: "music_first"
    if let Some(ref cur) = current {
        let aumid = cur
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let cur_is_music = cur
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackType())
            .and_then(|r| r.Value())
            .is_ok_and(|pt| pt == MediaPlaybackType::Music);
        if is_music_app(&aumid) || cur_is_music {
            return Some(cur.clone());
        }
    }
    if let Some(list) = sessions {
        let count = list.Size().unwrap_or(0);
        let mut fallback: Option<GlobalSystemMediaTransportControlsSession> = None;
        for i in 0..count {
            if let Ok(sess) = list.GetAt(i) {
                let aumid = sess
                    .SourceAppUserModelId()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let (playing, pt_music) = sess
                    .GetPlaybackInfo()
                    .map(|info| {
                        let st = info.PlaybackStatus().is_ok_and(|s| {
                            s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                        });
                        let is_m = info
                            .PlaybackType()
                            .and_then(|r| r.Value())
                            .is_ok_and(|pt| pt == MediaPlaybackType::Music);
                        (st, is_m)
                    })
                    .unwrap_or((false, false));
                if is_music_app(&aumid) || pt_music {
                    if playing {
                        return Some(sess);
                    }
                    if fallback.is_none() {
                        fallback = Some(sess);
                    }
                }
            }
        }
        if fallback.is_some() {
            return fallback;
        }
    }
    current
}

fn read_scaled_cover_data_url(
    session: &GlobalSystemMediaTransportControlsSession,
    expected_title: &str,
    expected_artist: Option<&str>,
) -> Option<String> {
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let actual_title = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
    if actual_title != expected_title {
        return None;
    }
    if let Some(exp_artist) = expected_artist {
        let actual_artist = props
            .Artist()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        if actual_artist != exp_artist {
            return None;
        }
    }
    let thumb = props.Thumbnail().ok()?;
    let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
    let orig_size = stream.Size().unwrap_or(0);
    if orig_size == 0 || orig_size as usize > MAX_COVER_BYTES {
        return None;
    }

    // Downscale via WinRT imaging to <= 128x128 JPEG to keep IPC payloads small (~8-15 KB).
    let scaled_bytes: Option<(Vec<u8>, &'static str)> = (|| {
        let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
        let pw = decoder.PixelWidth().ok()?;
        let ph = decoder.PixelHeight().ok()?;
        if pw == 0 || ph == 0 {
            return None;
        }
        let max_side = pw.max(ph);
        let (tw, th) = if max_side > THUMB_MAX_DIM {
            let ratio = THUMB_MAX_DIM as f32 / max_side as f32;
            (
                ((pw as f32 * ratio).round() as u32).max(1),
                ((ph as f32 * ratio).round() as u32).max(1),
            )
        } else {
            (pw, ph)
        };
        let transform = BitmapTransform::new().ok()?;
        transform.SetScaledWidth(tw).ok()?;
        transform.SetScaledHeight(th).ok()?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant).ok()?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                windows::Graphics::Imaging::BitmapPixelFormat::Bgra8,
                windows::Graphics::Imaging::BitmapAlphaMode::Ignore,
                &transform,
                windows::Graphics::Imaging::ExifOrientationMode::RespectExifOrientation,
                windows::Graphics::Imaging::ColorManagementMode::DoNotColorManage,
            )
            .ok()?
            .get()
            .ok()?;
        let pixel_bytes = pixels.DetachPixelData().ok()?;
        let out_stream = InMemoryRandomAccessStream::new().ok()?;
        let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId().ok()?, &out_stream)
            .ok()?
            .get()
            .ok()?;
        encoder.SetPixelData(
            windows::Graphics::Imaging::BitmapPixelFormat::Bgra8,
            windows::Graphics::Imaging::BitmapAlphaMode::Ignore,
            tw,
            th,
            96.0,
            96.0,
            &pixel_bytes,
        ).ok()?;
        encoder.FlushAsync().ok()?.get().ok()?;
        let out_size = out_stream.Size().ok()? as u32;
        if out_size == 0 || out_size > 256 * 1024 {
            return None;
        }
        out_stream.Seek(0).ok()?;
        let reader = DataReader::CreateDataReader(&out_stream).ok()?;
        let loaded = reader.LoadAsync(out_size).ok()?.get().ok()?;
        let mut buf = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut buf).ok()?;
        Some((buf, "image/jpeg"))
    })();

    let (bytes, mime) = match scaled_bytes {
        Some(pair) => pair,
        None => {
            // Fallback: read raw stream bytes if already reasonably sized.
            if orig_size > 256 * 1024 {
                return None;
            }
            stream.Seek(0).ok()?;
            let reader = DataReader::CreateDataReader(&stream).ok()?;
            let loaded = reader.LoadAsync(orig_size as u32).ok()?.get().ok()?;
            let mut buf = vec![0u8; loaded as usize];
            reader.ReadBytes(&mut buf).ok()?;
            let ct = stream
                .ContentType()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            let mime = if ct.contains("jpeg") || ct.contains("jpg") {
                "image/jpeg"
            } else if ct.contains("webp") {
                "image/webp"
            } else {
                "image/png"
            };
            (buf, mime)
        }
    };

    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{mime};base64,{b64}"))
}

struct FallbackClock {
    track_key: String,
    started_at_ms: u64,
    accumulated_secs: f64,
    last_playing_tick_ms: Option<u64>,
    zero_pos_since_ms: Option<u64>,
}

impl Default for FallbackClock {
    fn default() -> Self {
        Self {
            track_key: String::new(),
            started_at_ms: 0,
            accumulated_secs: 0.0,
            last_playing_tick_ms: None,
            zero_pos_since_ms: None,
        }
    }
}

impl FallbackClock {
    fn reset(&mut self, track_key: &str, now_ms: u64) {
        self.track_key = track_key.to_string();
        self.started_at_ms = now_ms;
        self.accumulated_secs = 0.0;
        self.last_playing_tick_ms = None;
        self.zero_pos_since_ms = None;
    }

    fn advance(&mut self, playing: bool, now_ms: u64) -> f64 {
        if playing {
            if let Some(prev) = self.last_playing_tick_ms {
                let dt = now_ms.saturating_sub(prev) as f64 / 1000.0;
                self.accumulated_secs += dt.clamp(0.0, 5.0);
            }
            self.last_playing_tick_ms = Some(now_ms);
        } else {
            self.last_playing_tick_ms = None;
        }
        self.accumulated_secs
    }
}

fn read_snapshot(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    policy: &str,
    cached_cover: &mut (String, Option<String>),
    fb_clock: &mut FallbackClock,
    prev_sample: &mut Option<PrevSample>,
) -> SmtcSnapshot {
    let Some(session) = pick_session(manager, policy) else {
        fb_clock.reset("", now_unix_ms());
        *prev_sample = None;
        return SmtcSnapshot::default();
    };

    let source_app = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();

    let (playback_status, playback_type_opt) = match session.GetPlaybackInfo() {
        Ok(info) => {
            let st = match info.PlaybackStatus() {
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing) => "playing",
                Ok(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused) => "paused",
                _ => "stopped",
            };
            let pt = info.PlaybackType().and_then(|r| r.Value()).ok();
            (st.to_string(), pt)
        }
        Err(_) => ("stopped".to_string(), None),
    };

    let is_video = playback_type_opt == Some(MediaPlaybackType::Video);
    let is_music = !is_video
        && (playback_type_opt == Some(MediaPlaybackType::Music) || is_music_app(&source_app));

    let (mut title, mut artist, album) = match session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
        Ok(props) => (
            props.Title().map(|s| s.to_string_lossy()).unwrap_or_default(),
            props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default(),
            props
                .AlbumTitle()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default(),
        ),
        Err(_) => (String::new(), String::new(), String::new()),
    };

    let raw_title = title.clone();
    let raw_artist = artist.clone();

    let now_ms = now_unix_ms();
    let (raw_pos, raw_end, raw_updated_ms, has_raw_pos) = match session.GetTimelineProperties() {
        Ok(tl) => {
            let pos_opt = tl.Position().map(|d| ticks_to_secs(d.Duration)).ok();
            let end = tl.EndTime().map(|d| ticks_to_secs(d.Duration)).unwrap_or(0.0);
            let updated = tl
                .LastUpdatedTime()
                .ok()
                .and_then(|dt| filetime_ticks_to_unix_ms(dt.UniversalTime))
                .unwrap_or(0);
            (pos_opt.unwrap_or(0.0), end, updated, pos_opt)
        }
        Err(_) => (0.0, 0.0, 0, None),
    };

    let is_playing = playback_status == "playing";
    let is_any_listen = is_any_listen_app(&source_app);
    let any_listen_same = if is_any_listen {
        prev_sample.as_ref().is_some_and(|prev| {
            PrevSample::restore_any_listen_track(
                &source_app,
                &mut title,
                &mut artist,
                &album,
                raw_end,
                is_video,
                is_playing,
                has_raw_pos,
                raw_updated_ms,
                prev,
            )
        })
    } else {
        false
    };

    let track_key = if title.trim().is_empty() {
        String::new()
    } else {
        build_track_key(&title, &artist, raw_end)
    };

    if any_listen_same && !track_key.is_empty() && cached_cover.0 != track_key && cached_cover.1.is_some() {
        cached_cover.0 = track_key.clone();
    }

    if track_key != fb_clock.track_key {
        fb_clock.reset(&track_key, now_ms);
    }

    let continued_pos = prev_sample.as_ref().and_then(|prev| {
        PrevSample::continue_timeline(
            &source_app,
            &title,
            &artist,
            &album,
            raw_end,
            is_music,
            has_raw_pos,
            raw_updated_ms,
            now_ms,
            prev,
        )
    });

    let (position_secs, duration_secs, position_updated_at_ms, timeline_mode) =
        if let Some(pos) = continued_pos {
            fb_clock.accumulated_secs = pos;
            fb_clock.last_playing_tick_ms = is_playing.then_some(now_ms);
            (pos, raw_end, now_ms, MediaTimelineMode::SmtcSynced)
        } else if raw_end > 1.0 && raw_updated_ms > 0 {
            if is_playing && raw_pos <= 0.001 {
                let since = *fb_clock.zero_pos_since_ms.get_or_insert(now_ms);
                if now_ms.saturating_sub(since) >= 2200 && now_ms.saturating_sub(raw_updated_ms) >= 2200 {
                    let fb_pos = fb_clock.advance(true, now_ms);
                    (fb_pos.min(raw_end), raw_end, now_ms, MediaTimelineMode::LocalFallback)
                } else {
                    fb_clock.accumulated_secs = raw_pos;
                    fb_clock.last_playing_tick_ms = is_playing.then_some(now_ms);
                    (raw_pos, raw_end, raw_updated_ms, MediaTimelineMode::SmtcSynced)
                }
            } else {
                fb_clock.zero_pos_since_ms = None;
                fb_clock.accumulated_secs = raw_pos;
                fb_clock.last_playing_tick_ms = is_playing.then_some(now_ms);
                (raw_pos, raw_end, raw_updated_ms, MediaTimelineMode::SmtcSynced)
            }
        } else {
            let fb_pos = fb_clock.advance(is_playing, now_ms);
            (fb_pos, raw_end, now_ms, MediaTimelineMode::LocalFallback)
        };

    let cover_data_url = if !track_key.is_empty() && cached_cover.0 == track_key {
        cached_cover.1.clone()
    } else if !track_key.is_empty() {
        let fetched = read_scaled_cover_data_url(
            &session,
            &raw_title,
            is_any_listen.then_some(raw_artist.as_str()),
        );
        *cached_cover = (track_key.clone(), fetched.clone());
        fetched
    } else {
        None
    };

    *prev_sample = Some(PrevSample {
        source_app: source_app.clone(),
        title: title.clone(),
        artist: artist.clone(),
        album: album.clone(),
        duration_secs,
        is_music,
        is_video,
        playing: is_playing,
        raw_pos: has_raw_pos,
        raw_updated_ms,
        sampled_at_ms: now_ms,
        position_secs,
    });

    SmtcSnapshot {
        has_session: true,
        track_key,
        title,
        artist,
        album,
        source_app,
        playback_status,
        is_music,
        is_video,
        cover_data_url,
        position_secs,
        duration_secs,
        position_updated_at_ms,
        timeline_mode,
    }
}

fn execute_action(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    policy: &str,
    action: &SmtcAction,
) {
    let Some(session) = pick_session(manager, policy) else {
        return;
    };
    match action {
        SmtcAction::PlayPause => {
            if let Ok(op) = session.TryTogglePlayPauseAsync() {
                let _ = op.get();
            }
        }
        SmtcAction::Next => {
            if let Ok(op) = session.TrySkipNextAsync() {
                let _ = op.get();
            }
        }
        SmtcAction::Previous => {
            if let Ok(op) = session.TrySkipPreviousAsync() {
                let _ = op.get();
            }
        }
        SmtcAction::Seek(secs) => {
            let ticks = ((*secs).max(0.0) * 10_000_000.0).round() as i64;
            if let Ok(op) = session.TryChangePlaybackPositionAsync(ticks) {
                let _ = op.get();
            }
        }
        SmtcAction::SetPolicy(_) => {}
    }
}

/// Runs a dedicated SMTC polling + control loop on a blocking OS thread with WinRT MTA.
/// Exits cleanly when `stop` flag turns true or `action_rx` closes.
pub fn run_smtc_thread(
    initial_policy: String,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    mut action_rx: mpsc::UnboundedReceiver<SmtcAction>,
    snap_tx: mpsc::UnboundedSender<SmtcSnapshot>,
) {
    let _winrt = match WinRtGuard::init() {
        Ok(g) => g,
        Err(_) => return,
    };
    let manager = match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .and_then(|op| op.get())
    {
        Ok(m) => m,
        Err(_) => return,
    };

    let mut policy = initial_policy;
    let mut cached_cover: (String, Option<String>) = (String::new(), None);
    let mut fb_clock = FallbackClock::default();
    let mut prev_sample: Option<PrevSample> = None;
    let mut last_sig = String::new();

    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let mut force_emit = false;
        while let Ok(action) = action_rx.try_recv() {
            match action {
                SmtcAction::SetPolicy(next) => {
                    policy = next;
                    cached_cover.0.clear();
                    prev_sample = None;
                    force_emit = true;
                }
                other => {
                    execute_action(&manager, &policy, &other);
                    force_emit = true;
                    std::thread::sleep(std::time::Duration::from_millis(80));
                }
            }
        }

        let snap = read_snapshot(
            &manager,
            &policy,
            &mut cached_cover,
            &mut fb_clock,
            &mut prev_sample,
        );
        let sig = format!(
            "{}|{}|{}|{}|{:.1}|{:.1}|{}|{:?}",
            snap.has_session,
            snap.track_key,
            snap.playback_status,
            snap.source_app,
            snap.position_secs,
            snap.duration_secs,
            snap.position_updated_at_ms,
            snap.timeline_mode
        );

        if force_emit || sig != last_sig {
            last_sig = sig;
            if snap_tx.send(snap).is_err() {
                break;
            }
        }

        std::thread::sleep(std::time::Duration::from_millis(450));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_popular_music_players() {
        for app in [
            "Spotify.exe",
            "cloudmusic.exe",
            "QQMusic.exe",
            "SodaMusic.exe",
            "qishui.exe",
            "KuGou.exe",
            "kwmusic.exe",
            "bodian_pc.exe",
            "cn.toside.anylisten.desktop",
            "BillyPro.exe",
            "lx-music-desktop.exe",
            "AppleMusic.exe",
            "YesPlayMusic.exe",
            "MusicBee.exe",
            "foobar2000.exe",
            "AIMP.exe",
            "SaltPlayer.exe",
            "migu.exe",
        ] {
            assert!(is_music_app(app), "expected music app: {app}");
        }
    }

    #[test]
    fn any_listen_restores_track_and_invalidates_on_song_change() {
        let prev = PrevSample {
            source_app: "cn.toside.anylisten.desktop".into(),
            title: "测试曲目".into(),
            artist: "测试歌手".into(),
            album: "专辑".into(),
            duration_secs: 180.0,
            is_music: true,
            is_video: false,
            playing: true,
            raw_pos: Some(30.0),
            raw_updated_ms: 100,
            sampled_at_ms: 1000,
            position_secs: 30.0,
        };
        let mut t = "rolling lyric line".to_string();
        let mut a = "测试曲目 - 测试歌手".to_string();
        assert!(PrevSample::restore_any_listen_track(
            "cn.toside.anylisten.desktop",
            &mut t,
            &mut a,
            "专辑",
            180.0,
            false,
            true,
            Some(30.0),
            100,
            &prev
        ));
        assert_eq!(t, "测试曲目");
        assert_eq!(a, "测试歌手");

        let mut next_t = "...".to_string();
        let mut next_a = "另一首歌 - 测试歌手".to_string();
        assert!(!PrevSample::restore_any_listen_track(
            "cn.toside.anylisten.desktop",
            &mut next_t,
            &mut next_a,
            "专辑",
            180.0,
            false,
            true,
            Some(30.0),
            100,
            &prev
        ));
    }

    #[test]
    fn pause_freezes_timeline_and_seek_updates_immediately() {
        let prev_paused = PrevSample {
            source_app: "Spotify.exe".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Alb".into(),
            duration_secs: 200.0,
            is_music: true,
            is_video: false,
            playing: false,
            raw_pos: Some(40.0),
            raw_updated_ms: 5000,
            sampled_at_ms: 6000,
            position_secs: 42.5,
        };
        // Same raw_pos & paused -> stays at 42.5
        assert_eq!(
            PrevSample::continue_timeline(
                "Spotify.exe",
                "Song",
                "Artist",
                "Alb",
                200.0,
                true,
                Some(40.0),
                5000,
                16000,
                &prev_paused
            ),
            Some(42.5)
        );
        // Seeked raw_pos -> jumps to 95.0
        assert_eq!(
            PrevSample::continue_timeline(
                "Spotify.exe",
                "Song",
                "Artist",
                "Alb",
                200.0,
                true,
                Some(95.0),
                5000,
                16000,
                &prev_paused
            ),
            Some(95.0)
        );
        // Playing advances smoothly
        let prev_playing = PrevSample {
            playing: true,
            ..prev_paused
        };
        assert_eq!(
            PrevSample::continue_timeline(
                "Spotify.exe",
                "Song",
                "Artist",
                "Alb",
                200.0,
                true,
                Some(40.0),
                5000,
                8000,
                &prev_playing
            ),
            Some(44.5)
        );
    }
}
