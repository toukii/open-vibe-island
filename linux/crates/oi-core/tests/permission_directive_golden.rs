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

//! Golden fixtures for the resolvePermission directive encoding + the
//! pending-approval timeout/release state machine.
//!
//! Sources of truth (read-only Swift):
//! - `Tests/OpenIslandCoreTests/ClaudeHooksTests.claudeHookOutputEncoder
//!   EncodesPermissionDecision` (deny message + interrupt) and
//!   `…ReturnsAllowDirectiveAfterApproval` (allow with `updatedInput ==
//!   toolInput`, empty `updatedPermissions`).
//! - `Tests/OpenIslandCoreTests/CodexHooksTests.codexHookOutputEncoder
//!   EncodesPermissionRequest{Allow,Deny}Decision` + the legacy block output
//!   (`docs/hooks.md`: `{"decision":"block","reason":…}`).
//! - `docs/hooks.md` "PermissionRequest directive response" — the exact
//!   stdout shapes Claude Code parses. The Swift encoders set
//!   `.sortedKeys`; serde_json's map is sorted too, so the golden strings
//!   here are byte-exact against what the hook CLI writes.
//!
//! Timeout semantics (`docs/hooks.md` "Timeout Policy"): the blocking wait
//! lives on the hook CLI side (45 s / 1 h codex / 24 h claude tiers); the
//! bridge releases a pending approval when its hook client disconnects —
//! which is exactly what a hook timeout or a dead hook looks like to the
//! server — and a later resolve becomes the "no longer active" no-op that
//! drops the UI card.

use oi_core::bridge::{BridgeActions, BridgeCore, ClientId};
use oi_core::events::{AgentEvent, PermissionResolution, SessionPhase, Timestamp};
use oi_core::payloads::{
    ClaudeHookDirective, ClaudeHookEventName, ClaudeHookOutput, ClaudeHookPayload,
    ClaudePermissionRequestDecision, CodexHookDirective, CodexHookEventName, CodexHookOutput,
    CodexHookPayload, CodexPermissionDecision,
};
use oi_core::transport::{BridgeCommand, BridgeResponse};

fn now_at(step: u64) -> Timestamp {
    Timestamp::from_millis(1_700_000_000_000 + step as i64 * 1_000)
}

fn claude_payload(event: ClaudeHookEventName, session: &str) -> ClaudeHookPayload {
    ClaudeHookPayload {
        cwd: "/tmp/worktree".into(),
        hook_event_name: event,
        session_id: session.into(),
        ..Default::default()
    }
}

fn codex_payload(event: CodexHookEventName, session: &str) -> CodexHookPayload {
    CodexHookPayload {
        cwd: "/tmp/project".into(),
        hook_event_name: event,
        model: "gpt-5-codex".into(),
        session_id: session.into(),
        ..Default::default()
    }
}

fn response_to(actions: &BridgeActions, client: ClientId) -> Option<&BridgeResponse> {
    actions
        .responses
        .iter()
        .find(|(to, _)| *to == client)
        .map(|(_, response)| response)
}

// ---------------------------------------------------------------------------
// Golden stdout lines — Claude PermissionRequest (docs/hooks.md shapes)
// ---------------------------------------------------------------------------

/// Deny with message + interrupt: the sample from ClaudeHooksTests
/// .claudeHookOutputEncoderEncodesPermissionDecision, byte-exact.
#[test]
fn golden_claude_permission_deny_stdout_line() {
    let directive = ClaudeHookDirective::PermissionRequest(
        ClaudePermissionRequestDecision::Deny {
            message: Some("Permission denied in Open Island.".into()),
            interrupt: true,
        },
    );
    let bytes = ClaudeHookOutput::encode(&directive).unwrap().unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        concat!(
            r#"{"continue":true,"hookSpecificOutput":{"decision":{"behavior":"deny",""#,
            r#"interrupt":true,"message":"Permission denied in Open Island."},"#,
            r#""hookEventName":"PermissionRequest"},"suppressOutput":true}"#,
            "\n",
        ),
    );
}

