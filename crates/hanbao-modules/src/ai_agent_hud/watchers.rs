use crate::ai_agent_hud::hooks::{codex_home, user_home_dir, workbuddy_dir};
use crate::ai_quota::common::now_ms;
use hanbao_core::{AgentKind, AgentPhase};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone)]
pub struct NormalizedAgentEvent {
    pub session_id: String,
    pub agent: AgentKind,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub phase: AgentPhase,
    pub thought: Option<String>,
    pub tool_id: Option<String>,
    pub tool_name: Option<String>,
    pub tool_summary: Option<String>,
    pub tool_status: Option<String>,
    pub timestamp_ms: u64,
}

pub fn classify_tool_phase(tool_name: &str) -> AgentPhase {
    let lower = tool_name.to_ascii_lowercase();
    if lower.contains("search")
        || lower.contains("grep")
        || lower.contains("glob")
        || lower.contains("find")
        || lower.contains("read")
        || lower.contains("view_file")
        || lower.contains("list_dir")
        || lower.contains("web")
    {
        AgentPhase::Searching
    } else {
        AgentPhase::ToolRunning
    }
}

pub fn truncate_text(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in trimmed.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// Incremental JSONL tailer for passive session observation (Codex rollout logs & agy transcripts).
pub struct PassiveLogTailer {
    offsets: HashMap<PathBuf, u64>,
    initialized: bool,
}

impl Default for PassiveLogTailer {
    fn default() -> Self {
        Self::new()
    }
}

impl PassiveLogTailer {
    pub fn new() -> Self {
        Self {
            offsets: HashMap::new(),
            initialized: false,
        }
    }

    pub fn poll_new_events(&mut self) -> Vec<NormalizedAgentEvent> {
        let Some(home) = user_home_dir() else {
            return Vec::new();
        };
        let mut files: Vec<(AgentKind, PathBuf)> = Vec::new();
        let cutoff = SystemTime::now()
            .checked_sub(Duration::from_secs(2 * 3600))
            .unwrap_or(SystemTime::UNIX_EPOCH);

        collect_recent_jsonl(&codex_home(&home).join("sessions"), 4, cutoff, AgentKind::Codex, &mut files);
        collect_recent_jsonl(
            &workbuddy_dir(&home).join("sessions"),
            3,
            cutoff,
            AgentKind::Workbuddy,
            &mut files,
        );

        let agy_brain = home.join(".gemini").join("antigravity-cli").join("brain");
        if let Ok(entries) = fs::read_dir(agy_brain) {
            for entry in entries.flatten() {
                let transcript = entry
                    .path()
                    .join(".system_generated")
                    .join("logs")
                    .join("transcript.jsonl");
                if is_recent_file(&transcript, cutoff) {
                    files.push((AgentKind::Agy, transcript));
                }
            }
        }

        if !self.initialized {
            for (_, path) in files {
                if let Ok(meta) = fs::metadata(&path) {
                    self.offsets.insert(path, meta.len());
                }
            }
            self.initialized = true;
            return Vec::new();
        }

        let mut events = Vec::new();
        for (agent, path) in files {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let len = meta.len();
            let offset = self.offsets.get(&path).copied().unwrap_or(0);
            let start = if len < offset { 0 } else { offset };
            if len <= start {
                continue;
            }
            let to_read = (len - start).min(256 * 1024) as usize;
            let Ok(mut f) = File::open(&path) else {
                continue;
            };
            if f.seek(SeekFrom::Start(start)).is_err() {
                continue;
            }
            let mut buf = vec![0u8; to_read];
            if f.read_exact(&mut buf).is_err() {
                continue;
            }
            // Advance only to the last complete newline so partial lines are retried safely.
            let Some(last_nl) = buf.iter().rposition(|&b| b == b'\n') else {
                continue;
            };
            let slice = &buf[..=last_nl];
            self.offsets.insert(path.clone(), start + (last_nl as u64) + 1);

            let text = String::from_utf8_lossy(slice);
            let fallback_sid = path
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.parent())
                .and_then(|p| p.file_name())
                .or_else(|| path.file_stem())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "session".to_string());

            for line in text.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                    if let Some(ev) = parse_transcript_line(agent, &fallback_sid, &val) {
                        events.push(ev);
                    }
                }
            }
        }
        events
    }
}

fn is_recent_file(path: &Path, cutoff: SystemTime) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|mt| mt >= cutoff)
        .unwrap_or(false)
}

fn collect_recent_jsonl(
    dir: &Path,
    depth: usize,
    cutoff: SystemTime,
    agent: AgentKind,
    out: &mut Vec<(AgentKind, PathBuf)>,
) {
    if depth == 0 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_recent_jsonl(&p, depth - 1, cutoff, agent, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("jsonl") && is_recent_file(&p, cutoff)
        {
            out.push((agent, p));
        }
    }
}

fn parse_transcript_line(
    agent: AgentKind,
    fallback_sid: &str,
    val: &Value,
) -> Option<NormalizedAgentEvent> {
    let ts = now_ms();
    let sid = val
        .get("session_id")
        .or_else(|| val.get("conversation_id"))
        .or_else(|| val.get("conversationId"))
        .and_then(|v| v.as_str())
        .unwrap_or(fallback_sid)
        .to_string();

    let kind = val
        .get("type")
        .or_else(|| val.get("event"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    // Generic Codex / transcript shapes
    if let Some(tool_name) = val
        .get("tool_name")
        .or_else(|| val.get("name"))
        .or_else(|| val.get("toolCall").and_then(|tc| tc.get("name")))
        .and_then(|v| v.as_str())
    {
        if kind.contains("call") || kind.contains("tool") || val.get("arguments").is_some() {
            return Some(NormalizedAgentEvent {
                session_id: sid,
                agent,
                title: None,
                cwd: val.get("cwd").and_then(|v| v.as_str()).map(str::to_string),
                phase: classify_tool_phase(tool_name),
                thought: None,
                tool_id: None,
                tool_name: Some(tool_name.to_string()),
                tool_summary: val
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .map(|s| truncate_text(s, 72)),
                tool_status: Some("running".to_string()),
                timestamp_ms: ts,
            });
        }
    }

    if let Some(thought) = val
        .get("thought")
        .or_else(|| val.get("reasoning"))
        .and_then(|v| v.as_str())
    {
        return Some(NormalizedAgentEvent {
            session_id: sid,
            agent,
            title: None,
            cwd: None,
            phase: AgentPhase::Thinking,
            thought: Some(truncate_text(thought, 96)),
            tool_id: None,
            tool_name: None,
            tool_summary: None,
            tool_status: None,
            timestamp_ms: ts,
        });
    }

    if kind == "turn_complete" || kind == "task_complete" || kind == "stop" {
        return Some(NormalizedAgentEvent {
            session_id: sid,
            agent,
            title: None,
            cwd: None,
            phase: AgentPhase::Completed,
            thought: None,
            tool_id: None,
            tool_name: None,
            tool_summary: None,
            tool_status: Some("done".to_string()),
            timestamp_ms: ts,
        });
    }

    None
}
