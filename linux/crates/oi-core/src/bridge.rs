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

//! Port of the `BridgeServer.swift` translation layer (payload → AgentEvent)
//! and the pending-approval state machine, decoupled from any socket loop.
//!
//! `BridgeCore` is the shared brain: `oi-bridge-dump` drives it today and the
//! Tauri app drives it in S2+. Callers route one command envelope in and get
//! [`BridgeActions`] out: responses addressed to specific clients (the
//! requesting observer/hook, plus the blocked hook when an approval resolves)
//! and events to broadcast to every registered observer. Connection lifecycle
//! is the caller's concern; [`BridgeCore::handle_disconnect`] mirrors Swift's
//! cleanup of pending interactions owned by a dropped hook connection.
//!
//! Timeout semantics (`docs/hooks.md` "Timeout Policy", identical tiers):
//! - The blocking wait lives in the hook CLI's socket receive timeout
//!   (45 s / 1 h codex / 24 h claude) — the CLI fails open when it fires.
//! - Server-side, pending approvals/interactions are keyed by session id and
//!   released when the owning client disconnects (`handle_disconnect`), which
//!   is exactly what happens when a hook client times out or dies.

use crate::events::{
    AgentEvent, ActionableStateResolved, ClaudeSessionMetadataUpdated, ClaudeSubagentInfo,
    CodexSessionMetadataUpdated, JumpTarget, JumpTargetUpdated, OpenCodeSessionMetadataUpdated,
    PermissionRequested, QuestionAsked, SessionActivityUpdated, SessionCompleted, SessionPhase,
    SessionStarted, Timestamp,
};
use crate::payloads::{
    ClaudeHookDirective, ClaudeHookEventName, ClaudeHookPayload, ClaudePermissionRequestDecision,
    CodexHookDirective, CodexHookEventName, CodexHookPayload,
    CodexPermissionDecision, OpenCodeHookDirective, OpenCodeHookEventName, OpenCodeHookPayload,
};
use crate::session::SessionState;
use crate::transport::{BridgeCommand, BridgeResponse};
use std::collections::HashMap;

/// Opaque client handle owned by the socket loop. The numeric id is only read
/// by the socket loops in downstream crates (oi-bridge-dump, future daemon);
/// inside `oi-core` handles are compared opaquely.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClientId(#[allow(dead_code)] pub u64);

/// What a command handling step produced.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BridgeActions {
    /// Responses addressed to specific clients (requester and/or the blocked
    /// hook client whose approval just resolved).
    pub responses: Vec<(ClientId, BridgeResponse)>,
    /// Events broadcast to every registered observer.
    pub broadcast: Vec<AgentEvent>,
    /// The requester's response, pinned to its client in `finalize` so call
    /// sites can chain `.reply_to(...)` before it.
    requester_response: Option<BridgeResponse>,
}

impl BridgeActions {
    /// Broadcast-only action set; chain `.with_response(...)` /
    /// `.reply_to(...)` before `.finalize(requester)`.
    fn new(broadcast: Vec<AgentEvent>) -> Self {
        Self {
            responses: Vec::new(),
            broadcast,
            requester_response: None,
        }
    }

    fn with_response(mut self, response: BridgeResponse) -> Self {
        self.requester_response = Some(response);
        self
    }

    #[allow(dead_code)]
    fn with_event(mut self, event: AgentEvent) -> Self {
        self.broadcast.push(event);
        self
    }

    fn reply_to(mut self, client: ClientId, response: BridgeResponse) -> Self {
        self.responses.push((client, response));
        self
    }

    fn finalize(mut self, requester: ClientId) -> Self {
        if let Some(response) = self.requester_response.take() {
            self.responses.push((requester, response));
        }
        self
    }
}

#[derive(Clone, Debug)]
struct PendingApproval {
    client: ClientId,
    hook_event_name: CodexHookEventName,
}

#[derive(Clone, Debug)]
enum PendingClaudeKind {
    Permission(ClaudeHookPayload),
    Question(ClaudeHookPayload, crate::events::QuestionPrompt),
}

#[derive(Clone, Debug)]
struct PendingClaudeInteraction {
    client: ClientId,
    kind: PendingClaudeKind,
}

#[derive(Clone, Debug)]
struct PendingOpenCodeInteraction {
    client: ClientId,
    kind: OpenCodePendingKind,
}

#[derive(Clone, Debug)]
enum OpenCodePendingKind {
    /// Boxed: the payload dwarfs the unit `Question` variant
    /// (clippy::large_enum_variant); pending records live until resolution.
    Permission(Box<OpenCodeHookPayload>),
    Question,
}

#[derive(Clone, Debug)]
struct PendingClaudeToolContext {
    session_id: String,
    tool_use_id: Option<String>,
}

/// Translation layer + approval state machine.
pub struct BridgeCore {
    /// Server-local working state: sessions emitted by this server. (Swift
    /// keeps both a push-snapshot and a local working copy; on Linux the app
    /// reducer IS this state.)
    pub state: SessionState,
    pending_approvals: HashMap<String, PendingApproval>,
    pending_claude_interactions: HashMap<String, PendingClaudeInteraction>,
    pending_opencode_interactions: HashMap<String, PendingOpenCodeInteraction>,
    pending_claude_tool_contexts: HashMap<String, PendingClaudeToolContext>,
    /// Caches an Agent tool description from preToolUse for subagentStart.
    pending_agent_descriptions: HashMap<String, String>,
    /// Events emitted during the command step in flight. Swift's `emit`
    /// applies the event to localState AND broadcasts it to every observer —
    /// including the events raised by the ensure/synchronize helpers — so
    /// every `emit` lands here and the handling step drains the log into its
    /// [`BridgeActions::broadcast`].
    step_broadcast: Vec<AgentEvent>,
}

impl Default for BridgeCore {
    fn default() -> Self {
        Self::new()
    }
}

impl BridgeCore {
    pub fn new() -> Self {
        Self {
            state: SessionState::new(),
            pending_approvals: HashMap::new(),
            pending_claude_interactions: HashMap::new(),
            pending_opencode_interactions: HashMap::new(),
            pending_claude_tool_contexts: HashMap::new(),
            pending_agent_descriptions: HashMap::new(),
            step_broadcast: Vec::new(),
        }
    }

    // ------------------------------------------------------------------
    // Command dispatch
    // ------------------------------------------------------------------

    pub fn handle_command(
        &mut self,
        from: ClientId,
        command: BridgeCommand,
        now: Timestamp,
    ) -> BridgeActions {
        // One command step = one broadcast log; anything left over from a
        // previous step that forgot to drain is dropped here.
        self.step_broadcast.clear();
        match command {
            BridgeCommand::RegisterClient(_) => BridgeActions::default()
                .with_response(BridgeResponse::Acknowledged)
                .finalize(from),
            BridgeCommand::RequestQuestion { session_id, prompt } => {
                self.handle_request_question(from, &session_id, prompt, now)
            }
            BridgeCommand::ResolvePermission { session_id, resolution } => {
                self.handle_resolve_permission(from, &session_id, &resolution, now)
            }
            BridgeCommand::AnswerQuestion { session_id, response } => {
                self.handle_answer_question(from, &session_id, &response, now)
            }
            BridgeCommand::ProcessCodexHook(payload) => {
                self.handle_codex_hook(from, &payload, now)
            }
            BridgeCommand::ProcessClaudeHook(payload) => {
                self.handle_claude_hook(from, &payload, now)
            }
            BridgeCommand::ProcessOpenCodeHook(payload) => {
                self.handle_opencode_hook(from, &payload, now)
            }
        }
    }

    /// A connection dropped: release every pending approval/interaction owned
    /// by that client (`removeClients` cleanup at BridgeServer.swift:3377).
    /// No events are emitted, matching the reference.
    pub fn handle_disconnect(&mut self, client: ClientId) {
        self.pending_approvals.retain(|_, pending| pending.client != client);
        self.pending_claude_interactions
            .retain(|_, pending| pending.client != client);
        self.pending_opencode_interactions
            .retain(|_, pending| pending.client != client);
    }

    fn has_session(&self, session_id: &str) -> bool {
        self.state.session(session_id).is_some()
    }

    /// Port of `BridgeServer.emit`: apply to the working state and queue the
    /// event for broadcast (`localState.apply(event); broadcast([.event(event)])`).
    fn emit(&mut self, event: AgentEvent) {
        self.state.apply(&event);
        self.state.mark_single_session_alive(event.session_id());
        self.step_broadcast.push(event);
    }

