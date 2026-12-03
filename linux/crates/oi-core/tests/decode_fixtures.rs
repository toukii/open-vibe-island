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

//! Golden fixtures: hook payload JSON lifted from the Swift test suite and
//! `docs/hooks.md`, decoded and translated through `BridgeCore` exactly as the
//! bridge would. The expectation tables pin the payload → `AgentEvent`
//! translation the macOS reference implements.

use oi_core::bridge::{BridgeActions, BridgeCore, ClientId};
use oi_core::events::{AgentEvent, SessionPhase, Timestamp};
use oi_core::payloads::{ClaudeHookPayload, CodexHookPayload, OpenCodeHookPayload};
use oi_core::transport::{BridgeCommand, BridgeResponse};
use std::path::Path;

const FIXTURE_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn read_fixture(family: &str, name: &str) -> Vec<u8> {
    let path = Path::new(FIXTURE_ROOT).join(family).join(format!("{name}.json"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn event_types(actions: &BridgeActions) -> Vec<&'static str> {
    actions.broadcast.iter().map(AgentEvent::type_tag).collect()
}

fn fixture_timestamp() -> Timestamp {
    Timestamp::from_millis(1_700_000_000_000)
}

// ---------------------------------------------------------------------------
// Claude family
// ---------------------------------------------------------------------------

#[test]
fn claude_fixtures_translate_to_expected_event_sequences() {
    // fixture → (event types in order, spot assertions)
    let expectations: Vec<(&str, &[&str], Box<dyn Fn(&[AgentEvent])>)> = vec![
        (
            "session-start",
            &["sessionStarted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionStarted(payload) = &events[0] else {
                    panic!("expected sessionStarted");
                };
                assert_eq!(payload.initial_phase, SessionPhase::Completed);
                assert_eq!(payload.summary, "Started Claude Code session in demo-repo.");
                assert_eq!(payload.tool, oi_core::events::AgentTool::ClaudeCode);
            }),
        ),
        (
            "session-start-resume",
            &["sessionStarted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionStarted(payload) = &events[0] else {
                    panic!("expected sessionStarted");
                };
                assert_eq!(payload.summary, "Resumed Claude Code session in demo-repo.");
            }),
        ),
        (
            "session-start-clear",
            &["sessionStarted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionStarted(payload) = &events[0] else {
                    panic!("expected sessionStarted");
                };
                assert_eq!(payload.summary, "Cleared Claude Code context in demo-repo.");
            }),
        ),
        (
            "session-start-compact",
            &["sessionStarted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionStarted(payload) = &events[0] else {
                    panic!("expected sessionStarted");
                };
                assert_eq!(payload.summary, "Compacted Claude Code context in demo-repo.");
            }),
        ),
        (
            "user-prompt-submit",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.summary, "Prompt: Fix the flaky auth tests.");
                assert_eq!(payload.phase, SessionPhase::Running);
            }),
        ),
        (
            "pre-tool-use-bash",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.summary, "Running Bash: ls -la");
            }),
        ),
        (
            "pre-tool-use-write",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                // tool_input_preview prefers file_path over content.
                assert_eq!(
                    payload.summary,
                    "Running Write: /tmp/demo-repo/src/auth/middleware.ts"
                );
            }),
        ),
        (
            "permission-request",
            &["sessionStarted", "permissionRequested"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::PermissionRequested(payload) = &events[1] else {
                    panic!("expected permissionRequested");
                };
                assert_eq!(payload.request.title, "Allow Bash");
                assert_eq!(payload.request.summary, "Claude Code wants to run Bash.");
                assert_eq!(payload.request.primary_action_title, "Allow Once");
                assert_eq!(payload.request.tool_use_id.as_deref(), Some("tool-use-1"));
            }),
        ),
        (
            "permission-request-suggestions",
            &["sessionStarted", "permissionRequested"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::PermissionRequested(payload) = &events[1] else {
                    panic!("expected permissionRequested");
                };
                assert_eq!(payload.request.suggested_updates.len(), 2);
            }),
        ),
        (
            "permission-request-ask-user-question",
            &["sessionStarted", "questionAsked"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::QuestionAsked(payload) = &events[1] else {
                    panic!("expected questionAsked");
                };
                // Two structured questions; "Other" freeform appended to each.
                assert_eq!(payload.prompt.questions.len(), 2);
                assert_eq!(payload.prompt.questions[0].header, "Env");
                assert_eq!(payload.prompt.questions[0].options.len(), 3);
                assert!(payload.prompt.questions[0].options[2].allows_freeform);
                // ClaudeHooks.swift questionPrompt: only single-question
                // prompts take the question text as the title; multi-question
                // prompts summarize the count. (The Swift source test,
                // claudeAskUserQuestionReturnsUpdatedAnswers, asserts the
                // question count and first header, not the title.)
                assert_eq!(payload.prompt.title, "Claude has 2 questions for you.");
            }),
        ),
        (
            "permission-request-exit-plan-mode",
            &["sessionStarted", "permissionRequested"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::PermissionRequested(payload) = &events[1] else {
                    panic!("expected permissionRequested");
                };
                assert_eq!(payload.request.title, "Exit plan mode");
                assert_eq!(
                    payload.request.summary,
                    "Claude wants to exit plan mode and start implementation."
                );
            }),
        ),
        (
            "post-tool-use",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert!(payload.summary.starts_with("Bash finished: "));
            }),
        ),
        (
            "post-tool-use-failure",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.summary, "cargo test exited with 101");
                assert_eq!(payload.phase, SessionPhase::Running);
            }),
        ),
        (
            "permission-denied",
            &["sessionStarted", "sessionCompleted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionCompleted(payload) = &events[1] else {
                    panic!("expected sessionCompleted");
                };
                assert_eq!(payload.summary, "User rejected the command.");
            }),
        ),
        (
            "notification",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                // Informational notifications keep the ensured session's phase.
                assert_eq!(payload.phase, SessionPhase::Completed);
                assert_eq!(payload.summary, "Claude · Claude needs your permission to use Bash");
            }),
        ),
        (
            "notification-away-summary",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                // away_summary settles a still-running session as completed.
                assert_eq!(payload.phase, SessionPhase::Completed);
                assert_eq!(payload.summary, "Claude produced an away summary.");
            }),
        ),
        (
            "notification-idle-prompt",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.phase, SessionPhase::Completed);
            }),
        ),
        (
            "stop",
            &["sessionStarted", "sessionCompleted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionCompleted(payload) = &events[1] else {
                    panic!("expected sessionCompleted");
                };
                assert_eq!(payload.summary, "Fixed the flaky auth test and verified locally.");
                assert_eq!(payload.is_session_end, None);
            }),
        ),
        (
            "stop-failure",
            &["sessionStarted", "sessionCompleted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionCompleted(payload) = &events[1] else {
                    panic!("expected sessionCompleted");
                };
                assert_eq!(payload.summary, "The turn ended with an error.");
                assert_eq!(payload.is_interrupt, Some(false));
            }),
        ),
        (
            "subagent-start",
            &["sessionStarted", "claudeSessionMetadataUpdated", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[2] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.summary, "Started general-purpose subagent.");
            }),
        ),
        (
            "subagent-stop",
            // Standalone stop on a session the server has never seen:
            // ensureClaudeSessionExists creates it as .completed, so Swift's
            // sessionWasAlreadyCompleted early-return (BridgeServer.swift
            // subagentStop) sends only the acknowledged response — no
            // activityUpdated. The removeSubagent metadata cleanup still
            // broadcasts.
            &["sessionStarted", "claudeSessionMetadataUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ClaudeSessionMetadataUpdated(payload) = &events[1] else {
                    panic!("expected claudeSessionMetadataUpdated");
                };
                assert!(payload.claude_metadata.active_subagents.is_empty());
            }),
        ),
        (
            "pre-compact",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.summary, "Claude Code is compacting the conversation.");
            }),
        ),
        (
            "session-end",
            &["sessionStarted", "sessionCompleted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionCompleted(payload) = &events[1] else {
                    panic!("expected sessionCompleted");
                };
                assert_eq!(payload.is_interrupt, Some(true));
                assert_eq!(payload.is_session_end, Some(true));
            }),
        ),
        (
            "remote-session",
            &["sessionStarted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionStarted(payload) = &events[0] else {
                    panic!("expected sessionStarted");
                };
                assert!(payload.is_remote);
                assert_eq!(
                    payload.jump_target.as_ref().unwrap().terminal_app,
                    "VS Code"
                );
            }),
        ),
        (
            "unknown-fields",
            &["sessionStarted", "activityUpdated"],
            Box::new(|_events: &[AgentEvent]| {
                // Decode tolerance: unknown wire fields are ignored.
            }),
        ),
    ];

    let client = ClientId(1);
    let now = fixture_timestamp();

    for (name, expected_types, assertions) in &expectations {
        // Swift's hook test suites run each fixture against a fresh bridge
        // (fresh localState); fixtures deliberately share session ids within
        // a family, so the per-fixture sequences only hold in isolation.
        let mut core = BridgeCore::new();
        let raw = read_fixture("claude", name);
        let payload: ClaudeHookPayload = serde_json::from_slice(&raw)
            .unwrap_or_else(|error| panic!("claude fixture {name}: {error}"));

        // The hook CLI stamps hook_source from --source; fixtures may carry it.
        let hook_source = payload.hook_source.clone().unwrap_or_else(|| "claude".to_string());
        let payload = ClaudeHookPayload {
            hook_source: Some(hook_source),
            ..payload
        };

        let actions = core.handle_command(
            client,
            BridgeCommand::ProcessClaudeHook(payload),
            now,
        );
        assert_eq!(
            event_types(&actions),
            *expected_types,
            "claude fixture {name} event sequence"
        );
        assertions(&actions.broadcast);
    }
}

