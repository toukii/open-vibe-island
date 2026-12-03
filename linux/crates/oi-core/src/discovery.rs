// This file is part of Open Island (Linux port) - Wayland/Hyprland
// companion for AI coding agents, based on Open Island.
// Project: https://github.com/toukii/open-vibe-island
//
// Copyright (C) 2026 toukii.
// Based on Open Island by Octane0411 and contributors
// (https://github.com/Octane0411/open-vibe-island).
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License as published by the
// Free Software Foundation, version 3 of the License.
//
// This program is distributed in the hope that it will be useful, but
// WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU
// General Public License for more details.
//
// You should have received a copy of the GNU General Public License along
// with this program. If not, see <https://www.gnu.org/licenses/>.
//
// SPDX-License-Identifier: GPL-3.0

use crate::events::{
    AgentSession, AgentTool, ClaudeSessionMetadata, CodexSessionMetadata, JumpTarget, SessionAttachmentState,
    SessionOrigin, SessionPhase, Timestamp,
};
use crate::workspace::{decode_hex_escaped_utf8, WorkspaceNameResolver};
use serde_json::Value;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_AGE_SECONDS: u64 = 24 * 60 * 60;
const MAX_FILES: usize = 40;

struct Candidate {
    path: PathBuf,
    modified: SystemTime,
}

fn timestamp(time: SystemTime) -> Timestamp {
    let millis = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    Timestamp::from_millis(millis)
}

fn collect_recent(root: &Path, rollout_only: bool, now: SystemTime) -> Vec<Candidate> {
    fn visit(
        root: &Path,
        directory: &Path,
        rollout_only: bool,
        now: SystemTime,
        output: &mut Vec<Candidate>,
    ) {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                visit(root, &path, rollout_only, now, output);
                continue;
            }
            if !file_type.is_file()
                || path.extension().and_then(|value| value.to_str()) != Some("jsonl")
                || path.to_string_lossy().contains("/subagents/")
            {
                continue;
            }
            if rollout_only
                && !path
                    .file_name()
                    .and_then(|value| value.to_str())
                    .is_some_and(|name| name.starts_with("rollout-"))
            {
                continue;
            }
            let Ok(modified) = entry.metadata().and_then(|metadata| metadata.modified()) else {
                continue;
            };
            if now.duration_since(modified).unwrap_or_default().as_secs() > MAX_AGE_SECONDS {
                continue;
            }
            output.push(Candidate { path, modified });
        }
    }

    let mut candidates = Vec::new();
    visit(root, root, rollout_only, now, &mut candidates);
    candidates.sort_by(|left, right| right.modified.cmp(&left.modified));
    candidates.truncate(MAX_FILES);
    candidates
}

fn clipped(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(140).collect()
}

fn content_text(content: &Value) -> Option<String> {
    if let Some(text) = content.as_str() {
        let text = clipped(text);
        return (!text.is_empty()).then_some(text);
    }
    let items = content.as_array()?;
    let text = items
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|item| item.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    let text = clipped(&text);
    (!text.is_empty()).then_some(text)
}

fn tool_preview(input: Option<&Value>) -> Option<String> {
    let input = input?;
    for key in ["command", "cmd", "file_path", "pattern", "query"] {
        if let Some(value) = input.get(key).and_then(Value::as_str) {
            return Some(clipped(value));
        }
    }
    serde_json::to_string(input).ok().map(|value| clipped(&value))
}

fn restored_session(
    id: String,
    title: String,
    tool: AgentTool,
    phase: SessionPhase,
    summary: String,
    updated_at: Timestamp,
    cwd: String,
) -> AgentSession {
    let mut session = AgentSession::new(id, title, tool, phase, summary, updated_at);
    session.origin = Some(SessionOrigin::Live);
    session.attachment_state = SessionAttachmentState::Stale;
    session.is_process_alive = true;
    session.jump_target = Some(JumpTarget {
        terminal_app: "Unknown".into(),
        workspace_name: WorkspaceNameResolver::workspace_name(&cwd),
        pane_title: session.title.clone(),
        working_directory: Some(cwd),
        terminal_session_id: None,
        terminal_tty: None,
        tmux_target: None,
        tmux_socket_path: None,
        warp_pane_uuid: None,
        codex_thread_id: None,
    });
    session
}

