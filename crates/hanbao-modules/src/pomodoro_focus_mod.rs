use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use chrono::{Local, TimeZone};
use hanbao_core::{ModuleCategory, ModuleManifest, PomodoroFocusPayload};
use hanbao_storage::HistoryDb;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::info;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroPhase {
    Idle,
    Focus,
    Break,
}

impl PomodoroPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            PomodoroPhase::Idle => "idle",
            PomodoroPhase::Focus => "focus",
            PomodoroPhase::Break => "break",
        }
    }
}

struct PomodoroState {
    phase: PomodoroPhase,
    running: bool,
    remaining_secs: u32,
    total_secs: u32,
    focus_minutes: u32,
    break_minutes: u32,
    session_started_ms: Option<i64>,
    active_reminder: Option<String>,
}

impl Default for PomodoroState {
    fn default() -> Self {
        Self {
            phase: PomodoroPhase::Idle,
            running: false,
            remaining_secs: 25 * 60,
            total_secs: 25 * 60,
            focus_minutes: 25,
            break_minutes: 5,
            session_started_ms: None,
            active_reminder: None,
        }
    }
}

pub struct PomodoroFocusModule {
    state: Arc<Mutex<PomodoroState>>,
    wake: Arc<Notify>,
}

impl PomodoroFocusModule {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(PomodoroState::default())),
            wake: Arc::new(Notify::new()),
        }
    }

    pub fn apply_action(
        &self,
        ctx: &ModuleContext,
        action: &str,
        focus_mins: Option<u32>,
        break_mins: Option<u32>,
    ) -> Result<(), String> {
        let focus_mood;
        let mut transient_happy = false;
        let mut focus_progress: Option<f32> = None;

        let payload = {
            let mut st = self.state.lock().map_err(|_| "lock poisoned".to_string())?;
            match action {
                "start" => {
                    if st.phase == PomodoroPhase::Idle {
                        st.phase = PomodoroPhase::Focus;
                        st.total_secs = st.focus_minutes * 60;
                        st.remaining_secs = st.total_secs;
                    }
                    if st.session_started_ms.is_none() {
                        st.session_started_ms = Some(now_ms() as i64);
                    }
                    st.running = true;
                }
                "pause" => {
                    st.running = false;
                }
                "reset" => {
                    st.running = false;
                    st.phase = PomodoroPhase::Idle;
                    st.total_secs = st.focus_minutes * 60;
                    st.remaining_secs = st.total_secs;
                    st.session_started_ms = None;
                }
                "skip" => {
                    st.running = false;
                    st.session_started_ms = None;
                    if st.phase == PomodoroPhase::Focus {
                        st.phase = PomodoroPhase::Break;
                        st.total_secs = st.break_minutes * 60;
                        st.remaining_secs = st.total_secs;
                        transient_happy = true;
                    } else {
                        st.phase = PomodoroPhase::Idle;
                        st.total_secs = st.focus_minutes * 60;
                        st.remaining_secs = st.total_secs;
                    }
                }
                "switch_focus" => {
                    st.running = false;
                    st.session_started_ms = None;
                    st.phase = PomodoroPhase::Focus;
                    st.total_secs = st.focus_minutes * 60;
                    st.remaining_secs = st.total_secs;
                }
                "switch_break" => {
                    st.running = false;
                    st.session_started_ms = None;
                    st.phase = PomodoroPhase::Break;
                    st.total_secs = st.break_minutes * 60;
                    st.remaining_secs = st.total_secs;
                    transient_happy = true;
                }
                "ack_reminder" => {
                    st.active_reminder = None;
                }
                "set_durations" => {
                    if let Some(f) = focus_mins {
                        st.focus_minutes = f.clamp(1, 180);
                        if st.phase == PomodoroPhase::Idle && !st.running {
                            st.total_secs = st.focus_minutes * 60;
                            st.remaining_secs = st.total_secs;
                        }
                    }
                    if let Some(b) = break_mins {
                        st.break_minutes = b.clamp(1, 60);
                    }
                }
                other => return Err(format!("unsupported pomodoro action: {}", other)),
            }
            focus_mood = st.running && st.phase == PomodoroPhase::Focus;
            if focus_mood {
                let done = st.total_secs.saturating_sub(st.remaining_secs) as f32;
                let total = st.total_secs.max(1) as f32;
                focus_progress = Some((done / total).clamp(0.0, 1.0));
            }
            build_payload(&st, ctx.history_db.as_ref())
        };

        ctx.set_focus_mood(focus_mood);
        ctx.trigger_pet_action("progress", None, focus_progress);
        if transient_happy {
            ctx.trigger_transient_mood("happy");
        }
        if let Ok(json) = serde_json::to_value(&payload) {
            ctx.emit_data("pomodoro-focus", json);
        }
        self.wake.notify_one();
        Ok(())
    }
}

