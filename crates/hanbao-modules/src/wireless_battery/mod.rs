pub mod hid_win32;
pub mod provider_aw610m;
pub mod provider_bluetooth;
pub mod provider_compx_atk;
pub mod provider_logitech;
pub mod provider_mchose;
pub mod provider_playstation;
pub mod provider_razer;
pub mod provider_xinput;
pub mod types;
pub mod usb_receivers;

use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use hanbao_core::{
    BatteryHistorySampleDto, ModuleCategory, ModuleManifest, WirelessBatteryDevice,
    WirelessBatteryPayload,
};
use hanbao_storage::HistoryDb;
use hid_win32::enumerate_hid_devices;
use provider_aw610m::probe_aw610m;
use provider_bluetooth::probe_bluetooth_and_pnp;
use provider_compx_atk::CompxAtkProvider;
use provider_logitech::LogitechProvider;
use provider_mchose::MchoseProvider;
use provider_playstation::probe_playstation;
use provider_razer::probe_razer;
use provider_xinput::probe_xinput;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info};
use types::{ComApartment, RawBatterySample};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

pub struct WirelessBatteryModule {
    wake: Arc<Notify>,
    low_threshold: Arc<AtomicU8>,
}

impl WirelessBatteryModule {
    pub fn new() -> Self {
        Self {
            wake: Arc::new(Notify::new()),
            low_threshold: Arc::new(AtomicU8::new(20)),
        }
    }

    pub fn trigger_refresh(&self) {
        self.wake.notify_one();
    }

    pub fn set_low_threshold(&self, pct: u8) {
        self.low_threshold.store(pct.clamp(5, 50), Ordering::Relaxed);
    }
}

impl Default for WirelessBatteryModule {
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

fn read_system_battery() -> Option<RawBatterySample> {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return None;
    }
    // 128 = no system battery (desktop PC without UPS)
    if (status.BatteryFlag & 128) != 0 || status.BatteryLifePercent > 100 {
        return None;
    }
    let charging = status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0;
    let est_mins = if !charging && status.BatteryLifeTime != u32::MAX && status.BatteryLifeTime > 0 {
        Some((status.BatteryLifeTime / 60).max(1))
    } else {
        None
    };
    Some(RawBatterySample {
        id: "system:primary".to_string(),
        name: "本机电池".to_string(),
        kind: "laptop".to_string(),
        percent: status.BatteryLifePercent,
        charging,
        connected: true,
        source: "ACPI".to_string(),
        native_est_mins: est_mins,
        priority: 40,
    })
}

