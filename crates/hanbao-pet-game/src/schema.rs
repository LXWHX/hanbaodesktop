use crate::catalog::Rarity;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const PET_SAVE_SCHEMA_VERSION: u32 = 3;

static ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn generate_uuid_v4() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5A17_C0DE_1234_5678);
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut x = nanos ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut next64 = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let a = next64();
    let b = next64();
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&a.to_le_bytes());
    bytes[8..].copy_from_slice(&b.to_le_bytes());
    bytes[6] = (bytes[6] & 0x0F) | 0x40; // v4
    bytes[8] = (bytes[8] & 0x3F) | 0x80; // variant 1
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct EquippedCosmetics {
    pub palette: String,
    pub hat: String,
}

impl Default for EquippedCosmetics {
    fn default() -> Self {
        Self {
            palette: "none".to_string(),
            hat: "hat_none".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct IdleSaveState {
    pub last_settled_at: i64,
    pub pending_offline_coins: u64,
    pub pending_offline_secs: u64,
}

impl Default for IdleSaveState {
    fn default() -> Self {
        Self {
            last_settled_at: now_unix_secs(),
            pending_offline_coins: 0,
            pending_offline_secs: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct InputStatsSave {
    pub lifetime_taps: u64,
    pub today_taps: u64,
    pub today_chests_earned: u32,
    pub chest_progress: f64,
    pub unopened_chests: u32,
    pub daily_stack_layers: u8,
    pub max_daily_stack: u8,
    pub lifetime_chests_earned: u64,
    pub chest_ready_slots: u32,
    pub next_chest_slot_at: i64,
    pub today_overflow_taps: u64,
    pub today_overflow_coins_claimed: u64,
}

impl Default for InputStatsSave {
    fn default() -> Self {
        Self {
            lifetime_taps: 0,
            today_taps: 0,
            today_chests_earned: 0,
            chest_progress: 0.0,
            unopened_chests: 0,
            daily_stack_layers: 0,
            max_daily_stack: 0,
            lifetime_chests_earned: 0,
            chest_ready_slots: 1,
            next_chest_slot_at: 0,
            today_overflow_taps: 0,
            today_overflow_coins_claimed: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PitySaveState {
    pub pulls_since_epic: u32,
    pub pulls_since_legendary: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BuffKind {
    IdleMult,
    TapMult,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ActiveBuff {
    pub id: String,
    pub label: String,
    pub kind: BuffKind,
    pub mult: f64,
    pub expires_at: i64,
}

impl Default for ActiveBuff {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            kind: BuffKind::IdleMult,
            mult: 1.0,
            expires_at: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DailyCapsSave {
    pub date: String,
    pub pomodoro_count: u32,
    pub word_batch_count: u32,
    pub health_count: u32,
    pub last_agent_reward_at: i64,
    pub milestones_claimed: Vec<u64>,
}

impl Default for DailyCapsSave {
    fn default() -> Self {
        Self {
            date: String::new(),
            pomodoro_count: 0,
            word_batch_count: 0,
            health_count: 0,
            last_agent_reward_at: 0,
            milestones_claimed: Vec::new(),
        }
    }
}

/// Versioned pet gameplay save state stored in `%APPDATA%\hanbao\pet_state.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PetSaveState {
    pub schema_version: u32,
    pub pet_id: String,
    pub nickname: String,
    pub level: u32,
    pub exp: u64,
    pub cheese_coins: u64,
    pub mood: String,
    pub equipped: EquippedCosmetics,
    pub unlocked_palettes: Vec<String>,
    pub unlocked_hats: Vec<String>,
    pub discovered_recipes: Vec<String>,
    pub idle: IdleSaveState,
    pub input_stats: InputStatsSave,
    pub active_buffs: Vec<ActiveBuff>,
    pub daily_caps: DailyCapsSave,
    pub pity: PitySaveState,
}

impl Default for PetSaveState {
    fn default() -> Self {
        Self {
            schema_version: PET_SAVE_SCHEMA_VERSION,
            pet_id: generate_uuid_v4(),
            nickname: "小汉堡".to_string(),
            level: 1,
            exp: 0,
            cheese_coins: 0,
            mood: "chill".to_string(),
            equipped: EquippedCosmetics::default(),
            unlocked_palettes: vec!["none".to_string()],
            unlocked_hats: vec!["hat_none".to_string()],
            discovered_recipes: Vec::new(),
            idle: IdleSaveState::default(),
            input_stats: InputStatsSave::default(),
            active_buffs: Vec::new(),
            daily_caps: DailyCapsSave::default(),
            pity: PitySaveState::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogItemDto {
    pub id: String,
    pub name: String,
    pub slot: String,
    pub price: u64,
    pub unlocked: bool,
    pub equipped: bool,
    pub rarity: Rarity,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecipeStatusDto {
    pub id: String,
    pub name: String,
    pub palette: String,
    pub hat: String,
    pub discovered: bool,
    pub bonus_pct: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DailyReceiptDto {
    pub date: String,
    pub today_taps: u64,
    pub daily_stack_layers: u8,
    pub max_daily_stack: u8,
    pub next_milestone_taps: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PetGameSnapshot {
    pub schema_version: u32,
    pub pet_id: String,
    pub nickname: String,
    pub level: u32,
    pub exp: u64,
    pub exp_to_next: u64,
    pub cheese_coins: u64,
    pub mood: String,
    pub equipped: EquippedCosmetics,
    pub unlocked_palettes: Vec<String>,
    pub unlocked_hats: Vec<String>,
    pub discovered_recipes: Vec<String>,
    pub pending_offline_coins: u64,
    pub pending_offline_secs: u64,
    pub lifetime_taps: u64,
    pub today_taps: u64,
    pub today_chests_earned: u32,
    pub chest_progress: f64,
    pub chest_target: u64,
    pub unopened_chests: u32,
    pub daily_stack_layers: u8,
    pub max_daily_stack: u8,
    pub sizzle_heat: f64,
    pub is_fever: bool,
    pub fever_remaining_secs: u64,
    pub idle_coins_per_min: f64,
    pub level_bonus_pct: u32,
    pub recipe_bonus_pct: u32,
    pub active_buff_mult: f64,
    pub active_buffs: Vec<ActiveBuff>,
    pub palettes: Vec<CatalogItemDto>,
    pub hats: Vec<CatalogItemDto>,
    pub recipes: Vec<RecipeStatusDto>,
    pub daily_receipt: DailyReceiptDto,
    pub chest_ready_slots: u32,
    pub chest_max_slots: u32,
    pub chest_cooldown_remaining_secs: u64,
    pub daily_chest_cap: u32,
    pub fever_cooldown_remaining_secs: u64,
    pub epic_pity_count: u32,
    pub legendary_pity_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChestOpenResult {
    pub opened: bool,
    pub reward_kind: String,
    pub item_id: Option<String>,
    pub item_slot: Option<String>,
    pub item_name: String,
    pub bonus_coins: u64,
    pub bonus_exp: u64,
    pub snapshot: PetGameSnapshot,
    pub rarity: Rarity,
    pub is_duplicate: bool,
    pub duplicate_refund_coins: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PetGameToast {
    pub kind: String,
    pub title: String,
    pub detail: String,
}
