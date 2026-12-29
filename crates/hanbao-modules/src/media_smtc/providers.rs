use crate::media_smtc::enrich::is_japanese_or_korean_lyrics;
use crate::media_smtc::lrc_parser::{format_lrc, parse_lrc};
use crate::media_smtc::normalizer::{clean_artist, clean_title, score_candidate, sort_candidates};
use crate::winhttp::{self, HttpRequestOptions};
use base64::Engine;
use flate2::read::ZlibDecoder;
use hanbao_core::LyricCandidateDto;
use serde_json::Value;
use std::io::Read;
use tokio_util::sync::CancellationToken;
use tracing::debug;

#[derive(Debug, Clone)]
pub struct FetchedLyrics {
    pub provider: String,
    pub provider_track_id: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: Option<f64>,
    pub raw_lrc: String,
    pub trans_lrc: Option<String>,
    pub roma_lrc: Option<String>,
    pub trans_source: Option<String>,
    pub roma_source: Option<String>,
}

fn http_opts() -> HttpRequestOptions {
    HttpRequestOptions {
        timeout_ms: 7_000,
        max_bytes: 1024 * 1024,
        follow_redirects: true,
        bypass_proxy: false,
    }
}

fn decode_b64_utf8(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .ok()?;
    let s = String::from_utf8_lossy(&bytes).trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn has_lrc_timestamps(s: &str) -> bool {
    s.contains('[') && s.contains(':') && s.contains(']')
}

// ---------------------------------------------------------------------------
// Provider 1: QQ Music (anonymous public endpoints)
// ---------------------------------------------------------------------------

fn qq_search_candidates(query: &str, target_title: &str, target_artist: &str, target_dur: f64) -> Vec<LyricCandidateDto> {
    let body = serde_json::json!({
        "comm": { "ct": "19", "cv": "1859", "uin": "0" },
        "req": {
            "method": "DoSearchForQQMusicDesktop",
            "module": "music.search.SearchCgiService",
            "param": {
                "grp": 1,
                "num_per_page": 6,
                "page_num": 1,
                "query": query,
                "search_type": 0
            }
        }
    })
    .to_string();
    let headers = [
        ("Content-Type", "application/json"),
        ("Referer", "https://y.qq.com/"),
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"),
    ];
    let resp = match winhttp::request(
        "POST",
        "https://u.y.qq.com/cgi-bin/musicu.fcg",
        &headers,
        Some(&body),
        &http_opts(),
    ) {
        Ok(r) if r.status == 200 => r,
        _ => return Vec::new(),
    };
    let val: Value = match serde_json::from_str(&resp.body) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let list = match val.pointer("/req/data/body/song/list").and_then(Value::as_array) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for item in list {
        let mid = item.get("mid").and_then(Value::as_str).unwrap_or("");
        let title = item.get("name").and_then(Value::as_str).unwrap_or("");
        if mid.is_empty() || title.is_empty() {
            continue;
        }
        let artist = item
            .get("singer")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("name").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        let dur = item.get("interval").and_then(Value::as_f64).filter(|d| *d > 0.0);
        let score = score_candidate(target_title, target_artist, target_dur, title, &artist, dur, false, false);
        out.push(LyricCandidateDto {
            provider: "qq".to_string(),
            provider_track_id: mid.to_string(),
            title: title.to_string(),
            artist,
            duration_secs: dur,
            has_trans: false,
            has_roma: false,
            score,
        });
    }
    sort_candidates(&mut out);
    out
}

fn qq_fetch_lyric(songmid: &str, title: &str, artist: &str, dur: Option<f64>) -> Option<FetchedLyrics> {
    let mid_enc = winhttp::url_encode_component(songmid);
    let url = format!(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={mid_enc}&format=json&inCharset=utf8&outCharset=utf-8&nobase64=0"
    );
    let headers = [
        ("Referer", "https://y.qq.com/portal/player.html"),
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"),
    ];
    let resp = winhttp::request("GET", &url, &headers, None, &http_opts()).ok()?;
    if resp.status != 200 {
        return None;
    }
    let val: Value = serde_json::from_str(&resp.body).ok()?;
    let raw_lrc = val
        .get("lyric")
        .and_then(Value::as_str)
        .and_then(decode_b64_utf8)?;
    let trans_lrc = val
        .get("trans")
        .and_then(Value::as_str)
        .and_then(decode_b64_utf8);
    let roma_lrc = val
        .get("roma")
        .and_then(Value::as_str)
        .and_then(decode_b64_utf8);
    let trans_source = trans_lrc.as_ref().map(|_| "provider".to_string());
    let roma_source = roma_lrc.as_ref().map(|_| "provider".to_string());
    Some(FetchedLyrics {
        provider: "qq".to_string(),
        provider_track_id: songmid.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        duration_secs: dur,
        raw_lrc,
        trans_lrc,
        roma_lrc,
        trans_source,
        roma_source,
    })
}

// ---------------------------------------------------------------------------
// Provider 2: NetEase Cloud Music (anonymous public API)
// ---------------------------------------------------------------------------

fn netease_search_candidates(query: &str, target_title: &str, target_artist: &str, target_dur: f64) -> Vec<LyricCandidateDto> {
    let q_enc = winhttp::url_encode_component(query);
    let url = format!(
        "https://music.163.com/api/search/get/web?csrf_token=&type=1&offset=0&total=true&limit=6&s={q_enc}"
    );
    let headers = [
        ("Referer", "https://music.163.com/"),
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"),
    ];
    let resp = match winhttp::request("GET", &url, &headers, None, &http_opts()) {
        Ok(r) if r.status == 200 => r,
        _ => return Vec::new(),
    };
    let val: Value = match serde_json::from_str(&resp.body) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let list = match val.pointer("/result/songs").and_then(Value::as_array) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for item in list {
        let id = match item.get("id").and_then(Value::as_i64) {
            Some(i) if i > 0 => i.to_string(),
            _ => continue,
        };
        let title = item.get("name").and_then(Value::as_str).unwrap_or("");
        if title.is_empty() {
            continue;
        }
        let artist = item
            .get("artists")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("name").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        let dur = item
            .get("duration")
            .and_then(Value::as_f64)
            .map(|ms| ms / 1000.0)
            .filter(|d| *d > 0.0);
        let score = score_candidate(target_title, target_artist, target_dur, title, &artist, dur, false, false);
        out.push(LyricCandidateDto {
            provider: "netease".to_string(),
            provider_track_id: id,
            title: title.to_string(),
            artist,
            duration_secs: dur,
            has_trans: false,
            has_roma: false,
            score,
        });
    }
    sort_candidates(&mut out);
    out
}

fn netease_fetch_lyric(song_id: &str, title: &str, artist: &str, dur: Option<f64>) -> Option<FetchedLyrics> {
    let id_enc = winhttp::url_encode_component(song_id);
    let url = format!("https://music.163.com/api/song/lyric?id={id_enc}&lv=-1&tv=-1&rv=-1");
    let headers = [
        ("Referer", "https://music.163.com/"),
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"),
    ];
    let resp = winhttp::request("GET", &url, &headers, None, &http_opts()).ok()?;
    if resp.status != 200 {
        return None;
    }
    let val: Value = serde_json::from_str(&resp.body).ok()?;
    let raw_lrc = val
        .pointer("/lrc/lyric")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())?;
    let trans_lrc = val
        .pointer("/tlyric/lyric")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let roma_lrc = val
        .pointer("/romalrc/lyric")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let trans_source = trans_lrc.as_ref().map(|_| "provider".to_string());
    let roma_source = roma_lrc.as_ref().map(|_| "provider".to_string());
    Some(FetchedLyrics {
        provider: "netease".to_string(),
        provider_track_id: song_id.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        duration_secs: dur,
        raw_lrc,
        trans_lrc,
        roma_lrc,
        trans_source,
        roma_source,
    })
}

