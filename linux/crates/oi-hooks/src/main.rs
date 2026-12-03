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

//! Port of `Sources/OpenIslandHooks/OpenIslandHooksCLI.swift` for Linux.
//!
//! Contract (fail-open, never block the agent):
//! - Read stdin JSON, decode by `--source` family, forward over the bridge
//!   socket.
//! - Only write stdout when the bridge returned a blocking directive for this
//!   family (Claude permission/PreToolUse or Codex deny/decision JSON).
//! - Any failure — bridge missing, socket dead, timeout, decode error — exits
//!   0 with no stdout (a one-line note goes to stderr).
//! - `OPEN_ISLAND_SKIP_HOOKS=1` (legacy `VIBE_ISLAND_SKIP=1`) delegates the
//!   child run away from Open Island entirely.
//! - `OPEN_ISLAND_HOOK_TIMEOUT_SECS` caps the wait tier downward (ops/test
//!   seam for fail-open drills); it can never extend a tier.

use oi_core::payloads::{
    ClaudeHookOutput, ClaudeHookPayload, CodexHookOutput, CodexHookPayload, OpenCodeHookPayload,
};
use oi_core::transport::{BridgeCommand, BridgeCommandClient, BridgeResponse, write_fd_ignoring_errors};
use std::io::Read;
use std::time::Duration;

/// Operator/test override for the hook-side blocking wait
/// (`OPEN_ISLAND_HOOK_TIMEOUT_SECS`). It can only SHORTEN the payload's
/// timeout tier — fail-open fires earlier, never later — so an operator (or a
/// real-machine fail-open drill) can cap the 24 h Claude PermissionRequest
/// park without being able to weaken the never-wedge-the-agent guarantee.
const TIMEOUT_OVERRIDE_ENV: &str = "OPEN_ISLAND_HOOK_TIMEOUT_SECS";

