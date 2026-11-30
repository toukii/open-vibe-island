//! wlr-layer-shell attachment for the Tauri (GTK3 / webkit2gtk-4.1) window.
//!
//! Binding strategy (ADR, docs/linux-port.md): manual binding via the
//! `gtk-layer-shell` Rust crate (GTK3 variant, pkg-config name
//! `gtk-layer-shell-0`) applied to the `GtkWindow` owned by Tauri's
//! WebviewWindow. The community `tauri-plugin-layer-shell` was skipped in
//! favor of ~60 lines of glue we control (build-plan §1.3 "手动绑定").

use gdk::prelude::MonitorExt;
use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use tauri::WebviewWindow;
/// Namespace reported to the compositor; `hyprctl layers` must show
/// `namespace: open-island` (S0 acceptance check).
const NAMESPACE: &str = "open-island";

/// Requested logical window width; single source of truth is
/// `tauri.conf.json` `windows[0].width`. Keep the two in sync (S0 uses a
/// constant; S2+ should derive it from the webview config at runtime).
const WINDOW_LOGICAL_WIDTH: i32 = 340;

/// Convert the Tauri window into a layer surface: overlay layer, anchored
/// to the top edge, keyboard-inert, horizontally centered. Returns `false`
/// (leaving the window untouched) if anything fails.
pub fn attach_top_center_overlay(window: &WebviewWindow) -> bool {
    let Ok(gtk_window) = window.gtk_window() else {
        eprintln!("[open-island] failed to access the GTK window of the webview");
        return false;
    };

    // Compositor must implement zwlr_layer_shell_v1 (Hyprland does).
    if !gtk_layer_shell::is_supported() {
        eprintln!("[open-island] compositor does not support wlr-layer-shell");
        return false;
    }

    // Must happen before the GdkWindow is realized; tauri.conf.json keeps
    // the window hidden (`"visible": false`) until setup() finishes here.
    gtk_window.init_layer_shell();
    if !gtk_window.is_layer_window() {
        eprintln!("[open-island] gtk_layer_shell init_for_window failed");
        return false;
    }

    gtk_window.set_namespace(NAMESPACE);
    // Overlay floats above every other layer, including Hyprland bars on `top`.
    gtk_window.set_layer(Layer::Overlay);
    // Do not reserve screen space and ignore other surfaces' exclusive zones.
    gtk_window.set_exclusive_zone(-1);
    // Never take keyboard focus (protocol default, made explicit for audit).
    gtk_window.set_keyboard_mode(KeyboardMode::None);

    // Horizontal centering — risk R2. zwlr-layer-shell has no center gravity:
    // anchoring only TOP pins the surface to the LEFT edge of the output.
    // Fix: compute a left margin of (output_logical_width - window_width) / 2.
    // Rejected alternative: anchoring LEFT+RIGHT (stretching the surface to
    // the full output width and centering the pill inside the webview) — it
    // makes the whole top strip a click target, which the real island must
    // not be. Scale != 1 / multi-output repositioning is deferred to S7
    // (risk R9); on Wayland, GDK monitor geometry is in logical pixels.
    gtk_window.set_anchor(Edge::Top, true);
    gtk_window.set_layer_shell_margin(Edge::Left, top_center_left_margin(&gtk_window));

    true
}

/// `(output_logical_width - window_logical_width) / 2`, or 0 when the
/// output geometry cannot be read (degrades to left-anchored, not a crash).
fn top_center_left_margin(gtk_window: &gtk::ApplicationWindow) -> i32 {
    let display = gtk_window.display();
    let monitor = display.primary_monitor().or_else(|| {
        let all = display.n_monitors();
        (0..all).filter_map(|i| display.monitor(i)).next()
    });
    let Some(monitor) = monitor else {
        eprintln!("[open-island] no monitor geometry available; pill anchors left");
        return 0;
    };
    let output_logical_width = monitor.geometry().width();
    (output_logical_width - WINDOW_LOGICAL_WIDTH) / 2
}

/// Fallback A: borderless transparent window, always-on-top, top-center of
/// the current monitor. See `platform::apply_degraded_top_center` for limits.
pub fn apply_degraded_top_center(window: &WebviewWindow) -> tauri::Result<()> {
    use tauri::{LogicalPosition, Position};

    window.set_always_on_top(true)?;
    // center() also settles the window on a monitor so the geometry below is
    // meaningful even before the first map.
    window.center()?;
    if let Some(monitor) = window.current_monitor()? {
        let scale = monitor.scale_factor();
        let output_logical_width = monitor.size().width as f64 / scale;
        let win_logical_width = window.outer_size()?.width as f64 / scale;
        let x = ((output_logical_width - win_logical_width) / 2.0).max(0.0);
        window.set_position(Position::Logical(LogicalPosition::new(x, 0.0)))?;
    }
    Ok(())
}
