pub mod hooks;
pub mod server;
pub mod watchers;

use crate::ai_quota::common::{atomic_write_bytes, now_ms};
use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use hanbao_core::{
    AgentApprovalDto, AgentIntegrationStatusDto, AgentKind, AgentPhase, AgentSessionDto,
    AgentToolEventDto, AiAgentHudPayload, ModuleCategory, ModuleManifest,
};
use hooks::{
    detect_integrations, install_detected_hooks, install_hook, port_file_path, uninstall_hook,
};
use serde_json::{json, Value};
use server::{bind_loopback, run_http_server, ApprovalDecision, HudBridgeHandler};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use watchers::{classify_tool_phase, truncate_text, NormalizedAgentEvent, PassiveLogTailer};

const DEFAULT_HUD_PORT: u16 = 19385;
// Hook-driven agents (e.g. Claude Code) emit no events while the model is
// generating or a long tool runs, so keep the session "active" for a long while;
// Stop events and dead-process detection clear it sooner in the normal case.
const SESSION_IDLE_MS: u64 = 5 * 60 * 1000;
const SESSION_PRUNE_MS: u64 = 20 * 60 * 1000;
const MAX_SESSIONS: usize = 16;
const MAX_TOOLS_PER_SESSION: usize = 8;

// Pet mood stabilization: keep CLI-driven moods in full-body form (never
// morphing into small replica discs like `thinking`/`writing`) and enforce
// dwell/hysteresis delays so rapid tool bursts never make Hanbao flicker.
const AGENT_MOOD_ENTER_DELAY_MS: u64 = 1_500;
const AGENT_MOOD_SWITCH_HOLD_MS: u64 = 5_000;
const AGENT_MOOD_SWITCH_CONFIRM_MS: u64 = 3_000;
const AGENT_MOOD_LEAVE_WAITING_DELAY_MS: u64 = 1_000;
const AGENT_MOOD_EXIT_IDLE_DELAY_MS: u64 = 6_000;
const AGENT_MOOD_EXIT_TERMINAL_DELAY_MS: u64 = 2_500;
const AGENT_TRANSIENT_NOTIFY_CD_SECS: u64 = 15;
const AGENT_TRANSIENT_TERMINAL_CD_SECS: u64 = 12;

#[derive(Debug, Clone, Copy, Default)]
struct SessionWindowHandle {
    hwnd: u64,
    window_pid: u32,
    cli_pid: u32,
}

#[derive(Debug, Default)]
struct InnerState {
    base_dir: PathBuf,
    server_port: u16,
    server_running: bool,
    sessions: HashMap<String, AgentSessionDto>,
    session_windows: HashMap<String, SessionWindowHandle>,
    pending_tool_deadlines: HashMap<String, (u64, String, String)>,
    pending_approvals: Vec<AgentApprovalDto>,
    integrations: Vec<AgentIntegrationStatusDto>,
    total_tools_today: u32,
    total_approvals_today: u32,
    auto_open_bubble: bool,
    seq_counter: u64,
    committed_pet_mood: Option<&'static str>,
    committed_mood_since_ms: u64,
    pending_pet_mood: Option<Option<&'static str>>,
    pending_mood_since_ms: u64,
}

impl InnerState {
    fn build_payload(&self) -> AiAgentHudPayload {
        let mut sessions: Vec<AgentSessionDto> = self.sessions.values().cloned().collect();
        sessions.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        AiAgentHudPayload {
            server_port: self.server_port,
            server_running: self.server_running,
            sessions,
            pending_approvals: self.pending_approvals.clone(),
            integrations: self.integrations.clone(),
            total_tools_today: self.total_tools_today,
            total_approvals_today: self.total_approvals_today,
            auto_open_bubble: self.auto_open_bubble,
            updated_at_ms: now_ms(),
        }
    }

