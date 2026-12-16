use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use chrono::{Duration as ChronoDuration, Local};
use hanbao_core::{
    ModuleCategory, ModuleManifest, WordBookMetaDto, WordCardIntervalPreviewDto, WordCardItemDto,
    WordCardsPayload, WordCardsQuizOptionDto,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

const MAX_MISTAKES_PER_LANG: usize = 100;

// FSRS-5 default parameters (reference: open-spaced-repetition/rs-fsrs, MIT License)
const FSRS5_W: [f64; 19] = [
    0.4072, 1.1829, 3.1262, 15.4722, 7.2102, 0.5316, 1.0651, 0.0589, 1.5060, 0.1544, 1.0070,
    1.9395, 0.1100, 0.2960, 2.2698, 0.2315, 2.9898, 0.5165, 0.6621,
];
const REQUEST_RETENTION: f64 = 0.90;
const FSRS_DECAY: f64 = -0.5;
// (0.9^(1 / -0.5)) - 1 = 19 / 81
const FSRS_FACTOR: f64 = 19.0 / 81.0;
const LEARNING_STEPS_SEC: [u64; 2] = [60, 600];
const RELEARNING_STEPS_SEC: [u64; 1] = [600];

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn now_sec() -> u64 {
    now_ms() / 1000
}

fn today_key() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn yesterday_key() -> String {
    (Local::now() - ChronoDuration::days(1))
        .format("%Y-%m-%d")
        .to_string()
}

#[derive(Debug, Clone, Deserialize)]
struct WordBookEntry {
    id: String,
    w: String,
    #[serde(default)]
    p: String,
    #[serde(default)]
    k: String,
    #[serde(default)]
    ro: String,
    m: String,
    #[serde(default)]
    e: String,
    #[serde(default)]
    ec: String,
}

struct FallbackWord {
    id: &'static str,
    w: &'static str,
    p: &'static str,
    k: &'static str,
    ro: &'static str,
    m: &'static str,
    e: &'static str,
}

const FALLBACK_EN: &[FallbackWord] = &[
    FallbackWord {
        id: "en-cet-00001",
        w: "resilient",
        p: "/rɪˈzɪliənt/",
        k: "",
        ro: "",
        m: "adj. 有韧性的；能迅速恢复的",
        e: "A resilient system recovers quickly after failure.",
    },
    FallbackWord {
        id: "en-cet-00002",
        w: "pragmatic",
        p: "/præɡˈmætɪk/",
        k: "",
        ro: "",
        m: "adj. 务实的；实用主义的",
        e: "We took a pragmatic approach to ship on time.",
    },
    FallbackWord {
        id: "en-cet-00003",
        w: "ephemeral",
        p: "/ɪˈfemərəl/",
        k: "",
        ro: "",
        m: "adj. 短暂的；瞬息的",
        e: "Ephemeral notifications fade out cleanly.",
    },
    FallbackWord {
        id: "en-cet-00004",
        w: "ubiquitous",
        p: "/juːˈbɪkwɪtəs/",
        k: "",
        ro: "",
        m: "adj. 无处不在的；普遍存在的",
        e: "Smart devices have become ubiquitous.",
    },
    FallbackWord {
        id: "en-cet-00005",
        w: "concise",
        p: "/kənˈsaɪs/",
        k: "",
        ro: "",
        m: "adj. 简明扼要的",
        e: "Keep commit messages concise.",
    },
    FallbackWord {
        id: "en-cet-00006",
        w: "iterate",
        p: "/ˈɪtəreɪt/",
        k: "",
        ro: "",
        m: "v. 迭代；反复改进",
        e: "Teams iterate rapidly on feedback.",
    },
];

const FALLBACK_JA: &[FallbackWord] = &[
    FallbackWord {
        id: "ja-n5-00001",
        w: "習慣",
        p: "",
        k: "しゅうかん",
        ro: "shuukan",
        m: "[名] 习惯",
        e: "毎日単語を覚える習慣をつける。",
    },
    FallbackWord {
        id: "ja-n5-00002",
        w: "集中",
        p: "",
        k: "しゅうちゅう",
        ro: "shuuchuu",
        m: "[名·自3] 集中；专注",
        e: "仕事に集中する。",
    },
    FallbackWord {
        id: "ja-n5-00003",
        w: "休憩",
        p: "",
        k: "きゅうけい",
        ro: "kyuukei",
        m: "[名·自3] 休息；歇息",
        e: "少し休憩しましょう。",
    },
    FallbackWord {
        id: "ja-n5-00004",
        w: "確認",
        p: "",
        k: "かくにん",
        ro: "kakunin",
        m: "[名·他3] 确认；核实",
        e: "設定内容をもう一度確認する。",
    },
    FallbackWord {
        id: "ja-n5-00005",
        w: "天気",
        p: "",
        k: "てんき",
        ro: "tenki",
        m: "[名] 天气",
        e: "今日はいい天気ですね。",
    },
    FallbackWord {
        id: "ja-n5-00006",
        w: "約束",
        p: "",
        k: "やくそく",
        ro: "yakusoku",
        m: "[名·他3] 约定；承诺",
        e: "友達との約束を守る。",
    },
];

fn book_meta_defs(lang: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    if lang == "ja" {
        &[
            ("kana", "五十音", "ja_kana"),
            ("n5", "N5", "ja_n5"),
            ("n4", "N4", "ja_n4"),
            ("n3", "N3", "ja_n3"),
            ("n2", "N2", "ja_n2"),
            ("n1", "N1", "ja_n1"),
            ("custom", "自建", "custom_ja"),
            ("mistakes", "错词", "mistakes_ja"),
        ]
    } else {
        &[
            ("cet", "四六级", "en_cet"),
            ("ielts", "雅思考研", "en_ielts"),
            ("tech", "科研/程序", "en_tech"),
            ("custom", "自建", "custom_en"),
            ("mistakes", "错词", "mistakes_en"),
        ]
    }
}

fn id_prefix_for_book(lang: &str, book: &str) -> Option<&'static str> {
    match (lang, book) {
        ("en", "cet") => Some("en-cet-"),
        ("en", "ielts") => Some("en-ielts-"),
        ("en", "tech") => Some("en-tech-"),
        ("ja", "kana") => Some("ja-kana-"),
        ("ja", "n5") => Some("ja-n5-"),
        ("ja", "n4") => Some("ja-n4-"),
        ("ja", "n3") => Some("ja-n3-"),
        ("ja", "n2") => Some("ja-n2-"),
        ("ja", "n1") => Some("ja-n1-"),
        _ => None,
    }
}

