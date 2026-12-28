use hanbao_core::{
    ActivityEvent, AppEvent, CooldownTracker, ModuleConfig, ModuleManifest, ModuleStatus,
    PetSignalCoordinator,
};
use hanbao_storage::{HistoryDb, Storage};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use thiserror::Error;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

#[derive(Debug, Error)]
pub enum ModuleError {
    #[error("unknown module: {0}")]
    UnknownModule(String),
    #[error("module '{0}' is coming soon and cannot be enabled yet")]
    ComingSoon(String),
}

pub trait ModuleEventSink: Send + Sync {
    fn emit(&self, event: AppEvent);
    fn emit_activity(&self, _event: ActivityEvent) {}
}

pub struct ModuleContext {
    pub sink: Arc<dyn ModuleEventSink>,
    pub coordinator: Arc<Mutex<PetSignalCoordinator>>,
    pub cooldowns: Arc<Mutex<CooldownTracker>>,
    pub data_cache: Arc<Mutex<HashMap<String, serde_json::Value>>>,
    pub storage: Option<Storage>,
    pub history_db: Option<HistoryDb>,
}

impl ModuleContext {
    pub fn emit_activity(&self, event: ActivityEvent) {
        self.sink.emit_activity(event);
    }

    pub fn emit_data(&self, module_id: &str, payload: serde_json::Value) {
        if let Ok(mut cache) = self.data_cache.lock() {
            cache.insert(module_id.to_string(), payload.clone());
        }
        self.sink.emit(AppEvent::ModuleDataUpdated {
            module_id: module_id.to_string(),
            payload,
        });
    }

    pub fn feed_cpu_to_pet_mapper(&self, cpu_percent: f32) {
        let transition = self
            .coordinator
            .lock()
            .ok()
            .and_then(|mut m| m.update_cpu(cpu_percent, std::time::Instant::now()));
        if let Some(mood) = transition {
            self.sink.emit(AppEvent::PetMoodChanged {
                mood,
                transient: None,
            });
        }
    }

    pub fn reset_pet_mapper_if_idle(&self) {
        let transition = self.coordinator.lock().ok().and_then(|mut m| m.reset_cpu());
        if let Some(mood) = transition {
            self.sink.emit(AppEvent::PetMoodChanged {
                mood,
                transient: None,
            });
        }
    }

    pub fn is_focus_active(&self) -> bool {
        self.coordinator
            .lock()
            .map(|c| c.focus_active)
            .unwrap_or(false)
    }

    pub fn set_focus_mood(&self, active: bool) {
        let transition = self
            .coordinator
            .lock()
            .ok()
            .and_then(|mut m| m.set_focus_active(active));
        if let Some(mood) = transition {
            self.sink.emit(AppEvent::PetMoodChanged {
                mood,
                transient: None,
            });
        }
    }

    pub fn set_dnd_sleep(&self, sleep: bool) {
        let transition = self
            .coordinator
            .lock()
            .ok()
            .and_then(|mut m| m.set_dnd_sleep(sleep));
        if let Some(mood) = transition {
            self.sink.emit(AppEvent::PetMoodChanged {
                mood,
                transient: None,
            });
        }
    }

    pub fn set_night_sleep(&self, sleep: bool) {
        let transition = self
            .coordinator
            .lock()
            .ok()
            .and_then(|mut m| m.set_night_sleep(sleep));
        if let Some(mood) = transition {
            self.sink.emit(AppEvent::PetMoodChanged {
                mood,
                transient: None,
            });
        }
    }

    pub fn set_idle_bored(&self, bored: bool) {
        let transition = self
            .coordinator
            .lock()
            .ok()
            .and_then(|mut m| m.set_idle_bored(bored));
        if let Some(mood) = transition {
            self.sink.emit(AppEvent::PetMoodChanged {
                mood,
                transient: None,
            });
        }
    }

    pub fn set_low_battery_mood(&self, low: bool) {
        let transition = self
            .coordinator
            .lock()
            .ok()
            .and_then(|mut m| m.set_low_battery(low));
        if let Some(mood) = transition {
            self.sink.emit(AppEvent::PetMoodChanged {
                mood,
                transient: None,
            });
        }
    }

