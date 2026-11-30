//! Open Island Linux shell — S2: live data-driven collapsed pill.
//!
//! Renders the collapsed pill as a wlr-layer-shell overlay surface on the
//! compositor's overlay layer (top edge, horizontally centered, keyboard
//! inert). Fallback A — a plain always-on-top floating window — engages on
//! `--degraded-layer` or when layer-shell init fails.
//!
//! Data path (S2): the app embeds the bridge daemon (see `bridge_daemon`),
//! reducer state lives in `oi_core::BridgeCore`, and the webview receives
//! derived `session-snapshot` events (see `snapshot`). The webview is static
//! HTML/CSS/JS driven through `window.__TAURI__` — no build chain (ADR-5).
//!
//! All compositor glue is isolated in `platform/`; oi-core / oi-hooks stay
//! free of window technology (build-plan §1.3 isolation rule).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Manager;

mod bridge_daemon;
mod platform;
mod snapshot;

const DEGRADED_FLAG: &str = "--degraded-layer";

fn main() {
    let forced_degraded = std::env::args().any(|arg| arg == DEGRADED_FLAG);

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![ui_probe])
        .setup(move |app| {
            let window = app
                .get_webview_window("main")
                .expect("main window must exist in tauri.conf.json");

            if forced_degraded {
                platform::apply_degraded_top_center(&window)?;
                eprintln!("[open-island] degraded floating-window mode (--degraded-layer)");
            } else if platform::apply_layer_shell(&window) {
                eprintln!("[open-island] layer-shell overlay mode");
            } else {
                platform::apply_degraded_top_center(&window)?;
                eprintln!("[open-island] layer-shell unavailable — degraded fallback engaged");
            }

            // Shown only after the surface is fully configured, so the user
            // never sees an unpositioned flash (the GTK window was kept
            // unrealized until now, which layer-shell init requires).
            window.show()?;

            // Embedded bridge daemon: hooks connect to
            // $XDG_RUNTIME_DIR/open-island/bridge.sock (OPEN_ISLAND_SOCKET_PATH
            // override respected), events flow into the reducer, snapshots are
            // pushed to the webview.
            let app_handle = app.handle().clone();
            bridge_daemon::start(
                app_handle,
                oi_core::transport::BridgeSocketLocation::current().path().to_path_buf(),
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
