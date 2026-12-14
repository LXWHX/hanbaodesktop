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
    pub pending_wait_ms: Option<u64>,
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

        for brain_name in ["antigravity-cli", "antigravity"] {
            let agy_brain = home.join(".gemini").join(brain_name).join("brain");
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
        }

        if !self.initialized {
            let active_cutoff = SystemTime::now()
                .checked_sub(Duration::from_secs(60))
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let mut initial_events = Vec::new();
            for (agent, path) in files {
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                let len = meta.len();
                self.offsets.insert(path.clone(), len);
                let is_very_recent = meta
                    .modified()
                    .map(|mt| mt >= active_cutoff)
                    .unwrap_or(false);
                if !is_very_recent || len == 0 {
                    continue;
                }
                let start = len.saturating_sub(32 * 1024);
                let to_read = (len - start) as usize;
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
                let slice = if start > 0 {
                    match buf.iter().position(|&b| b == b'\n') {
                        Some(pos) if pos + 1 < buf.len() => &buf[pos + 1..],
                        _ => continue,
                    }
                } else {
                    &buf[..]
                };
                let text = String::from_utf8_lossy(slice);
                let fallback_sid = path
                    .parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.parent())
                    .and_then(|p| p.file_name())
                    .or_else(|| path.file_stem())
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "session".to_string());
                let mut latest_ev: Option<NormalizedAgentEvent> = None;
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                        if let Some(ev) = parse_transcript_line(agent, &fallback_sid, &val) {
                            latest_ev = Some(ev);
                        }
                    }
                }
                if let Some(ev) = latest_ev {
                    if matches!(
                        ev.phase,
                        AgentPhase::Thinking
                            | AgentPhase::Searching
                            | AgentPhase::ToolRunning
                            | AgentPhase::WaitingApproval
                    ) {
                        initial_events.push(ev);
                    }
                }
            }
            self.initialized = true;
            return initial_events;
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
            let to_read = (len - start).min(1024 * 1024) as usize;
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

fn unquote_agy_arg(val: &Value) -> Option<String> {
    let raw = val.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2 {
        if let Ok(parsed) = serde_json::from_str::<String>(raw) {
            let trimmed = parsed.trim().to_string();
            return if trimmed.is_empty() { None } else { Some(trimmed) };
        }
        let inner = raw.trim_matches('"').trim();
        return if inner.is_empty() {
            None
        } else {
            Some(inner.to_string())
        };
    }
    Some(raw.to_string())
}

fn extract_agy_tool_summary(args: &Value) -> Option<String> {
    for key in [
        "CommandLine",
        "command",
        "Path",
        "TargetFile",
        "file_path",
        "path",
        "query",
        "pattern",
        "toolSummary",
        "Description",
    ] {
        if let Some(s) = args.get(key).and_then(unquote_agy_arg) {
            return Some(truncate_text(&s, 80));
        }
    }
    if let Some(q_text) = args
        .get("questions")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|q| q.get("question"))
        .and_then(unquote_agy_arg)
    {
        return Some(truncate_text(&q_text, 80));
    }
    None
}

fn is_agy_bypass_sandbox(args: &Value) -> bool {
    match args.get("BypassSandbox") {
        Some(Value::Bool(b)) => *b,
        Some(_) => unquote_agy_arg(&args["BypassSandbox"])
            .is_some_and(|s| s.eq_ignore_ascii_case("true")),
        None => false,
    }
}

fn is_agy_choice_tool(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "ask_question" | "askuserquestion" | "ask_user_question" | "request_user_input"
    )
}

