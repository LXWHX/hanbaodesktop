use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use chrono::{Local, Timelike};
use hanbao_core::{HealthReminderPayload, ModuleCategory, ModuleManifest};
use hanbao_storage::Storage;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::info;

#[derive(Debug, Default, Serialize, Deserialize)]
struct HealthPendingFile {
    #[serde(default)]
    water: bool,
    #[serde(default)]
    sedentary: bool,
}

fn load_health_pending(storage: Option<&Storage>) -> (bool, bool) {
    let Some(st) = storage else {
        return (false, false);
    };
    let path = st.dir().join("health_pending.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return (false, false);
    };
    serde_json::from_str::<HealthPendingFile>(&raw)
        .map(|p| (p.water, p.sedentary))
        .unwrap_or((false, false))
}

fn save_health_pending(storage: Option<&Storage>, water: bool, sedentary: bool) {
    let Some(st) = storage else {
        return;
    };
    let path = st.dir().join("health_pending.json");
    let data = HealthPendingFile { water, sedentary };
    if let Ok(json) = serde_json::to_string_pretty(&data) {
        let _ = std::fs::write(path, json);
    }
}

fn current_day_key() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn current_water_bucket() -> usize {
    (Local::now().hour() as usize / 2).min(11)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn in_remind_hours(hour: u32, start: u32, end: u32) -> bool {
    if start == end {
        true
    } else if start < end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

pub fn in_lunch_window(now_min: u32, enabled: bool, start_min: u32, end_min: u32) -> bool {
    if !enabled || start_min == end_min {
        return false;
    }
    if start_min < end_min {
        now_min >= start_min && now_min < end_min
    } else {
        now_min >= start_min || now_min < end_min
    }
}

struct HealthState {
    water_interval_minutes: u32,
    sedentary_interval_minutes: u32,
    water_next_in_secs: u32,
    sedentary_next_in_secs: u32,
    water_ml_today: u32,
    water_goal_ml: u32,
    water_hourly_ml: [u32; 12],
    water_day_key: String,
    sedentary_elapsed_secs: u32,
    water_serving_ml: u32,
    water_remind_enabled: bool,
    sedentary_remind_enabled: bool,
    remind_start_hour: u32,
    remind_end_hour: u32,
    lunch_rest_enabled: bool,
    lunch_start_min: u32,
    lunch_end_min: u32,
    water_pending: bool,
    sedentary_pending: bool,
    active_reminder: Option<String>,
    stand_up_count_today: u32,
    remind_sound_enabled: bool,
}

impl Default for HealthState {
    fn default() -> Self {
        Self {
            water_interval_minutes: 45,
            sedentary_interval_minutes: 60,
            water_next_in_secs: 45 * 60,
            sedentary_next_in_secs: 60 * 60,
            water_ml_today: 0,
            water_goal_ml: 2000,
            water_hourly_ml: [0; 12],
            water_day_key: current_day_key(),
            sedentary_elapsed_secs: 0,
            water_serving_ml: 250,
            water_remind_enabled: true,
            sedentary_remind_enabled: true,
            remind_start_hour: 9,
            remind_end_hour: 22,
            lunch_rest_enabled: false,
            lunch_start_min: 12 * 60,
            lunch_end_min: 14 * 60,
            water_pending: false,
            sedentary_pending: false,
            active_reminder: None,
            stand_up_count_today: 0,
            remind_sound_enabled: false,
        }
    }
}

impl HealthState {
    fn roll_day_if_needed(&mut self) {
        let today = current_day_key();
        if self.water_day_key != today {
            self.water_day_key = today;
            self.water_ml_today = 0;
            self.water_hourly_ml = [0; 12];
            self.stand_up_count_today = 0;
        }
    }

    fn current_windows(&self) -> (bool, bool) {
        let now = Local::now();
        let hour = now.hour();
        let now_min = hour * 60 + now.minute();
        let in_hours = in_remind_hours(hour, self.remind_start_hour, self.remind_end_hour);
        let in_lunch = in_lunch_window(
            now_min,
            self.lunch_rest_enabled,
            self.lunch_start_min,
            self.lunch_end_min,
        );
        (in_hours && !in_lunch, in_lunch)
    }

    fn build_payload(&self) -> HealthReminderPayload {
        let (in_remind_window, in_lunch_quiet) = self.current_windows();
        HealthReminderPayload {
            water_interval_minutes: self.water_interval_minutes,
            sedentary_interval_minutes: self.sedentary_interval_minutes,
            water_next_in_secs: self.water_next_in_secs,
            sedentary_next_in_secs: self.sedentary_next_in_secs,
            water_ml_today: self.water_ml_today,
            water_goal_ml: self.water_goal_ml,
            water_hourly_ml: self.water_hourly_ml.to_vec(),
            sedentary_elapsed_secs: self.sedentary_elapsed_secs,
            water_serving_ml: self.water_serving_ml,
            water_remind_enabled: self.water_remind_enabled,
            sedentary_remind_enabled: self.sedentary_remind_enabled,
            remind_start_hour: self.remind_start_hour,
            remind_end_hour: self.remind_end_hour,
            lunch_rest_enabled: self.lunch_rest_enabled,
            lunch_start_min: self.lunch_start_min,
            lunch_end_min: self.lunch_end_min,
            water_pending: self.water_pending,
            sedentary_pending: self.sedentary_pending,
            active_reminder: self.active_reminder.clone(),
            in_remind_window,
            in_lunch_quiet,
            stand_up_count_today: self.stand_up_count_today,
            remind_sound_enabled: self.remind_sound_enabled,
            updated_at_ms: now_ms(),
        }
    }
}

pub struct HealthReminderModule {
    state: Arc<Mutex<HealthState>>,
    wake: Arc<Notify>,
}

impl HealthReminderModule {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(HealthState::default())),
            wake: Arc::new(Notify::new()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_action(
        &self,
        ctx: &ModuleContext,
        action: &str,
        water_mins: Option<u32>,
        sedentary_mins: Option<u32>,
        water_goal_ml: Option<u32>,
        water_serving_ml: Option<u32>,
        water_remind_enabled: Option<bool>,
        sedentary_remind_enabled: Option<bool>,
        remind_start_hour: Option<u32>,
        remind_end_hour: Option<u32>,
        lunch_rest_enabled: Option<bool>,
        lunch_start_min: Option<u32>,
        lunch_end_min: Option<u32>,
    ) -> Result<(), String> {
        let mut transient_happy = false;
        let mut transient_munch = false;
        let mut pending_to_save: Option<(bool, bool)> = None;
        let mut activity_kinds: Vec<&'static str> = Vec::new();

        let payload = {
            let mut st = self.state.lock().map_err(|_| "lock poisoned".to_string())?;
            st.roll_day_if_needed();
            match action {
                "confirm_water" | "drink_water" => {
                    let amt = st.water_serving_ml.clamp(50, 1000);
                    st.water_ml_today = st.water_ml_today.saturating_add(amt);
                    let bucket = current_water_bucket();
                    st.water_hourly_ml[bucket] = st.water_hourly_ml[bucket].saturating_add(amt);
                    let was_pending = st.water_pending;
                    st.water_pending = false;
                    st.water_next_in_secs = st.water_interval_minutes * 60;
                    if st
                        .active_reminder
                        .as_deref()
                        .map(|r| r.contains("喝水"))
                        .unwrap_or(false)
                    {
                        st.active_reminder = None;
                    }
                    transient_happy = true;
                    transient_munch = true;
                    activity_kinds.push("water");
                    if was_pending || action == "confirm_water" {
                        pending_to_save = Some((st.water_pending, st.sedentary_pending));
                    }
                }
                "undo_water" => {
                    let amt = st.water_serving_ml.clamp(50, 1000);
                    st.water_ml_today = st.water_ml_today.saturating_sub(amt);
                    let bucket = current_water_bucket();
                    if st.water_hourly_ml[bucket] >= amt {
                        st.water_hourly_ml[bucket] -= amt;
                    } else {
                        for b in st.water_hourly_ml.iter_mut().rev() {
                            if *b > 0 {
                                *b = b.saturating_sub(amt);
                                break;
                            }
                        }
                    }
                }
                "confirm_sedentary" | "stand_up" => {
                    let was_pending = st.sedentary_pending;
                    st.sedentary_pending = false;
                    st.sedentary_elapsed_secs = 0;
                    st.sedentary_next_in_secs = st.sedentary_interval_minutes * 60;
                    st.stand_up_count_today = st.stand_up_count_today.saturating_add(1);
                    if st
                        .active_reminder
                        .as_deref()
                        .map(|r| r.contains("久坐"))
                        .unwrap_or(false)
                    {
                        st.active_reminder = None;
                    }
                    transient_happy = true;
                    transient_munch = true;
                    activity_kinds.push("sedentary");
                    if was_pending || action == "confirm_sedentary" {
                        pending_to_save = Some((st.water_pending, st.sedentary_pending));
                    }
                }
                "ack_reminder" => {
                    let mut changed = false;
                    if st
                        .active_reminder
                        .as_deref()
                        .map(|r| r.contains("喝水"))
                        .unwrap_or(false)
                    {
                        let amt = st.water_serving_ml.clamp(50, 1000);
                        st.water_ml_today = st.water_ml_today.saturating_add(amt);
                        let bucket = current_water_bucket();
                        st.water_hourly_ml[bucket] = st.water_hourly_ml[bucket].saturating_add(amt);
                        if st.water_pending {
                            st.water_pending = false;
                            changed = true;
                        }
                        st.water_next_in_secs = st.water_interval_minutes * 60;
                        activity_kinds.push("water");
                    }
                    if st
                        .active_reminder
                        .as_deref()
                        .map(|r| r.contains("久坐"))
                        .unwrap_or(false)
                    {
                        st.stand_up_count_today = st.stand_up_count_today.saturating_add(1);
                        if st.sedentary_pending {
                            st.sedentary_pending = false;
                            changed = true;
                        }
                        st.sedentary_elapsed_secs = 0;
                        st.sedentary_next_in_secs = st.sedentary_interval_minutes * 60;
                        activity_kinds.push("sedentary");
                    }
                    st.active_reminder = None;
                    if changed {
                        pending_to_save = Some((st.water_pending, st.sedentary_pending));
                    }
                }
                "set_settings" | "set_durations" => {
                    if let Some(w) = water_mins {
                        let next_w = w.clamp(1, 180);
                        let changed = next_w != st.water_interval_minutes;
                        st.water_interval_minutes = next_w;
                        if !st.water_pending && changed {
                            st.water_next_in_secs = next_w * 60;
                        }
                    }
                    if let Some(s) = sedentary_mins {
                        let next_s = s.clamp(1, 180);
                        let changed = next_s != st.sedentary_interval_minutes;
                        st.sedentary_interval_minutes = next_s;
                        if !st.sedentary_pending && changed {
                            st.sedentary_next_in_secs = next_s * 60;
                        }
                    }
                    if let Some(g) = water_goal_ml {
                        st.water_goal_ml = g.clamp(500, 6000);
                    }
                    if let Some(sv) = water_serving_ml {
                        st.water_serving_ml = sv.clamp(50, 1000);
                    }
                    let mut changed = false;
                    if let Some(wr) = water_remind_enabled {
                        st.water_remind_enabled = wr;
                        if !wr && st.water_pending {
                            st.water_pending = false;
                            changed = true;
                            if st
                                .active_reminder
                                .as_deref()
                                .map(|r| r.contains("喝水"))
                                .unwrap_or(false)
                            {
                                st.active_reminder = None;
                            }
                        }
                    }
                    if let Some(sr) = sedentary_remind_enabled {
                        st.sedentary_remind_enabled = sr;
                        if !sr && st.sedentary_pending {
                            st.sedentary_pending = false;
                            changed = true;
                            if st
                                .active_reminder
                                .as_deref()
                                .map(|r| r.contains("久坐"))
                                .unwrap_or(false)
                            {
                                st.active_reminder = None;
                            }
                        }
                    }
                    if changed {
                        pending_to_save = Some((st.water_pending, st.sedentary_pending));
                    }
                    if let Some(sh) = remind_start_hour {
                        st.remind_start_hour = sh.min(23);
                    }
                    if let Some(eh) = remind_end_hour {
                        st.remind_end_hour = eh.min(24);
                    }
                    if let Some(lr) = lunch_rest_enabled {
                        st.lunch_rest_enabled = lr;
                    }
                    if let Some(ls) = lunch_start_min {
                        st.lunch_start_min = ls.min(1439);
                    }
                    if let Some(le) = lunch_end_min {
                        st.lunch_end_min = le.min(1439);
                    }
                }
                other => return Err(format!("unsupported health action: {}", other)),
            }
            st.build_payload()
        };

        if let Some((wp, sp)) = pending_to_save {
            save_health_pending(ctx.storage.as_ref(), wp, sp);
        }
        if transient_happy {
            ctx.trigger_transient_mood("happy");
        }
        if transient_munch {
            ctx.trigger_pet_action("munch", None, None);
        }
        for kind in activity_kinds {
            ctx.emit_activity(hanbao_core::ActivityEvent::HealthCheckIn {
                kind: kind.to_string(),
            });
        }
        if let Ok(json) = serde_json::to_value(&payload) {
            ctx.emit_data("health-reminder", json);
        }
        self.wake.notify_one();
        Ok(())
    }

    pub fn set_remind_sound_enabled(
        &self,
        ctx: &ModuleContext,
        enabled: bool,
    ) -> Result<(), String> {
        let payload = {
            let mut st = self.state.lock().map_err(|_| "lock poisoned".to_string())?;
            st.remind_sound_enabled = enabled;
            st.build_payload()
        };
        if let Ok(json) = serde_json::to_value(&payload) {
            ctx.emit_data("health-reminder", json);
        }
        Ok(())
    }

    pub fn export_settings_json(&self) -> serde_json::Value {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::json!({
            "water_interval_minutes": st.water_interval_minutes,
            "sedentary_interval_minutes": st.sedentary_interval_minutes,
            "water_goal_ml": st.water_goal_ml,
            "water_serving_ml": st.water_serving_ml,
            "water_remind_enabled": st.water_remind_enabled,
            "sedentary_remind_enabled": st.sedentary_remind_enabled,
            "remind_start_hour": st.remind_start_hour,
            "remind_end_hour": st.remind_end_hour,
            "lunch_rest_enabled": st.lunch_rest_enabled,
            "lunch_start_min": st.lunch_start_min,
            "lunch_end_min": st.lunch_end_min,
            "remind_sound_enabled": st.remind_sound_enabled,
        })
    }
}

impl Default for HealthReminderModule {
    fn default() -> Self {
        Self::new()
    }
}

impl Module for HealthReminderModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "health-reminder".to_string(),
            name: "健康提醒".to_string(),
            description: "喝水目标追踪、久坐定时提醒、午休免打扰与灵动岛侧面气泡".to_string(),
            category: ModuleCategory::Productivity,
            icon: "droplet".to_string(),
            default_enabled: false,
            requires_permissions: vec![],
            phase: "Phase 1".to_string(),
            coming_soon: false,
            overhead_hint: "1s 极低功耗计时器".to_string(),
        }
    }

    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let initial_payload = if let Ok(mut st) = self.state.lock() {
            if let Some(w) = settings.get("water_interval_minutes").and_then(|v| v.as_u64()) {
                st.water_interval_minutes = (w as u32).clamp(1, 180);
                st.water_next_in_secs = st.water_interval_minutes * 60;
            }
            if let Some(s) = settings.get("sedentary_interval_minutes").and_then(|v| v.as_u64()) {
                st.sedentary_interval_minutes = (s as u32).clamp(1, 180);
                st.sedentary_next_in_secs = st.sedentary_interval_minutes * 60;
            }
            if let Some(g) = settings.get("water_goal_ml").and_then(|v| v.as_u64()) {
                st.water_goal_ml = (g as u32).clamp(500, 6000);
            }
            if let Some(sv) = settings.get("water_serving_ml").and_then(|v| v.as_u64()) {
                st.water_serving_ml = (sv as u32).clamp(50, 1000);
            }
            if let Some(wr) = settings.get("water_remind_enabled").and_then(|v| v.as_bool()) {
                st.water_remind_enabled = wr;
            }
            if let Some(sr) = settings.get("sedentary_remind_enabled").and_then(|v| v.as_bool()) {
                st.sedentary_remind_enabled = sr;
            }
            if let Some(sh) = settings.get("remind_start_hour").and_then(|v| v.as_u64()) {
                st.remind_start_hour = (sh as u32).min(23);
            }
            if let Some(eh) = settings.get("remind_end_hour").and_then(|v| v.as_u64()) {
                st.remind_end_hour = (eh as u32).min(24);
            }
            if let Some(lr) = settings.get("lunch_rest_enabled").and_then(|v| v.as_bool()) {
                st.lunch_rest_enabled = lr;
            }
            if let Some(ls) = settings.get("lunch_start_min").and_then(|v| v.as_u64()) {
                st.lunch_start_min = (ls as u32).min(1439);
            }
            if let Some(le) = settings.get("lunch_end_min").and_then(|v| v.as_u64()) {
                st.lunch_end_min = (le as u32).min(1439);
            }
            if let Some(snd) = settings.get("remind_sound_enabled").and_then(|v| v.as_bool()) {
                st.remind_sound_enabled = snd;
            }

            let (wp, sp) = load_health_pending(ctx.storage.as_ref());
            st.water_pending = wp && st.water_remind_enabled;
            st.sedentary_pending = sp && st.sedentary_remind_enabled;
            if st.water_pending {
                st.water_next_in_secs = 0;
            }
            if st.sedentary_pending {
                st.sedentary_next_in_secs = 0;
            }
            Some(st.build_payload())
        } else {
            None
        };

        let state = self.state.clone();
        let wake = self.wake.clone();

        Box::pin(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            info!("health-reminder module started");
            if let Some(payload) = initial_payload {
                if let Ok(json) = serde_json::to_value(&payload) {
                    ctx.emit_data("health-reminder", json);
                }
            }

            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        info!("health-reminder module stopped");
                        break;
                    }
                    _ = wake.notified() => {
                        continue;
                    }
                    _ = ticker.tick() => {}
                }

                if cancel.is_cancelled() {
                    break;
                }

                let focus_active = ctx.is_focus_active();
                let mut trigger_notify = false;
                let mut trigger_sedentary_nag = false;
                let mut pending_to_save: Option<(bool, bool)> = None;

                let payload = {
                    let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                    st.roll_day_if_needed();

                    let (in_remind_window, _in_lunch) = st.current_windows();
                    let quiet_now = focus_active || !in_remind_window;

                    let mut pending_dirty = false;
                    if st.water_remind_enabled
                        && !st.water_pending
                        && !quiet_now
                        && st.water_ml_today < st.water_goal_ml
                    {
                        if st.water_next_in_secs > 1 {
                            st.water_next_in_secs -= 1;
                        } else {
                            st.water_next_in_secs = 0;
                            st.water_pending = true;
                            st.active_reminder = Some("该喝水补充水分啦 💧".to_string());
                            trigger_notify = true;
                            pending_dirty = true;
                        }
                    }

                    if !st.sedentary_pending {
                        st.sedentary_elapsed_secs = st.sedentary_elapsed_secs.saturating_add(1);
                    }
                    if st.sedentary_remind_enabled && !quiet_now {
                        if !st.sedentary_pending {
                            if st.sedentary_next_in_secs > 1 {
                                st.sedentary_next_in_secs -= 1;
                            } else {
                                st.sedentary_next_in_secs = 0;
                                st.sedentary_pending = true;
                                st.active_reminder =
                                    Some("久坐提醒：起身伸展一下吧 🧘".to_string());
                                trigger_notify = true;
                                pending_dirty = true;
                            }
                        } else {
                            trigger_sedentary_nag = true;
                        }
                    }
                    if pending_dirty {
                        pending_to_save = Some((st.water_pending, st.sedentary_pending));
                    }
                    st.build_payload()
                };

                if let Some((wp, sp)) = pending_to_save {
                    save_health_pending(ctx.storage.as_ref(), wp, sp);
                }
                if trigger_notify {
                    ctx.trigger_transient_mood("notifying");
                } else if trigger_sedentary_nag {
                    ctx.trigger_transient_mood_with_cd("sedentary_nag", "suspicious", 600);
                }
                if let Ok(json) = serde_json::to_value(&payload) {
                    ctx.emit_data("health-reminder", json);
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::ModuleEventSink;
    use hanbao_core::{AppEvent, CooldownTracker, PetSignalCoordinator};
    use std::collections::HashMap;

    struct DummySink;
    impl ModuleEventSink for DummySink {
        fn emit(&self, _event: AppEvent) {}
    }

    fn make_ctx(storage: Option<Storage>) -> ModuleContext {
        ModuleContext {
            sink: Arc::new(DummySink),
            coordinator: Arc::new(Mutex::new(PetSignalCoordinator::new())),
            cooldowns: Arc::new(Mutex::new(CooldownTracker::default())),
            data_cache: Arc::new(Mutex::new(HashMap::new())),
            storage,
            history_db: None,
        }
    }

    #[test]
    fn confirm_water_and_sedentary_record_intake_and_stand_up_independently() {
        let dir = std::env::temp_dir().join(format!("hanbao_health_test_{}", now_ms()));
        let storage = Storage::new(&dir).unwrap();
        let ctx = make_ctx(Some(storage.clone()));
        let mod_ = HealthReminderModule::new();

        {
            let mut st = mod_.state.lock().unwrap();
            st.water_pending = true;
            st.water_next_in_secs = 0;
            st.sedentary_pending = true;
            st.sedentary_next_in_secs = 0;
            st.sedentary_elapsed_secs = 3600;
            save_health_pending(Some(&storage), true, true);
        }

        mod_.apply_action(
            &ctx,
            "confirm_water",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        {
            let st = mod_.state.lock().unwrap();
            assert!(!st.water_pending);
            assert!(st.sedentary_pending);
            assert_eq!(st.water_ml_today, 250);
            assert_eq!(st.stand_up_count_today, 0);
            assert_eq!(st.water_next_in_secs, 45 * 60);
        }
        assert_eq!(load_health_pending(Some(&storage)), (false, true));

        mod_.apply_action(
            &ctx,
            "confirm_sedentary",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        {
            let st = mod_.state.lock().unwrap();
            assert!(!st.sedentary_pending);
            assert_eq!(st.sedentary_elapsed_secs, 0);
            assert_eq!(st.stand_up_count_today, 1);
            assert_eq!(st.sedentary_next_in_secs, 60 * 60);
        }
        assert_eq!(load_health_pending(Some(&storage)), (false, false));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drink_water_and_stand_up_clear_pending_and_set_settings_preserves_pending() {
        let dir = std::env::temp_dir().join(format!("hanbao_health_test2_{}", now_ms()));
        let storage = Storage::new(&dir).unwrap();
        let ctx = make_ctx(Some(storage.clone()));
        let mod_ = HealthReminderModule::new();

        {
            let mut st = mod_.state.lock().unwrap();
            st.water_pending = true;
            st.sedentary_pending = true;
        }

        mod_.apply_action(
            &ctx,
            "set_settings",
            Some(30),
            Some(45),
            None,
            None,
            Some(true),
            Some(true),
            Some(8),
            Some(23),
            Some(true),
            Some(12 * 60 + 30),
            Some(14 * 60),
        )
        .unwrap();
        {
            let st = mod_.state.lock().unwrap();
            assert!(st.water_pending);
            assert!(st.sedentary_pending);
            assert_eq!(st.remind_start_hour, 8);
            assert_eq!(st.remind_end_hour, 23);
            assert_eq!(st.lunch_start_min, 12 * 60 + 30);
            assert_eq!(st.lunch_end_min, 14 * 60);
        }

        mod_.apply_action(
            &ctx,
            "drink_water",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        mod_.apply_action(
            &ctx,
            "stand_up",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        {
            let st = mod_.state.lock().unwrap();
            assert!(!st.water_pending);
            assert!(!st.sedentary_pending);
            assert_eq!(st.water_ml_today, 250);
            assert_eq!(st.water_next_in_secs, 30 * 60);
            assert_eq!(st.sedentary_next_in_secs, 45 * 60);
        }

        {
            let mut st = mod_.state.lock().unwrap();
            st.water_pending = true;
            st.sedentary_pending = true;
        }
        mod_.apply_action(
            &ctx,
            "set_settings",
            None,
            None,
            None,
            None,
            Some(false),
            Some(false),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        {
            let st = mod_.state.lock().unwrap();
            assert!(!st.water_pending);
            assert!(!st.sedentary_pending);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remind_hours_and_lunch_window_handle_normal_equal_and_cross_midnight() {
        assert!(in_remind_hours(9, 9, 22));
        assert!(!in_remind_hours(22, 9, 22));
        assert!(in_remind_hours(3, 0, 0));
        assert!(in_remind_hours(23, 22, 6));
        assert!(in_remind_hours(5, 22, 6));
        assert!(!in_remind_hours(12, 22, 6));

        assert!(!in_lunch_window(12 * 60 + 30, false, 12 * 60, 14 * 60));
        assert!(!in_lunch_window(12 * 60 + 30, true, 12 * 60, 12 * 60));
        assert!(in_lunch_window(12 * 60 + 30, true, 12 * 60, 14 * 60));
        assert!(!in_lunch_window(14 * 60, true, 12 * 60, 14 * 60));
        assert!(in_lunch_window(23 * 60 + 30, true, 23 * 60, 1 * 60));
        assert!(in_lunch_window(30, true, 23 * 60, 1 * 60));
        assert!(!in_lunch_window(2 * 60, true, 23 * 60, 1 * 60));
    }
}
