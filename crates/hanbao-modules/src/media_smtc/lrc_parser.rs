use hanbao_core::LyricLineDto;

const ALIGN_TOLERANCE_SECS: f64 = 0.15;

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedLrc {
    pub synced: bool,
    pub offset_ms: i32,
    pub lines: Vec<(f64, String)>,
}

fn parse_timestamp(tag: &str) -> Option<f64> {
    let colon = tag.find(':')?;
    let mins: f64 = tag[..colon].trim().parse().ok()?;
    let sec_part = tag[colon + 1..].trim();
    let (secs, frac) = if let Some(dot) = sec_part.find(['.', ':']) {
        let s: f64 = sec_part[..dot].parse().ok()?;
        let frac_str = &sec_part[dot + 1..];
        let digits: String = frac_str.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            (s, 0.0)
        } else {
            let v: f64 = digits.parse().ok()?;
            let denom = 10f64.powi(digits.len() as i32);
            (s, v / denom)
        }
    } else {
        (sec_part.parse().ok()?, 0.0)
    };
    if mins < 0.0 || secs < 0.0 || secs >= 60.0 {
        return None;
    }
    Some(mins * 60.0 + secs + frac)
}

fn is_metadata_placeholder(text: &str) -> bool {
    let t = text.trim();
    t.is_empty() || t == "//" || t == "/" || t == "·"
}

/// Parse an LRC string into timestamped lines (or plain unsynced lines when no timestamps exist).
pub fn parse_lrc(raw: &str) -> ParsedLrc {
    let mut offset_ms = 0i32;
    let mut timed: Vec<(f64, String)> = Vec::new();
    let mut plain: Vec<String> = Vec::new();

    for raw_line in raw.lines() {
        let line = raw_line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        let mut rest = line;
        let mut timestamps: Vec<f64> = Vec::new();
        let mut is_meta = false;

        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close];
            if let Some(ts) = parse_timestamp(tag) {
                timestamps.push(ts);
                rest = &rest[close + 1..];
            } else if let Some(val) = tag.strip_prefix("offset:") {
                if let Ok(ms) = val.trim().parse::<i32>() {
                    offset_ms = ms;
                }
                is_meta = true;
                rest = &rest[close + 1..];
            } else if matches!(
                tag.split(':').next(),
                Some("ti" | "ar" | "al" | "au" | "by" | "length" | "re" | "ve" | "id" | "hash" | "sign" | "qq" | "total")
            ) && tag.contains(':')
            {
                is_meta = true;
                rest = &rest[close + 1..];
            } else {
                break;
            }
        }

        let text = rest.trim();
        if !timestamps.is_empty() {
            if !is_metadata_placeholder(text) {
                for ts in timestamps {
                    timed.push((ts, text.to_string()));
                }
            }
        } else if !is_meta && !is_metadata_placeholder(text) {
            plain.push(text.to_string());
        }
    }

    if !timed.is_empty() {
        if offset_ms != 0 {
            let shift = (offset_ms as f64) / 1000.0;
            for (ts, _) in &mut timed {
                *ts = (*ts + shift).max(0.0);
            }
        }
        timed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        ParsedLrc {
            synced: true,
            offset_ms,
            lines: timed,
        }
    } else {
        let lines = plain
            .into_iter()
            .enumerate()
            .map(|(idx, text)| (idx as f64 * 4.0, text))
            .collect();
        ParsedLrc {
            synced: false,
            offset_ms,
            lines,
        }
    }
}

fn find_nearest_aligned(target_ts: f64, track: &[(f64, String)], tolerance: f64) -> Option<String> {
    let mut best: Option<(f64, &str)> = None;
    for (ts, text) in track {
        let delta = (*ts - target_ts).abs();
        if delta <= tolerance {
            match best {
                Some((best_delta, _)) if delta >= best_delta => {}
                _ => best = Some((delta, text.as_str())),
            }
        } else if *ts > target_ts + tolerance {
            break;
        }
    }
    best.map(|(_, text)| text.to_string())
        .filter(|t| !is_metadata_placeholder(t))
}

