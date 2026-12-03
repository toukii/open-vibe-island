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

//! Approval state machine + real-socket end-to-end coverage.
//!
//! Ports the Swift integration tests (`claudePermissionRequestReturns
//! AllowDirectiveAfterApproval`, `codexPreToolUseWaitsForApprovalAndReturns
//! DenyDirective`, `codexPermissionRequestReturns{Allow,Deny}Directive…`,
//! `bridgeQuestionCommandEmitsQuestionEventForExistingSession`) on top of
//! `BridgeCore`, plus one test that runs a live socket listener + hook client
//! through the full loop. (The `oi-hooks` CLI fail-open/skip contracts live in
//! `oi-hooks/tests/cli.rs` — `CARGO_BIN_EXE_` is package-local.)

use oi_core::bridge::{BridgeActions, BridgeCore, ClientId};
use oi_core::events::{
    AgentEvent, PermissionResolution, QuestionPrompt, QuestionPromptResponse, SessionPhase,
    Timestamp,
};
use oi_core::payloads::{
    ClaudeHookDirective, ClaudeHookEventName, ClaudeHookPayload, ClaudePermissionRequestDecision,
    CodexHookDirective, CodexHookEventName, CodexHookPayload, CodexPermissionDecision,
    OpenCodeHookDirective, OpenCodeHookPayload,
};
use oi_core::transport::{
    BridgeCommand, BridgeCommandClient, BridgeEnvelope, BridgeListener, BridgeResponse,
    BridgeSocketLocation,
};
use std::os::unix::io::AsRawFd;
use std::time::Duration;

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

/// Swift: claudePermissionRequestReturnsAllowDirectiveAfterApproval.
#[test]
fn claude_permission_request_returns_allow_directive_after_approval() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let observer = ClientId(1);

    // Session must exist first (preToolUse runs before PermissionRequest).
    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(ClaudeHookEventName::PreToolUse, "claude-session-1")),
        now_at(1),
    );

    let actions = core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(
            ClaudeHookEventName::PermissionRequest,
            "claude-session-1",
        )),
        now_at(2),
    );
    // The hook gets no response yet — it blocks while the UI decides.
    assert!(response_to(&actions, hook).is_none());
    assert!(matches!(
        actions.broadcast.last(),
        Some(AgentEvent::PermissionRequested(_))
    ));

    let mut session = core.state.session("claude-session-1").unwrap().clone();
    session.phase = SessionPhase::WaitingForApproval;
    session.permission_request = Some(
        oi_core::events::PermissionRequest::new("Allow Bash", "summary", "path")
    );
    // (the reducer mirrored this through the emitted event in a real app)

    let resolve = core.handle_command(
        observer,
        BridgeCommand::ResolvePermission {
            session_id: "claude-session-1".into(),
            resolution: PermissionResolution::allow_once(),
        },
        now_at(3),
    );

    match response_to(&resolve, hook) {
        Some(BridgeResponse::ClaudeHookDirective(ClaudeHookDirective::PermissionRequest(
            ClaudePermissionRequestDecision::Allow {
                updated_input,
                updated_permissions,
            },
        ))) => {
            assert!(updated_input.is_none());
            assert!(updated_permissions.is_empty());
        }
        other => panic!("expected allow directive for the blocked hook, got {other:?}"),
    }
    assert_eq!(
        response_to(&resolve, observer),
        Some(&BridgeResponse::Acknowledged)
    );
    assert!(matches!(
        resolve.broadcast.last(),
        Some(AgentEvent::ActivityUpdated(_))
    ));
    assert!(core.state.session("claude-session-1").unwrap().phase == SessionPhase::Running);
}

