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

//! Port of `SessionState.swift` — the pure reducer and single source of truth
//! for island session state.
//!
//! Sprint 1 scope per the build plan: phase transitions and user-action
//! resolution only. Process-liveness aging (`markProcessLiveness`
//! processNotSeenCount ≥ 2 eviction, Pi heartbeat expiry) lands in S6; the
//! fields already exist on [`AgentSession`] so the reducer surface does not
//! change.

use crate::events::{
    natural_cmp, AgentEvent, AgentSession, AgentTool, PermissionResolution, QuestionPromptResponse,
    SessionPhase, SessionAttachmentState, Timestamp,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct SessionState {
    sessions_by_id: HashMap<String, AgentSession>,
}

impl SessionState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sessions sorted by `updatedAt` descending, ties broken by natural title
    /// order (`SessionState.sessions`).
    pub fn sessions(&self) -> Vec<AgentSession> {
        let mut sessions: Vec<AgentSession> = self.sessions_by_id.values().cloned().collect();
        sessions.sort_by(|left, right| {
            match right.updated_at.cmp(&left.updated_at) {
                std::cmp::Ordering::Equal => natural_cmp(&left.title, &right.title),
                other => other,
            }
        });
        sessions
    }

    /// The most recently updated session that needs user attention; a value
    /// copy like Swift's `SessionState.activeActionableSession`.
    pub fn active_actionable_session(&self) -> Option<AgentSession> {
        self.sessions().into_iter().find(|s| s.phase.requires_attention())
    }

    pub fn running_count(&self) -> usize {
        self.sessions_by_id.values().filter(|s| s.phase == SessionPhase::Running).count()
    }

    pub fn attention_count(&self) -> usize {
        self.sessions_by_id.values().filter(|s| s.phase.requires_attention()).count()
    }

    pub fn live_session_count(&self) -> usize {
        self.sessions_by_id.values().filter(|s| s.is_visible_in_island()).count()
    }

    pub fn live_attention_count(&self) -> usize {
        self.sessions_by_id
            .values()
            .filter(|s| s.is_visible_in_island() && s.phase.requires_attention())
            .count()
    }

    pub fn live_running_count(&self) -> usize {
        self.sessions_by_id
            .values()
            .filter(|s| s.is_visible_in_island() && s.phase == SessionPhase::Running)
            .count()
    }

    pub fn completed_count(&self) -> usize {
        self.sessions_by_id.values().filter(|s| s.phase == SessionPhase::Completed).count()
    }

    pub fn session(&self, id: &str) -> Option<&AgentSession> {
        self.sessions_by_id.get(id)
    }

    pub fn all_sessions(&self) -> impl Iterator<Item = &AgentSession> {
        self.sessions_by_id.values()
    }

    pub fn restore_discovered(&mut self, discovered: Vec<AgentSession>) -> usize {
        let mut restored_count = 0;
        for session in discovered {
            if let Some(existing) = self.sessions_by_id.get(&session.id) {
                if existing.phase.requires_attention() || existing.updated_at > session.updated_at {
                    continue;
                }
                let mut merged = session;
                merged.attachment_state = existing.attachment_state;
                merged.is_hook_managed = existing.is_hook_managed;
                merged.is_process_alive = existing.is_process_alive;
                if existing.jump_target.is_some() {
                    merged.jump_target = existing.jump_target.clone();
                }
                self.sessions_by_id.insert(merged.id.clone(), merged);
            } else {
                self.sessions_by_id.insert(session.id.clone(), session);
            }
            restored_count += 1;
        }
        restored_count
    }

    pub fn mark_single_session_alive(&mut self, session_id: &str) {
        let Some(session) = self.sessions_by_id.get_mut(session_id) else {
            return;
        };
        session.is_process_alive = true;
        session.process_not_seen_count = 0;
    }

    /// Two consecutive misses end hook sessions or mark discovered sessions dead.
    pub fn mark_process_liveness(&mut self, alive_session_ids: &HashSet<String>) -> HashSet<String> {
        let mut changed = HashSet::new();
        for (id, session) in &mut self.sessions_by_id {
            if session.is_remote {
                continue;
            }
            if session.is_codex_app_session {
                let alive = alive_session_ids.contains(id);
                if session.is_process_alive != alive {
                    session.is_process_alive = alive;
                    changed.insert(id.clone());
                }
                continue;
            }
            if session.is_hook_managed {
                if session.is_session_ended
                    || matches!(session.tool, AgentTool::Pi | AgentTool::OhMyPi)
                {
                    continue;
                }
                if alive_session_ids.contains(id) {
                    session.process_not_seen_count = 0;
                } else {
                    session.process_not_seen_count += 1;
                    if session.process_not_seen_count >= 2 {
                        session.is_session_ended = true;
                        session.phase = SessionPhase::Completed;
                        changed.insert(id.clone());
                    }
                }
                continue;
            }

            let was_alive = session.is_process_alive;
            if alive_session_ids.contains(id) {
                session.is_process_alive = true;
                session.process_not_seen_count = 0;
            } else {
                session.process_not_seen_count += 1;
                session.is_process_alive = session.process_not_seen_count < 2;
            }
            if was_alive != session.is_process_alive {
                changed.insert(id.clone());
            }
        }
        changed
    }

    pub fn remove_invisible_sessions(&mut self) -> bool {
        let before = self.sessions_by_id.len();
        self.sessions_by_id.retain(|_, session| session.is_visible_in_island());
        before != self.sessions_by_id.len()
    }

    /// The single mutation entry point (`SessionState.apply`).
    pub fn apply(&mut self, event: &AgentEvent) {
        match event {
            AgentEvent::SessionStarted(payload) => {
                let preserved_first_seen_at = self
                    .sessions_by_id
                    .get(&payload.session_id)
                    .map(|session| session.first_seen_at);
                let mut session = AgentSession::new(
                    payload.session_id.clone(),
                    payload.title.clone(),
                    payload.tool,
                    payload.initial_phase,
                    payload.summary.clone(),
                    payload.timestamp,
                );
                session.origin = payload.origin;
                session.attachment_state = SessionAttachmentState::Attached;
                session.first_seen_at = preserved_first_seen_at.unwrap_or(payload.timestamp);
                session.jump_target = payload.jump_target.clone();
                session.codex_metadata = non_empty(payload.codex_metadata.clone());
                session.claude_metadata = non_empty(payload.claude_metadata.clone());
                session.open_code_metadata = non_empty(payload.open_code_metadata.clone());
                session.is_remote = payload.is_remote;
                session.is_hook_managed = payload.origin == Some(crate::events::SessionOrigin::Live);
                // Codex.app sessions use app-level liveness rather than
                // hook-managed polling — classification derives from
                // jumpTarget.terminalApp.
                Self::refresh_codex_app_classification(&mut session);
                session.is_session_ended = false;
                session.is_process_alive = true;
                if payload.tool == AgentTool::Pi || payload.tool == AgentTool::OhMyPi {
                    session.last_heartbeat_at = Some(payload.timestamp);
                    session.heartbeat_reconnect_started_at = None;
                }
                session.process_not_seen_count = 0;
                self.upsert(session);
            }

            AgentEvent::ActivityUpdated(payload) => {
                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };

                let keeps_pending_approval = payload.phase == SessionPhase::Running
                    && session.phase == SessionPhase::WaitingForApproval
                    && session.permission_request.is_some();
                let keeps_pending_question = payload.phase == SessionPhase::Running
                    && session.phase == SessionPhase::WaitingForAnswer
                    && session.question_prompt.is_some();
                let preserves_actionable_state = keeps_pending_approval || keeps_pending_question;

                if !preserves_actionable_state {
                    session.phase = payload.phase;
                    session.summary = payload.summary.clone();
                    if payload.phase != SessionPhase::WaitingForApproval {
                        session.permission_request = None;
                    }
                    if payload.phase != SessionPhase::WaitingForAnswer {
                        session.question_prompt = None;
                    }
                }

                session.updated_at = payload.timestamp;
            }

            AgentEvent::PermissionRequested(payload) => {
                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };
                session.phase = SessionPhase::WaitingForApproval;
                session.summary = payload.request.summary.clone();
                session.permission_request = Some(payload.request.clone());
                session.question_prompt = None;
                session.updated_at = payload.timestamp;
            }

            AgentEvent::QuestionAsked(payload) => {
                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };
                session.phase = SessionPhase::WaitingForAnswer;
                session.summary = payload.prompt.title.clone();
                session.question_prompt = Some(payload.prompt.clone());
                session.permission_request = None;
                session.updated_at = payload.timestamp;
            }

            AgentEvent::SessionCompleted(payload) => {
                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };
                session.phase = SessionPhase::Completed;
                session.summary = payload.summary.clone();
                session.permission_request = None;
                session.question_prompt = None;
                session.updated_at = payload.timestamp;
                if payload.is_session_end == Some(true) {
                    session.is_session_ended = true;
                }
            }

            AgentEvent::JumpTargetUpdated(payload) => {
                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };
                session.jump_target = Some(payload.jump_target.clone());
                session.updated_at = payload.timestamp;
                Self::refresh_codex_app_classification(session);
            }

            AgentEvent::SessionMetadataUpdated(payload) => {
                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };
                session.codex_metadata =
                    if payload.codex_metadata.is_empty() { None } else { Some(payload.codex_metadata.clone()) };
                session.updated_at = payload.timestamp;
            }

            AgentEvent::ClaudeSessionMetadataUpdated(payload) => {
                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };
                session.claude_metadata = if payload.claude_metadata.is_empty() {
                    None
                } else {
                    Some(payload.claude_metadata.clone())
                };
                session.updated_at = payload.timestamp;
            }

            AgentEvent::OpenCodeSessionMetadataUpdated(payload) => {
                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };
                session.open_code_metadata = if payload.open_code_metadata.is_empty() {
                    None
                } else {
                    Some(payload.open_code_metadata.clone())
                };
                session.updated_at = payload.timestamp;
            }

            AgentEvent::SessionHeartbeat(payload) => {
                if !self.sessions_by_id.contains_key(&payload.session_id) {
                    // Recovery path: heartbeat for a session the bridge has
                    // never seen (Pi extension reconnect after app restart).
                    if let Some(recovery) = &payload.recovery_session {
                        self.apply(&AgentEvent::SessionStarted(recovery.clone()));
                        self.apply(event);
                    }
                    return;
                }

                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };
                let is_pi_family = session.tool == AgentTool::Pi || session.tool == AgentTool::OhMyPi;
                if !is_pi_family || session.is_session_ended {
                    return;
                }
                session.is_hook_managed = true;
                session.is_process_alive = true;
                session.process_not_seen_count = 0;
                session.last_heartbeat_at = Some(payload.timestamp);
                session.heartbeat_reconnect_started_at = None;
            }

            AgentEvent::ActionableStateResolved(payload) => {
                let Some(session) = self.sessions_by_id.get_mut(&payload.session_id) else {
                    return;
                };
                if session.phase != SessionPhase::WaitingForApproval
                    && session.phase != SessionPhase::WaitingForAnswer
                {
                    return;
                }
                session.phase = SessionPhase::Running;
                session.summary = payload.summary.clone();
                session.permission_request = None;
                session.question_prompt = None;
                session.updated_at = payload.timestamp;
            }
        }
    }

    /// Applies every event in order and returns the mutated state (fluent
    /// helper for callers that own an immutable value).
    pub fn applied(mut self, event: &AgentEvent) -> Self {
        self.apply(event);
        self
    }

    /// Port of `resolvePermission`: the UI's Deny / Allow Once buttons.
    pub fn resolve_permission(
        &mut self,
        session_id: &str,
        resolution: &PermissionResolution,
        at: Timestamp,
    ) {
        let Some(session) = self.sessions_by_id.get_mut(session_id) else {
            return;
        };

        session.permission_request = None;
        session.updated_at = at;

        if resolution.is_approved() {
            session.phase = SessionPhase::Running;
            session.summary = match session.tool {
                AgentTool::ClaudeCode
                | AgentTool::GeminiCli
                | AgentTool::Qoder
                | AgentTool::QwenCode
                | AgentTool::Factory
                | AgentTool::Codebuddy
                | AgentTool::KimiCli
                | AgentTool::Zcode => format!(
                    "Permission approved. {} continued the tool.",
                    session.tool.display_name()
                ),
                AgentTool::OpenCode => {
                    "Permission approved. OpenCode continued the tool.".to_string()
                }
                _ => "Permission approved. Agent resumed work.".to_string(),
            };
        } else {
            session.phase = SessionPhase::Completed;
            session.summary = match session.tool {
                AgentTool::ClaudeCode
                | AgentTool::GeminiCli
                | AgentTool::Qoder
                | AgentTool::QwenCode
                | AgentTool::Factory
                | AgentTool::Codebuddy
                | AgentTool::KimiCli
                | AgentTool::Zcode
                | AgentTool::OpenCode => "Permission denied in Open Island.".to_string(),
                _ => "Permission denied. Review the session in the terminal.".to_string(),
            };
        }
    }

    /// Port of `answerQuestion`.
    pub fn answer_question(
        &mut self,
        session_id: &str,
        response: &QuestionPromptResponse,
        at: Timestamp,
    ) {
        let Some(session) = self.sessions_by_id.get_mut(session_id) else {
            return;
        };

        session.question_prompt = None;
        session.phase = SessionPhase::Running;
        let summary = response.display_summary();
        session.summary = if summary.is_empty() {
            "Answered the question.".to_string()
        } else {
            format!("Answered: {summary}")
        };
        session.updated_at = at;
    }

    /// Upgrade `isCodexAppSession` when the jump target identifies a
    /// Codex.app session. Never downgrades.
    fn refresh_codex_app_classification(session: &mut AgentSession) {
        if session.jump_target.as_ref().map(|t| t.terminal_app.as_str()) == Some("Codex.app") {
            session.is_codex_app_session = true;
            session.is_hook_managed = false;
        }
    }

    fn upsert(&mut self, session: AgentSession) {
        self.sessions_by_id.insert(session.id.clone(), session);
    }
}

