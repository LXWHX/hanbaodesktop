#![cfg(windows)]

use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
const MAX_THUMBNAIL_BYTES: usize = 4 * 1024 * 1024;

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

fn ticks_to_secs(ticks: i64) -> f64 {
    ticks as f64 / 10_000_000.0
}

fn format_last_updated(universal_time: i64) -> String {
    if universal_time <= 0 {
        return format!("raw={universal_time} (unset)");
    }
    if universal_time < UNIX_EPOCH_TICKS {
        return format!("raw={universal_time} (before unix epoch)");
    }
    let unix_ticks = universal_time - UNIX_EPOCH_TICKS;
    let unix_ms = unix_ticks / 10_000;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let age_ms = now_ms - unix_ms;
    format!("raw={universal_time} unix_ms={unix_ms} age_ms={age_ms}")
}

fn detect_image_format(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "PNG".to_string()
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "JPEG".to_string()
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "WEBP".to_string()
    } else if bytes.starts_with(b"BM") {
        "BMP".to_string()
    } else {
        let preview: Vec<String> = bytes
            .iter()
            .take(12)
            .map(|b| format!("{b:02X}"))
            .collect();
        format!("UNKNOWN(first_bytes={})", preview.join(" "))
    }
}

fn print_thumbnail_info(session: &GlobalSystemMediaTransportControlsSession) {
    let props = match session.TryGetMediaPropertiesAsync() {
        Ok(op) => match op.get() {
            Ok(p) => p,
            Err(err) => {
                println!("  Thumbnail: <media props error: {err}>");
                return;
            }
        },
        Err(err) => {
            println!("  Thumbnail: <media props request error: {err}>");
            return;
        }
    };

    let thumb_ref = match props.Thumbnail() {
        Ok(t) => t,
        Err(_) => {
            println!("  Thumbnail: <none>");
            return;
        }
    };

    let stream = match thumb_ref.OpenReadAsync().and_then(|op| op.get()) {
        Ok(s) => s,
        Err(err) => {
            println!("  Thumbnail: <OpenReadAsync error: {err}>");
            return;
        }
    };

    let content_type = stream
        .ContentType()
        .map(|s| s.to_string_lossy())
        .unwrap_or_else(|_| "<unknown>".to_string());
    let size = stream.Size().unwrap_or(0);
    let to_read = usize::min(size as usize, MAX_THUMBNAIL_BYTES);

    let format_desc = if to_read == 0 {
        "empty".to_string()
    } else {
        match DataReader::CreateDataReader(&stream) {
            Ok(reader) => match reader.LoadAsync(to_read as u32).and_then(|op| op.get()) {
                Ok(loaded) => {
                    let mut buf = vec![0u8; loaded as usize];
                    match reader.ReadBytes(&mut buf) {
                        Ok(()) => detect_image_format(&buf),
                        Err(err) => format!("<ReadBytes error: {err}>"),
                    }
                }
                Err(err) => format!("<LoadAsync error: {err}>"),
            },
            Err(err) => format!("<CreateDataReader error: {err}>"),
        }
    };

    println!(
        "  Thumbnail: content_type={content_type:?} size={size} bytes (read={to_read}) magic={format_desc}"
    );
}

