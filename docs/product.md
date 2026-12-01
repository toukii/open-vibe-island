# Product Scope

## Problem

CLI coding agents are powerful, but they pull attention away from the editor and terminal. Developers need a lightweight control surface to monitor work, approve actions, answer questions, and return to the right session quickly — without handing their machine over to a closed-source paid app.

## Target User

- macOS developers using terminal-based coding agents daily
- Users running more than one agent or more than one terminal session
- Users who care about low latency, native behavior, and open-source transparency

## Product Principles

- **Open source** — all code is public, all contributions are AI-produced
- **Local first** — no server dependency, no accounts, no analytics
- **Native macOS** — SwiftUI + AppKit, not a web wrapper
- **Terminal-native** — built to support the terminal workflow, not replace it
- **Fail open** — if the app or bridge is unavailable, agents keep running unchanged

## Supported Code Agents

| Agent | Status | Notes |
|---|---|---|
| **Claude Code** | Supported | Hook integration, JSONL session discovery, status line bridge, usage tracking |
| **Codex** | Supported | Full hook integration (SessionStart, UserPromptSubmit, Stop), usage tracking |
| **OpenCode** | Supported | CLI and Desktop JS plugin integration, permission/question flows, process detection |
| **Qoder** | Supported | Claude Code fork — same hook format, config at `~/.qoder/settings.json` |
| **Qwen Code** | Supported | Claude Code fork — same hook format, config at `~/.qwen/settings.json` |
| **Factory** | Supported | Claude Code fork — same hook format, config at `~/.factory/settings.json` |
| **CodeBuddy** | Supported | Claude Code fork — same hook format, config at `~/.codebuddy/settings.json` |
| **Gemini CLI** | Supported | Hook integration (`SessionStart`, `BeforeAgent`, `AfterAgent`, `SessionEnd`, `Notification`), session tracking, terminal jump metadata, completion-card compatibility handling |
| **Kimi CLI** | Supported | Hook integration via `~/.kimi/config.toml` `[[hooks]]` (Moonshot AI). Kimi's hook payload is byte-compatible with Claude Code, so runtime reuses the Claude decode path; a dedicated TOML installer preserves user-authored hooks |
| **Pi** | Supported | Runtime extension at `~/.pi/agent/extensions/open-island.ts`; lifecycle/tool events, session persistence, process detection, and terminal jump metadata |
| **Oh My Pi (OMP)** | Supported | Runtime extension at `~/.omp/agent/extensions/open-island.ts`; equivalent coverage through OMP lifecycle aliases |

## Supported Terminals

| Terminal | Status | Notes |
|---|---|---|
| **Terminal.app** | Full Support | Jump-back with TTY targeting |
| **Ghostty** | Full Support | Jump-back with ID matching |
| **cmux** | Full Support | Jump-back via Unix socket API |
| **Rex** | Full Support | Jump-back via `rex block focus`. Needs Remote Control on to switch sessions |
| **Kaku** | Full Support | Jump-back via CLI pane targeting |
| **WezTerm** | Full Support | Jump-back via CLI pane targeting |
| **iTerm2** | Full Support | Jump-back with session ID / TTY matching |
| **tmux** (multiplexer) | Full Support | Jump-back with session/window/pane targeting |
| **Warp** | Planned | Fallback detection only |

## Linux / Hyprland MVP Support

The Linux port is a separate Rust + Tauri implementation under `linux/`. Its MVP
supports three agent families and does not change the macOS support claims above.

| Agent | Status | Notes |
|---|---|---|
| **Claude Code** | Supported, real-machine verified | Managed installer for `~/.claude` and `CLAUDE_CONFIG_DIR`, live hooks, blocking approvals, Markdown completion cards, 24h transcript restore, `/proc` liveness |
| **Codex CLI** | Implemented; model E2E needs login | Low-noise managed hooks, `hooks.json` + `[features] hooks`, rollout discovery, approval protocol tests. A real approval run requires `codex login` or a configured provider |
| **OpenCode** | Supported, event delivery verified | Linux socket fork retains OpenCode 1.x `server()` and 2.x `id + setup(ctx)`; managed plugin install. Real model execution requires an available provider |

| Terminal / IDE | Status | Notes |
|---|---|---|
| **Ghostty on Hyprland** | Real-machine verified | Workspace/title/class/TTY matching and Lua dispatcher focus |
| **Ghostty + tmux** | Real-machine verified | Exact session/window/pane selection, client switching, host terminal focus |
| **VS Code / Insiders / Cursor** | Implemented | Direct `code -r <workspace>` family commands; real-machine verification pending |
| **WezTerm** | Implemented | Pane ID/TTY/CWD/title matching through `wezterm cli`; not installed on the verification host |
| **Zellij** | Implemented | Pane-to-tab lookup and session tab selection; not installed on the verification host |

## Features

- **Notch overlay** — sits in the notch area on notch Macs, falls back to a compact top-center bar on external displays or non-notch Macs
- **Settings** — hook install/uninstall, usage dashboard, General, Display, Sound, Shortcuts, Lab, About
- **Notification mode** — auto-height panel for permission requests and session events
- **Notification sounds** — configurable system sounds with mute toggle
- **i18n** — English and Simplified Chinese
- **Session discovery** — auto-discover from local transcripts, persist across launches
- **Process discovery** — match active agents via `ps`/`lsof`
- **DMG packaging** — signing, notarization, GitHub Actions release workflow
- **Auto-update** — Sparkle-based automatic updates with appcast

## Success Criteria

- Agent events appear in the overlay with low latency
- Approval and answer actions round-trip back to the source process
- The app can restore focus to the owning terminal window reliably
- Idle resource usage remains low enough for all-day background use

## Future Directions

- Warp precision jump support
- Sound packs, themes, and onboarding polish
- Deeper terminal split targeting