/// Swift: claudePermissionRequest deny path — interrupt flag rides along.
#[test]
fn claude_permission_request_deny_includes_message_and_interrupt() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let observer = ClientId(1);

    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(ClaudeHookEventName::PreToolUse, "s")),
        now_at(1),
    );
    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(ClaudeHookEventName::PermissionRequest, "s")),
        now_at(2),
    );

    let resolve = core.handle_command(
        observer,
        BridgeCommand::ResolvePermission {
            session_id: "s".into(),
            resolution: PermissionResolution::deny_with(
                Some("Permission denied in Open Island.".into()),
                true,
            ),
        },
        now_at(3),
    );

    match response_to(&resolve, hook) {
        Some(BridgeResponse::ClaudeHookDirective(ClaudeHookDirective::PermissionRequest(
            ClaudePermissionRequestDecision::Deny { message, interrupt },
        ))) => {
            assert_eq!(message.as_deref(), Some("Permission denied in Open Island."));
            assert!(*interrupt);
        }
        other => panic!("expected deny directive, got {other:?}"),
    }
    let completed = resolve
        .broadcast
        .iter()
        .find_map(|event| match event {
            AgentEvent::SessionCompleted(payload) => Some(payload),
            _ => None,
        })
        .expect("deny completes the session");
    assert_eq!(completed.summary, "Permission denied in Open Island.");
}

/// Swift: codexPreToolUseWaitsForApprovalAndReturnsDenyDirective — deny on
/// PreToolUse encodes the legacy block output.
#[test]
fn codex_pre_tool_use_waits_for_approval_and_deny_encodes_block() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let observer = ClientId(1);

    let actions = core.handle_command(
        hook,
        BridgeCommand::ProcessCodexHook(codex_payload(CodexHookEventName::PreToolUse, "codex-1")),
        now_at(1),
    );
    // Blocked: no response for the hook yet.
    assert!(response_to(&actions, hook).is_none());
    assert!(matches!(
        actions.broadcast.last(),
        Some(AgentEvent::PermissionRequested(_))
    ));

    let resolve = core.handle_command(
        observer,
        BridgeCommand::ResolvePermission {
            session_id: "codex-1".into(),
            resolution: PermissionResolution::deny(Some("Not in this repo.".into())),
        },
        now_at(2),
    );

    assert_eq!(
        response_to(&resolve, hook),
        Some(&BridgeResponse::CodexHookDirective(CodexHookDirective::Deny {
            reason: "Not in this repo.".into(),
        }))
    );
    // Legacy block output shape from docs/hooks.md.
    let bytes = oi_core::payloads::CodexHookOutput::encode(&CodexHookDirective::Deny {
        reason: "Not in this repo.".into(),
    })
    .unwrap()
    .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["decision"], serde_json::json!("block"));
    assert_eq!(value["reason"], serde_json::json!("Not in this repo."));
}

/// Swift: codexPermissionRequestReturnsAllowDirectiveAfterApproval +
/// ReturnsDenyDirectiveAfterRejection.
#[test]
fn codex_permission_request_resolves_to_allow_and_deny_directives() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let observer = ClientId(1);

    core.handle_command(
        hook,
        BridgeCommand::ProcessCodexHook(codex_payload(CodexHookEventName::PermissionRequest, "codex-allow")),
        now_at(1),
    );
    let allow = core.handle_command(
        observer,
        BridgeCommand::ResolvePermission {
            session_id: "codex-allow".into(),
            resolution: PermissionResolution::allow_once(),
        },
        now_at(2),
    );
    assert_eq!(
        response_to(&allow, hook),
        Some(&BridgeResponse::CodexHookDirective(CodexHookDirective::PermissionRequest(
            CodexPermissionDecision::Allow
        )))
    );
    let session = core.state.session("codex-allow").unwrap();
    assert_eq!(session.phase, SessionPhase::Running);
    assert_eq!(
        session.summary,
        "Permission approved. Codex continued the tool."
    );

    core.handle_command(
        hook,
        BridgeCommand::ProcessCodexHook(codex_payload(CodexHookEventName::PermissionRequest, "codex-deny")),
        now_at(3),
    );
    let deny = core.handle_command(
        observer,
        BridgeCommand::ResolvePermission {
            session_id: "codex-deny".into(),
            resolution: PermissionResolution::deny(None),
        },
        now_at(4),
    );
    assert!(matches!(
        response_to(&deny, hook),
        Some(BridgeResponse::CodexHookDirective(CodexHookDirective::PermissionRequest(
            CodexPermissionDecision::Deny { .. }
        )))
    ));
    let session = core.state.session("codex-deny").unwrap();
    assert_eq!(session.phase, SessionPhase::Completed);
    assert_eq!(session.summary, "Permission denied in Open Island.");
}