#[test]
fn claude_fork_sources_resolve_their_own_agent_tool() {
    let mut core = BridgeCore::new();
    let now = fixture_timestamp();

    let raw = read_fixture("claude", "fork-source-kimi");
    let payload: ClaudeHookPayload = serde_json::from_slice(&raw).unwrap();
    let actions = core.handle_command(ClientId(1), BridgeCommand::ProcessClaudeHook(payload), now);
    let AgentEvent::SessionStarted(payload) = &actions.broadcast[0] else {
        panic!("expected sessionStarted");
    };
    assert_eq!(payload.tool, oi_core::events::AgentTool::KimiCli);
    assert_eq!(payload.title, "Kimi CLI · demo-repo");
    // Kimi's own display name shows up in the summary.
    assert_eq!(payload.summary, "Started Kimi CLI session in demo-repo.");

    let raw = read_fixture("claude", "fork-source-zcode");
    let payload: ClaudeHookPayload = serde_json::from_slice(&raw).unwrap();
    let actions = core.handle_command(ClientId(1), BridgeCommand::ProcessClaudeHook(payload), now);
    let AgentEvent::ActivityUpdated(payload) = &actions.broadcast[1] else {
        panic!("expected activityUpdated");
    };
    assert_eq!(payload.summary, "Prompt: Summarize this repository.");
}