fn parse_agy_transcript_line(
    sid: String,
    kind: &str,
    val: &Value,
    ts: u64,
) -> Option<NormalizedAgentEvent> {
    if kind == "PLANNER_RESPONSE" {
        if let Some(tool_calls) = val.get("tool_calls").and_then(|v| v.as_array()) {
            if let Some(tc) = tool_calls
                .iter()
                .rev()
                .find(|tc| {
                    tc.get("name")
                        .and_then(|v| v.as_str())
                        .map(is_agy_choice_tool)
                        .unwrap_or(false)
                })
                .or_else(|| {
                    tool_calls.iter().rev().find(|tc| {
                        tc.get("name").and_then(|v| v.as_str()) != Some("update_steps")
                    })
                })
                .or_else(|| tool_calls.last())
            {
                if let Some(tool_name) = tc.get("name").and_then(|v| v.as_str()) {
                    let args = tc.get("args").unwrap_or(&Value::Null);
                    let summary = extract_agy_tool_summary(args);
                    let thought = val
                        .get("thinking")
                        .and_then(|v| v.as_str())
                        .map(|s| truncate_text(s, 96))
                        .filter(|s| !s.is_empty());

                    if is_agy_choice_tool(tool_name) {
                        return Some(NormalizedAgentEvent {
                            session_id: sid,
                            agent: AgentKind::Agy,
                            title: None,
                            cwd: None,
                            phase: AgentPhase::WaitingApproval,
                            thought,
                            tool_id: None,
                            tool_name: Some(tool_name.to_string()),
                            tool_summary: summary,
                            tool_status: Some("waiting".to_string()),
                            pending_wait_ms: None,
                            timestamp_ms: ts,
                        });
                    }

                    // Only commands requesting BypassSandbox can actually pause on an agy
                    // elevation/approval prompt; sandboxed run_command and normal read/edit
                    // tools auto-execute in the background and should never pop "待确认".
                    let wait_ms = if tool_name.eq_ignore_ascii_case("run_command")
                        && is_agy_bypass_sandbox(args)
                    {
                        Some(3_500)
                    } else {
                        None
                    };
                    return Some(NormalizedAgentEvent {
                        session_id: sid,
                        agent: AgentKind::Agy,
                        title: None,
                        cwd: None,
                        phase: classify_tool_phase(tool_name),
                        thought,
                        tool_id: None,
                        tool_name: Some(tool_name.to_string()),
                        tool_summary: summary,
                        tool_status: Some("running".to_string()),
                        pending_wait_ms: wait_ms,
                        timestamp_ms: ts,
                    });
                }
            }
        }
        if let Some(thought) = val
            .get("thinking")
            .and_then(|v| v.as_str())
            .map(|s| truncate_text(s, 96))
            .filter(|s| !s.is_empty())
        {
            return Some(NormalizedAgentEvent {
                session_id: sid,
                agent: AgentKind::Agy,
                title: None,
                cwd: None,
                phase: AgentPhase::Thinking,
                thought: Some(thought),
                tool_id: None,
                tool_name: None,
                tool_summary: None,
                tool_status: None,
                pending_wait_ms: None,
                timestamp_ms: ts,
            });
        }
        return None;
    }

    if kind == "GENERIC" {
        let status = val.get("status").and_then(|v| v.as_str()).unwrap_or("");
        if status.eq_ignore_ascii_case("DONE") || status.eq_ignore_ascii_case("RUNNING") {
            return Some(NormalizedAgentEvent {
                session_id: sid,
                agent: AgentKind::Agy,
                title: None,
                cwd: None,
                phase: AgentPhase::Thinking,
                thought: None,
                tool_id: None,
                tool_name: None,
                tool_summary: None,
                tool_status: Some("done".to_string()),
                pending_wait_ms: None,
                timestamp_ms: ts,
            });
        }
        return None;
    }

    if kind == "ERROR_MESSAGE" {
        let err_msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .map(|s| truncate_text(s, 96))
            .filter(|s| !s.is_empty());
        return Some(NormalizedAgentEvent {
            session_id: sid,
            agent: AgentKind::Agy,
            title: None,
            cwd: None,
            phase: AgentPhase::Error,
            thought: err_msg,
            tool_id: None,
            tool_name: None,
            tool_summary: None,
            tool_status: Some("error".to_string()),
            pending_wait_ms: None,
            timestamp_ms: ts,
        });
    }

    None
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

    if agent == AgentKind::Agy {
        if let Some(ev) = parse_agy_transcript_line(sid.clone(), kind, val, ts) {
            return Some(ev);
        }
    }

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
                pending_wait_ms: None,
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
            pending_wait_ms: None,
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
            pending_wait_ms: None,
            timestamp_ms: ts,
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_agy_planner_response_run_command_and_read_file_with_wait_deadlines() {
        let sandboxed_cmd = json!({
            "step_index": 6,
            "type": "PLANNER_RESPONSE",
            "thinking": "Running pytest",
            "tool_calls": [{
                "name": "run_command",
                "args": {
                    "CommandLine": "\"python -m pytest tests/ > var_pytest_out.txt\"",
                    "WaitMsBeforeAsync": "\"10000\""
                }
            }]
        });
        let ev_cmd = parse_transcript_line(AgentKind::Agy, "agy-sid-1", &sandboxed_cmd).unwrap();
        assert_eq!(ev_cmd.phase, AgentPhase::ToolRunning);
        assert_eq!(ev_cmd.tool_name.as_deref(), Some("run_command"));
        assert_eq!(
            ev_cmd.tool_summary.as_deref(),
            Some("python -m pytest tests/ > var_pytest_out.txt")
        );
        assert_eq!(ev_cmd.pending_wait_ms, None);

        let unsandboxed_cmd = json!({
            "step_index": 7,
            "type": "PLANNER_RESPONSE",
            "tool_calls": [{
                "name": "run_command",
                "args": {
                    "BypassSandbox": true,
                    "CommandLine": "\"npm run tauri build\"",
                    "WaitMsBeforeAsync": "10000"
                }
            }]
        });
        let ev_bypass = parse_transcript_line(AgentKind::Agy, "agy-sid-1", &unsandboxed_cmd).unwrap();
        assert_eq!(ev_bypass.phase, AgentPhase::ToolRunning);
        assert_eq!(ev_bypass.pending_wait_ms, Some(3_500));

        let read_line = json!({
            "step_index": 8,
            "type": "PLANNER_RESPONSE",
            "tool_calls": [{
                "name": "read_file",
                "args": {
                    "Path": "\"E:\\\\outside\\\\secret.txt\""
                }
            }]
        });
        let ev_read = parse_transcript_line(AgentKind::Agy, "agy-sid-1", &read_line).unwrap();
        assert_eq!(ev_read.phase, AgentPhase::Searching);
        assert_eq!(ev_read.tool_name.as_deref(), Some("read_file"));
        assert_eq!(ev_read.pending_wait_ms, None);

        let ask_line = json!({
            "step_index": 9,
            "type": "PLANNER_RESPONSE",
            "tool_calls": [{
                "name": "ask_question",
                "args": {
                    "questions": [{ "question": "\"Pick a target?\"" }]
                }
            }]
        });
        let ev_ask = parse_transcript_line(AgentKind::Agy, "agy-sid-1", &ask_line).unwrap();
        assert_eq!(ev_ask.phase, AgentPhase::WaitingApproval);
        assert_eq!(ev_ask.pending_wait_ms, None);

        let done_line = json!({
            "step_index": 10,
            "type": "GENERIC",
            "status": "DONE"
        });
        let ev_done = parse_transcript_line(AgentKind::Agy, "agy-sid-1", &done_line).unwrap();
        assert_eq!(ev_done.phase, AgentPhase::Thinking);
        assert_eq!(ev_done.tool_status.as_deref(), Some("done"));
        assert_eq!(ev_done.pending_wait_ms, None);
    }
}