/// Resolving a session with nothing pending emits the no-op event.
#[test]
fn resolving_without_pending_emits_actionable_state_resolved() {
    let mut core = BridgeCore::new();
    let observer = ClientId(1);

    let actions = core.handle_command(
        observer,
        BridgeCommand::ResolvePermission {
            session_id: "ghost".into(),
            resolution: PermissionResolution::allow_once(),
        },
        now_at(1),
    );
    assert!(matches!(
        actions.broadcast.as_slice(),
        [AgentEvent::ActionableStateResolved(_)]
    ));
    assert_eq!(
        response_to(&actions, observer),
        Some(&BridgeResponse::Acknowledged)
    );
}

/// Disconnecting the blocked hook client releases its pending approval
/// (BridgeServer.swift removeClients cleanup), so a later resolve becomes a
/// no-op instead of replying to a dead socket.
#[test]
fn hook_disconnect_releases_pending_approval() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let observer = ClientId(1);

    core.handle_command(
        hook,
        BridgeCommand::ProcessCodexHook(codex_payload(CodexHookEventName::PermissionRequest, "codex-1")),
        now_at(1),
    );
    core.handle_disconnect(hook);

    let resolve = core.handle_command(
        observer,
        BridgeCommand::ResolvePermission {
            session_id: "codex-1".into(),
            resolution: PermissionResolution::allow_once(),
        },
        now_at(2),
    );
    assert!(matches!(
        resolve.broadcast.as_slice(),
        [AgentEvent::ActionableStateResolved(_)]
    ));
    assert!(resolve
        .responses
        .iter()
        .all(|(to, _)| *to == observer));
}

/// Swift: openCode permission round trip — allow → directive.type "allow",
/// deny → {"type":"deny","reason"}; the plugin reads `response.directive`.
#[test]
fn opencode_permission_round_trip_matches_plugin_expectations() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let observer = ClientId(1);

    let payload = OpenCodeHookPayload {
        hook_event_name: oi_core::payloads::OpenCodeHookEventName::PermissionRequest,
        session_id: "opencode-1".into(),
        cwd: "/tmp/repo".into(),
        tool_name: Some("bash".into()),
        tool_input: Some(r#"{"command":"rm -rf dist"}"#.into()),
        permission_title: Some("Run bash command".into()),
        permission_description: Some("OpenCode wants to remove the dist directory.".into()),
        ..Default::default()
    };
    core.handle_command(hook, BridgeCommand::ProcessOpenCodeHook(payload), now_at(1));

    let allow = core.handle_command(
        observer,
        BridgeCommand::ResolvePermission {
            session_id: "opencode-1".into(),
            resolution: PermissionResolution::allow_once(),
        },
        now_at(2),
    );
    assert_eq!(
        response_to(&allow, hook),
        Some(&BridgeResponse::OpenCodeHookDirective(
            OpenCodeHookDirective::Allow
        ))
    );

    // And the deny shape the plugin parses (`directive.type === "deny"`).
    let encoded = serde_json::to_value(&OpenCodeHookDirective::Deny {
        reason: Some("Too destructive.".into()),
    })
    .unwrap();
    assert_eq!(
        encoded,
        serde_json::json!({"type": "deny", "reason": "Too destructive."})
    );
}