fn parse_claude(candidate: &Candidate) -> Option<AgentSession> {
    let file = std::fs::File::open(&candidate.path).ok()?;
    let mut reader = std::io::BufReader::with_capacity(64 * 1024, file);
    let mut line = String::new();
    let mut session_id = candidate
        .path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_string();
    let mut cwd = None;
    let mut initial_prompt = None;
    let mut last_prompt = None;
    let mut last_assistant = None;
    let mut model = None;
    let mut current_tool = None;
    let mut current_preview = None;

    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let Ok(value) = serde_json::from_str::<Value>(line.trim_end()) else {
            continue;
        };
        if value.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if let Some(id) = value.get("sessionId").and_then(Value::as_str).filter(|id| !id.is_empty()) {
            session_id = id.to_string();
        }
        if let Some(value) = value.get("cwd").and_then(Value::as_str).filter(|cwd| !cwd.is_empty()) {
            cwd = Some(decode_hex_escaped_utf8(value));
        }
        if value.get("type").and_then(Value::as_str) == Some("summary") {
            if let Some(summary) = value.get("summary").and_then(Value::as_str) {
                last_assistant = Some(clipped(summary));
            }
            continue;
        }
        let message = value.get("message");
        let role = message
            .and_then(|message| message.get("role"))
            .and_then(Value::as_str)
            .or_else(|| value.get("type").and_then(Value::as_str));
        let content = message.and_then(|message| message.get("content"));
        match role {
            Some("user") => {
                if let Some(prompt) = content.and_then(content_text) {
                    if initial_prompt.is_none() {
                        initial_prompt = Some(prompt.clone());
                    }
                    last_prompt = Some(prompt);
                }
                if content
                    .and_then(Value::as_array)
                    .is_some_and(|items| items.iter().any(|item| item.get("type").and_then(Value::as_str) == Some("tool_result")))
                {
                    current_tool = None;
                    current_preview = None;
                }
            }
            Some("assistant") => {
                if let Some(text) = content.and_then(content_text) {
                    last_assistant = Some(text);
                }
                if let Some(value) = message
                    .and_then(|message| message.get("model"))
                    .and_then(Value::as_str)
                {
                    model = Some(value.to_string());
                }
                if let Some(items) = content.and_then(Value::as_array) {
                    for item in items.iter().filter(|item| item.get("type").and_then(Value::as_str) == Some("tool_use")) {
                        current_tool = item.get("name").and_then(Value::as_str).map(str::to_string);
                        current_preview = tool_preview(item.get("input"));
                    }
                }
            }
            _ => {}
        }
    }

    let cwd = cwd?;
    let workspace = WorkspaceNameResolver::workspace_name(&cwd);
    let summary = last_assistant
        .clone()
        .or_else(|| last_prompt.clone())
        .unwrap_or_else(|| format!("Recovered Claude session in {workspace}."));
    let mut session = restored_session(
        session_id,
        format!("Claude · {workspace}"),
        AgentTool::ClaudeCode,
        SessionPhase::Completed,
        summary,
        timestamp(candidate.modified),
        cwd,
    );
    session.claude_metadata = Some(ClaudeSessionMetadata {
        transcript_path: Some(candidate.path.to_string_lossy().into_owned()),
        initial_user_prompt: initial_prompt,
        last_user_prompt: last_prompt,
        last_assistant_message: last_assistant,
        current_tool,
        current_tool_input_preview: current_preview,
        model,
        ..Default::default()
    });
    Some(session)
}

fn internal_codex(metadata: &Value) -> bool {
    if metadata.get("thread_source").and_then(Value::as_str) == Some("guardian_review") {
        return true;
    }
    metadata
        .get("source")
        .and_then(|source| source.get("subagent"))
        .and_then(|subagent| subagent.get("other"))
        .and_then(Value::as_str)
        == Some("guardian")
}