#[test]
fn claude_subagent_hooks_with_agent_id_are_suppressed() {
    // ClaudeHooksTests: subagent tool hooks don't create duplicate sessions.
    let mut core = BridgeCore::new();
    let now = fixture_timestamp();

    let raw = read_fixture("claude", "subagent-suppressed");
    let payload: ClaudeHookPayload = serde_json::from_slice(&raw).unwrap();
    let actions = core.handle_command(ClientId(1), BridgeCommand::ProcessClaudeHook(payload), now);

    assert!(actions.broadcast.is_empty());
    assert_eq!(
        actions.responses,
        vec![(ClientId(1), BridgeResponse::Acknowledged)]
    );
}

// ---------------------------------------------------------------------------
// Codex family
// ---------------------------------------------------------------------------

#[test]
fn codex_fixtures_translate_to_expected_event_sequences() {
    let expectations: Vec<(&str, &[&str], Box<dyn Fn(&[AgentEvent])>)> = vec![
        (
            "session-start",
            &["sessionStarted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionStarted(payload) = &events[0] else {
                    panic!("expected sessionStarted");
                };
                assert_eq!(payload.title, "Codex · project");
                assert_eq!(payload.summary, "Started Codex session in project.");
                assert!(payload.codex_metadata.is_some());
            }),
        ),
        (
            "session-start-resume",
            &["sessionStarted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionStarted(payload) = &events[0] else {
                    panic!("expected sessionStarted");
                };
                assert_eq!(payload.summary, "Resumed Codex session in project.");
            }),
        ),
        (
            "user-prompt-submit",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.summary, "Prompt: Please fix jumping");
            }),
        ),
        (
            "pre-tool-use",
            // Blocks: no acknowledged response travels with the events; the
            // hook client parks until the approval resolves.
            &["sessionStarted", "permissionRequested"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::PermissionRequested(payload) = &events[1] else {
                    panic!("expected permissionRequested");
                };
                assert_eq!(payload.request.title, "Run Bash command");
                assert_eq!(payload.request.affected_path, "cargo test -q");
            }),
        ),
        (
            "permission-request",
            &["sessionStarted", "permissionRequested"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::PermissionRequested(payload) = &events[1] else {
                    panic!("expected permissionRequested");
                };
                assert_eq!(payload.request.title, "Run Bash command");
                assert_eq!(payload.request.summary, "Force-push the branch");
                assert_eq!(payload.request.tool_name.as_deref(), Some("shell"));
            }),
        ),
        (
            "permission-request-apply-patch",
            // Copied verbatim from CodexHooksTests (description-only input).
            &["sessionStarted", "permissionRequested"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::PermissionRequested(payload) = &events[1] else {
                    panic!("expected permissionRequested");
                };
                assert_eq!(payload.request.title, "Apply code patch");
                assert_eq!(
                    payload.request.summary,
                    "Apply a focused patch to Sources/App.swift"
                );
            }),
        ),
        (
            "post-tool-use",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert!(payload.summary.starts_with("Bash finished: cargo test -q · "));
            }),
        ),
        (
            "stop",
            &["sessionStarted", "sessionCompleted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionCompleted(payload) = &events[1] else {
                    panic!("expected sessionCompleted");
                };
                assert_eq!(payload.summary, "All 12 tests pass; the jump regression is fixed.");
            }),
        ),
    ];

    let client = ClientId(1);
    let now = fixture_timestamp();

    for (name, expected_types, assertions) in &expectations {
        // Fresh bridge per fixture — same isolation as the Swift suites.
        let mut core = BridgeCore::new();
        let raw = read_fixture("codex", name);
        let payload: CodexHookPayload =
            serde_json::from_slice(&raw).unwrap_or_else(|error| panic!("codex fixture {name}: {error}"));
        let actions = core.handle_command(client, BridgeCommand::ProcessCodexHook(payload), now);
        assert_eq!(
            event_types(&actions),
            *expected_types,
            "codex fixture {name} event sequence"
        );
        assertions(&actions.broadcast);
    }
}

