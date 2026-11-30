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
