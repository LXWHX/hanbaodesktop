pub mod catalog;
pub mod engine;
pub mod schema;
pub mod storage;

pub use engine::{EngineOutput, PetGameEngine};
pub use schema::{
    ActiveBuff, BuffKind, CatalogItemDto, ChestOpenResult, DailyCapsSave, DailyReceiptDto,
    EquippedCosmetics, IdleSaveState, InputStatsSave, PetGameSnapshot, PetGameToast, PetSaveState,
    RecipeStatusDto, PET_SAVE_SCHEMA_VERSION,
};
pub use tokio_util::sync::CancellationToken;

use hanbao_core::ActivityEvent;
use schema::now_unix_secs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use storage::{load_pet_state, save_pet_state_atomic};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::{debug, warn};

/// Downstream pet-gameplay runtime that consumes factual `ActivityEvent`s
/// and manages `%APPDATA%\hanbao\pet_state.json`.
pub struct PetGameRuntime {
    save_path: PathBuf,
    engine: Arc<Mutex<PetGameEngine>>,
}

impl PetGameRuntime {
    pub fn new(data_dir: PathBuf) -> Self {
        let save_path = data_dir.join("pet_state.json");
        let loaded = load_pet_state(&save_path);
        let now = now_unix_secs();
        let mut engine = PetGameEngine::new(loaded, now);
        let out = engine.settle_offline(now);
        if out.dirty_state {
            if let Err(err) = save_pet_state_atomic(&save_path, &engine.state) {
                warn!(?save_path, "failed to save initial settled pet_state.json: {err}");
            }
        }
        Self {
            save_path,
            engine: Arc::new(Mutex::new(engine)),
        }
    }

    pub fn save_path(&self) -> PathBuf {
        self.save_path.clone()
    }

    pub fn flush_save(&self) {
        match self.engine.lock() {
            Ok(guard) => {
                if let Err(err) = save_pet_state_atomic(&self.save_path, &guard.state) {
                    warn!(save_path = ?self.save_path, "failed to flush pet_state.json on exit: {err}");
                }
            }
            Err(err) => {
                warn!(save_path = ?self.save_path, "failed to lock pet-game engine on exit: {err}");
            }
        }
    }

    pub fn snapshot(&self) -> PetGameSnapshot {
        let now = now_unix_secs();
        let guard = self.engine.lock().expect("pet-game engine lock poisoned");
        guard.snapshot(now)
    }

    pub fn claim_offline(&self) -> Result<(PetGameSnapshot, Vec<PetGameToast>), String> {
        let now = now_unix_secs();
        let mut guard = self
            .engine
            .lock()
            .map_err(|_| "pet-game engine lock poisoned".to_string())?;
        let (_, out) = guard.claim_offline(now);
        let snap = guard.snapshot(now);
        if out.dirty_state {
            save_pet_state_atomic(&self.save_path, &guard.state)
                .map_err(|e| format!("failed to persist pet_state.json: {e}"))?;
        }
        Ok((snap, out.toasts))
    }