    /// Takes every event emitted so far in this command step, in emission
    /// order — the broadcast payload for the step's [`BridgeActions`].
    fn drain_broadcast(&mut self) -> Vec<AgentEvent> {
        std::mem::take(&mut self.step_broadcast)
    }

    // ------------------------------------------------------------------
    // Shared commands
    // ------------------------------------------------------------------

    fn handle_request_question(
        &mut self,
        from: ClientId,
        session_id: &str,
        prompt: crate::events::QuestionPrompt,
        now: Timestamp,
    ) -> BridgeActions {
        if !self.has_session(session_id) {
            return BridgeActions::default()
                .with_response(BridgeResponse::Acknowledged)
                .finalize(from);
        }

        let event = AgentEvent::QuestionAsked(QuestionAsked {
            session_id: session_id.to_string(),
            prompt,
            timestamp: now,
        });
        self.emit(event);
        let broadcast = self.drain_broadcast();
        BridgeActions::new(broadcast)
            .with_response(BridgeResponse::Acknowledged)
            .finalize(from)
    }

    /// Port of the `.resolvePermission` case: claude interactions first, then
    /// opencode, then codex pendingApprovals.
    fn handle_resolve_permission(
        &mut self,
        from: ClientId,
        session_id: &str,
        resolution: &crate::events::PermissionResolution,
        now: Timestamp,
    ) -> BridgeActions {
        if self.pending_claude_interactions.contains_key(session_id) {
            let mut actions = self.resolve_pending_claude_interaction(session_id, resolution, now);
            actions = actions.with_response(BridgeResponse::Acknowledged);
            return actions.finalize(from);
        }

        if self.pending_opencode_interactions.contains_key(session_id) {
            let mut actions = self.resolve_pending_opencode_interaction(session_id, resolution, now);
            actions = actions.with_response(BridgeResponse::Acknowledged);
            return actions.finalize(from);
        }

        if let Some(pending) = self.pending_approvals.remove(session_id) {
            let approved_summary = if pending.hook_event_name == CodexHookEventName::PermissionRequest {
                "Permission approved. Codex continued the tool."
            } else {
                "Permission approved. Codex continued the command."
            };
            let denied_summary = resolution
                .deny_message()
                .unwrap_or("Permission denied in Open Island.")
                .to_string();

            self.state.resolve_permission(session_id, resolution, now);
            let event = if resolution.is_approved() {
                AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: session_id.to_string(),
                    summary: approved_summary.to_string(),
                    phase: SessionPhase::Running,
                    timestamp: now,
                })
            } else {
                AgentEvent::SessionCompleted(SessionCompleted {
                    session_id: session_id.to_string(),
                    summary: denied_summary,
                    timestamp: now,
                    is_interrupt: None,
                    is_session_end: None,
                })
            };
            self.emit(event);
            let broadcast = self.drain_broadcast();