fn parse_codex(candidate: &Candidate) -> Option<AgentSession> {
    let file = std::fs::File::open(&candidate.path).ok()?;
    let mut reader = std::io::BufReader::with_capacity(64 * 1024, file);
    let mut line = String::new();
    let mut session_id = None;
    let mut cwd = None;
    let mut initial_prompt = None;
    let mut last_prompt = None;
    let mut last_assistant = None;
    let mut current_tool = None;
    let mut current_preview = None;
    let mut phase = SessionPhase::Running;

    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let Ok(value) = serde_json::from_str::<Value>(line.trim_end()) else {
            continue;
        };
        let record_type = value.get("type").and_then(Value::as_str);
        let payload = value.get("payload").unwrap_or(&Value::Null);
        if record_type == Some("session_meta") {
            if internal_codex(payload) {
                return None;
            }
            let originator = payload.get("originator").and_then(Value::as_str).unwrap_or("");
            if matches!(originator, "codex desktop" | "codex_work_desktop") {
                return None;
            }
            session_id = payload.get("id").and_then(Value::as_str).map(str::to_string);
            cwd = payload.get("cwd").and_then(Value::as_str).map(str::to_string);
            continue;
        }
        let payload_type = payload.get("type").and_then(Value::as_str);
        match (record_type, payload_type) {
            (Some("event_msg"), Some("user_message")) => {
                if let Some(prompt) = payload.get("message").and_then(Value::as_str).map(clipped) {
                    if initial_prompt.is_none() {
                        initial_prompt = Some(prompt.clone());
                    }
                    last_prompt = Some(prompt);
                }
            }
            (Some("event_msg"), Some("agent_message")) => {
                last_assistant = payload.get("message").and_then(Value::as_str).map(clipped);
            }
            (Some("response_item"), Some("function_call")) => {
                current_tool = payload.get("name").and_then(Value::as_str).map(str::to_string);
                let arguments = payload.get("arguments").and_then(Value::as_str);
                current_preview = arguments
                    .and_then(|arguments| serde_json::from_str::<Value>(arguments).ok())
                    .and_then(|value| tool_preview(Some(&value)))
                    .or_else(|| arguments.map(clipped));
            }
            (Some("event_msg"), Some("task_complete" | "turn_complete")) => {
                phase = SessionPhase::Completed;
                if let Some(summary) = payload.get("last_agent_message").and_then(Value::as_str) {
                    last_assistant = Some(clipped(summary));
                }
                current_tool = None;
                current_preview = None;
            }
            (Some("event_msg"), Some("turn_aborted")) => {
                phase = SessionPhase::Completed;
                current_tool = None;
                current_preview = None;
            }
            _ => {}
        }
    }

    let session_id = session_id?;
    let cwd = cwd?;
    let workspace = WorkspaceNameResolver::workspace_name(&cwd);
    let summary = last_assistant
        .clone()
        .or_else(|| last_prompt.clone())
        .unwrap_or_else(|| format!("Recovered Codex session in {workspace}."));
    let mut session = restored_session(
        session_id,
        format!("Codex · {workspace}"),
        AgentTool::Codex,
        phase,
        summary,
        timestamp(candidate.modified),
        cwd,
    );
    session.codex_metadata = Some(CodexSessionMetadata {
        transcript_path: Some(candidate.path.to_string_lossy().into_owned()),
        initial_user_prompt: initial_prompt,
        last_user_prompt: last_prompt,
        last_assistant_message: last_assistant,
        current_tool,
        current_command_preview: current_preview,
    });
    Some(session)
}

fn deduplicate(sessions: Vec<AgentSession>) -> Vec<AgentSession> {
    let mut by_id = std::collections::HashMap::new();
    for session in sessions {
        by_id
            .entry(session.id.clone())
            .and_modify(|existing: &mut AgentSession| {
                if session.updated_at > existing.updated_at {
                    *existing = session.clone();
                }
            })
            .or_insert(session);
    }
    let mut sessions: Vec<AgentSession> = by_id.into_values().collect();
    sessions.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
    sessions
}