    pub fn set_media_state(&self, playing: bool, is_music: bool) {
        let transition = self
            .coordinator
            .lock()
            .ok()
            .and_then(|mut m| m.set_media_state(playing, is_music));
        if let Some(mood) = transition {
            self.sink.emit(AppEvent::PetMoodChanged {
                mood,
                transient: None,
            });
        }
    }

    pub fn set_agent_mood(&self, mood: Option<&str>) {
        let transition = self
            .coordinator
            .lock()
            .ok()
            .and_then(|mut m| m.set_agent_mood(mood));
        if let Some(mood) = transition {
            self.sink.emit(AppEvent::PetMoodChanged {
                mood,
                transient: None,
            });
        }
    }

    pub fn trigger_transient_mood(&self, mood: &str) {
        self.sink.emit(AppEvent::PetMoodChanged {
            mood: mood.to_string(),
            transient: Some(true),
        });
    }

    pub fn trigger_transient_mood_with_cd(&self, key: &str, mood: &str, cd_secs: u64) {
        let allowed = self
            .cooldowns
            .lock()
            .map(|mut cd| {
                cd.check_and_mark(
                    key,
                    std::time::Duration::from_secs(cd_secs),
                    std::time::Instant::now(),
                )
            })
            .unwrap_or(false);
        if allowed {
            self.trigger_transient_mood(mood);
        }
    }

    pub fn trigger_pet_action(&self, action: &str, arg: Option<&str>, value: Option<f32>) {
        self.sink.emit(AppEvent::PetActionRequested {
            action: action.to_string(),
            arg: arg.map(|s| s.to_string()),
            value,
        });
    }

    pub fn trigger_pet_action_with_cd(
        &self,
        key: &str,
        action: &str,
        arg: Option<&str>,
        value: Option<f32>,
        cd_secs: u64,
    ) {
        let allowed = self
            .cooldowns
            .lock()
            .map(|mut cd| {
                cd.check_and_mark(
                    key,
                    std::time::Duration::from_secs(cd_secs),
                    std::time::Instant::now(),
                )
            })
            .unwrap_or(false);
        if allowed {
            self.trigger_pet_action(action, arg, value);
        }
    }
}

pub type BoxModuleFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

pub trait Module: Send + Sync {
    fn manifest(&self) -> ModuleManifest;
    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture;
}

struct RunningHandle {
    cancel: CancellationToken,
    join: JoinHandle<()>,
}

struct Entry {
    module: Option<Arc<dyn Module>>,
    manifest: ModuleManifest,
    enabled: bool,
    settings: serde_json::Value,
    running: Option<RunningHandle>,
}

pub struct ModuleRegistry {
    entries: HashMap<String, Entry>,
    order: Vec<String>,
    ctx: Arc<ModuleContext>,
}

impl ModuleRegistry {
    pub fn new(sink: Arc<dyn ModuleEventSink>) -> Self {
        Self::with_storage(sink, None)
    }

    pub fn with_storage(sink: Arc<dyn ModuleEventSink>, storage: Option<Storage>) -> Self {
        let history_db = storage.as_ref().and_then(|s| match s.open_history_db() {
            Ok(db) => Some(db),
            Err(err) => {
                warn!("failed to open history.db: {}", err);
                None
            }
        });
        let ctx = Arc::new(ModuleContext {
            sink,
            coordinator: Arc::new(Mutex::new(PetSignalCoordinator::new())),
            cooldowns: Arc::new(Mutex::new(CooldownTracker::new())),
            data_cache: Arc::new(Mutex::new(HashMap::new())),
            storage,
            history_db,
        });
        Self {
            entries: HashMap::new(),
            order: Vec::new(),
            ctx,
        }
    }

    pub fn context(&self) -> Arc<ModuleContext> {
        self.ctx.clone()
    }

    pub fn register(&mut self, module: Arc<dyn Module>) {
        let manifest = module.manifest();
        let id = manifest.id.clone();
        if !self.entries.contains_key(&id) {
            self.order.push(id.clone());
        }
        self.entries.insert(
            id,
            Entry {
                module: Some(module),
                enabled: manifest.default_enabled,
                settings: serde_json::Value::Object(Default::default()),
                manifest,
                running: None,
            },
        );
    }

