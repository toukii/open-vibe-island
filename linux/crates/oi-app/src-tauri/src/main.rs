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

//! Open Island Linux shell — S3: pill ↔ expanded island.
//!
//! One fixed layer surface (opened island size, ADR-6) renders two
//! cross-fading shapes: the collapsed pill (S2) and the expanded session
//! list (S3). Fallback A — a plain always-on-top floating window — engages
//! on `--degraded-layer` or when layer-shell init fails.
//!
//! Data path (S2): the app embeds the bridge daemon (see `bridge_daemon`),
//! reducer state lives in `oi_core::BridgeCore`, and the webview receives
//! derived `session-snapshot` events (see `snapshot`). The webview is static
//! HTML/CSS/JS driven through `window.__TAURI__` — no build chain (ADR-5).
//!
//! All compositor glue is isolated in `platform/`; oi-core / oi-hooks stay
//! free of window technology (build-plan §1.3 isolation rule).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use platform::SurfaceState;
use snapshot::SessionDirectory;
use tauri::{Emitter, Manager};

mod bridge_daemon;
mod jump;
mod lock_watcher;
mod platform;
mod snapshot;

const DEGRADED_FLAG: &str = "--degraded-layer";

/// Emitted when the surface loses compositor keyboard focus while expanded
/// (GTK `is-active` → false). The webview treats it as "click outside the
/// island" and collapses (ADR-8).
const ISLAND_BLUR_EVENT: &str = "island-blur";
const ISLAND_POINTER_LEFT_EVENT: &str = "island-pointer-left";
const ISLAND_POINTER_ENTERED_EVENT: &str = "island-pointer-entered";

