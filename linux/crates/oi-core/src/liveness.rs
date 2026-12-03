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

use crate::events::{AgentSession, AgentTool};
use crate::session::SessionState;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: i32,
    pub comm: String,
    pub cmdline: String,
    pub cwd: Option<PathBuf>,
    pub tty: Option<String>,
}

pub fn parent_pid(pid: i32) -> Option<i32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = stat.rsplit_once(") ")?.1;
    after_comm
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

pub fn scan_processes() -> std::io::Result<Vec<ProcessInfo>> {
    let mut processes = Vec::new();
    for entry in std::fs::read_dir("/proc")? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<i32>().ok())
        else {
            continue;
        };
        let root = entry.path();
        let cmdline = match std::fs::read(root.join("cmdline")) {
            Ok(bytes) if !bytes.is_empty() => bytes
                .split(|byte| *byte == 0)
                .filter(|part| !part.is_empty())
                .map(|part| String::from_utf8_lossy(part).into_owned())
                .collect::<Vec<_>>()
                .join(" "),
            _ => continue,
        };
        let comm = std::fs::read_to_string(root.join("comm"))
            .map(|value| value.trim().to_string())
            .unwrap_or_default();
        let cwd = std::fs::read_link(root.join("cwd")).ok();
        let tty = std::fs::read_link(root.join("fd/0"))
            .ok()
            .map(|path| path.to_string_lossy().into_owned());
        processes.push(ProcessInfo {
            pid,
            comm,
            cmdline,
            cwd,
            tty,
        });
    }
    Ok(processes)
}

fn normalized_tty(tty: &str) -> String {
    if tty.starts_with("pts/") {
        format!("/dev/{tty}")
    } else {
        tty.to_string()
    }
}

fn normalized_cwd(path: &Path) -> &Path {
    path.strip_prefix("file://").unwrap_or(path)
}

fn same_cwd(left: Option<&Path>, right: Option<&Path>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => normalized_cwd(left) == normalized_cwd(right),
        _ => false,
    }
}

fn process_matches_tool(process: &ProcessInfo, tool: AgentTool) -> bool {
    let executable = process
        .cmdline
        .split_whitespace()
        .next()
        .and_then(|value| Path::new(value).file_name())
        .and_then(|value| value.to_str())
        .unwrap_or(&process.comm);
    match tool {
        AgentTool::ClaudeCode => executable == "claude" || process.comm == "claude",
        AgentTool::Codex => executable == "codex" || process.comm == "codex",
        AgentTool::OpenCode => executable == "opencode" || process.comm == "opencode",
        AgentTool::Qoder => executable == "qoder",
        AgentTool::QwenCode => executable == "qwen",
        AgentTool::KimiCli => executable == "kimi",
        _ => false,
    }
}

fn direct_match(process: &ProcessInfo, session: &AgentSession) -> bool {
    process.cmdline.contains(&session.id)
        || session
            .claude_metadata
            .as_ref()
            .and_then(|metadata| metadata.transcript_path.as_deref())
            .is_some_and(|path| !path.is_empty() && process.cmdline.contains(path))
        || session
            .codex_metadata
            .as_ref()
            .and_then(|metadata| metadata.transcript_path.as_deref())
            .is_some_and(|path| !path.is_empty() && process.cmdline.contains(path))
}

fn tty_cwd_match(process: &ProcessInfo, session: &AgentSession) -> bool {
    let Some(target) = session.jump_target.as_ref() else {
        return false;
    };
    let tty_matches = match (process.tty.as_deref(), target.terminal_tty.as_deref()) {
        (Some(left), Some(right)) if !right.is_empty() => {
            normalized_tty(left) == normalized_tty(right)
        }
        _ => false,
    };
    tty_matches
        && same_cwd(
            process.cwd.as_deref(),
            target.working_directory.as_deref().map(Path::new),
        )
}