// ---------------------------------------------------------------------------
// Provider 3: LRCLIB fallback
// ---------------------------------------------------------------------------

fn lrclib_get_exact(title: &str, artist: &str, duration_secs: f64) -> Option<FetchedLyrics> {
    let t_enc = winhttp::url_encode_component(title);
    let a_enc = winhttp::url_encode_component(artist);
    let dur_param = if duration_secs > 1.0 {
        format!("&duration={}", duration_secs.round() as u64)
    } else {
        String::new()
    };
    let url = format!("https://lrclib.net/api/get?track_name={t_enc}&artist_name={a_enc}{dur_param}");
    let headers = [("User-Agent", "HanbaoDesktop/1.1 (Windows; SMTC lyrics)")];
    let resp = winhttp::request("GET", &url, &headers, None, &http_opts()).ok()?;
    if resp.status != 200 {
        return None;
    }
    let val: Value = serde_json::from_str(&resp.body).ok()?;
    lrclib_value_to_fetched(&val)
}

fn lrclib_search_with_synced(
    query: &str,
    target_title: &str,
    target_artist: &str,
    target_dur: f64,
) -> (Vec<LyricCandidateDto>, Vec<(LyricCandidateDto, String)>) {
    let q_enc = winhttp::url_encode_component(query);
    let url = format!("https://lrclib.net/api/search?q={q_enc}");
    let headers = [("User-Agent", "HanbaoDesktop/1.1 (Windows; SMTC lyrics)")];
    let resp = match winhttp::request("GET", &url, &headers, None, &http_opts()) {
        Ok(r) if r.status == 200 => r,
        _ => return (Vec::new(), Vec::new()),
    };
    let arr: Vec<Value> = match serde_json::from_str(&resp.body) {
        Ok(a) => a,
        Err(_) => return (Vec::new(), Vec::new()),
    };
    let mut out = Vec::new();
    let mut synced_entries = Vec::new();
    for item in arr.into_iter().take(8) {
        let id = match item.get("id").and_then(Value::as_i64) {
            Some(i) => i.to_string(),
            None => continue,
        };
        let title = item.get("trackName").and_then(Value::as_str).unwrap_or("");
        let artist = item.get("artistName").and_then(Value::as_str).unwrap_or("");
        if title.is_empty() {
            continue;
        }
        let synced_str = item
            .get("syncedLyrics")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let has_sync = synced_str.is_some();
        let has_plain = item
            .get("plainLyrics")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if !has_sync && !has_plain {
            continue;
        }
        let dur = item.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0);
        let mut score = score_candidate(target_title, target_artist, target_dur, title, artist, dur, false, false);
        if has_sync {
            score += 6.0;
        }
        let cand = LyricCandidateDto {
            provider: "lrclib".to_string(),
            provider_track_id: id,
            title: title.to_string(),
            artist: artist.to_string(),
            duration_secs: dur,
            has_trans: false,
            has_roma: false,
            score,
        };
        if let Some(s) = synced_str {
            synced_entries.push((cand.clone(), s.to_string()));
        }
        out.push(cand);
    }
    sort_candidates(&mut out);
    synced_entries.sort_by(|a, b| {
        b.0.score
            .partial_cmp(&a.0.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    (out, synced_entries)
}

fn lrclib_search_candidates(query: &str, target_title: &str, target_artist: &str, target_dur: f64) -> Vec<LyricCandidateDto> {
    lrclib_search_with_synced(query, target_title, target_artist, target_dur).0
}

fn lrclib_value_to_fetched(val: &Value) -> Option<FetchedLyrics> {
    let raw_lrc = val
        .get("syncedLyrics")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            val.get("plainLyrics")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        })?
        .trim()
        .to_string();
    let id = val
        .get("id")
        .and_then(Value::as_i64)
        .map(|i| i.to_string())
        .unwrap_or_default();
    let title = val
        .get("trackName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let artist = val
        .get("artistName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let duration_secs = val.get("duration").and_then(Value::as_f64);
    Some(FetchedLyrics {
        provider: "lrclib".to_string(),
        provider_track_id: id,
        title,
        artist,
        duration_secs,
        raw_lrc,
        trans_lrc: None,
        roma_lrc: None,
        trans_source: None,
        roma_source: None,
    })
}

fn lrclib_fetch_by_id(id: &str) -> Option<FetchedLyrics> {
    let id_enc = winhttp::url_encode_component(id);
    let url = format!("https://lrclib.net/api/get/{id_enc}");
    let headers = [("User-Agent", "HanbaoDesktop/1.1 (Windows; SMTC lyrics)")];
    let resp = winhttp::request("GET", &url, &headers, None, &http_opts()).ok()?;
    if resp.status != 200 {
        return None;
    }
    let val: Value = serde_json::from_str(&resp.body).ok()?;
    lrclib_value_to_fetched(&val)
}

// ---------------------------------------------------------------------------
// Provider 3: Kugou Music KRC (anonymous public API, includes trans + romaji)
// ---------------------------------------------------------------------------

const KRC_MAX_BYTES: usize = 2 * 1024 * 1024;
const KRC_KEY: [u8; 16] = [
    0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47,
    0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e, 0x69,
];

fn krc_decode_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.len() > KRC_MAX_BYTES {
        return None;
    }
    let payload = bytes.strip_prefix(b"krc1")?;
    let xored: Vec<u8> = payload
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ KRC_KEY[i % KRC_KEY.len()])
        .collect();
    let mut out = String::new();
    ZlibDecoder::new(xored.as_slice())
        .take(KRC_MAX_BYTES as u64 + 1)
        .read_to_string(&mut out)
        .ok()?;
    if out.len() > KRC_MAX_BYTES {
        return None;
    }
    Some(out.trim_start_matches('\u{feff}').to_string())
}