fn non_empty<T>(value: Option<T>) -> Option<T>
where
    T: IsEmpty,
{
    match value {
        Some(value) if value.is_empty_metadata() => None,
        other => other,
    }
}

/// Shape adapter for the `metadata?.isEmpty == true ? nil : metadata` idiom.
trait IsEmpty {
    fn is_empty_metadata(&self) -> bool;
}

impl IsEmpty for crate::events::CodexSessionMetadata {
    fn is_empty_metadata(&self) -> bool {
        self.is_empty()
    }
}

impl IsEmpty for crate::events::ClaudeSessionMetadata {
    fn is_empty_metadata(&self) -> bool {
        self.is_empty()
    }
}

impl IsEmpty for crate::events::OpenCodeSessionMetadata {
    fn is_empty_metadata(&self) -> bool {
        self.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{
        ActionableStateResolved, PermissionRequested, QuestionAsked, SessionActivityUpdated,
        SessionCompleted, SessionStarted,
    };

    fn started(id: &str, timestamp: i64) -> AgentEvent {
        AgentEvent::SessionStarted(SessionStarted {
            session_id: id.into(),
            title: "Codex · repo".into(),
            tool: AgentTool::Codex,
            origin: Some(crate::events::SessionOrigin::Live),
            initial_phase: SessionPhase::Running,
            summary: "Booting up".into(),
            timestamp: Timestamp::from_millis(timestamp),
            jump_target: None,
            codex_metadata: None,
            claude_metadata: None,
            open_code_metadata: None,
            is_remote: false,
        })
    }

    fn permission_requested(id: &str, timestamp: i64) -> AgentEvent {
        AgentEvent::PermissionRequested(PermissionRequested {
            session_id: id.into(),
            request: crate::events::PermissionRequest::new(
                "Edit file",
                "Wants to edit middleware",
                "src/auth/middleware.ts",
            ),
            timestamp: Timestamp::from_millis(timestamp),
        })
    }

    /// SessionStateTests.appliesPermissionAndQuestionEventsToExistingSessions
    #[test]
    fn applies_permission_and_question_events_to_existing_sessions() {
        let mut state = SessionState::new();
        state.apply(&started("session-1", 1_000));

        state.apply(&permission_requested("session-1", 1_005));
        assert_eq!(state.attention_count(), 1);
        let actionable = state.active_actionable_session().unwrap();
        assert_eq!(actionable.phase, SessionPhase::WaitingForApproval);
        assert_eq!(
            actionable.permission_request.as_ref().unwrap().affected_path,
            "src/auth/middleware.ts"
        );

        state.apply(&AgentEvent::QuestionAsked(QuestionAsked {
            session_id: "session-1".into(),
            prompt: crate::events::QuestionPrompt::with_options(
                "Which environment?",
                vec!["Production".into(), "Staging".into()],
            ),
            timestamp: Timestamp::from_millis(1_010),
        }));

        let actionable = state.active_actionable_session().unwrap();
        assert_eq!(actionable.phase, SessionPhase::WaitingForAnswer);
        assert_eq!(
            actionable.question_prompt.as_ref().unwrap().options,
            vec!["Production".to_string(), "Staging".to_string()]
        );
        assert!(actionable.permission_request.is_none());
    }

    /// SessionStateTests.keepsQuestionStateWhileIncidentalRunningUpdatesArrive
    #[test]
    fn keeps_question_state_while_incidental_running_updates_arrive() {
        let mut state = SessionState::new();
        state.apply(&AgentEvent::SessionStarted(SessionStarted {
            session_id: "claude-question".into(),
            title: "Claude · repo".into(),
            tool: AgentTool::ClaudeCode,
            origin: Some(crate::events::SessionOrigin::Live),
            initial_phase: SessionPhase::WaitingForAnswer,
            summary: "Which environment?".into(),
            timestamp: Timestamp::from_millis(2_500),
            jump_target: None,
            codex_metadata: None,
            claude_metadata: None,
            open_code_metadata: None,
            is_remote: false,
        }));
        state.apply(&AgentEvent::QuestionAsked(QuestionAsked {
            session_id: "claude-question".into(),
            prompt: crate::events::QuestionPrompt::with_questions(
                "Which environment?",
                vec![crate::events::QuestionPromptItem {
                    question: "Which environment?".into(),
                    header: "Env".into(),
                    multi_select: false,
                    options: vec![
                        crate::events::QuestionOption::new("Production", ""),
                        crate::events::QuestionOption::new("Staging", ""),
                    ],
                }],
            ),
            timestamp: Timestamp::from_millis(2_500),
        }));

        state.apply(&AgentEvent::ActivityUpdated(SessionActivityUpdated {
            session_id: "claude-question".into(),
            summary: "Claude is still waiting for your answer.".into(),
            phase: SessionPhase::Running,
            timestamp: Timestamp::from_millis(2_505),
        }));

        let session = state.session("claude-question").unwrap();
        assert_eq!(session.phase, SessionPhase::WaitingForAnswer);
        assert_eq!(session.summary, "Which environment?");
        assert_eq!(
            session.question_prompt.as_ref().unwrap().title,
            "Which environment?"
        );
    }

    /// SessionStateTests.actionableStateResolvedClearsWaitingForApproval and
    /// ...IsNoOpWhenAlreadyRunning
    #[test]
    fn actionable_state_resolved_clears_waiting_states_only() {
        let mut state = SessionState::new();
        state.apply(&started("claude-approval", 5_000));
        state.apply(&permission_requested("claude-approval", 5_001));
        state.apply(&started("claude-running", 6_000));

        state.apply(&AgentEvent::ActionableStateResolved(ActionableStateResolved {
            session_id: "claude-approval".into(),
            summary: "Approval was handled outside Open Island.".into(),
            timestamp: Timestamp::from_millis(5_010),
        }));
        state.apply(&AgentEvent::ActionableStateResolved(ActionableStateResolved {
            session_id: "claude-running".into(),
            summary: "Should not change anything.".into(),
            timestamp: Timestamp::from_millis(6_010),
        }));

        let approval = state.session("claude-approval").unwrap();
        assert_eq!(approval.phase, SessionPhase::Running);
        assert!(approval.permission_request.is_none());
        assert_eq!(approval.summary, "Approval was handled outside Open Island.");

        let running = state.session("claude-running").unwrap();
        assert_eq!(running.phase, SessionPhase::Running);
        assert_eq!(running.summary, "Booting up"); // started summary, untouched
    }

    /// SessionStateTests.resolvesUserActionsAndKeepsSessionsSortedByRecency
    #[test]
    fn resolves_user_actions_and_keeps_sessions_sorted_by_recency() {
        let mut state = SessionState::new();
        let mut older = AgentSession::new(
            "older",
            "Older session",
            AgentTool::ClaudeCode,
            SessionPhase::Running,
            "Working",
            Timestamp::from_millis(2_000),
        );
        let mut newer = AgentSession::new(
            "newer",
            "Newer session",
            AgentTool::Codex,
            SessionPhase::WaitingForApproval,
            "Needs approval",
            Timestamp::from_millis(2_005),
        );
        newer.permission_request = Some(crate::events::PermissionRequest::new(
            "Edit users.ts",
            "Needs access",
            "src/routes/users.ts",
        ));
        older.attachment_state = crate::events::SessionAttachmentState::Attached;
        newer.attachment_state = crate::events::SessionAttachmentState::Attached;
        state.apply(&AgentEvent::SessionStarted(rebuild_started(&older)));
        state.apply(&AgentEvent::SessionStarted(rebuild_started(&newer)));

        // Sanity: newer (waiting) sorts first.
        assert_eq!(state.sessions()[0].id, "newer");

        state.resolve_permission("newer", &PermissionResolution::allow_once(), Timestamp::from_millis(2_020));
        assert_eq!(state.sessions()[0].id, "newer");
        assert_eq!(state.sessions()[0].phase, SessionPhase::Running);
        assert!(state.sessions()[0].permission_request.is_none());

        state.answer_question(
            "older",
            &QuestionPromptResponse::from_answer("Production"),
            Timestamp::from_millis(2_025),
        );
        assert_eq!(state.sessions()[0].id, "older");
        assert_eq!(state.sessions()[0].summary, "Answered: Production");
    }

    /// SessionStateTests.firstSeenAtIsWrittenOnceAndPreservedAcrossSubsequentEvents
    #[test]
    fn first_seen_at_is_written_once_and_preserved() {
        let mut state = SessionState::new();
        state.apply(&started("session-1", 3_000));
        assert_eq!(state.session("session-1").unwrap().first_seen_at, Timestamp::from_millis(3_000));

        state.apply(&AgentEvent::ActivityUpdated(SessionActivityUpdated {
            session_id: "session-1".into(),
            summary: "Working".into(),
            phase: SessionPhase::Running,
            timestamp: Timestamp::from_millis(3_100),
        }));
        assert_eq!(state.session("session-1").unwrap().first_seen_at, Timestamp::from_millis(3_000));

        // A restart of the same session id keeps the original firstSeenAt.
        state.apply(&started("session-1", 3_200));
        assert_eq!(state.session("session-1").unwrap().first_seen_at, Timestamp::from_millis(3_000));
    }

    /// sessionCompleted with isSessionEnd marks the session ended (Claude
    /// SessionEnd path); plain Stop keeps it hook-visible.
    #[test]
    fn session_end_flag_distinguishes_teardown_from_turn_completion() {
        let mut state = SessionState::new();
        state.apply(&started("claude-turn", 4_000));
        state.apply(&AgentEvent::SessionCompleted(SessionCompleted {
            session_id: "claude-turn".into(),
            summary: "OK".into(),
            timestamp: Timestamp::from_millis(4_010),
            is_interrupt: None,
            is_session_end: None,
        }));
        assert!(state.session("claude-turn").unwrap().is_visible_in_island());

        state.apply(&AgentEvent::SessionCompleted(SessionCompleted {
            session_id: "claude-turn".into(),
            summary: "session over".into(),
            timestamp: Timestamp::from_millis(4_020),
            is_interrupt: Some(true),
            is_session_end: Some(true),
        }));
        let session = state.session("claude-turn").unwrap();
        assert!(session.is_session_ended);
        assert!(!session.is_visible_in_island());
    }

    #[test]
    fn process_liveness_requires_two_consecutive_misses() {
        let mut state = SessionState::new();
        state.apply(&started("claude-liveness", 4_000));
        let alive = HashSet::new();
        assert!(state.mark_process_liveness(&alive).is_empty());
        let session = state.session("claude-liveness").unwrap();
        assert_eq!(session.process_not_seen_count, 1);
        assert!(session.is_visible_in_island());

        assert!(state.mark_process_liveness(&alive).contains("claude-liveness"));
        let session = state.session("claude-liveness").unwrap();
        assert_eq!(session.process_not_seen_count, 2);
        assert!(session.is_session_ended);
        assert!(!session.is_visible_in_island());
        assert!(state.remove_invisible_sessions());
        assert!(state.session("claude-liveness").is_none());
    }

    #[test]
    fn hook_event_revives_a_session_after_the_first_miss() {
        let mut state = SessionState::new();
        state.apply(&started("claude-liveness", 4_000));
        state.mark_process_liveness(&HashSet::new());
        state.mark_single_session_alive("claude-liveness");
        state.mark_process_liveness(&HashSet::new());
        assert_eq!(state.session("claude-liveness").unwrap().process_not_seen_count, 1);
        assert!(!state.session("claude-liveness").unwrap().is_session_ended);
    }

    fn rebuild_started(session: &AgentSession) -> SessionStarted {
        SessionStarted {
            session_id: session.id.clone(),
            title: session.title.clone(),
            tool: session.tool,
            origin: Some(crate::events::SessionOrigin::Live),
            initial_phase: session.phase,
            summary: session.summary.clone(),
            timestamp: session.updated_at,
            jump_target: None,
            codex_metadata: None,
            claude_metadata: None,
            open_code_metadata: None,
            is_remote: false,
        }
    }
}