#[test]
#[ignore = "Manual local SMTC probe; run with -- --ignored --nocapture"]
fn probe_local_smtc_sessions() {
    let _winrt = WinRtGuard::init().expect("initialize WinRT MTA");

    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .expect("request SMTC session manager")
        .get()
        .expect("await SMTC session manager");

    match manager.GetCurrentSession() {
        Ok(current) => {
            let id = current
                .SourceAppUserModelId()
                .map(|s| s.to_string_lossy())
                .unwrap_or_else(|e| format!("<error: {e}>"));
            println!("CurrentSession SourceAppUserModelId: {id}");
        }
        Err(err) => {
            println!("CurrentSession: <none> ({err})");
        }
    }

    let sessions = manager.GetSessions().expect("get SMTC sessions");
    let count = sessions.Size().expect("get session count");
    println!("Total SMTC sessions: {count}");

    for idx in 0..count {
        println!("\n=== Session #{idx} ===");
        let session = match sessions.GetAt(idx) {
            Ok(s) => s,
            Err(err) => {
                println!("  <GetAt error: {err}>");
                continue;
            }
        };

        let aumid = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_else(|e| format!("<error: {e}>"));
        println!("  SourceAppUserModelId: {aumid}");

        match session.GetPlaybackInfo() {
            Ok(info) => {
                let status = info
                    .PlaybackStatus()
                    .map(|s| format!("{s:?}"))
                    .unwrap_or_else(|e| format!("<error: {e}>"));
                let playback_type = info
                    .PlaybackType()
                    .and_then(|r| r.Value())
                    .map(|t| format!("{t:?}"))
                    .unwrap_or_else(|_| "<unset>".to_string());
                println!("  PlaybackStatus: {status}");
                println!("  PlaybackType:   {playback_type}");
                match info.Controls() {
                    Ok(ctrl) => {
                        let play = ctrl.IsPlayEnabled().unwrap_or(false);
                        let pause = ctrl.IsPauseEnabled().unwrap_or(false);
                        let next = ctrl.IsNextEnabled().unwrap_or(false);
                        let prev = ctrl.IsPreviousEnabled().unwrap_or(false);
                        let seek = ctrl.IsPlaybackPositionEnabled().unwrap_or(false);
                        println!(
                            "  Controls: play={play} pause={pause} next={next} prev={prev} position={seek}"
                        );
                    }
                    Err(err) => println!("  Controls: <error: {err}>"),
                }
            }
            Err(err) => println!("  PlaybackInfo: <error: {err}>"),
        }

        match session
            .TryGetMediaPropertiesAsync()
            .and_then(|op| op.get())
        {
            Ok(props) => {
                let title = props
                    .Title()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let artist = props
                    .Artist()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let album_title = props
                    .AlbumTitle()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let album_artist = props
                    .AlbumArtist()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let subtitle = props
                    .Subtitle()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let track_number = props.TrackNumber().unwrap_or(0);
                println!("  Title:        {title:?}");
                println!("  Artist:       {artist:?}");
                println!("  AlbumTitle:   {album_title:?}");
                println!("  AlbumArtist:  {album_artist:?}");
                println!("  Subtitle:     {subtitle:?}");
                println!("  TrackNumber:  {track_number}");
            }
            Err(err) => println!("  MediaProperties: <error: {err}>"),
        }

        print_thumbnail_info(&session);

        for sample in 0..3 {
            if sample > 0 {
                std::thread::sleep(Duration::from_secs(1));
            }
            match session.GetTimelineProperties() {
                Ok(tl) => {
                    let start = tl.StartTime().map(|d| ticks_to_secs(d.Duration)).unwrap_or(f64::NAN);
                    let end = tl.EndTime().map(|d| ticks_to_secs(d.Duration)).unwrap_or(f64::NAN);
                    let pos = tl.Position().map(|d| ticks_to_secs(d.Duration)).unwrap_or(f64::NAN);
                    let min_seek = tl.MinSeekTime().map(|d| ticks_to_secs(d.Duration)).unwrap_or(f64::NAN);
                    let max_seek = tl.MaxSeekTime().map(|d| ticks_to_secs(d.Duration)).unwrap_or(f64::NAN);
                    let last_updated = tl
                        .LastUpdatedTime()
                        .map(|dt| format_last_updated(dt.UniversalTime))
                        .unwrap_or_else(|e| format!("<error: {e}>"));
                    println!(
                        "  Timeline[{sample}]: start={start:.3}s end={end:.3}s pos={pos:.3}s min_seek={min_seek:.3}s max_seek={max_seek:.3}s last_updated=({last_updated})"
                    );
                }
                Err(err) => println!("  Timeline[{sample}]: <error: {err}>"),
            }
        }
    }
}
