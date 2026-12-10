use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use chrono::{Duration as ChronoDuration, Local};
use hanbao_core::{
    ModuleCategory, ModuleManifest, WordBookMetaDto, WordCardItemDto, WordCardsPayload,
    WordCardsQuizOptionDto,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

const SRS_INTERVALS: [u64; 8] = [0, 300, 1800, 43200, 86400, 259200, 604800, 1296000];
const MAX_MISTAKES_PER_LANG: usize = 100;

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
    FallbackWord { id: "en-cet-00001", w: "resilient", p: "/rɪˈzɪliənt/", k: "", ro: "", m: "adj. 有韧性的；能迅速恢复的", e: "A resilient system recovers quickly after failure." },
    FallbackWord { id: "en-cet-00002", w: "pragmatic", p: "/præɡˈmætɪk/", k: "", ro: "", m: "adj. 务实的；实用主义的", e: "We took a pragmatic approach to ship on time." },
    FallbackWord { id: "en-cet-00003", w: "ephemeral", p: "/ɪˈfemərəl/", k: "", ro: "", m: "adj. 短暂的；瞬息的", e: "Ephemeral notifications fade out cleanly." },
    FallbackWord { id: "en-cet-00004", w: "ubiquitous", p: "/juːˈbɪkwɪtəs/", k: "", ro: "", m: "adj. 无处不在的；普遍存在的", e: "Smart devices have become ubiquitous." },
    FallbackWord { id: "en-cet-00005", w: "concise", p: "/kənˈsaɪs/", k: "", ro: "", m: "adj. 简明扼要的", e: "Keep commit messages concise." },
    FallbackWord { id: "en-cet-00006", w: "iterate", p: "/ˈɪtəreɪt/", k: "", ro: "", m: "v. 迭代；反复改进", e: "Teams iterate rapidly on feedback." },
];

const FALLBACK_JA: &[FallbackWord] = &[
    FallbackWord { id: "ja-n5-00001", w: "習慣", p: "", k: "しゅうかん", ro: "shuukan", m: "n. 习惯", e: "毎日単語を覚える習慣をつける。" },
    FallbackWord { id: "ja-n5-00002", w: "集中", p: "", k: "しゅうちゅう", ro: "shuuchuu", m: "n./v. 集中；专注", e: "仕事に集中する。" },
    FallbackWord { id: "ja-n5-00003", w: "休憩", p: "", k: "きゅうけい", ro: "kyuukei", m: "n./v. 休息；歇息", e: "少し休憩しましょう。" },
    FallbackWord { id: "ja-n5-00004", w: "確認", p: "", k: "かくにん", ro: "kakunin", m: "n./v. 确认；核实", e: "設定内容をもう一度確認する。" },
    FallbackWord { id: "ja-n5-00005", w: "天気", p: "", k: "てんき", ro: "tenki", m: "n. 天气", e: "今日はいい天気ですね。" },
    FallbackWord { id: "ja-n5-00006", w: "約束", p: "", k: "やくそく", ro: "yakusoku", m: "n./v. 约定；承诺", e: "友達との約束を守る。" },
];