fn strip_krc_word_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        if c == '<' {
            in_tag = true;
        } else if c == '>' && in_tag {
            in_tag = false;
        } else if !in_tag {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn join_krc_roma_tokens(tokens: &[String]) -> String {
    let has_ws = tokens.iter().any(|t| t.chars().any(char::is_whitespace));
    let joined = if has_ws {
        tokens.concat()
    } else {
        tokens
            .iter()
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_krc_language_header(b64: &str) -> (Vec<String>, Vec<String>) {
    let mut roma_lines: Vec<String> = Vec::new();
    let mut trans_lines: Vec<String> = Vec::new();
    let Some(json_str) = decode_b64_utf8(b64) else {
        return (roma_lines, trans_lines);
    };
    let Ok(val) = serde_json::from_str::<Value>(&json_str) else {
        return (roma_lines, trans_lines);
    };
    let Some(contents) = val.get("content").and_then(Value::as_array) else {
        return (roma_lines, trans_lines);
    };
    for entry in contents {
        let kind = entry.get("type").and_then(Value::as_i64).unwrap_or(-1);
        let Some(rows) = entry.get("lyricContent").and_then(Value::as_array) else {
            continue;
        };
        if kind == 0 && roma_lines.is_empty() {
            roma_lines = rows
                .iter()
                .map(|row| {
                    let tokens: Vec<String> = row
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    join_krc_roma_tokens(&tokens)
                })
                .collect();
        } else if kind == 1 && trans_lines.is_empty() {
            trans_lines = rows
                .iter()
                .map(|row| {
                    row.as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join("")
                                .trim()
                                .to_string()
                        })
                        .unwrap_or_default()
                })
                .collect();
        }
    }
    (roma_lines, trans_lines)
}

/// Parse decrypted KRC text into canonical LRC `(raw_lrc, trans_lrc, roma_lrc)`.
fn parse_krc_tracks(krc_text: &str) -> Option<(String, Option<String>, Option<String>)> {
    let mut roma_by_idx: Vec<String> = Vec::new();
    let mut trans_by_idx: Vec<String> = Vec::new();
    let mut body_lines: Vec<(f64, String)> = Vec::new();

    for raw_line in krc_text.lines() {
        let line = raw_line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("[language:") {
            if let Some(b64) = rest.strip_suffix(']') {
                let (r, t) = parse_krc_language_header(b64.trim());
                roma_by_idx = r;
                trans_by_idx = t;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some(close) = rest.find(']') {
                let tag = &rest[..close];
                if let Some((start_str, dur_str)) = tag.split_once(',') {
                    if let (Ok(start_ms), Ok(_dur_ms)) = (
                        start_str.trim().parse::<u64>(),
                        dur_str.trim().parse::<u64>(),
                    ) {
                        let ts = start_ms as f64 / 1000.0;
                        let text = strip_krc_word_tags(&rest[close + 1..]);
                        body_lines.push((ts, text));
                    }
                }
            }
        }
    }

    if body_lines.is_empty() {
        return None;
    }

    let mut raw_pairs: Vec<(f64, String)> = Vec::with_capacity(body_lines.len());
    let mut trans_pairs: Vec<(f64, String)> = Vec::new();
    let mut roma_pairs: Vec<(f64, String)> = Vec::new();

    for (idx, (ts, text)) in body_lines.into_iter().enumerate() {
        if !text.is_empty() {
            raw_pairs.push((ts, text.clone()));
        }
        if let Some(t) = trans_by_idx.get(idx) {
            let tt = t.trim();
            if !tt.is_empty() && tt != "//" {
                trans_pairs.push((ts, tt.to_string()));
            }
        }
        if let Some(r) = roma_by_idx.get(idx) {
            let rt = r.trim();
            if !rt.is_empty() && rt != "//" && !rt.eq_ignore_ascii_case(&text) {
                roma_pairs.push((ts, rt.to_string()));
            }
        }
    }

    if raw_pairs.is_empty() {
        return None;
    }
    let raw_lrc = format_lrc(&raw_pairs);
    let trans_lrc = (!trans_pairs.is_empty()).then(|| format_lrc(&trans_pairs));
    let roma_lrc = (!roma_pairs.is_empty()).then(|| format_lrc(&roma_pairs));
    Some((raw_lrc, trans_lrc, roma_lrc))
}

fn kugou_search_candidates(
    query: &str,
    target_title: &str,
    target_artist: &str,
    target_dur: f64,
) -> Vec<LyricCandidateDto> {
    let q_enc = winhttp::url_encode_component(query);
    let dur_param = if target_dur > 1.0 {
        format!("&duration={}", (target_dur * 1000.0).round() as u64)
    } else {
        String::new()
    };
    let url = format!(
        "https://lyrics.kugou.com/search?ver=1&man=yes&client=pc&keyword={q_enc}{dur_param}"
    );
    let headers = [("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")];
    let resp = match winhttp::request("GET", &url, &headers, None, &http_opts()) {
        Ok(r) if r.status == 200 => r,
        _ => return Vec::new(),
    };
    let val: Value = match serde_json::from_str(&resp.body) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let list = match val.get("candidates").and_then(Value::as_array) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for item in list.iter().take(6) {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        let accesskey = item.get("accesskey").and_then(Value::as_str).unwrap_or("");
        let title = item.get("song").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() || accesskey.is_empty() || title.is_empty() {
            continue;
        }
        let artist = item
            .get("singer")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let dur = item
            .get("duration")
            .and_then(Value::as_f64)
            .map(|ms| ms / 1000.0)
            .filter(|d| *d > 0.0);
        let score = score_candidate(target_title, target_artist, target_dur, title, &artist, dur, false, false);
        out.push(LyricCandidateDto {
            provider: "kugou".to_string(),
            provider_track_id: format!("{id}|{accesskey}"),
            title: title.to_string(),
            artist,
            duration_secs: dur,
            has_trans: false,
            has_roma: false,
            score,
        });
    }
    sort_candidates(&mut out);
    out
}

fn kugou_fetch_lyric(
    composite_id: &str,
    title: &str,
    artist: &str,
    dur: Option<f64>,
) -> Option<FetchedLyrics> {
    let (id, accesskey) = composite_id.split_once('|')?;
    let id_enc = winhttp::url_encode_component(id);
    let key_enc = winhttp::url_encode_component(accesskey);
    let url = format!(
        "https://lyrics.kugou.com/download?ver=1&client=pc&id={id_enc}&accesskey={key_enc}&fmt=krc&charset=utf8"
    );
    let headers = [("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")];
    let resp = winhttp::request("GET", &url, &headers, None, &http_opts()).ok()?;
    if resp.status != 200 {
        return None;
    }
    let val: Value = serde_json::from_str(&resp.body).ok()?;
    let content_b64 = val.get("content").and_then(Value::as_str)?.trim();
    if content_b64.is_empty() {
        return None;
    }
    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(content_b64)
        .ok()?;
    let krc_text = krc_decode_bytes(&raw_bytes)?;
    let (raw_lrc, trans_lrc, roma_lrc) = parse_krc_tracks(&krc_text)?;
    let trans_source = trans_lrc.as_ref().map(|_| "provider".to_string());
    let roma_source = roma_lrc.as_ref().map(|_| "provider".to_string());
    Some(FetchedLyrics {
        provider: "kugou".to_string(),
        provider_track_id: composite_id.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        duration_secs: dur,
        raw_lrc,
        trans_lrc,
        roma_lrc,
        trans_source,
        roma_source,
    })
}

// ---------------------------------------------------------------------------
// Public async API (cascading QQ -> NetEase -> Kugou KRC -> LRCLIB + cross-provider fill)
// ---------------------------------------------------------------------------

pub async fn search_candidates(
    query: String,
    target_title: String,
    target_artist: String,
    target_duration_secs: f64,
) -> Vec<LyricCandidateDto> {
    tokio::task::spawn_blocking(move || {
        let q = query.trim().to_string();
        if q.is_empty() {
            return Vec::new();
        }
        let mut all = Vec::new();
        all.extend(qq_search_candidates(&q, &target_title, &target_artist, target_duration_secs));
        all.extend(netease_search_candidates(&q, &target_title, &target_artist, target_duration_secs));
        all.extend(kugou_search_candidates(&q, &target_title, &target_artist, target_duration_secs));
        all.extend(lrclib_search_candidates(&q, &target_title, &target_artist, target_duration_secs));
        sort_candidates(&mut all);
        all.truncate(15);
        all
    })
    .await
    .unwrap_or_default()
}

pub async fn fetch_by_candidate(
    provider: String,
    provider_track_id: String,
    title: String,
    artist: String,
    duration_secs: Option<f64>,
) -> Option<FetchedLyrics> {
    tokio::task::spawn_blocking(move || match provider.as_str() {
        "qq" => qq_fetch_lyric(&provider_track_id, &title, &artist, duration_secs),
        "netease" => netease_fetch_lyric(&provider_track_id, &title, &artist, duration_secs),
        "kugou" => kugou_fetch_lyric(&provider_track_id, &title, &artist, duration_secs),
        "lrclib" => lrclib_fetch_by_id(&provider_track_id),
        _ => None,
    })
    .await
    .ok()
    .flatten()
}

// ---------------------------------------------------------------------------
// Cross-provider track alignment & supplementation
// ---------------------------------------------------------------------------

fn normalize_lyric_line(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !c.is_whitespace()
                && !c.is_ascii_punctuation()
                && !matches!(
                    c,
                    '、' | '。' | '！' | '？' | '…' | '〜' | '・' | '（' | '）' | '【' | '】' | '「' | '」' | '『' | '』' | '　'
                )
        })
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_romanized_lrc(raw_lrc: &str) -> bool {
    let parsed = parse_lrc(raw_lrc);
    if !parsed.synced || parsed.lines.len() < 4 {
        return false;
    }
    let mut latin = 0usize;
    let mut cjk_or_kana = 0usize;
    for (_, line) in &parsed.lines {
        for c in line.chars() {
            if c.is_ascii_alphabetic() {
                latin += 1;
            } else if matches!(
                c,
                '\u{3040}'..='\u{30FF}'
                | '\u{31F0}'..='\u{31FF}'
                | '\u{4E00}'..='\u{9FFF}'
                | '\u{3400}'..='\u{4DBF}'
                | '\u{AC00}'..='\u{D7AF}'
            ) {
                cjk_or_kana += 1;
            }
        }
    }
    cjk_or_kana == 0 && latin >= 20
}

fn nearest_in_slice<'a>(target_ts: f64, lines: &'a [(f64, String)], tolerance: f64) -> Option<&'a str> {
    let mut best: Option<(f64, &'a str)> = None;
    for (ts, text) in lines {
        let delta = (*ts - target_ts).abs();
        if delta <= tolerance {
            if best.is_none_or(|(bd, _)| delta < bd) {
                best = Some((delta, text.as_str()));
            }
        } else if *ts > target_ts + tolerance {
            break;
        }
    }
    best.map(|(_, t)| t)
}

