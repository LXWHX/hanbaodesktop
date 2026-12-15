use crate::catalog::{
    chest_threshold, exp_to_next, find_hat, find_palette, match_recipe, Rarity, DAILY_MILESTONES,
    HATS, PALETTES, RECIPES,
};
use crate::schema::{
    ActiveBuff, BuffKind, CatalogItemDto, ChestOpenResult, DailyReceiptDto, PetGameSnapshot,
    PetGameToast, PetSaveState, RecipeStatusDto, PET_SAVE_SCHEMA_VERSION,
};
use chrono::{Local, TimeZone};
use hanbao_core::ActivityEvent;

const MAX_INPUT_RATE_PER_SEC: f64 = 15.0;
const BASE_IDLE_COINS_PER_MIN: f64 = 0.4;
const BASE_IDLE_EXP_PER_MIN: f64 = 0.5;
const OFFLINE_RATE_RATIO: f64 = 0.5;
const LEVEL_BONUS_PER_LEVEL: f64 = 0.02;
const MAX_LEVEL_BONUS: f64 = 0.60;
const EXP_PER_INPUT: f64 = 0.04;
const CHEST_COOLDOWN_SECS: i64 = 45 * 60;
const MAX_CHEST_SLOTS: u32 = 3;
const DAILY_CHEST_CAP: u32 = 12;
const HEAT_PER_INPUT: f64 = 0.25;
const FEVER_DURATION_SECS: i64 = 45;
const FEVER_COOLDOWN_SECS: i64 = 120;
const FEVER_COINS_PER_50_TAPS: u64 = 1;
const HEAT_DECAY_IDLE_SECS: i64 = 3;
const HEAT_DECAY_PER_SEC: f64 = 3.0;
const MAX_OFFLINE_SECS: i64 = 8 * 3600;
const MIN_OFFLINE_SECS: i64 = 300;
const MAX_ACTIVE_BUFF_MULT: f64 = 2.5;
const POMODORO_DAILY_CAP: u32 = 12;
const WORD_BATCH_DAILY_CAP: u32 = 10;
const HEALTH_DAILY_CAP: u32 = 8;
const AGENT_COOLDOWN_SECS: i64 = 300;
const DUPLICATE_BONUS_EXP: u64 = 10;

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[derive(Debug, Default)]
pub struct EngineOutput {
    pub immediate_push: bool,
    pub dirty_state: bool,
    pub toasts: Vec<PetGameToast>,
}

pub struct PetGameEngine {
    pub state: PetSaveState,
    sizzle_heat: f64,
    fever_until: Option<i64>,
    fever_cooldown_until: Option<i64>,
    fever_coin_frac_acc: f64,
    last_input_at: Option<i64>,
    last_tick_at: Option<i64>,
    exp_frac_acc: f64,
    idle_coin_frac_acc: f64,
    idle_exp_frac_acc: f64,
}

impl PetGameEngine {
    pub fn new(mut state: PetSaveState, now_ts: i64) -> Self {
        state.schema_version = PET_SAVE_SCHEMA_VERSION;
        if state.idle.last_settled_at == 0 {
            state.idle.last_settled_at = now_ts;
        }
        let mut engine = Self {
            state,
            sizzle_heat: 0.0,
            fever_until: None,
            fever_cooldown_until: None,
            fever_coin_frac_acc: 0.0,
            last_input_at: None,
            last_tick_at: Some(now_ts),
            exp_frac_acc: 0.0,
            idle_coin_frac_acc: 0.0,
            idle_exp_frac_acc: 0.0,
        };
        engine.ensure_date(now_ts);
        engine.sync_chest_slots(now_ts);
        engine
    }

    pub fn date_string(ts: i64) -> String {
        Local
            .timestamp_opt(ts, 0)
            .single()
            .unwrap_or_else(Local::now)
            .format("%Y-%m-%d")
            .to_string()
    }

    fn ensure_date(&mut self, now_ts: i64) -> bool {
        let today = Self::date_string(now_ts);
        if self.state.daily_caps.date.is_empty() {
            self.state.daily_caps.date = today;
            return false;
        }
        if self.state.daily_caps.date != today {
            self.state.daily_caps.date = today;
            self.state.daily_caps.pomodoro_count = 0;
            self.state.daily_caps.word_batch_count = 0;
            self.state.daily_caps.health_count = 0;
            self.state.daily_caps.milestones_claimed.clear();
            self.state.input_stats.today_taps = 0;
            self.state.input_stats.today_chests_earned = 0;
            self.state.input_stats.daily_stack_layers = 0;
            self.state.input_stats.today_overflow_taps = 0;
            self.state.input_stats.today_overflow_coins_claimed = 0;
            // Preserve unopened_chests, chest_progress, lifetime_taps, lifetime_chests_earned, and max_daily_stack across day rollover.
            return true;
        }
        false
    }