fn book_meta_defs(lang: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    // (book_id, display_name, resource_key_and_id_prefix)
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
        self.daily_goal = self.daily_goal.clamp(5, 200);
        if self.capsule_rotate_secs > 0 {
            self.capsule_rotate_secs = self.capsule_rotate_secs.clamp(10, 300);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct SrsRecord {
    lv: u8,
    due_sec: u64,
    err: u32,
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
    streak_days: u32,
    last_streak_day: String,
    srs: HashMap<String, SrsRecord>,
    mistakes_en: Vec<String>,
    mistakes_ja: Vec<String>,
    custom_words: Vec<CustomWordEntry>,
    current_word_by_book: HashMap<String, String>,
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
    // Accept common Kunrei-shiki / Hepburn equivalences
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
    resource_dir: Mutex<Option<PathBuf>>,
    wordbooks_cache: Mutex<HashMap<String, Arc<Vec<WordBookEntry>>>>,
    manifest_counts: Mutex<Option<HashMap<String, u32>>>,
    settings: Mutex<WordCardsSettings>,
    persisted: Mutex<WordCardsPersisted>,
    current_word_id: Mutex<Option<String>>,
    history: Mutex<Vec<String>>,
    spell_hint_count: Mutex<u32>,
    notify: Notify,
}

impl WordCardsInner {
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
        if loaded.learned_day_key != today_key() {
            loaded.learned_day_key = today_key();
            loaded.learned_today = 0;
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
        now: u64,
    ) -> WordCardItemDto {
        let rec = p_data.srs.get(&entry.id);
        let level = rec.map(|r| r.lv).unwrap_or(0);
        let due_sec = rec.map(|r| r.due_sec).unwrap_or(0);
        let err_count = rec.map(|r| r.err).unwrap_or(0);
        let is_due = due_sec > 0 && due_sec <= now;
        WordCardItemDto {
            id: entry.id.clone(),
            lang: lang.to_string(),
            book: book.to_string(),
            word: entry.w.clone(),
            phonetic: entry.p.clone(),
            kana: entry.k.clone(),
            romaji: entry.ro.clone(),
            meaning: entry.m.clone(),
            example: entry.e.clone(),
            example_cn: entry.ec.clone(),
            custom,
            level,
            is_due,
            err_count,
        }
    }

    fn custom_to_dto(c: &CustomWordEntry, p_data: &WordCardsPersisted, now: u64) -> WordCardItemDto {
        let rec = p_data.srs.get(&c.id);
        let level = rec.map(|r| r.lv).unwrap_or(0);
        let due_sec = rec.map(|r| r.due_sec).unwrap_or(0);
        let err_count = rec.map(|r| r.err).unwrap_or(0);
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
            is_due: due_sec > 0 && due_sec <= now,
            err_count,
        }
    }

    fn find_item_by_id(
        &self,
        id: &str,
        p_data: &WordCardsPersisted,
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
            .map(|e| Self::entry_to_dto(e, lang, book, false, p_data, now))
    }

    fn pool_for_selection(
        &self,
        lang: &str,
        book: &str,
        p_data: &WordCardsPersisted,
        now: u64,
    ) -> Vec<WordCardItemDto> {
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
                    .filter_map(|id| self.find_item_by_id(id, p_data, now))
                    .collect()
            }
            _ => {
                let resource_key = format!("{}_{}", lang, book);
                let entries = self.load_book_entries(&resource_key);
                entries
                    .iter()
                    .map(|e| Self::entry_to_dto(e, lang, book, false, p_data, now))
                    .collect()
            }
        }
    }

    fn pick_next_word(
        pool: &[WordCardItemDto],
        p_data: &WordCardsPersisted,
        exclude_id: Option<&str>,
        now: u64,
    ) -> Option<WordCardItemDto> {
        if pool.is_empty() {
            return None;
        }
        let allow_exclude = pool.len() > 1;
        let is_allowed = |item: &WordCardItemDto| -> bool {
            !allow_exclude || exclude_id != Some(item.id.as_str())
        };

        // 1. Most overdue due word (due_sec > 0 && due_sec <= now)
        let mut best_overdue: Option<(u64, &WordCardItemDto)> = None;
        // 2. First unseen word (lv == 0 && due_sec == 0)
        let mut first_unseen: Option<&WordCardItemDto> = None;
        // 3. Soonest upcoming word
        let mut best_upcoming: Option<(u64, &WordCardItemDto)> = None;

        for item in pool {
            if !is_allowed(item) {
                continue;
            }
            let rec = p_data.srs.get(&item.id);
            let lv = rec.map(|r| r.lv).unwrap_or(0);
            let due = rec.map(|r| r.due_sec).unwrap_or(0);

            if due > 0 && due <= now {
                if best_overdue.map(|(d, _)| due < d).unwrap_or(true) {
                    best_overdue = Some((due, item));
                }
            } else if lv == 0 && due == 0 {
                if first_unseen.is_none() {
                    first_unseen = Some(item);
                }
            } else if best_upcoming.map(|(d, _)| due < d).unwrap_or(true) {
                best_upcoming = Some((due, item));
            }
        }

        best_overdue
            .map(|(_, item)| item.clone())
            .or_else(|| first_unseen.cloned())
            .or_else(|| best_upcoming.map(|(_, item)| item.clone()))
            .or_else(|| pool.first().cloned())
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

        // Supplement distractors from main deck if custom/mistakes deck has < 4 words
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
                .map(|e| Self::entry_to_dto(e, lang, if lang == "ja" { "n5" } else { "cet" }, false, &p_empty, 0))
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

    fn update_streak_on_learn(p: &mut WordCardsPersisted, daily_goal: u32) {
        let today = today_key();
        if p.learned_day_key != today {
            p.learned_day_key = today.clone();
            p.learned_today = 0;
        }
        p.learned_today = p.learned_today.saturating_add(1);
        if p.learned_today >= daily_goal && p.last_streak_day != today {
            if p.last_streak_day == yesterday_key() {
                p.streak_days = p.streak_days.saturating_add(1);
            } else {
                p.streak_days = 1;
            }
            p.last_streak_day = today;
        }
    }

    fn record_know(p: &mut WordCardsPersisted, id: &str, daily_goal: u32, now: u64) {
        let rec = p.srs.entry(id.to_string()).or_default();
        rec.lv = (rec.lv + 1).min(7);
        rec.due_sec = now + SRS_INTERVALS[rec.lv as usize];
        let new_lv = rec.lv;
        if new_lv >= 2 {
            p.mistakes_en.retain(|x| x != id);
            p.mistakes_ja.retain(|x| x != id);
        }
        Self::update_streak_on_learn(p, daily_goal);
    }

    fn record_fuzzy(p: &mut WordCardsPersisted, id: &str, daily_goal: u32, now: u64) {
        let rec = p.srs.entry(id.to_string()).or_default();
        rec.lv = rec.lv.clamp(1, 2);
        rec.due_sec = now + 300;
        Self::update_streak_on_learn(p, daily_goal);
    }

    fn record_forgot(p: &mut WordCardsPersisted, id: &str, lang: &str, now: u64) {
        let rec = p.srs.entry(id.to_string()).or_default();
        rec.lv = 0;
        rec.due_sec = now + 120;
        rec.err = rec.err.saturating_add(1);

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
                            .map(|r| r.due_sec > 0 && r.due_sec <= now)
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
                    .filter(|(k, r)| k.starts_with(prefix) && r.due_sec > 0 && r.due_sec <= now)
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
                let today = today_key();
                if g.learned_day_key != today {
                    g.learned_day_key = today;
                    g.learned_today = 0;
                }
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
            let selected = found.or_else(|| Self::pick_next_word(&pool, &p_data, None, now));
            if let Ok(mut g) = self.current_word_id.lock() {
                *g = selected.as_ref().map(|x| x.id.clone());
            }
            selected
        };

        let quiz_options = if s.mode == "quiz" {
            current
                .as_ref()
                .map(|cur| self.build_quiz_options(&s.lang, &book, &s.quiz_type, &pool, cur))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let mastered_count = pool.iter().filter(|i| i.level >= 4).count() as u32;
        let due_count = pool.iter().filter(|i| i.is_due).count() as u32;
        let mistake_count = if s.lang == "ja" {
            p_data.mistakes_ja.len() as u32
        } else {
            p_data.mistakes_en.len() as u32
        };
        let available_books =
            self.build_available_books(&s.lang, &book, &pool, &p_data, now);
        let custom_words = p_data
            .custom_words
            .iter()
            .filter(|c| c.lang == s.lang)
            .map(|c| Self::custom_to_dto(c, &p_data, now))
            .collect();
        let spell_hint_count = self.spell_hint_count.lock().map(|g| *g).unwrap_or(0);

        WordCardsPayload {
            lang: s.lang,
            book,
            mode: s.mode,
            quiz_type: s.quiz_type,
            hide_furigana: s.hide_furigana,
            voice_accent: s.voice_accent,
            daily_goal: s.daily_goal,
            learned_today: p_data.learned_today,
            total_words: pool.len() as u32,
            mastered_count,
            due_count,
            mistake_count,
            streak_days: p_data.streak_days,
            spell_hint_count,
            show_in_capsule: s.show_in_capsule,
            capsule_rotate_secs: s.capsule_rotate_secs,
            available_books,
            current,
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
        let next_item = Self::pick_next_word(&pool, &p_data, exclude_id, now);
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
        let state_path = storage_dir.map(|d| d.join("word_cards_v2.json"));
        let persisted = WordCardsInner::load_persisted(state_path.as_ref());
        Self {
            inner: Arc::new(WordCardsInner {
                state_path,
                resource_dir: Mutex::new(None),
                wordbooks_cache: Mutex::new(HashMap::new()),
                manifest_counts: Mutex::new(None),
                settings: Mutex::new(WordCardsSettings::default()),
                persisted: Mutex::new(persisted),
                current_word_id: Mutex::new(None),
                history: Mutex::new(Vec::new()),
                spell_hint_count: Mutex::new(0),
                notify: Notify::new(),
            }),
        }
    }

    pub fn set_resource_dir(&self, dir: PathBuf) {
        if let Ok(mut guard) = self.inner.resource_dir.lock() {
            *guard = Some(dir);
        }
    }

    fn resolve_target_id(&self, payload: &serde_json::Value) -> Option<String> {
        payload
            .get("id")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                self.inner
                    .current_word_id
                    .lock()
                    .ok()
                    .and_then(|g| g.clone())
            })
            .or_else(|| self.inner.build_payload().current.map(|c| c.id))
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
                        if let Ok(mut h) = self.inner.history.lock() {
                            h.clear();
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
                self.inner.advance_to_next(cur.as_deref());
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
                if let Some(id) = self.resolve_target_id(&payload) {
                    let goal = self
                        .inner
                        .settings
                        .lock()
                        .map(|g| g.daily_goal)
                        .unwrap_or(20);
                    let now = now_sec();
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        WordCardsInner::record_know(&mut p, &id, goal, now);
                        self.inner.save_persisted(&p);
                    }
                    self.inner.advance_to_next(Some(&id));
                }
            }
            "fuzzy" => {
                if let Some(id) = self.resolve_target_id(&payload) {
                    let goal = self
                        .inner
                        .settings
                        .lock()
                        .map(|g| g.daily_goal)
                        .unwrap_or(20);
                    let now = now_sec();
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        WordCardsInner::record_fuzzy(&mut p, &id, goal, now);
                        self.inner.save_persisted(&p);
                    }
                    self.inner.advance_to_next(Some(&id));
                }
            }
            "forgot" => {
                if let Some(id) = self.resolve_target_id(&payload) {
                    let lang = self
                        .inner
                        .settings
                        .lock()
                        .map(|g| g.lang.clone())
                        .unwrap_or_else(|_| "en".to_string());
                    let now = now_sec();
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        WordCardsInner::record_forgot(&mut p, &id, &lang, now);
                        self.inner.save_persisted(&p);
                    }
                    self.inner.advance_to_next(Some(&id));
                }
            }
            "quiz_answer" => {
                let chosen = payload
                    .get("chosen_id")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string();
                if let Some(target_id) = self.resolve_target_id(&payload) {
                    let correct = chosen == target_id;
                    extra_correct = Some(correct);
                    let (lang, goal) = self
                        .inner
                        .settings
                        .lock()
                        .map(|g| (g.lang.clone(), g.daily_goal))
                        .unwrap_or_else(|_| ("en".to_string(), 20));
                    let now = now_sec();
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        if correct {
                            WordCardsInner::record_know(&mut p, &target_id, goal, now);
                        } else {
                            // Record mistake without advancing so user can retry immediately
                            WordCardsInner::record_forgot(&mut p, &target_id, &lang, now);
                        }
                        self.inner.save_persisted(&p);
                    }
                    if correct {
                        self.inner.advance_to_next(Some(&target_id));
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
                let current_payload = self.inner.build_payload();
                if let Some(cur) = current_payload.current {
                    let target_id = cur.id.clone();
                    let correct = if cur.lang == "ja" {
                        let in_kana = normalize_kana(&input);
                        let w_kana = normalize_kana(&cur.word);
                        let k_kana = normalize_kana(&cur.kana);
                        let in_ro = normalize_romaji(&input);
                        let t_ro = normalize_romaji(&cur.romaji);
                        (!in_kana.is_empty() && (in_kana == w_kana || (!k_kana.is_empty() && in_kana == k_kana)))
                            || (!in_ro.is_empty() && !t_ro.is_empty() && in_ro == t_ro)
                    } else {
                        !input.is_empty()
                            && input.eq_ignore_ascii_case(cur.word.trim())
                    };
                    extra_correct = Some(correct);

                    let (lang, goal) = self
                        .inner
                        .settings
                        .lock()
                        .map(|g| (g.lang.clone(), g.daily_goal))
                        .unwrap_or_else(|_| ("en".to_string(), 20));
                    let now = now_sec();
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        if correct {
                            WordCardsInner::record_know(&mut p, &target_id, goal, now);
                        } else {
                            WordCardsInner::record_forgot(&mut p, &target_id, &lang, now);
                        }
                        self.inner.save_persisted(&p);
                    }
                    if correct {
                        self.inner.advance_to_next(Some(&target_id));
                    } else if let Ok(mut hint) = self.inner.spell_hint_count.lock() {
                        *hint = (*hint + 1).min(16);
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
            description: "全量英/日分级词库（四六级/雅思/科研/五十音/JLPT N5–N1），支持艾宾浩斯复习、假名注音与拼写听写".to_string(),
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
                            let cur = inner.current_word_id.lock().ok().and_then(|g| g.clone());
                            inner.advance_to_next(cur.as_deref());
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
    fn srs_three_tiers_and_mistakes_book() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let mod_wc = WordCardsModule::new(None);

        let p0 = mod_wc.inner.build_payload();
        assert_eq!(p0.lang, "en");
        assert_eq!(p0.book, "cet");
        assert!(!p0.available_books.is_empty());
        let first = p0.current.clone().unwrap();

        // Forgot -> lv = 0, added to mistakes
        mod_wc
            .apply_action(&ctx, "forgot", serde_json::json!({ "id": first.id }))
            .unwrap();
        let p_forgot = mod_wc.inner.build_payload();
        assert_eq!(p_forgot.mistake_count, 1);

        // Fuzzy -> lv = 1, still in mistakes until lv >= 2
        mod_wc
            .apply_action(&ctx, "fuzzy", serde_json::json!({ "id": first.id }))
            .unwrap();
        {
            let p = mod_wc.inner.persisted.lock().unwrap();
            assert_eq!(p.srs.get(&first.id).unwrap().lv, 1);
        }

        // Know once -> lv = 2 -> removed from mistakes
        mod_wc
            .apply_action(&ctx, "know", serde_json::json!({ "id": first.id }))
            .unwrap();
        let p_know2 = mod_wc.inner.build_payload();
        assert_eq!(p_know2.mistake_count, 0);

        // Know twice more -> lv = 4 -> mastered
        mod_wc
            .apply_action(&ctx, "know", serde_json::json!({ "id": first.id }))
            .unwrap();
        mod_wc
            .apply_action(&ctx, "know", serde_json::json!({ "id": first.id }))
            .unwrap();
        let p_master = mod_wc.inner.build_payload();
        assert_eq!(p_master.mastered_count, 1);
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

        // Make first_id overdue in the past
        {
            let mut p = mod_wc.inner.persisted.lock().unwrap();
            p.srs.insert(
                first_id.clone(),
                SrsRecord {
                    lv: 1,
                    due_sec: now_sec().saturating_sub(60),
                    err: 1,
                },
            );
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

        // Wrong answer records mistake and keeps same target word
        let (_, res_wrong) = mod_wc
            .apply_action(
                &ctx,
                "quiz_answer",
                serde_json::json!({ "id": target.id, "chosen_id": wrong_opt }),
            )
            .unwrap();
        assert_eq!(res_wrong.get("correct").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(
            mod_wc.inner.build_payload().current.as_ref().unwrap().id,
            target.id
        );
        assert_eq!(mod_wc.inner.build_payload().mistake_count, 1);

        // Correct answer advances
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

        // Hint increases counter
        mod_wc
            .apply_action(&ctx, "spell_hint", serde_json::json!({}))
            .unwrap();
        assert_eq!(mod_wc.inner.build_payload().spell_hint_count, 1);

        // Wrong spell stays and increments hint
        let (_, res_bad) = mod_wc
            .apply_action(
                &ctx,
                "submit_spell",
                serde_json::json!({ "input": "wrong_xyz" }),
            )
            .unwrap();
        assert_eq!(res_bad.get("correct").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(mod_wc.inner.build_payload().spell_hint_count, 2);

        // Case-insensitive exact match succeeds and advances
        let (_, res_ok) = mod_wc
            .apply_action(
                &ctx,
                "submit_spell",
                serde_json::json!({ "input": cur_en.word.to_uppercase() }),
            )
            .unwrap();
        assert_eq!(res_ok.get("correct").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(mod_wc.inner.build_payload().spell_hint_count, 0);

        // Japanese romaji & kana spelling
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
                serde_json::json!({ "input": cur_ja.romaji }),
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
            assert_eq!(p1.learned_today, 1);
            expected_id = p1.current.clone().unwrap().id;
            assert_ne!(expected_id, first_id);
        }

        // Simulate app restart with a fresh WordCardsModule reading the same storage dir
        let restarted = WordCardsModule::new(Some(tmp_dir.clone()));
        let restored = restarted.inner.build_payload();
        assert_eq!(restored.learned_today, 1);
        assert_eq!(
            restored.current.as_ref().map(|c| c.id.as_str()),
            Some(expected_id.as_str())
        );
        {
            let p = restarted.inner.persisted.lock().unwrap();
            assert_eq!(p.srs.get(&first_id).map(|r| r.lv), Some(1));
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