#[test]
fn codex_desktop_context_is_filtered_and_internal_sessions_are_ignored() {
    let mut core = BridgeCore::new();
    let now = fixture_timestamp();

    // Desktop context: transport metadata is stripped where Swift strips it —
    // prompt metadata and previews (CodexHooksTests.
    // desktopHookContextDoesNotBecomePromptMetadata) — while the bridge
    // summary prefers the raw payload.prompt (BridgeServer.swift codex
    // userPromptSubmit: `payload.prompt ?? payload.promptPreview`).
    let raw = read_fixture("codex", "desktop-context-prompt");
    let payload: CodexHookPayload = serde_json::from_slice(&raw).unwrap();
    // The fixture prompt is context + real prompt, so both prompt fields
    // collapse to the user-visible segment (Swift's
    // desktopHookContextDoesNotBecomePromptMetadata asserts nil only for the
    // context-only prompt, then "Please fix jumping" once the real prompt
    // follows).
    assert_eq!(
        payload.default_codex_metadata().initial_user_prompt.as_deref(),
        Some("Please fix jumping")
    );
    assert_eq!(
        payload.default_codex_metadata().last_user_prompt.as_deref(),
        Some("Please fix jumping")
    );
    assert_eq!(payload.prompt_preview().as_deref(), Some("Please fix jumping"));
    let raw_prompt = payload.prompt.clone().unwrap();
    let actions = core.handle_command(ClientId(1), BridgeCommand::ProcessCodexHook(payload), now);
    let AgentEvent::ActivityUpdated(event) = &actions.broadcast[1] else {
        panic!("expected activityUpdated");
    };
    assert_eq!(event.summary, format!("Prompt: {raw_prompt}"));

    // Codex.app internal invocations without a transcript are dropped.
    let raw = read_fixture("codex", "desktop-app-no-transcript");
    let payload: CodexHookPayload = serde_json::from_slice(&raw).unwrap();
    let actions = core.handle_command(ClientId(1), BridgeCommand::ProcessCodexHook(payload), now);
    assert!(actions.broadcast.is_empty());
    assert_eq!(
        actions.responses,
        vec![(ClientId(1), BridgeResponse::Acknowledged)]
    );
}

// ---------------------------------------------------------------------------
// OpenCode family
// ---------------------------------------------------------------------------