    fn resolve_pet_mood(&self) -> Option<&'static str> {
        if !self.pending_approvals.is_empty() {
            return Some("curious");
        }
        let mut best_rank = 0u8;
        let mut best_mood: Option<&'static str> = None;
        for sess in self.sessions.values() {
            // Keep all CLI active moods in full-body form (`curious`, `working`,
            // `searching`) so Hanbao never morphs between full burger and small
            // replica discs (`thinking`/`writing`) during rapid tool switches.
            let (rank, mood) = match sess.phase {
                AgentPhase::WaitingApproval => (5, Some("curious")),
                AgentPhase::ToolRunning | AgentPhase::Thinking => (4, Some("working")),
                AgentPhase::Searching => (3, Some("searching")),
                AgentPhase::Idle | AgentPhase::Completed | AgentPhase::Error => (0, None),
            };
            if rank > best_rank {
                best_rank = rank;
                best_mood = mood;
            }
        }
        best_mood
    }

    fn has_recent_terminal_session(&self, now: u64) -> bool {
        self.sessions.values().any(|s| {
            matches!(s.phase, AgentPhase::Completed | AgentPhase::Error)
                && now.saturating_sub(s.updated_at_ms) <= 15_000
        })
    }

    fn resolve_stabilized_pet_mood(&mut self, now: u64) -> Option<&'static str> {
        let raw = self.resolve_pet_mood();
        if raw == self.committed_pet_mood {
            self.pending_pet_mood = None;
            self.pending_mood_since_ms = 0;
            return self.committed_pet_mood;
        }

        // Approval/choice prompts surface immediately so the user doesn't miss them.
        if raw == Some("curious") {
            self.committed_pet_mood = raw;
            self.committed_mood_since_ms = now;
            self.pending_pet_mood = None;
            self.pending_mood_since_ms = 0;
            return self.committed_pet_mood;
        }

        if self.pending_pet_mood != Some(raw) {
            self.pending_pet_mood = Some(raw);
            self.pending_mood_since_ms = now;
        }

        let pending_elapsed = now.saturating_sub(self.pending_mood_since_ms);
        let committed_elapsed = now.saturating_sub(self.committed_mood_since_ms);

        let should_commit = match (self.committed_pet_mood, raw) {
            (None, Some(_)) => pending_elapsed >= AGENT_MOOD_ENTER_DELAY_MS,
            (Some("curious"), Some(_)) => pending_elapsed >= AGENT_MOOD_LEAVE_WAITING_DELAY_MS,
            (Some(_), Some(_)) => {
                committed_elapsed >= AGENT_MOOD_SWITCH_HOLD_MS
                    && pending_elapsed >= AGENT_MOOD_SWITCH_CONFIRM_MS
            }
            (Some(_), None) => {
                let exit_delay = if self.has_recent_terminal_session(now) {
                    AGENT_MOOD_EXIT_TERMINAL_DELAY_MS
                } else {
                    AGENT_MOOD_EXIT_IDLE_DELAY_MS
                };
                pending_elapsed >= exit_delay
            }
            (None, None) => false,
        };

        if should_commit {
            self.committed_pet_mood = raw;
            self.committed_mood_since_ms = now;
            self.pending_pet_mood = None;
            self.pending_mood_since_ms = 0;
        }

        self.committed_pet_mood
    }

    fn record_session_window(
        &mut self,
        session_id: String,
        resolved_win: Option<(u64, u32)>,
        cli_pid: Option<u32>,
    ) {
        let entry = self.session_windows.entry(session_id).or_default();
        let has_live_hwnd = entry.hwnd != 0 && hanbao_platform::is_window_alive(entry.hwnd);
        if !has_live_hwnd {
            if let Some((hwnd, win_pid)) = resolved_win {
                entry.hwnd = hwnd;
                entry.window_pid = win_pid;
            }
        }
        let has_live_cli = entry.cli_pid != 0 && hanbao_platform::is_process_alive(entry.cli_pid);
        if !has_live_cli {
            if let Some(pid) = cli_pid.filter(|&p| p > 0) {
                entry.cli_pid = pid;
            }
        }
    }

    fn supersede_discovered_placeholders(
        &mut self,
        agent: AgentKind,
        resolved_win: Option<(u64, u32)>,
        cli_pid: Option<u32>,
    ) -> bool {
        let target_hwnd = resolved_win.map(|(h, _)| h).unwrap_or(0);
        let target_pid = cli_pid.unwrap_or(0);
        let mut to_remove: Vec<String> = Vec::new();

        for (sid, sess) in &self.sessions {
            if !sid.starts_with("proc:") || sess.agent != agent {
                continue;
            }
            let win = self.session_windows.get(sid).copied().unwrap_or_default();
            let pid_match = target_pid != 0 && win.cli_pid == target_pid;
            let hwnd_match = target_hwnd != 0 && win.hwnd == target_hwnd;
            let generic_match = target_pid == 0 && target_hwnd == 0;
            // Also collapse a title-only placeholder when the real hook carries a live cli_pid/hwnd
            let title_only_placeholder = win.cli_pid == 0 && win.hwnd != 0;
            if pid_match || hwnd_match || generic_match || (target_pid != 0 && title_only_placeholder)
            {
                to_remove.push(sid.clone());
            }
        }

        let removed = !to_remove.is_empty();
        for sid in to_remove {
            self.sessions.remove(&sid);
            self.session_windows.remove(&sid);
            self.pending_tool_deadlines.remove(&sid);
        }
        removed
    }

    fn reconcile_discovered_clis(
        &mut self,
        discovered: Vec<hanbao_platform::DiscoveredCliAgent>,
        now: u64,
    ) -> bool {
        let mut changed = false;
        for disc in discovered {
            let agent = parse_agent_kind(Some(disc.agent));
            if agent == AgentKind::Custom {
                continue;
            }
            let already_tracked = self.sessions.iter().any(|(sid, sess)| {
                if sess.agent != agent {
                    return false;
                }
                let win = self.session_windows.get(sid).copied().unwrap_or_default();
                if disc.pid != 0 && win.cli_pid == disc.pid {
                    return true;
                }
                if disc.hwnd != 0 && win.hwnd == disc.hwnd {
                    return true;
                }
                // A hook-driven session of the same agent with no window/pid yet
                // or a title-only discovery when a real hook session already exists
                !sid.starts_with("proc:") && disc.pid == 0
            });

            let proc_sid = format!(
                "proc:{}:{}",
                agent.as_str(),
                if disc.pid != 0 {
                    disc.pid as u64
                } else {
                    disc.hwnd
                }
            );
            if let Some(existing) = self.sessions.get_mut(&proc_sid) {
                existing.updated_at_ms = now;
                if !disc.title.trim().is_empty() && existing.title != disc.title {
                    existing.title = disc.title.clone();
                    changed = true;
                }
                if disc.hwnd != 0 {
                    if let Some(w) = self.session_windows.get_mut(&proc_sid) {
                        if w.hwnd == 0 {
                            w.hwnd = disc.hwnd;
                        }
                    }
                }
                continue;
            }
            if already_tracked {
                continue;
            }

            let title = if disc.title.trim().is_empty() {
                agent.display_name().to_string()
            } else {
                disc.title
            };
            self.sessions.insert(
                proc_sid.clone(),
                AgentSessionDto {
                    session_id: proc_sid.clone(),
                    agent,
                    title,
                    cwd: String::new(),
                    phase: AgentPhase::Idle,
                    current_thought: None,
                    active_tool: None,
                    active_tool_summary: None,
                    recent_tools: Vec::new(),
                    alert_acked_ms: None,
                    updated_at_ms: now,
                },
            );
            self.session_windows.insert(
                proc_sid,
                SessionWindowHandle {
                    hwnd: disc.hwnd,
                    window_pid: 0,
                    cli_pid: disc.pid,
                },
            );
            changed = true;
        }
        changed
    }

    fn apply_normalized_event(&mut self, ev: NormalizedAgentEvent) -> Option<&'static str> {
        let now = ev.timestamp_ms;
        let mut transient_mood: Option<&'static str> = None;
        let key = ev.session_id.clone();

        let fallback_title = ev
            .cwd
            .as_deref()
            .and_then(|p| std::path::Path::new(p).file_name())
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ev.agent.display_name().to_string());

        let tool_id = ev.tool_id.clone().unwrap_or_else(|| {
            self.seq_counter = self.seq_counter.saturating_add(1);
            format!("tool-{}", self.seq_counter)
        });

        let prev_phase_opt = self.sessions.get(&key).map(|s| s.phase);
        let sess = self.sessions.entry(key.clone()).or_insert_with(|| AgentSessionDto {
            session_id: key.clone(),
            agent: ev.agent,
            title: ev.title.clone().unwrap_or(fallback_title),
            cwd: ev.cwd.clone().unwrap_or_default(),
            phase: ev.phase,
            current_thought: None,
            active_tool: None,
            active_tool_summary: None,
            recent_tools: Vec::new(),
            alert_acked_ms: None,
            updated_at_ms: now,
        });

        if let Some(t) = ev.title.filter(|s| !s.trim().is_empty()) {
            sess.title = t;
        }
        if let Some(c) = ev.cwd.filter(|s| !s.trim().is_empty()) {
            sess.cwd = c;
        }
        let prev_phase = sess.phase;
        let is_statusline = ev.tool_status.as_deref() == Some("statusline");
        let preserve_completed = ev.phase == AgentPhase::Idle
            && sess.phase == AgentPhase::Completed
            && now.saturating_sub(sess.updated_at_ms) < 10_000;
        let preserve_user_choice = is_statusline
            && matches!(ev.phase, AgentPhase::Thinking | AgentPhase::ToolRunning)
            && sess.phase == AgentPhase::WaitingApproval
            && sess.active_tool.as_deref().map(is_user_choice_tool).unwrap_or(false);
        if !preserve_completed && !preserve_user_choice {
            sess.phase = ev.phase;
        }
        sess.updated_at_ms = now;

        if let Some(thought) = ev.thought {
            sess.current_thought = Some(thought);
        }

        match ev.phase {
            AgentPhase::ToolRunning | AgentPhase::Searching => {
                if is_statusline && !preserve_user_choice && prev_phase == AgentPhase::WaitingApproval {
                    sess.active_tool = None;
                    sess.active_tool_summary = None;
                }
                if let Some(ref tool_name) = ev.tool_name {
                    let summary_text = ev.tool_summary.clone().unwrap_or_default();
                    if let Some(wait_ms) = ev.pending_wait_ms {
                        self.pending_tool_deadlines.insert(
                            key.clone(),
                            (now.saturating_add(wait_ms), tool_name.clone(), summary_text.clone()),
                        );
                    } else {
                        self.pending_tool_deadlines.remove(&key);
                    }
                    sess.active_tool = Some(tool_name.clone());
                    sess.active_tool_summary = ev.tool_summary.clone();
                    self.total_tools_today = self.total_tools_today.saturating_add(1);
                    sess.recent_tools.insert(
                        0,
                        AgentToolEventDto {
                            id: tool_id,
                            tool_name: tool_name.clone(),
                            summary: summary_text,
                            status: ev.tool_status.unwrap_or_else(|| "running".to_string()),
                            started_at_ms: now,
                            finished_at_ms: None,
                        },
                    );
                    if sess.recent_tools.len() > MAX_TOOLS_PER_SESSION {
                        sess.recent_tools.truncate(MAX_TOOLS_PER_SESSION);
                    }
                }
            }
            AgentPhase::Completed => {
                self.pending_tool_deadlines.remove(&key);
                sess.active_tool = None;
                sess.active_tool_summary = None;
                if let Some(last) = sess.recent_tools.first_mut() {
                    if last.finished_at_ms.is_none() {
                        last.status = "done".to_string();
                        last.finished_at_ms = Some(now);
                    }
                }
                if prev_phase_opt != Some(AgentPhase::Completed) {
                    transient_mood = Some("celebrate");
                }
            }
            AgentPhase::Error => {
                self.pending_tool_deadlines.remove(&key);
                sess.active_tool = None;
                sess.active_tool_summary = None;
                if let Some(last) = sess.recent_tools.first_mut() {
                    if last.finished_at_ms.is_none() {
                        last.status = "error".to_string();
                        last.finished_at_ms = Some(now);
                    }
                }
                if prev_phase_opt != Some(AgentPhase::Error) {
                    transient_mood = Some("confused");
                }
            }
            AgentPhase::Thinking => {
                if is_statusline && !preserve_user_choice && prev_phase == AgentPhase::WaitingApproval {
                    sess.active_tool = None;
                    sess.active_tool_summary = None;
                }
                if ev.tool_status.as_deref() == Some("done") {
                    self.pending_tool_deadlines.remove(&key);
                    sess.active_tool = None;
                    sess.active_tool_summary = None;
                    if let Some(last) = sess.recent_tools.first_mut() {
                        if last.finished_at_ms.is_none() {
                            last.status = "done".to_string();
                            last.finished_at_ms = Some(now);
                        }
                    }
                }
            }
            AgentPhase::Idle => {
                self.pending_tool_deadlines.remove(&key);
                if !preserve_completed {
                    sess.active_tool = None;
                    sess.active_tool_summary = None;
                }
            }
            AgentPhase::WaitingApproval => {
                self.pending_tool_deadlines.remove(&key);
                if let Some(ref tool_name) = ev.tool_name {
                    sess.active_tool = Some(tool_name.clone());
                    sess.active_tool_summary = ev.tool_summary.clone();
                } else if ev.tool_summary.is_some()
                    && !sess
                        .active_tool
                        .as_deref()
                        .map(is_user_choice_tool)
                        .unwrap_or(false)
                {
                    sess.active_tool_summary = ev.tool_summary.clone();
                }
                if prev_phase_opt != Some(AgentPhase::WaitingApproval) {
                    transient_mood = Some("notifying");
                }
            }
        }

        // Keep session count bounded, pruning inactive/oldest sessions first
        if self.sessions.len() > MAX_SESSIONS {
            let mut entries: Vec<(String, bool, u64)> = self
                .sessions
                .iter()
                .map(|(k, s)| {
                    let active = matches!(
                        s.phase,
                        AgentPhase::Thinking
                            | AgentPhase::Searching
                            | AgentPhase::ToolRunning
                            | AgentPhase::WaitingApproval
                    );
                    (k.clone(), active, s.updated_at_ms)
                })
                .collect();
            entries.sort_by_key(|(_, active, ts)| (*active, *ts));
            let drop_count = entries.len().saturating_sub(MAX_SESSIONS);
            for (k, _, _) in entries.into_iter().take(drop_count) {
                self.sessions.remove(&k);
                self.session_windows.remove(&k);
                self.pending_tool_deadlines.remove(&k);
            }
        }

        transient_mood
    }
}

fn default_base_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|ad| PathBuf::from(ad).join("hanbao"))
        .unwrap_or_else(|| std::env::temp_dir().join("hanbao"))
}

fn transient_mood_cooldown_secs(tr: &str) -> u64 {
    match tr {
        "notifying" => AGENT_TRANSIENT_NOTIFY_CD_SECS,
        "celebrate" | "confused" => AGENT_TRANSIENT_TERMINAL_CD_SECS,
        _ => 5,
    }
}

fn is_user_choice_tool(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "ask_question" | "askuserquestion" | "ask_user_question" | "request_user_input"
    )
}