            let directive_response = codex_directive_for(&pending.hook_event_name, resolution);
            return BridgeActions::new(broadcast)
                .reply_to(pending.client, directive_response)
                .with_response(BridgeResponse::Acknowledged)
                .finalize(from);
        }

        // Nothing pending: surface the no-op so the UI can drop its card.
        let event = AgentEvent::ActionableStateResolved(ActionableStateResolved {
            session_id: session_id.to_string(),
            summary: "Permission request is no longer active.".to_string(),
            timestamp: now,
        });
        self.emit(event);
        let broadcast = self.drain_broadcast();
        BridgeActions::new(broadcast)
            .with_response(BridgeResponse::Acknowledged)
            .finalize(from)
    }

    fn handle_answer_question(
        &mut self,
        from: ClientId,
        session_id: &str,
        response: &crate::events::QuestionPromptResponse,
        now: Timestamp,
    ) -> BridgeActions {
        if self.pending_claude_interactions.contains_key(session_id) {
            let mut actions = self.resolve_pending_claude_question(session_id, response, now);
            actions = actions.with_response(BridgeResponse::Acknowledged);
            return actions.finalize(from);
        }

        if self.pending_opencode_interactions.contains_key(session_id) {
            let mut actions = self.resolve_pending_opencode_question(session_id, response, now);
            actions = actions.with_response(BridgeResponse::Acknowledged);
            return actions.finalize(from);
        }

        let summary = {
            let display = response.display_summary();
            if display.is_empty() {
                "Answered the question.".to_string()
            } else {
                format!("Answered: {display}")
            }
        };
        let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
            session_id: session_id.to_string(),
            summary,
            phase: SessionPhase::Running,
            timestamp: now,
        });
        self.emit(event);
        let broadcast = self.drain_broadcast();
        BridgeActions::new(broadcast)
            .with_response(BridgeResponse::Acknowledged)
            .finalize(from)
    }

    // ------------------------------------------------------------------
    // Codex
    // ------------------------------------------------------------------

    fn handle_codex_hook(
        &mut self,
        from: ClientId,
        payload: &CodexHookPayload,
        now: Timestamp,
    ) -> BridgeActions {
        // Codex.app internal invocations (title generation etc.) fire hooks
        // but have no transcript file — ephemeral API calls, not sessions.
        if payload.terminal_app.as_deref() == Some("Codex.app")
            && payload.transcript_path.as_deref().unwrap_or("").is_empty()
        {
            return BridgeActions::default()
                .with_response(BridgeResponse::Acknowledged)
                .finalize(from);
        }

        match payload.hook_event_name {
            CodexHookEventName::SessionStart => {
                let event = AgentEvent::SessionStarted(SessionStarted {
                    session_id: payload.session_id.clone(),
                    title: payload.session_title(),
                    tool: crate::events::AgentTool::Codex,
                    origin: Some(crate::events::SessionOrigin::Live),
                    // Swift omits initialPhase here — defaults to .running.
                    initial_phase: SessionPhase::Running,
                    summary: payload.implicit_start_summary(),
                    timestamp: now,
                    jump_target: Some(payload.default_jump_target()),
                    codex_metadata: empty_to_none(payload.default_codex_metadata()),
                    claude_metadata: None,
                    open_code_metadata: None,
                    is_remote: false,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            CodexHookEventName::UserPromptSubmit => {
                self.ensure_codex_session_exists(payload, now);
                self.synchronize_codex_jump_target(payload, now);
                self.synchronize_codex_metadata(payload, now);
                let prompt = payload
                    .prompt
                    .clone()
                    .or_else(|| payload.prompt_preview())
                    .unwrap_or_else(|| "User submitted a prompt to Codex.".to_string());
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary: format!("Prompt: {prompt}"),
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            CodexHookEventName::PreToolUse => {
                self.ensure_codex_session_exists(payload, now);
                self.synchronize_codex_jump_target(payload, now);
                self.synchronize_codex_metadata(payload, now);

                let command = payload
                    .command_preview()
                    .unwrap_or_else(|| "Bash command".to_string());

                let event = AgentEvent::PermissionRequested(PermissionRequested {
                    session_id: payload.session_id.clone(),
                    request: crate::events::PermissionRequest {
                        title: "Run Bash command".to_string(),
                        summary: "Codex wants to run a shell command.".to_string(),
                        affected_path: payload.command_text().unwrap_or(&command).to_string(),
                        ..crate::events::PermissionRequest::new(
                            "Run Bash command",
                            "Codex wants to run a shell command.",
                            payload.command_text().unwrap_or(&command),
                        )
                    },
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();

                // No response is sent: the hook client stays blocked until the
                // approval resolves (deny → legacy block directive).
                self.pending_approvals.insert(
                    payload.session_id.clone(),
                    PendingApproval {
                        client: from,
                        hook_event_name: CodexHookEventName::PreToolUse,
                    },
                );
                BridgeActions::new(broadcast).finalize(from)
            }

            CodexHookEventName::PermissionRequest => {
                self.ensure_codex_session_exists(payload, now);
                self.synchronize_codex_jump_target(payload, now);
                self.synchronize_codex_metadata(payload, now);

                let event = AgentEvent::PermissionRequested(PermissionRequested {
                    session_id: payload.session_id.clone(),
                    request: crate::events::PermissionRequest {
                        title: payload.permission_request_title(),
                        summary: payload.permission_request_summary(),
                        affected_path: payload.permission_request_affected_path(),
                        ..crate::events::PermissionRequest::new(
                            payload.permission_request_title(),
                            payload.permission_request_summary(),
                            payload.permission_request_affected_path(),
                        )
                    }
                    .with_tool_fields(payload.tool_name.clone(), payload.tool_use_id.clone()),
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();

                self.pending_approvals.insert(
                    payload.session_id.clone(),
                    PendingApproval {
                        client: from,
                        hook_event_name: CodexHookEventName::PermissionRequest,
                    },
                );
                BridgeActions::new(broadcast).finalize(from)
            }

            CodexHookEventName::PostToolUse => {
                self.ensure_codex_session_exists(payload, now);
                self.synchronize_codex_jump_target(payload, now);
                self.synchronize_codex_metadata(payload, now);
                let command = payload
                    .command_preview()
                    .unwrap_or_else(|| "Bash command".to_string());
                let summary = match payload.tool_response_preview() {
                    Some(response_preview) => {
                        format!("Bash finished: {command} · {response_preview}")
                    }
                    None => format!("Bash finished: {command}"),
                };
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            CodexHookEventName::Stop => {
                self.ensure_codex_session_exists(payload, now);
                self.synchronize_codex_jump_target(payload, now);
                self.synchronize_codex_metadata(payload, now);
                let summary = payload
                    .last_assistant_message
                    .clone()
                    .or_else(|| payload.assistant_message_preview())
                    .unwrap_or_else(|| "Codex completed the turn.".to_string());
                let event = AgentEvent::SessionCompleted(SessionCompleted {
                    session_id: payload.session_id.clone(),
                    summary,
                    timestamp: now,
                    is_interrupt: None,
                    is_session_end: None,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }
        }
    }

    // ------------------------------------------------------------------
    // Claude
    // ------------------------------------------------------------------

    fn handle_claude_hook(
        &mut self,
        from: ClientId,
        payload: &ClaudeHookPayload,
        now: Timestamp,
    ) -> BridgeActions {
        // Subagent processes fire their own hooks with agentID set; the parent
        // session receives SubagentStart/SubagentStop events, so suppress the
        // rest to avoid duplicate sessions.
        if payload.agent_id.is_some()
            && !matches!(
                payload.hook_event_name,
                ClaudeHookEventName::SubagentStart | ClaudeHookEventName::SubagentStop
            )
        {
            return BridgeActions::default()
                .with_response(BridgeResponse::Acknowledged)
                .finalize(from);
        }

        match payload.hook_event_name {
            ClaudeHookEventName::SessionStart => {
                self.clear_stale_claude_interaction(&payload.session_id, now);
                let event = AgentEvent::SessionStarted(SessionStarted {
                    session_id: payload.session_id.clone(),
                    title: payload.session_title(),
                    tool: payload.resolved_agent_tool(),
                    origin: Some(crate::events::SessionOrigin::Live),
                    // A start event alone is not evidence of a running turn —
                    // surface the session as completed until activity arrives.
                    initial_phase: SessionPhase::Completed,
                    summary: payload.implicit_start_summary(),
                    timestamp: now,
                    jump_target: Some(payload.default_jump_target()),
                    codex_metadata: None,
                    claude_metadata: empty_to_none(payload.default_claude_metadata()),
                    open_code_metadata: None,
                    is_remote: payload.remote == Some(true),
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::UserPromptSubmit => {
                self.clear_stale_claude_interaction(&payload.session_id, now);
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);
                let summary = match payload.prompt_preview() {
                    Some(preview) => format!("Prompt: {preview}"),
                    None => payload.implicit_start_summary(),
                };
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::PreToolUse => {
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);
                self.pending_claude_tool_contexts.insert(
                    payload.permission_correlation_key(),
                    PendingClaudeToolContext {
                        session_id: payload.session_id.clone(),
                        tool_use_id: payload.tool_use_id.clone(),
                    },
                );

                // Cache Agent tool description for the upcoming subagentStart.
                if payload.tool_name.as_deref() == Some("Agent") {
                    if let Some(serde_json::Value::Object(object)) = &payload.tool_input {
                        if let Some(serde_json::Value::String(description)) = object.get("description")
                        {
                            if !description.is_empty() {
                                self.pending_agent_descriptions
                                    .insert(payload.session_id.clone(), description.clone());
                            }
                        }
                    }
                }

                let summary = match &payload.tool_name {
                    Some(tool_name) => format!("Running {tool_name}"),
                    None => format!(
                        "Running {} tool",
                        payload.resolved_agent_tool().display_name()
                    ),
                };
                let summary = match payload.tool_input_preview() {
                    Some(preview) => format!("{summary}: {preview}"),
                    None => summary,
                };
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::PermissionRequest => {
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);

                if let Some(prompt) = payload.question_prompt() {
                    let event = AgentEvent::QuestionAsked(QuestionAsked {
                        session_id: payload.session_id.clone(),
                        prompt: prompt.clone(),
                        timestamp: now,
                    });
                    self.emit(event);
                    let broadcast = self.drain_broadcast();
                    self.pending_claude_interactions.insert(
                        payload.session_id.clone(),
                        PendingClaudeInteraction {
                            client: from,
                            kind: PendingClaudeKind::Question(payload.clone(), prompt),
                        },
                    );
                    // No immediate response: the hook blocks until answered.
                    BridgeActions::new(broadcast).finalize(from)
                } else {
                    let suggestions = payload.permission_suggestions.clone().unwrap_or_default();
                    let tool_use_id = self.claude_tool_use_id(payload);
                    let request = crate::events::PermissionRequest {
                        title: payload.permission_request_title(),
                        summary: payload.permission_request_summary(),
                        affected_path: payload.permission_affected_path(),
                        ..crate::events::PermissionRequest::new(
                            payload.permission_request_title(),
                            payload.permission_request_summary(),
                            payload.permission_affected_path(),
                        )
                    }
                    .with_allow_once_titles()
                    .with_tool_fields(payload.tool_name.clone(), tool_use_id)
                    .with_suggested_updates(suggestions);

                    let event = AgentEvent::PermissionRequested(PermissionRequested {
                        session_id: payload.session_id.clone(),
                        request,
                        timestamp: now,
                    });
                    self.emit(event);
                    let broadcast = self.drain_broadcast();
                    self.pending_claude_interactions.insert(
                        payload.session_id.clone(),
                        PendingClaudeInteraction {
                            client: from,
                            kind: PendingClaudeKind::Permission(payload.clone()),
                        },
                    );
                    BridgeActions::new(broadcast).finalize(from)
                }
            }

            ClaudeHookEventName::PostToolUse => {
                self.clear_stale_claude_interaction(&payload.session_id, now);
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);
                self.pending_claude_tool_contexts
                    .remove(&payload.permission_correlation_key());

                let summary = if payload.tool_name.as_deref() == Some("AskUserQuestion") {
                    format!(
                        "{} captured your answers.",
                        payload.resolved_agent_tool().display_name()
                    )
                } else if let (Some(preview), Some(tool_name)) =
                    (payload.tool_response_preview(), payload.tool_name.as_deref())
                {
                    format!("{tool_name} finished: {preview}")
                } else if let Some(tool_name) = payload.tool_name.as_deref() {
                    format!("{tool_name} finished.")
                } else {
                    payload.implicit_start_summary()
                };

                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::PostToolUseFailure => {
                self.clear_stale_claude_interaction(&payload.session_id, now);
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);
                self.pending_claude_tool_contexts
                    .remove(&payload.permission_correlation_key());

                let summary = payload
                    .error
                    .clone()
                    .unwrap_or_else(|| format!("{} tool failed.", payload.resolved_agent_tool().display_name()));
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: if payload.is_interrupt == Some(true) {
                        SessionPhase::Completed
                    } else {
                        SessionPhase::Running
                    },
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::PermissionDenied => {
                self.clear_stale_claude_interaction(&payload.session_id, now);
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);

                let summary = payload.error.clone().unwrap_or_else(|| {
                    format!(
                        "{} permission was denied.",
                        payload.resolved_agent_tool().display_name()
                    )
                });
                let event = AgentEvent::SessionCompleted(SessionCompleted {
                    session_id: payload.session_id.clone(),
                    summary,
                    timestamp: now,
                    is_interrupt: None,
                    is_session_end: None,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::Notification => {
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);

                let current_phase = self
                    .state
                    .session(&payload.session_id)
                    .map(|session| session.phase)
                    .unwrap_or(SessionPhase::Completed);
                let notification_phase = if payload.is_idle_notification() {
                    // Idle/away summaries settle a still-running session.
                    SessionPhase::Completed
                } else {
                    // Informational notifications never escalate to running.
                    current_phase
                };

                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary: payload
                        .notification_preview()
                        .unwrap_or_else(|| payload.implicit_start_summary()),
                    phase: notification_phase,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::Stop => {
                self.clear_stale_claude_interaction(&payload.session_id, now);
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);
                self.pending_claude_tool_contexts
                    .retain(|_, context| context.session_id != payload.session_id);

                let event = AgentEvent::SessionCompleted(SessionCompleted {
                    session_id: payload.session_id.clone(),
                    summary: payload
                        .last_assistant_message
                        .clone()
                        .or_else(|| payload.assistant_message_preview())
                        .unwrap_or_else(|| {
                            format!(
                                "{} completed the turn.",
                                payload.resolved_agent_tool().display_name()
                            )
                        }),
                    timestamp: now,
                    is_interrupt: payload.is_interrupt,
                    is_session_end: None,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::StopFailure => {
                self.clear_stale_claude_interaction(&payload.session_id, now);
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);
                self.pending_claude_tool_contexts
                    .retain(|_, context| context.session_id != payload.session_id);

                let event = AgentEvent::SessionCompleted(SessionCompleted {
                    session_id: payload.session_id.clone(),
                    summary: payload
                        .error
                        .clone()
                        .or_else(|| payload.last_assistant_message.clone())
                        .or_else(|| payload.assistant_message_preview())
                        .unwrap_or_else(|| {
                            format!(
                                "{} failed to finish the turn.",
                                payload.resolved_agent_tool().display_name()
                            )
                        }),
                    timestamp: now,
                    is_interrupt: payload.is_interrupt,
                    is_session_end: None,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::SubagentStart => {
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);

                if let Some(agent_id) = payload.agent_id.clone() {
                    let description = self.pending_agent_descriptions.remove(&payload.session_id);
                    self.add_subagent(
                        ClaudeSubagentInfo {
                            agent_id,
                            agent_type: payload.agent_type.clone(),
                            task_description: description,
                            started_at: Some(now),
                            summary: None,
                        },
                        &payload.session_id,
                    );
                }

                let summary = match payload.agent_type.as_deref().filter(|t| !t.is_empty()) {
                    Some(agent_type) => format!("Started {agent_type} subagent."),
                    None => format!(
                        "Started {} subagent.",
                        payload.resolved_agent_tool().display_name()
                    ),
                };
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::SubagentStop => {
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                let session_was_already_completed =
                    self.state.session(&payload.session_id).map(|s| s.phase) == Some(SessionPhase::Completed);
                if !session_was_already_completed {
                    self.synchronize_claude_metadata(payload, now);
                }

                if let Some(agent_id) = payload.agent_id.clone() {
                    self.remove_subagent(&agent_id, &payload.session_id);
                }

                if session_was_already_completed {
                    // synchronize/remove_subagent above may have emitted —
                    // those events still broadcast (Swift emits unconditionally).
                    return BridgeActions::new(self.drain_broadcast())
                        .with_response(BridgeResponse::Acknowledged)
                        .finalize(from);
                }

                let summary = payload
                    .last_assistant_message
                    .clone()
                    .or_else(|| payload.assistant_message_preview())
                    .or_else(|| {
                        payload
                            .agent_type
                            .as_deref()
                            .filter(|t| !t.is_empty())
                            .map(|agent_type| format!("Finished {agent_type} subagent."))
                    })
                    .unwrap_or_else(|| {
                        format!(
                            "Finished {} subagent.",
                            payload.resolved_agent_tool().display_name()
                        )
                    });
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::PreCompact => {
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);

                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary: format!(
                        "{} is compacting the conversation.",
                        payload.resolved_agent_tool().display_name()
                    ),
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            ClaudeHookEventName::SessionEnd => {
                self.clear_stale_claude_interaction(&payload.session_id, now);
                self.ensure_claude_session_exists(payload, now);
                self.synchronize_claude_jump_target(payload, now);
                self.synchronize_claude_metadata(payload, now);
                self.pending_claude_tool_contexts
                    .retain(|_, context| context.session_id != payload.session_id);

                let event = AgentEvent::SessionCompleted(SessionCompleted {
                    session_id: payload.session_id.clone(),
                    summary: format!(
                        "{} session ended.",
                        payload.resolved_agent_tool().display_name()
                    ),
                    timestamp: now,
                    is_interrupt: Some(true),
                    is_session_end: Some(true),
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }
        }
    }

    // ------------------------------------------------------------------
    // OpenCode
    // ------------------------------------------------------------------

    fn handle_opencode_hook(
        &mut self,
        from: ClientId,
        payload: &OpenCodeHookPayload,
        now: Timestamp,
    ) -> BridgeActions {
        match payload.hook_event_name {
            OpenCodeHookEventName::SessionStart => {
                self.clear_stale_opencode_interaction(&payload.session_id, now);
                if self.has_session(&payload.session_id) {
                    self.synchronize_opencode_jump_target(payload, now);
                    self.synchronize_opencode_metadata(payload, now);
                    let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                        session_id: payload.session_id.clone(),
                        summary: payload.implicit_start_summary(),
                        phase: SessionPhase::Running,
                        timestamp: now,
                    });
                    self.emit(event);
                    let broadcast = self.drain_broadcast();
                    return BridgeActions::new(broadcast)
                        .with_response(BridgeResponse::Acknowledged)
                        .finalize(from);
                }
                let event = AgentEvent::SessionStarted(SessionStarted {
                    session_id: payload.session_id.clone(),
                    title: payload.session_title(),
                    tool: crate::events::AgentTool::OpenCode,
                    origin: Some(crate::events::SessionOrigin::Live),
                    initial_phase: SessionPhase::Running,
                    summary: payload.implicit_start_summary(),
                    timestamp: now,
                    jump_target: Some(self.opencode_jump_target(payload, None)),
                    codex_metadata: None,
                    claude_metadata: None,
                    open_code_metadata: empty_to_none(payload.default_open_code_metadata()),
                    is_remote: false,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            OpenCodeHookEventName::UserPromptSubmit => {
                self.clear_stale_opencode_interaction(&payload.session_id, now);
                self.ensure_opencode_session_exists(payload, now);
                self.synchronize_opencode_jump_target(payload, now);
                self.synchronize_opencode_metadata(payload, now);
                let summary = match payload.prompt_preview() {
                    Some(preview) => format!("Prompt: {preview}"),
                    None => payload.implicit_start_summary(),
                };
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            OpenCodeHookEventName::PreToolUse => {
                self.clear_stale_opencode_interaction(&payload.session_id, now);
                self.ensure_opencode_session_exists(payload, now);
                self.synchronize_opencode_jump_target(payload, now);
                self.synchronize_opencode_metadata(payload, now);
                let summary = match payload.tool_input_preview() {
                    Some(preview) => format!(
                        "Running {}: {preview}",
                        payload.tool_name.as_deref().unwrap_or("OpenCode tool")
                    ),
                    None => match payload.tool_name.as_deref() {
                        Some(tool_name) => format!("Running {tool_name}"),
                        None => "Running OpenCode tool".to_string(),
                    },
                };
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            OpenCodeHookEventName::PostToolUse => {
                self.clear_stale_opencode_interaction(&payload.session_id, now);
                self.ensure_opencode_session_exists(payload, now);
                self.synchronize_opencode_jump_target(payload, now);
                self.synchronize_opencode_metadata(payload, now);
                let summary = match payload.tool_name.as_deref() {
                    Some(tool_name) => format!("{tool_name} finished."),
                    None => "OpenCode tool finished.".to_string(),
                };
                let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
                    session_id: payload.session_id.clone(),
                    summary,
                    phase: SessionPhase::Running,
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            OpenCodeHookEventName::PermissionRequest => {
                self.ensure_opencode_session_exists(payload, now);
                self.synchronize_opencode_jump_target(payload, now);
                self.synchronize_opencode_metadata(payload, now);

                let title = payload
                    .permission_title
                    .clone()
                    .or_else(|| {
                        payload
                            .tool_name
                            .as_deref()
                            .map(|tool_name| format!("Allow {tool_name}"))
                    })
                    .unwrap_or_else(|| "Allow OpenCode tool".to_string());
                let summary = payload
                    .permission_description
                    .clone()
                    .unwrap_or_else(|| "OpenCode needs permission to continue.".to_string());
                let affected_path = payload
                    .tool_input_preview()
                    .unwrap_or_else(|| payload.cwd.clone());

                let event = AgentEvent::PermissionRequested(PermissionRequested {
                    session_id: payload.session_id.clone(),
                    request: crate::events::PermissionRequest {
                        title: title.clone(),
                        summary: summary.clone(),
                        affected_path,
                        ..crate::events::PermissionRequest::new(title, summary, payload.cwd.clone())
                    }
                    .with_tool_fields(payload.tool_name.clone(), None),
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();

                self.pending_opencode_interactions.insert(
                    payload.session_id.clone(),
                    PendingOpenCodeInteraction {
                        client: from,
                    kind: OpenCodePendingKind::Permission(Box::new(payload.clone())),
                },
                );
                BridgeActions::new(broadcast).finalize(from)
            }

            OpenCodeHookEventName::QuestionAsked => {
                self.ensure_opencode_session_exists(payload, now);
                self.synchronize_opencode_jump_target(payload, now);
                self.synchronize_opencode_metadata(payload, now);

                let prompt = payload.question_prompt();
                let event = AgentEvent::QuestionAsked(QuestionAsked {
                    session_id: payload.session_id.clone(),
                    prompt: prompt.clone(),
                    timestamp: now,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();

                self.pending_opencode_interactions.insert(
                    payload.session_id.clone(),
                    PendingOpenCodeInteraction {
                        client: from,
                    kind: OpenCodePendingKind::Question,
                },
                );
                BridgeActions::new(broadcast).finalize(from)
            }

            OpenCodeHookEventName::Stop => {
                self.clear_stale_opencode_interaction(&payload.session_id, now);
                self.ensure_opencode_session_exists(payload, now);
                self.synchronize_opencode_jump_target(payload, now);
                self.synchronize_opencode_metadata(payload, now);
                let event = AgentEvent::SessionCompleted(SessionCompleted {
                    session_id: payload.session_id.clone(),
                    summary: payload
                        .last_assistant_message
                        .clone()
                        .or_else(|| payload.assistant_message_preview())
                        .unwrap_or_else(|| "OpenCode completed the turn.".to_string()),
                    timestamp: now,
                    is_interrupt: None,
                    is_session_end: None,
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }

            OpenCodeHookEventName::SessionEnd => {
                self.clear_stale_opencode_interaction(&payload.session_id, now);
                self.ensure_opencode_session_exists(payload, now);
                self.synchronize_opencode_jump_target(payload, now);
                self.synchronize_opencode_metadata(payload, now);
                let event = AgentEvent::SessionCompleted(SessionCompleted {
                    session_id: payload.session_id.clone(),
                    summary: "OpenCode session ended.".to_string(),
                    timestamp: now,
                    is_interrupt: Some(true),
                    is_session_end: Some(true),
                });
                self.emit(event);
                let broadcast = self.drain_broadcast();
                BridgeActions::new(broadcast)
                    .with_response(BridgeResponse::Acknowledged)
                    .finalize(from)
            }
        }
    }

    // ------------------------------------------------------------------
    // ensure / synchronize helpers
    // ------------------------------------------------------------------

    fn ensure_codex_session_exists(&mut self, payload: &CodexHookPayload, now: Timestamp) {
        if self.has_session(&payload.session_id) {
            return;
        }
        let event = AgentEvent::SessionStarted(SessionStarted {
            session_id: payload.session_id.clone(),
            title: payload.session_title(),
            tool: crate::events::AgentTool::Codex,
            origin: Some(crate::events::SessionOrigin::Live),
            // Swift's ensureSessionExists omits initialPhase — .running.
            initial_phase: SessionPhase::Running,
            summary: payload.implicit_start_summary(),
            timestamp: now,
            jump_target: Some(payload.default_jump_target()),
            codex_metadata: empty_to_none(payload.default_codex_metadata()),
            claude_metadata: None,
            open_code_metadata: None,
            is_remote: false,
        });
        self.emit(event);
    }

    fn ensure_claude_session_exists(&mut self, payload: &ClaudeHookPayload, now: Timestamp) {
        if self.has_session(&payload.session_id) {
            return;
        }
        let event = AgentEvent::SessionStarted(SessionStarted {
            session_id: payload.session_id.clone(),
            title: payload.session_title(),
            tool: payload.resolved_agent_tool(),
            origin: Some(crate::events::SessionOrigin::Live),
            initial_phase: SessionPhase::Completed,
            summary: payload.implicit_start_summary(),
            timestamp: now,
            jump_target: Some(payload.default_jump_target()),
            codex_metadata: None,
            claude_metadata: empty_to_none(payload.default_claude_metadata()),
            open_code_metadata: None,
            is_remote: payload.remote == Some(true),
        });
        self.emit(event);
    }

    fn ensure_opencode_session_exists(&mut self, payload: &OpenCodeHookPayload, now: Timestamp) {
        if self.has_session(&payload.session_id) {
            return;
        }
        let event = AgentEvent::SessionStarted(SessionStarted {
            session_id: payload.session_id.clone(),
            title: payload.session_title(),
            tool: crate::events::AgentTool::OpenCode,
            origin: Some(crate::events::SessionOrigin::Live),
            initial_phase: SessionPhase::Running,
            summary: payload.implicit_start_summary(),
            timestamp: now,
            jump_target: Some(self.opencode_jump_target(payload, None)),
            codex_metadata: None,
            claude_metadata: None,
            open_code_metadata: empty_to_none(payload.default_open_code_metadata()),
            is_remote: false,
        });
        self.emit(event);
    }

    fn synchronize_codex_jump_target(&mut self, payload: &CodexHookPayload, now: Timestamp) {
        let Some(existing) = self.state.session(&payload.session_id) else {
            return;
        };
        let jump_target = merge_jump_target_preserving_resolved_fields(
            &payload.default_jump_target(),
            existing.jump_target.as_ref(),
        );
        if existing.jump_target.as_ref() == Some(&jump_target) {
            return;
        }
        let event = AgentEvent::JumpTargetUpdated(JumpTargetUpdated {
            session_id: payload.session_id.clone(),
            jump_target,
            timestamp: now,
        });
        self.emit(event);
    }

    fn synchronize_claude_jump_target(&mut self, payload: &ClaudeHookPayload, now: Timestamp) {
        let Some(existing) = self.state.session(&payload.session_id) else {
            return;
        };
        let jump_target = merge_jump_target_preserving_resolved_fields(
            &payload.default_jump_target(),
            existing.jump_target.as_ref(),
        );
        if existing.jump_target.as_ref() == Some(&jump_target) {
            return;
        }
        let event = AgentEvent::JumpTargetUpdated(JumpTargetUpdated {
            session_id: payload.session_id.clone(),
            jump_target,
            timestamp: now,
        });
        self.emit(event);
    }

    fn synchronize_opencode_jump_target(&mut self, payload: &OpenCodeHookPayload, now: Timestamp) {
        let Some(existing) = self.state.session(&payload.session_id) else {
            return;
        };
        let mut jump_target =
            self.opencode_jump_target(payload, existing.jump_target.as_ref());

        if jump_target.terminal_app != "OpenCode.app"
            && jump_target.terminal_session_id.is_none()
        {
            jump_target.terminal_session_id = existing
                .jump_target
                .as_ref()
                .and_then(|target| target.terminal_session_id.clone())
                .filter(|id| !id.is_empty());
        }

        if existing.jump_target.as_ref() == Some(&jump_target) {
            return;
        }
        let event = AgentEvent::JumpTargetUpdated(JumpTargetUpdated {
            session_id: payload.session_id.clone(),
            jump_target,
            timestamp: now,
        });
        self.emit(event);
    }

    fn opencode_jump_target(
        &self,
        payload: &OpenCodeHookPayload,
        existing_target: Option<&JumpTarget>,
    ) -> JumpTarget {
        let mut target = payload.default_jump_target();
        if target.terminal_app != "OpenCode.app" {
            return target;
        }
        // Desktop-hosted sessions have no terminal; the cwd can be "." so the
        // workspace is carried over from the existing target.
        if payload.cwd == "." {
            if let Some(existing) = existing_target {
                target.workspace_name = existing.workspace_name.clone();
                target.working_directory = existing.working_directory.clone();
            }
        }
        target.terminal_session_id = None;
        target.terminal_tty = None;
        target.tmux_target = None;
        target.tmux_socket_path = None;
        target.warp_pane_uuid = None;
        target
    }

    fn synchronize_codex_metadata(&mut self, payload: &CodexHookPayload, now: Timestamp) {
        let Some(existing) = self.state.session(&payload.session_id) else {
            return;
        };
        let merged = merged_codex_metadata(
            existing.codex_metadata.as_ref(),
            &payload.default_codex_metadata(),
            payload.hook_event_name,
        );
        if merged.is_empty() {
            return;
        }
        if existing.codex_metadata.as_ref() == Some(&merged) {
            return;
        }
        let event = AgentEvent::SessionMetadataUpdated(CodexSessionMetadataUpdated {
            session_id: payload.session_id.clone(),
            codex_metadata: merged,
            timestamp: now,
        });
        self.emit(event);
    }

    fn synchronize_claude_metadata(&mut self, payload: &ClaudeHookPayload, now: Timestamp) {
        let Some(existing) = self.state.session(&payload.session_id) else {
            return;
        };
        let merged = merged_claude_metadata(
            existing.claude_metadata.as_ref(),
            &payload.default_claude_metadata(),
            payload.hook_event_name,
        );
        if merged.is_empty() {
            return;
        }
        if existing.claude_metadata.as_ref() == Some(&merged) {
            return;
        }
        let event = AgentEvent::ClaudeSessionMetadataUpdated(ClaudeSessionMetadataUpdated {
            session_id: payload.session_id.clone(),
            claude_metadata: merged,
            timestamp: now,
        });
        self.emit(event);
    }

    fn synchronize_opencode_metadata(&mut self, payload: &OpenCodeHookPayload, now: Timestamp) {
        let Some(existing) = self.state.session(&payload.session_id) else {
            return;
        };
        let merged = merged_opencode_metadata(
            existing.open_code_metadata.as_ref(),
            &payload.default_open_code_metadata(),
            payload.hook_event_name,
        );
        if merged.is_empty() {
            return;
        }
        if existing.open_code_metadata.as_ref() == Some(&merged) {
            return;
        }
        let event = AgentEvent::OpenCodeSessionMetadataUpdated(OpenCodeSessionMetadataUpdated {
            session_id: payload.session_id.clone(),
            open_code_metadata: merged,
            timestamp: now,
        });
        self.emit(event);
    }

    fn claude_tool_use_id(&self, payload: &ClaudeHookPayload) -> Option<String> {
        payload.tool_use_id.clone().or_else(|| {
            self.pending_claude_tool_contexts
                .get(&payload.permission_correlation_key())
                .and_then(|context| context.tool_use_id.clone())
        })
    }

    fn clear_stale_claude_interaction(&mut self, session_id: &str, now: Timestamp) {
        if self
            .pending_claude_interactions
            .remove(session_id)
            .is_none()
        {
            return;
        }
        let event = AgentEvent::ActionableStateResolved(ActionableStateResolved {
            session_id: session_id.to_string(),
            summary: "Approval was handled outside Open Island.".to_string(),
            timestamp: now,
        });
        self.emit(event);
    }

    fn clear_stale_opencode_interaction(&mut self, session_id: &str, now: Timestamp) {
        if self
            .pending_opencode_interactions
            .remove(session_id)
            .is_none()
        {
            return;
        }
        let event = AgentEvent::ActionableStateResolved(ActionableStateResolved {
            session_id: session_id.to_string(),
            summary: "Approval was handled outside Open Island.".to_string(),
            timestamp: now,
        });
        self.emit(event);
    }

    // ------------------------------------------------------------------
    // Pending interaction resolution
    // ------------------------------------------------------------------

    fn resolve_pending_claude_interaction(
        &mut self,
        session_id: &str,
        resolution: &crate::events::PermissionResolution,
        now: Timestamp,
    ) -> BridgeActions {
        let Some(pending) = self.pending_claude_interactions.remove(session_id) else {
            return BridgeActions::default();
        };

        let (directive, summary, phase) = match (&pending.kind, resolution) {
            (
                PendingClaudeKind::Permission(payload),
                crate::events::PermissionResolution::AllowOnce(fields),
            ) => {
                let final_input = fields
                    .updated_input
                    .clone()
                    .or_else(|| payload.tool_input.clone());
                (
                    ClaudeHookDirective::PermissionRequest(
                        ClaudePermissionRequestDecision::Allow {
                            updated_input: final_input,
                            updated_permissions: fields.updated_permissions.clone(),
                        },
                    ),
                    payload
                        .tool_name
                        .as_deref()
                        .map(|tool_name| format!("Permission approved for {tool_name}."))
                        .unwrap_or_else(|| "Permission approved.".to_string()),
                    SessionPhase::Running,
                )
            }
            (PendingClaudeKind::Permission(_), resolution) => (
                ClaudeHookDirective::PermissionRequest(
                    ClaudePermissionRequestDecision::Deny {
                        message: Some(
                            resolution
                                .deny_message()
                                .unwrap_or("Permission denied in Open Island.")
                                .to_string(),
                        ),
                        interrupt: resolution.deny_interrupt(),
                    },
                ),
                resolution
                    .deny_message()
                    .unwrap_or("Permission denied in Open Island.")
                    .to_string(),
                SessionPhase::Completed,
            ),
            (
                PendingClaudeKind::Question(payload, _),
                crate::events::PermissionResolution::AllowOnce(fields),
            ) => {
                let final_input = fields
                    .updated_input
                    .clone()
                    .or_else(|| payload.tool_input.clone());
                let summary = format!(
                    "{}'s questions were answered.",
                    payload.resolved_agent_tool().display_name()
                );
                (
                    ClaudeHookDirective::PermissionRequest(
                        ClaudePermissionRequestDecision::Allow {
                            updated_input: final_input,
                            updated_permissions: fields.updated_permissions.clone(),
                        },
                    ),
                    summary,
                    SessionPhase::Running,
                )
            }
            (PendingClaudeKind::Question(payload, _), resolution) => {
                let fallback = format!(
                    "Declined to answer {}'s questions.",
                    payload.resolved_agent_tool().display_name()
                );
                (
                    ClaudeHookDirective::PermissionRequest(
                        ClaudePermissionRequestDecision::Deny {
                            message: Some(
                                resolution.deny_message().unwrap_or(&fallback).to_string(),
                            ),
                            interrupt: resolution.deny_interrupt(),
                        },
                    ),
                    resolution.deny_message().unwrap_or(&fallback).to_string(),
                    SessionPhase::Completed,
                )
            }
        };

        let event = if phase == SessionPhase::Completed {
            AgentEvent::SessionCompleted(SessionCompleted {
                session_id: session_id.to_string(),
                summary: summary.clone(),
                timestamp: now,
                is_interrupt: None,
                is_session_end: None,
            })
        } else {
            AgentEvent::ActivityUpdated(SessionActivityUpdated {
                session_id: session_id.to_string(),
                summary: summary.clone(),
                phase,
                timestamp: now,
            })
        };
        // Swift clears the approval card in AppModel via state.resolvePermission
        // before it sends .resolvePermission to the bridge; on Linux the app
        // reducer IS self.state, so apply the same direct call here (the
        // reducer preserves waiting states on incidental running updates).
        self.state.resolve_permission(session_id, resolution, now);
        self.emit(event);
        let broadcast = self.drain_broadcast();

        BridgeActions::new(broadcast)
            .reply_to(pending.client, BridgeResponse::ClaudeHookDirective(directive))
    }

    fn resolve_pending_claude_question(
        &mut self,
        session_id: &str,
        response: &crate::events::QuestionPromptResponse,
        now: Timestamp,
    ) -> BridgeActions {
        let Some(pending) = self.pending_claude_interactions.remove(session_id) else {
            return BridgeActions::default();
        };

        let (payload, prompt) = match pending.kind {
            PendingClaudeKind::Question(payload, prompt) => (payload, prompt),
            PendingClaudeKind::Permission(_) => {
                return BridgeActions::default();
            }
        };

        let updated_input = merged_claude_question_input(&payload, &prompt, response);
        let summary = {
            let display = response.display_summary();
            if display.is_empty() {
                format!("Answered {}'s questions.", payload.resolved_agent_tool().display_name())
            } else {
                format!("Answered: {display}")
            }
        };

        let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
            session_id: session_id.to_string(),
            summary,
            phase: SessionPhase::Running,
            timestamp: now,
        });
        // Mirror of AppModel.answerQuestion: state.answerQuestion runs before
        // the .answerQuestion command reaches the bridge server, and on Linux
        // self.state is that app reducer.
        self.state.answer_question(session_id, response, now);
        self.emit(event);
        let broadcast = self.drain_broadcast();

        BridgeActions::new(broadcast)
            .reply_to(
                pending.client,
                BridgeResponse::ClaudeHookDirective(ClaudeHookDirective::PermissionRequest(
                    ClaudePermissionRequestDecision::Allow {
                        updated_input: Some(updated_input),
                        updated_permissions: Vec::new(),
                    },
                )),
            )
    }

    fn resolve_pending_opencode_interaction(
        &mut self,
        session_id: &str,
        resolution: &crate::events::PermissionResolution,
        now: Timestamp,
    ) -> BridgeActions {
        let Some(pending) = self.pending_opencode_interactions.remove(session_id) else {
            return BridgeActions::default();
        };

        let (directive, summary, phase) = match (&pending.kind, resolution) {
            (OpenCodePendingKind::Permission(payload), resolution) if resolution.is_approved() => (
                OpenCodeHookDirective::Allow,
                payload
                    .tool_name
                    .as_deref()
                    .map(|tool_name| format!("Permission approved for {tool_name}."))
                    .unwrap_or_else(|| "Permission approved.".to_string()),
                SessionPhase::Running,
            ),
            (OpenCodePendingKind::Permission(_), resolution) => (
                OpenCodeHookDirective::Deny {
                    reason: Some(
                        resolution
                            .deny_message()
                            .unwrap_or("Permission denied in Open Island.")
                            .to_string(),
                    ),
                },
                resolution
                    .deny_message()
                    .unwrap_or("Permission denied in Open Island.")
                    .to_string(),
                SessionPhase::Completed,
            ),
            (OpenCodePendingKind::Question, resolution) if resolution.is_approved() => (
                OpenCodeHookDirective::Allow,
                "OpenCode's question was answered.".to_string(),
                SessionPhase::Running,
            ),
            (OpenCodePendingKind::Question, resolution) => (
                OpenCodeHookDirective::Deny {
                    reason: Some(
                        resolution
                            .deny_message()
                            .unwrap_or("Declined to answer.")
                            .to_string(),
                    ),
                },
                resolution.deny_message().unwrap_or("Declined to answer.").to_string(),
                SessionPhase::Completed,
            ),
        };

        let event = if phase == SessionPhase::Completed {
            AgentEvent::SessionCompleted(SessionCompleted {
                session_id: session_id.to_string(),
                summary: summary.clone(),
                timestamp: now,
                is_interrupt: None,
                is_session_end: None,
            })
        } else {
            AgentEvent::ActivityUpdated(SessionActivityUpdated {
                session_id: session_id.to_string(),
                summary: summary.clone(),
                phase,
                timestamp: now,
            })
        };
        // AppModel clears the approval card via state.resolvePermission before
        // sending .resolvePermission; on Linux the app reducer IS self.state.
        self.state.resolve_permission(session_id, resolution, now);
        self.emit(event);
        let broadcast = self.drain_broadcast();

        BridgeActions::new(broadcast)
            .reply_to(pending.client, BridgeResponse::OpenCodeHookDirective(directive))
    }

    fn resolve_pending_opencode_question(
        &mut self,
        session_id: &str,
        response: &crate::events::QuestionPromptResponse,
        now: Timestamp,
    ) -> BridgeActions {
        let Some(pending) = self.pending_opencode_interactions.remove(session_id) else {
            return BridgeActions::default();
        };

        let answer_text = response
            .raw_answer
            .clone()
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| response.display_summary());
        let summary = if answer_text.is_empty() {
            "Answered OpenCode's question.".to_string()
        } else {
            format!("Answered: {answer_text}")
        };

        let event = AgentEvent::ActivityUpdated(SessionActivityUpdated {
            session_id: session_id.to_string(),
            summary,
            phase: SessionPhase::Running,
            timestamp: now,
        });
        // Mirror of AppModel.answerQuestion: the app reducer (self.state here)
        // applies the answer before the command reaches the server loop.
        self.state.answer_question(session_id, response, now);
        self.emit(event);
        let broadcast = self.drain_broadcast();

        BridgeActions::new(broadcast)
            .reply_to(
                pending.client,
                BridgeResponse::OpenCodeHookDirective(OpenCodeHookDirective::Answer {
                    text: answer_text,
                }),
            )
    }

    // ------------------------------------------------------------------
    // Subagent bookkeeping
    // ------------------------------------------------------------------

    fn add_subagent(&mut self, subagent: ClaudeSubagentInfo, session_id: &str) {
        let Some(metadata) = self
            .state
            .session(session_id)
            .and_then(|session| session.claude_metadata.clone())
        else {
            return;
        };

        let mut subagents: Vec<ClaudeSubagentInfo> = metadata
            .active_subagents
            .iter()
            .filter(|existing| existing.agent_id != subagent.agent_id)
            .cloned()
            .collect();
        subagents.push(subagent);

        let mut updated = metadata;
        updated.active_subagents = subagents;
        let event = AgentEvent::ClaudeSessionMetadataUpdated(ClaudeSessionMetadataUpdated {
            session_id: session_id.to_string(),
            claude_metadata: updated,
            timestamp: Timestamp::now(),
        });
        self.emit(event);
    }

    fn remove_subagent(&mut self, agent_id: &str, session_id: &str) {
        let Some(metadata) = self
            .state
            .session(session_id)
            .and_then(|session| session.claude_metadata.clone())
        else {
            return;
        };

        let mut updated = metadata;
        updated.active_subagents.retain(|existing| existing.agent_id != agent_id);
        if updated.active_subagents.is_empty() {
            updated.agent_id = None;
        }
        let event = AgentEvent::ClaudeSessionMetadataUpdated(ClaudeSessionMetadataUpdated {
            session_id: session_id.to_string(),
            claude_metadata: updated,
            timestamp: Timestamp::now(),
        });
        self.emit(event);
    }
}

// ---------------------------------------------------------------------------
// Free helper functions (BridgeServer.swift private helpers)
// ---------------------------------------------------------------------------

fn empty_to_none<T: HasIsEmpty>(value: T) -> Option<T> {
    if value.has_is_empty() {
        None
    } else {
        Some(value)
    }
}

trait HasIsEmpty {
    fn has_is_empty(&self) -> bool;
}

impl HasIsEmpty for crate::events::CodexSessionMetadata {
    fn has_is_empty(&self) -> bool {
        self.is_empty()
    }
}

impl HasIsEmpty for crate::events::ClaudeSessionMetadata {
    fn has_is_empty(&self) -> bool {
        self.is_empty()
    }
}

impl HasIsEmpty for crate::events::OpenCodeSessionMetadata {
    fn has_is_empty(&self) -> bool {
        self.is_empty()
    }
}

/// `mergeJumpTargetPreservingExistingResolvedFields`: terminalSessionID and
/// warpPaneUUID are "resolved" fields — a later hook reporting nil means "this
/// invocation could not determine the value", not "absence is ground truth".
pub fn merge_jump_target_preserving_resolved_fields(
    incoming: &JumpTarget,
    existing: Option<&JumpTarget>,
) -> JumpTarget {
    let mut merged = incoming.clone();
    if merged.terminal_session_id.is_none() {
        if let Some(existing_id) = existing.and_then(|target| target.terminal_session_id.as_ref()) {
            if !existing_id.is_empty() {
                merged.terminal_session_id = Some(existing_id.clone());
            }
        }
    }
    if merged.warp_pane_uuid.is_none() {
        if let Some(existing_uuid) = existing.and_then(|target| target.warp_pane_uuid.as_ref()) {
            if !existing_uuid.is_empty() {
                merged.warp_pane_uuid = Some(existing_uuid.clone());
            }
        }
    }
    merged
}

fn merged_codex_metadata(
    existing: Option<&crate::events::CodexSessionMetadata>,
    update: &crate::events::CodexSessionMetadata,
    hook_event_name: CodexHookEventName,
) -> crate::events::CodexSessionMetadata {
    crate::events::CodexSessionMetadata {
        transcript_path: update
            .transcript_path
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.transcript_path.clone())),
        initial_user_prompt: existing
            .and_then(|metadata| metadata.initial_user_prompt.clone())
            .or_else(|| update.initial_user_prompt.clone())
            .or_else(|| update.last_user_prompt.clone()),
        last_user_prompt: update
            .last_user_prompt
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.last_user_prompt.clone())),
        last_assistant_message: update
            .last_assistant_message
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.last_assistant_message.clone())),
        current_tool: merged_current_tool(
            existing.and_then(|metadata| metadata.current_tool.clone()),
            update.current_tool.clone(),
            hook_event_name,
        ),
        current_command_preview: merged_current_command_preview(
            existing.and_then(|metadata| metadata.current_command_preview.clone()),
            update.current_command_preview.clone(),
            hook_event_name,
        ),
    }
}

fn merged_current_tool(
    existing: Option<String>,
    update: Option<String>,
    hook_event_name: CodexHookEventName,
) -> Option<String> {
    if update.is_some() {
        return update;
    }
    match hook_event_name {
        CodexHookEventName::UserPromptSubmit
        | CodexHookEventName::PostToolUse
        | CodexHookEventName::Stop => None,
        CodexHookEventName::SessionStart
        | CodexHookEventName::PreToolUse
        | CodexHookEventName::PermissionRequest => existing,
    }
}

fn merged_current_command_preview(
    existing: Option<String>,
    update: Option<String>,
    hook_event_name: CodexHookEventName,
) -> Option<String> {
    merged_current_tool(existing, update, hook_event_name)
}

fn merged_claude_metadata(
    existing: Option<&crate::events::ClaudeSessionMetadata>,
    update: &crate::events::ClaudeSessionMetadata,
    hook_event_name: ClaudeHookEventName,
) -> crate::events::ClaudeSessionMetadata {
    let subagent_lifecycle = hook_event_name.is_subagent_lifecycle();
    crate::events::ClaudeSessionMetadata {
        transcript_path: update
            .transcript_path
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.transcript_path.clone())),
        initial_user_prompt: existing
            .and_then(|metadata| metadata.initial_user_prompt.clone())
            .or_else(|| update.initial_user_prompt.clone())
            .or_else(|| update.last_user_prompt.clone()),
        last_user_prompt: update
            .last_user_prompt
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.last_user_prompt.clone())),
        last_assistant_message: update
            .last_assistant_message
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.last_assistant_message.clone())),
        current_tool: merged_current_tool_claude(
            existing.and_then(|metadata| metadata.current_tool.clone()),
            update.current_tool.clone(),
            hook_event_name,
        ),
        current_tool_input_preview: merged_current_tool_input_preview(
            existing.and_then(|metadata| metadata.current_tool_input_preview.clone()),
            update.current_tool_input_preview.clone(),
            hook_event_name,
        ),
        model: update
            .model
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.model.clone())),
        startup_source: update
            .startup_source
            .or_else(|| existing.and_then(|metadata| metadata.startup_source)),
        permission_mode: update
            .permission_mode
            .or_else(|| existing.and_then(|metadata| metadata.permission_mode)),
        agent_id: if subagent_lifecycle {
            existing.and_then(|metadata| metadata.agent_id.clone())
        } else {
            update
                .agent_id
                .clone()
                .or_else(|| existing.and_then(|metadata| metadata.agent_id.clone()))
        },
        agent_type: if subagent_lifecycle {
            existing.and_then(|metadata| metadata.agent_type.clone())
        } else {
            update
                .agent_type
                .clone()
                .or_else(|| existing.and_then(|metadata| metadata.agent_type.clone()))
        },
        worktree_branch: update
            .worktree_branch
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.worktree_branch.clone())),
        active_subagents: existing
            .map(|metadata| metadata.active_subagents.clone())
            .unwrap_or_default(),
        active_tasks: existing
            .map(|metadata| metadata.active_tasks.clone())
            .unwrap_or_default(),
    }
}

fn merged_current_tool_claude(
    existing: Option<String>,
    update: Option<String>,
    hook_event_name: ClaudeHookEventName,
) -> Option<String> {
    if update.is_some() {
        return update;
    }
    match hook_event_name {
        ClaudeHookEventName::UserPromptSubmit
        | ClaudeHookEventName::PostToolUse
        | ClaudeHookEventName::Stop => None,
        _ => existing,
    }
}

fn merged_current_tool_input_preview(
    existing: Option<String>,
    update: Option<String>,
    hook_event_name: ClaudeHookEventName,
) -> Option<String> {
    merged_current_tool_claude(existing, update, hook_event_name)
}

fn merged_opencode_metadata(
    existing: Option<&crate::events::OpenCodeSessionMetadata>,
    update: &crate::events::OpenCodeSessionMetadata,
    hook_event_name: OpenCodeHookEventName,
) -> crate::events::OpenCodeSessionMetadata {
    crate::events::OpenCodeSessionMetadata {
        initial_user_prompt: existing
            .and_then(|metadata| metadata.initial_user_prompt.clone())
            .or_else(|| update.initial_user_prompt.clone())
            .or_else(|| update.last_user_prompt.clone()),
        last_user_prompt: update
            .last_user_prompt
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.last_user_prompt.clone())),
        last_assistant_message: update
            .last_assistant_message
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.last_assistant_message.clone())),
        current_tool: merged_opencode_current_tool(
            existing.and_then(|metadata| metadata.current_tool.clone()),
            update.current_tool.clone(),
            hook_event_name,
        ),
        current_tool_input_preview: merged_opencode_current_tool(
            existing
                .and_then(|metadata| metadata.current_tool_input_preview.clone()),
            update.current_tool_input_preview.clone(),
            hook_event_name,
        ),
        model: update
            .model
            .clone()
            .or_else(|| existing.and_then(|metadata| metadata.model.clone())),
    }
}

fn merged_opencode_current_tool(
    existing: Option<String>,
    update: Option<String>,
    hook_event_name: OpenCodeHookEventName,
) -> Option<String> {
    if update.is_some() {
        return update;
    }
    match hook_event_name {
        OpenCodeHookEventName::UserPromptSubmit
        | OpenCodeHookEventName::PostToolUse
        | OpenCodeHookEventName::Stop => None,
        _ => existing,
    }
}

fn codex_directive_for(
    hook_event_name: &CodexHookEventName,
    resolution: &crate::events::PermissionResolution,
) -> BridgeResponse {
    match (hook_event_name, resolution.is_approved()) {
        (CodexHookEventName::PreToolUse, true) => BridgeResponse::Acknowledged,
        (CodexHookEventName::PreToolUse, false) => BridgeResponse::CodexHookDirective(
            CodexHookDirective::Deny {
                reason: resolution
                    .deny_message()
                    .unwrap_or("Permission denied in Open Island.")
                    .to_string(),
            },
        ),
        (_, true) => BridgeResponse::CodexHookDirective(CodexHookDirective::PermissionRequest(
            CodexPermissionDecision::Allow,
        )),
        (_, false) => BridgeResponse::CodexHookDirective(CodexHookDirective::PermissionRequest(
            CodexPermissionDecision::Deny {
                message: Some(
                    resolution
                        .deny_message()
                        .unwrap_or("Permission denied in Open Island.")
                        .to_string(),
                ),
            },
        )),
    }
}

/// `mergedClaudeQuestionInput`: merge the user's answers back into the
/// AskUserQuestion tool input so Claude receives them as `updatedInput`.
pub fn merged_claude_question_input(
    payload: &ClaudeHookPayload,
    prompt: &crate::events::QuestionPrompt,
    response: &crate::events::QuestionPromptResponse,
) -> serde_json::Value {
    let fallback_question = prompt.questions.first().map(|item| item.question.clone());

    let mut answers = response.answers.clone();
    if answers.is_empty() {
        if let (Some(raw_answer), Some(fallback)) =
            (response.raw_answer.as_deref().filter(|a| !a.is_empty()), fallback_question)
        {
            answers.insert(fallback, raw_answer.to_string());
        }
    }

    let mut annotations_object = serde_json::Map::new();
    for (key, annotation) in &response.annotations {
        let mut object = serde_json::Map::new();
        if let Some(preview) = annotation.preview.as_deref().filter(|p| !p.is_empty()) {
            object.insert("preview".to_string(), serde_json::Value::String(preview.to_string()));
        }
        if let Some(notes) = annotation.notes.as_deref().filter(|n| !n.is_empty()) {
            object.insert("notes".to_string(), serde_json::Value::String(notes.to_string()));
        }
        if !object.is_empty() {
            annotations_object.insert(key.clone(), serde_json::Value::Object(object));
        }
    }

    let answers_value: serde_json::Value = serde_json::Value::Object(
        answers
            .into_iter()
            .map(|(key, value)| (key, serde_json::Value::String(value)))
            .collect(),
    );

    match payload.tool_input.as_ref() {
        Some(serde_json::Value::Object(existing_object)) => {
            let mut updated = existing_object.clone();
            updated.insert("answers".to_string(), answers_value);
            if !annotations_object.is_empty() {
                updated.insert(
                    "annotations".to_string(),
                    serde_json::Value::Object(annotations_object),
                );
            }
            serde_json::Value::Object(updated)
        }
        _ => {
            let mut root = serde_json::Map::new();
            root.insert("answers".to_string(), answers_value);
            root.insert(
                "annotations".to_string(),
                serde_json::Value::Object(annotations_object),
            );
            serde_json::Value::Object(root)
        }
    }
}

// ---------------------------------------------------------------------------
// Builder shims used above to mirror Swift struct construction sites
// ---------------------------------------------------------------------------

impl crate::events::PermissionRequest {
    fn with_tool_fields(mut self, tool_name: Option<String>, tool_use_id: Option<String>) -> Self {
        self.tool_name = tool_name;
        self.tool_use_id = tool_use_id;
        self
    }

    fn with_allow_once_titles(mut self) -> Self {
        self.primary_action_title = "Allow Once".to_string();
        self
    }

    fn with_suggested_updates(mut self, updates: Vec<crate::events::ClaudePermissionUpdate>) -> Self {
        self.suggested_updates = updates;
        self
    }
}