    fn prune_expired_buffs(&mut self, now_ts: i64) {
        self.state.active_buffs.retain(|b| b.expires_at > now_ts);
    }

    fn upsert_buff(&mut self, buff: ActiveBuff) {
        if let Some(existing) = self.state.active_buffs.iter_mut().find(|b| b.id == buff.id) {
            *existing = buff;
        } else {
            self.state.active_buffs.push(buff);
        }
    }

    fn active_idle_buff_mult(&self, now_ts: i64) -> f64 {
        let mut mult = 1.0;
        for b in &self.state.active_buffs {
            if b.expires_at > now_ts && b.kind == BuffKind::IdleMult {
                mult *= b.mult;
            }
        }
        mult.min(MAX_ACTIVE_BUFF_MULT)
    }

    fn active_tap_buff_mult(&self, now_ts: i64) -> f64 {
        let mut mult = 1.0;
        for b in &self.state.active_buffs {
            if b.expires_at > now_ts && b.kind == BuffKind::TapMult {
                mult *= b.mult;
            }
        }
        mult.min(MAX_ACTIVE_BUFF_MULT)
    }

    fn base_idle_mult(&self) -> f64 {
        let level_bonus =
            ((self.state.level.saturating_sub(1) as f64) * LEVEL_BONUS_PER_LEVEL).min(MAX_LEVEL_BONUS);
        let recipe_bonus = (self.state.discovered_recipes.len() as f64) * 0.04;
        1.0 + level_bonus + recipe_bonus
    }

    pub fn idle_coins_per_min(&self, now_ts: i64) -> f64 {
        BASE_IDLE_COINS_PER_MIN * self.base_idle_mult() * self.active_idle_buff_mult(now_ts)
    }

    pub fn is_fever(&self, now_ts: i64) -> bool {
        self.fever_until.map(|u| u > now_ts).unwrap_or(false)
    }

    pub fn is_fever_cooldown(&self, now_ts: i64) -> bool {
        self.fever_cooldown_until
            .map(|u| u > now_ts)
            .unwrap_or(false)
    }

    fn sync_fever(&mut self, now_ts: i64, out: &mut EngineOutput) {
        if let Some(until) = self.fever_until {
            if now_ts >= until {
                self.fever_until = None;
                self.sizzle_heat = 0.0;
                self.fever_coin_frac_acc = 0.0;
                self.fever_cooldown_until = Some(until + FEVER_COOLDOWN_SECS);
                out.immediate_push = true;
            }
        }
        if let Some(cd_until) = self.fever_cooldown_until {
            if now_ts >= cd_until {
                self.fever_cooldown_until = None;
            }
        }
    }

    fn sync_chest_slots(&mut self, now_ts: i64) {
        if self.state.input_stats.chest_ready_slots > MAX_CHEST_SLOTS {
            self.state.input_stats.chest_ready_slots = MAX_CHEST_SLOTS;
        }
        if self.state.input_stats.next_chest_slot_at > now_ts + CHEST_COOLDOWN_SECS {
            self.state.input_stats.next_chest_slot_at = now_ts + CHEST_COOLDOWN_SECS;
        }

        if self.state.input_stats.chest_ready_slots < MAX_CHEST_SLOTS
            && self.state.input_stats.today_chests_earned < DAILY_CHEST_CAP
        {
            if self.state.input_stats.next_chest_slot_at == 0 {
                self.state.input_stats.next_chest_slot_at = now_ts + CHEST_COOLDOWN_SECS;
            } else if now_ts >= self.state.input_stats.next_chest_slot_at {
                let gained =
                    (1 + (now_ts - self.state.input_stats.next_chest_slot_at) / CHEST_COOLDOWN_SECS)
                        as u32;
                let new_slots = self
                    .state
                    .input_stats
                    .chest_ready_slots
                    .saturating_add(gained)
                    .min(MAX_CHEST_SLOTS);
                self.state.input_stats.chest_ready_slots = new_slots;
                if new_slots >= MAX_CHEST_SLOTS {
                    self.state.input_stats.next_chest_slot_at = 0;
                } else {
                    self.state.input_stats.next_chest_slot_at +=
                        (gained as i64) * CHEST_COOLDOWN_SECS;
                }
            }
        } else if self.state.input_stats.chest_ready_slots >= MAX_CHEST_SLOTS {
            self.state.input_stats.next_chest_slot_at = 0;
        }
    }

    fn add_exp(&mut self, whole_exp: u64, out: &mut EngineOutput) {
        if whole_exp == 0 {
            return;
        }
        self.state.exp += whole_exp;
        out.dirty_state = true;
        loop {
            let need = exp_to_next(self.state.level);
            if self.state.exp < need {
                break;
            }
            self.state.exp -= need;
            self.state.level += 1;
            out.immediate_push = true;
            let bonus_pct = (self.state.level.saturating_sub(1) * 2).min(60);
            out.toasts.push(PetGameToast {
                kind: "level_up".to_string(),
                title: format!("汉堡升级 Lv.{}", self.state.level),
                detail: format!("挂机基础速率 +{}%", bonus_pct),
            });
        }
    }