/// `min(payload tier, env override)`: the override caps the tier downward.
fn effective_timeout_secs(payload_tier_secs: u64) -> u64 {
    match std::env::var(TIMEOUT_OVERRIDE_ENV)
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .filter(|secs| *secs > 0)
    {
        Some(override_secs) => payload_tier_secs.min(override_secs),
        None => payload_tier_secs,
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum HookSource {
    Codex,
    Claude,
    Qoder,
    Qwen,
    Factory,
    Droid,
    Codebuddy,
    Kimi,
    Zcode,
    OpenCode,
}

impl HookSource {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "codex" => Some(Self::Codex),
            "claude" => Some(Self::Claude),
            "qoder" => Some(Self::Qoder),
            "qwen" => Some(Self::Qwen),
            "factory" => Some(Self::Factory),
            "droid" => Some(Self::Droid),
            "codebuddy" => Some(Self::Codebuddy),
            "kimi" => Some(Self::Kimi),
            "zcode" => Some(Self::Zcode),
            "opencode" => Some(Self::OpenCode),
            _ => None,
        }
    }

    /// Claude-format families share `ClaudeHookPayload` (docs/hooks.md).
    fn is_claude_format(self) -> bool {
        matches!(
            self,
            Self::Claude | Self::Qoder | Self::Qwen | Self::Factory | Self::Droid | Self::Codebuddy | Self::Kimi | Self::Zcode
        )
    }

    /// Stamped onto the wire payload so the bridge resolves the right
    /// AgentTool (`hookSource`).
    fn raw_source_string(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Qoder => "qoder",
            Self::Qwen => "qwen",
            Self::Factory => "factory",
            Self::Droid => "droid",
            Self::Codebuddy => "codebuddy",
            Self::Kimi => "kimi",
            Self::Zcode => "zcode",
            Self::OpenCode => "opencode",
        }
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if matches!(arguments.first().map(String::as_str), Some("install" | "uninstall")) {
        if let Err(error) = run_installer(&arguments) {
            eprintln!("[OpenIslandHooks] installer failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    // Hooks fail open: even a panic path must not wedge the agent. Any error
    // returns exit code 0 with no stdout.
    run();
}

fn installer_value(arguments: &[String], key: &str) -> Option<String> {
    arguments
        .windows(2)
        .find(|pair| pair[0] == key)
        .map(|pair| pair[1].clone())
}

fn run_installer(arguments: &[String]) -> Result<(), String> {
    let install = arguments[0] == "install";
    let source = installer_value(arguments, "--source")
        .ok_or_else(|| "installer requires --source claude|codex|opencode".to_string())?;
    let binary = match installer_value(arguments, "--hooks-binary") {
        Some(binary) => binary,
        None => std::env::current_exe().map_err(|error| error.to_string())?.to_string_lossy().into_owned(),
    };
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    match source.as_str() {
        "claude" => {
            let mut directories: Vec<std::path::PathBuf> = arguments
                .windows(2)
                .filter(|pair| pair[0] == "--claude-dir")
                .map(|pair| std::path::PathBuf::from(&pair[1]))
                .collect();
            if directories.is_empty() {
                directories.push(home.join(".claude"));
                if let Some(config) = std::env::var_os("CLAUDE_CONFIG_DIR") {
                    let config = std::path::PathBuf::from(config);
                    if !directories.contains(&config) {
                        directories.push(config);
                    }
                }
            }
            for directory in directories {
                let report = if install {
                    oi_core::installers::install_claude(&directory, &binary)
                } else {
                    oi_core::installers::uninstall_claude(&directory)
                }?;
                println!("claude {} changed={} backup={}", directory.display(), report.changed, report.backup.map(|path| path.display().to_string()).unwrap_or_else(|| "-".into()));
            }
        }
        "codex" => {
            let directory = installer_value(arguments, "--codex-dir")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| home.join(".codex"));
            let report = if install {
                oi_core::installers::install_codex(&directory, &binary)
            } else {
                oi_core::installers::uninstall_codex(&directory)
            }?;
            println!("codex {} changed={} backup={}", directory.display(), report.changed, report.backup.map(|path| path.display().to_string()).unwrap_or_else(|| "-".into()));
        }
        "opencode" => {
            let directory = installer_value(arguments, "--opencode-dir")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| home.join(".config/opencode"));
            let report = if install {
                let source = installer_value(arguments, "--plugin-source")
                    .ok_or_else(|| "opencode install requires --plugin-source".to_string())?;
                oi_core::installers::install_opencode(&directory, std::path::Path::new(&source))
            } else {
                oi_core::installers::uninstall_opencode(&directory)
            }?;
            println!("opencode {} changed={} backup={}", directory.display(), report.changed, report.backup.map(|path| path.display().to_string()).unwrap_or_else(|| "-".into()));
        }
        _ => return Err(format!("unsupported installer source {source}")),
    }
    Ok(())
}

fn run() {
    if should_skip_hooks() {
        return;
    }

    let mut input = Vec::new();
    if std::io::stdin().read_to_end(&mut input).is_err() || input.is_empty() {
        return;
    }

    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let source = hook_source(&arguments);

    let environment: std::collections::HashMap<String, String> = std::env::vars().collect();
    let client = BridgeCommandClient::new();

    let result = match source {
        HookSource::Codex => {
            let Ok(payload) = serde_json::from_slice::<CodexHookPayload>(&input) else {
                log_stderr("could not decode codex hook payload");
                return;
            };
            let mut payload = payload.with_runtime_context(&environment);
            if payload.terminal_app.is_none() {
                payload.terminal_app =
                    oi_core::payloads::claude::infer_terminal_app(&environment);
            }
            let timeout = Duration::from_secs(effective_timeout_secs(
                payload.client_timeout_secs(),
            ));
            match client.send(BridgeCommand::ProcessCodexHook(payload), timeout) {
                Ok(response) => write_family_output(&response, OutputFamily::Codex),
                Err(error) => {
                    log_stderr(&format!("bridge unavailable for codex hook: {error}"));
                    return;
                }
            }
        }
        HookSource::OpenCode => {
            // The OpenCode plugin normally talks to the socket itself; this CLI
            // path exists for debugging and parity tests.
            let Ok(payload) = serde_json::from_slice::<OpenCodeHookPayload>(&input) else {
                log_stderr("could not decode opencode hook payload");
                return;
            };
            let timeout = Duration::from_secs(effective_timeout_secs(
                payload.client_timeout_secs(),
            ));
            match client.send(BridgeCommand::ProcessOpenCodeHook(payload), timeout) {
                Ok(_) => Ok(()),
                Err(error) => {
                    log_stderr(&format!("bridge unavailable for opencode hook: {error}"));
                    return;
                }
            }
        }
        // Remaining arms: the Claude-format families (claude + its forks).
        source => {
            debug_assert!(source.is_claude_format());
            let Ok(mut payload) = serde_json::from_slice::<ClaudeHookPayload>(&input) else {
                log_stderr("could not decode claude hook payload");
                return;
            };
            payload = payload.with_runtime_context(&environment, |_app| (None, None, None));
            if payload.terminal_app.is_none() {
                payload.terminal_app =
                    oi_core::payloads::claude::infer_terminal_app(&environment);
            }
            payload.hook_source = Some(source.raw_source_string().to_string());
            let timeout = Duration::from_secs(effective_timeout_secs(
                payload.client_timeout_secs(),
            ));
            match client.send(BridgeCommand::ProcessClaudeHook(payload), timeout) {
                Ok(response) => write_family_output(&response, OutputFamily::Claude),
                Err(error) => {
                    log_stderr(&format!("bridge unavailable for claude hook: {error}"));
                    return;
                }
            }
        }
    };

    if let Err(error) = result {
        log_stderr(&format!("failed to encode directive output: {error}"));
    }
}

enum OutputFamily {
    Claude,
    Codex,
}

/// Directive → stdout encoding. `acknowledged` and other families' directives
/// produce nothing (fail-open contract: only blocking decisions write stdout).
fn write_family_output(response: &BridgeResponse, family: OutputFamily) -> Result<(), serde_json::Error> {
    let bytes = match (family, response) {
        (OutputFamily::Claude, BridgeResponse::ClaudeHookDirective(directive)) => {
            ClaudeHookOutput::encode(directive)?
        }
        (OutputFamily::Codex, BridgeResponse::CodexHookDirective(directive)) => {
            CodexHookOutput::encode(directive)?
        }
        _ => None,
    };
    if let Some(bytes) = bytes {
        // stdout is fd 1; write raw so a closed/broken stdout can't panic.
        write_fd_ignoring_errors(1, &bytes);
    }
    Ok(())
}

/// `HookSkipConfiguration`: per-process opt-out for delegated controllers.
fn should_skip_hooks() -> bool {
    for key in ["OPEN_ISLAND_SKIP_HOOKS", "VIBE_ISLAND_SKIP"] {
        if let Ok(value) = std::env::var(key) {
            let normalized = value.trim().to_lowercase();
            if !normalized.is_empty() && normalized != "0" && normalized != "false" {
                return true;
            }
        }
    }
    false
}

fn hook_source(arguments: &[String]) -> HookSource {
    let mut index = 0usize;
    while index < arguments.len() {
        if arguments[index] == "--source" {
            if let Some(value) = arguments.get(index + 1) {
                if let Some(source) = HookSource::parse(value) {
                    return source;
                }
            }
        }
        index += 1;
    }
    HookSource::Codex
}

/// `SafeFileDescriptorWriter`: stderr notes must never crash the hook.
fn log_stderr(message: &str) {
    let line = format!("[OpenIslandHooks] {message}\n");
    write_fd_ignoring_errors(2, line.as_bytes());
}

// HookTimeouts is referenced via payload.client_timeout_secs(); keep the
// explicit tier constants exercised in the CLI's own docs/tests.
#[cfg(test)]
mod tests {
    use super::*;
    use oi_core::transport::HookTimeouts;

    #[test]
    fn parses_all_sources() {
        for (raw, expected) in [
            ("codex", HookSource::Codex),
            ("claude", HookSource::Claude),
            ("qoder", HookSource::Qoder),
            ("qwen", HookSource::Qwen),
            ("factory", HookSource::Factory),
            ("droid", HookSource::Droid),
            ("codebuddy", HookSource::Codebuddy),
            ("kimi", HookSource::Kimi),
            ("zcode", HookSource::Zcode),
            ("opencode", HookSource::OpenCode),
        ] {
            assert_eq!(HookSource::parse(raw), Some(expected), "source {raw}");
        }
        assert_eq!(HookSource::parse("unknown"), None);
    }

    #[test]
    fn claude_fork_sources_share_claude_format() {
        for source in [HookSource::Qoder, HookSource::Droid, HookSource::Zcode] {
            assert!(source.is_claude_format());
        }
        assert!(!HookSource::Codex.is_claude_format());
    }

    #[test]
    fn default_source_is_codex_like_reference() {
        let args = vec!["--other".to_string()];
        assert_eq!(hook_source(&args), HookSource::Codex);
        let args = vec![
            "--source".to_string(),
            "kimi".to_string(),
        ];
        assert_eq!(hook_source(&args), HookSource::Kimi);
    }

    #[test]
    fn timeout_tiers_match_hooks_doc() {
        // docs/hooks.md "Timeout Policy"
        assert_eq!(HookTimeouts::DEFAULT_SECS, 45);
        assert_eq!(HookTimeouts::CODEX_INTERACTIVE_SECS, 60 * 60);
        assert_eq!(HookTimeouts::CLAUDE_INTERACTIVE_SECS, 24 * 60 * 60);
    }

    #[test]
    fn timeout_override_caps_tiers_downward_only() {
        // No override: the payload tier stands.
        std::env::remove_var(TIMEOUT_OVERRIDE_ENV);
        assert_eq!(effective_timeout_secs(45), 45);
        assert_eq!(effective_timeout_secs(24 * 60 * 60), 24 * 60 * 60);

        // Override shortens whatever tier is in play.
        std::env::set_var(TIMEOUT_OVERRIDE_ENV, "2");
        assert_eq!(effective_timeout_secs(45), 2);
        assert_eq!(effective_timeout_secs(24 * 60 * 60), 2);

        // An override ABOVE the tier never extends it (fail-open guarantee).
        std::env::set_var(TIMEOUT_OVERRIDE_ENV, "999999");
        assert_eq!(effective_timeout_secs(45), 45);

        // Garbage / zero values are ignored.
        std::env::set_var(TIMEOUT_OVERRIDE_ENV, "not-a-number");
        assert_eq!(effective_timeout_secs(45), 45);
        std::env::set_var(TIMEOUT_OVERRIDE_ENV, "0");
        assert_eq!(effective_timeout_secs(45), 45);
        std::env::remove_var(TIMEOUT_OVERRIDE_ENV);
    }
}
