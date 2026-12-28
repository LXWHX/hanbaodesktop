use hanbao_core::LyricCandidateDto;

fn fold_fullwidth(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{3000}' => out.push(' '),
            '\u{FF01}'..='\u{FF5E}' => {
                if let Some(ascii) = char::from_u32(c as u32 - 0xFEE0) {
                    out.push(ascii);
                } else {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn strip_trailing_extension(s: &str) -> &str {
    let lower = s.to_ascii_lowercase();
    for ext in [".mp3", ".flac", ".wav", ".m4a", ".ogg", ".aac", ".opus"] {
        if lower.ends_with(ext) && s.len() > ext.len() {
            return &s[..s.len() - ext.len()];
        }
    }
    s
}

fn is_noise_bracket(inner: &str) -> bool {
    let l = inner.trim().to_ascii_lowercase();
    l.starts_with("feat.")
        || l.starts_with("feat ")
        || l.starts_with("ft.")
        || l.starts_with("ft ")
        || l.starts_with("with ")
        || l.contains("remaster")
        || l.contains("radio edit")
        || l.contains("single version")
        || l.contains("album version")
        || l.contains("explicit")
        || l.contains("deluxe")
        || l.contains("bonus track")
        || l.contains("original mix")
        || l.contains("extended mix")
        || l.contains("mono")
        || l.contains("stereo")
        || l.contains("official")
        || l.contains("lyric video")
        || l.contains("music video")
        || l.contains("audio")
        || l == "live"
        || l.ends_with(" live")
}

fn strip_noise_brackets(input: &str, open: char, close: char) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == open {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == close) {
                let end = i + 1 + rel_end;
                let inner: String = chars[i + 1..end].iter().collect();
                if is_noise_bracket(&inner) {
                    i = end + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn strip_noise_suffix(input: &str) -> String {
    let mut s = input.trim().to_string();
    for sep in [" - ", " – ", " — "] {
        if let Some(idx) = s.rfind(sep) {
            let tail = s[idx + sep.len()..].trim().to_ascii_lowercase();
            let is_noise = tail.contains("remaster")
                || tail.contains("radio edit")
                || tail.contains("single version")
                || tail.contains("album version")
                || tail.contains("deluxe")
                || tail.contains("bonus track")
                || tail.contains("explicit")
                || tail.contains("mono")
                || tail.contains("stereo")
                || tail.contains("from ")
                || tail == "live"
                || tail.starts_with("live at ")
                || tail.starts_with("live from ")
                || tail.starts_with("feat.")
                || tail.starts_with("ft.");
            if is_noise && idx > 0 {
                s.truncate(idx);
            }
        }
    }
    s
}

/// Clean common Spotify / player noise suffixes and brackets from a track title.
pub fn clean_title(raw: &str) -> String {
    let folded = fold_fullwidth(raw);
    let no_ext = strip_trailing_extension(folded.trim());
    let no_paren = strip_noise_brackets(no_ext, '(', ')');
    let no_bracket = strip_noise_brackets(&no_paren, '[', ']');
    let no_suffix = strip_noise_suffix(&no_bracket);
    no_suffix.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalize artist string by taking the primary artist tokens cleanly.
pub fn clean_artist(raw: &str) -> String {
    let folded = fold_fullwidth(raw);
    let trimmed = folded.trim();
    for sep in [",", " / ", "/", ";", " & ", " feat. ", " ft. ", " feat "] {
        if let Some(idx) = trimmed.to_ascii_lowercase().find(sep) {
            let head = trimmed[..idx].trim();
            if !head.is_empty() {
                return head.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
    }
    trimmed.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn compact_key_part(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || !c.is_ascii())
        .filter(|c| !c.is_whitespace() && !matches!(c, '・' | '·' | '。' | '、' | '，' | '！' | '？'))
        .collect()
}

/// Stable cache key for a track based on cleaned title, primary artist, and rounded duration.
pub fn build_track_key(title: &str, artist: &str, duration_secs: f64) -> String {
    let t = compact_key_part(&clean_title(title));
    let a = compact_key_part(&clean_artist(artist));
    let dur_bucket = if duration_secs.is_finite() && duration_secs > 1.0 {
        (duration_secs.round() as u64) / 2
    } else {
        0
    };
    format!("{a}::{t}::{dur_bucket}")
}

fn normalized_tokens(s: &str) -> String {
    fold_fullwidth(s)
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || !c.is_ascii() {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lightweight Dice coefficient over character bigrams (handles CJK & Latin uniformly).
pub fn string_similarity(a: &str, b: &str) -> f32 {
    let na = compact_key_part(a);
    let nb = compact_key_part(b);
    if na.is_empty() && nb.is_empty() {
        return 1.0;
    }
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    if na.contains(&nb) || nb.contains(&na) {
        let ratio = (na.chars().count().min(nb.chars().count()) as f32)
            / (na.chars().count().max(nb.chars().count()) as f32);
        return 0.72 + 0.25 * ratio;
    }
    let ca: Vec<char> = na.chars().collect();
    let cb: Vec<char> = nb.chars().collect();
    if ca.len() < 2 || cb.len() < 2 {
        return if ca == cb { 1.0 } else { 0.0 };
    }
    let mut bigrams_a = std::collections::HashMap::<(char, char), i32>::new();
    for w in ca.windows(2) {
        *bigrams_a.entry((w[0], w[1])).or_insert(0) += 1;
    }
    let mut inter = 0i32;
    for w in cb.windows(2) {
        if let Some(cnt) = bigrams_a.get_mut(&(w[0], w[1])) {
            if *cnt > 0 {
                *cnt -= 1;
                inter += 1;
            }
        }
    }
    let total = (ca.len() - 1 + cb.len() - 1) as f32;
    (2.0 * inter as f32 / total).clamp(0.0, 1.0)
}

/// Score a lyric search candidate against the target track metadata.
pub fn score_candidate(
    target_title: &str,
    target_artist: &str,
    target_duration_secs: f64,
    cand_title: &str,
    cand_artist: &str,
    cand_duration_secs: Option<f64>,
    has_trans: bool,
    has_roma: bool,
) -> f32 {
    let ct_target = clean_title(target_title);
    let ct_cand = clean_title(cand_title);
    let title_sim = string_similarity(&ct_target, &ct_cand);

    let ca_target = normalized_tokens(&clean_artist(target_artist));
    let ca_cand = normalized_tokens(cand_artist);
    let artist_sim = if ca_target.is_empty() || ca_cand.is_empty() {
        0.4
    } else {
        string_similarity(&ca_target, &ca_cand)
            .max(string_similarity(target_artist, cand_artist))
    };

    let mut score = title_sim * 55.0 + artist_sim * 25.0;

    if target_duration_secs > 1.0 {
        if let Some(cd) = cand_duration_secs {
            if cd > 1.0 {
                let delta = (cd - target_duration_secs).abs();
                if delta <= 2.0 {
                    score += 20.0;
                } else if delta <= 4.0 {
                    score += 14.0;
                } else if delta <= 8.0 {
                    score += 6.0;
                } else if delta <= 15.0 {
                    score -= 6.0;
                } else {
                    score -= 22.0;
                }
            }
        }
    }

    // Penalize unwanted live/instrumental/karaoke variants unless target requests them.
    let target_low = target_title.to_ascii_lowercase();
    let cand_low = cand_title.to_ascii_lowercase();
    for tag in ["live", "instrumental", "karaoke", "off vocal", "伴奏", "纯音乐"] {
        if cand_low.contains(tag) && !target_low.contains(tag) {
            score -= 18.0;
        }
    }

    if has_trans {
        score += 3.5;
    }
    if has_roma {
        score += 2.5;
    }

    score
}

pub fn sort_candidates(candidates: &mut [LyricCandidateDto]) {
    candidates.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// Detect likely Spotify ads or non-music long podcasts/videos.
pub fn is_ad_or_podcast(title: &str, artist: &str, duration_secs: f64, is_video: bool) -> bool {
    if is_video {
        return true;
    }
    let t = title.trim().to_ascii_lowercase();
    if t.is_empty() || t == "advertisement" || t == "spotify" || t == "广告" {
        return true;
    }
    if artist.trim().is_empty() && duration_secs > 0.0 && duration_secs < 45.0 {
        return true;
    }
    if duration_secs > 0.0 && duration_secs < 32.0 {
        return true;
    }
    // Treat sessions longer than 15 minutes as podcasts/audiobooks/mixes.
    if duration_secs > 15.0 * 60.0 {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_spotify_noise_tags() {
        assert_eq!(clean_title("Yellow - Remastered 2020"), "Yellow");
        assert_eq!(
            clean_title("Starlight (feat. Someone) (Radio Edit)"),
            "Starlight"
        );
        assert_eq!(clean_title("Nobody Knows.flac"), "Nobody Knows");
        assert_eq!(clean_artist("milet, Aimer"), "milet");
        assert_eq!(clean_title("Ｎｏｂｏｄｙ　Ｋｎｏｗｓ"), "Nobody Knows");
    }

    #[test]
    fn duration_matching_prefers_exact_studio_track() {
        let studio = score_candidate(
            "Nobody Knows",
            "milet",
            215.4,
            "Nobody Knows",
            "milet",
            Some(215.0),
            true,
            true,
        );
        let live = score_candidate(
            "Nobody Knows",
            "milet",
            215.4,
            "Nobody Knows (Live)",
            "milet",
            Some(260.0),
            false,
            false,
        );
        assert!(studio > live + 30.0, "studio={studio}, live={live}");
    }

    #[test]
    fn detects_ads_and_podcasts() {
        assert!(is_ad_or_podcast("Advertisement", "", 20.0, false));
        assert!(is_ad_or_podcast("Long Episode", "Podcaster", 1800.0, false));
        assert!(is_ad_or_podcast("Music Video", "Artist", 210.0, true));
        assert!(!is_ad_or_podcast("Nobody Knows", "milet", 215.4, false));
    }
}