    fn add_chest_progress(&mut self, amount: f64, now_ts: i64, out: &mut EngineOutput) {
        if amount <= 0.0 {
            return;
        }
        self.sync_chest_slots(now_ts);
        self.state.input_stats.chest_progress += amount;
        out.dirty_state = true;

        while self.state.input_stats.chest_ready_slots > 0
            && self.state.input_stats.today_chests_earned < DAILY_CHEST_CAP
        {
            let target = chest_threshold(self.state.input_stats.lifetime_chests_earned) as f64;
            if self.state.input_stats.chest_progress < target {
                break;
            }
            self.state.input_stats.chest_progress -= target;
            self.state.input_stats.chest_ready_slots -= 1;
            self.state.input_stats.today_chests_earned += 1;
            self.state.input_stats.lifetime_chests_earned += 1;
            self.state.input_stats.unopened_chests += 1;
            if self.state.input_stats.chest_ready_slots < MAX_CHEST_SLOTS
                && self.state.input_stats.next_chest_slot_at == 0
            {
                self.state.input_stats.next_chest_slot_at = now_ts + CHEST_COOLDOWN_SECS;
            }
            out.immediate_push = true;
            out.toasts.push(PetGameToast {
                kind: "chest_ready".to_string(),
                title: "盲盒已就绪！".to_string(),
                detail: format!("待开启盲盒 ×{}", self.state.input_stats.unopened_chests),
            });
        }

        if self.state.input_stats.chest_ready_slots == 0
            || self.state.input_stats.today_chests_earned >= DAILY_CHEST_CAP
        {
            let target = chest_threshold(self.state.input_stats.lifetime_chests_earned) as f64;
            if self.state.input_stats.chest_progress > target {
                let overflow = (self.state.input_stats.chest_progress - target).floor() as u64;
                self.state.input_stats.chest_progress = target;
                if overflow > 0 {
                    self.state.input_stats.today_overflow_taps += overflow;
                    let target_coins =
                        ((self.state.input_stats.today_overflow_taps as f64 / 500.0).sqrt()
                            * 12.0)
                            .floor() as u64;
                    let delta = target_coins
                        .saturating_sub(self.state.input_stats.today_overflow_coins_claimed);
                    if delta > 0 {
                        self.state.cheese_coins += delta;
                        self.state.input_stats.today_overflow_coins_claimed = target_coins;
                        out.immediate_push = true;
                    }
                }
            }
        }
    }

    fn check_milestones(&mut self, out: &mut EngineOutput) {
        let today_taps = self.state.input_stats.today_taps;
        for m in DAILY_MILESTONES {
            if today_taps >= m.taps
                && !self
                    .state
                    .daily_caps
                    .milestones_claimed
                    .contains(&m.taps)
            {
                self.state.daily_caps.milestones_claimed.push(m.taps);
                self.state.cheese_coins += m.coins;
                if m.stack_layers > self.state.input_stats.daily_stack_layers {
                    self.state.input_stats.daily_stack_layers = m.stack_layers;
                }
                if self.state.input_stats.daily_stack_layers
                    > self.state.input_stats.max_daily_stack
                {
                    self.state.input_stats.max_daily_stack =
                        self.state.input_stats.daily_stack_layers;
                }
                out.immediate_push = true;
                out.dirty_state = true;
                out.toasts.push(PetGameToast {
                    kind: "milestone_reached".to_string(),
                    title: format!("今日叠层 +1：{}", m.label),
                    detail: format!("达成 {} 次敲击 · +{} 芝士币", m.taps, m.coins),
                });
            }
        }
    }

    pub fn settle_offline(&mut self, now_ts: i64) -> EngineOutput {
        let mut out = EngineOutput::default();
        if self.ensure_date(now_ts) {
            out.immediate_push = true;
            out.dirty_state = true;
        }
        self.sync_chest_slots(now_ts);
        self.prune_expired_buffs(now_ts);

        let last = self.state.idle.last_settled_at;
        if now_ts <= last {
            // Clock rollback protection: do not panic or grant negative/bogus coins.
            return out;
        }
        let elapsed = now_ts.saturating_sub(last).min(MAX_OFFLINE_SECS);
        if elapsed >= MIN_OFFLINE_SECS {
            let rate = self.idle_coins_per_min(now_ts);
            let coins = ((elapsed as f64 / 60.0) * rate * OFFLINE_RATE_RATIO).floor() as u64;
            if coins > 0 {
                self.state.idle.pending_offline_coins += coins;
                self.state.idle.pending_offline_secs += elapsed as u64;
                out.immediate_push = true;
                out.dirty_state = true;
            }
        }
        self.state.idle.last_settled_at = now_ts;
        out.dirty_state = true;
        out
    }