impl Default for PomodoroFocusModule {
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

fn today_start_ms() -> i64 {
    let now = Local::now();
    let naive = now.date_naive().and_hms_opt(0, 0, 0).unwrap();
    Local
        .from_local_datetime(&naive)
        .single()
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

fn build_payload(st: &PomodoroState, db: Option<&HistoryDb>) -> PomodoroFocusPayload {
    let summary = db
        .and_then(|d| d.get_focus_summary(today_start_ms()).ok())
        .unwrap_or(hanbao_storage::FocusSummary {
            completed_today: 0,
            focus_minutes_today: 0,
            total_completed: 0,
        });

    PomodoroFocusPayload {
        phase: st.phase.as_str().to_string(),
        running: st.running,
        remaining_secs: st.remaining_secs,
        total_secs: st.total_secs,
        focus_minutes: st.focus_minutes,
        break_minutes: st.break_minutes,
        water_interval_minutes: 0,
        sedentary_interval_minutes: 0,
        water_next_in_secs: 0,
        sedentary_next_in_secs: 0,
        completed_today: summary.completed_today,
        focus_minutes_today: summary.focus_minutes_today,
        active_reminder: st.active_reminder.clone(),
        updated_at_ms: now_ms(),
        water_ml_today: 0,
        water_goal_ml: 0,
        water_hourly_ml: Vec::new(),
        sedentary_elapsed_secs: 0,
        water_serving_ml: 0,
        water_remind_enabled: false,
        sedentary_remind_enabled: false,
        lunch_rest_enabled: false,
        water_pending: false,
        sedentary_pending: false,
    }
}

impl Module for PomodoroFocusModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "pomodoro-focus".to_string(),
            name: "番茄专注".to_string(),
            description: "专注与休息倒计时联动汉堡工作/庆祝姿态，含 SQLite 专注统计".to_string(),
            category: ModuleCategory::Productivity,
            icon: "timer".to_string(),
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
            if let Some(f) = settings.get("focus_minutes").and_then(|v| v.as_u64()) {
                st.focus_minutes = (f as u32).clamp(1, 180);
                if st.phase == PomodoroPhase::Idle && !st.running {
                    st.total_secs = st.focus_minutes * 60;
                    st.remaining_secs = st.total_secs;
                }
            }
            if let Some(b) = settings.get("break_minutes").and_then(|v| v.as_u64()) {
                st.break_minutes = (b as u32).clamp(1, 60);
            }
            Some(build_payload(&st, ctx.history_db.as_ref()))
        } else {
            None
        };

        let state = self.state.clone();
        let wake = self.wake.clone();

        Box::pin(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            info!("pomodoro-focus module started");
            if let Some(payload) = initial_payload {
                if let Ok(json) = serde_json::to_value(&payload) {
                    ctx.emit_data("pomodoro-focus", json);
                }
            }

            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        ctx.set_focus_mood(false);
                        info!("pomodoro-focus module stopped");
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

                let mut trigger_celebrate = false;
                let mut trigger_notify = false;
                let mut focus_progress: Option<f32> = None;
                let mut should_sync_progress = false;
                let mut completed_focus_secs: Option<u64> = None;
                let focus_mood;
                let payload = {
                    let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                    if st.running {
                        if st.remaining_secs > 1 {
                            st.remaining_secs -= 1;
                        } else {
                            let finished_phase = st.phase;
                            let planned = st.total_secs;
                            let started = st
                                .session_started_ms
                                .take()
                                .unwrap_or_else(|| now_ms() as i64);
                            let ended = now_ms() as i64;
                            st.running = false;
                            should_sync_progress = true;
                            if finished_phase == PomodoroPhase::Focus {
                                if let Some(db) = ctx.history_db.as_ref() {
                                    let _ = db.record_focus_session(
                                        "focus", planned, planned, true, started, ended,
                                    );
                                }
                                st.phase = PomodoroPhase::Break;
                                st.total_secs = st.break_minutes * 60;
                                st.remaining_secs = st.total_secs;
                                st.active_reminder =
                                    Some("番茄专注完成！休息一下吧 🎉".to_string());
                                trigger_celebrate = true;
                                completed_focus_secs = Some(planned as u64);
                            } else {
                                st.phase = PomodoroPhase::Idle;
                                st.total_secs = st.focus_minutes * 60;
                                st.remaining_secs = st.total_secs;
                                st.active_reminder =
                                    Some("休息结束，准备开始下一轮专注".to_string());
                                trigger_notify = true;
                            }
                        }
                    }

                    focus_mood = st.running && st.phase == PomodoroPhase::Focus;
                    if focus_mood && st.remaining_secs % 5 == 0 {
                        let done = st.total_secs.saturating_sub(st.remaining_secs) as f32;
                        let total = st.total_secs.max(1) as f32;
                        focus_progress = Some((done / total).clamp(0.0, 1.0));
                        should_sync_progress = true;
                    }
                    build_payload(&st, ctx.history_db.as_ref())
                };

                ctx.set_focus_mood(focus_mood);
                if should_sync_progress {
                    ctx.trigger_pet_action("progress", None, focus_progress);
                }
                if trigger_celebrate {
                    ctx.trigger_transient_mood("celebrate");
                } else if trigger_notify {
                    ctx.trigger_transient_mood("notifying");
                }
                if let Some(duration_secs) = completed_focus_secs {
                    ctx.emit_activity(hanbao_core::ActivityEvent::PomodoroCompleted {
                        duration_secs,
                    });
                }
                if let Ok(json) = serde_json::to_value(&payload) {
                    ctx.emit_data("pomodoro-focus", json);
                }
            }
        })
    }
}
