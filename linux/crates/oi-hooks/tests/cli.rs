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

//! `oi-hooks` CLI contract tests (ported from the Swift
//! `OpenIslandHooksCLI` fail-open coverage): with no bridge at the socket the
//! hook exits 0 with no stdout, and the skip env var short-circuits before
//! any work. These live in this package so `CARGO_BIN_EXE_oi-hooks` resolves.

use std::time::Duration;

/// Fail-open contract: with no bridge at the socket path, the hooks CLI exits
/// 0, writes nothing to stdout, and does so quickly.
#[test]
fn hooks_cli_fails_open_when_bridge_is_missing() {
    let binary = env!("CARGO_BIN_EXE_oi-hooks");
    let socket = std::env::temp_dir().join(format!(
        "open-island-missing-{}-{}.sock",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    let payload = serde_json::json!({
        "cwd": "/tmp/demo-repo",
        "hook_event_name": "Stop",
        "session_id": "fail-open-1",
        "last_assistant_message": "done"
    });

    let start = std::time::Instant::now();
    let output = std::process::Command::new(binary)
        .arg("--source")
        .arg("claude")
        .env("OPEN_ISLAND_SOCKET_PATH", &socket)
        .env_remove("XDG_RUNTIME_DIR")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(payload.to_string().as_bytes())
                .ok();
            child.wait_with_output()
        })
        .expect("spawn oi-hooks");

    assert!(output.status.success(), "fail-open must exit 0");
    assert!(output.stdout.is_empty(), "fail-open must not write stdout");
    // Well under any agent timeout.
    assert!(start.elapsed() < Duration::from_secs(10));
}

/// Skip-hook contract: OPEN_ISLAND_SKIP_HOOKS=1 exits before even reading.
#[test]
fn hooks_cli_skip_env_exits_immediately() {
    let binary = env!("CARGO_BIN_EXE_oi-hooks");
    let output = std::process::Command::new(binary)
        .arg("--source")
        .arg("codex")
        .env("OPEN_ISLAND_SKIP_HOOKS", "1")
        .env("OPEN_ISLAND_SOCKET_PATH", "/nonexistent/bridge.sock")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(b"{\"unparseable\": true}")
                .ok();
            child.wait_with_output()
        })
        .expect("spawn oi-hooks");

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
}

// ---------------------------------------------------------------------------
// Blocking PermissionRequest writeback + the remaining fail-open paths
// (bridge dies mid-approval, timeout). These run the real CLI binary against
// a throwaway socket server, mirroring what the app's bridge daemon does.
// ---------------------------------------------------------------------------

use oi_core::payloads::{ClaudeHookDirective, ClaudePermissionRequestDecision};
use oi_core::transport::{
    BridgeCodec, BridgeEnvelope, BridgeListener, BridgeResponse, write_all_fd,
};
use std::io::{Read as _, Write as _};
use std::os::unix::io::AsRawFd as _;

fn unique_socket(name: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("oi-hooks-{name}-{}-{nanos}.sock", std::process::id()))
}

fn permission_payload(session: &str) -> String {
    serde_json::json!({
        "cwd": "/tmp/worktree",
        "hook_event_name": "PermissionRequest",
        "session_id": session,
        "tool_name": "Bash",
        "tool_input": { "command": "ls -la" },
        "tool_use_id": "tool-use-1"
    })
    .to_string()
}

/// Spawns `oi-hooks --source claude` with a PermissionRequest payload against
/// `socket`, returning (exit code, stdout bytes).
fn run_blocking_hook(socket: &std::path::Path, extra_envs: &[(&str, &str)]) -> (std::process::ExitStatus, Vec<u8>) {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_oi-hooks"));
    command
        .arg("--source")
        .arg("claude")
        .env("OPEN_ISLAND_SOCKET_PATH", socket)
        .env_remove("XDG_RUNTIME_DIR")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (key, value) in extra_envs {
        command.env(key, value);
    }
    let mut child = command.spawn().expect("spawn oi-hooks");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(permission_payload("e2e-approval").as_bytes())
        .ok();
    let output = child.wait_with_output().expect("wait oi-hooks");
    (output.status, output.stdout)
}