/// Swift: bridgeQuestionCommandEmitsQuestionEventForExistingSession +
/// claudeAskUserQuestionReturnsUpdatedAnswers.
#[test]
fn answer_question_merges_answers_into_claude_tool_input() {
    let mut core = BridgeCore::new();
    let hook = ClientId(100);
    let observer = ClientId(1);

    let mut payload =
        claude_payload(ClaudeHookEventName::PermissionRequest, "claude-q");
    payload.tool_name = Some("AskUserQuestion".into());
    payload.tool_input = Some(serde_json::json!({
        "questions": [{
            "question": "Which environment?",
            "header": "Env",
            "options": [
                {"label": "Production"},
                {"label": "Staging"},
            ],
        }]
    }));

    core.handle_command(
        hook,
        BridgeCommand::ProcessClaudeHook(claude_payload(ClaudeHookEventName::PreToolUse, "claude-q")),
        now_at(1),
    );
    let question = core.handle_command(hook, BridgeCommand::ProcessClaudeHook(payload), now_at(2));
    assert!(matches!(
        question.broadcast.last(),
        Some(AgentEvent::QuestionAsked(_))
    ));
    assert!(response_to(&question, hook).is_none());

    let answer = core.handle_command(
        observer,
        BridgeCommand::AnswerQuestion {
            session_id: "claude-q".into(),
            response: QuestionPromptResponse {
                raw_answer: None,
                answers: [("Which environment?".to_string(), "Staging".to_string())]
                    .into_iter()
                    .collect(),
                annotations: Default::default(),
            },
        },
        now_at(3),
    );

    match response_to(&answer, hook) {
        Some(BridgeResponse::ClaudeHookDirective(ClaudeHookDirective::PermissionRequest(
            ClaudePermissionRequestDecision::Allow { updated_input, .. },
        ))) => {
            let input = updated_input.as_ref().expect("answers ride on updatedInput");
            assert_eq!(input["answers"]["Which environment?"], serde_json::json!("Staging"));
        }
        other => panic!("expected allow directive with merged answers, got {other:?}"),
    }
}

/// requestQuestion only emits for sessions the bridge already tracks.
#[test]
fn request_question_requires_existing_session() {
    let mut core = BridgeCore::new();
    let client = ClientId(1);

    let missing = core.handle_command(
        client,
        BridgeCommand::RequestQuestion {
            session_id: "ghost".into(),
            prompt: QuestionPrompt::with_options("Which env?", vec!["A".into()]),
        },
        now_at(1),
    );
    assert!(missing.broadcast.is_empty());
    assert_eq!(
        response_to(&missing, client),
        Some(&BridgeResponse::Acknowledged)
    );

    core.handle_command(
        client,
        BridgeCommand::ProcessCodexHook(codex_payload(CodexHookEventName::SessionStart, "s")),
        now_at(2),
    );
    let present = core.handle_command(
        client,
        BridgeCommand::RequestQuestion {
            session_id: "s".into(),
            prompt: QuestionPrompt::with_options("Which env?", vec!["A".into()]),
        },
        now_at(3),
    );
    assert!(matches!(
        present.broadcast.as_slice(),
        [AgentEvent::QuestionAsked(_)]
    ));
}