fn book_from_entry_id(id: &str) -> (&'static str, &'static str) {
    if id.starts_with("en-cet-") {
        ("en", "cet")
    } else if id.starts_with("en-ielts-") {
        ("en", "ielts")
    } else if id.starts_with("en-tech-") {
        ("en", "tech")
    } else if id.starts_with("ja-kana-") {
        ("ja", "kana")
    } else if id.starts_with("ja-n5-") {
        ("ja", "n5")
    } else if id.starts_with("ja-n4-") {
        ("ja", "n4")
    } else if id.starts_with("ja-n3-") {
        ("ja", "n3")
    } else if id.starts_with("ja-n2-") {
        ("ja", "n2")
    } else if id.starts_with("ja-n1-") {
        ("ja", "n1")
    } else if id.starts_with("custom-ja-") {
        ("ja", "custom")
    } else {
        ("en", "custom")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WordCardsSettings {
    pub lang: String,
    pub en_book: String,
    pub ja_book: String,
    pub mode: String,
    pub quiz_type: String,
    pub hide_furigana: bool,
    pub voice_accent: String,
    pub daily_goal: u32,
    pub study_queue: String,
    pub show_in_capsule: bool,
    pub capsule_rotate_secs: u32,
}

impl Default for WordCardsSettings {
    fn default() -> Self {
        Self {
            lang: "en".to_string(),
            en_book: "cet".to_string(),
            ja_book: "n5".to_string(),
            mode: "flashcard".to_string(),
            quiz_type: "meaning".to_string(),
            hide_furigana: false,
            voice_accent: "us".to_string(),
            daily_goal: 20,
            study_queue: "mixed".to_string(),
            show_in_capsule: true,
            capsule_rotate_secs: 30,
        }
    }
}

impl WordCardsSettings {
    pub fn from_json(v: &serde_json::Value) -> Self {
        let mut s: Self = serde_json::from_value(v.clone()).unwrap_or_default();
        if let Some(book) = v.get("book").and_then(|x| x.as_str()) {
            if s.lang == "ja" {
                s.ja_book = book.to_string();
            } else {
                s.en_book = book.to_string();
            }
        }
        s.sanitize();
        s
    }

    pub fn active_book(&self) -> &str {
        if self.lang == "ja" {
            &self.ja_book
        } else {
            &self.en_book
        }
    }

    pub fn set_active_book(&mut self, book: &str) {
        if self.lang == "ja" {
            self.ja_book = book.to_string();
        } else {
            self.en_book = book.to_string();
        }
        self.sanitize();
    }

    pub fn sanitize(&mut self) {
        if !matches!(self.lang.as_str(), "en" | "ja") {
            self.lang = "en".to_string();
        }
        if !matches!(
            self.en_book.as_str(),
            "cet" | "ielts" | "tech" | "custom" | "mistakes"
        ) {
            self.en_book = "cet".to_string();
        }
        if !matches!(
            self.ja_book.as_str(),
            "kana" | "n5" | "n4" | "n3" | "n2" | "n1" | "custom" | "mistakes"
        ) {
            self.ja_book = "n5".to_string();
        }
        if !matches!(self.mode.as_str(), "flashcard" | "quiz" | "spell") {
            self.mode = "flashcard".to_string();
        }
        if !matches!(self.quiz_type.as_str(), "meaning" | "reading") {
            self.quiz_type = "meaning".to_string();
        }
        if !matches!(self.voice_accent.as_str(), "us" | "uk") {
            self.voice_accent = "us".to_string();
        }
        if !matches!(
            self.study_queue.as_str(),
            "mixed" | "review" | "random" | "new"
        ) {
            self.study_queue = "mixed".to_string();
        }
        self.daily_goal = self.daily_goal.clamp(5, 200);
        if self.capsule_rotate_secs > 0 {
            self.capsule_rotate_secs = self.capsule_rotate_secs.clamp(10, 300);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum CardState {
    #[default]
    New,
    Learning,
    Review,
    Relearning,
}

impl CardState {
    fn as_str(self) -> &'static str {
        match self {
            CardState::New => "new",
            CardState::Learning => "learning",
            CardState::Review => "review",
            CardState::Relearning => "relearning",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rating {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

impl Rating {
    fn grade(self) -> f64 {
        (self as u8) as f64
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct SrsRecord {
    lv: u8,
    due_sec: u64,
    err: u32,
    state: CardState,
    stability: f64,
    difficulty: f64,
    reps: u32,
    lapses: u32,
    last_review_sec: u64,
    step: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct CustomWordEntry {
    id: String,
    lang: String,
    word: String,
    phonetic: String,
    kana: String,
    romaji: String,
    meaning: String,
    example: String,
    example_cn: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct WordCardsPersisted {
    learned_day_key: String,
    learned_today: u32,
    new_today_ids: Vec<String>,
    reviewed_today_ids: Vec<String>,
    streak_days: u32,
    last_streak_day: String,
    srs: HashMap<String, SrsRecord>,
    mistakes_en: Vec<String>,
    mistakes_ja: Vec<String>,
    custom_words: Vec<CustomWordEntry>,
    current_word_by_book: HashMap<String, String>,
}

fn fsrs_init_stability(rating: Rating) -> f64 {
    FSRS5_W[(rating as usize) - 1].max(0.1)
}

fn fsrs_init_difficulty(rating: Rating) -> f64 {
    let g = rating.grade();
    (FSRS5_W[4] - (FSRS5_W[5] * (g - 1.0)).exp() + 1.0).clamp(1.0, 10.0)
}

fn fsrs_forgetting_curve(elapsed_days: f64, stability: f64) -> f64 {
    (1.0 + FSRS_FACTOR * elapsed_days.max(0.0) / stability.max(0.1)).powf(FSRS_DECAY)
}

fn fsrs_next_interval_days(stability: f64) -> u64 {
    let days = (stability / FSRS_FACTOR) * (REQUEST_RETENTION.powf(1.0 / FSRS_DECAY) - 1.0);
    days.round().clamp(1.0, 36500.0) as u64
}

fn fsrs_next_difficulty(d: f64, rating: Rating) -> f64 {
    let delta_d = -FSRS5_W[6] * (rating.grade() - 3.0);
    let linear_damped = d + delta_d * (10.0 - d) / 9.0;
    let d4 = fsrs_init_difficulty(Rating::Easy);
    let mean_reverted = FSRS5_W[7] * d4 + (1.0 - FSRS5_W[7]) * linear_damped;
    mean_reverted.clamp(1.0, 10.0)
}

fn fsrs_short_term_stability(s: f64, rating: Rating) -> f64 {
    (s.max(0.1) * (FSRS5_W[17] * (rating.grade() - 3.0 + FSRS5_W[18])).exp()).clamp(0.1, 36500.0)
}

fn fsrs_next_recall_stability(d: f64, s: f64, r: f64, rating: Rating) -> f64 {
    let hard_penalty = if rating == Rating::Hard {
        FSRS5_W[15]
    } else {
        1.0
    };
    let easy_bonus = if rating == Rating::Easy {
        FSRS5_W[16]
    } else {
        1.0
    };
    let factor = 1.0
        + FSRS5_W[8].exp()
            * (11.0 - d)
            * s.max(0.1).powf(-FSRS5_W[9])
            * (((1.0 - r) * FSRS5_W[10]).exp() - 1.0)
            * hard_penalty
            * easy_bonus;
    (s.max(0.1) * factor).clamp(0.1, 36500.0)
}

fn fsrs_next_forget_stability(d: f64, s: f64, r: f64) -> f64 {
    let s_min = s.max(0.1) / (FSRS5_W[17] * FSRS5_W[18]).exp();
    let s_f = FSRS5_W[11]
        * d.clamp(1.0, 10.0).powf(-FSRS5_W[12])
        * ((s.max(0.1) + 1.0).powf(FSRS5_W[13]) - 1.0)
        * ((1.0 - r) * FSRS5_W[14]).exp();
    s_f.min(s_min).clamp(0.1, 36500.0)
}

fn compute_level_from_rec(rec: &SrsRecord) -> u8 {
    match rec.state {
        CardState::New => 0,
        CardState::Learning | CardState::Relearning => 1,
        CardState::Review => {
            let s = rec.stability;
            if s < 2.0 {
                2
            } else if s < 5.0 {
                3
            } else if s < 14.0 {
                4
            } else if s < 30.0 {
                5
            } else if s < 90.0 {
                6
            } else {
                7
            }
        }
    }
}

fn fsrs_schedule(rec: &SrsRecord, rating: Rating, now: u64) -> SrsRecord {
    let mut next = rec.clone();
    next.reps = next.reps.saturating_add(1);
    if rating == Rating::Again {
        next.err = next.err.saturating_add(1);
    }

    let elapsed_days = if next.last_review_sec > 0 && now > next.last_review_sec {
        (now - next.last_review_sec) as f64 / 86400.0
    } else {
        0.0
    };

    match rec.state {
        CardState::New => {
            next.stability = fsrs_init_stability(rating);
            next.difficulty = fsrs_init_difficulty(rating);
            match rating {
                Rating::Again => {
                    next.state = CardState::Learning;
                    next.step = 0;
                    next.due_sec = now + LEARNING_STEPS_SEC[0];
                }
                Rating::Hard => {
                    next.state = CardState::Learning;
                    next.step = 0;
                    next.due_sec = now + (LEARNING_STEPS_SEC[0] + LEARNING_STEPS_SEC[1]) / 2;
                }
                Rating::Good => {
                    next.state = CardState::Learning;
                    next.step = 1;
                    next.due_sec = now + LEARNING_STEPS_SEC[1];
                }
                Rating::Easy => {
                    next.state = CardState::Review;
                    next.step = 0;
                    let days = fsrs_next_interval_days(next.stability).max(1);
                    next.due_sec = now + days * 86400;
                }
            }
        }
        CardState::Learning | CardState::Relearning => {
            let steps: &[u64] = if rec.state == CardState::Learning {
                &LEARNING_STEPS_SEC
            } else {
                &RELEARNING_STEPS_SEC
            };
            let s_base = if rec.stability > 0.0 {
                rec.stability
            } else {
                fsrs_init_stability(rating)
            };
            let d_base = if rec.difficulty > 0.0 {
                rec.difficulty
            } else {
                fsrs_init_difficulty(rating)
            };
            next.stability = if elapsed_days < 1.0 {
                fsrs_short_term_stability(s_base, rating)
            } else {
                let r = fsrs_forgetting_curve(elapsed_days, s_base);
                fsrs_next_recall_stability(d_base, s_base, r, rating)
            };
            next.difficulty = fsrs_next_difficulty(d_base, rating);

            match rating {
                Rating::Again => {
                    next.state = rec.state;
                    next.step = 0;
                    next.due_sec = now + LEARNING_STEPS_SEC[0];
                }
                Rating::Hard => {
                    next.state = rec.state;
                    let idx = (rec.step as usize).min(steps.len() - 1);
                    let delay = if idx == 0 { 360 } else { steps[idx] };
                    next.due_sec = now + delay;
                }
                Rating::Good => {
                    let next_step = rec.step as usize + 1;
                    if next_step < steps.len() {
                        next.state = rec.state;
                        next.step = next_step as u8;
                        next.due_sec = now + steps[next_step];
                    } else {
                        next.state = CardState::Review;
                        next.step = 0;
                        let days = fsrs_next_interval_days(next.stability).max(1);
                        next.due_sec = now + days * 86400;
                    }
                }
                Rating::Easy => {
                    next.state = CardState::Review;
                    next.step = 0;
                    let good_days = fsrs_next_interval_days(next.stability).max(1);
                    let days = good_days.max(4);
                    next.stability = next.stability.max(days as f64);
                    next.due_sec = now + days * 86400;
                }
            }
        }
        CardState::Review => {
            let s_prev = rec.stability.max(0.5);
            let d_prev = if rec.difficulty > 0.0 {
                rec.difficulty
            } else {
                5.0
            };
            let r = fsrs_forgetting_curve(elapsed_days, s_prev);
            next.difficulty = fsrs_next_difficulty(d_prev, rating);

            if rating == Rating::Again {
                next.lapses = next.lapses.saturating_add(1);
                next.state = CardState::Relearning;
                next.step = 0;
                next.stability = fsrs_next_forget_stability(d_prev, s_prev, r);
                next.due_sec = now + RELEARNING_STEPS_SEC[0];
            } else {
                next.state = CardState::Review;
                next.step = 0;
                let s_hard = fsrs_next_recall_stability(d_prev, s_prev, r, Rating::Hard);
                let s_good = fsrs_next_recall_stability(d_prev, s_prev, r, Rating::Good);
                let s_easy = fsrs_next_recall_stability(d_prev, s_prev, r, Rating::Easy);
                let hard_days = fsrs_next_interval_days(s_hard).max(1);
                let good_days = fsrs_next_interval_days(s_good).max(hard_days + 1);
                let easy_days = fsrs_next_interval_days(s_easy).max(good_days + 1);
                let (s_final, days) = match rating {
                    Rating::Hard => (s_hard, hard_days),
                    Rating::Good => (s_good, good_days),
                    Rating::Easy => (s_easy, easy_days),
                    Rating::Again => unreachable!(),
                };
                next.stability = s_final;
                next.due_sec = now + days * 86400;
            }
        }
    }

    next.last_review_sec = now;
    next.lv = compute_level_from_rec(&next);
    next
}

fn format_interval_secs(delta_sec: u64) -> String {
    if delta_sec < 60 {
        "1m".to_string()
    } else if delta_sec < 3600 {
        format!("{}m", (delta_sec / 60).max(1))
    } else if delta_sec < 86400 {
        format!("{}h", (delta_sec / 3600).max(1))
    } else {
        let days = (delta_sec / 86400).max(1);
        if days >= 365 {
            format!("{:.1}年", days as f64 / 365.0)
        } else {
            format!("{}天", days)
        }
    }
}

fn preview_intervals(rec: Option<&SrsRecord>, now: u64) -> WordCardIntervalPreviewDto {
    let base = rec.cloned().unwrap_or_default();
    let again = fsrs_schedule(&base, Rating::Again, now);
    let hard = fsrs_schedule(&base, Rating::Hard, now);
    let good = fsrs_schedule(&base, Rating::Good, now);
    let easy = fsrs_schedule(&base, Rating::Easy, now);
    WordCardIntervalPreviewDto {
        forgot: format_interval_secs(again.due_sec.saturating_sub(now)),
        fuzzy: format_interval_secs(hard.due_sec.saturating_sub(now)),
        know: format_interval_secs(good.due_sec.saturating_sub(now)),
        easy: format_interval_secs(easy.due_sec.saturating_sub(now)),
    }
}

fn migrate_legacy_record(rec: &mut SrsRecord) {
    if rec.state == CardState::New && (rec.lv > 0 || rec.due_sec > 0 || rec.err > 0) {
        if rec.lv == 0 {
            rec.state = CardState::Learning;
            rec.step = 0;
            rec.stability = 0.4;
            rec.difficulty = 5.5;
        } else if rec.lv == 1 {
            rec.state = CardState::Learning;
            rec.step = 1;
            rec.stability = 1.0;
            rec.difficulty = 5.2;
        } else {
            rec.state = CardState::Review;
            rec.step = 0;
            rec.stability = match rec.lv {
                2 => 1.5,
                3 => 3.5,
                4 => 14.0,
                5 => 30.0,
                6 => 60.0,
                _ => 90.0,
            };
            rec.difficulty = 5.0;
            rec.reps = rec.reps.max(rec.lv as u32);
        }
    }
}

fn kata_to_hira_char(c: char) -> char {
    let code = c as u32;
    if (0x30A1..=0x30F6).contains(&code) {
        char::from_u32(code - 0x60).unwrap_or(c)
    } else {
        c
    }
}

fn normalize_kana(input: &str) -> String {
    input
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '・' && *c != '～' && *c != '〜')
        .map(kata_to_hira_char)
        .collect()
}

fn normalize_romaji(input: &str) -> String {
    let mut s = String::with_capacity(input.len());
    for ch in input.trim().to_lowercase().chars() {
        let mapped = match ch {
            'ā' => 'a',
            'ī' => 'i',
            'ū' => 'u',
            'ē' => 'e',
            'ō' => 'o',
            ' ' | '-' | '\'' | '_' | '・' => continue,
            other => other,
        };
        s.push(mapped);
    }
    s = s
        .replace("sya", "sha")
        .replace("syu", "shu")
        .replace("syo", "sho")
        .replace("tya", "cha")
        .replace("tyu", "chu")
        .replace("tyo", "cho")
        .replace("zya", "ja")
        .replace("zyu", "ju")
        .replace("zyo", "jo")
        .replace("jya", "ja")
        .replace("jyu", "ju")
        .replace("jyo", "jo")
        .replace("shi", "si")
        .replace("chi", "ti")
        .replace("tsu", "tu")
        .replace("fu", "hu")
        .replace("ji", "zi")
        .replace("nn", "n");
    s
}

struct WordCardsInner {
    state_path: Option<PathBuf>,
    examples_cache_path: Option<PathBuf>,
    resource_dir: Mutex<Option<PathBuf>>,
    wordbooks_cache: Mutex<HashMap<String, Arc<Vec<WordBookEntry>>>>,
    examples_cache: Mutex<HashMap<String, (String, String)>>,
    manifest_counts: Mutex<Option<HashMap<String, u32>>>,
    settings: Mutex<WordCardsSettings>,
    persisted: Mutex<WordCardsPersisted>,
    current_word_id: Mutex<Option<String>>,
    capsule_word_id: Mutex<Option<String>>,
    session_skipped: Mutex<HashSet<String>>,
    rng_counter: AtomicU64,
    history: Mutex<Vec<String>>,
    spell_hint_count: Mutex<u32>,
    notify: Notify,
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_lookup_word(word: &str, lang: &str) -> String {
    let trimmed = word.trim();
    if lang == "ja" {
        trimmed
            .replace("（する）", "")
            .replace("(する)", "")
            .trim_start_matches(['～', '〜'])
            .split(['・', '／', '/'])
            .next()
            .unwrap_or(trimmed)
            .trim()
            .to_string()
    } else {
        trimmed.to_string()
    }
}

impl WordCardsInner {
    fn ensure_today_counters(p: &mut WordCardsPersisted) {
        let today = today_key();
        if p.learned_day_key != today {
            p.learned_day_key = today;
            p.learned_today = 0;
            p.new_today_ids.clear();
            p.reviewed_today_ids.clear();
        }
    }

    fn load_persisted(path: Option<&PathBuf>) -> WordCardsPersisted {
        let Some(p) = path else {
            return WordCardsPersisted {
                learned_day_key: today_key(),
                ..Default::default()
            };
        };
        let Ok(raw) = std::fs::read_to_string(p) else {
            return WordCardsPersisted {
                learned_day_key: today_key(),
                ..Default::default()
            };
        };
        let mut loaded = serde_json::from_str::<WordCardsPersisted>(&raw).unwrap_or_default();
        for rec in loaded.srs.values_mut() {
            migrate_legacy_record(rec);
        }
        Self::ensure_today_counters(&mut loaded);
        if !loaded.new_today_ids.is_empty() {
            loaded.learned_today = loaded.new_today_ids.len() as u32;
        }
        loaded
    }

    fn book_word_key(lang: &str, book: &str) -> String {
        format!("{}:{}", lang, book)
    }

    fn save_current_word_for_book(&self, lang: &str, book: &str, word_id: Option<&str>) {
        if let Ok(mut p) = self.persisted.lock() {
            let key = Self::book_word_key(lang, book);
            match word_id {
                Some(id) => {
                    p.current_word_by_book.insert(key, id.to_string());
                }
                None => {
                    p.current_word_by_book.remove(&key);
                }
            }
            self.save_persisted(&p);
        }
    }

    fn save_persisted(&self, p_data: &WordCardsPersisted) {
        let Some(path) = &self.state_path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(p_data) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &json).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    fn load_examples_cache(path: Option<&PathBuf>) -> HashMap<String, (String, String)> {
        let Some(p) = path else {
            return HashMap::new();
        };
        let Ok(raw) = std::fs::read_to_string(p) else {
            return HashMap::new();
        };
        serde_json::from_str::<HashMap<String, (String, String)>>(&raw).unwrap_or_default()
    }

    fn save_examples_cache(&self, cache: &HashMap<String, (String, String)>) {
        let Some(path) = &self.examples_cache_path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(cache) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &json).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    fn example_cache_key(lang: &str, word: &str) -> String {
        format!("{}:{}", lang, word.trim().to_lowercase())
    }

    fn resolve_wordbook_file(&self, file_name: &str) -> Option<PathBuf> {
        if let Ok(guard) = self.resource_dir.lock() {
            if let Some(dir) = guard.as_ref() {
                let cand1 = dir.join("resources").join("wordbooks").join(file_name);
                if cand1.is_file() {
                    return Some(cand1);
                }
                let cand2 = dir.join("wordbooks").join(file_name);
                if cand2.is_file() {
                    return Some(cand2);
                }
            }
        }
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/desktop/src-tauri/resources/wordbooks")
            .join(file_name);
        if dev.is_file() {
            return Some(dev);
        }
        None
    }

    fn ensure_manifest(&self) -> HashMap<String, u32> {
        if let Ok(guard) = self.manifest_counts.lock() {
            if let Some(map) = guard.as_ref() {
                return map.clone();
            }
        }
        let mut loaded = HashMap::new();
        if let Some(path) = self.resolve_wordbook_file("manifest.json") {
            if let Ok(raw) = std::fs::read_to_string(path) {
                if let Ok(map) = serde_json::from_str::<HashMap<String, u32>>(&raw) {
                    loaded = map;
                }
            }
        }
        if let Ok(mut guard) = self.manifest_counts.lock() {
            *guard = Some(loaded.clone());
        }
        loaded
    }

    fn load_book_entries(&self, resource_key: &str) -> Arc<Vec<WordBookEntry>> {
        if let Ok(guard) = self.wordbooks_cache.lock() {
            if let Some(cached) = guard.get(resource_key) {
                return cached.clone();
            }
        }
        let file_name = format!("{}.json", resource_key);
        let parsed: Vec<WordBookEntry> = if let Some(path) = self.resolve_wordbook_file(&file_name) {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|raw| serde_json::from_str::<Vec<WordBookEntry>>(&raw).ok())
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let final_vec = if parsed.is_empty() {
            let src = if resource_key.starts_with("ja_") {
                FALLBACK_JA
            } else {
                FALLBACK_EN
            };
            src.iter()
                .map(|b| WordBookEntry {
                    id: b.id.to_string(),
                    w: b.w.to_string(),
                    p: b.p.to_string(),
                    k: b.k.to_string(),
                    ro: b.ro.to_string(),
                    m: b.m.to_string(),
                    e: b.e.to_string(),
                    ec: String::new(),
                })
                .collect()
        } else {
            parsed
        };

        let arc = Arc::new(final_vec);
        if let Ok(mut guard) = self.wordbooks_cache.lock() {
            guard.insert(resource_key.to_string(), arc.clone());
        }
        arc
    }

    fn clear_wordbook_cache(&self) {
        if let Ok(mut guard) = self.wordbooks_cache.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.manifest_counts.lock() {
            *guard = None;
        }
    }

    fn entry_to_dto(
        entry: &WordBookEntry,
        lang: &str,
        book: &str,
        custom: bool,
        p_data: &WordCardsPersisted,
        examples_cache: Option<&HashMap<String, (String, String)>>,
        now: u64,
    ) -> WordCardItemDto {
        let rec = p_data.srs.get(&entry.id);
        let state = rec.map(|r| r.state).unwrap_or(CardState::New);
        let level = rec.map(compute_level_from_rec).unwrap_or(0);
        let due_sec = rec.map(|r| r.due_sec).unwrap_or(0);
        let err_count = rec.map(|r| r.err).unwrap_or(0);
        let stability_days = rec.map(|r| r.stability as f32).unwrap_or(0.0);
        let is_due = state != CardState::New && due_sec > 0 && due_sec <= now;
        let (example, example_cn) = if !entry.e.is_empty() {
            (entry.e.clone(), entry.ec.clone())
        } else if let Some(cache) = examples_cache {
            cache
                .get(&Self::example_cache_key(lang, &entry.w))
                .cloned()
                .unwrap_or_default()
        } else {
            (String::new(), String::new())
        };
        WordCardItemDto {
            id: entry.id.clone(),
            lang: lang.to_string(),
            book: book.to_string(),
            word: entry.w.clone(),
            phonetic: entry.p.clone(),
            kana: entry.k.clone(),
            romaji: entry.ro.clone(),
            meaning: entry.m.clone(),
            example,
            example_cn,
            custom,
            level,
            is_due,
            err_count,
            state: state.as_str().to_string(),
            stability_days,
            interval_preview: preview_intervals(rec, now),
        }
    }

    fn custom_to_dto(c: &CustomWordEntry, p_data: &WordCardsPersisted, now: u64) -> WordCardItemDto {
        let rec = p_data.srs.get(&c.id);
        let state = rec.map(|r| r.state).unwrap_or(CardState::New);
        let level = rec.map(compute_level_from_rec).unwrap_or(0);
        let due_sec = rec.map(|r| r.due_sec).unwrap_or(0);
        let err_count = rec.map(|r| r.err).unwrap_or(0);
        let stability_days = rec.map(|r| r.stability as f32).unwrap_or(0.0);
        let is_due = state != CardState::New && due_sec > 0 && due_sec <= now;
        WordCardItemDto {
            id: c.id.clone(),
            lang: c.lang.clone(),
            book: "custom".to_string(),
            word: c.word.clone(),
            phonetic: c.phonetic.clone(),
            kana: c.kana.clone(),
            romaji: c.romaji.clone(),
            meaning: c.meaning.clone(),
            example: c.example.clone(),
            example_cn: c.example_cn.clone(),
            custom: true,
            level,
            is_due,
            err_count,
            state: state.as_str().to_string(),
            stability_days,
            interval_preview: preview_intervals(rec, now),
        }
    }

    fn find_item_by_id(
        &self,
        id: &str,
        p_data: &WordCardsPersisted,
        examples_cache: &HashMap<String, (String, String)>,
        now: u64,
    ) -> Option<WordCardItemDto> {
        if id.starts_with("custom-") {
            return p_data
                .custom_words
                .iter()
                .find(|c| c.id == id)
                .map(|c| Self::custom_to_dto(c, p_data, now));
        }
        let (lang, book) = book_from_entry_id(id);
        let resource_key = format!("{}_{}", lang, book);
        let entries = self.load_book_entries(&resource_key);
        entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| Self::entry_to_dto(e, lang, book, false, p_data, Some(examples_cache), now))
    }

    fn pool_for_selection(
        &self,
        lang: &str,
        book: &str,
        p_data: &WordCardsPersisted,
        now: u64,
    ) -> Vec<WordCardItemDto> {
        let ex_cache = self
            .examples_cache
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        match book {
            "custom" => p_data
                .custom_words
                .iter()
                .filter(|c| c.lang == lang)
                .map(|c| Self::custom_to_dto(c, p_data, now))
                .collect(),
            "mistakes" => {
                let ids = if lang == "ja" {
                    &p_data.mistakes_ja
                } else {
                    &p_data.mistakes_en
                };
                ids.iter()
                    .filter_map(|id| self.find_item_by_id(id, p_data, &ex_cache, now))
                    .collect()
            }
            _ => {
                let resource_key = format!("{}_{}", lang, book);
                let entries = self.load_book_entries(&resource_key);
                entries
                    .iter()
                    .map(|e| Self::entry_to_dto(e, lang, book, false, p_data, Some(&ex_cache), now))
                    .collect()
            }
        }
    }

    fn next_rng_seed(&self) -> u64 {
        let cnt = self.rng_counter.fetch_add(1, Ordering::Relaxed);
        now_ms()
            .wrapping_mul(6364136223846793005)
            .wrapping_add(cnt.wrapping_mul(1442695040888963407))
            ^ (cnt << 17)
    }

    fn pick_next_word(
        pool: &[WordCardItemDto],
        p_data: &WordCardsPersisted,
        study_queue: &str,
        daily_goal: u32,
        exclude_id: Option<&str>,
        skipped: &HashSet<String>,
        rng_seed: u64,
        now: u64,
    ) -> Option<WordCardItemDto> {
        if pool.is_empty() {
            return None;
        }
        let allow_exclude = pool.len() > 1;
        let is_allowed = |item: &WordCardItemDto, respect_skipped: bool| -> bool {
            if allow_exclude && exclude_id == Some(item.id.as_str()) {
                return false;
            }
            if respect_skipped && skipped.contains(&item.id) {
                return false;
            }
            true
        };

        if study_queue == "random" {
            let mut learned_or_due: Vec<&WordCardItemDto> = pool
                .iter()
                .filter(|item| {
                    is_allowed(item, true)
                        && p_data
                            .srs
                            .get(&item.id)
                            .map(|r| r.state != CardState::New)
                            .unwrap_or(false)
                })
                .collect();
            if learned_or_due.is_empty() {
                learned_or_due = pool.iter().filter(|item| is_allowed(item, true)).collect();
            }
            if learned_or_due.is_empty() {
                learned_or_due = pool.iter().filter(|item| is_allowed(item, false)).collect();
            }
            if !learned_or_due.is_empty() {
                let idx = (rng_seed as usize) % learned_or_due.len();
                return Some(learned_or_due[idx].clone());
            }
            return pool.first().cloned();
        }

        let pick_with_skip_flag = |respect_skipped: bool| -> Option<WordCardItemDto> {
            let mut best_due_learning: Option<(u64, &WordCardItemDto)> = None;
            let mut best_due_review: Option<(u64, &WordCardItemDto)> = None;
            let mut first_new: Option<&WordCardItemDto> = None;
            let mut soon_learning: Option<(u64, &WordCardItemDto)> = None;
            let mut best_upcoming: Option<(u64, &WordCardItemDto)> = None;

            for item in pool {
                if !is_allowed(item, respect_skipped) {
                    continue;
                }
                let rec = p_data.srs.get(&item.id);
                let state = rec.map(|r| r.state).unwrap_or(CardState::New);
                let due = rec.map(|r| r.due_sec).unwrap_or(0);

                match state {
                    CardState::New => {
                        if first_new.is_none() {
                            first_new = Some(item);
                        }
                    }
                    CardState::Learning | CardState::Relearning => {
                        if due > 0 && due <= now {
                            if best_due_learning.map(|(d, _)| due < d).unwrap_or(true) {
                                best_due_learning = Some((due, item));
                            }
                        } else if due > now && due <= now + 1200 {
                            if soon_learning.map(|(d, _)| due < d).unwrap_or(true) {
                                soon_learning = Some((due, item));
                            }
                        } else if best_upcoming.map(|(d, _)| due < d).unwrap_or(true) {
                            best_upcoming = Some((due, item));
                        }
                    }
                    CardState::Review => {
                        if due > 0 && due <= now {
                            if best_due_review.map(|(d, _)| due < d).unwrap_or(true) {
                                best_due_review = Some((due, item));
                            }
                        } else if best_upcoming.map(|(d, _)| due < d).unwrap_or(true) {
                            best_upcoming = Some((due, item));
                        }
                    }
                }
            }

            let new_today = p_data.new_today_ids.len() as u32;
            match study_queue {
                "new" => first_new
                    .cloned()
                    .or_else(|| best_due_learning.map(|(_, i)| i.clone()))
                    .or_else(|| best_due_review.map(|(_, i)| i.clone()))
                    .or_else(|| soon_learning.map(|(_, i)| i.clone()))
                    .or_else(|| best_upcoming.map(|(_, i)| i.clone())),
                "review" => best_due_learning
                    .map(|(_, i)| i.clone())
                    .or_else(|| best_due_review.map(|(_, i)| i.clone()))
                    .or_else(|| soon_learning.map(|(_, i)| i.clone()))
                    .or_else(|| first_new.cloned())
                    .or_else(|| best_upcoming.map(|(_, i)| i.clone())),
                _ => {
                    let mut picked = best_due_learning
                        .map(|(_, i)| i.clone())
                        .or_else(|| best_due_review.map(|(_, i)| i.clone()));
                    if picked.is_none() && new_today < daily_goal {
                        picked = first_new.cloned();
                    }
                    picked
                        .or_else(|| soon_learning.map(|(_, i)| i.clone()))
                        .or_else(|| first_new.cloned())
                        .or_else(|| best_upcoming.map(|(_, i)| i.clone()))
                }
            }
        };

        pick_with_skip_flag(true)
            .or_else(|| pick_with_skip_flag(false))
            .or_else(|| pool.first().cloned())
    }

    fn rotate_capsule_word(&self) {
        let now = now_sec();
        let s = self
            .settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        if s.capsule_rotate_secs == 0 {
            return;
        }
        let book = s.active_book().to_string();
        let p_data = self
            .persisted
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let pool = self.pool_for_selection(&s.lang, &book, &p_data, now);
        if pool.is_empty() {
            return;
        }
        let prev_cap = self.capsule_word_id.lock().ok().and_then(|g| g.clone());
        let empty_skip = HashSet::new();
        let seed = self.next_rng_seed();
        let next_cap = Self::pick_next_word(
            &pool,
            &p_data,
            &s.study_queue,
            s.daily_goal,
            prev_cap.as_deref(),
            &empty_skip,
            seed,
            now,
        );
        if let Ok(mut g) = self.capsule_word_id.lock() {
            *g = next_cap.map(|x| x.id);
        }
    }

    fn build_quiz_options(
        &self,
        lang: &str,
        book: &str,
        quiz_type: &str,
        pool: &[WordCardItemDto],
        target: &WordCardItemDto,
    ) -> Vec<WordCardsQuizOptionDto> {
        let option_text = |item: &WordCardItemDto| -> (String, String) {
            if lang == "ja" && quiz_type == "reading" {
                if book == "kana" || item.kana.is_empty() {
                    (item.romaji.clone(), String::new())
                } else {
                    (item.kana.clone(), item.romaji.clone())
                }
            } else {
                (item.meaning.clone(), String::new())
            }
        };

        let (target_label, target_sub) = option_text(target);
        let mut opts = vec![WordCardsQuizOptionDto {
            id: target.id.clone(),
            label: target_label.clone(),
            sublabel: target_sub,
        }];

        let fallback_arc;
        let source: &[WordCardItemDto] = if pool.len() >= 4 {
            pool
        } else {
            let rk = if lang == "ja" { "ja_n5" } else { "en_cet" };
            let entries = self.load_book_entries(rk);
            let p_empty = WordCardsPersisted::default();
            fallback_arc = entries
                .iter()
                .take(40)
                .map(|e| {
                    Self::entry_to_dto(
                        e,
                        lang,
                        if lang == "ja" { "n5" } else { "cet" },
                        false,
                        &p_empty,
                        None,
                        0,
                    )
                })
                .collect::<Vec<_>>();
            &fallback_arc
        };

        let total = source.len();
        if total > 1 {
            let seed = target
                .id
                .bytes()
                .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
            let step = (seed % (total - 1)).max(1);
            let mut probe = seed % total;
            let mut attempts = 0;
            let mut used_labels = HashSet::new();
            used_labels.insert(target_label);

            while opts.len() < 4 && attempts < total * 2 {
                let cand = &source[probe];
                if cand.id != target.id {
                    let (lbl, sub) = option_text(cand);
                    if !lbl.is_empty() && used_labels.insert(lbl.clone()) {
                        opts.push(WordCardsQuizOptionDto {
                            id: cand.id.clone(),
                            label: lbl,
                            sublabel: sub,
                        });
                    }
                }
                probe = (probe + step) % total;
                attempts += 1;
            }

            let rot = seed % opts.len();
            opts.rotate_left(rot);
        }
        opts
    }

    fn apply_rating(
        p: &mut WordCardsPersisted,
        id: &str,
        lang: &str,
        rating: Rating,
        daily_goal: u32,
        pool_ids: &[String],
        now: u64,
    ) {
        Self::ensure_today_counters(p);
        let today = today_key();
        let prev_rec = p.srs.get(id).cloned().unwrap_or_default();
        let prev_state = prev_rec.state;
        let next_rec = fsrs_schedule(&prev_rec, rating, now);

        if rating == Rating::Again {
            let list = if lang == "ja" {
                &mut p.mistakes_ja
            } else {
                &mut p.mistakes_en
            };
            list.retain(|x| x != id);
            list.insert(0, id.to_string());
            if list.len() > MAX_MISTAKES_PER_LANG {
                list.truncate(MAX_MISTAKES_PER_LANG);
            }
        } else if next_rec.state == CardState::Review && next_rec.stability >= 3.0 {
            p.mistakes_en.retain(|x| x != id);
            p.mistakes_ja.retain(|x| x != id);
        }

        p.srs.insert(id.to_string(), next_rec);

        if prev_state == CardState::New {
            if !p.new_today_ids.iter().any(|x| x == id) {
                p.new_today_ids.push(id.to_string());
            }
        } else if rating != Rating::Again
            && !p.new_today_ids.iter().any(|x| x == id)
            && !p.reviewed_today_ids.iter().any(|x| x == id)
        {
            p.reviewed_today_ids.push(id.to_string());
        }

        p.learned_today = p.new_today_ids.len() as u32;

        let has_remaining_new = pool_ids.iter().any(|pid| {
            p.srs
                .get(pid)
                .map(|r| r.state == CardState::New)
                .unwrap_or(true)
        });
        let due_after = pool_ids
            .iter()
            .filter(|pid| {
                p.srs
                    .get(*pid)
                    .map(|r| r.state != CardState::New && r.due_sec > 0 && r.due_sec <= now)
                    .unwrap_or(false)
            })
            .count();

        let goal_reached = p.learned_today >= daily_goal
            || (!has_remaining_new && !p.reviewed_today_ids.is_empty() && due_after == 0);

        if goal_reached && p.last_streak_day != today {
            if p.last_streak_day == yesterday_key() {
                p.streak_days = p.streak_days.saturating_add(1);
            } else {
                p.streak_days = 1;
            }
            p.last_streak_day = today;
        }
    }

    fn build_available_books(
        &self,
        lang: &str,
        active_book: &str,
        active_pool: &[WordCardItemDto],
        p_data: &WordCardsPersisted,
        now: u64,
    ) -> Vec<WordBookMetaDto> {
        let manifest = self.ensure_manifest();
        let mut out = Vec::new();
        for &(book_id, name, res_key) in book_meta_defs(lang) {
            if book_id == "custom" {
                let custom_list: Vec<&CustomWordEntry> =
                    p_data.custom_words.iter().filter(|c| c.lang == lang).collect();
                let due = custom_list
                    .iter()
                    .filter(|c| {
                        p_data
                            .srs
                            .get(&c.id)
                            .map(|r| r.state != CardState::New && r.due_sec > 0 && r.due_sec <= now)
                            .unwrap_or(false)
                    })
                    .count() as u32;
                out.push(WordBookMetaDto {
                    id: book_id.to_string(),
                    name: name.to_string(),
                    total: custom_list.len() as u32,
                    due,
                });
            } else if book_id == "mistakes" {
                let mistakes = if lang == "ja" {
                    &p_data.mistakes_ja
                } else {
                    &p_data.mistakes_en
                };
                out.push(WordBookMetaDto {
                    id: book_id.to_string(),
                    name: name.to_string(),
                    total: mistakes.len() as u32,
                    due: mistakes.len() as u32,
                });
            } else if book_id == active_book {
                let due = active_pool.iter().filter(|i| i.is_due).count() as u32;
                out.push(WordBookMetaDto {
                    id: book_id.to_string(),
                    name: name.to_string(),
                    total: active_pool.len() as u32,
                    due,
                });
            } else {
                let total = manifest.get(res_key).copied().unwrap_or_else(|| {
                    if let Ok(cache) = self.wordbooks_cache.lock() {
                        cache.get(res_key).map(|v| v.len() as u32).unwrap_or(0)
                    } else {
                        0
                    }
                });
                let prefix = id_prefix_for_book(lang, book_id).unwrap_or("");
                let due = p_data
                    .srs
                    .iter()
                    .filter(|(k, r)| {
                        k.starts_with(prefix)
                            && r.state != CardState::New
                            && r.due_sec > 0
                            && r.due_sec <= now
                    })
                    .count() as u32;
                out.push(WordBookMetaDto {
                    id: book_id.to_string(),
                    name: name.to_string(),
                    total,
                    due,
                });
            }
        }
        out
    }

    fn build_payload(&self) -> WordCardsPayload {
        let now = now_sec();
        let s = self
            .settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let book = s.active_book().to_string();

        let p_data = self
            .persisted
            .lock()
            .map(|mut g| {
                Self::ensure_today_counters(&mut g);
                g.clone()
            })
            .unwrap_or_default();

        let pool = self.pool_for_selection(&s.lang, &book, &p_data, now);
        let current = {
            let cur_id = self.current_word_id.lock().ok().and_then(|g| g.clone());
            let persisted_id = p_data
                .current_word_by_book
                .get(&Self::book_word_key(&s.lang, &book))
                .cloned();
            let found = cur_id
                .or(persisted_id)
                .and_then(|cid| pool.iter().find(|i| i.id == cid).cloned());
            let selected = found.or_else(|| {
                let skipped = self
                    .session_skipped
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                let seed = self.next_rng_seed();
                Self::pick_next_word(
                    &pool,
                    &p_data,
                    &s.study_queue,
                    s.daily_goal,
                    None,
                    &skipped,
                    seed,
                    now,
                )
            });
            if let Ok(mut g) = self.current_word_id.lock() {
                *g = selected.as_ref().map(|x| x.id.clone());
            }
            selected
        };

        let capsule_word = if s.capsule_rotate_secs == 0 {
            current.clone()
        } else {
            let cap_id = self.capsule_word_id.lock().ok().and_then(|g| g.clone());
            let found_cap = cap_id.and_then(|cid| pool.iter().find(|i| i.id == cid).cloned());
            let chosen = found_cap.or_else(|| current.clone());
            if let Ok(mut g) = self.capsule_word_id.lock() {
                *g = chosen.as_ref().map(|x| x.id.clone());
            }
            chosen
        };

        let quiz_options = if s.mode == "quiz" {
            current
                .as_ref()
                .map(|cur| self.build_quiz_options(&s.lang, &book, &s.quiz_type, &pool, cur))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let mastered_count = pool
            .iter()
            .filter(|i| i.state == "review" && i.stability_days >= 14.0)
            .count() as u32;
        let learning_count = pool
            .iter()
            .filter(|i| i.state == "learning" || i.state == "relearning")
            .count() as u32;
        let due_count = pool.iter().filter(|i| i.is_due).count() as u32;
        let mistake_count = if s.lang == "ja" {
            p_data.mistakes_ja.len() as u32
        } else {
            p_data.mistakes_en.len() as u32
        };
        let available_books = self.build_available_books(&s.lang, &book, &pool, &p_data, now);
        let custom_words = p_data
            .custom_words
            .iter()
            .filter(|c| c.lang == s.lang)
            .map(|c| Self::custom_to_dto(c, &p_data, now))
            .collect();
        let spell_hint_count = self.spell_hint_count.lock().map(|g| *g).unwrap_or(0);
        let new_today = p_data.new_today_ids.len() as u32;
        let reviewed_today = p_data.reviewed_today_ids.len() as u32;

        WordCardsPayload {
            lang: s.lang,
            book,
            mode: s.mode,
            quiz_type: s.quiz_type,
            hide_furigana: s.hide_furigana,
            voice_accent: s.voice_accent,
            daily_goal: s.daily_goal,
            learned_today: new_today,
            new_today,
            reviewed_today,
            total_words: pool.len() as u32,
            mastered_count,
            learning_count,
            due_count,
            mistake_count,
            streak_days: p_data.streak_days,
            spell_hint_count,
            study_queue: s.study_queue,
            show_in_capsule: s.show_in_capsule,
            capsule_rotate_secs: s.capsule_rotate_secs,
            available_books,
            current,
            capsule_word,
            quiz_options,
            custom_words,
            updated_at_ms: now_ms(),
        }
    }

    fn advance_to_next(&self, exclude_id: Option<&str>) {
        let now = now_sec();
        let s = self
            .settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let book = s.active_book().to_string();
        let p_data = self
            .persisted
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let pool = self.pool_for_selection(&s.lang, &book, &p_data, now);
        if let Some(prev_id) = exclude_id {
            if let Ok(mut hist) = self.history.lock() {
                if hist.last().map(|x| x.as_str()) != Some(prev_id) {
                    hist.push(prev_id.to_string());
                    if hist.len() > 50 {
                        hist.remove(0);
                    }
                }
            }
        }
        let skipped = self
            .session_skipped
            .lock()
            .map(|mut sk| {
                if sk.len() >= pool.len().saturating_sub(1) {
                    sk.clear();
                }
                sk.clone()
            })
            .unwrap_or_default();
        let seed = self.next_rng_seed();
        let next_item = Self::pick_next_word(
            &pool,
            &p_data,
            &s.study_queue,
            s.daily_goal,
            exclude_id,
            &skipped,
            seed,
            now,
        );
        let next_id = next_item.as_ref().map(|x| x.id.clone());
        if let Ok(mut cur) = self.current_word_id.lock() {
            *cur = next_id.clone();
        }
        self.save_current_word_for_book(&s.lang, &book, next_id.as_deref());
        if let Ok(mut hint) = self.spell_hint_count.lock() {
            *hint = 0;
        }
    }

    fn emit(&self, ctx: &Arc<ModuleContext>) {
        if let Ok(val) = serde_json::to_value(self.build_payload()) {
            ctx.emit_data("word-cards", val);
        }
    }
}

pub struct WordCardsModule {
    inner: Arc<WordCardsInner>,
}

impl WordCardsModule {
    pub fn new(storage_dir: Option<PathBuf>) -> Self {
        let state_path = storage_dir.as_ref().map(|d| d.join("word_cards_v2.json"));
        let examples_cache_path = storage_dir.map(|d| d.join("word_examples_cache.json"));
        let persisted = WordCardsInner::load_persisted(state_path.as_ref());
        let examples_cache = WordCardsInner::load_examples_cache(examples_cache_path.as_ref());
        Self {
            inner: Arc::new(WordCardsInner {
                state_path,
                examples_cache_path,
                resource_dir: Mutex::new(None),
                wordbooks_cache: Mutex::new(HashMap::new()),
                examples_cache: Mutex::new(examples_cache),
                manifest_counts: Mutex::new(None),
                settings: Mutex::new(WordCardsSettings::default()),
                persisted: Mutex::new(persisted),
                current_word_id: Mutex::new(None),
                capsule_word_id: Mutex::new(None),
                session_skipped: Mutex::new(HashSet::new()),
                rng_counter: AtomicU64::new(1),
                history: Mutex::new(Vec::new()),
                spell_hint_count: Mutex::new(0),
                notify: Notify::new(),
            }),
        }
    }

    pub fn lookup_example_blocking(&self, word: &str, lang: &str) -> Result<(String, String), String> {
        let clean = clean_lookup_word(word, lang);
        if clean.is_empty() {
            return Ok((String::new(), String::new()));
        }
        let cache_key = WordCardsInner::example_cache_key(lang, word);
        if let Ok(guard) = self.inner.examples_cache.lock() {
            if let Some((ex, ex_cn)) = guard.get(&cache_key) {
                if !ex.is_empty() {
                    return Ok((ex.clone(), ex_cn.clone()));
                }
            }
        }

        let opts = crate::winhttp::HttpRequestOptions {
            timeout_ms: 6000,
            max_bytes: 512 * 1024,
            follow_redirects: true,
            bypass_proxy: false,
        };
        let headers = [("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")];
        let enc = crate::winhttp::url_encode_component(&clean);
        let le = if lang == "ja" { "jap" } else { "en" };

        let mut found_ex = String::new();
        let mut found_cn = String::new();

        // Provider 1: Youdao Dictionary JSON API (EN + JA with Chinese translations)
        let youdao_url = format!(
            "https://dict.youdao.com/jsonapi_s?doctype=json&jsonversion=4&q={}&le={}",
            enc, le
        );
        if let Ok(resp) = crate::winhttp::request("GET", &youdao_url, &headers, None, &opts) {
            if resp.status == 200 {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&resp.body) {
                    if let Some(pairs) = val
                        .get("blng_sents_part")
                        .and_then(|b| b.get("sentence-pair"))
                        .and_then(|p| p.as_array())
                    {
                        for pair in pairs {
                            let s = pair
                                .get("sentence")
                                .and_then(|v| v.as_str())
                                .map(strip_html_tags)
                                .unwrap_or_default();
                            if !s.is_empty() {
                                found_ex = s;
                                found_cn = pair
                                    .get("sentence-translation")
                                    .or_else(|| pair.get("sentence-chn"))
                                    .and_then(|v| v.as_str())
                                    .map(strip_html_tags)
                                    .unwrap_or_default();
                                break;
                            }
                        }
                    }
                    if found_ex.is_empty() {
                        if let Some(sents) = val
                            .get("auth_sents_part")
                            .and_then(|a| a.get("sent"))
                            .and_then(|s| s.as_array())
                        {
                            for item in sents {
                                let s = item
                                    .get("foreign")
                                    .and_then(|v| v.as_str())
                                    .map(strip_html_tags)
                                    .unwrap_or_default();
                                if !s.is_empty() {
                                    found_ex = s;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        // Provider 2: Free Dictionary API (MIT, EN fallback)
        if found_ex.is_empty() && lang == "en" {
            let free_url = format!("https://api.dictionaryapi.dev/api/v2/entries/en/{}", enc);
            if let Ok(resp) = crate::winhttp::request("GET", &free_url, &headers, None, &opts) {
                if resp.status == 200 {
                    if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&resp.body) {
                        'outer: for entry in arr {
                            if let Some(meanings) = entry.get("meanings").and_then(|m| m.as_array()) {
                                for m in meanings {
                                    if let Some(defs) = m.get("definitions").and_then(|d| d.as_array()) {
                                        for d in defs {
                                            if let Some(ex) = d.get("example").and_then(|v| v.as_str()) {
                                                let cleaned = strip_html_tags(ex);
                                                if !cleaned.is_empty() {
                                                    found_ex = cleaned;
                                                    break 'outer;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if !found_ex.is_empty() {
            if let Ok(mut guard) = self.inner.examples_cache.lock() {
                guard.insert(cache_key, (found_ex.clone(), found_cn.clone()));
                self.inner.save_examples_cache(&guard);
            }
        }

        Ok((found_ex, found_cn))
    }

    pub fn set_resource_dir(&self, dir: PathBuf) {
        if let Ok(mut guard) = self.inner.resource_dir.lock() {
            *guard = Some(dir);
        }
    }

    fn ensure_current_id(&self) -> Option<String> {
        if let Ok(g) = self.inner.current_word_id.lock() {
            if let Some(id) = g.clone() {
                return Some(id);
            }
        }
        self.inner.build_payload().current.map(|c| c.id)
    }

    fn resolve_verified_target_id(&self, payload: &serde_json::Value) -> Result<Option<String>, ()> {
        let cur_id = self.ensure_current_id();
        if let Some(req_id) = payload.get("id").and_then(|x| x.as_str()) {
            if cur_id.as_deref() != Some(req_id) {
                return Err(());
            }
            return Ok(Some(req_id.to_string()));
        }
        Ok(cur_id)
    }

    fn apply_rating_and_advance(&self, id: &str, rating: Rating) {
        let (lang, book, goal) = self
            .inner
            .settings
            .lock()
            .map(|g| (g.lang.clone(), g.active_book().to_string(), g.daily_goal))
            .unwrap_or_else(|_| ("en".to_string(), "cet".to_string(), 20));
        let now = now_sec();
        let p_snapshot = self
            .inner
            .persisted
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let pool_ids: Vec<String> = self
            .inner
            .pool_for_selection(&lang, &book, &p_snapshot, now)
            .into_iter()
            .map(|x| x.id)
            .collect();

        if let Ok(mut p) = self.inner.persisted.lock() {
            WordCardsInner::apply_rating(&mut p, id, &lang, rating, goal, &pool_ids, now);
            self.inner.save_persisted(&p);
        }
        if let Ok(mut sk) = self.inner.session_skipped.lock() {
            sk.remove(id);
        }
        self.inner.advance_to_next(Some(id));
    }

    pub fn apply_action(
        &self,
        ctx: &Arc<ModuleContext>,
        action: &str,
        payload: serde_json::Value,
    ) -> Result<(bool, serde_json::Value), String> {
        let mut settings_changed = false;
        let mut extra_correct: Option<bool> = None;

        match action {
            "set_settings" => {
                let updated = {
                    let mut guard = self
                        .inner
                        .settings
                        .lock()
                        .map_err(|_| "word-cards lock poisoned".to_string())?;
                    let prev_lang = guard.lang.clone();
                    let prev_book = guard.active_book().to_string();
                    let prev_mode = guard.mode.clone();
                    let prev_queue = guard.study_queue.clone();

                    if let Some(v) = payload.get("lang").and_then(|x| x.as_str()) {
                        guard.lang = v.to_string();
                    }
                    if let Some(v) = payload.get("en_book").and_then(|x| x.as_str()) {
                        guard.en_book = v.to_string();
                    }
                    if let Some(v) = payload.get("ja_book").and_then(|x| x.as_str()) {
                        guard.ja_book = v.to_string();
                    }
                    if let Some(v) = payload.get("book").and_then(|x| x.as_str()) {
                        guard.set_active_book(v);
                    }
                    if let Some(v) = payload.get("mode").and_then(|x| x.as_str()) {
                        guard.mode = v.to_string();
                    }
                    if let Some(v) = payload.get("quiz_type").and_then(|x| x.as_str()) {
                        guard.quiz_type = v.to_string();
                    }
                    if let Some(v) = payload.get("hide_furigana").and_then(|x| x.as_bool()) {
                        guard.hide_furigana = v;
                    }
                    if let Some(v) = payload.get("voice_accent").and_then(|x| x.as_str()) {
                        guard.voice_accent = v.to_string();
                    }
                    if let Some(v) = payload.get("daily_goal").and_then(|x| x.as_u64()) {
                        guard.daily_goal = v as u32;
                    }
                    if let Some(v) = payload.get("study_queue").and_then(|x| x.as_str()) {
                        guard.study_queue = v.to_string();
                    }
                    if let Some(v) = payload.get("show_in_capsule").and_then(|x| x.as_bool()) {
                        guard.show_in_capsule = v;
                    }
                    if let Some(v) = payload.get("capsule_rotate_secs").and_then(|x| x.as_u64()) {
                        guard.capsule_rotate_secs = v as u32;
                    }
                    guard.sanitize();

                    if guard.lang != prev_lang || guard.active_book() != prev_book {
                        if let Ok(mut c) = self.inner.current_word_id.lock() {
                            *c = None;
                        }
                        if let Ok(mut cap) = self.inner.capsule_word_id.lock() {
                            *cap = None;
                        }
                        if let Ok(mut sk) = self.inner.session_skipped.lock() {
                            sk.clear();
                        }
                        if let Ok(mut h) = self.inner.history.lock() {
                            h.clear();
                        }
                        if let Ok(mut hint) = self.inner.spell_hint_count.lock() {
                            *hint = 0;
                        }
                    } else if guard.study_queue != prev_queue {
                        if let Ok(mut c) = self.inner.current_word_id.lock() {
                            *c = None;
                        }
                        if let Ok(mut sk) = self.inner.session_skipped.lock() {
                            sk.clear();
                        }
                        if let Ok(mut hint) = self.inner.spell_hint_count.lock() {
                            *hint = 0;
                        }
                    } else if guard.mode != prev_mode {
                        if let Ok(mut hint) = self.inner.spell_hint_count.lock() {
                            *hint = 0;
                        }
                    }
                    guard.clone()
                };
                settings_changed = true;
                self.inner.emit(ctx);
                self.inner.notify.notify_waiters();
                let val = serde_json::to_value(&updated).map_err(|e| e.to_string())?;
                return Ok((settings_changed, val));
            }
            "next" => {
                let cur = self
                    .inner
                    .current_word_id
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                if let Some(ref cid) = cur {
                    if let Ok(mut sk) = self.inner.session_skipped.lock() {
                        sk.insert(cid.clone());
                    }
                }
                self.inner.advance_to_next(cur.as_deref());
            }
            "skip_review" => {
                if let Ok(Some(id)) = self.resolve_verified_target_id(&payload) {
                    let now = now_sec();
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        if let Some(rec) = p.srs.get_mut(&id) {
                            if rec.state != CardState::New && rec.due_sec > 0 && rec.due_sec <= now {
                                rec.due_sec = now + 86400;
                                self.inner.save_persisted(&p);
                            }
                        }
                    }
                    if let Ok(mut sk) = self.inner.session_skipped.lock() {
                        sk.insert(id.clone());
                    }
                    self.inner.advance_to_next(Some(&id));
                }
            }
            "postpone_due" => {
                let (lang, book) = self
                    .inner
                    .settings
                    .lock()
                    .map(|g| (g.lang.clone(), g.active_book().to_string()))
                    .unwrap_or_else(|_| ("en".to_string(), "cet".to_string()));
                let now = now_sec();
                let p_snap = self
                    .inner
                    .persisted
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                let pool_ids: Vec<String> = self
                    .inner
                    .pool_for_selection(&lang, &book, &p_snap, now)
                    .into_iter()
                    .map(|x| x.id)
                    .collect();
                if let Ok(mut p) = self.inner.persisted.lock() {
                    let mut changed = false;
                    let mut offset = 0u64;
                    for id in &pool_ids {
                        if let Some(rec) = p.srs.get_mut(id) {
                            if rec.state != CardState::New && rec.due_sec > 0 && rec.due_sec <= now {
                                rec.due_sec = now + 86400 + offset * 60;
                                offset += 1;
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.inner.save_persisted(&p);
                    }
                }
                if let Ok(mut cur) = self.inner.current_word_id.lock() {
                    *cur = None;
                }
                if let Ok(mut sk) = self.inner.session_skipped.lock() {
                    sk.clear();
                }
                if let Ok(mut h) = self.inner.history.lock() {
                    h.clear();
                }
                if let Ok(mut hint) = self.inner.spell_hint_count.lock() {
                    *hint = 0;
                }
                self.inner.advance_to_next(None);
            }
            "prev" => {
                let prev_id = self.inner.history.lock().ok().and_then(|mut h| h.pop());
                if let Some(pid) = prev_id {
                    if let Ok(mut cur) = self.inner.current_word_id.lock() {
                        *cur = Some(pid.clone());
                    }
                    if let Ok(s) = self.inner.settings.lock() {
                        let lang = s.lang.clone();
                        let book = s.active_book().to_string();
                        drop(s);
                        self.inner.save_current_word_for_book(&lang, &book, Some(&pid));
                    }
                    if let Ok(mut hint) = self.inner.spell_hint_count.lock() {
                        *hint = 0;
                    }
                }
            }
            "know" => {
                if let Ok(Some(id)) = self.resolve_verified_target_id(&payload) {
                    self.apply_rating_and_advance(&id, Rating::Good);
                    ctx.emit_activity(hanbao_core::ActivityEvent::WordBatchCompleted { count: 1 });
                }
            }
            "easy" => {
                if let Ok(Some(id)) = self.resolve_verified_target_id(&payload) {
                    self.apply_rating_and_advance(&id, Rating::Easy);
                    ctx.emit_activity(hanbao_core::ActivityEvent::WordBatchCompleted { count: 1 });
                }
            }
            "fuzzy" => {
                if let Ok(Some(id)) = self.resolve_verified_target_id(&payload) {
                    self.apply_rating_and_advance(&id, Rating::Hard);
                    ctx.emit_activity(hanbao_core::ActivityEvent::WordBatchCompleted { count: 1 });
                }
            }
            "forgot" => {
                if let Ok(Some(id)) = self.resolve_verified_target_id(&payload) {
                    self.apply_rating_and_advance(&id, Rating::Again);
                }
            }
            "quiz_answer" => {
                let chosen = payload
                    .get("chosen_id")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string();
                if let Ok(Some(target_id)) = self.resolve_verified_target_id(&payload) {
                    let correct = chosen == target_id;
                    extra_correct = Some(correct);
                    let (lang, book, goal) = self
                        .inner
                        .settings
                        .lock()
                        .map(|g| (g.lang.clone(), g.active_book().to_string(), g.daily_goal))
                        .unwrap_or_else(|_| ("en".to_string(), "cet".to_string(), 20));
                    let now = now_sec();
                    let p_snap = self
                        .inner
                        .persisted
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    let pool_ids: Vec<String> = self
                        .inner
                        .pool_for_selection(&lang, &book, &p_snap, now)
                        .into_iter()
                        .map(|x| x.id)
                        .collect();
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        let rating = if correct { Rating::Good } else { Rating::Again };
                        WordCardsInner::apply_rating(
                            &mut p,
                            &target_id,
                            &lang,
                            rating,
                            goal,
                            &pool_ids,
                            now,
                        );
                        self.inner.save_persisted(&p);
                    }
                    if correct {
                        self.inner.advance_to_next(Some(&target_id));
                        ctx.emit_activity(hanbao_core::ActivityEvent::WordBatchCompleted {
                            count: 1,
                        });
                    }
                }
            }
            "spell_hint" => {
                let p_cur = self.inner.build_payload().current;
                let max_len = p_cur
                    .as_ref()
                    .map(|c| {
                        let target = if c.lang == "ja" {
                            if !c.kana.is_empty() {
                                &c.kana
                            } else {
                                &c.romaji
                            }
                        } else {
                            &c.word
                        };
                        target.chars().count().max(1) as u32
                    })
                    .unwrap_or(12);
                if let Ok(mut hint) = self.inner.spell_hint_count.lock() {
                    *hint = (*hint + 1).min(max_len);
                }
            }
            "submit_spell" => {
                let input = payload
                    .get("input")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if let Ok(Some(verified_id)) = self.resolve_verified_target_id(&payload) {
                    let current_payload = self.inner.build_payload();
                    if let Some(cur) = current_payload.current.filter(|c| c.id == verified_id) {
                        let target_id = cur.id.clone();
                        let correct = if cur.lang == "ja" {
                            let in_kana = normalize_kana(&input);
                            let w_kana = normalize_kana(&cur.word);
                            let k_kana = normalize_kana(&cur.kana);
                            let in_ro = normalize_romaji(&input);
                            let t_ro = normalize_romaji(&cur.romaji);
                            (!in_kana.is_empty()
                                && (in_kana == w_kana
                                    || (!k_kana.is_empty() && in_kana == k_kana)))
                                || (!in_ro.is_empty() && !t_ro.is_empty() && in_ro == t_ro)
                        } else {
                            !input.is_empty() && input.eq_ignore_ascii_case(cur.word.trim())
                        };
                        extra_correct = Some(correct);

                        let (lang, book, goal) = self
                            .inner
                            .settings
                            .lock()
                            .map(|g| (g.lang.clone(), g.active_book().to_string(), g.daily_goal))
                            .unwrap_or_else(|_| ("en".to_string(), "cet".to_string(), 20));
                        let now = now_sec();
                        let p_snap = self
                            .inner
                            .persisted
                            .lock()
                            .map(|g| g.clone())
                            .unwrap_or_default();
                        let pool_ids: Vec<String> = self
                            .inner
                            .pool_for_selection(&lang, &book, &p_snap, now)
                            .into_iter()
                            .map(|x| x.id)
                            .collect();
                        if let Ok(mut p) = self.inner.persisted.lock() {
                            let rating = if correct { Rating::Good } else { Rating::Again };
                            WordCardsInner::apply_rating(
                                &mut p,
                                &target_id,
                                &lang,
                                rating,
                                goal,
                                &pool_ids,
                                now,
                            );
                            self.inner.save_persisted(&p);
                        }
                        if correct {
                            self.inner.advance_to_next(Some(&target_id));
                            ctx.emit_activity(hanbao_core::ActivityEvent::WordBatchCompleted {
                                count: 1,
                            });
                        } else if let Ok(mut hint) = self.inner.spell_hint_count.lock() {
                            *hint = (*hint + 1).min(16);
                        }
                    }
                }
            }
            "add_custom" => {
                let word = payload
                    .get("word")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let phonetic = payload
                    .get("phonetic")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let kana = payload
                    .get("kana")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let romaji = payload
                    .get("romaji")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let meaning = payload
                    .get("meaning")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let example = payload
                    .get("example")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let example_cn = payload
                    .get("example_cn")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let lang = payload
                    .get("lang")
                    .and_then(|x| x.as_str())
                    .map(|s| if s == "ja" { "ja" } else { "en" })
                    .unwrap_or("en")
                    .to_string();

                if word.is_empty() || meaning.is_empty() {
                    return Err("单词和释义不能为空".to_string());
                }
                let id = format!("custom-{}-{}", lang, now_ms());
                if let Ok(mut p) = self.inner.persisted.lock() {
                    p.custom_words.insert(
                        0,
                        CustomWordEntry {
                            id,
                            lang,
                            word,
                            phonetic,
                            kana,
                            romaji,
                            meaning,
                            example,
                            example_cn,
                        },
                    );
                    self.inner.save_persisted(&p);
                }
            }
            "delete_custom" => {
                let id = payload
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default();
                if let Ok(mut p) = self.inner.persisted.lock() {
                    p.custom_words.retain(|c| c.id != id);
                    p.srs.remove(id);
                    p.mistakes_en.retain(|x| x != id);
                    p.mistakes_ja.retain(|x| x != id);
                    self.inner.save_persisted(&p);
                }
            }
            "reset_progress" => {
                let lang = self
                    .inner
                    .settings
                    .lock()
                    .map(|g| g.lang.clone())
                    .unwrap_or_else(|_| "en".to_string());
                if let Ok(mut p) = self.inner.persisted.lock() {
                    let prefix = if lang == "ja" { "ja-" } else { "en-" };
                    let custom_prefix = format!("custom-{}-", lang);
                    let book_prefix = format!("{}:", lang);
                    p.srs
                        .retain(|id, _| !id.starts_with(prefix) && !id.starts_with(&custom_prefix));
                    p.current_word_by_book
                        .retain(|k, _| !k.starts_with(&book_prefix));
                    p.new_today_ids
                        .retain(|id| !id.starts_with(prefix) && !id.starts_with(&custom_prefix));
                    p.reviewed_today_ids
                        .retain(|id| !id.starts_with(prefix) && !id.starts_with(&custom_prefix));
                    p.learned_today = p.new_today_ids.len() as u32;
                    if lang == "ja" {
                        p.mistakes_ja.clear();
                    } else {
                        p.mistakes_en.clear();
                    }
                    self.inner.save_persisted(&p);
                }
                if let Ok(mut cur) = self.inner.current_word_id.lock() {
                    *cur = None;
                }
                if let Ok(mut cap) = self.inner.capsule_word_id.lock() {
                    *cap = None;
                }
                if let Ok(mut sk) = self.inner.session_skipped.lock() {
                    sk.clear();
                }
                if let Ok(mut h) = self.inner.history.lock() {
                    h.clear();
                }
                if let Ok(mut hint) = self.inner.spell_hint_count.lock() {
                    *hint = 0;
                }
            }
            other => return Err(format!("unknown word-cards action: {}", other)),
        }

        self.inner.emit(ctx);
        let built = self.inner.build_payload();
        let val = if let Some(correct) = extra_correct {
            serde_json::json!({
                "correct": correct,
                "payload": built,
            })
        } else {
            serde_json::to_value(built).map_err(|e| e.to_string())?
        };
        Ok((settings_changed, val))
    }

    pub fn export_settings_json(&self) -> serde_json::Value {
        self.inner
            .settings
            .lock()
            .ok()
            .and_then(|g| serde_json::to_value(&*g).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    }
}

impl Module for WordCardsModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "word-cards".to_string(),
            name: "随手背词".to_string(),
            description: "全量英/日分级词库（四六级/雅思/科研/五十音/JLPT N5–N1），搭载 FSRS-5 记忆算法、假名注音与拼写听写".to_string(),
            category: ModuleCategory::Productivity,
            icon: "book".to_string(),
            default_enabled: false,
            requires_permissions: vec![],
            phase: "Phase 2".to_string(),
            coming_soon: false,
            overhead_hint: "按需加载 · 关闭零占用".to_string(),
        }
    }

    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let parsed = WordCardsSettings::from_json(&settings);
        if let Ok(mut guard) = self.inner.settings.lock() {
            *guard = parsed;
        }
        let inner = self.inner.clone();

        Box::pin(async move {
            inner.emit(&ctx);
            loop {
                let secs = inner
                    .settings
                    .lock()
                    .map(|g| g.capsule_rotate_secs)
                    .unwrap_or(30);
                if secs == 0 {
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = inner.notify.notified() => {}
                    }
                } else {
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = inner.notify.notified() => {}
                        _ = tokio::time::sleep(Duration::from_secs(secs as u64)) => {
                            // Only rotate the collapsed capsule preview; never alter current_word_id.
                            inner.rotate_capsule_word();
                            inner.emit(&ctx);
                        }
                    }
                }
            }
            inner.clear_wordbook_cache();
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{ModuleEventSink, ModuleRegistry};
    use hanbao_core::AppEvent;

    struct DummySink;
    impl ModuleEventSink for DummySink {
        fn emit(&self, _event: AppEvent) {}
    }

    #[test]
    fn srs_fsrs_four_ratings_and_mistakes_book() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let mod_wc = WordCardsModule::new(None);

        let p0 = mod_wc.inner.build_payload();
        assert_eq!(p0.lang, "en");
        assert_eq!(p0.book, "cet");
        assert!(!p0.available_books.is_empty());
        let first = p0.current.clone().unwrap();
        assert_eq!(first.state, "new");

        // Forgot -> Learning/Relearning, added to mistakes
        mod_wc
            .apply_action(&ctx, "forgot", serde_json::json!({ "id": first.id }))
            .unwrap();
        let p_forgot = mod_wc.inner.build_payload();
        assert_eq!(p_forgot.mistake_count, 1);

        // Manually focus back on `first.id` to test fuzzy -> good -> easy progression
        {
            let mut cur = mod_wc.inner.current_word_id.lock().unwrap();
            *cur = Some(first.id.clone());
        }
        mod_wc
            .apply_action(&ctx, "fuzzy", serde_json::json!({ "id": first.id }))
            .unwrap();
        {
            let p = mod_wc.inner.persisted.lock().unwrap();
            assert_eq!(p.srs.get(&first.id).unwrap().state, CardState::Learning);
        }

        // Good graduates Learning -> Review; if stability >= 3.0 it clears mistakes, else Easy pushes >= 4d
        {
            let mut cur = mod_wc.inner.current_word_id.lock().unwrap();
            *cur = Some(first.id.clone());
        }
        mod_wc
            .apply_action(&ctx, "easy", serde_json::json!({ "id": first.id }))
            .unwrap();
        let p_easy = mod_wc.inner.build_payload();
        assert_eq!(p_easy.mistake_count, 0);
        {
            let p = mod_wc.inner.persisted.lock().unwrap();
            let rec = p.srs.get(&first.id).unwrap();
            assert_eq!(rec.state, CardState::Review);
            assert!(rec.stability >= 4.0);
        }
    }

    #[test]
    fn review_does_not_increment_new_today() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let mod_wc = WordCardsModule::new(None);

        let p0 = mod_wc.inner.build_payload();
        let first_id = p0.current.clone().unwrap().id;
        mod_wc
            .apply_action(&ctx, "next", serde_json::json!({}))
            .unwrap();
        let second_id = mod_wc.inner.build_payload().current.unwrap().id;
        assert_ne!(first_id, second_id);

        // Seed `first_id` as an already-learned Review word due from yesterday
        {
            let mut p = mod_wc.inner.persisted.lock().unwrap();
            p.srs.insert(
                first_id.clone(),
                SrsRecord {
                    lv: 3,
                    due_sec: now_sec().saturating_sub(120),
                    err: 0,
                    state: CardState::Review,
                    stability: 4.0,
                    difficulty: 5.0,
                    reps: 2,
                    lapses: 0,
                    last_review_sec: now_sec().saturating_sub(4 * 86400),
                    step: 0,
                },
            );
            let mut cur = mod_wc.inner.current_word_id.lock().unwrap();
            *cur = Some(first_id.clone());
        }

        // Review `first_id` -> increments reviewed_today, NOT new_today / learned_today
        mod_wc
            .apply_action(&ctx, "know", serde_json::json!({ "id": first_id }))
            .unwrap();
        let p_after_rev = mod_wc.inner.build_payload();
        assert_eq!(p_after_rev.reviewed_today, 1);
        assert_eq!(p_after_rev.new_today, 0);
        assert_eq!(p_after_rev.learned_today, 0);

        // Now learn `second_id` (a New word) with `fuzzy` -> increments new_today to 1
        {
            let mut cur = mod_wc.inner.current_word_id.lock().unwrap();
            *cur = Some(second_id.clone());
        }
        mod_wc
            .apply_action(&ctx, "fuzzy", serde_json::json!({ "id": second_id }))
            .unwrap();
        let p_after_new = mod_wc.inner.build_payload();
        assert_eq!(p_after_new.new_today, 1);
        assert_eq!(p_after_new.learned_today, 1);
        assert_eq!(p_after_new.reviewed_today, 1);

        // Answering `second_id` again later the same day must NOT double-count new_today or reviewed_today
        {
            let mut cur = mod_wc.inner.current_word_id.lock().unwrap();
            *cur = Some(second_id.clone());
        }
        mod_wc
            .apply_action(&ctx, "know", serde_json::json!({ "id": second_id }))
            .unwrap();
        let p_after_repeat = mod_wc.inner.build_payload();
        assert_eq!(p_after_repeat.new_today, 1);
        assert_eq!(p_after_repeat.learned_today, 1);
        assert_eq!(p_after_repeat.reviewed_today, 1);
    }

    #[test]
    fn capsule_rotation_never_skips_current_word() {
        let mod_wc = WordCardsModule::new(None);
        let p0 = mod_wc.inner.build_payload();
        let cur_id = p0.current.clone().unwrap().id;
        let cap0_id = p0.capsule_word.clone().unwrap().id;
        assert_eq!(cur_id, cap0_id);

        mod_wc.inner.rotate_capsule_word();
        let p1 = mod_wc.inner.build_payload();
        assert_eq!(p1.current.as_ref().map(|c| c.id.as_str()), Some(cur_id.as_str()));
        assert_ne!(
            p1.capsule_word.as_ref().map(|c| c.id.as_str()),
            Some(cap0_id.as_str())
        );
    }

    #[test]
    fn stale_id_action_is_ignored() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let mod_wc = WordCardsModule::new(None);

        let first_id = mod_wc.inner.build_payload().current.unwrap().id;
        mod_wc
            .apply_action(&ctx, "know", serde_json::json!({ "id": first_id }))
            .unwrap();
        let second_id = mod_wc.inner.build_payload().current.unwrap().id;
        assert_ne!(first_id, second_id);

        // Duplicate / stale click with `first_id` must NOT advance past `second_id`
        mod_wc
            .apply_action(&ctx, "know", serde_json::json!({ "id": first_id }))
            .unwrap();
        let still_second = mod_wc.inner.build_payload().current.unwrap().id;
        assert_eq!(still_second, second_id);
        assert_eq!(mod_wc.inner.build_payload().new_today, 1);
    }

    #[test]
    fn legacy_v2_srs_migrates_cleanly() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "hanbao_wc_legacy_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let legacy_path = tmp_dir.join("word_cards_v2.json");
        let legacy_json = serde_json::json!({
            "learned_day_key": today_key(),
            "learned_today": 3,
            "streak_days": 2,
            "srs": {
                "en-cet-00001": { "lv": 4, "due_sec": now_sec() + 86400, "err": 0 },
                "en-cet-00002": { "lv": 1, "due_sec": now_sec() + 300, "err": 1 }
            }
        });
        std::fs::write(&legacy_path, legacy_json.to_string()).unwrap();

        let mod_wc = WordCardsModule::new(Some(tmp_dir.clone()));
        let p = mod_wc.inner.persisted.lock().unwrap();
        let r1 = p.srs.get("en-cet-00001").unwrap();
        assert_eq!(r1.state, CardState::Review);
        assert!(r1.stability >= 14.0);
        let r2 = p.srs.get("en-cet-00002").unwrap();
        assert_eq!(r2.state, CardState::Learning);
        drop(p);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn due_word_priority_picks_most_overdue_first() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let mod_wc = WordCardsModule::new(None);

        let p0 = mod_wc.inner.build_payload();
        let first_id = p0.current.clone().unwrap().id;
        mod_wc
            .apply_action(&ctx, "next", serde_json::json!({}))
            .unwrap();
        let second_id = mod_wc.inner.build_payload().current.unwrap().id;
        assert_ne!(first_id, second_id);

        {
            let mut p = mod_wc.inner.persisted.lock().unwrap();
            p.srs.insert(
                first_id.clone(),
                SrsRecord {
                    lv: 1,
                    due_sec: now_sec().saturating_sub(60),
                    err: 1,
                    state: CardState::Learning,
                    stability: 1.0,
                    difficulty: 5.0,
                    reps: 1,
                    lapses: 0,
                    last_review_sec: now_sec().saturating_sub(600),
                    step: 1,
                },
            );
        }
        if let Ok(mut sk) = mod_wc.inner.session_skipped.lock() {
            sk.clear();
        }
        mod_wc
            .apply_action(&ctx, "next", serde_json::json!({}))
            .unwrap();
        let picked = mod_wc.inner.build_payload().current.unwrap();
        assert_eq!(picked.id, first_id);
        assert!(picked.is_due);
    }

    #[test]
    fn quiz_wrong_stays_for_retry_and_ja_reading_quiz() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let mod_wc = WordCardsModule::new(None);

        mod_wc
            .apply_action(
                &ctx,
                "set_settings",
                serde_json::json!({ "lang": "ja", "book": "n5", "mode": "quiz", "quiz_type": "reading" }),
            )
            .unwrap();
        let p_ja = mod_wc.inner.build_payload();
        assert_eq!(p_ja.lang, "ja");
        assert_eq!(p_ja.quiz_type, "reading");
        assert_eq!(p_ja.quiz_options.len(), 4);
        let target = p_ja.current.clone().unwrap();
        let wrong_opt = p_ja
            .quiz_options
            .iter()
            .find(|o| o.id != target.id)
            .unwrap()
            .id
            .clone();

        let (_, res_wrong) = mod_wc
            .apply_action(
                &ctx,
                "quiz_answer",
                serde_json::json!({ "id": target.id, "chosen_id": wrong_opt }),
            )
            .unwrap();
        assert_eq!(
            res_wrong.get("correct").and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(
            mod_wc.inner.build_payload().current.as_ref().unwrap().id,
            target.id
        );
        assert_eq!(mod_wc.inner.build_payload().mistake_count, 1);

        let (_, res_ok) = mod_wc
            .apply_action(
                &ctx,
                "quiz_answer",
                serde_json::json!({ "id": target.id, "chosen_id": target.id }),
            )
            .unwrap();
        assert_eq!(res_ok.get("correct").and_then(|v| v.as_bool()), Some(true));
        assert_ne!(
            mod_wc.inner.build_payload().current.as_ref().unwrap().id,
            target.id
        );
    }

    #[test]
    fn spell_check_en_and_ja_romaji_with_hints() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let mod_wc = WordCardsModule::new(None);

        mod_wc
            .apply_action(&ctx, "set_settings", serde_json::json!({ "mode": "spell" }))
            .unwrap();
        let cur_en = mod_wc.inner.build_payload().current.unwrap();

        mod_wc
            .apply_action(&ctx, "spell_hint", serde_json::json!({}))
            .unwrap();
        assert_eq!(mod_wc.inner.build_payload().spell_hint_count, 1);

        let (_, res_bad) = mod_wc
            .apply_action(
                &ctx,
                "submit_spell",
                serde_json::json!({ "id": cur_en.id, "input": "wrong_xyz" }),
            )
            .unwrap();
        assert_eq!(
            res_bad.get("correct").and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(mod_wc.inner.build_payload().spell_hint_count, 2);

        let (_, res_ok) = mod_wc
            .apply_action(
                &ctx,
                "submit_spell",
                serde_json::json!({ "id": cur_en.id, "input": cur_en.word.to_uppercase() }),
            )
            .unwrap();
        assert_eq!(res_ok.get("correct").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(mod_wc.inner.build_payload().spell_hint_count, 0);

        mod_wc
            .apply_action(
                &ctx,
                "set_settings",
                serde_json::json!({ "lang": "ja", "book": "n5", "mode": "spell" }),
            )
            .unwrap();
        let cur_ja = mod_wc.inner.build_payload().current.unwrap();
        let (_, res_ja) = mod_wc
            .apply_action(
                &ctx,
                "submit_spell",
                serde_json::json!({ "id": cur_ja.id, "input": cur_ja.romaji }),
            )
            .unwrap();
        assert_eq!(res_ja.get("correct").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn persists_progress_and_current_word_across_restart() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let tmp_dir = std::env::temp_dir().join(format!(
            "hanbao_wc_restart_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);

        let expected_id: String;
        let first_id: String;
        {
            let mod_wc = WordCardsModule::new(Some(tmp_dir.clone()));
            let p0 = mod_wc.inner.build_payload();
            first_id = p0.current.clone().unwrap().id;
            mod_wc
                .apply_action(&ctx, "know", serde_json::json!({ "id": first_id }))
                .unwrap();
            let p1 = mod_wc.inner.build_payload();
            assert_eq!(p1.new_today, 1);
            assert_eq!(p1.learned_today, 1);
            expected_id = p1.current.clone().unwrap().id;
            assert_ne!(expected_id, first_id);
        }

        let restarted = WordCardsModule::new(Some(tmp_dir.clone()));
        let restored = restarted.inner.build_payload();
        assert_eq!(restored.new_today, 1);
        assert_eq!(restored.learned_today, 1);
        assert_eq!(
            restored.current.as_ref().map(|c| c.id.as_str()),
            Some(expected_id.as_str())
        );
        {
            let p = restarted.inner.persisted.lock().unwrap();
            assert_eq!(p.srs.get(&first_id).map(|r| r.state), Some(CardState::Learning));
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn random_queue_next_no_loop_and_postpone_due() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let mod_wc = WordCardsModule::new(None);
        let now = now_sec();

        // Seed 3 due words in `en`/`cet`
        let pool_ids: Vec<String> = {
            let p_snap = mod_wc.inner.persisted.lock().unwrap().clone();
            mod_wc
                .inner
                .pool_for_selection("en", "cet", &p_snap, now)
                .into_iter()
                .take(4)
                .map(|x| x.id)
                .collect()
        };
        assert!(pool_ids.len() >= 4);

        {
            let mut p = mod_wc.inner.persisted.lock().unwrap();
            for (idx, id) in pool_ids.iter().take(3).enumerate() {
                p.srs.insert(
                    id.clone(),
                    SrsRecord {
                        lv: 3,
                        due_sec: now.saturating_sub(300 - (idx as u64) * 30),
                        err: 0,
                        state: CardState::Review,
                        stability: 5.0,
                        difficulty: 5.0,
                        reps: 2,
                        lapses: 0,
                        last_review_sec: now.saturating_sub(86400),
                        step: 0,
                    },
                );
            }
        }

        // Calling `next` repeatedly must cycle through all 3 due words without bouncing 0<->1
        let id0 = mod_wc.inner.build_payload().current.unwrap().id;
        mod_wc.apply_action(&ctx, "next", serde_json::json!({})).unwrap();
        let id1 = mod_wc.inner.build_payload().current.unwrap().id;
        mod_wc.apply_action(&ctx, "next", serde_json::json!({})).unwrap();
        let id2 = mod_wc.inner.build_payload().current.unwrap().id;
        assert_ne!(id0, id1);
        assert_ne!(id1, id2);
        assert_ne!(id0, id2);

        // Switch to random spot-check queue
        mod_wc
            .apply_action(&ctx, "set_settings", serde_json::json!({ "study_queue": "random" }))
            .unwrap();
        let p_rand = mod_wc.inner.build_payload();
        assert_eq!(p_rand.study_queue, "random");
        assert!(p_rand.current.is_some());
        assert_eq!(p_rand.due_count, 3);

        // Postpone due words clears due_count while preserving SRS review state
        mod_wc
            .apply_action(&ctx, "postpone_due", serde_json::json!({}))
            .unwrap();
        let p_post = mod_wc.inner.build_payload();
        assert_eq!(p_post.due_count, 0);
        {
            let p = mod_wc.inner.persisted.lock().unwrap();
            for id in pool_ids.iter().take(3) {
                let rec = p.srs.get(id).unwrap();
                assert_eq!(rec.state, CardState::Review);
                assert!(rec.due_sec > now);
            }
        }
    }
}
