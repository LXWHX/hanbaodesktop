use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Foundation::{AsyncStatus, IAsyncOperation};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::core::RuntimeType;

#[derive(Debug, Clone)]
pub struct RawBatterySample {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub percent: u8,
    pub charging: bool,
    pub connected: bool,
    pub source: String,
    pub native_est_mins: Option<u32>,
    /// Higher priority wins during cross-provider deduplication.
    pub priority: u8,
}

pub struct ComApartment;
impl ComApartment {
    pub fn new() -> Option<Self> {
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

pub fn wait_async<T: RuntimeType + 'static>(
    op: windows::core::Result<IAsyncOperation<T>>,
    abort: &AtomicBool,
) -> Option<T> {
    let op = op.ok()?;
    let started = Instant::now();
    loop {
        if abort.load(Ordering::Relaxed) || started.elapsed() > Duration::from_secs(3) {
            let _ = op.Cancel();
            return None;
        }
        match op.Status().ok()? {
            AsyncStatus::Completed => return op.GetResults().ok(),
            AsyncStatus::Started => std::thread::sleep(Duration::from_millis(35)),
            _ => return None,
        }
    }
}

pub fn classify_device_kind(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.contains("airpods")
        || lower.contains("buds")
        || lower.contains("earbuds")
        || lower.contains("earphone")
        || lower.contains("freeclip")
        || lower.contains("wf-")
        || lower.contains("tws")
    {
        "earbuds"
    } else if lower.contains("headphone")
        || lower.contains("headset")
        || lower.contains("wh-")
        || lower.contains("arctis")
        || lower.contains("blackshark")
        || lower.contains("barracuda")
        || lower.contains("cloud")
        || lower.contains("inzone")
        || lower.contains("g733")
        || lower.contains("g535")
        || lower.contains("g533")
        || lower.contains("g935")
        || lower.contains("g pro x")
        || lower.contains("耳机")
    {
        "headphones"
    } else if lower.contains("mouse")
        || lower.contains("鼠标")
        || lower.contains("superlight")
        || lower.contains("g pro")
        || lower.contains("g304")
        || lower.contains("g305")
        || lower.contains("g502")
        || lower.contains("g903")
        || lower.contains("g703")
        || lower.contains("mx master")
        || lower.contains("mx anywhere")
        || lower.contains("mx vertical")
        || lower.contains("lift")
        || lower.contains("pebble")
        || lower.contains("viper")
        || lower.contains("deathadder")
        || lower.contains("basilisk")
        || lower.contains("orochi")
        || lower.contains("naga")
        || lower.contains("cobra")
    {
        "mouse"
    } else if lower.contains("keyboard")
        || lower.contains("键盘")
        || lower.contains("keychron")
        || lower.contains("nuphy")
        || lower.contains("lofree")
        || lower.contains("hhkb")
        || lower.contains("mx keys")
        || lower.contains("mx mechanical")
        || lower.contains("g915")
        || lower.contains("g715")
        || lower.contains("blackwidow")
        || lower.contains("deathstalker")
    {
        "keyboard"
    } else if lower.contains("gamepad")
        || lower.contains("controller")
        || lower.contains("dualsense")
        || lower.contains("dualshock")
        || lower.contains("xbox")
        || lower.contains("8bitdo")
        || lower.contains("gamesir")
        || lower.contains("flydigi")
        || lower.contains("vader")
        || lower.contains("手柄")
    {
        "gamepad"
    } else if lower.contains("watch") || lower.contains("band") || lower.contains("手环") {
        "watch"
    } else if lower.contains("speaker") || lower.contains("音箱") {
        "speaker"
    } else {
        "other"
    }
}