/// Allow carrying the original tool input round-trip: the response sample
/// from ClaudeHooksTests.…ReturnsAllowDirectiveAfterApproval — hook resolves
/// allowOnce with no edited input, the directive repeats the tool's own
/// input as `updatedInput` so Claude proceeds unchanged.
#[test]
fn golden_claude_permission_allow_stdout_line_with_updated_input() {
    let directive = ClaudeHookDirective::PermissionRequest(
        ClaudePermissionRequestDecision::Allow {
            updated_input: Some(serde_json::json!({ "command": "ls -la" })),
            updated_permissions: Vec::new(),
        },
    );
    let bytes = ClaudeHookOutput::encode(&directive).unwrap().unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        r#"{"continue":true,"hookSpecificOutput":{"decision":{"behavior":"allow","updatedInput":{"command":"ls -la"}},"hookEventName":"PermissionRequest"},"suppressOutput":true}"#.to_owned() + "\n",
    );
}

/// Bare allow (no edited input, no permission updates): every optional key
/// is omitted, `behavior` is the whole decision.
#[test]
fn golden_claude_permission_allow_stdout_line_minimal() {
    let bytes = ClaudeHookOutput::encode(&ClaudeHookDirective::PermissionRequest(
        ClaudePermissionRequestDecision::Allow {
            updated_input: None,
            updated_permissions: Vec::new(),
        },
    ))
    .unwrap()
    .unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        r#"{"continue":true,"hookSpecificOutput":{"decision":{"behavior":"allow"},"hookEventName":"PermissionRequest"},"suppressOutput":true}"#.to_owned() + "\n",
    );
}

// ---------------------------------------------------------------------------
// Golden stdout lines — Codex directives (CodexHooksTests samples)
// ---------------------------------------------------------------------------

#[test]
fn golden_codex_permission_decisions_stdout_lines() {
    // codexHookOutputEncoderEncodesPermissionRequestAllowDecision
    let allow = CodexHookOutput::encode(&CodexHookDirective::PermissionRequest(
        CodexPermissionDecision::Allow,
    ))
    .unwrap()
    .unwrap();
    assert_eq!(
        String::from_utf8(allow).unwrap(),
        r#"{"continue":true,"hookSpecificOutput":{"decision":{"behavior":"allow"},"hookEventName":"PermissionRequest"}}"#.to_owned() + "\n",
    );

    // codexHookOutputEncoderEncodesPermissionRequestDenyDecision
    let deny = CodexHookOutput::encode(&CodexHookDirective::PermissionRequest(
        CodexPermissionDecision::Deny {
            message: Some("Use a narrower patch.".into()),
        },
    ))
    .unwrap()
    .unwrap();
    assert_eq!(
        String::from_utf8(deny).unwrap(),
        r#"{"continue":true,"hookSpecificOutput":{"decision":{"behavior":"deny","message":"Use a narrower patch."},"hookEventName":"PermissionRequest"}}"#.to_owned() + "\n",
    );

    // Legacy PreToolUse block output (docs/hooks.md).
    let block = CodexHookOutput::encode(&CodexHookDirective::Deny {
        reason: "Blocked by Open Island".into(),
    })
    .unwrap()
    .unwrap();
    assert_eq!(
        String::from_utf8(block).unwrap(),
        r#"{"decision":"block","reason":"Blocked by Open Island"}"#.to_owned() + "\n",
    );
}

// ---------------------------------------------------------------------------
// Full-loop fixtures — resolvePermission → BridgeResponse → stdout bytes
// ---------------------------------------------------------------------------