/// Full loop over a real Unix socket: listener + BridgeCore in a thread,
/// observer registers, hook client blocks, approval resolves, hook receives
/// the directive, observer sees the events (claudePermissionRequestReturns
/// AllowDirectiveAfterApproval's socket-level twin).
#[test]
fn socket_end_to_end_permission_loop() {
    let socket_path = BridgeSocketLocation::unique_test_path();
    let listener = BridgeListener::bind(&socket_path).expect("bind test socket");
    let server = std::thread::spawn(move || {
        let mut core = BridgeCore::new();
        let (hook_stream, _) = listener.accept().expect("hook connects");
        // The observer connects on a second connection once the hook parked.
        let (observer_stream, _) = listener.accept().expect("observer connects");
        serve_socket_clients(
            &mut core,
            hook_stream,
            ClientId(100),
            observer_stream,
            ClientId(101),
        );
    });

    // Hook client: PermissionRequest. It blocks until the directive arrives.
    let hook_path = socket_path.clone();
    let hook_thread = std::thread::spawn(move || {
        let client = BridgeCommandClient::at_path(&hook_path);
        let mut payload = claude_payload(ClaudeHookEventName::PermissionRequest, "claude-e2e");
        payload.tool_name = Some("Bash".into());
        payload.tool_input = Some(serde_json::json!({ "command": "ls -la" }));
        client.send(
            BridgeCommand::ProcessClaudeHook(payload),
            Duration::from_secs(15),
        )
    });

    // Give the hook time to park, then act as the UI observer.
    std::thread::sleep(Duration::from_millis(200));
    let mut observer = oi_core::transport::BridgeObserverClient::connect(&socket_path)
        .expect("observer connects");
    observer.register_observer().expect("register");

    observer
        .send_command(BridgeCommand::ResolvePermission {
            session_id: "claude-e2e".into(),
            resolution: PermissionResolution::allow_once(),
        })
        .expect("resolve");

    let directive = hook_thread
        .join()
        .expect("hook thread")
        .expect("hook receives directive");
    assert!(matches!(
        directive,
        BridgeResponse::ClaudeHookDirective(ClaudeHookDirective::PermissionRequest(
            ClaudePermissionRequestDecision::Allow { .. }
        ))
    ));

    // The directive line the hook CLI would print (docs/hooks.md shape):
    let unwrapped = match &directive {
        BridgeResponse::ClaudeHookDirective(claude_directive) => claude_directive.clone(),
        other => panic!("expected claude directive, got {other:?}"),
    };
    let bytes = oi_core::payloads::ClaudeHookOutput::encode(&unwrapped)
        .unwrap()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        value["hookSpecificOutput"]["decision"]["behavior"],
        serde_json::json!("allow")
    );

    server.join().expect("server thread");
}

/// Minimal two-connection server used by the e2e test: accepts the hook and
/// observer connections up front, then loops reading commands from both, feeds
/// them to BridgeCore, and routes each response to the client it is addressed
/// to — a directive for the blocked hook must never leak onto the observer's
/// stream and vice versa. The loop runs until the hook's pending approval
/// resolves (its directive is delivered) or the deadline passes.
fn serve_socket_clients(
    core: &mut BridgeCore,
    hook_stream: std::os::unix::net::UnixStream,
    hook_id: ClientId,
    observer_stream: std::os::unix::net::UnixStream,
    observer_id: ClientId,
) {
    use std::io::Read;

    let mut streams = [(hook_stream, hook_id), (observer_stream, observer_id)];
    let mut buffers = [Vec::<u8>::new(), Vec::<u8>::new()];
    let mut scan_cursors = [0usize, 0usize];
    for (stream, _) in &streams {
        stream.set_nonblocking(true).expect("nonblocking test sockets");
    }

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut hook_resolved = false;
    while std::time::Instant::now() < deadline && !hook_resolved {
        for index in 0..streams.len() {
            let client_id = streams[index].1;
            let mut chunk = [0u8; 8_192];
            match streams[index].0.read(&mut chunk) {
                Ok(0) | Err(_) => {}
                Ok(read) => buffers[index].extend_from_slice(&chunk[..read]),
            }
            if buffers[index].is_empty() {
                continue;
            }
            let envelopes =
                match oi_core::transport::BridgeCodec::decode_lines(&mut buffers[index], &mut scan_cursors[index])
                {
                    Ok(envelopes) => envelopes,
                    Err(_) => return,
                };
            for envelope in envelopes {
                if let BridgeEnvelope::Command(command) = envelope {
                    let actions = core.handle_command(client_id, *command, Timestamp::now());
                    for (to, response) in actions.responses {
                        let line = oi_core::transport::BridgeCodec::encode_line(
                            &BridgeEnvelope::Response(response),
                        )
                        .unwrap();
                        let Some((target, _)) =
                            streams.iter_mut().find(|(_, id)| *id == to)
                        else {
                            continue;
                        };
                        oi_core::transport::write_all_fd(target.as_raw_fd(), &line).ok();
                        // A response addressed to the blocked hook means its
                        // approval just resolved and the directive went out.
                        if to == hook_id {
                            hook_resolved = true;
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