    pub fn on_input_summary(
        &mut self,
        keys: u32,
        clicks: u32,
        window_ms: u64,
        now_ts: i64,
    ) -> EngineOutput {
        let mut out = EngineOutput::default();
        if self.ensure_date(now_ts) {
            out.immediate_push = true;
        }
        self.prune_expired_buffs(now_ts);

        let raw_total = keys.saturating_add(clicks) as u64;
        if raw_total == 0 {
            return out;
        }

        let effective_window_ms = window_ms.max(100);
        let max_allowed = ((MAX_INPUT_RATE_PER_SEC * (effective_window_ms as f64) / 1000.0)
            .floor() as u64)
            .max(1);
        let effective = raw_total.min(max_allowed);

        self.state.input_stats.lifetime_taps += effective;
        self.state.input_stats.today_taps += effective;
        self.last_input_at = Some(now_ts);
        out.dirty_state = true;

        self.sync_chest_slots(now_ts);
        self.sync_fever(now_ts, &mut out);

        // Sizzle Heat & Sizzle Fever
        let was_fever = self.is_fever(now_ts);
        if !was_fever && !self.is_fever_cooldown(now_ts) {
            self.sizzle_heat = (self.sizzle_heat + (effective as f64) * HEAT_PER_INPUT).min(100.0);
            if self.sizzle_heat >= 100.0 {
                self.fever_until = Some(now_ts + FEVER_DURATION_SECS);
                self.fever_coin_frac_acc = 0.0;
                out.immediate_push = true;
                out.toasts.push(PetGameToast {
                    kind: "fever_started".to_string(),
                    title: "滋滋炙烤连击！".to_string(),
                    detail: "45 秒内每 50 次敲击 +1 芝士币".to_string(),
                });
            }
        }

        if self.is_fever(now_ts) {
            self.fever_coin_frac_acc +=
                (effective as f64) * (FEVER_COINS_PER_50_TAPS as f64 / 50.0);
            let bonus_coins = self.fever_coin_frac_acc.floor() as u64;
            if bonus_coins > 0 {
                self.fever_coin_frac_acc -= bonus_coins as f64;
                self.state.cheese_coins += bonus_coins;
            }
        }

        // Exp (+0.04 per input, accumulated fractionally)
        self.exp_frac_acc += (effective as f64) * EXP_PER_INPUT;
        let whole_exp = self.exp_frac_acc.floor() as u64;
        if whole_exp > 0 {
            self.exp_frac_acc -= whole_exp as f64;
            self.add_exp(whole_exp, &mut out);
        }

        // Chest progress (Fever no longer accelerates chest progress)
        let tap_mult = self.active_tap_buff_mult(now_ts);
        self.add_chest_progress((effective as f64) * tap_mult, now_ts, &mut out);

        // Daily milestones -> daily_stack_layers
        self.check_milestones(&mut out);

        out
    }

    pub fn on_tick(&mut self, now_ts: i64) -> EngineOutput {
        let mut out = EngineOutput::default();
        if self.ensure_date(now_ts) {
            out.immediate_push = true;
            out.dirty_state = true;
        }
        self.sync_chest_slots(now_ts);
        let prev_buff_len = self.state.active_buffs.len();
        self.prune_expired_buffs(now_ts);
        if self.state.active_buffs.len() != prev_buff_len {
            out.dirty_state = true;
        }

        let dt = self
            .last_tick_at
            .map(|prev| now_ts.saturating_sub(prev))
            .unwrap_or(1)
            .max(0);
        self.last_tick_at = Some(now_ts);

        // Check Fever expiration and cooldown
        self.sync_fever(now_ts, &mut out);
        if !self.is_fever(now_ts) && self.sizzle_heat > 0.0 && dt > 0 {
            let idle_secs = self
                .last_input_at
                .map(|t| now_ts.saturating_sub(t))
                .unwrap_or(HEAT_DECAY_IDLE_SECS + 1);
            if idle_secs > HEAT_DECAY_IDLE_SECS {
                let decay_secs = if let Some(last_in) = self.last_input_at {
                    let decay_start = last_in + HEAT_DECAY_IDLE_SECS;
                    let prev_ts = now_ts - dt;
                    let active_decay_start = prev_ts.max(decay_start);
                    now_ts.saturating_sub(active_decay_start)
                } else {
                    dt
                };
                if decay_secs > 0 {
                    self.sizzle_heat =
                        (self.sizzle_heat - (decay_secs as f64) * HEAT_DECAY_PER_SEC).max(0.0);
                }
            }
        }

        // Online idle settlement every 60s
        if now_ts > self.state.idle.last_settled_at {
            let elapsed = now_ts - self.state.idle.last_settled_at;
            if elapsed >= 60 {
                let mins = elapsed / 60;
                self.state.idle.last_settled_at += mins * 60;
                let coin_rate = self.idle_coins_per_min(now_ts);
                self.idle_coin_frac_acc += (mins as f64) * coin_rate;
                let coins = self.idle_coin_frac_acc.floor() as u64;
                if coins > 0 {
                    self.idle_coin_frac_acc -= coins as f64;
                    self.state.cheese_coins += coins;
                }
                let exp_rate =
                    BASE_IDLE_EXP_PER_MIN * self.base_idle_mult() * self.active_idle_buff_mult(now_ts);
                self.idle_exp_frac_acc += (mins as f64) * exp_rate;
                let exp = self.idle_exp_frac_acc.floor() as u64;
                if exp > 0 {
                    self.idle_exp_frac_acc -= exp as f64;
                    self.add_exp(exp, &mut out);
                }
                out.dirty_state = true;
            }
        } else if now_ts < self.state.idle.last_settled_at {
            // Clock jumped backwards; avoid locking online idle forever.
            self.state.idle.last_settled_at = now_ts;
        }

        out
    }