fn parse_agent_kind(raw: Option<&str>) -> AgentKind {
    match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "claude" | "claude_code" | "claudecode" => AgentKind::ClaudeCode,
        "codex" => AgentKind::Codex,
        "agy" | "antigravity" => AgentKind::Agy,
        "opencode" | "open_code" => AgentKind::Opencode,
        "workbuddy" | "work_buddy" => AgentKind::Workbuddy,
        "codebuddy" | "code_buddy" => AgentKind::Codebuddy,
        "deepseek_harness" | "deepseek-harness" | "dsh" => AgentKind::DeepseekHarness,
        "cursor" => AgentKind::Cursor,
        "gemini_cli" | "gemini-cli" | "gemini" => AgentKind::GeminiCli,
        "qwen_code" | "qwen-code" | "qwen" => AgentKind::QwenCode,
        "trae" => AgentKind::Trae,
        _ => AgentKind::Custom,
    }
}

fn extract_cwd(body: &Value, raw: &Value) -> Option<String> {
    raw.get("cwd")
        .or_else(|| raw.get("workspace").filter(|v| v.is_string()))
        .or_else(|| {
            raw.get("workspace")
                .and_then(|v| v.as_object())
                .and_then(|obj| obj.get("current_dir").or_else(|| obj.get("project_dir")))
        })
        .or_else(|| {
            raw.get("workspacePaths")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
        })
        .or_else(|| body.get("cwd"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn resolve_session_id(
    agent: AgentKind,
    body: &Value,
    raw: &Value,
    cwd: Option<&str>,
) -> String {
    if let Some(explicit) = raw
        .get("session_id")
        .or_else(|| raw.get("conversation_id"))
        .or_else(|| raw.get("conversationId"))
        .or_else(|| raw.get("sessionId"))
        .or_else(|| raw.get("sessionID"))
        .or_else(|| body.get("session_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return explicit.to_string();
    }

    if let Some(wt) = body
        .get("wt_session")
        .or_else(|| body.get("term_session"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("{}:wt:{}", agent.as_str(), wt);
    }

    if let Some(c) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
        return format!("{}:cwd:{}", agent.as_str(), c);
    }

    agent.as_str().to_string()
}

fn extract_tool_summary(raw: &Value) -> String {
    let input = raw
        .get("tool_input")
        .or_else(|| raw.get("input"))
        .or_else(|| raw.get("toolCall").and_then(|tc| tc.get("args")))
        .unwrap_or(raw);
    if let Some(cmd) = input.get("command").or_else(|| input.get("CommandLine")).and_then(|v| v.as_str()) {
        return truncate_text(cmd, 80);
    }
    if let Some(path) = input
        .get("file_path")
        .or_else(|| input.get("path"))
        .or_else(|| input.get("TargetFile"))
        .or_else(|| input.get("Path"))
        .and_then(|v| v.as_str())
    {
        return truncate_text(path, 80);
    }
    if let Some(q) = input.get("query").or_else(|| input.get("pattern")).and_then(|v| v.as_str()) {
        return truncate_text(q, 80);
    }
    if let Some(q_text) = input
        .get("questions")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|q| q.get("question"))
        .and_then(|v| v.as_str())
    {
        return truncate_text(q_text, 80);
    }
    if let Some(s) = raw.get("summary").and_then(|v| v.as_str()) {
        return truncate_text(s, 80);
    }
    String::new()
}

fn normalize_incoming_event(body: &Value) -> Option<NormalizedAgentEvent> {
    let agent = parse_agent_kind(body.get("agent").and_then(|v| v.as_str()));
    let event_name = body
        .get("event_name")
        .or_else(|| body.get("event"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let raw = body.get("raw").unwrap_or(body);

    let cwd = extract_cwd(body, raw);
    let session_id = resolve_session_id(agent, body, raw, cwd.as_deref());

    let title = raw
        .get("title")
        .or_else(|| body.get("title"))
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let tool_name = raw
        .get("tool_name")
        .or_else(|| raw.get("tool"))
        .or_else(|| raw.get("toolCall").and_then(|tc| tc.get("name")))
        .or_else(|| body.get("tool_name"))
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let summary = {
        let s = extract_tool_summary(raw);
        if s.is_empty() {
            body.get("summary")
                .and_then(|v| v.as_str())
                .map(|x| truncate_text(x, 80))
        } else {
            Some(s)
        }
    };

    let thought = raw
        .get("prompt")
        .or_else(|| raw.get("thought"))
        .or_else(|| raw.get("lastUserInput"))
        .or_else(|| body.get("thought"))
        .and_then(|v| v.as_str())
        .map(|s| truncate_text(s, 96));

    let lower_ev = event_name.to_ascii_lowercase();
    let tool_name = if tool_name.is_none() && lower_ev == "beforeshellexecution" {
        Some("shell".to_string())
    } else {
        tool_name
    };
    let mut statusline_fallback_summary: Option<String> = None;
    let (phase, tool_status) = if let Some(explicit_phase) = body.get("phase").and_then(|v| v.as_str()) {
        let p = match explicit_phase {
            "thinking" => AgentPhase::Thinking,
            "searching" => AgentPhase::Searching,
            "tool_running" => AgentPhase::ToolRunning,
            "waiting_approval" => AgentPhase::WaitingApproval,
            "completed" => AgentPhase::Completed,
            "error" => AgentPhase::Error,
            _ => AgentPhase::Idle,
        };
        (p, None)
    } else if lower_ev == "statusline" || lower_ev == "status_line" {
        let confirm_pending = raw
            .get("tool_confirmation_pending")
            .or_else(|| raw.get("toolConfirmationPending"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let agent_state = raw
            .get("agent_state")
            .or_else(|| raw.get("agentState"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if confirm_pending {
            statusline_fallback_summary = Some("等待确认工具执行".to_string());
            (AgentPhase::WaitingApproval, Some("statusline".to_string()))
        } else {
            match agent_state.as_str() {
                "reviewing" => {
                    statusline_fallback_summary = Some("等待审阅计划/产物".to_string());
                    (AgentPhase::WaitingApproval, Some("statusline".to_string()))
                }
                "authenticating" => {
                    statusline_fallback_summary = Some("等待登录认证".to_string());
                    (AgentPhase::WaitingApproval, Some("statusline".to_string()))
                }
                "error" => (AgentPhase::Error, Some("error".to_string())),
                "tool_use" => (AgentPhase::ToolRunning, Some("statusline".to_string())),
                "working" | "initializing" => (AgentPhase::Thinking, Some("statusline".to_string())),
                "idle" => (AgentPhase::Idle, Some("statusline".to_string())),
                _ => return None,
            }
        }
    } else if lower_ev.contains("pretooluse")
        || lower_ev == "pre_tool_use"
        || lower_ev == "beforetool"
        || lower_ev == "beforeshellexecution"
    {
        if tool_name.as_deref().map(is_user_choice_tool).unwrap_or(false) {
            (AgentPhase::WaitingApproval, Some("waiting".to_string()))
        } else {
            let p = tool_name
                .as_deref()
                .map(classify_tool_phase)
                .unwrap_or(AgentPhase::ToolRunning);
            (p, Some("running".to_string()))
        }
    } else if lower_ev.contains("notification") {
        let notif_hint = [
            raw.get("notification_type").and_then(|v| v.as_str()),
            raw.get("type").and_then(|v| v.as_str()),
            raw.get("message").and_then(|v| v.as_str()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
        if notif_hint.contains("permission")
            || notif_hint.contains("elicitation")
            || notif_hint.contains("idle_prompt")
            || notif_hint.contains("question")
            || notif_hint.contains("choice")
        {
            (AgentPhase::WaitingApproval, Some("waiting".to_string()))
        } else {
            (AgentPhase::Thinking, None)
        }
    } else if lower_ev.contains("posttoolusefailure") || lower_ev == "post_tool_use_failure" {
        (AgentPhase::Error, Some("error".to_string()))
    } else if lower_ev.contains("posttooluse")
        || lower_ev == "post_tool_use"
        || lower_ev == "aftertool"
        || lower_ev == "postinvocation"
    {
        let tool_resp_error = lower_ev == "aftertool"
            && raw
                .get("tool_response")
                .and_then(|r| r.get("error"))
                .map(|v| match v {
                    Value::Null => false,
                    Value::String(s) => !s.trim().is_empty(),
                    _ => true,
                })
                .unwrap_or(false);
        if tool_resp_error {
            (AgentPhase::Error, Some("error".to_string()))
        } else {
            (AgentPhase::Thinking, Some("done".to_string()))
        }
    } else if lower_ev == "sessionstatus" || lower_ev == "session.status" {
        let status = raw
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        match status.as_str() {
            "idle" => (AgentPhase::Idle, None),
            "error" | "failed" => (AgentPhase::Error, Some("error".to_string())),
            _ => (AgentPhase::Thinking, None),
        }
    } else if lower_ev.contains("stop")
        || lower_ev.contains("complete")
        || lower_ev == "session.idle"
        || lower_ev == "sessionend"
        || lower_ev == "sessionstop"
        || lower_ev == "afteragent"
    {
        let is_stop_error = raw
            .get("terminationReason")
            .and_then(|v| v.as_str())
            .map(|r| r.eq_ignore_ascii_case("ERROR"))
            .unwrap_or(false)
            || raw
                .get("error")
                .and_then(|v| v.as_str())
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
        if is_stop_error {
            (AgentPhase::Error, Some("error".to_string()))
        } else {
            (AgentPhase::Completed, Some("done".to_string()))
        }
    } else if lower_ev.contains("error") || lower_ev.contains("fail") {
        (AgentPhase::Error, Some("error".to_string()))
    } else if lower_ev.contains("userpromptsubmit")
        || lower_ev.contains("preinvocation")
        || lower_ev.contains("sessionstart")
        || lower_ev == "beforeagent"
    {
        (AgentPhase::Thinking, None)
    } else if tool_name.is_some() {
        let p = tool_name
            .as_deref()
            .map(classify_tool_phase)
            .unwrap_or(AgentPhase::ToolRunning);
        (p, Some("running".to_string()))
    } else {
        (AgentPhase::Thinking, None)
    };

    Some(NormalizedAgentEvent {
        session_id,
        agent,
        title,
        cwd,
        phase,
        thought,
        tool_id: None,
        tool_name,
        tool_summary: summary.or(statusline_fallback_summary),
        tool_status,
        pending_wait_ms: None,
        timestamp_ms: now_ms(),
    })
}

struct BridgeRuntime {
    inner: Arc<Mutex<InnerState>>,
    waiters: Arc<Mutex<HashMap<String, oneshot::Sender<ApprovalDecision>>>>,
    ctx: Arc<ModuleContext>,
}

impl BridgeRuntime {
    fn sync_mood_and_emit(&self, transient: Option<&str>) {
        let now = now_ms();
        let (payload, base_mood) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mood = guard.resolve_stabilized_pet_mood(now);
            (guard.build_payload(), mood)
        };
        if let Ok(val) = serde_json::to_value(&payload) {
            self.ctx.emit_data("ai-agent-hud", val);
        }
        self.ctx.set_agent_mood(base_mood);
        if let Some(tr) = transient {
            self.ctx.trigger_transient_mood_with_cd(
                &format!("agent_hud_{tr}"),
                tr,
                transient_mood_cooldown_secs(tr),
            );
        }
    }
}

impl HudBridgeHandler for BridgeRuntime {
    fn handle_event_json(&self, body: Value) {
        let Some(ev) = normalize_incoming_event(&body) else {
            return;
        };
        let caller_pid = body
            .get("caller_pid")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .filter(|&p| p > 0);
        let resolved_win = caller_pid.and_then(|pid| {
            hanbao_platform::find_window_for_caller_pid(
                pid,
                ev.cwd.as_deref(),
                ev.title.as_deref(),
                Some(ev.agent.as_str()),
            )
        });
        let cli_pid = caller_pid.and_then(hanbao_platform::find_cli_ancestor_pid);
        let agent = ev.agent;
        let session_id = ev.session_id.clone();
        let is_completed = ev.phase == AgentPhase::Completed;
        let transient = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.supersede_discovered_placeholders(agent, resolved_win, cli_pid);
            guard.record_session_window(session_id, resolved_win, cli_pid);
            guard.apply_normalized_event(ev)
        };
        self.sync_mood_and_emit(transient);
        if is_completed {
            self.ctx
                .emit_activity(hanbao_core::ActivityEvent::AgentTaskCompleted {
                    agent: agent.as_str().to_string(),
                });
        }
    }

    fn register_approval(
        &self,
        body: Value,
    ) -> Option<(String, AgentKind, oneshot::Receiver<ApprovalDecision>)> {
        let agent = parse_agent_kind(body.get("agent").and_then(|v| v.as_str()));
        let raw = body.get("raw").unwrap_or(&body);

        let cwd_opt = extract_cwd(&body, raw);
        let session_id = resolve_session_id(agent, &body, raw, cwd_opt.as_deref());
        let cwd = cwd_opt.unwrap_or_default();
        let title_hint = raw
            .get("title")
            .or_else(|| body.get("title"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let caller_pid = body
            .get("caller_pid")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .filter(|&p| p > 0);
        let resolved_win = caller_pid.and_then(|pid| {
            hanbao_platform::find_window_for_caller_pid(
                pid,
                if cwd.is_empty() { None } else { Some(cwd.as_str()) },
                title_hint.as_deref(),
                Some(agent.as_str()),
            )
        });
        let cli_pid = caller_pid.and_then(hanbao_platform::find_cli_ancestor_pid);

        let tool_name = raw
            .get("tool_name")
            .or_else(|| raw.get("tool"))
            .or_else(|| raw.get("toolCall").and_then(|tc| tc.get("name")))
            .or_else(|| body.get("tool_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Tool")
            .to_string();

        let summary = {
            let s = extract_tool_summary(raw);
            if s.is_empty() {
                format!("{} 请求执行权限", tool_name)
            } else {
                s
            }
        };

        let now = now_ms();
        let transient = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.supersede_discovered_placeholders(agent, resolved_win, cli_pid);
            guard.record_session_window(session_id.clone(), resolved_win, cli_pid);
            guard.total_approvals_today = guard.total_approvals_today.saturating_add(1);
            guard.apply_normalized_event(NormalizedAgentEvent {
                session_id,
                agent,
                title: title_hint,
                cwd: if cwd.is_empty() { None } else { Some(cwd) },
                phase: AgentPhase::WaitingApproval,
                thought: None,
                tool_id: None,
                tool_name: Some(tool_name),
                tool_summary: Some(summary),
                tool_status: Some("waiting".to_string()),
                pending_wait_ms: None,
                timestamp_ms: now,
            })
        };

        // Non-blocking: let the CLI render its native prompt (including multi-select)
        // while Hanbao highlights the alert and lets the user click to jump back.
        self.sync_mood_and_emit(transient);
        None
    }

    fn expire_approval(&self, approval_id: &str) {
        if let Ok(mut w) = self.waiters.lock() {
            w.remove(approval_id);
        }
        let mut changed = false;
        if let Ok(mut guard) = self.inner.lock() {
            let before = guard.pending_approvals.len();
            guard.pending_approvals.retain(|a| a.approval_id != approval_id);
            changed = guard.pending_approvals.len() != before;
        }
        if changed {
            self.sync_mood_and_emit(None);
        }
    }

    fn health_json(&self) -> Value {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        json!({
            "ok": true,
            "port": guard.server_port,
            "sessions": guard.sessions.len(),
            "pending_approvals": guard.pending_approvals.len(),
        })
    }
}

pub struct AiAgentHudModule {
    inner: Arc<Mutex<InnerState>>,
    waiters: Arc<Mutex<HashMap<String, oneshot::Sender<ApprovalDecision>>>>,
}

impl AiAgentHudModule {
    pub fn new(storage_dir: Option<PathBuf>) -> Self {
        let base_dir = storage_dir.unwrap_or_else(default_base_dir);
        let integrations = detect_integrations(&base_dir);
        let inner = InnerState {
            base_dir,
            server_port: 0,
            server_running: false,
            sessions: HashMap::new(),
            session_windows: HashMap::new(),
            pending_tool_deadlines: HashMap::new(),
            pending_approvals: Vec::new(),
            integrations,
            total_tools_today: 0,
            total_approvals_today: 0,
            auto_open_bubble: true,
            seq_counter: 0,
            committed_pet_mood: None,
            committed_mood_since_ms: 0,
            pending_pet_mood: None,
            pending_mood_since_ms: 0,
        };
        Self {
            inner: Arc::new(Mutex::new(inner)),
            waiters: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn current_payload(&self) -> AiAgentHudPayload {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).build_payload()
    }

    fn emit_and_sync(&self, ctx: &ModuleContext, transient: Option<&str>) {
        let now = now_ms();
        let (payload, mood) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mood = guard.resolve_stabilized_pet_mood(now);
            (guard.build_payload(), mood)
        };
        if let Ok(val) = serde_json::to_value(&payload) {
            ctx.emit_data("ai-agent-hud", val);
        }
        ctx.set_agent_mood(mood);
        if let Some(tr) = transient {
            ctx.trigger_transient_mood_with_cd(
                &format!("agent_hud_{tr}"),
                tr,
                transient_mood_cooldown_secs(tr),
            );
        }
    }

    pub fn apply_action(
        &self,
        ctx: &ModuleContext,
        action: &str,
        payload: Value,
    ) -> Result<Value, String> {
        let base_dir = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.base_dir.clone()
        };

        match action {
            "approve" | "deny" => {
                let allow = action == "approve";
                let approval_id = payload
                    .get("approval_id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "缺少 approval_id".to_string())?
                    .to_string();
                let reason = payload
                    .get("reason")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);

                let sender = self
                    .waiters
                    .lock()
                    .ok()
                    .and_then(|mut w| w.remove(&approval_id));
                if let Some(tx) = sender {
                    let _ = tx.send(ApprovalDecision {
                        allow,
                        reason: reason.clone(),
                    });
                }

                {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(pos) = guard
                        .pending_approvals
                        .iter()
                        .position(|a| a.approval_id == approval_id)
                    {
                        let removed = guard.pending_approvals.remove(pos);
                        guard.total_approvals_today = guard.total_approvals_today.saturating_add(1);
                        if let Some(sess) = guard.sessions.get_mut(&removed.session_id) {
                            sess.phase = if allow {
                                AgentPhase::ToolRunning
                            } else {
                                AgentPhase::Idle
                            };
                            sess.updated_at_ms = now_ms();
                        }
                    }
                }
                self.emit_and_sync(ctx, Some(if allow { "happy" } else { "curious" }));
                Ok(json!({ "ok": true, "allow": allow }))
            }
            "install_hook" => {
                let agent = payload
                    .get("agent")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "缺少 agent".to_string())?;
                let msg = install_hook(&base_dir, agent)?;
                {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.integrations = detect_integrations(&base_dir);
                }
                self.emit_and_sync(ctx, None);
                Ok(json!({ "ok": true, "message": msg }))
            }
            "uninstall_hook" => {
                let agent = payload
                    .get("agent")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "缺少 agent".to_string())?;
                let msg = uninstall_hook(&base_dir, agent)?;
                {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.integrations = detect_integrations(&base_dir);
                }
                self.emit_and_sync(ctx, None);
                Ok(json!({ "ok": true, "message": msg }))
            }
            "refresh_integrations" => {
                {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.integrations = detect_integrations(&base_dir);
                }
                self.emit_and_sync(ctx, None);
                Ok(json!({ "ok": true }))
            }
            "install_detected_hooks" => {
                let msg = install_detected_hooks(&base_dir)?;
                {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.integrations = detect_integrations(&base_dir);
                }
                self.emit_and_sync(ctx, None);
                Ok(json!({ "ok": true, "message": msg }))
            }
            "simulate" => {
                let kind = payload
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("thinking");
                let agent = parse_agent_kind(payload.get("agent").and_then(|v| v.as_str()));
                let sid = format!("sim-{}", agent.as_str());
                let now = now_ms();
                let transient: Option<&'static str>;

                {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    match kind {
                        "approval" => {
                            transient = guard.apply_normalized_event(NormalizedAgentEvent {
                                session_id: sid,
                                agent,
                                title: Some("hanbaodesktop".to_string()),
                                cwd: Some("E:\\个人网站\\hanbaodesktop".to_string()),
                                phase: AgentPhase::WaitingApproval,
                                thought: Some("准备运行测试脚本验证改动…".to_string()),
                                tool_id: None,
                                tool_name: Some("Bash".to_string()),
                                tool_summary: Some("cargo test --workspace".to_string()),
                                tool_status: Some("waiting".to_string()),
                                pending_wait_ms: None,
                                timestamp_ms: now,
                            });
                        }
                        "tool" => {
                            transient = guard.apply_normalized_event(NormalizedAgentEvent {
                                session_id: sid,
                                agent,
                                title: Some("hanbaodesktop".to_string()),
                                cwd: Some("E:\\个人网站\\hanbaodesktop".to_string()),
                                phase: AgentPhase::ToolRunning,
                                thought: Some("正在修改 Rust 模块…".to_string()),
                                tool_id: None,
                                tool_name: Some("edit_file".to_string()),
                                tool_summary: Some("crates/hanbao-modules/src/ai_agent_hud/mod.rs".to_string()),
                                tool_status: Some("running".to_string()),
                                pending_wait_ms: None,
                                timestamp_ms: now,
                            });
                        }
                        "complete" => {
                            transient = guard.apply_normalized_event(NormalizedAgentEvent {
                                session_id: sid,
                                agent,
                                title: Some("hanbaodesktop".to_string()),
                                cwd: Some("E:\\个人网站\\hanbaodesktop".to_string()),
                                phase: AgentPhase::Completed,
                                thought: Some("任务已完成".to_string()),
                                tool_id: None,
                                tool_name: None,
                                tool_summary: None,
                                tool_status: Some("done".to_string()),
                                pending_wait_ms: None,
                                timestamp_ms: now,
                            });
                        }
                        "error" => {
                            transient = guard.apply_normalized_event(NormalizedAgentEvent {
                                session_id: sid,
                                agent,
                                title: Some("hanbaodesktop".to_string()),
                                cwd: Some("E:\\个人网站\\hanbaodesktop".to_string()),
                                phase: AgentPhase::Error,
                                thought: Some("命令执行返回非零状态".to_string()),
                                tool_id: None,
                                tool_name: None,
                                tool_summary: None,
                                tool_status: Some("error".to_string()),
                                pending_wait_ms: None,
                                timestamp_ms: now,
                            });
                        }
                        _ => {
                            transient = guard.apply_normalized_event(NormalizedAgentEvent {
                                session_id: sid,
                                agent,
                                title: Some("hanbaodesktop".to_string()),
                                cwd: Some("E:\\个人网站\\hanbaodesktop".to_string()),
                                phase: AgentPhase::Thinking,
                                thought: Some("正在梳理上下文与模块边界…".to_string()),
                                tool_id: None,
                                tool_name: None,
                                tool_summary: None,
                                tool_status: None,
                                pending_wait_ms: None,
                                timestamp_ms: now,
                            });
                        }
                    }
                }
                self.emit_and_sync(ctx, transient);
                Ok(json!({ "ok": true }))
            }
            "dismiss_session" => {
                let sid = payload
                    .get("session_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !sid.is_empty() {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.sessions.remove(sid);
                    guard.session_windows.remove(sid);
                    guard.pending_tool_deadlines.remove(sid);
                    guard.pending_approvals.retain(|a| a.session_id != sid);
                }
                self.emit_and_sync(ctx, None);
                Ok(json!({ "ok": true }))
            }
            "clear_sessions" => {
                if let Ok(mut w) = self.waiters.lock() {
                    w.clear();
                }
                {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.sessions.clear();
                    guard.session_windows.clear();
                    guard.pending_tool_deadlines.clear();
                    guard.pending_approvals.clear();
                }
                self.emit_and_sync(ctx, None);
                Ok(json!({ "ok": true }))
            }
            "ack_alerts" => {
                let mut changed = false;
                if let Some(alerts) = payload.get("alerts").and_then(|v| v.as_array()) {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    for item in alerts {
                        let sid = item.get("session_id").and_then(|v| v.as_str()).unwrap_or("");
                        if sid.is_empty() {
                            continue;
                        }
                        if let Some(sess) = guard.sessions.get_mut(sid) {
                            let ack_ms = item
                                .get("updated_at_ms")
                                .and_then(|v| v.as_u64())
                                .filter(|&v| v > 0)
                                .unwrap_or(sess.updated_at_ms);
                            if sess.alert_acked_ms != Some(ack_ms) {
                                sess.alert_acked_ms = Some(ack_ms);
                                changed = true;
                            }
                        }
                    }
                } else if let Some(sid) = payload.get("session_id").and_then(|v| v.as_str()) {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(sess) = guard.sessions.get_mut(sid) {
                        let ack_ms = payload
                            .get("updated_at_ms")
                            .and_then(|v| v.as_u64())
                            .filter(|&v| v > 0)
                            .unwrap_or(sess.updated_at_ms);
                        if sess.alert_acked_ms != Some(ack_ms) {
                            sess.alert_acked_ms = Some(ack_ms);
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.emit_and_sync(ctx, None);
                }
                Ok(json!({ "ok": true }))
            }
            "focus_session" => {
                let sid = payload
                    .get("session_id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "缺少 session_id".to_string())?;
                let (saved_win, agent_str, cwd, title) = {
                    let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    let win = guard.session_windows.get(sid).copied();
                    if let Some(sess) = guard.sessions.get(sid) {
                        (
                            win,
                            sess.agent.as_str().to_string(),
                            if sess.cwd.is_empty() {
                                None
                            } else {
                                Some(sess.cwd.clone())
                            },
                            if sess.title.is_empty() {
                                None
                            } else {
                                Some(sess.title.clone())
                            },
                        )
                    } else if let Some(apr) = guard.pending_approvals.iter().find(|a| a.session_id == sid) {
                        (
                            win,
                            apr.agent.as_str().to_string(),
                            if apr.cwd.is_empty() {
                                None
                            } else {
                                Some(apr.cwd.clone())
                            },
                            None,
                        )
                    } else {
                        (win, String::new(), None, None)
                    }
                };
                let saved_hwnd = saved_win.and_then(|h| (h.hwnd != 0).then_some(h.hwnd));
                let saved_pid = saved_win.and_then(|h| {
                    if h.window_pid != 0 {
                        Some(h.window_pid)
                    } else if h.cli_pid != 0 {
                        Some(h.cli_pid)
                    } else {
                        None
                    }
                });
                let focused = hanbao_platform::focus_agent_window(
                    saved_hwnd,
                    saved_pid,
                    &agent_str,
                    cwd.as_deref(),
                    title.as_deref(),
                );
                Ok(json!({ "ok": focused }))
            }
            other => Err(format!("未知操作: {other}")),
        }
    }
}

impl Module for AiAgentHudModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "ai-agent-hud".to_string(),
            name: "AI Agent 过程与审批".to_string(),
            description: "实时联动 Claude Code / OpenCode / agy（已实测）及 Codex / Cursor / WorkBuddy / Trae 等 11 款 Agent（其余实验性）的思考、工具调用与审批气泡"
                .to_string(),
            category: ModuleCategory::Ai,
            icon: "terminal".to_string(),
            default_enabled: false,
            requires_permissions: vec!["local-hooks".to_string()],
            phase: "Phase 2".to_string(),
            coming_soon: false,
            overhead_hint: "Hook 推送 + 增量日志 · 低开销".to_string(),
        }
    }

    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let inner = self.inner.clone();
        let waiters = self.waiters.clone();
        Box::pin(async move {
            let preferred_port = settings
                .get("port")
                .and_then(|v| v.as_u64())
                .map(|p| p as u16)
                .unwrap_or(DEFAULT_HUD_PORT);
            let auto_open_bubble = settings
                .get("auto_open_bubble")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);

            let base_dir = {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.auto_open_bubble = auto_open_bubble;
                guard.base_dir.clone()
            };
            hooks::refresh_installed_bridge_assets(&base_dir);
            hooks::clear_agy_statusline_cache();
            if let Ok(mut guard) = inner.lock() {
                guard.integrations = detect_integrations(&base_dir);
            }

            let (listener, port) = match bind_loopback(preferred_port).await {
                Ok(pair) => pair,
                Err(err) => {
                    warn!("ai-agent-hud failed to bind loopback HTTP server: {}", err);
                    if let Ok(guard) = inner.lock() {
                        if let Ok(val) = serde_json::to_value(guard.build_payload()) {
                            ctx.emit_data("ai-agent-hud", val);
                        }
                    }
                    cancel.cancelled().await;
                    return;
                }
            };

            let port_file = port_file_path(&base_dir);
            if let Err(err) = atomic_write_bytes(&port_file, port.to_string().as_bytes()) {
                warn!("ai-agent-hud failed to write port file: {}", err);
            }

            {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.server_port = port;
                guard.server_running = true;
                if let Ok(val) = serde_json::to_value(guard.build_payload()) {
                    ctx.emit_data("ai-agent-hud", val);
                }
            }
            info!("ai-agent-hud listening on 127.0.0.1:{}", port);

            let runtime = Arc::new(BridgeRuntime {
                inner: inner.clone(),
                waiters: waiters.clone(),
                ctx: ctx.clone(),
            });

            let server_cancel = cancel.clone();
            let server_task = tokio::spawn(run_http_server(listener, runtime.clone(), server_cancel));

            let mut tailer = PassiveLogTailer::new();
            let initial_polled = tailer.poll_new_events();
            let initial_discovered =
                tokio::task::spawn_blocking(hanbao_platform::discover_running_cli_agents)
                    .await
                    .unwrap_or_default();
            {
                let now = now_ms();
                let mut emit_initial = !initial_polled.is_empty();
                let mut transient_init: Option<&'static str> = None;
                if let Ok(mut guard) = inner.lock() {
                    for ev in initial_polled {
                        guard.supersede_discovered_placeholders(ev.agent, None, None);
                        if let Some(tr) = guard.apply_normalized_event(ev) {
                            transient_init = Some(tr);
                        }
                    }
                    if guard.reconcile_discovered_clis(initial_discovered, now) {
                        emit_initial = true;
                    }
                }
                if emit_initial {
                    runtime.sync_mood_and_emit(transient_init);
                }
            }

            let mut ticker = tokio::time::interval(Duration::from_secs(2));
            // A session is only dropped after being seen dead on two consecutive ticks,
            // so a momentarily unreadable process/window never makes the capsule flicker.
            let mut suspected_dead: std::collections::HashSet<String> = std::collections::HashSet::new();
            let mut tick_count: u64 = 0;
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        break;
                    }
                    _ = ticker.tick() => {
                        tick_count = tick_count.wrapping_add(1);
                        let polled = tailer.poll_new_events();
                        let discovered_now = if tick_count % 3 == 0 {
                            tokio::task::spawn_blocking(hanbao_platform::discover_running_cli_agents)
                                .await
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        let now = now_ms();
                        let mut changed = !polled.is_empty();
                        let mut transient: Option<&'static str> = None;

                        let tracked_windows: Vec<(String, SessionWindowHandle, u64)> = {
                            if let Ok(guard) = inner.lock() {
                                guard
                                    .session_windows
                                    .iter()
                                    .map(|(sid, handle)| {
                                        let updated = guard
                                            .sessions
                                            .get(sid)
                                            .map(|s| s.updated_at_ms)
                                            .unwrap_or(0);
                                        (sid.clone(), *handle, updated)
                                    })
                                    .collect()
                            } else {
                                Vec::new()
                            }
                        };
                        let mut stale_hwnds: Vec<String> = Vec::new();
                        let mut dead_now: Vec<String> = Vec::new();
                        for (sid, h, updated_at) in tracked_windows {
                            // Never drop a session within 5s of its latest activity update
                            // so rapid state transitions across any CLI never flicker.
                            if now.saturating_sub(updated_at) < 5_000 {
                                continue;
                            }
                            if h.cli_pid != 0 {
                                if !hanbao_platform::is_process_alive(h.cli_pid) {
                                    dead_now.push(sid);
                                } else if h.hwnd != 0 && !hanbao_platform::is_window_alive(h.hwnd) {
                                    stale_hwnds.push(sid);
                                }
                            } else if h.hwnd != 0 && !hanbao_platform::is_window_alive(h.hwnd) {
                                dead_now.push(sid);
                            }
                        }
                        let dead_sids: Vec<String> = dead_now
                            .iter()
                            .filter(|s| suspected_dead.contains(*s))
                            .cloned()
                            .collect();
                        suspected_dead = dead_now.into_iter().collect();

                        if let Ok(mut guard) = inner.lock() {
                            for sid in stale_hwnds {
                                if let Some(w) = guard.session_windows.get_mut(&sid) {
                                    w.hwnd = 0;
                                }
                            }
                            for ev in polled {
                                guard.supersede_discovered_placeholders(ev.agent, None, None);
                                if let Some(tr) = guard.apply_normalized_event(ev) {
                                    transient = Some(tr);
                                }
                            }
                            if !discovered_now.is_empty()
                                && guard.reconcile_discovered_clis(discovered_now, now)
                            {
                                changed = true;
                            }

                            for dead_sid in dead_sids {
                                if guard.sessions.remove(&dead_sid).is_some() {
                                    changed = true;
                                }
                                guard.session_windows.remove(&dead_sid);
                                guard.pending_tool_deadlines.remove(&dead_sid);
                                let before_dead_apr = guard.pending_approvals.len();
                                guard.pending_approvals.retain(|a| a.session_id != dead_sid);
                                if guard.pending_approvals.len() != before_dead_apr {
                                    changed = true;
                                }
                            }

                            let expired_sids: Vec<(String, String, String)> = guard
                                .pending_tool_deadlines
                                .iter()
                                .filter(|(_, (deadline, _, _))| now >= *deadline)
                                .map(|(sid, (_, tool, summary))| (sid.clone(), tool.clone(), summary.clone()))
                                .collect();
                            for (sid, tool, summary) in expired_sids {
                                guard.pending_tool_deadlines.remove(&sid);
                                if let Some(sess) = guard.sessions.get_mut(&sid) {
                                    if matches!(sess.phase, AgentPhase::ToolRunning | AgentPhase::Searching) {
                                        sess.phase = AgentPhase::WaitingApproval;
                                        sess.active_tool = Some(tool);
                                        sess.active_tool_summary = if summary.is_empty() {
                                            None
                                        } else {
                                            Some(summary)
                                        };
                                        sess.updated_at_ms = now;
                                        changed = true;
                                        transient = Some("notifying");
                                    }
                                }
                            }

                            let before_apr = guard.pending_approvals.len();
                            guard.pending_approvals.retain(|a| a.expires_at_ms > now);
                            if guard.pending_approvals.len() != before_apr {
                                changed = true;
                            }

                            for sess in guard.sessions.values_mut() {
                                if matches!(
                                    sess.phase,
                                    AgentPhase::Thinking | AgentPhase::Searching | AgentPhase::ToolRunning
                                ) && now.saturating_sub(sess.updated_at_ms) > SESSION_IDLE_MS
                                {
                                    sess.phase = AgentPhase::Idle;
                                    sess.active_tool = None;
                                    sess.active_tool_summary = None;
                                    changed = true;
                                }
                            }

                            let before_sess = guard.sessions.len();
                            guard.sessions.retain(|_, s| now.saturating_sub(s.updated_at_ms) <= SESSION_PRUNE_MS);
                            if guard.sessions.len() != before_sess {
                                let remaining: Vec<String> = guard.sessions.keys().cloned().collect();
                                guard.session_windows.retain(|k, _| remaining.contains(k));
                                guard.pending_tool_deadlines.retain(|k, _| remaining.contains(k));
                                changed = true;
                            }
                        }

                        if changed {
                            runtime.sync_mood_and_emit(transient);
                        } else {
                            let matured_mood = inner.lock().ok().and_then(|mut guard| {
                                if guard.pending_pet_mood.is_some() {
                                    let before = guard.committed_pet_mood;
                                    let after = guard.resolve_stabilized_pet_mood(now);
                                    if after != before {
                                        return Some(after);
                                    }
                                }
                                None
                            });
                            if let Some(mood) = matured_mood {
                                ctx.set_agent_mood(mood);
                            }
                        }
                    }
                }
            }

            server_task.abort();
            if let Ok(mut w) = waiters.lock() {
                w.clear();
            }
            if let Ok(mut guard) = inner.lock() {
                guard.server_running = false;
                guard.server_port = 0;
                guard.pending_approvals.clear();
                guard.committed_pet_mood = None;
                guard.pending_pet_mood = None;
            }
            let _ = fs::remove_file(&port_file);
            ctx.set_agent_mood(None);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agy_camelcase_pretooluse_parses_session_tool_and_cwd() {
        let payload = json!({
            "agent": "agy",
            "event_name": "PreToolUse",
            "wt_session": "wt-123",
            "raw": {
                "conversationId": "ec33ebf9-0cba-4100-8142-c61503f6c587",
                "workspacePaths": ["E:\\个人网站\\hanbaodesktop"],
                "lastUserInput": "检查测试情况",
                "toolCall": {
                    "id": "toolu_01",
                    "name": "run_command",
                    "args": {
                        "CommandLine": "cargo test --workspace"
                    }
                }
            }
        });

        let ev = normalize_incoming_event(&payload).expect("normalized agy event");
        assert_eq!(ev.agent, AgentKind::Agy);
        assert_eq!(ev.session_id, "ec33ebf9-0cba-4100-8142-c61503f6c587");
        assert_eq!(ev.cwd.as_deref(), Some("E:\\个人网站\\hanbaodesktop"));
        assert_eq!(ev.tool_name.as_deref(), Some("run_command"));
        assert_eq!(ev.tool_summary.as_deref(), Some("cargo test --workspace"));
        assert_eq!(ev.thought.as_deref(), Some("检查测试情况"));
        assert_eq!(ev.phase, AgentPhase::ToolRunning);
    }

    #[test]
    fn concurrent_windows_and_wt_fallback_keep_separate_sessions_and_approvals() {
        let mut state = InnerState::default();

        // 1. Claude Code window 1 (via wt_session fallback)
        let cc1 = normalize_incoming_event(&json!({
            "agent": "claude_code",
            "event_name": "PreToolUse",
            "wt_session": "win-a",
            "raw": {
                "cwd": "E:\\repo-a",
                "tool_name": "Bash",
                "tool_input": { "command": "npm test" }
            }
        }))
        .unwrap();
        state.apply_normalized_event(cc1);

        // 2. Claude Code window 2 (different wt_session, same repo)
        let cc2 = normalize_incoming_event(&json!({
            "agent": "claude_code",
            "event_name": "PreToolUse",
            "wt_session": "win-b",
            "raw": {
                "cwd": "E:\\repo-a",
                "tool_name": "edit_file",
                "tool_input": { "file_path": "src/main.rs" }
            }
        }))
        .unwrap();
        state.apply_normalized_event(cc2);

        // 3. agy window (camelCase conversationId)
        let agy = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "PreToolUse",
            "raw": {
                "conversationId": "agy-conv-99",
                "workspacePaths": ["E:\\repo-b"],
                "toolCall": {
                    "name": "run_command",
                    "args": { "CommandLine": "cargo check" }
                }
            }
        }))
        .unwrap();
        state.apply_normalized_event(agy);

        assert_eq!(state.sessions.len(), 3);
        assert!(state.sessions.contains_key("claude_code:wt:win-a"));
        assert!(state.sessions.contains_key("claude_code:wt:win-b"));
        assert!(state.sessions.contains_key("agy-conv-99"));

        // Ensure cwd fallback works when both session_id and wt_session are absent
        let cwd_only = normalize_incoming_event(&json!({
            "agent": "codex",
            "event_name": "PreToolUse",
            "raw": {
                "cwd": "E:\\repo-c",
                "tool_name": "shell"
            }
        }))
        .unwrap();
        assert_eq!(cwd_only.session_id, "codex:cwd:E:\\repo-c");
    }

    #[test]
    fn agy_ask_question_maps_to_waiting_approval_with_question_summary() {
        let payload = json!({
            "agent": "agy",
            "event_name": "PreToolUse",
            "raw": {
                "conversationId": "agy-conv-choice",
                "workspacePaths": ["E:\\个人网站\\hanbaodesktop"],
                "toolCall": {
                    "id": "toolu_choice",
                    "name": "ask_question",
                    "args": {
                        "questions": [
                            {
                                "question": "请选择要执行的方案",
                                "options": ["方案 A", "方案 B"]
                            }
                        ]
                    }
                }
            }
        });

        let ev = normalize_incoming_event(&payload).expect("normalized choice event");
        assert_eq!(ev.phase, AgentPhase::WaitingApproval);
        assert_eq!(ev.tool_name.as_deref(), Some("ask_question"));
        assert_eq!(ev.tool_summary.as_deref(), Some("请选择要执行的方案"));

        let mut state = InnerState::default();
        let transient = state.apply_normalized_event(ev);
        assert_eq!(transient, Some("notifying"));
        let sess = state.sessions.get("agy-conv-choice").unwrap();
        assert_eq!(sess.phase, AgentPhase::WaitingApproval);
        assert_eq!(sess.active_tool.as_deref(), Some("ask_question"));
        assert_eq!(sess.active_tool_summary.as_deref(), Some("请选择要执行的方案"));
    }

    #[test]
    fn agy_stop_error_maps_to_error_and_normal_stop_maps_to_completed() {
        let normal_stop = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "Stop",
            "raw": {
                "conversationId": "agy-conv-stop-1",
                "terminationReason": "NO_TOOL_CALL",
                "error": ""
            }
        }))
        .unwrap();
        assert_eq!(normal_stop.phase, AgentPhase::Completed);

        let error_stop = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "Stop",
            "raw": {
                "conversationId": "agy-conv-stop-2",
                "terminationReason": "ERROR",
                "error": "model request failed"
            }
        }))
        .unwrap();
        assert_eq!(error_stop.phase, AgentPhase::Error);
    }

    #[test]
    fn pending_tool_deadline_promotes_to_waiting_approval_unless_cleared() {
        let mut state = InnerState::default();
        let now = now_ms();
        state.apply_normalized_event(NormalizedAgentEvent {
            session_id: "agy-perm-1".to_string(),
            agent: AgentKind::Agy,
            title: None,
            cwd: None,
            phase: AgentPhase::ToolRunning,
            thought: None,
            tool_id: None,
            tool_name: Some("run_command".to_string()),
            tool_summary: Some("pytest > var_pytest_out.txt".to_string()),
            tool_status: Some("running".to_string()),
            pending_wait_ms: Some(2500),
            timestamp_ms: now,
        });
        assert!(state.pending_tool_deadlines.contains_key("agy-perm-1"));

        // Clearing via tool completion removes the deadline.
        state.apply_normalized_event(NormalizedAgentEvent {
            session_id: "agy-perm-1".to_string(),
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
            timestamp_ms: now + 100,
        });
        assert!(!state.pending_tool_deadlines.contains_key("agy-perm-1"));
    }

    #[test]
    fn register_approval_is_non_blocking_and_sets_waiting_approval() {
        struct NoopSink;
        impl crate::registry::ModuleEventSink for NoopSink {
            fn emit(&self, _event: hanbao_core::AppEvent) {}
        }
        let module = AiAgentHudModule::new(Some(std::env::temp_dir().join("hanbao-test-hud")));
        let ctx = Arc::new(ModuleContext {
            sink: Arc::new(NoopSink),
            coordinator: Arc::new(Mutex::new(hanbao_core::PetSignalCoordinator::default())),
            cooldowns: Arc::new(Mutex::new(hanbao_core::CooldownTracker::default())),
            data_cache: Arc::new(Mutex::new(HashMap::new())),
            storage: None,
            history_db: None,
        });
        let runtime = BridgeRuntime {
            inner: module.inner.clone(),
            waiters: module.waiters.clone(),
            ctx,
        };
        let res = runtime.register_approval(json!({
            "agent": "claude_code",
            "event_name": "PermissionRequest",
            "raw": {
                "session_id": "cc-sess-1",
                "cwd": "E:\\repo",
                "tool_name": "AskUserQuestion",
                "tool_input": { "questions": [{ "question": "Pick one" }] }
            }
        }));
        assert!(res.is_none());
        let payload = module.current_payload();
        assert!(payload.pending_approvals.is_empty());
        assert_eq!(payload.sessions.len(), 1);
        assert_eq!(payload.sessions[0].phase, AgentPhase::WaitingApproval);
    }

    #[test]
    fn opencode_session_status_maps_busy_and_idle_without_clobbering_completed() {
        let ev_busy = normalize_incoming_event(&json!({
            "agent": "opencode",
            "event_name": "SessionStatus",
            "raw": {
                "session_id": "ses_oc_1",
                "cwd": "E:\\repo",
                "status": "busy"
            }
        }))
        .unwrap();
        assert_eq!(ev_busy.phase, AgentPhase::Thinking);

        let ev_idle = normalize_incoming_event(&json!({
            "agent": "opencode",
            "event_name": "SessionStatus",
            "raw": {
                "session_id": "ses_oc_1",
                "cwd": "E:\\repo",
                "status": "idle"
            }
        }))
        .unwrap();
        assert_eq!(ev_idle.phase, AgentPhase::Idle);

        let mut state = InnerState::default();
        let now = now_ms();
        state.apply_normalized_event(NormalizedAgentEvent {
            session_id: "ses_oc_1".to_string(),
            agent: AgentKind::Opencode,
            title: None,
            cwd: Some("E:\\repo".to_string()),
            phase: AgentPhase::Completed,
            thought: None,
            tool_id: None,
            tool_name: None,
            tool_summary: None,
            tool_status: Some("done".to_string()),
            pending_wait_ms: None,
            timestamp_ms: now,
        });
        state.apply_normalized_event(NormalizedAgentEvent {
            timestamp_ms: now + 200,
            ..ev_idle
        });
        assert_eq!(state.sessions["ses_oc_1"].phase, AgentPhase::Completed);
    }

    #[test]
    fn discovered_cli_session_is_superseded_by_hook_event() {
        let mut state = InnerState::default();
        let now = now_ms();
        let changed = state.reconcile_discovered_clis(
            vec![hanbao_platform::DiscoveredCliAgent {
                agent: "opencode",
                pid: 4242,
                hwnd: 999,
                title: "hanbaodesktop — opencode".to_string(),
            }],
            now,
        );
        assert!(changed);
        assert!(state.sessions.contains_key("proc:opencode:4242"));
        assert_eq!(state.sessions["proc:opencode:4242"].phase, AgentPhase::Idle);

        state.supersede_discovered_placeholders(AgentKind::Opencode, Some((999, 100)), Some(4242));
        state.apply_normalized_event(NormalizedAgentEvent {
            session_id: "ses_real_1".to_string(),
            agent: AgentKind::Opencode,
            title: None,
            cwd: Some("E:\\repo".to_string()),
            phase: AgentPhase::Thinking,
            thought: None,
            tool_id: None,
            tool_name: None,
            tool_summary: None,
            tool_status: None,
            pending_wait_ms: None,
            timestamp_ms: now + 500,
        });
        assert!(!state.sessions.contains_key("proc:opencode:4242"));
        assert!(state.sessions.contains_key("ses_real_1"));
    }

    #[test]
    fn agy_statusline_confirmation_reviewing_authenticating_and_recovery() {
        let mut state = InnerState::default();
        let now = now_ms();

        let mut ev_confirm = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "StatusLine",
            "raw": {
                "conversation_id": "agy-sl-1",
                "workspace": { "current_dir": "E:\\repo\\demo" },
                "tool_confirmation_pending": true,
                "agent_state": "tool_use"
            }
        }))
        .unwrap();
        ev_confirm.timestamp_ms = now;
        assert_eq!(ev_confirm.cwd.as_deref(), Some("E:\\repo\\demo"));
        assert_eq!(ev_confirm.phase, AgentPhase::WaitingApproval);
        assert_eq!(ev_confirm.tool_summary.as_deref(), Some("等待确认工具执行"));
        state.apply_normalized_event(ev_confirm);
        assert_eq!(state.sessions["agy-sl-1"].phase, AgentPhase::WaitingApproval);
        assert_eq!(
            state.sessions["agy-sl-1"].active_tool_summary.as_deref(),
            Some("等待确认工具执行")
        );

        let mut ev_running = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "StatusLine",
            "raw": {
                "conversation_id": "agy-sl-1",
                "agent_state": "tool_use"
            }
        }))
        .unwrap();
        ev_running.timestamp_ms = now + 100;
        assert_eq!(ev_running.phase, AgentPhase::ToolRunning);
        state.apply_normalized_event(ev_running);
        assert_eq!(state.sessions["agy-sl-1"].phase, AgentPhase::ToolRunning);
        assert!(state.sessions["agy-sl-1"].active_tool_summary.is_none());

        let ev_review = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "StatusLine",
            "raw": {
                "conversation_id": "agy-sl-1",
                "agent_state": "reviewing"
            }
        }))
        .unwrap();
        assert_eq!(ev_review.phase, AgentPhase::WaitingApproval);
        assert_eq!(ev_review.tool_summary.as_deref(), Some("等待审阅计划/产物"));

        let ev_auth = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "StatusLine",
            "raw": {
                "conversation_id": "agy-sl-1",
                "agent_state": "authenticating"
            }
        }))
        .unwrap();
        assert_eq!(ev_auth.phase, AgentPhase::WaitingApproval);
        assert_eq!(ev_auth.tool_summary.as_deref(), Some("等待登录认证"));

        let ev_err = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "StatusLine",
            "raw": {
                "conversation_id": "agy-sl-1",
                "agent_state": "error"
            }
        }))
        .unwrap();
        assert_eq!(ev_err.phase, AgentPhase::Error);

        let ev_idle = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "StatusLine",
            "raw": {
                "conversation_id": "agy-sl-1",
                "agent_state": "idle"
            }
        }))
        .unwrap();
        assert_eq!(ev_idle.phase, AgentPhase::Idle);
    }

    #[test]
    fn agy_statusline_does_not_clobber_active_ask_question() {
        let mut state = InnerState::default();
        let now = now_ms();

        let mut ev_ask = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "PreToolUse",
            "raw": {
                "conversationId": "agy-sl-ask",
                "toolCall": {
                    "name": "ask_question",
                    "args": { "questions": [{ "question": "选择方案 A 还是 B？" }] }
                }
            }
        }))
        .unwrap();
        ev_ask.timestamp_ms = now;
        state.apply_normalized_event(ev_ask);
        assert_eq!(state.sessions["agy-sl-ask"].phase, AgentPhase::WaitingApproval);
        assert_eq!(
            state.sessions["agy-sl-ask"].active_tool.as_deref(),
            Some("ask_question")
        );

        let mut ev_sl = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "StatusLine",
            "raw": {
                "conversation_id": "agy-sl-ask",
                "agent_state": "tool_use"
            }
        }))
        .unwrap();
        ev_sl.timestamp_ms = now + 100;
        state.apply_normalized_event(ev_sl);
        assert_eq!(state.sessions["agy-sl-ask"].phase, AgentPhase::WaitingApproval);
        assert_eq!(
            state.sessions["agy-sl-ask"].active_tool.as_deref(),
            Some("ask_question")
        );

        let mut ev_post = normalize_incoming_event(&json!({
            "agent": "agy",
            "event_name": "PostToolUse",
            "raw": {
                "conversationId": "agy-sl-ask",
                "toolCall": { "name": "ask_question" }
            }
        }))
        .unwrap();
        ev_post.timestamp_ms = now + 200;
        state.apply_normalized_event(ev_post);
        assert_eq!(state.sessions["agy-sl-ask"].phase, AgentPhase::Thinking);
        assert!(state.sessions["agy-sl-ask"].active_tool.is_none());
    }

    #[test]
    fn normalizes_posttoolusefailure_aftertool_error_cursor_shell_and_opencode_error() {
        let ev_fail = normalize_incoming_event(&json!({
            "agent": "claude_code",
            "event_name": "PostToolUseFailure",
            "raw": {
                "session_id": "cc-fail-1",
                "tool_name": "Bash",
                "error": "exit code 1"
            }
        }))
        .unwrap();
        assert_eq!(ev_fail.phase, AgentPhase::Error);
        assert_eq!(ev_fail.tool_status.as_deref(), Some("error"));

        let ev_gem_err = normalize_incoming_event(&json!({
            "agent": "gemini_cli",
            "event_name": "AfterTool",
            "raw": {
                "session_id": "gem-1",
                "tool_name": "run_shell_command",
                "tool_response": {
                    "error": "permission denied"
                }
            }
        }))
        .unwrap();
        assert_eq!(ev_gem_err.phase, AgentPhase::Error);

        let ev_gem_ok = normalize_incoming_event(&json!({
            "agent": "gemini_cli",
            "event_name": "AfterTool",
            "raw": {
                "session_id": "gem-1",
                "tool_name": "run_shell_command",
                "tool_response": {
                    "llmContent": "ok"
                }
            }
        }))
        .unwrap();
        assert_eq!(ev_gem_ok.phase, AgentPhase::Thinking);
        assert_eq!(ev_gem_ok.tool_status.as_deref(), Some("done"));

        let ev_cur = normalize_incoming_event(&json!({
            "agent": "cursor",
            "event_name": "beforeShellExecution",
            "raw": {
                "conversation_id": "cur-1",
                "command": "npm test"
            }
        }))
        .unwrap();
        assert_eq!(ev_cur.phase, AgentPhase::ToolRunning);
        assert_eq!(ev_cur.tool_name.as_deref(), Some("shell"));
        assert_eq!(ev_cur.tool_summary.as_deref(), Some("npm test"));

        let ev_oc_err = normalize_incoming_event(&json!({
            "agent": "opencode",
            "event_name": "SessionError",
            "raw": {
                "session_id": "oc-err-1",
                "error": "model timeout"
            }
        }))
        .unwrap();
        assert_eq!(ev_oc_err.phase, AgentPhase::Error);
    }

    #[test]
    fn cli_pet_mood_stays_full_body_and_applies_hysteresis() {
        let mut state = InnerState::default();
        let t0 = 1_000_000u64;

        let make_ev = |phase: AgentPhase, tool: Option<&str>, ts: u64| NormalizedAgentEvent {
            session_id: "cc-stable-1".to_string(),
            agent: AgentKind::ClaudeCode,
            title: None,
            cwd: Some("E:\\repo".to_string()),
            phase,
            thought: None,
            tool_id: None,
            tool_name: tool.map(str::to_string),
            tool_summary: None,
            tool_status: None,
            pending_wait_ms: None,
            timestamp_ms: ts,
        };

        // Thinking and write-tool running both map to full-body `working` (never replica `thinking`/`writing`).
        state.apply_normalized_event(make_ev(AgentPhase::Thinking, None, t0));
        assert_eq!(state.resolve_pet_mood(), Some("working"));
        // Before enter delay (1.5s), pet stays in idle (None).
        assert_eq!(state.resolve_stabilized_pet_mood(t0), None);
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 1_000), None);
        // After enter delay, commits `working`.
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 1_600), Some("working"));

        // Write tool still resolves to full-body `working` with zero state switch.
        state.apply_normalized_event(make_ev(AgentPhase::ToolRunning, Some("edit_file"), t0 + 2_000));
        assert_eq!(state.resolve_pet_mood(), Some("working"));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 2_000), Some("working"));

        // Brief Searching burst (< 3s) does NOT flip mood away from `working`.
        state.apply_normalized_event(make_ev(AgentPhase::Searching, Some("grep"), t0 + 2_500));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 2_500), Some("working"));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 4_500), Some("working"));
        state.apply_normalized_event(make_ev(AgentPhase::Thinking, None, t0 + 4_800));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 4_800), Some("working"));

        // Sustained Searching after `working` has dwelled >= 5s DOES transition smoothly.
        state.apply_normalized_event(make_ev(AgentPhase::Searching, Some("grep"), t0 + 7_000));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 7_000), Some("working"));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 9_500), Some("working"));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 10_100), Some("searching"));

        // Brief Idle blip (< 6s) does NOT drop active mood immediately.
        state.apply_normalized_event(make_ev(AgentPhase::Idle, None, t0 + 11_000));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 11_000), Some("searching"));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 15_000), Some("searching"));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 17_200), None);

        // WaitingApproval surfaces immediately as full-body `curious`, and only emits
        // `notifying` transient on the edge transition (not on repeated ticks).
        let tr1 = state.apply_normalized_event(make_ev(AgentPhase::WaitingApproval, Some("Bash"), t0 + 18_000));
        assert_eq!(tr1, Some("notifying"));
        assert_eq!(state.resolve_stabilized_pet_mood(t0 + 18_000), Some("curious"));

        let tr2 = state.apply_normalized_event(make_ev(AgentPhase::WaitingApproval, Some("Bash"), t0 + 19_000));
        assert_eq!(tr2, None);
    }
}
