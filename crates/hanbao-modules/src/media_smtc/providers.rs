use crate::media_smtc::normalizer::{clean_artist, clean_title, score_candidate, sort_candidates};
use crate::winhttp::{self, HttpRequestOptions};
use base64::Engine;
use hanbao_core::LyricCandidateDto;
use serde_json::Value;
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

fn lrclib_search_candidates(query: &str, target_title: &str, target_artist: &str, target_dur: f64) -> Vec<LyricCandidateDto> {
    let q_enc = winhttp::url_encode_component(query);
    let url = format!("https://lrclib.net/api/search?q={q_enc}");
    let headers = [("User-Agent", "HanbaoDesktop/1.1 (Windows; SMTC lyrics)")];
    let resp = match winhttp::request("GET", &url, &headers, None, &http_opts()) {
        Ok(r) if r.status == 200 => r,
        _ => return Vec::new(),
    };
    let arr: Vec<Value> = match serde_json::from_str(&resp.body) {
        Ok(a) => a,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for item in arr.into_iter().take(6) {
        let id = match item.get("id").and_then(Value::as_i64) {
            Some(i) => i.to_string(),
            None => continue,
        };
        let title = item.get("trackName").and_then(Value::as_str).unwrap_or("");
        let artist = item.get("artistName").and_then(Value::as_str).unwrap_or("");
        if title.is_empty() {
            continue;
        }
        let has_sync = item
            .get("syncedLyrics")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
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
        out.push(LyricCandidateDto {
            provider: "lrclib".to_string(),
            provider_track_id: id,
            title: title.to_string(),
            artist: artist.to_string(),
            duration_secs: dur,
            has_trans: false,
            has_roma: false,
            score,
        });
    }
    sort_candidates(&mut out);
    out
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
// Public async API (cascading QQ -> NetEase -> LRCLIB + cross-provider fill)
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
        "lrclib" => lrclib_fetch_by_id(&provider_track_id),
        _ => None,
    })
    .await
    .ok()
    .flatten()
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

        // 2. NetEase Cloud Music (always run if primary missing or lacks trans/roma)
        let need_ne = match &primary {
            None => true,
            Some(p) => !has_lrc_timestamps(&p.raw_lrc) || p.trans_lrc.is_none() || p.roma_lrc.is_none(),
        };
        if need_ne {
            let ne_cands = netease_search_candidates(&query, &title, &artist, duration_secs);
            all_candidates.extend(ne_cands.iter().cloned());
            if let Some(best) = ne_cands.first().filter(|c| c.score >= 50.0) {
                if let Some(ne_fetched) = netease_fetch_lyric(&best.provider_track_id, &best.title, &best.artist, best.duration_secs) {
                    debug!("media-smtc NetEase hit: {} - {} (trans={}, roma={})", ne_fetched.title, ne_fetched.artist, ne_fetched.trans_lrc.is_some(), ne_fetched.roma_lrc.is_some());
                    match primary.as_ref() {
                        None => primary = Some(ne_fetched),
                        Some(p) => {
                            let p_synced = has_lrc_timestamps(&p.raw_lrc);
                            let ne_synced = has_lrc_timestamps(&ne_fetched.raw_lrc);
                            let richness = |f: &FetchedLyrics| -> u8 {
                                (f.trans_lrc.is_some() as u8) * 2 + (f.roma_lrc.is_some() as u8)
                            };
                            if (!p_synced && ne_synced)
                                || (ne_synced && richness(&ne_fetched) > richness(p))
                            {
                                primary = Some(ne_fetched);
                            }
                        }
                    }
                }
            }
        }

        // 3. LRCLIB fallback
        let need_lrclib = match &primary {
            None => true,
            Some(p) => !has_lrc_timestamps(&p.raw_lrc),
        };
        if need_lrclib {
            if let Some(exact) = lrclib_get_exact(&ct, &ca, duration_secs) {
                if primary.is_none() || has_lrc_timestamps(&exact.raw_lrc) {
                    primary = Some(exact);
                }
            } else {
                let lrc_cands = lrclib_search_candidates(&query, &title, &artist, duration_secs);
                all_candidates.extend(lrc_cands.iter().cloned());
                if let Some(best) = lrc_cands.first().filter(|c| c.score >= 48.0) {
                    if let Some(fetched) = lrclib_fetch_by_id(&best.provider_track_id) {
                        if primary.is_none() || has_lrc_timestamps(&fetched.raw_lrc) {
                            primary = Some(fetched);
                        }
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