    pub fn register_placeholder(&mut self, manifest: ModuleManifest) {
        let id = manifest.id.clone();
        if !self.entries.contains_key(&id) {
            self.order.push(id.clone());
        }
        self.entries.insert(
            id,
            Entry {
                module: None,
                enabled: false,
                settings: serde_json::Value::Object(Default::default()),
                manifest,
                running: None,
            },
        );
    }

    /// Apply persisted module configs and start all enabled runnable modules.
    /// Must be called inside a Tokio runtime context.
    pub fn apply_configs(&mut self, configs: &HashMap<String, ModuleConfig>) {
        let ids = self.order.clone();
        for id in ids {
            let cfg = configs.get(&id).cloned();
            if let Some(entry) = self.entries.get_mut(&id) {
                if entry.manifest.coming_soon {
                    entry.enabled = false;
                    continue;
                }
                if let Some(c) = cfg {
                    entry.enabled = c.enabled;
                    entry.settings = c.settings;
                } else {
                    entry.enabled = entry.manifest.default_enabled;
                }
            }
            let should_run = self
                .entries
                .get(&id)
                .map(|e| e.enabled && !e.manifest.coming_soon)
                .unwrap_or(false);
            if should_run {
                let _ = self.enable(&id);
            }
        }
    }

    pub fn enable(&mut self, id: &str) -> Result<(), ModuleError> {
        let entry = self
            .entries
            .get_mut(id)
            .ok_or_else(|| ModuleError::UnknownModule(id.to_string()))?;
        if entry.manifest.coming_soon {
            return Err(ModuleError::ComingSoon(id.to_string()));
        }
        entry.enabled = true;

        if entry.running.is_none() {
            if let Some(module) = entry.module.clone() {
                let cancel = CancellationToken::new();
                let child_cancel = cancel.clone();
                let settings = entry.settings.clone();
                let ctx = self.ctx.clone();
                let mod_id = id.to_string();
                info!("starting module '{}'", mod_id);
                let fut = module.start(settings, ctx, child_cancel);
                let join = tokio::spawn(fut);
                entry.running = Some(RunningHandle { cancel, join });
            }
        }

        let running = entry.running.is_some();
        self.ctx.sink.emit(AppEvent::ModuleStateChanged {
            module_id: id.to_string(),
            enabled: true,
            running,
        });
        Ok(())
    }

    pub fn disable(&mut self, id: &str) -> Result<(), ModuleError> {
        let entry = self
            .entries
            .get_mut(id)
            .ok_or_else(|| ModuleError::UnknownModule(id.to_string()))?;
        entry.enabled = false;

        if let Some(handle) = entry.running.take() {
            info!("stopping module '{}' via CancellationToken", id);
            handle.cancel.cancel();
            // Detach abort guard if the task ignores cancellation, though well-behaved
            // modules exit immediately on cancel.cancelled().
            drop(handle.join);
        }

        if let Ok(mut cache) = self.ctx.data_cache.lock() {
            cache.remove(id);
        }
        match id {
            "sysinfo" => self.ctx.reset_pet_mapper_if_idle(),
            "pomodoro-focus" => {
                self.ctx.set_focus_mood(false);
                self.ctx.trigger_pet_action("progress", None, None);
            }
            "wireless-battery" => self.ctx.set_low_battery_mood(false),
            "ai-agent-hud" => self.ctx.set_agent_mood(None),
            "media-smtc" => self.ctx.set_media_state(false, false),
            _ => {}
        }

        self.ctx.sink.emit(AppEvent::ModuleStateChanged {
            module_id: id.to_string(),
            enabled: false,
            running: false,
        });
        Ok(())
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), ModuleError> {
        if enabled {
            self.enable(id)
        } else {
            self.disable(id)
        }
    }

