pub mod catalog;
pub mod engine;
pub mod schema;
pub mod storage;

pub use catalog::Rarity;
pub use engine::{EngineOutput, PetGameEngine};
pub use schema::{
    ActiveBuff, BuffKind, CatalogItemDto, ChestOpenResult, DailyCapsSave, DailyReceiptDto,
    EquippedCosmetics, IdleSaveState, InputStatsSave, PetGameSnapshot, PetGameToast, PetSaveState,
    PitySaveState, RecipeStatusDto, PET_SAVE_SCHEMA_VERSION,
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
    use crate::catalog::{chest_threshold, exp_to_next, find_hat, find_palette};

    fn base_ts() -> i64 {
        // 2026-12-14 12:00:00 UTC (safe mid-day in local TZ as well)
        1_797_249_600
    }

    #[test]
    fn dual_gate_chest_tutorial_cooldown_and_daily_cap() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);

        assert_eq!(eng.snapshot(t0).chest_target, 300);
        assert_eq!(eng.snapshot(t0).chest_ready_slots, 1);

        // 1. First lifetime chest at 300 taps
        for i in 0..30 {
            eng.on_input_summary(10, 0, 1000, t0 + i);
        }
        assert_eq!(eng.state.input_stats.today_chests_earned, 1);
        assert_eq!(eng.state.input_stats.lifetime_chests_earned, 1);
        assert_eq!(eng.state.input_stats.unopened_chests, 1);
        assert_eq!(eng.state.input_stats.chest_ready_slots, 0);
        assert_eq!(eng.snapshot(t0 + 29).chest_target, 1_500);

        // 2. No ready slots -> 1,500 taps do NOT produce a chest, progress caps at 1,500
        for i in 0..150 {
            eng.on_input_summary(10, 0, 1000, t0 + 30 + i);
        }
        assert_eq!(eng.state.input_stats.today_chests_earned, 1);
        assert_eq!(eng.state.input_stats.unopened_chests, 1);
        assert_eq!(eng.state.input_stats.chest_progress, 1_500.0);

        // 3. After 45 minutes (2700s), 1 slot recovers; next input immediately grants the chest
        let t_45m = t0 + 29 + 45 * 60;
        eng.on_tick(t_45m);
        assert_eq!(eng.state.input_stats.chest_ready_slots, 1);
        eng.on_input_summary(1, 0, 1000, t_45m + 1);
        assert_eq!(eng.state.input_stats.today_chests_earned, 2);
        assert_eq!(eng.state.input_stats.lifetime_chests_earned, 2);
        assert_eq!(eng.state.input_stats.unopened_chests, 2);

        // 4. Day rollover: today_chests_earned resets, lifetime_chests_earned & unopened_chests preserved,
        //    chest_target stays 1,500 (never resets back to 300)
        let next_day = t_45m + 86_400;
        eng.on_tick(next_day);
        assert_eq!(eng.state.input_stats.today_chests_earned, 0);
        assert_eq!(eng.state.input_stats.lifetime_chests_earned, 2);
        assert_eq!(eng.state.input_stats.unopened_chests, 2);
        assert_eq!(eng.snapshot(next_day).chest_target, 1_500);

        // 5. Daily cap of 12 chests within the same calendar day (advance to morning so 15 iterations don't cross midnight)
        let mut t_cur = next_day + 12 * 3600;
        for _ in 0..15 {
            t_cur += 45 * 60; // recover 1 slot (45m)
            for _ in 0..150 {
                t_cur += 1;
                eng.on_input_summary(10, 0, 1000, t_cur);
            }
        }
        assert_eq!(eng.state.input_stats.today_chests_earned, 12);
        assert_eq!(eng.snapshot(t_cur).daily_chest_cap, 12);
    }

    #[test]
    fn overflow_taps_grant_diminishing_coins_and_reset_daily() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);

        // Exhaust the initial 1 slot (300 taps)
        for i in 0..30 {
            eng.on_input_summary(10, 0, 1000, t0 + i);
        }
        assert_eq!(eng.state.input_stats.chest_ready_slots, 0);

        // Fill progress buffer up to 1,500 (still 0 overflow taps)
        for i in 0..150 {
            eng.on_input_summary(10, 0, 1000, t0 + 30 + i);
        }
        assert_eq!(eng.state.input_stats.today_overflow_taps, 0);

        // 350 overflow taps (< 400 so no Fever) -> floor(sqrt(350/500) * 12) = 10 coins
        let mut t_ov = t0 + 200;
        eng.on_tick(t_ov); // decay any prior heat and settle idle before snapshot
        let coins_at_0 = eng.state.cheese_coins;
        for _ in 0..35 {
            eng.on_input_summary(10, 0, 1000, t_ov);
        }
        assert_eq!(eng.state.input_stats.today_overflow_taps, 350);
        assert_eq!(eng.state.input_stats.today_overflow_coins_claimed, 10);
        assert_eq!(eng.state.cheese_coins - coins_at_0, 10);

        // Decay heat, then 150 more overflow taps (total 500) -> floor(sqrt(500/500) * 12) = 12 coins (delta +2)
        t_ov += 40;
        eng.on_tick(t_ov);
        let coins_at_350 = eng.state.cheese_coins;
        for _ in 0..15 {
            eng.on_input_summary(10, 0, 1000, t_ov);
        }
        assert_eq!(eng.state.input_stats.today_overflow_taps, 500);
        assert_eq!(eng.state.input_stats.today_overflow_coins_claimed, 12);
        assert_eq!(eng.state.cheese_coins - coins_at_350, 2);

        // Another 1,500 overflow taps in 300-tap chunks (total 2,000) -> floor(sqrt(2000/500) * 12) = 24 coins (delta +12)
        for _ in 0..5 {
            t_ov += 40;
            eng.on_tick(t_ov);
            for _ in 0..30 {
                eng.on_input_summary(10, 0, 1000, t_ov);
            }
        }
        assert_eq!(eng.state.input_stats.today_overflow_taps, 2_000);
        assert_eq!(eng.state.input_stats.today_overflow_coins_claimed, 24);

        // Next day resets overflow counters
        let next_day = t0 + 86_400;
        eng.on_tick(next_day);
        assert_eq!(eng.state.input_stats.today_overflow_taps, 0);
        assert_eq!(eng.state.input_stats.today_overflow_coins_claimed, 0);
    }

    #[test]
    fn gacha_pity_epic_10_legendary_30_and_duplicate_refund() {
        let t0 = base_ts();

        // 1. Test 10-pull Epic+ pity
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);
        eng.state.input_stats.unopened_chests = 20;
        eng.state.pity.pulls_since_epic = 9;
        let (res10, _) = eng.open_chest(12345, t0).unwrap();
        assert!(matches!(res10.rarity, Rarity::Epic | Rarity::Legendary));
        assert_eq!(eng.state.pity.pulls_since_epic, 0);

        // 2. Test 30-pull Legendary pity prioritizes unowned Legendary
        let mut eng2 = PetGameEngine::new(PetSaveState::default(), t0);
        eng2.state.input_stats.unopened_chests = 5;
        eng2.state.pity.pulls_since_legendary = 29;
        eng2.state.pity.pulls_since_epic = 9;
        let (res30, _) = eng2.open_chest(777, t0).unwrap();
        assert_eq!(res30.rarity, Rarity::Legendary);
        assert!(!res30.is_duplicate);
        assert_eq!(res30.item_id.as_deref(), Some("hat_crown"));
        assert_eq!(eng2.state.pity.pulls_since_legendary, 0);
        assert_eq!(eng2.state.pity.pulls_since_epic, 0);

        // 3. Test duplicate refund (35% of price) when item already owned
        let mut eng3 = PetGameEngine::new(PetSaveState::default(), t0);
        // Unlock all non-default items so any pull is guaranteed duplicate
        for p in crate::catalog::PALETTES {
            if p.price > 0 {
                eng3.state.unlocked_palettes.push(p.id.to_string());
            }
        }
        for h in crate::catalog::HATS {
            if h.price > 0 {
                eng3.state.unlocked_hats.push(h.id.to_string());
            }
        }
        eng3.state.input_stats.unopened_chests = 2;
        eng3.state.pity.pulls_since_legendary = 29; // force Legendary (hat_crown, price 12_000)
        let (dup_res, _) = eng3.open_chest(1, t0).unwrap();
        assert!(dup_res.is_duplicate);
        assert_eq!(dup_res.reward_kind, "duplicate_refund");
        assert_eq!(dup_res.duplicate_refund_coins, 4_200); // 12_000 * 0.35
        assert_eq!(dup_res.bonus_coins, 4_200);
        assert_eq!(dup_res.bonus_exp, 10);
        assert_eq!(eng3.state.cheese_coins, 4_200);
        assert_eq!(eng3.state.pity.pulls_since_legendary, 0);
        assert_eq!(eng3.state.pity.pulls_since_epic, 0);
    }

    #[test]
    fn sizzle_fever_400_taps_coin_bonus_zero_reset_and_120s_cooldown() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);
        // Give 3 slots so chest progress isn't blocked by slot cap during observation
        eng.state.input_stats.chest_ready_slots = 3;

        // 400 inputs * 0.25 = 100.0 -> triggers Fever (duration 45s)
        for sec in 0..40 {
            eng.on_input_summary(10, 0, 1000, t0 + sec);
        }
        let snap = eng.snapshot(t0 + 39);
        assert!(snap.is_fever);
        assert_eq!(snap.sizzle_heat, 100.0);
        assert_eq!(snap.fever_remaining_secs, 45);

        // During Fever: chest progress is 1.0x (no 1.5x boost), and every 50 taps grants +1 cheese coin
        let coins_before = eng.state.cheese_coins;
        let prog_before = eng.state.input_stats.chest_progress;
        let chests_before = eng.state.input_stats.lifetime_chests_earned;
        for i in 0..10 {
            eng.on_input_summary(10, 0, 1000, t0 + 40 + i);
        }
        let coins_gained = eng.state.cheese_coins - coins_before;
        assert_eq!(coins_gained, 2); // 100 taps / 50 = 2 coins
        let total_prog_gained = (eng.state.input_stats.chest_progress - prog_before)
            + ((eng.state.input_stats.lifetime_chests_earned - chests_before) as f64) * 1_500.0;
        assert!((total_prog_gained - 100.0).abs() < 0.01);

        // After 45s fever expires (t0 + 39 + 45 = t0 + 84) -> heat resets to 0.0 and 120s cooldown begins
        eng.on_tick(t0 + 84);
        let after_fever = eng.snapshot(t0 + 84);
        assert!(!after_fever.is_fever);
        assert_eq!(after_fever.sizzle_heat, 0.0);
        assert_eq!(after_fever.fever_cooldown_remaining_secs, 120);

        // During 120s cooldown, heat does not increase
        eng.on_input_summary(15, 0, 1000, t0 + 100);
        assert_eq!(eng.snapshot(t0 + 100).sizzle_heat, 0.0);

        // After cooldown expires (t0 + 84 + 120 = t0 + 204), heat accumulates again
        eng.on_input_summary(10, 0, 1000, t0 + 205);
        assert!((eng.snapshot(t0 + 205).sizzle_heat - 2.5).abs() < 0.01);
    }

    #[test]
    fn polynomial_exp_and_level_bonus_cap_60_pct() {
        assert_eq!(exp_to_next(1), 150);
        assert_eq!(exp_to_next(10), 5_972);

        let t0 = base_ts();
        let mut state = PetSaveState::default();
        state.level = 50; // (50 - 1) * 2% = 98% -> capped at 60%
        let eng = PetGameEngine::new(state, t0);
        let snap = eng.snapshot(t0);
        assert_eq!(snap.level_bonus_pct, 60);
        // 0.4 * (1.0 + 0.60) = 0.64
        assert!((snap.idle_coins_per_min - 0.64).abs() < 1e-6);
    }

    #[test]
    fn five_tier_daily_milestones_and_rollover() {
        let t0 = base_ts();
        let mut eng = PetGameEngine::new(PetSaveState::default(), t0);
        // Feed 60,000 taps (4,000 seconds * 15 taps/s)
        for i in 0..4_000 {
            eng.on_input_summary(15, 0, 1000, t0 + i);
        }
        assert_eq!(eng.state.input_stats.today_taps, 60_000);
        assert_eq!(eng.state.input_stats.daily_stack_layers, 5);
        assert_eq!(eng.state.input_stats.max_daily_stack, 5);
        // Milestone coins: 25 + 40 + 60 + 80 + 100 = 305 (plus any fever/overflow coins)
        assert!(eng.state.cheese_coins >= 305);
        assert_eq!(eng.state.daily_caps.milestones_claimed.len(), 5);

        let next_day = t0 + 86_400;
        eng.on_tick(next_day);
        assert_eq!(eng.state.input_stats.today_taps, 0);
        assert_eq!(eng.state.input_stats.daily_stack_layers, 0);
        assert_eq!(eng.state.input_stats.max_daily_stack, 5);
        assert!(eng.state.daily_caps.milestones_claimed.is_empty());
    }

    #[test]
    fn offline_bucket_0_4_rate_and_rollback_safety() {
        let t0 = base_ts();

        // < 5 mins -> 0 coins
        let mut s1 = PetSaveState::default();
        s1.idle.last_settled_at = t0 - 200;
        let mut e1 = PetGameEngine::new(s1, t0);
        e1.settle_offline(t0);
        assert_eq!(e1.state.idle.pending_offline_coins, 0);

        // > 8 hours -> clamped at 8 hours (480 mins * 0.4 * 0.5 = 96)
        let mut s2 = PetSaveState::default();
        s2.idle.last_settled_at = t0 - 20 * 3600;
        let mut e2 = PetGameEngine::new(s2, t0);
        e2.settle_offline(t0);
        assert_eq!(e2.state.idle.pending_offline_coins, 96);

        // Clock rollback (now < last_settled_at) -> 0 and no panic
        let mut s3 = PetSaveState::default();
        s3.idle.last_settled_at = t0 + 5000;
        let mut e3 = PetGameEngine::new(s3, t0);
        e3.settle_offline(t0);
        assert_eq!(e3.state.idle.pending_offline_coins, 0);
    }

    #[test]
    fn storage_v1_v2_to_v3_migration_and_corrupt_backup() {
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
        assert_eq!(loaded.schema_version, 3);

        // 2) v1 schema compatibility
        std::fs::write(&path, r#"{"schema_version": 1}"#).unwrap();
        let v1_loaded = load_pet_state(&path);
        assert_eq!(v1_loaded.schema_version, 3);
        assert_eq!(v1_loaded.equipped.palette, "none");
        assert_eq!(v1_loaded.equipped.hat, "hat_none");
        assert_eq!(v1_loaded.input_stats.chest_ready_slots, 1);

        // 3) v2 schema migration preserving cosmetics, coins, unopened chests, and avoiding 300-tap tutorial re-trigger
        let v2_json = r#"{
            "schema_version": 2,
            "level": 4,
            "cheese_coins": 888,
            "unlocked_palettes": ["none", "matcha", "invalid_palette"],
            "unlocked_hats": ["hat_none", "hat_chef", "invalid_hat"],
            "equipped": { "palette": "matcha", "hat": "hat_chef" },
            "input_stats": {
                "lifetime_taps": 5000,
                "today_taps": 200,
                "today_chests_earned": 2,
                "unopened_chests": 3
            }
        }"#;
        std::fs::write(&path, v2_json).unwrap();
        let v2_loaded = load_pet_state(&path);
        assert_eq!(v2_loaded.schema_version, 3);
        assert_eq!(v2_loaded.cheese_coins, 888);
        assert_eq!(v2_loaded.input_stats.unopened_chests, 3);
        assert_eq!(v2_loaded.input_stats.lifetime_chests_earned, 2);
        assert_eq!(v2_loaded.input_stats.chest_ready_slots, 1);
        assert_eq!(v2_loaded.input_stats.next_chest_slot_at, 0);
        assert!(!v2_loaded.unlocked_palettes.contains(&"invalid_palette".to_string()));
        assert!(!v2_loaded.unlocked_hats.contains(&"invalid_hat".to_string()));
        assert_eq!(v2_loaded.equipped.palette, "matcha");
        assert_eq!(v2_loaded.equipped.hat, "hat_chef");

        // 4) Corrupt JSON -> backed up to .bak and returns default v3
        std::fs::write(&path, "{broken json").unwrap();
        let fallback = load_pet_state(&path);
        assert_eq!(fallback.schema_version, 3);
        assert!(path.with_extension("json.bak").exists());

        let _ = std::fs::remove_dir_all(&dir);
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
    fn rarity_weights_prices_and_duplicate_refunds() {
        assert_eq!(
            Rarity::Common.weight()
                + Rarity::Rare.weight()
                + Rarity::Epic.weight()
                + Rarity::Legendary.weight(),
            100
        );
        assert_eq!(Rarity::Common.default_price(), 400);
        assert_eq!(Rarity::Rare.default_price(), 1_500);
        assert_eq!(Rarity::Epic.default_price(), 4_000);
        assert_eq!(Rarity::Legendary.default_price(), 12_000);
        assert_eq!(Rarity::Common.duplicate_refund(0), 140);
        assert_eq!(Rarity::Common.duplicate_refund(400), 140);
        assert_eq!(Rarity::Rare.duplicate_refund(1_500), 525);
        assert_eq!(Rarity::Epic.duplicate_refund(4_000), 1_400);
        assert_eq!(Rarity::Legendary.duplicate_refund(12_000), 4_200);

        assert_eq!(find_palette("cyber").unwrap().rarity, Rarity::Epic);
        assert_eq!(find_hat("hat_crown").unwrap().rarity, Rarity::Legendary);
        assert_eq!(chest_threshold(0), 300);
        assert_eq!(chest_threshold(1), 1_500);
    }

    #[test]
    fn chest_slot_clock_rollback_and_multi_slot_recovery() {
        let t0 = base_ts();
        let mut state = PetSaveState::default();
        state.input_stats.chest_ready_slots = 0;
        state.input_stats.next_chest_slot_at = t0 + 99_999; // bogus future timestamp
        let mut eng = PetGameEngine::new(state, t0);
        // Should clamp next_chest_slot_at to at most now + 45*60
        assert!(eng.state.input_stats.next_chest_slot_at <= t0 + 45 * 60);

        // Advance 2 hours -> recovers up to MAX_CHEST_SLOTS (3) and clears next_chest_slot_at
        let t_later = t0 + 3 * 45 * 60;
        eng.on_tick(t_later);
        assert_eq!(eng.state.input_stats.chest_ready_slots, 3);
        assert_eq!(eng.state.input_stats.next_chest_slot_at, 0);
        assert_eq!(eng.snapshot(t_later).chest_cooldown_remaining_secs, 0);
    }
}
