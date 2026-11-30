//! Open Island Linux shell — Sprint 0 spike (Tauri v2 host).
//!
//! Renders the collapsed pill as a wlr-layer-shell overlay surface on the
//! compositor's overlay layer (top edge, horizontally centered, keyboard
//! inert). Fallback A — a plain always-on-top floating window — engages on
//! `--degraded-layer` or when layer-shell init fails.
//!
//! All compositor glue is isolated in `platform/`; oi-core / oi-hooks stay
//! free of window technology (build-plan §1.3 isolation rule).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Manager;

mod platform;

const DEGRADED_FLAG: &str = "--degraded-layer";

fn main() {
    let forced_degraded = std::env::args().any(|arg| arg == DEGRADED_FLAG);

    tauri::Builder::default()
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
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running open-island shell");
}