/// Happy path (the Allow/Deny twin of the Swift
/// `claudePermissionRequestReturnsAllowDirectiveAfterApproval` socket test):
/// the hook parks on the socket until the bridge answers, then writes the
/// directive JSON to stdout and exits 0. Both decisions ride the same
/// writeback contract — `behavior: deny` blocks the tool, `behavior: allow`
/// releases it (docs/hooks.md "PermissionRequest directive response").
#[test]
fn permission_request_writes_directive_stdout_when_resolved() {
    for (decision, behavior) in [
        (
            ClaudePermissionRequestDecision::Allow {
                updated_input: Some(serde_json::json!({ "command": "ls -la" })),
                updated_permissions: Vec::new(),
            },
            "allow",
        ),
        (
            ClaudePermissionRequestDecision::Deny {
                message: Some("Permission denied in Open Island.".into()),
                interrupt: false,
            },
            "deny",
        ),
    ] {
        let socket = unique_socket("directive");
        let listener = BridgeListener::bind(&socket).expect("bind test socket");
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("hook connects");
            let mut stream = stream;
            stream.set_read_timeout(Some(std::time::Duration::from_secs(10))).ok();
            // Read the hook's command envelope (one line).
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 8_192];
            loop {
                let read = stream.read(&mut chunk).expect("read hook command");
                buffer.extend_from_slice(&chunk[..read]);
                let mut cursor = 0usize;
                if !BridgeCodec::decode_lines(&mut buffer, &mut cursor)
                    .expect("hook command decodes")
                    .is_empty()
                {
                    break;
                }
            }
            // Resolve like the island UI would: the addressed directive
            // response envelope the bridge daemon writes back.
            let response = BridgeEnvelope::Response(BridgeResponse::ClaudeHookDirective(
                ClaudeHookDirective::PermissionRequest(decision),
            ));
            let line = BridgeCodec::encode_line(&response).expect("encode response");
            write_all_fd(stream.as_raw_fd(), &line).ok();
        });

        let started = std::time::Instant::now();
        let (status, stdout) = run_blocking_hook(&socket, &[]);
        assert!(status.success(), "resolved hook must exit 0");
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "hook must not wait out its tier once the directive arrives"
        );
        let value: serde_json::Value =
            serde_json::from_slice(&stdout).expect("directive stdout is one JSON object");
        assert_eq!(value["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(value["hookSpecificOutput"]["decision"]["behavior"], behavior);
        if behavior == "deny" {
            assert_eq!(
                value["hookSpecificOutput"]["decision"]["message"],
                "Permission denied in Open Island."
            );
        }
        server.join().expect("server thread");
        let _ = std::fs::remove_file(&socket);
    }
}

/// Fail-open path 2 of 3 — the bridge dies mid-approval: the hook's socket
/// read returns EOF, the CLI exits 0 with NO stdout (Claude Code then falls
/// back to its own permission flow; the agent never wedges).
#[test]
fn bridge_dying_mid_approval_fails_open_without_stdout() {
    let socket = unique_socket("bridge-death");
    let listener = BridgeListener::bind(&socket).expect("bind test socket");
    let server = std::thread::spawn(move || {
        // Accept the parking hook, then drop its connection immediately —
        // the app process just died (pkill oi-app mid-approval).
        let (stream, _) = listener.accept().expect("hook connects");
        drop(stream);
    });

    let started = std::time::Instant::now();
    let (status, stdout) = run_blocking_hook(&socket, &[]);
    assert!(status.success(), "fail-open must exit 0");
    assert!(stdout.is_empty(), "fail-open must not write stdout");
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "EOF on the bridge socket must fail open immediately, not wait the tier"
    );
    server.join().expect("server thread");
    let _ = std::fs::remove_file(&socket);
}

/// Fail-open path 3 of 3 — timeout: nobody ever resolves; the hook's wait
/// fires and it exits 0 with no stdout. The real tiers are 45 s / 1 h / 24 h
/// (docs/hooks.md "Timeout Policy"); this drill caps the wait with the
/// `OPEN_ISLAND_HOOK_TIMEOUT_SECS` override so the suite stays fast. The
/// override only shortens (see `effective_timeout_secs`), so this exercises
/// the same code path the 45 s default tier takes on a real machine.
#[test]
fn approval_timeout_fails_open_without_stdout() {
    let socket = unique_socket("timeout");
    let listener = BridgeListener::bind(&socket).expect("bind test socket");
    let server = std::thread::spawn(move || {
        // Accept and NEVER answer — the approval stays pending forever. The
        // accepted stream must stay alive or EOF would close the test early
        // via the bridge-death path instead of the timeout path.
        let held = listener.accept().ok().map(|(stream, _)| stream);
        std::thread::sleep(Duration::from_secs(10));
        drop(held);
    });

    let started = std::time::Instant::now();
    let (status, stdout) = run_blocking_hook(&socket, &[("OPEN_ISLAND_HOOK_TIMEOUT_SECS", "2")]);
    assert!(status.success(), "timeout fail-open must exit 0");
    assert!(stdout.is_empty(), "timeout fail-open must not write stdout");
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(1_500) && elapsed < Duration::from_secs(8),
        "hook must honor the (capped) wait tier before failing open, took {elapsed:?}"
    );
    server.join().expect("server thread");
    let _ = std::fs::remove_file(&socket);
}