#[test]
fn opencode_fixtures_translate_to_expected_event_sequences() {
    let expectations: Vec<(&str, &[&str], Box<dyn Fn(&[AgentEvent])>)> = vec![
        (
            "session-start",
            &["sessionStarted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionStarted(payload) = &events[0] else {
                    panic!("expected sessionStarted");
                };
                assert_eq!(payload.tool, oi_core::events::AgentTool::OpenCode);
                assert_eq!(payload.title, "OpenCode · repo");
                assert_eq!(payload.initial_phase, SessionPhase::Running);
                assert_eq!(
                    payload.jump_target.as_ref().unwrap().terminal_app,
                    "kitty"
                );
            }),
        ),
        (
            "user-prompt-submit",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.summary, "Prompt: Refactor the auth module.");
            }),
        ),
        (
            "pre-tool-use",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.summary, "Running bash: {\"command\":\"bun test\"}");
            }),
        ),
        (
            "post-tool-use",
            &["sessionStarted", "activityUpdated"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::ActivityUpdated(payload) = &events[1] else {
                    panic!("expected activityUpdated");
                };
                assert_eq!(payload.summary, "read finished.");
            }),
        ),
        (
            "permission-request",
            &["sessionStarted", "permissionRequested"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::PermissionRequested(payload) = &events[1] else {
                    panic!("expected permissionRequested");
                };
                assert_eq!(payload.request.title, "Run bash command");
                assert_eq!(
                    payload.request.summary,
                    "OpenCode wants to remove the dist directory."
                );
            }),
        ),
        (
            "question-asked",
            &["sessionStarted", "questionAsked"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::QuestionAsked(payload) = &events[1] else {
                    panic!("expected questionAsked");
                };
                assert_eq!(payload.prompt.title, "Which environment?");
                assert_eq!(payload.prompt.questions[0].header, "Env");
            }),
        ),
        (
            "stop",
            &["sessionStarted", "sessionCompleted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionCompleted(payload) = &events[1] else {
                    panic!("expected sessionCompleted");
                };
                assert_eq!(payload.summary, "Refactored the auth module and all tests pass.");
            }),
        ),
        (
            "session-end",
            &["sessionStarted", "sessionCompleted"],
            Box::new(|events: &[AgentEvent]| {
                let AgentEvent::SessionCompleted(payload) = &events[1] else {
                    panic!("expected sessionCompleted");
                };
                assert_eq!(payload.summary, "OpenCode session ended.");
                assert_eq!(payload.is_session_end, Some(true));
            }),
        ),
    ];

    let client = ClientId(1);
    let now = fixture_timestamp();

    for (name, expected_types, assertions) in &expectations {
        // Fresh bridge per fixture — same isolation as the Swift suites.
        let mut core = BridgeCore::new();
        let raw = read_fixture("opencode", name);
        let payload: OpenCodeHookPayload = serde_json::from_slice(&raw)
            .unwrap_or_else(|error| panic!("opencode fixture {name}: {error}"));
        let actions =
            core.handle_command(client, BridgeCommand::ProcessOpenCodeHook(payload), now);
        assert_eq!(
            event_types(&actions),
            *expected_types,
            "opencode fixture {name} event sequence"
        );
        assertions(&actions.broadcast);
    }
}

/// Every fixture decodes twice identically and survives a JSON round trip —
/// pinning serde tolerance (R5 in the port plan: serialization drift guard).
#[test]
fn every_fixture_round_trips_through_the_envelope() {
    for family in ["claude", "codex", "opencode"] {
        let dir = Path::new(FIXTURE_ROOT).join(family);
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert!(!names.is_empty(), "{family} fixtures missing");

        for file in names {
            let raw = std::fs::read(dir.join(&file)).unwrap();
            let payload: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            let command = match family {
                "claude" => {
                    let payload: ClaudeHookPayload = serde_json::from_value(payload).unwrap();
                    BridgeCommand::ProcessClaudeHook(payload)
                }
                "codex" => {
                    let payload: CodexHookPayload = serde_json::from_value(payload).unwrap();
                    BridgeCommand::ProcessCodexHook(payload)
                }
                _ => {
                    let payload: OpenCodeHookPayload = serde_json::from_value(payload).unwrap();
                    BridgeCommand::ProcessOpenCodeHook(payload)
                }
            };

            let envelope = oi_core::transport::BridgeEnvelope::Command(Box::new(command));
            let encoded = serde_json::to_string(&envelope).unwrap();
            let decoded: oi_core::transport::BridgeEnvelope =
                serde_json::from_str(&encoded).unwrap();
            assert_eq!(
                serde_json::to_string(&decoded).unwrap(),
                encoded,
                "{family}/{file} round trip"
            );
        }
    }
}