/// The exact ClaudeHooksTests.…ReturnsAllowDirectiveAfterApproval flow:
/// preToolUse acks, PermissionRequest parks, the UI resolves allowOnce, and
/// the blocked hook receives `.claudeHookDirective(.permissionRequest(.allow
/// (updatedInput == toolInput, updatedPermissions == [])))` — here carried
/// all the way to the stdout bytes.
#[test]
fn resolve_allow_round_trips_to_the_swift_allow_response() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let ui = ClientId(1);

    let ack = core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook({
            let mut payload = claude_payload(ClaudeHookEventName::PreToolUse, "claude-session-1");
            payload.tool_name = Some("Bash".into());
            payload.tool_input = Some(serde_json::json!({ "command": "ls -la" }));
            payload.tool_use_id = Some("tool-use-1".into());
            payload
        }),
        now_at(1),
    );
    assert_eq!(response_to(&ack, hook), Some(&BridgeResponse::Acknowledged));

    let parked = core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook({
            let mut payload = claude_payload(
                ClaudeHookEventName::PermissionRequest,
                "claude-session-1",
            );
            payload.tool_name = Some("Bash".into());
            payload.tool_input = Some(serde_json::json!({ "command": "ls -la" }));
            payload
        }),
        now_at(2),
    );
    assert!(response_to(&parked, hook).is_none(), "hook parks");
    let request = parked
        .broadcast
        .iter()
        .find_map(|event| match event {
            AgentEvent::PermissionRequested(payload) => Some(payload),
            _ => None,
        })
        .expect("permissionRequested broadcast");
    // Swift assertions on the event: toolName/toolUseID correlation and the
    // Allow Once primary action title.
    assert_eq!(request.request.tool_name.as_deref(), Some("Bash"));
    assert_eq!(request.request.tool_use_id.as_deref(), Some("tool-use-1"));
    assert_eq!(request.request.primary_action_title, "Allow Once");

    let resolve = core.handle_command(
        ui,
        BridgeCommand::ResolvePermission {
            session_id: "claude-session-1".into(),
            resolution: PermissionResolution::allow_once(),
        },
        now_at(3),
    );
    assert_eq!(response_to(&resolve, ui), Some(&BridgeResponse::Acknowledged));

    let BridgeResponse::ClaudeHookDirective(ClaudeHookDirective::PermissionRequest(
        ClaudePermissionRequestDecision::Allow {
            updated_input,
            updated_permissions,
        },
    )) = response_to(&resolve, hook).expect("directive for the blocked hook")
    else {
        panic!("expected a claude permissionRequest directive");
    };
    // Swift: updatedPermissions.isEmpty && updatedInput == toolInput.
    assert!(updated_permissions.is_empty());
    assert_eq!(updated_input.as_ref(), Some(&serde_json::json!({ "command": "ls -la" })));

    // And the stdout line those bytes produce is the golden allow shape.
    let directive = ClaudeHookDirective::PermissionRequest(
        ClaudePermissionRequestDecision::Allow {
            updated_input: updated_input.clone(),
            updated_permissions: updated_permissions.clone(),
        },
    );
    let bytes = ClaudeHookOutput::encode(&directive).unwrap().unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["hookSpecificOutput"]["decision"]["behavior"], "allow");
    assert_eq!(
        value["hookSpecificOutput"]["decision"]["updatedInput"]["command"],
        "ls -la"
    );

    // The reducer moved the session out of the approval wait.
    let session = core.state.session("claude-session-1").unwrap();
    assert_eq!(session.phase, SessionPhase::Running);
    assert!(session.permission_request.is_none(), "approval card drops");
}

/// The deny twin, interrupt flavor: deny(message, interrupt: true) reaches
/// the hook as the golden deny decision, the session completes with the
/// deny message.
#[test]
fn resolve_deny_round_trips_to_the_swift_deny_response() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let ui = ClientId(1);

    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(
            ClaudeHookEventName::PreToolUse,
            "claude-deny-1",
        )),
        now_at(1),
    );
    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(
            ClaudeHookEventName::PermissionRequest,
            "claude-deny-1",
        )),
        now_at(2),
    );

    let resolve = core.handle_command(
        ui,
        BridgeCommand::ResolvePermission {
            session_id: "claude-deny-1".into(),
            resolution: PermissionResolution::deny_with(
                Some("Permission denied in Open Island.".into()),
                true,
            ),
        },
        now_at(3),
    );

    let BridgeResponse::ClaudeHookDirective(ClaudeHookDirective::PermissionRequest(
        ClaudePermissionRequestDecision::Deny { message, interrupt },
    )) = response_to(&resolve, hook).expect("directive for the blocked hook")
    else {
        panic!("expected a claude deny directive");
    };
    assert_eq!(message.as_deref(), Some("Permission denied in Open Island."));
    assert!(*interrupt);

    let bytes = ClaudeHookOutput::encode(&ClaudeHookDirective::PermissionRequest(
        ClaudePermissionRequestDecision::Deny {
            message: message.clone(),
            interrupt: *interrupt,
        },
    ))
    .unwrap()
    .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["hookSpecificOutput"]["decision"]["behavior"], "deny");
    assert_eq!(value["hookSpecificOutput"]["decision"]["interrupt"], true);

    let session = core.state.session("claude-deny-1").unwrap();
    assert_eq!(session.phase, SessionPhase::Completed);
}

