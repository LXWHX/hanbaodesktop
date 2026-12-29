use crate::media_smtc::lrc_parser::{format_lrc, parse_lrc};
use crate::winhttp::{self, HttpRequestOptions};
use serde_json::Value;

const TRANSLATE_BATCH_SIZE: usize = 40;

#[derive(Debug, Clone)]
pub struct TranslateConfig {
    pub engine: String, // "free" | "openai_compat" | "deepl" | "off"
    pub endpoint: String,
    pub api_key: String,
    pub model: String,
}

impl Default for TranslateConfig {
    fn default() -> Self {
        Self {
            engine: "free".to_string(),
            endpoint: String::new(),
            api_key: String::new(),
            model: "gpt-4o-mini".to_string(),
        }
    }
}

/// Returns true only if the text contains Hiragana or Katakana.
pub fn contains_japanese_kana(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            '\u{3040}'..='\u{309F}' // Hiragana
            | '\u{30A0}'..='\u{30FF}' // Katakana
            | '\u{31F0}'..='\u{31FF}' // Katakana Phonetic Extensions
        )
    })
}

/// Returns true if the text contains Korean Hangul syllables or Jamo.
pub fn contains_korean_hangul(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            '\u{AC00}'..='\u{D7AF}' // Hangul Syllables
            | '\u{1100}'..='\u{11FF}' // Hangul Jamo
            | '\u{3130}'..='\u{318F}' // Hangul Compatibility Jamo
        )
    })
}

/// Returns true when the lyric text contains Japanese or Korean script (tracks that benefit from romaji).
pub fn is_japanese_or_korean_lyrics(raw_lrc: &str) -> bool {
    let parsed = parse_lrc(raw_lrc);
    parsed
        .lines
        .iter()
        .any(|(_, line)| contains_japanese_kana(line) || contains_korean_hangul(line))
}

fn is_mostly_chinese(raw_lrc: &str) -> bool {
    let parsed = parse_lrc(raw_lrc);
    if parsed.lines.is_empty() {
        return false;
    }
    let mut han = 0usize;
    let mut kana = 0usize;
    let mut latin = 0usize;
    for (_, line) in &parsed.lines {
        for c in line.chars() {
            if matches!(c, '\u{3040}'..='\u{30FF}') {
                kana += 1;
            } else if matches!(c, '\u{4E00}'..='\u{9FFF}') {
                han += 1;
            } else if c.is_ascii_alphabetic() {
                latin += 1;
            }
        }
    }
    kana == 0 && han > 0 && han >= latin
}

fn parse_numbered_output(raw: &str, expected: usize) -> Vec<String> {
    let mut out = vec![String::new(); expected];
    let mut matched = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Match formats like "[0] ...", "0. ...", "0: ..."
        if let Some(rest) = trimmed.strip_prefix('[') {
            if let Some(end) = rest.find(']') {
                if let Ok(idx) = rest[..end].trim().parse::<usize>() {
                    if idx < expected {
                        out[idx] = rest[end + 1..].trim().to_string();
                        matched += 1;
                        continue;
                    }
                }
            }
        }
        if let Some(sep) = trimmed.find(['.', ':', '、']) {
            if let Ok(idx) = trimmed[..sep].trim().parse::<usize>() {
                if idx < expected {
                    out[idx] = trimmed[sep + 1..].trim().to_string();
                    matched += 1;
                }
            }
        }
    }
    if matched * 2 < expected {
        // Fallback: line-by-line positional mapping.
        let plain: Vec<&str> = raw
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        for (i, item) in out.iter_mut().enumerate() {
            if item.is_empty() {
                if let Some(p) = plain.get(i) {
                    *item = (*p).to_string();
                }
            }
        }
    }
    out
}

fn translate_batch_free(lines: &[String]) -> Result<Vec<String>, String> {
    let joined = lines.join("\n");
    let encoded = winhttp::url_encode_component(&joined);
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=zh-CN&dt=t&q={encoded}"
    );
    let opts = HttpRequestOptions {
        timeout_ms: 8_000,
        max_bytes: 512 * 1024,
        follow_redirects: true,
        bypass_proxy: false,
    };
    let resp = winhttp::request("GET", &url, &[], None, &opts)?;
    if resp.status < 200 || resp.status >= 300 {
        return Err(format!("free translate HTTP {}", resp.status));
    }
    let val: Value = serde_json::from_str(&resp.body).map_err(|e| format!("parse translate json: {e}"))?;
    let mut full = String::new();
    if let Some(segments) = val.get(0).and_then(Value::as_array) {
        for seg in segments {
            if let Some(part) = seg.get(0).and_then(Value::as_str) {
                full.push_str(part);
            }
        }
    }
    let split: Vec<String> = full.split('\n').map(|s| s.trim().to_string()).collect();
    if split.len() == lines.len() {
        Ok(split)
    } else {
        let mut out = Vec::with_capacity(lines.len());
        for i in 0..lines.len() {
            out.push(split.get(i).cloned().unwrap_or_default());
        }
        Ok(out)
    }
}