    pub fn open_chest(&self) -> Result<(ChestOpenResult, Vec<PetGameToast>), String> {
        let now = now_unix_secs();
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42);
        let mut guard = self
            .engine
            .lock()
            .map_err(|_| "pet-game engine lock poisoned".to_string())?;
        let (result, out) = guard.open_chest(seed, now)?;
        if out.dirty_state {
            save_pet_state_atomic(&self.save_path, &guard.state)
                .map_err(|e| format!("failed to persist pet_state.json: {e}"))?;
        }
        Ok((result, out.toasts))
    }

    pub fn equip_item(
        &self,
        slot: &str,
        item_id: &str,
    ) -> Result<(PetGameSnapshot, Vec<PetGameToast>), String> {
        let now = now_unix_secs();
        let mut guard = self
            .engine
            .lock()
            .map_err(|_| "pet-game engine lock poisoned".to_string())?;
        let out = guard.equip_item(slot, item_id, now)?;
        let snap = guard.snapshot(now);
        if out.dirty_state {
            save_pet_state_atomic(&self.save_path, &guard.state)
                .map_err(|e| format!("failed to persist pet_state.json: {e}"))?;
        }
        Ok((snap, out.toasts))
    }

    pub fn unlock_item(
        &self,
        slot: &str,
        item_id: &str,
    ) -> Result<(PetGameSnapshot, Vec<PetGameToast>), String> {
        let now = now_unix_secs();
        let mut guard = self
            .engine
            .lock()
            .map_err(|_| "pet-game engine lock poisoned".to_string())?;
        let out = guard.unlock_item(slot, item_id, now)?;
        let snap = guard.snapshot(now);
        if out.dirty_state {
            save_pet_state_atomic(&self.save_path, &guard.state)
                .map_err(|e| format!("failed to persist pet_state.json: {e}"))?;
        }
        Ok((snap, out.toasts))
    }

    /// Starts the background event consumer, 1s tick, throttled state emitter,
    /// and 30s throttled disk persistence until `cancel` is triggered.
    pub fn start<FState, FToast>(
        &self,
        mut activity_rx: broadcast::Receiver<ActivityEvent>,
        cancel: CancellationToken,
        on_state: FState,
        on_toast: FToast,
    ) -> JoinHandle<()>
    where
        FState: Fn(PetGameSnapshot) + Send + Sync + 'static,
        FToast: Fn(PetGameToast) + Send + Sync + 'static,
    {
        let save_path = self.save_path.clone();
        let engine = self.engine.clone();

        tokio::spawn(async move {
            debug!(?save_path, "hanbao-pet-game runtime started");
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            let mut last_push = Instant::now() - Duration::from_secs(10);
            let mut last_save = Instant::now();
            let mut pending_push = false;
            let mut dirty_disk = false;

            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        if let Ok(guard) = engine.lock() {
                            if let Err(err) = save_pet_state_atomic(&save_path, &guard.state) {
                                warn!(?save_path, "final pet_state.json save failed: {err}");
                            }
                        }
                        debug!("hanbao-pet-game runtime stopped");
                        break;
                    }
                    _ = ticker.tick() => {
                        let now = now_unix_secs();
                        let mut push_snap: Option<PetGameSnapshot> = None;
                        let mut toasts: Vec<PetGameToast> = Vec::new();
                        let mut save_clone: Option<PetSaveState> = None;

                        if let Ok(mut guard) = engine.lock() {
                            let prev_heat = guard.snapshot(now).sizzle_heat;
                            let out = guard.on_tick(now);
                            if out.dirty_state {
                                dirty_disk = true;
                            }
                            let snap = guard.snapshot(now);
                            if (snap.sizzle_heat - prev_heat).abs() > 0.01 || out.dirty_state {
                                pending_push = true;
                            }
                            if out.immediate_push || (pending_push && last_push.elapsed() >= Duration::from_millis(1500)) {
                                push_snap = Some(snap);
                                pending_push = false;
                                last_push = Instant::now();
                            }
                            toasts = out.toasts;
                            if dirty_disk && last_save.elapsed() >= Duration::from_secs(30) {
                                save_clone = Some(guard.state.clone());
                                dirty_disk = false;
                                last_save = Instant::now();
                            }
                        }

                        for t in toasts {
                            on_toast(t);
                        }
                        if let Some(snap) = push_snap {
                            on_state(snap);
                        }
                        if let Some(state) = save_clone {
                            if let Err(err) = save_pet_state_atomic(&save_path, &state) {
                                warn!(?save_path, "periodic pet_state.json save failed: {err}");
                            }
                        }
                    }
                    recv = activity_rx.recv() => {
                        match recv {
                            Ok(event) => {
                                let now = now_unix_secs();
                                let mut push_snap: Option<PetGameSnapshot> = None;
                                let mut toasts: Vec<PetGameToast> = Vec::new();
                                if let Ok(mut guard) = engine.lock() {
                                    let out = guard.on_activity_event(&event, now);
                                    if out.dirty_state {
                                        dirty_disk = true;
                                    }
                                    pending_push = true;
                                    if out.immediate_push || last_push.elapsed() >= Duration::from_millis(1500) {
                                        push_snap = Some(guard.snapshot(now));
                                        pending_push = false;
                                        last_push = Instant::now();
                                    }
                                    toasts = out.toasts;
                                }
                                for t in toasts {
                                    on_toast(t);
                                }
                                if let Some(snap) = push_snap {
                                    on_state(snap);
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(n)) => {
                                debug!(skipped = n, "hanbao-pet-game activity receiver lagged");
                            }
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::exp_to_next;

    fn base_ts() -> i64 {
        // 2026-12-14 12:00:00 UTC (safe mid-day in local TZ as well)
        1_797_249_600
    }

    #[test]
    fn staircase_chest_thresholds_and_day_rollover() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);

        // Chest 1: 100
        for _ in 0..10 {
            eng.on_input_summary(10, 0, 1000, t0);
        }
        assert_eq!(eng.state.input_stats.today_chests_earned, 1);
        assert_eq!(eng.state.input_stats.unopened_chests, 1);
        assert_eq!(eng.snapshot(t0).chest_target, 300);

        // Chest 2: +300
        for _ in 0..30 {
            eng.on_input_summary(10, 0, 1000, t0);
        }
        assert_eq!(eng.state.input_stats.today_chests_earned, 2);
        assert_eq!(eng.state.input_stats.unopened_chests, 2);
        assert_eq!(eng.snapshot(t0).chest_target, 600);

        // Chest 3: +600 (Fever accelerates, so feed controlled bursts or reset fever)
        // Simply feed until 3 earned, then check 4th target is 1000
        while eng.state.input_stats.today_chests_earned < 3 {
            eng.on_input_summary(10, 0, 1000, t0);
        }
        assert_eq!(eng.snapshot(t0).chest_target, 1000);

        // Next day: today_chests_earned resets, chest_target back to 100, unopened_chests preserved!
        let next_day = t0 + 86_400;
        let unopened_before = eng.state.input_stats.unopened_chests;
        eng.on_tick(next_day);
        assert_eq!(eng.state.input_stats.today_chests_earned, 0);
        assert_eq!(eng.snapshot(next_day).chest_target, 100);
        assert_eq!(eng.state.input_stats.unopened_chests, unopened_before);
    }

    #[test]
    fn input_rate_clamped_at_15_per_sec() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);
        eng.on_input_summary(200, 100, 1000, t0);
        assert_eq!(eng.state.input_stats.today_taps, 15);
        assert_eq!(eng.state.input_stats.lifetime_taps, 15);
    }

    #[test]
    fn sizzle_fever_boost_decay_and_reset() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);

        // 84 inputs * 1.2 = 100.8 -> triggers fever at 100.0
        for sec in 0..6 {
            eng.on_input_summary(14, 0, 1000, t0 + sec);
        }
        let snap = eng.snapshot(t0 + 5);
        assert!(snap.is_fever);
        assert_eq!(snap.sizzle_heat, 100.0);

        // During fever, 10 inputs yield 15.0 chest progress (x1.5)
        let before_prog = eng.state.input_stats.chest_progress;
        let before_chests = eng.state.input_stats.unopened_chests;
        eng.on_input_summary(10, 0, 1000, t0 + 10);
        let gained = (eng.state.input_stats.chest_progress - before_prog)
            + ((eng.state.input_stats.unopened_chests - before_chests) as f64) * 100.0;
        assert!((gained - 15.0).abs() < 0.5);

        // After 60s fever expires -> sizzle_heat resets to 30.0
        eng.on_tick(t0 + 66);
        let after_fever = eng.snapshot(t0 + 66);
        assert!(!after_fever.is_fever);
        assert!((after_fever.sizzle_heat - 30.0).abs() < 0.01);

        // Idle > 3s -> decays by -3.0/s
        // last_input_at was t0 + 10, so by t0 + 66 it is already > 3s idle.
        // Next 2 seconds of tick decay by 6.0 -> 24.0
        eng.on_tick(t0 + 68);
        assert!((eng.snapshot(t0 + 68).sizzle_heat - 24.0).abs() < 0.01);
    }

    #[test]
    fn hidden_recipe_discovery_once_and_bonus() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);
        eng.state.cheese_coins = 500;
        eng.unlock_item("hat", "hat_chef", t0).unwrap();

        let out1 = eng.equip_item("hat", "hat_chef", t0).unwrap();
        assert_eq!(out1.toasts.len(), 1);
        assert_eq!(out1.toasts[0].kind, "recipe_discovered");
        assert_eq!(eng.state.discovered_recipes, vec!["recipe_michelin_classic"]);
        assert_eq!(eng.snapshot(t0).recipe_bonus_pct, 4);

        // Re-equipping does not re-trigger
        eng.equip_item("hat", "hat_none", t0).unwrap();
        let out2 = eng.equip_item("hat", "hat_chef", t0).unwrap();
        assert!(out2.toasts.is_empty());
        assert_eq!(eng.state.discovered_recipes.len(), 1);
    }

    #[test]
    fn daily_stack_milestones_and_day_rollover() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);
        // Simulate taps via 1000-sec windows or loop
        for i in 0..1000 {
            eng.on_input_summary(10, 0, 1000, t0 + i);
        }
        assert_eq!(eng.state.input_stats.today_taps, 10_000);
        assert_eq!(eng.state.input_stats.daily_stack_layers, 4);
        assert_eq!(eng.state.input_stats.max_daily_stack, 4);
        assert_eq!(eng.state.cheese_coins, 15 + 25 + 40 + 80);

        let next_day = t0 + 86_400;
        eng.on_tick(next_day);
        assert_eq!(eng.state.input_stats.today_taps, 0);
        assert_eq!(eng.state.input_stats.daily_stack_layers, 0);
        assert_eq!(eng.state.input_stats.max_daily_stack, 4);
    }

    #[test]
    fn offline_bucket_bounds_and_rollback_safety() {
        let t0 = base_ts();

        // < 5 mins -> 0 coins
        let mut s1 = PetSaveState::default();
        s1.idle.last_settled_at = t0 - 200;
        let mut e1 = PetGameEngine::new(s1, t0);
        e1.settle_offline(t0);
        assert_eq!(e1.state.idle.pending_offline_coins, 0);

        // > 8 hours -> clamped at 8 hours (480 mins * 1.0 * 0.55 = 264)
        let mut s2 = PetSaveState::default();
        s2.idle.last_settled_at = t0 - 20 * 3600;
        let mut e2 = PetGameEngine::new(s2, t0);
        e2.settle_offline(t0);
        assert_eq!(e2.state.idle.pending_offline_coins, 264);

        // Clock rollback (now < last_settled_at) -> 0 and no panic
        let mut s3 = PetSaveState::default();
        s3.idle.last_settled_at = t0 + 5000;
        let mut e3 = PetGameEngine::new(s3, t0);
        e3.settle_offline(t0);
        assert_eq!(e3.state.idle.pending_offline_coins, 0);
    }

    #[test]
    fn chest_prioritizes_locked_pool_then_fallback_coins() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);
        eng.state.input_stats.unopened_chests = 10;

        // 4 locked palettes + 3 locked hats = 7 locked items
        for i in 0..7u64 {
            let (res, _) = eng.open_chest(i, t0).unwrap();
            assert_ne!(res.reward_kind, "coins");
        }
        assert_eq!(eng.state.unlocked_palettes.len(), 5);
        assert_eq!(eng.state.unlocked_hats.len(), 4);

        // 8th chest -> all unlocked -> +35 coins +15 exp
        let (res, _) = eng.open_chest(99, t0).unwrap();
        assert_eq!(res.reward_kind, "coins");
        assert_eq!(res.bonus_coins, 35);
        assert_eq!(res.bonus_exp, 15);
        assert_eq!(eng.state.cheese_coins, 35);
        assert_eq!(eng.state.exp, 15);
        assert_eq!(exp_to_next(1), 100);
    }

    #[test]
    fn storage_atomic_roundtrip_v1_compat_and_corrupt_backup() {
        let dir = std::env::temp_dir().join(format!(
            "hanbao_pet_game_test_{}_{}",
            std::process::id(),
            now_unix_secs()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pet_state.json");

        // 1) Normal atomic write & read
        let mut state = PetSaveState::default();
        state.cheese_coins = 420;
        state.level = 3;
        save_pet_state_atomic(&path, &state).unwrap();
        let loaded = load_pet_state(&path);
        assert_eq!(loaded.cheese_coins, 420);
        assert_eq!(loaded.level, 3);
        assert_eq!(loaded.schema_version, PET_SAVE_SCHEMA_VERSION);

        // 2) v1 schema compatibility
        std::fs::write(&path, r#"{"schema_version": 1}"#).unwrap();
        let v1_loaded = load_pet_state(&path);
        assert_eq!(v1_loaded.schema_version, 2);
        assert_eq!(v1_loaded.equipped.palette, "none");
        assert_eq!(v1_loaded.equipped.hat, "hat_none");

        // 3) Corrupt JSON -> backed up to .bak and returns default
        std::fs::write(&path, "{broken json").unwrap();
        let fallback = load_pet_state(&path);
        assert_eq!(fallback.schema_version, 2);
        assert!(path.with_extension("json.bak").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