// ---------------------------------------------------------------------------
// Timeout / release state machine
// ---------------------------------------------------------------------------

/// The hook's 24 h (claude) / 1 h (codex) / 45 s wait fires client-side; to
/// the bridge that is a hook-client disconnect. The pending approval is
/// released (`BridgeServer.removeClients` cleanup), so a late UI resolve is
/// the "no longer active" no-op instead of replying to a dead socket.
#[test]
fn hook_timeout_disconnect_releases_pending_and_late_resolve_is_noop() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let ui = ClientId(1);

    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(
            ClaudeHookEventName::PreToolUse,
            "claude-timeout-1",
        )),
        now_at(1),
    );
    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(
            ClaudeHookEventName::PermissionRequest,
            "claude-timeout-1",
        )),
        now_at(2),
    );
    // …45 s / 24 h later, the hook CLI's socket wait expires and it exits;
    // its connection drops.
    core.handle_disconnect(hook);
    let session = core.state.session("claude-timeout-1").unwrap();
    assert_eq!(
        session.phase,
        SessionPhase::WaitingForApproval,
        "the card stays up until the release is observed"
    );

    // The user clicks Allow on a card whose hook is already gone.
    let resolve = core.handle_command(
        ui,
        BridgeCommand::ResolvePermission {
            session_id: "claude-timeout-1".into(),
            resolution: PermissionResolution::allow_once(),
        },
        now_at(3),
    );
    assert_eq!(response_to(&resolve, ui), Some(&BridgeResponse::Acknowledged));
    assert!(
        resolve
            .responses
            .iter()
            .all(|(to, _)| *to == ui),
        "no directive may be routed to the dead hook client"
    );
    assert!(matches!(
        resolve.broadcast.as_slice(),
        [AgentEvent::ActionableStateResolved(payload)]
            if payload.summary == "Permission request is no longer active."
    ));
    let session = core.state.session("claude-timeout-1").unwrap();
    assert_ne!(session.phase, SessionPhase::WaitingForApproval, "card dropped");
}

/// A new hook event for the same session supersedes the pending approval
/// (`clearStaleClaudeInteraction`): the card resolves itself with
/// "Approval was handled outside Open Island." and the late resolve is a
/// no-op.
#[test]
fn stale_claude_interaction_cleared_by_next_hook_event() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let ui = ClientId(1);

    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(
            ClaudeHookEventName::PreToolUse,
            "claude-stale-1",
        )),
        now_at(1),
    );
    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(
            ClaudeHookEventName::PermissionRequest,
            "claude-stale-1",
        )),
        now_at(2),
    );
    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(
            ClaudeHookEventName::Stop,
            "claude-stale-1",
        )),
        now_at(3),
    );

    let resolve = core.handle_command(
        ui,
        BridgeCommand::ResolvePermission {
            session_id: "claude-stale-1".into(),
            resolution: PermissionResolution::allow_once(),
        },
        now_at(4),
    );
    assert!(
        resolve
            .broadcast
            .iter()
            .any(|event| matches!(
                event,
                AgentEvent::ActionableStateResolved(payload)
                    if payload.summary == "Permission request is no longer active."
            )),
        "late resolve after the stale release is the no-op path"
    );
}

/// Timeout tiers on the payload decoders (`docs/hooks.md` "Timeout Policy"):
/// ordinary managed hooks wait 45 s; Claude PermissionRequest parks 24 h so
/// the user can review in the island; Codex PermissionRequest parks 1 h.
#[test]
fn payload_timeout_tiers_match_hooks_doc() {
    let claude_permission = claude_payload(ClaudeHookEventName::PermissionRequest, "s");
    assert_eq!(claude_permission.client_timeout_secs(), 24 * 60 * 60);
    let claude_ordinary = claude_payload(ClaudeHookEventName::PostToolUse, "s");
    assert_eq!(claude_ordinary.client_timeout_secs(), 45);

    let codex_permission = codex_payload(CodexHookEventName::PermissionRequest, "s");
    assert_eq!(codex_permission.client_timeout_secs(), 60 * 60);
    let codex_ordinary = codex_payload(CodexHookEventName::PreToolUse, "s");
    assert_eq!(codex_ordinary.client_timeout_secs(), 45);
}