    pub fn on_activity_event(&mut self, event: &ActivityEvent, now_ts: i64) -> EngineOutput {
        let mut out = EngineOutput::default();
        if self.ensure_date(now_ts) {
            out.immediate_push = true;
            out.dirty_state = true;
        }
        self.prune_expired_buffs(now_ts);

        match event {
            ActivityEvent::InputActivitySummary {
                key_count,
                click_count,
                window_secs,
            } => {
                let window_ms = if *window_secs == 0 {
                    1500
                } else {
                    window_secs * 1000
                };
                return self.on_input_summary(*key_count, *click_count, window_ms, now_ts);
            }
            ActivityEvent::PomodoroCompleted { .. } => {
                if self.state.daily_caps.pomodoro_count < POMODORO_DAILY_CAP {
                    self.state.daily_caps.pomodoro_count += 1;
                    self.state.cheese_coins += 30;
                    self.add_exp(20, &mut out);
                    self.add_chest_progress(150.0, now_ts, &mut out);
                    self.upsert_buff(ActiveBuff {
                        id: "pomodoro_boost".to_string(),
                        label: "番茄专注 ×1.5".to_string(),
                        kind: BuffKind::IdleMult,
                        mult: 1.5,
                        expires_at: now_ts + 25 * 60,
                    });
                    out.immediate_push = true;
                    out.dirty_state = true;
                }
            }
            ActivityEvent::WordBatchCompleted { .. } => {
                if self.state.daily_caps.word_batch_count < WORD_BATCH_DAILY_CAP {
                    self.state.daily_caps.word_batch_count += 1;
                    self.state.cheese_coins += 15;
                    self.add_exp(10, &mut out);
                    self.upsert_buff(ActiveBuff {
                        id: "word_clarity".to_string(),
                        label: "单词澄明 ×1.2".to_string(),
                        kind: BuffKind::TapMult,
                        mult: 1.2,
                        expires_at: now_ts + 30 * 60,
                    });
                    out.immediate_push = true;
                    out.dirty_state = true;
                }
            }
            ActivityEvent::HealthCheckIn { .. } => {
                if self.state.daily_caps.health_count < HEALTH_DAILY_CAP {
                    self.state.daily_caps.health_count += 1;
                    self.state.cheese_coins += 10;
                    self.add_exp(8, &mut out);
                    self.upsert_buff(ActiveBuff {
                        id: "health_vitality".to_string(),
                        label: "元气满满 ×1.1".to_string(),
                        kind: BuffKind::IdleMult,
                        mult: 1.1,
                        expires_at: now_ts + 20 * 60,
                    });
                    out.immediate_push = true;
                    out.dirty_state = true;
                }
            }
            ActivityEvent::AgentTaskCompleted { agent } => {
                let last = self.state.daily_caps.last_agent_reward_at;
                if last == 0 || now_ts.saturating_sub(last) >= AGENT_COOLDOWN_SECS {
                    self.state.daily_caps.last_agent_reward_at = now_ts;
                    self.state.cheese_coins += 5;
                    self.add_exp(5, &mut out);
                    out.immediate_push = true;
                    out.dirty_state = true;
                    out.toasts.push(PetGameToast {
                        kind: "agent_cheer".to_string(),
                        title: "Agent 任务完成！".to_string(),
                        detail: format!("{agent} 交付成功 · +5 芝士币"),
                    });
                }
            }
        }

        out
    }