fn translate_batch_openai(lines: &[String], cfg: &TranslateConfig) -> Result<Vec<String>, String> {
    let base = cfg.endpoint.trim().trim_end_matches('/');
    if base.is_empty() || cfg.api_key.trim().is_empty() {
        return Err("OpenAI 兼容翻译缺少 endpoint 或 api_key".to_string());
    }
    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let prompt_lines: String = lines
        .iter()
        .enumerate()
        .map(|(i, l)| format!("[{i}] {l}"))
        .collect::<Vec<_>>()
        .join("\n");
    let model = if cfg.model.trim().is_empty() {
        "gpt-4o-mini"
    } else {
        cfg.model.trim()
    };
    let body = serde_json::json!({
        "model": model,
        "temperature": 0.2,
        "messages": [
            {
                "role": "system",
                "content": "Translate each numbered lyric line into natural Simplified Chinese. Preserve the exact [index] prefix on every line and output only the translated lines."
            },
            {
                "role": "user",
                "content": prompt_lines
            }
        ]
    })
    .to_string();
    let auth = format!("Bearer {}", cfg.api_key.trim());
    let headers = [
        ("Content-Type", "application/json"),
        ("Authorization", auth.as_str()),
    ];
    let opts = HttpRequestOptions {
        timeout_ms: 15_000,
        max_bytes: 512 * 1024,
        follow_redirects: true,
        bypass_proxy: false,
    };
    let resp = winhttp::request("POST", &url, &headers, Some(&body), &opts)?;
    if resp.status < 200 || resp.status >= 300 {
        return Err(format!("OpenAI translate HTTP {}", resp.status));
    }
    let val: Value = serde_json::from_str(&resp.body).map_err(|e| format!("parse openai json: {e}"))?;
    let content = val
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| "OpenAI response missing content".to_string())?;
    Ok(parse_numbered_output(content, lines.len()))
}

fn translate_batch_deepl(lines: &[String], cfg: &TranslateConfig) -> Result<Vec<String>, String> {
    let key = cfg.api_key.trim();
    if key.is_empty() {
        return Err("DeepL 翻译缺少 api_key".to_string());
    }
    let url = if !cfg.endpoint.trim().is_empty() {
        cfg.endpoint.trim().to_string()
    } else if key.ends_with(":fx") {
        "https://api-free.deepl.com/v2/translate".to_string()
    } else {
        "https://api.deepl.com/v2/translate".to_string()
    };
    let body = serde_json::json!({
        "text": lines,
        "target_lang": "ZH",
    })
    .to_string();
    let auth = format!("DeepL-Auth-Key {key}");
    let headers = [
        ("Content-Type", "application/json"),
        ("Authorization", auth.as_str()),
    ];
    let opts = HttpRequestOptions {
        timeout_ms: 12_000,
        max_bytes: 512 * 1024,
        follow_redirects: true,
        bypass_proxy: false,
    };
    let resp = winhttp::request("POST", &url, &headers, Some(&body), &opts)?;
    if resp.status < 200 || resp.status >= 300 {
        return Err(format!("DeepL HTTP {}", resp.status));
    }
    let val: Value = serde_json::from_str(&resp.body).map_err(|e| format!("parse deepl json: {e}"))?;
    let arr = val
        .get("translations")
        .and_then(Value::as_array)
        .ok_or_else(|| "DeepL response missing translations".to_string())?;
    let out: Vec<String> = arr
        .iter()
        .map(|item| {
            item.get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        })
        .collect();
    Ok(out)
}

/// Translate an entire LRC track into Simplified Chinese in chunks (<= 40 lines/batch).
/// Returns `(trans_lrc, trans_source)`.
pub fn translate_lrc_to_zh(raw_lrc: &str, cfg: &TranslateConfig) -> Result<(String, String), String> {
    if cfg.engine == "off" {
        return Err("翻译引擎已关闭".to_string());
    }
    if is_mostly_chinese(raw_lrc) {
        return Err("当前歌词已为中文，无需翻译".to_string());
    }
    let parsed = parse_lrc(raw_lrc);
    if parsed.lines.is_empty() {
        return Err("没有可翻译的歌词".to_string());
    }
    let texts: Vec<String> = parsed.lines.iter().map(|(_, t)| t.clone()).collect();
    let mut translated: Vec<String> = Vec::with_capacity(texts.len());
    for chunk in texts.chunks(TRANSLATE_BATCH_SIZE) {
        let part = match cfg.engine.as_str() {
            "openai_compat" => translate_batch_openai(chunk, cfg)?,
            "deepl" => translate_batch_deepl(chunk, cfg)?,
            _ => translate_batch_free(chunk)?,
        };
        for i in 0..chunk.len() {
            translated.push(part.get(i).cloned().unwrap_or_default());
        }
    }
    let pairs: Vec<(f64, String)> = parsed
        .lines
        .into_iter()
        .zip(translated)
        .filter_map(|((ts, _), t)| {
            let trimmed = t.trim().to_string();
            (!trimmed.is_empty()).then_some((ts, trimmed))
        })
        .collect();
    if pairs.is_empty() {
        return Err("翻译结果为空".to_string());
    }
    let source = match cfg.engine.as_str() {
        "openai_compat" | "deepl" => "custom_api",
        _ => "auto_translate",
    };
    Ok((format_lrc(&pairs), source.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_japanese_and_korean_from_chinese() {
        assert!(contains_japanese_kana("君のことが好きだよ"));
        assert!(contains_japanese_kana("スターライト"));
        assert!(contains_korean_hangul("사랑해요"));
        assert!(!contains_japanese_kana("晴天周杰伦"));
        assert!(!contains_japanese_kana("Nobody Knows"));
        assert!(is_japanese_or_korean_lyrics("[00:01.00]光るなら\n[00:05.00]雨上がり"));
        assert!(is_japanese_or_korean_lyrics("[00:01.00]사랑해요\n[00:05.00]안녕"));
        assert!(!is_japanese_or_korean_lyrics("[00:01.00]窗外的麻雀\n[00:05.00]在电线杆上多嘴"));
    }

    #[test]
    fn parses_numbered_batch_output() {
        let raw = "[0] 你好\n[1] 世界\n[2] 晚安";
        let out = parse_numbered_output(raw, 3);
        assert_eq!(out, vec!["你好", "世界", "晚安"]);
    }
}
