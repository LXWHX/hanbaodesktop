//! Privacy-preserving system audio activity meter via Win32 WASAPI.
//!
//! Polls `IAudioMeterInformation::GetPeakValue()` on the default render endpoint
//! to detect whether the system is currently outputting audible sound.
//! Never records audio samples, never reads buffers, and never queries app names.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

#[cfg(windows)]
mod imp {
    use super::*;
    use std::thread::JoinHandle;
    use std::time::Duration;
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    const POLL_INTERVAL: Duration = Duration::from_millis(200);

    pub struct AudioActivityHandle {
        peak_bits: Arc<AtomicU32>,
        stop_flag: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl AudioActivityHandle {
        pub fn start() -> Result<Self, String> {
            let peak_bits = Arc::new(AtomicU32::new(0.0_f32.to_bits()));
            let stop_flag = Arc::new(AtomicBool::new(false));
            let peak_bg = peak_bits.clone();
            let stop_bg = stop_flag.clone();

            let thread = std::thread::Builder::new()
                .name("hanbao-audio-meter".to_string())
                .spawn(move || unsafe {
                    let com_hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let should_uninit = com_hr.is_ok();

                    let mut enumerator: Option<IMMDeviceEnumerator> = None;
                    let mut meter: Option<IAudioMeterInformation> = None;

                    while !stop_bg.load(Ordering::Acquire) {
                        if meter.is_none() {
                            if enumerator.is_none() {
                                enumerator =
                                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
                            }
                            if let Some(en) = enumerator.as_ref() {
                                if let Ok(device) = en.GetDefaultAudioEndpoint(eRender, eConsole) {
                                    meter = device
                                        .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                                        .ok();
                                }
                            }
                        }

                        if let Some(m) = meter.as_ref() {
                            match m.GetPeakValue() {
                                Ok(raw) => {
                                    let clamped = if raw.is_finite() {
                                        raw.clamp(0.0, 1.0)
                                    } else {
                                        0.0
                                    };
                                    peak_bg.store(clamped.to_bits(), Ordering::Release);
                                }
                                Err(_) => {
                                    // Endpoint changed or became unavailable; drop and re-acquire next tick.
                                    meter = None;
                                    peak_bg.store(0.0_f32.to_bits(), Ordering::Release);
                                }
                            }
                        } else {
                            peak_bg.store(0.0_f32.to_bits(), Ordering::Release);
                        }

                        std::thread::sleep(POLL_INTERVAL);
                    }

                    drop(meter);
                    drop(enumerator);
                    if should_uninit {
                        CoUninitialize();
                    }
                })
                .map_err(|e| format!("failed to spawn audio meter thread: {e}"))?;

            Ok(Self {
                peak_bits,
                stop_flag,
                thread: Some(thread),
            })
        }

        pub fn read_peak(&self) -> f32 {
            let val = f32::from_bits(self.peak_bits.load(Ordering::Acquire));
            if val.is_finite() {
                val.clamp(0.0, 1.0)
            } else {
                0.0
            }
        }

        pub fn stop(&mut self) {
            self.stop_flag.store(true, Ordering::Release);
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }

    impl Drop for AudioActivityHandle {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct AudioActivityHandle;

    impl AudioActivityHandle {
        pub fn start() -> Result<Self, String> {
            Ok(Self)
        }

        pub fn read_peak(&self) -> f32 {
            0.0
        }

        pub fn stop(&mut self) {}
    }
}

pub use imp::AudioActivityHandle;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_activity_handle_starts_and_reads_in_range() {
        let mut handle = AudioActivityHandle::start().expect("audio handle should start");
        let peak = handle.read_peak();
        assert!(peak.is_finite() && (0.0..=1.0).contains(&peak));
        handle.stop();
    }
}