    pub fn claim_offline(&mut self, now_ts: i64) -> (u64, EngineOutput) {
        let mut out = EngineOutput::default();
        self.ensure_date(now_ts);
        let claimed = self.state.idle.pending_offline_coins;
        if claimed > 0 {
            self.state.cheese_coins += claimed;
            self.state.idle.pending_offline_coins = 0;
            self.state.idle.pending_offline_secs = 0;
            out.immediate_push = true;
            out.dirty_state = true;
            out.toasts.push(PetGameToast {
                kind: "offline_claimed".to_string(),
                title: "已领取离线收益".to_string(),
                detail: format!("+{claimed} 芝士币"),
            });
        }
        (claimed, out)
    }

    pub fn open_chest(
        &mut self,
        rng_seed: u64,
        now_ts: i64,
    ) -> Result<(ChestOpenResult, EngineOutput), String> {
        let mut out = EngineOutput::default();
        self.ensure_date(now_ts);
        self.prune_expired_buffs(now_ts);

        if self.state.input_stats.unopened_chests == 0 {
            return Err("暂无可开启的盲盒".to_string());
        }
        self.state.input_stats.unopened_chests -= 1;
        out.immediate_push = true;
        out.dirty_state = true;

        let mut rng = SplitMix64::new(rng_seed);

        self.state.pity.pulls_since_epic += 1;
        self.state.pity.pulls_since_legendary += 1;

        let rolled_rarity = if self.state.pity.pulls_since_legendary >= 30 {
            Rarity::Legendary
        } else if self.state.pity.pulls_since_epic >= 10 {
            let roll = (rng.next_u64() % 100) as u32;
            if roll < 17 {
                Rarity::Legendary
            } else {
                Rarity::Epic
            }
        } else {
            let roll = (rng.next_u64() % 100) as u32;
            let w_common = Rarity::Common.weight();
            let w_rare = w_common + Rarity::Rare.weight();
            let w_epic = w_rare + Rarity::Epic.weight();
            if roll < w_common {
                Rarity::Common
            } else if roll < w_rare {
                Rarity::Rare
            } else if roll < w_epic {
                Rarity::Epic
            } else {
                Rarity::Legendary
            }
        };

        match rolled_rarity {
            Rarity::Legendary => {
                self.state.pity.pulls_since_legendary = 0;
                self.state.pity.pulls_since_epic = 0;
            }
            Rarity::Epic => {
                self.state.pity.pulls_since_epic = 0;
            }
            Rarity::Common | Rarity::Rare => {}
        }

        #[derive(Clone, Copy)]
        struct GachaItem {
            slot: &'static str,
            id: &'static str,
            name: &'static str,
            price: u64,
            rarity: Rarity,
        }

        let collect_for_rarity = |r: Rarity| -> Vec<GachaItem> {
            let mut items = Vec::new();
            for p in PALETTES {
                if p.price > 0 && p.rarity == r {
                    items.push(GachaItem {
                        slot: "palette",
                        id: p.id,
                        name: p.name,
                        price: p.price,
                        rarity: p.rarity,
                    });
                }
            }
            for h in HATS {
                if h.price > 0 && h.rarity == r {
                    items.push(GachaItem {
                        slot: "hat",
                        id: h.id,
                        name: h.name,
                        price: h.price,
                        rarity: h.rarity,
                    });
                }
            }
            items
        };

        let fallback_order = match rolled_rarity {
            Rarity::Legendary => [Rarity::Legendary, Rarity::Epic, Rarity::Rare, Rarity::Common],
            Rarity::Epic => [Rarity::Epic, Rarity::Rare, Rarity::Common, Rarity::Legendary],
            Rarity::Rare => [Rarity::Rare, Rarity::Common, Rarity::Epic, Rarity::Legendary],
            Rarity::Common => [Rarity::Common, Rarity::Rare, Rarity::Epic, Rarity::Legendary],
        };

        let mut pool = Vec::new();
        let mut effective_rarity = rolled_rarity;
        for r in fallback_order {
            let candidates = collect_for_rarity(r);
            if !candidates.is_empty() {
                pool = candidates;
                effective_rarity = r;
                break;
            }
        }

        let is_owned = |item: &GachaItem| -> bool {
            if item.slot == "palette" {
                self.state.unlocked_palettes.iter().any(|x| x == item.id)
            } else {
                self.state.unlocked_hats.iter().any(|x| x == item.id)
            }
        };

        let chosen = if effective_rarity == Rarity::Legendary {
            let unowned: Vec<GachaItem> = pool.iter().copied().filter(|i| !is_owned(i)).collect();
            let active_pool = if !unowned.is_empty() { &unowned } else { &pool };
            let idx = (rng.next_u64() as usize) % active_pool.len();
            active_pool[idx]
        } else {
            let idx = (rng.next_u64() as usize) % pool.len();
            pool[idx]
        };

        let already_owned = is_owned(&chosen);
        let (
            reward_kind,
            item_id,
            item_slot,
            item_name,
            bonus_coins,
            bonus_exp,
            is_duplicate,
            duplicate_refund_coins,
        ) = if !already_owned {
            if chosen.slot == "palette" {
                self.state.unlocked_palettes.push(chosen.id.to_string());
            } else {
                self.state.unlocked_hats.push(chosen.id.to_string());
            }
            (
                chosen.slot.to_string(),
                Some(chosen.id.to_string()),
                Some(chosen.slot.to_string()),
                chosen.name.to_string(),
                0,
                0,
                false,
                0,
            )
        } else {
            let refund = chosen.rarity.duplicate_refund(chosen.price);
            self.state.cheese_coins += refund;
            self.add_exp(DUPLICATE_BONUS_EXP, &mut out);
            (
                "duplicate_refund".to_string(),
                Some(chosen.id.to_string()),
                Some(chosen.slot.to_string()),
                chosen.name.to_string(),
                refund,
                DUPLICATE_BONUS_EXP,
                true,
                refund,
            )
        };

        let result = ChestOpenResult {
            opened: true,
            reward_kind,
            item_id,
            item_slot,
            item_name,
            bonus_coins,
            bonus_exp,
            snapshot: self.snapshot(now_ts),
            rarity: chosen.rarity,
            is_duplicate,
            duplicate_refund_coins,
        };
        Ok((result, out))
    }