    pub fn update_settings(&mut self, id: &str, settings: serde_json::Value) -> Result<(), ModuleError> {
        let entry = self
            .entries
            .get_mut(id)
            .ok_or_else(|| ModuleError::UnknownModule(id.to_string()))?;
        entry.settings = settings;
        Ok(())
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.entries
            .get(id)
            .and_then(|e| e.running.as_ref())
            .map(|h| !h.join.is_finished())
            .unwrap_or(false)
    }

    pub fn statuses(&self) -> Vec<ModuleStatus> {
        let cache = self.ctx.data_cache.lock().ok();
        self.order
            .iter()
            .filter_map(|id| self.entries.get(id))
            .map(|e| ModuleStatus {
                manifest: e.manifest.clone(),
                enabled: e.enabled,
                running: e.running.is_some(),
                last_data: cache
                    .as_ref()
                    .and_then(|c| c.get(&e.manifest.id).cloned()),
            })
            .collect()
    }

    pub fn snapshot_data(&self) -> HashMap<String, serde_json::Value> {
        self.ctx
            .data_cache
            .lock()
            .map(|c| c.clone())
            .unwrap_or_default()
    }

    pub fn export_configs(&self) -> HashMap<String, ModuleConfig> {
        let mut out = HashMap::new();
        for id in &self.order {
            if let Some(e) = self.entries.get(id) {
                if !e.manifest.coming_soon {
                    out.insert(
                        id.clone(),
                        ModuleConfig {
                            enabled: e.enabled,
                            settings: e.settings.clone(),
                        },
                    );
                }
            }
        }
        out
    }

    pub fn shutdown_all(&mut self) {
        let ids = self.order.clone();
        for id in ids {
            if let Some(entry) = self.entries.get_mut(&id) {
                if let Some(handle) = entry.running.take() {
                    warn!("shutting down module '{}'", id);
                    handle.cancel.cancel();
                }
            }
        }
    }
}

pub fn is_local_night_hour() -> bool {
    use chrono::Timelike;
    let h = chrono::Local::now().hour();
    h >= 23 || h < 6
}

pub fn placeholder_manifests() -> Vec<ModuleManifest> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hanbao_core::ModuleCategory;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    struct DummySink {
        events: Mutex<Vec<AppEvent>>,
    }

    impl ModuleEventSink for DummySink {
        fn emit(&self, event: AppEvent) {
            self.events.lock().unwrap().push(event);
        }
    }

    struct DummyModule {
        started: Arc<AtomicBool>,
        cancelled: Arc<AtomicBool>,
    }

    impl Module for DummyModule {
        fn manifest(&self) -> ModuleManifest {
            ModuleManifest {
                id: "dummy".to_string(),
                name: "Dummy".to_string(),
                description: "Test module".to_string(),
                category: ModuleCategory::System,
                icon: "cpu".to_string(),
                default_enabled: false,
                requires_permissions: vec![],
                phase: "Phase 0".to_string(),
                coming_soon: false,
                overhead_hint: "test".to_string(),
            }
        }

        fn start(
            &self,
            _settings: serde_json::Value,
            _ctx: Arc<ModuleContext>,
            cancel: CancellationToken,
        ) -> BoxModuleFuture {
            let started = self.started.clone();
            let cancelled = self.cancelled.clone();
            Box::pin(async move {
                started.store(true, Ordering::SeqCst);
                cancel.cancelled().await;
                cancelled.store(true, Ordering::SeqCst);
            })
        }
    }

    #[tokio::test]
    async fn hot_enable_and_disable_cancels_task() {
        let sink = Arc::new(DummySink {
            events: Mutex::new(Vec::new()),
        });
        let started = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicBool::new(false));

        let mut reg = ModuleRegistry::new(sink.clone());
        reg.register(Arc::new(DummyModule {
            started: started.clone(),
            cancelled: cancelled.clone(),
        }));

        assert!(!reg.is_running("dummy"));
        reg.enable("dummy").unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(started.load(Ordering::SeqCst));
        assert!(reg.is_running("dummy"));

        reg.disable("dummy").unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(cancelled.load(Ordering::SeqCst));
        assert!(!reg.is_running("dummy"));

        let events = sink.events.lock().unwrap();
        assert!(events.len() >= 2);
    }
}