fn main() {
    let forced_degraded = std::env::args().any(|arg| arg == DEGRADED_FLAG);

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            ui_probe,
            set_island_bounds,
            jump_to_session,
            resolve_permission
        ])
        .setup(move |app| {
            let window = app
                .get_webview_window("main")
                .expect("main window must exist in tauri.conf.json");

            let surface = SurfaceState::new();
            app.manage(surface.clone());
            // Must exist before the bridge daemon's first push_snapshot
            // refreshes it (row-click jump reads it).
            app.manage(SessionDirectory::default());

            if forced_degraded {
                platform::apply_degraded_top_center(&window)?;
                eprintln!("[open-island] degraded floating-window mode (--degraded-layer)");
            } else {
                let app_handle = app.handle().clone();
                let pointer_app = app.handle().clone();
                let keyboard_surface = surface.clone();
                let attached = platform::apply_layer_shell(
                    &window,
                    surface.clone(),
                    move || {
                        if keyboard_surface.pointer_inside() {
                            eprintln!("[open-island] island-blur suppressed by GTK pointer-inside");
                            return;
                        }
                        if let Err(error) = app_handle.emit(ISLAND_BLUR_EVENT, ()) {
                            eprintln!("[open-island] island-blur emit failed: {error}");
                        } else {
                            eprintln!("[open-island] island keyboard lost while expanded → island-blur");
                        }
                    },
                    move |inside| {
                        let event = if inside {
                            ISLAND_POINTER_ENTERED_EVENT
                        } else {
                            ISLAND_POINTER_LEFT_EVENT
                        };
                        if let Err(error) = pointer_app.emit(event, ()) {
                            eprintln!("[open-island] {event} emit failed: {error}");
                        }
                    },
                );
                if attached {
                    eprintln!("[open-island] layer-shell overlay mode");
                } else {
                    platform::apply_degraded_top_center(&window)?;
                    eprintln!("[open-island] layer-shell unavailable — degraded fallback engaged");
                }
            }

            // Shown only after the surface is fully configured, so the user
            // never sees an unpositioned flash (the GTK window was kept
            // unrealized until now, which layer-shell init requires). The lock
            // watcher performs an initial synchronous check: a launch while
            // locked stays hidden instead of leaking even one frame.
            let lock_state = lock_watcher::start(app.handle().clone(), window.clone())?;

            // Embedded bridge daemon: hooks connect to
            // $XDG_RUNTIME_DIR/open-island/bridge.sock (OPEN_ISLAND_SOCKET_PATH
            // override respected), events flow into the reducer, snapshots are
            // pushed to the webview. While locked, snapshot emission pauses;
            // the watcher re-pushes the latest state after restoring.
            let app_handle = app.handle().clone();
            bridge_daemon::start(
                app_handle,
                oi_core::transport::BridgeSocketLocation::current().path().to_path_buf(),
                lock_state,
            );

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running open-island shell");
}

/// Debug probe: the webview reports back what it rendered for the last
/// snapshot. Gives the real-machine verification loop an end-to-end trace
/// line (hook payload → reducer → snapshot → webview render) in the app log.
#[tauri::command]
fn ui_probe(summary: String) {
    eprintln!("[open-island] ui-render {summary}");
}

/// The webview owns the visible island geometry (it measures the session
/// list); the surface owns the compositor state. Called on every expand,
/// collapse and auto-height change with the TARGET rect (logical pixels,
/// surface-relative): keyboard mode None ↔ OnDemand, input region pill ↔
/// island. GTK work is funneled onto the main thread.
#[tauri::command]
fn set_island_bounds(
    window: tauri::WebviewWindow,
    state: tauri::State<SurfaceState>,
    expanded: bool,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) {
    let bounds = platform::layer_shell::Bounds { x, y, width, height };
    eprintln!(
        "[open-island] island bounds expanded={expanded} rect={}x{} at ({x},{y})",
        bounds.width, bounds.height
    );
    let window_for_main = window.clone();
    let state = state.inner().clone();
    let _ = window.run_on_main_thread(move || {
        platform::apply_island_state(&window_for_main, &state, expanded, bounds);
    });
}

/// Row-click jump (feedback round 3 / Sprint 6 preview): focus the terminal
/// window the clicked session lives in. The target comes from the session
/// directory the snapshot push keeps fresh; matching runs in `jump` (pure
/// core + hyprctl glue). A miss returns Err(String) — the webview toasts it
/// and the island stays open; nothing here may crash the shell.
#[tauri::command]
fn jump_to_session(
    directory: tauri::State<SessionDirectory>,
    session_id: String,
) -> Result<(), String> {
    let Some(target) = directory.get(&session_id) else {
        eprintln!("[open-island] jump miss session={session_id}: not in the session directory");
        return Err(format!(
            "session {session_id} has no jump target in the island state store"
        ));
    };
    eprintln!(
        "[open-island] jump request session={session_id} workspace={:?} terminal={:?} dir={:?} tty={:?}",
        target.workspace_name,
        target.terminal_app,
        target.working_directory,
        target.terminal_tty
    );
    let matched = jump::jump_to(&target)?;
    eprintln!(
        "[open-island] jump ok session={session_id} tier={} address={}",
        matched.tier, matched.address
    );
    Ok(())
}

/// Approval button (S4): Deny / Allow Once on the approval card. `decision`
/// is `"allow"` or `"deny"`; `message` optionally carries the deny reason.
/// The command rides the same path as a socket client's `.resolvePermission`
/// (Swift AppModel semantics): BridgeCore resolves the pending interaction,
/// the blocked hook client receives its directive on its own stream, and the
/// refreshed snapshot drops the card. Errors are returned, never panicked —
/// a dead bridge degrades to a toast, not a crashed shell.
#[tauri::command]
fn resolve_permission(
    app: tauri::AppHandle,
    session_id: String,
    decision: String,
    message: Option<String>,
) -> Result<(), String> {
    let resolution = match decision.as_str() {
        "allow" => oi_core::events::PermissionResolution::allow_once(),
        "deny" => oi_core::events::PermissionResolution::deny_with(
            message.or_else(|| Some("Permission denied in Open Island.".to_string())),
            false,
        ),
        other => return Err(format!("unknown approval decision '{other}'")),
    };
    eprintln!(
        "[open-island] approval decision session={session_id} decision={decision}",
    );
    let Some(state) = app.try_state::<bridge_daemon::BridgeHandle>() else {
        return Err("bridge daemon is not running".to_string());
    };
    if !state.0.has_pending_approval(&session_id) {
        eprintln!(
            "[open-island] approval decision session={session_id}: nothing pending (already resolved or timed out)"
        );
        return Err(format!(
            "session {session_id} has no pending permission request"
        ));
    }
    bridge_daemon::submit_ui_command(
        &app,
        oi_core::transport::BridgeCommand::ResolvePermission {
            session_id,
            resolution,
        },
    );
    Ok(())
}