    pub fn unlock_item(
        &mut self,
        slot: &str,
        item_id: &str,
        now_ts: i64,
    ) -> Result<EngineOutput, String> {
        let mut out = EngineOutput::default();
        self.ensure_date(now_ts);
        match slot {
            "palette" => {
                let def = find_palette(item_id).ok_or_else(|| format!("未知配色: {item_id}"))?;
                if self.state.unlocked_palettes.iter().any(|x| x == item_id) {
                    return Ok(out);
                }
                if self.state.cheese_coins < def.price {
                    return Err(format!(
                        "芝士币不足（需要 {}，当前 {}）",
                        def.price, self.state.cheese_coins
                    ));
                }
                self.state.cheese_coins -= def.price;
                self.state.unlocked_palettes.push(item_id.to_string());
            }
            "hat" => {
                let def = find_hat(item_id).ok_or_else(|| format!("未知头饰: {item_id}"))?;
                if self.state.unlocked_hats.iter().any(|x| x == item_id) {
                    return Ok(out);
                }
                if self.state.cheese_coins < def.price {
                    return Err(format!(
                        "芝士币不足（需要 {}，当前 {}）",
                        def.price, self.state.cheese_coins
                    ));
                }
                self.state.cheese_coins -= def.price;
                self.state.unlocked_hats.push(item_id.to_string());
            }
            _ => return Err(format!("非法槽位: {slot}")),
        }
        out.immediate_push = true;
        out.dirty_state = true;
        Ok(out)
    }

    pub fn equip_item(
        &mut self,
        slot: &str,
        item_id: &str,
        now_ts: i64,
    ) -> Result<EngineOutput, String> {
        let mut out = EngineOutput::default();
        self.ensure_date(now_ts);
        match slot {
            "palette" => {
                if find_palette(item_id).is_none() {
                    return Err(format!("未知配色: {item_id}"));
                }
                if !self.state.unlocked_palettes.iter().any(|x| x == item_id) {
                    return Err("该配色尚未解锁".to_string());
                }
                self.state.equipped.palette = item_id.to_string();
            }
            "hat" => {
                if find_hat(item_id).is_none() {
                    return Err(format!("未知头饰: {item_id}"));
                }
                if !self.state.unlocked_hats.iter().any(|x| x == item_id) {
                    return Err("该头饰尚未解锁".to_string());
                }
                self.state.equipped.hat = item_id.to_string();
            }
            _ => return Err(format!("非法槽位: {slot}")),
        }

        if let Some(recipe) = match_recipe(&self.state.equipped.palette, &self.state.equipped.hat)
        {
            if !self
                .state
                .discovered_recipes
                .iter()
                .any(|id| id == recipe.id)
            {
                self.state.discovered_recipes.push(recipe.id.to_string());
                out.toasts.push(PetGameToast {
                    kind: "recipe_discovered".to_string(),
                    title: format!("发现隐藏菜谱 {}", recipe.name),
                    detail: "挂机速率永久 +4%".to_string(),
                });
            }
        }

        out.immediate_push = true;
        out.dirty_state = true;
        Ok(out)
    }