pub fn discover_claude(root: &Path, now: SystemTime) -> Vec<AgentSession> {
    deduplicate(
        collect_recent(root, false, now)
            .iter()
            .filter_map(parse_claude)
            .collect(),
    )
}

pub fn discover_codex(root: &Path, now: SystemTime) -> Vec<AgentSession> {
    deduplicate(
        collect_recent(root, true, now)
            .iter()
            .filter_map(parse_codex)
            .collect(),
    )
}

pub fn discover_startup_sessions() -> Vec<AgentSession> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let now = SystemTime::now();
    let mut sessions = discover_claude(&home.join(".claude/projects"), now);
    sessions.extend(discover_codex(&home.join(".codex/sessions"), now));
    deduplicate(sessions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("oi-discovery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn claude_streams_large_lines_and_honors_missing_final_newline() {
        let root = temp_root("claude");
        let large = "x".repeat(70 * 1024);
        let content = format!(
            "{{\"type\":\"user\",\"sessionId\":\"claude-one\",\"cwd\":\"/work/repo\",\"message\":{{\"role\":\"user\",\"content\":\"{large}\"}}}}\n{{\"type\":\"assistant\",\"sessionId\":\"claude-one\",\"cwd\":\"/work/repo\",\"message\":{{\"role\":\"assistant\",\"model\":\"test\",\"content\":[{{\"type\":\"text\",\"text\":\"# Done\"}}]}}}}"
        );
        std::fs::write(root.join("session.jsonl"), content).unwrap();
        let sessions = discover_claude(&root, SystemTime::now());
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(sessions.len(), 1);
        let session = &sessions[0];
        assert_eq!(session.id, "claude-one");
        assert_eq!(session.summary, "# Done");
        assert_eq!(session.attachment_state, SessionAttachmentState::Stale);
        assert!(!session.is_hook_managed);
        let metadata = session.claude_metadata.as_ref().unwrap();
        assert_eq!(metadata.initial_user_prompt.as_deref().unwrap().len(), 140);
        assert_eq!(metadata.model.as_deref(), Some("test"));
    }

    #[test]
    fn codex_rollout_tracks_tool_prompt_and_completion() {
        let root = temp_root("codex");
        let content = concat!(
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"codex-one\",\"cwd\":\"/work/repo\",\"originator\":\"codex_cli\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"Check status\"}}\n",
            "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\",\"name\":\"exec_command\",\"arguments\":\"{\\\"cmd\\\":\\\"git status\\\"}\"}}\n",
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"last_agent_message\":\"Verified\"}}"
        );
        std::fs::write(root.join("rollout-one.jsonl"), content).unwrap();
        std::fs::write(
            root.join("rollout-review.jsonl"),
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"review\",\"cwd\":\"/work/repo\",\"thread_source\":\"guardian_review\"}}",
        )
        .unwrap();
        let sessions = discover_codex(&root, SystemTime::now());
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(sessions.len(), 1);
        let session = &sessions[0];
        assert_eq!(session.id, "codex-one");
        assert_eq!(session.phase, SessionPhase::Completed);
        assert_eq!(session.summary, "Verified");
        let metadata = session.codex_metadata.as_ref().unwrap();
        assert_eq!(metadata.last_user_prompt.as_deref(), Some("Check status"));
        assert_eq!(metadata.current_tool, None);
    }

    #[test]
    fn discovery_limits_input_to_forty_recent_files() {
        let root = temp_root("limit");
        for index in 0..45 {
            std::fs::write(
                root.join(format!("rollout-{index}.jsonl")),
                format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{index}\",\"cwd\":\"/work/repo\"}}}}"),
            )
            .unwrap();
        }
        let sessions = discover_codex(&root, SystemTime::now());
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(sessions.len(), 40);
    }
}