fn normalize_name_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn deduplicate_samples(raw: Vec<RawBatterySample>) -> Vec<RawBatterySample> {
    let mut by_id: HashMap<String, RawBatterySample> = HashMap::new();
    for sample in raw {
        match by_id.get(&sample.id) {
            Some(existing) if existing.priority >= sample.priority => {}
            _ => {
                by_id.insert(sample.id.clone(), sample);
            }
        }
    }

    let mut by_name: HashMap<String, RawBatterySample> = HashMap::new();
    let mut anonymous: Vec<RawBatterySample> = Vec::new();
    for sample in by_id.into_values() {
        let key = format!("{}:{}", sample.kind, normalize_name_key(&sample.name));
        if key.ends_with(':') {
            anonymous.push(sample);
            continue;
        }
        match by_name.get(&key) {
            Some(existing) if existing.priority >= sample.priority => {}
            _ => {
                by_name.insert(key, sample);
            }
        }
    }

    let mut out: Vec<RawBatterySample> = by_name.into_values().chain(anonymous).collect();
    out.sort_by(|a, b| {
        let a_sys = a.id.starts_with("system:");
        let b_sys = b.id.starts_with("system:");
        a_sys
            .cmp(&b_sys)
            .then_with(|| b.priority.cmp(&a.priority))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn probe_all_batteries(
    logi: &mut LogitechProvider,
    mchose: &mut MchoseProvider,
    compx_atk: &mut CompxAtkProvider,
    abort: &AtomicBool,
) -> Vec<RawBatterySample> {
    let _com = ComApartment::new();
    let hid_devices = enumerate_hid_devices();

    let mut all = Vec::new();
    all.extend(logi.probe(&hid_devices, abort));
    if !abort.load(Ordering::Relaxed) {
        all.extend(mchose.probe(&hid_devices, abort));
    }
    if !abort.load(Ordering::Relaxed) {
        all.extend(compx_atk.probe(&hid_devices, abort));
    }
    if !abort.load(Ordering::Relaxed) {
        all.extend(probe_razer(&hid_devices, abort));
    }
    if !abort.load(Ordering::Relaxed) {
        all.extend(probe_playstation(&hid_devices, abort));
    }
    if !abort.load(Ordering::Relaxed) {
        all.extend(probe_aw610m(&hid_devices, abort));
    }
    if !abort.load(Ordering::Relaxed) {
        all.extend(probe_xinput());
    }
    if !abort.load(Ordering::Relaxed) {
        all.extend(probe_bluetooth_and_pnp(abort));
    }
    if let Some(sys) = read_system_battery() {
        all.push(sys);
    }

    deduplicate_samples(all)
}

fn enrich_and_record(db: Option<&HistoryDb>, raw: Vec<RawBatterySample>) -> WirelessBatteryPayload {
    let ts_ms = now_ms();
    let mut devices = Vec::with_capacity(raw.len());
    for item in raw {
        let mut history_dto = Vec::new();
        let mut est_mins = item.native_est_mins;

        if let Some(db) = db {
            let _ = db.record_battery_sample(
                ts_ms as i64,
                &item.id,
                &item.name,
                item.percent,
                item.charging,
                &item.source,
            );
            if let Ok(pts) = db.query_battery_history(&item.id, 24) {
                if est_mins.is_none() {
                    est_mins =
                        HistoryDb::estimate_remaining_minutes(&pts, item.percent, item.charging);
                }
                history_dto = pts
                    .into_iter()
                    .map(|p| BatteryHistorySampleDto {
                        ts_ms: p.ts_ms,
                        percent: p.percent,
                        charging: p.charging,
                    })
                    .collect();
            }
        }

        devices.push(WirelessBatteryDevice {
            id: item.id,
            name: item.name,
            kind: item.kind,
            percent: item.percent,
            charging: item.charging,
            connected: item.connected,
            source: item.source,
            estimated_minutes_left: est_mins,
            history: history_dto,
        });
    }

    WirelessBatteryPayload {
        devices,
        updated_at_ms: ts_ms,
    }
}

impl Module for WirelessBatteryModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "wireless-battery".to_string(),
            name: "无线设备电量".to_string(),
            description: "监听蓝牙/BLE/PnP、罗技 HID++、雷蛇、Alienware、迈从/ATK/CompX、2.4G 接收器与 Xbox/PS 手柄外设及系统电池电量".to_string(),
            category: ModuleCategory::System,
            icon: "battery".to_string(),
            default_enabled: false,
            requires_permissions: vec!["bluetooth".to_string()],
            phase: "Phase 1".to_string(),
            coming_soon: false,
            overhead_hint: "15s 多协议扫描 · 含续航历史".to_string(),
        }
    }

    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let interval_secs = settings
            .get("interval_secs")
            .and_then(|v| v.as_u64())
            .unwrap_or(15)
            .clamp(5, 120);
        let wake = self.wake.clone();
        let low_threshold = self.low_threshold.clone();

        Box::pin(async move {
            let abort_flag = Arc::new(AtomicBool::new(false));
            let providers_state = Arc::new(std::sync::Mutex::new((
                LogitechProvider::new(),
                MchoseProvider::new(),
                CompxAtkProvider::new(),
            )));
            let mut prev_sys_charging: Option<bool> = None;
            let mut prev_sys_full = false;
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_secs));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            info!("wireless-battery module started ({}s)", interval_secs);
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        abort_flag.store(true, Ordering::Relaxed);
                        ctx.set_low_battery_mood(false);
                        info!("wireless-battery module stopped");
                        break;
                    }
                    _ = wake.notified() => {
                        if cancel.is_cancelled() {
                            break;
                        }
                    }
                    _ = ticker.tick() => {}
                }

                let abort_clone = abort_flag.clone();
                let providers_clone = providers_state.clone();
                let res = tokio::task::spawn_blocking(move || {
                    let mut guard = providers_clone.lock().ok();
                    if let Some(ref mut p) = guard {
                        let (logi, mchose, compx_atk) = &mut **p;
                        probe_all_batteries(logi, mchose, compx_atk, &abort_clone)
                    } else {
                        Vec::new()
                    }
                })
                .await;

                if cancel.is_cancelled() {
                    break;
                }
                if let Ok(raw) = res {
                    let payload = enrich_and_record(ctx.history_db.as_ref(), raw);
                    let thr = low_threshold.load(Ordering::Relaxed);
                    let low = payload
                        .devices
                        .iter()
                        .any(|d| d.connected && !d.charging && d.percent <= thr);
                    let critical = payload
                        .devices
                        .iter()
                        .any(|d| d.connected && !d.charging && d.percent <= 10);
                    ctx.set_low_battery_mood(low);
                    if critical {
                        ctx.trigger_transient_mood_with_cd("bat_critical", "alerting", 180);
                    }
                    if let Some(sys_dev) = payload.devices.iter().find(|d| d.id == "system:primary") {
                        if let Some(was_charging) = prev_sys_charging {
                            if !was_charging && sys_dev.charging {
                                ctx.trigger_transient_mood("excited");
                            }
                        }
                        prev_sys_charging = Some(sys_dev.charging);
                        let is_full = sys_dev.charging && sys_dev.percent >= 100;
                        if is_full && !prev_sys_full {
                            ctx.trigger_transient_mood("proud");
                        }
                        prev_sys_full = is_full;
                    }
                    debug!("wireless-battery updated: {} devices", payload.devices.len());
                    if let Ok(json) = serde_json::to_value(&payload) {
                        ctx.emit_data("wireless-battery", json);
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use provider_logitech::{parse_battery, parse_headset_voltage, voltage_to_percent};
    use provider_playstation::{parse_ds4_byte, parse_dualsense_byte};
    use provider_razer::build_razer_request;

    #[test]
    fn logitech_voltage_curve_and_unified_parse() {
        assert_eq!(voltage_to_percent(4200), 100);
        assert_eq!(voltage_to_percent(3811), 50);
        assert_eq!(voltage_to_percent(3400), 0);

        assert_eq!(parse_battery(0x1004, vec![78, 0, 0]), Some((78, false)));
        assert_eq!(parse_battery(0x1004, vec![55, 0, 1]), Some((55, true)));
        assert_eq!(parse_battery(0x1004, vec![0, 4, 0]), Some((50, false)));
        assert_eq!(parse_battery(0x1001, vec![0xFF, 0xFF, 0x80]), None);
        assert_eq!(parse_headset_voltage(&[0, 0, 0, 0, 0x0E, 0xE9, 0x03]), Some((50, true)));
    }

    #[test]
    fn playstation_battery_byte_parsing() {
        assert_eq!(parse_ds4_byte(0x05), Some((55, false)));
        assert_eq!(parse_ds4_byte(0x18), Some((80, true)));
        assert_eq!(parse_dualsense_byte(0x04), Some((45, false)));
        assert_eq!(parse_dualsense_byte(0x16), Some((65, true)));
        assert_eq!(parse_dualsense_byte(0x20), Some((100, true)));
    }

    #[test]
    fn razer_request_checksum_xor_valid() {
        let req = build_razer_request(0x1F, 0x07, 0x80, 91);
        assert_eq!(req.len(), 91);
        assert_eq!(req[0], 0x00);
        assert_eq!(req[2], 0x1F);
        assert_eq!(req[6], 0x02);
        assert_eq!(req[7], 0x07);
        assert_eq!(req[8], 0x80);
        let expected_crc = req[3..89].iter().fold(0u8, |acc, &b| acc ^ b);
        assert_eq!(req[89], expected_crc);
    }

    #[test]
    fn deduplication_prefers_higher_priority_provider() {
        let out = deduplicate_samples(vec![
            RawBatterySample {
                id: "pnp:1".into(),
                name: "Logitech G Pro X Superlight".into(),
                kind: "mouse".into(),
                percent: 60,
                charging: false,
                connected: true,
                source: "Windows PnP".into(),
                native_est_mins: None,
                priority: 50,
            },
            RawBatterySample {
                id: "logi:AABBCCDD".into(),
                name: "Logitech G Pro X Superlight".into(),
                kind: "mouse".into(),
                percent: 62,
                charging: true,
                connected: true,
                source: "Logitech HID++".into(),
                native_est_mins: None,
                priority: 95,
            },
        ]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].source, "Logitech HID++");
        assert_eq!(out[0].percent, 62);
        assert!(out[0].charging);
    }
}