    pub fn snapshot(&self, now_ts: i64) -> PetGameSnapshot {
        let is_fever = self.is_fever(now_ts);
        let fever_remaining_secs = self
            .fever_until
            .map(|u| u.saturating_sub(now_ts).max(0) as u64)
            .unwrap_or(0);
        let fever_cooldown_remaining_secs = self
            .fever_cooldown_until
            .map(|u| u.saturating_sub(now_ts).max(0) as u64)
            .unwrap_or(0);
        let active_buff_mult = self.active_idle_buff_mult(now_ts);
        let level_bonus_pct = (self.state.level.saturating_sub(1) * 2).min(60);
        let recipe_bonus_pct = (self.state.discovered_recipes.len() as u32) * 4;
        let idle_coins_per_min = self.idle_coins_per_min(now_ts);
        let chest_target = chest_threshold(self.state.input_stats.lifetime_chests_earned);
        let chest_cooldown_remaining_secs = if self.state.input_stats.chest_ready_slots
            >= MAX_CHEST_SLOTS
            || self.state.input_stats.today_chests_earned >= DAILY_CHEST_CAP
            || self.state.input_stats.next_chest_slot_at <= 0
        {
            0
        } else {
            self.state
                .input_stats
                .next_chest_slot_at
                .saturating_sub(now_ts)
                .max(0) as u64
        };
        let next_milestone_taps = DAILY_MILESTONES
            .iter()
            .find(|m| self.state.input_stats.today_taps < m.taps)
            .map(|m| m.taps);

        let palettes = PALETTES
            .iter()
            .map(|p| CatalogItemDto {
                id: p.id.to_string(),
                name: p.name.to_string(),
                slot: "palette".to_string(),
                price: p.price,
                unlocked: self.state.unlocked_palettes.iter().any(|u| u == p.id),
                equipped: self.state.equipped.palette == p.id,
                rarity: p.rarity,
            })
            .collect();

        let hats = HATS
            .iter()
            .map(|h| CatalogItemDto {
                id: h.id.to_string(),
                name: h.name.to_string(),
                slot: "hat".to_string(),
                price: h.price,
                unlocked: self.state.unlocked_hats.iter().any(|u| u == h.id),
                equipped: self.state.equipped.hat == h.id,
                rarity: h.rarity,
            })
            .collect();

        let recipes = RECIPES
            .iter()
            .map(|r| {
                let discovered = self.state.discovered_recipes.iter().any(|d| d == r.id);
                RecipeStatusDto {
                    id: r.id.to_string(),
                    name: if discovered {
                        r.name.to_string()
                    } else {
                        "???".to_string()
                    },
                    palette: r.palette.to_string(),
                    hat: r.hat.to_string(),
                    discovered,
                    bonus_pct: 4,
                }
            })
            .collect();

        let active_buffs = self
            .state
            .active_buffs
            .iter()
            .filter(|b| b.expires_at > now_ts)
            .cloned()
            .collect();

        PetGameSnapshot {
            schema_version: self.state.schema_version,
            pet_id: self.state.pet_id.clone(),
            nickname: self.state.nickname.clone(),
            level: self.state.level,
            exp: self.state.exp,
            exp_to_next: exp_to_next(self.state.level),
            cheese_coins: self.state.cheese_coins,
            mood: self.state.mood.clone(),
            equipped: self.state.equipped.clone(),
            unlocked_palettes: self.state.unlocked_palettes.clone(),
            unlocked_hats: self.state.unlocked_hats.clone(),
            discovered_recipes: self.state.discovered_recipes.clone(),
            pending_offline_coins: self.state.idle.pending_offline_coins,
            pending_offline_secs: self.state.idle.pending_offline_secs,
            lifetime_taps: self.state.input_stats.lifetime_taps,
            today_taps: self.state.input_stats.today_taps,
            today_chests_earned: self.state.input_stats.today_chests_earned,
            chest_progress: self.state.input_stats.chest_progress,
            chest_target,
            unopened_chests: self.state.input_stats.unopened_chests,
            daily_stack_layers: self.state.input_stats.daily_stack_layers,
            max_daily_stack: self.state.input_stats.max_daily_stack,
            sizzle_heat: self.sizzle_heat,
            is_fever,
            fever_remaining_secs,
            idle_coins_per_min,
            level_bonus_pct,
            recipe_bonus_pct,
            active_buff_mult,
            active_buffs,
            palettes,
            hats,
            recipes,
            daily_receipt: DailyReceiptDto {
                date: self.state.daily_caps.date.clone(),
                today_taps: self.state.input_stats.today_taps,
                daily_stack_layers: self.state.input_stats.daily_stack_layers,
                max_daily_stack: self.state.input_stats.max_daily_stack,
                next_milestone_taps,
            },
            chest_ready_slots: self.state.input_stats.chest_ready_slots,
            chest_max_slots: MAX_CHEST_SLOTS,
            chest_cooldown_remaining_secs,
            daily_chest_cap: DAILY_CHEST_CAP,
            fever_cooldown_remaining_secs,
            epic_pity_count: self.state.pity.pulls_since_epic,
            legendary_pity_count: self.state.pity.pulls_since_legendary,
        }
    }
}