pub fn live_session_ids(
    state: &SessionState,
    processes: &[ProcessInfo],
    session_pids: &HashMap<String, i32>,
) -> HashSet<String> {
    let sessions: Vec<&AgentSession> = state
        .all_sessions()
        .filter(|session| !session.is_remote && !session.is_session_ended)
        .collect();
    let mut alive = HashSet::new();

    for session in &sessions {
        let Some(pid) = session_pids.get(&session.id) else {
            continue;
        };
        if processes
            .iter()
            .any(|process| process.pid == *pid && process_matches_tool(process, session.tool))
        {
            alive.insert(session.id.clone());
        }
    }

    for process in processes {
        let candidates: Vec<&&AgentSession> = sessions
            .iter()
            .filter(|session| process_matches_tool(process, session.tool))
            .collect();
        let direct: Vec<&&AgentSession> = candidates
            .iter()
            .copied()
            .filter(|session| direct_match(process, session))
            .collect();
        if !direct.is_empty() {
            for session in direct {
                alive.insert(session.id.clone());
            }
            continue;
        }
        let contextual: Vec<&&AgentSession> = candidates
            .iter()
            .copied()
            .filter(|session| tty_cwd_match(process, session))
            .collect();
        if contextual.len() == 1 {
            alive.insert(contextual[0].id.clone());
        }
    }

    if sessions.iter().any(|session| {
        session.tool == AgentTool::OpenCode && !alive.contains(&session.id)
    }) && processes
        .iter()
        .any(|process| process_matches_tool(process, AgentTool::OpenCode))
    {
        for session in sessions
            .iter()
            .filter(|session| session.tool == AgentTool::OpenCode)
        {
            alive.insert(session.id.clone());
        }
    }
    alive
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{JumpTarget, SessionOrigin, SessionPhase, SessionStarted, Timestamp};
    use crate::AgentEvent;

    fn process(comm: &str, cmdline: &str, cwd: &str, tty: &str) -> ProcessInfo {
        ProcessInfo {
            pid: 42,
            comm: comm.into(),
            cmdline: cmdline.into(),
            cwd: Some(PathBuf::from(cwd)),
            tty: Some(tty.into()),
        }
    }

    fn start(state: &mut SessionState, id: &str, tool: AgentTool) {
        let mut target = JumpTarget::new("ghostty", "repo", "pane");
        target.working_directory = Some("/work/repo".into());
        target.terminal_tty = Some("/dev/pts/7".into());
        state.apply(&AgentEvent::SessionStarted(SessionStarted {
            session_id: id.into(),
            title: id.into(),
            tool,
            origin: Some(SessionOrigin::Live),
            initial_phase: SessionPhase::Running,
            summary: "running".into(),
            timestamp: Timestamp::from_millis(1),
            jump_target: Some(target),
            codex_metadata: None,
            claude_metadata: None,
            open_code_metadata: None,
            is_remote: false,
        }));
    }

    #[test]
    fn session_id_match_does_not_keep_other_agent_processes_alive() {
        let mut state = SessionState::new();
        start(&mut state, "one", AgentTool::ClaudeCode);
        start(&mut state, "two", AgentTool::ClaudeCode);
        let processes = vec![process("claude", "claude --resume one", "/elsewhere", "/dev/pts/1")];
        let alive = live_session_ids(&state, &processes, &HashMap::new());
        assert!(alive.contains("one"));
        assert!(!alive.contains("two"));
    }

    #[test]
    fn tty_and_cwd_must_identify_one_session() {
        let mut state = SessionState::new();
        start(&mut state, "one", AgentTool::ClaudeCode);
        let processes = vec![process("claude", "claude", "/work/repo", "/dev/pts/7")];
        assert!(live_session_ids(&state, &processes, &HashMap::new()).contains("one"));
        start(&mut state, "two", AgentTool::ClaudeCode);
        assert!(live_session_ids(&state, &processes, &HashMap::new()).is_empty());
    }

    #[test]
    fn socket_learned_pid_is_a_strong_match_without_tty() {
        let mut state = SessionState::new();
        start(&mut state, "one", AgentTool::ClaudeCode);
        let processes = vec![process("claude", "claude -p task", "/elsewhere", "/dev/null")];
        let pids = HashMap::from([("one".to_string(), 42)]);
        assert!(live_session_ids(&state, &processes, &pids).contains("one"));
    }

    #[test]
    fn opencode_conservatively_survives_ambiguous_process_mapping() {
        let mut state = SessionState::new();
        start(&mut state, "one", AgentTool::OpenCode);
        let processes = vec![process("opencode", "opencode", "/elsewhere", "/dev/pts/1")];
        assert!(live_session_ids(&state, &processes, &HashMap::new()).contains("one"));
    }
}