/// Align a secondary provider's track (romaji or translation) onto the primary provider's
/// synced timeline, compensating for constant timestamp offsets between providers.
fn align_secondary_track_to_primary(
    primary_raw: &str,
    secondary_raw: Option<&str>,
    secondary_track: &str,
) -> Option<String> {
    let primary = parse_lrc(primary_raw);
    let sec_track = parse_lrc(secondary_track);
    if !primary.synced || !sec_track.synced || primary.lines.is_empty() || sec_track.lines.is_empty() {
        return None;
    }

    let mut aligned: Vec<(f64, String)> = Vec::with_capacity(primary.lines.len());

    if let Some(sr) = secondary_raw {
        let sec_orig = parse_lrc(sr);
        if sec_orig.synced && !sec_orig.lines.is_empty() {
            // Pair each secondary original line with its same-provider track line (±150ms).
            let paired: Vec<(f64, String, String)> = sec_orig
                .lines
                .iter()
                .filter_map(|(ts, orig_text)| {
                    let track_text = nearest_in_slice(*ts, &sec_track.lines, 0.15)?;
                    let norm = normalize_lyric_line(orig_text);
                    Some((*ts, norm, track_text.to_string()))
                })
                .collect();

            // Estimate constant timestamp offset (primary_ts - sec_ts) via matching normalized text.
            let mut deltas: Vec<f64> = Vec::new();
            for (p_ts, p_text) in &primary.lines {
                let p_norm = normalize_lyric_line(p_text);
                if p_norm.is_empty() {
                    continue;
                }
                if let Some((s_ts, _, _)) = paired
                    .iter()
                    .filter(|(s_ts, s_norm, _)| *s_norm == p_norm && (*p_ts - *s_ts).abs() <= 4.0)
                    .min_by(|a, b| {
                        (*p_ts - a.0)
                            .abs()
                            .partial_cmp(&(*p_ts - b.0).abs())
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                {
                    deltas.push(*p_ts - *s_ts);
                }
            }
            let offset = if deltas.len() >= 2 {
                deltas.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                deltas[deltas.len() / 2]
            } else {
                0.0
            };

            for (p_ts, p_text) in &primary.lines {
                let p_norm = normalize_lyric_line(p_text);
                let text_match = if !p_norm.is_empty() {
                    paired
                        .iter()
                        .filter(|(s_ts, s_norm, _)| {
                            *s_norm == p_norm && ((*s_ts + offset) - *p_ts).abs() <= 1.5
                        })
                        .min_by(|a, b| {
                            ((a.0 + offset) - *p_ts)
                                .abs()
                                .partial_cmp(&((b.0 + offset) - *p_ts).abs())
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                        .map(|(_, _, t)| t.as_str())
                } else {
                    None
                };
                let matched = text_match
                    .or_else(|| nearest_in_slice(*p_ts - offset, &sec_track.lines, 0.45));
                if let Some(t) = matched {
                    if !t.trim().is_empty() {
                        aligned.push((*p_ts, t.trim().to_string()));
                    }
                }
            }
        }
    }

    if aligned.is_empty() && secondary_raw.is_none() {
        for (p_ts, _) in &primary.lines {
            if let Some(t) = nearest_in_slice(*p_ts, &sec_track.lines, 0.60) {
                if !t.trim().is_empty() {
                    aligned.push((*p_ts, t.trim().to_string()));
                }
            }
        }
    }

    let min_required = (primary.lines.len() * 30 / 100).max(3).min(primary.lines.len());
    if aligned.len() < min_required {
        return None;
    }
    Some(format_lrc(&aligned))
}

fn supplement_missing_tracks(primary: &mut FetchedLyrics, secondary: &FetchedLyrics) {
    if primary.roma_lrc.is_none() {
        if let Some(sec_roma) = secondary.roma_lrc.as_deref() {
            if let Some(aligned) = align_secondary_track_to_primary(
                &primary.raw_lrc,
                Some(&secondary.raw_lrc),
                sec_roma,
            ) {
                debug!(
                    "media-smtc supplemented roma_lrc from {} onto {}",
                    secondary.provider, primary.provider
                );
                primary.roma_lrc = Some(aligned);
                primary.roma_source = Some(format!("{}_fallback", secondary.provider));
            }
        }
    }
    if primary.trans_lrc.is_none() {
        if let Some(sec_trans) = secondary.trans_lrc.as_deref() {
            if let Some(aligned) = align_secondary_track_to_primary(
                &primary.raw_lrc,
                Some(&secondary.raw_lrc),
                sec_trans,
            ) {
                debug!(
                    "media-smtc supplemented trans_lrc from {} onto {}",
                    secondary.provider, primary.provider
                );
                primary.trans_lrc = Some(aligned);
                primary.trans_source = Some(format!("{}_fallback", secondary.provider));
            }
        }
    }
}

pub async fn fetch_best_lyrics(
    title: String,
    artist: String,
    duration_secs: f64,
    cancel: CancellationToken,
) -> (Option<FetchedLyrics>, Vec<LyricCandidateDto>) {
    let ct = clean_title(&title);
    let ca = clean_artist(&artist);
    let query = if ca.is_empty() {
        ct.clone()
    } else {
        format!("{ct} {ca}")
    };

    let task = tokio::task::spawn_blocking(move || {
        let mut all_candidates = Vec::new();
        let mut primary: Option<FetchedLyrics> = None;

        // 1. QQ Music
        let qq_cands = qq_search_candidates(&query, &title, &artist, duration_secs);
        all_candidates.extend(qq_cands.iter().cloned());
        if let Some(best) = qq_cands.first().filter(|c| c.score >= 50.0) {
            if let Some(fetched) = qq_fetch_lyric(&best.provider_track_id, &best.title, &best.artist, best.duration_secs) {
                debug!("media-smtc QQ hit: {} - {} (trans={}, roma={})", fetched.title, fetched.artist, fetched.trans_lrc.is_some(), fetched.roma_lrc.is_some());
                primary = Some(fetched);
            }
        }

        // 2. NetEase Cloud Music (run if primary missing, unsynced, or lacks trans/roma;
        //    check up to top 3 high-scoring candidates to supplement missing roma/trans separately)
        let need_ne = match &primary {
            None => true,
            Some(p) => !has_lrc_timestamps(&p.raw_lrc) || p.trans_lrc.is_none() || p.roma_lrc.is_none(),
        };
        if need_ne {
            let ne_cands = netease_search_candidates(&query, &title, &artist, duration_secs);
            all_candidates.extend(ne_cands.iter().cloned());
            let richness = |f: &FetchedLyrics| -> u8 {
                (f.trans_lrc.is_some() as u8) * 2 + (f.roma_lrc.is_some() as u8)
            };
            for cand in ne_cands.iter().filter(|c| c.score >= 50.0).take(3) {
                let Some(ne_fetched) = netease_fetch_lyric(
                    &cand.provider_track_id,
                    &cand.title,
                    &cand.artist,
                    cand.duration_secs,
                ) else {
                    continue;
                };
                debug!(
                    "media-smtc NetEase hit: {} - {} (trans={}, roma={})",
                    ne_fetched.title,
                    ne_fetched.artist,
                    ne_fetched.trans_lrc.is_some(),
                    ne_fetched.roma_lrc.is_some()
                );
                match primary.take() {
                    None => primary = Some(ne_fetched),
                    Some(mut p) => {
                        let p_synced = has_lrc_timestamps(&p.raw_lrc);
                        let ne_synced = has_lrc_timestamps(&ne_fetched.raw_lrc);
                        if (!p_synced && ne_synced)
                            || (ne_synced && richness(&ne_fetched) > richness(&p))
                        {
                            let mut next = ne_fetched;
                            supplement_missing_tracks(&mut next, &p);
                            primary = Some(next);
                        } else {
                            supplement_missing_tracks(&mut p, &ne_fetched);
                            primary = Some(p);
                        }
                    }
                }
                if let Some(p) = &primary {
                    if has_lrc_timestamps(&p.raw_lrc) && p.trans_lrc.is_some() && p.roma_lrc.is_some() {
                        break;
                    }
                }
            }
        }

        // 3. Kugou KRC (run if primary missing, unsynced, or lacks trans/roma;
        //    KRC embeds community romaji + Chinese translation in [language:...])
        let need_kugou = match &primary {
            None => true,
            Some(p) => !has_lrc_timestamps(&p.raw_lrc) || p.trans_lrc.is_none() || p.roma_lrc.is_none(),
        };
        if need_kugou {
            let kg_cands = kugou_search_candidates(&query, &title, &artist, duration_secs);
            all_candidates.extend(kg_cands.iter().cloned());
            let richness = |f: &FetchedLyrics| -> u8 {
                (f.trans_lrc.is_some() as u8) * 2 + (f.roma_lrc.is_some() as u8)
            };
            for cand in kg_cands.iter().filter(|c| c.score >= 50.0).take(3) {
                let Some(kg_fetched) = kugou_fetch_lyric(
                    &cand.provider_track_id,
                    &cand.title,
                    &cand.artist,
                    cand.duration_secs,
                ) else {
                    continue;
                };
                debug!(
                    "media-smtc Kugou KRC hit: {} - {} (trans={}, roma={})",
                    kg_fetched.title,
                    kg_fetched.artist,
                    kg_fetched.trans_lrc.is_some(),
                    kg_fetched.roma_lrc.is_some()
                );
                match primary.take() {
                    None => primary = Some(kg_fetched),
                    Some(mut p) => {
                        let p_synced = has_lrc_timestamps(&p.raw_lrc);
                        let kg_synced = has_lrc_timestamps(&kg_fetched.raw_lrc);
                        if (!p_synced && kg_synced)
                            || (kg_synced && richness(&kg_fetched) > richness(&p))
                        {
                            let mut next = kg_fetched;
                            supplement_missing_tracks(&mut next, &p);
                            primary = Some(next);
                        } else {
                            supplement_missing_tracks(&mut p, &kg_fetched);
                            primary = Some(p);
                        }
                    }
                }
                if let Some(p) = &primary {
                    if has_lrc_timestamps(&p.raw_lrc) && p.trans_lrc.is_some() && p.roma_lrc.is_some() {
                        break;
                    }
                }
            }
        }

        // 4. LRCLIB fallback (raw lyrics fallback + standalone romanized track supplementation)
        let need_lrclib_raw = match &primary {
            None => true,
            Some(p) => !has_lrc_timestamps(&p.raw_lrc),
        };
        let mut lrclib_synced_cache: Option<Vec<(LyricCandidateDto, String)>> = None;
        if need_lrclib_raw {
            if let Some(exact) = lrclib_get_exact(&ct, &ca, duration_secs) {
                if primary.is_none() || has_lrc_timestamps(&exact.raw_lrc) {
                    primary = Some(exact);
                }
            } else {
                let (lrc_cands, synced_entries) = lrclib_search_with_synced(&query, &title, &artist, duration_secs);
                all_candidates.extend(lrc_cands.iter().cloned());
                if let Some(best) = lrc_cands.first().filter(|c| c.score >= 48.0) {
                    if let Some(fetched) = lrclib_fetch_by_id(&best.provider_track_id) {
                        if primary.is_none() || has_lrc_timestamps(&fetched.raw_lrc) {
                            primary = Some(fetched);
                        }
                    }
                }
                lrclib_synced_cache = Some(synced_entries);
            }
        }

        // If primary is a synced JP/KR song still missing romaji, try supplementing from LRCLIB romanized entries.
        if let Some(p) = primary.as_mut() {
            if has_lrc_timestamps(&p.raw_lrc)
                && p.roma_lrc.is_none()
                && is_japanese_or_korean_lyrics(&p.raw_lrc)
            {
                let synced_entries = match lrclib_synced_cache {
                    Some(entries) => entries,
                    None => {
                        let (lrc_cands, entries) = lrclib_search_with_synced(&query, &title, &artist, duration_secs);
                        all_candidates.extend(lrc_cands);
                        entries
                    }
                };
                for (cand, synced_lrc) in synced_entries.into_iter().filter(|(c, _)| c.score >= 48.0) {
                    if !is_romanized_lrc(&synced_lrc) {
                        continue;
                    }
                    if let Some(aligned) = align_secondary_track_to_primary(&p.raw_lrc, None, &synced_lrc) {
                        debug!(
                            "media-smtc supplemented roma_lrc from LRCLIB romanized track {} ({})",
                            cand.title, cand.provider_track_id
                        );
                        p.roma_lrc = Some(aligned);
                        p.roma_source = Some("lrclib_fallback".to_string());
                        break;
                    }
                }
            }
        }

        sort_candidates(&mut all_candidates);
        all_candidates.truncate(12);
        (primary, all_candidates)
    });

    tokio::select! {
        _ = cancel.cancelled() => (None, Vec::new()),
        res = task => res.unwrap_or((None, Vec::new())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_fetched(provider: &str, raw: &str, trans: Option<&str>, roma: Option<&str>) -> FetchedLyrics {
        FetchedLyrics {
            provider: provider.to_string(),
            provider_track_id: "1".to_string(),
            title: "Test".to_string(),
            artist: "Artist".to_string(),
            duration_secs: Some(200.0),
            raw_lrc: raw.to_string(),
            trans_lrc: trans.map(str::to_string),
            roma_lrc: roma.map(str::to_string),
            trans_source: trans.map(|_| "provider".to_string()),
            roma_source: roma.map(|_| "provider".to_string()),
        }
    }

    #[test]
    fn supplements_missing_romaji_from_secondary_with_offset() {
        let mut qq = dummy_fetched(
            "qq",
            "[00:10.00]光るなら\n[00:14.00]雨上がりの虹も\n[00:18.00]君となら\n",
            Some("[00:10.00]如果绽放光芒\n[00:14.00]雨后彩虹也是\n[00:18.00]只要和你一起\n"),
            None,
        );
        let netease = dummy_fetched(
            "netease",
            "[00:10.80]光るなら\n[00:14.80]雨上がりの虹も\n[00:18.80]君となら\n",
            None,
            Some("[00:10.80]hikaru nara\n[00:14.80]ameagari no niji mo\n[00:18.80]kimi to nara\n"),
        );

        supplement_missing_tracks(&mut qq, &netease);

        assert_eq!(qq.roma_source.as_deref(), Some("netease_fallback"));
        let roma = qq.roma_lrc.as_deref().expect("roma_lrc should be supplemented");
        assert!(roma.contains("[00:10.000]hikaru nara"), "got: {roma}");
        assert!(roma.contains("[00:14.000]ameagari no niji mo"), "got: {roma}");
        assert!(roma.contains("[00:18.000]kimi to nara"), "got: {roma}");
        assert!(qq.trans_lrc.is_some(), "existing QQ trans should be preserved");
    }

    #[test]
    fn detects_and_aligns_lrclib_romanized_track() {
        let raw = "[00:10.00]光るなら\n[00:14.00]雨上がりの虹も\n[00:18.00]君となら\n[00:22.00]笑えるよ\n";
        let lrclib_roma = "[00:10.20]hikaru nara\n[00:14.10]ameagari no niji mo\n[00:18.25]kimi to nara\n[00:22.05]waraeru yo\n";

        assert!(is_romanized_lrc(lrclib_roma));
        assert!(!is_romanized_lrc(raw));

        let aligned = align_secondary_track_to_primary(raw, None, lrclib_roma)
            .expect("should align romanized LRCLIB track");
        assert!(aligned.contains("[00:10.000]hikaru nara"));
        assert!(aligned.contains("[00:22.000]waraeru yo"));
    }

    #[test]
    fn rejects_mismatched_secondary_track() {
        let raw = "[00:10.00]光るなら\n[00:14.00]雨上がりの虹も\n[00:18.00]君となら\n[00:22.00]笑えるよ\n";
        let unrelated = "[01:00.00]completely different\n[01:05.00]song timestamps\n[01:10.00]way off\n[01:15.00]mismatch\n";
        assert!(align_secondary_track_to_primary(raw, None, unrelated).is_none());
    }

    #[test]
    fn decodes_krc_binary_and_extracts_romaji_and_translation() {
        use flate2::{write::ZlibEncoder, Compression};
        use std::io::Write;

        let lang_json = serde_json::json!({
            "version": 1,
            "content": [
                {
                    "type": 0,
                    "language": 0,
                    "lyricContent": [
                        ["hi ", "ka ", "ru ", "na ", "ra"],
                        ["ki", "mi", "to"]
                    ]
                },
                {
                    "type": 1,
                    "language": 0,
                    "lyricContent": [
                        ["如果绽放光芒"],
                        ["和你一起"]
                    ]
                }
            ]
        })
        .to_string();
        let lang_b64 = base64::engine::general_purpose::STANDARD.encode(lang_json.as_bytes());
        let krc_plain = format!(
            "[ti:光るなら]\n[language:{lang_b64}]\n[10000,3000]<0,500,0>光<500,500,0>る<1000,500,0>な<1500,500,0>ら\n[14500,2500]<0,500,0>君<500,500,0>と\n"
        );

        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(krc_plain.as_bytes()).unwrap();
        let compressed = enc.finish().unwrap();
        let mut krc_bin = b"krc1".to_vec();
        krc_bin.extend(
            compressed
                .iter()
                .enumerate()
                .map(|(i, b)| b ^ KRC_KEY[i % KRC_KEY.len()]),
        );

        let decoded = krc_decode_bytes(&krc_bin).expect("should decrypt krc1 binary");
        let (raw_lrc, trans_lrc, roma_lrc) = parse_krc_tracks(&decoded).expect("should parse KRC tracks");

        assert!(raw_lrc.contains("[00:10.000]光るなら"), "raw: {raw_lrc}");
        assert!(raw_lrc.contains("[00:14.500]君と"), "raw: {raw_lrc}");
        let trans = trans_lrc.expect("trans should exist");
        assert!(trans.contains("[00:10.000]如果绽放光芒"), "trans: {trans}");
        assert!(trans.contains("[00:14.500]和你一起"), "trans: {trans}");
        let roma = roma_lrc.expect("roma should exist");
        assert!(roma.contains("[00:10.000]hi ka ru na ra"), "roma: {roma}");
        assert!(roma.contains("[00:14.500]ki mi to"), "roma: {roma}");
    }
}