/// Align original, translation, and romaji LRC tracks onto the original timeline (±150ms tolerance).
pub fn merge_three_tracks(
    raw_lrc: &str,
    trans_lrc: Option<&str>,
    roma_lrc: Option<&str>,
) -> (bool, Vec<LyricLineDto>) {
    let orig = parse_lrc(raw_lrc);
    if orig.lines.is_empty() {
        return (false, Vec::new());
    }

    let trans_parsed = trans_lrc.map(parse_lrc);
    let roma_parsed = roma_lrc.map(parse_lrc);

    let mut out = Vec::with_capacity(orig.lines.len());
    for (idx, (ts, text)) in orig.lines.iter().enumerate() {
        let trans = trans_parsed.as_ref().and_then(|tp| {
            if orig.synced && tp.synced {
                find_nearest_aligned(*ts, &tp.lines, ALIGN_TOLERANCE_SECS)
            } else {
                tp.lines
                    .get(idx)
                    .map(|(_, t)| t.clone())
                    .filter(|t| !is_metadata_placeholder(t))
            }
        });
        let roma = roma_parsed.as_ref().and_then(|rp| {
            if orig.synced && rp.synced {
                find_nearest_aligned(*ts, &rp.lines, ALIGN_TOLERANCE_SECS)
            } else {
                rp.lines
                    .get(idx)
                    .map(|(_, t)| t.clone())
                    .filter(|t| !is_metadata_placeholder(t))
            }
        });
        out.push(LyricLineDto {
            time_secs: *ts,
            text: text.clone(),
            trans,
            roma,
        });
    }

    (orig.synced, out)
}

/// Serialize timestamped lines back into canonical LRC text.
pub fn format_lrc(lines: &[(f64, String)]) -> String {
    let mut out = String::with_capacity(lines.len() * 32);
    for (ts, text) in lines {
        let clamped = ts.max(0.0);
        let mins = (clamped / 60.0).floor() as u64;
        let secs = clamped - (mins as f64 * 60.0);
        let whole_secs = secs.floor() as u64;
        let millis = ((secs - whole_secs as f64) * 1000.0).round() as u64;
        let (whole_secs, millis) = if millis >= 1000 {
            (whole_secs + 1, millis - 1000)
        } else {
            (whole_secs, millis)
        };
        let (mins, whole_secs) = if whole_secs >= 60 {
            (mins + 1, whole_secs - 60)
        } else {
            (mins, whole_secs)
        };
        out.push_str(&format!("[{:02}:{:02}.{:03}]{}\n", mins, whole_secs, millis, text));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_multi_timestamps_and_aligns_tracks() {
        let orig = "[ti:Test]\n[00:10.00][00:40.00]Hello\n[00:15.125]World\n";
        let trans = "[00:10.08]你好\n[00:15.05]世界\n[00:40.10]你好\n";
        let roma = "[00:10.02]haro\n[00:15.90]too_far\n";
        let (synced, lines) = merge_three_tracks(orig, Some(trans), Some(roma));
        assert!(synced);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].time_secs, 10.0);
        assert_eq!(lines[0].trans.as_deref(), Some("你好"));
        assert_eq!(lines[0].roma.as_deref(), Some("haro"));
        assert_eq!(lines[1].time_secs, 15.125);
        assert_eq!(lines[1].trans.as_deref(), Some("世界"));
        assert_eq!(lines[1].roma, None); // 0.775s outside ±150ms
        assert_eq!(lines[2].time_secs, 40.0);
        assert_eq!(lines[2].trans.as_deref(), Some("你好"));
    }

    #[test]
    fn falls_back_to_plain_text_when_unsynced() {
        let (synced, lines) = merge_three_tracks("Line one\nLine two\n", None, None);
        assert!(!synced);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Line one");
        assert_eq!(lines[1].text, "Line two");
    }
}
