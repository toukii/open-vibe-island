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

//! wlr-layer-shell attachment for the Tauri (GTK3 / webkit2gtk-4.1) window.
//!
//! Binding strategy (ADR, docs/linux-port.md): manual binding via the
//! `gtk-layer-shell` Rust crate (GTK3 variant, pkg-config name
//! `gtk-layer-shell-0`) applied to the `GtkWindow` owned by Tauri's
//! WebviewWindow. The community `tauri-plugin-layer-shell` was skipped in
//! favor of ~60 lines of glue we control (build-plan §1.3 "手动绑定").
//!
//! S3 window strategy (ADR-6): the surface is permanently the OPENED island
//! size — the mac panel does the same ("window never resizes", macOS
//! `OverlayPanelController.panelSize`). The collapsed pill and the opened
//! island are two cross-fading shapes inside this one surface, and the
//! Wayland input region tracks whichever shape is visible, so the
//! transparent remainder stays click-through (keeps S0's rejection of a
//! full-strip hit target). `gtk-layer-shell` has no size API on purpose:
//! the layer surface follows the GtkWindow's default size, so sizing and
//! the S0 "height 200 instead of 38" defect are fixed by pinning
//! `set_default_size` + `resize` explicitly here.

use gdk::prelude::MonitorExt;
use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use tauri::WebviewWindow;
/// Namespace reported to the compositor; `hyprctl layers` must show
/// `namespace: open-island` (S0 acceptance check).
const NAMESPACE: &str = "open-island";

/// Surface geometry, logical pixels. Must stay in sync with
/// `tauri.conf.json` `windows[0]` and `ui/index.html` (the SVG canvas and
/// the two content layers are laid out against these numbers).
///
/// 420 = feedback round 2: narrowed from the mac
/// `preferredTopBarOpenedPanelWidth` (520) because the island read as too
/// wide on the real machine; 610 = 2 (vertical padding), 36 (panel header),
/// 560 (session list AutoHeight cap), 10 (footer) and 2 (padding) summed,
/// i.e. exactly the largest shape the island can take.
const WINDOW_LOGICAL_WIDTH: i32 = 420;
const WINDOW_LOGICAL_HEIGHT: i32 = 610;

/// Collapsed pill size, logical pixels (ui/index.html CLOSED rect). Narrowed
/// 340 → 240 with the surface (feedback round 2).
const PILL_WIDTH: i32 = 240;
const PILL_HEIGHT: i32 = 38;

/// A logical-pixel rectangle for the input region.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Convert the Tauri window into a layer surface: overlay layer, anchored
/// to the top edge, keyboard-inert, horizontally centered. Returns `false`
/// (leaving the window untouched) if anything fails.
///
/// `on_keyboard_lost` is invoked on the GTK main thread whenever the
/// surface loses compositor keyboard focus while expanded — that is the
/// Linux "click outside the island" signal (ADR-8): under
/// `KeyboardMode::OnDemand` the island only holds keyboard between clicks,
/// so the first outside click always moves focus away.
pub fn attach_top_center_overlay(
    window: &WebviewWindow,
    expanded_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pointer_inside: std::sync::Arc<std::sync::atomic::AtomicBool>,
    on_keyboard_lost: impl Fn() + 'static,
    on_pointer_crossing: impl Fn(bool) + 'static,
) -> bool {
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
    // Never take keyboard focus while collapsed (protocol default, made
    // explicit for audit); flips to OnDemand while expanded (ADR-8).
    gtk_window.set_keyboard_mode(KeyboardMode::None);

    // Pin the layer surface to the opened island size. The S0 spike relied
    // on the Tauri config size alone and the compositor reported a 200px
    // high surface (WebKit's natural height won); an explicit default size
    // makes the surface exactly what we configured (ADR-6, S0 leftover).
    gtk_window.set_default_size(WINDOW_LOGICAL_WIDTH, WINDOW_LOGICAL_HEIGHT);
    gtk_window.resize(WINDOW_LOGICAL_WIDTH, WINDOW_LOGICAL_HEIGHT);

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

    // The collapsed pill is the only hit target until the island expands.
    apply_input_region(&gtk_window, collapsed_bounds());

    // Click-outside detection (ADR-8): while expanded the surface holds
    // OnDemand keyboard; a click anywhere else moves focus off us, GTK
    // flips `is-active`, and the webview collapses.
    gtk_window.connect_is_active_notify(move |gtk_window| {
        let is_expanded = expanded_flag.load(std::sync::atomic::Ordering::Relaxed);
        if is_expanded && !gtk_window.is_active() {
            on_keyboard_lost();
        }
    });

    let on_pointer_crossing = std::rc::Rc::new(on_pointer_crossing);
    let entered = pointer_inside.clone();
    let on_entered = on_pointer_crossing.clone();
    gtk_window.connect_enter_notify_event(move |_, _| {
        entered.store(true, std::sync::atomic::Ordering::Relaxed);
        eprintln!("[open-island] GTK pointer entered");
        on_entered(true);
        gtk::glib::Propagation::Proceed
    });
    gtk_window.connect_leave_notify_event(move |_, _| {
        pointer_inside.store(false, std::sync::atomic::Ordering::Relaxed);
        eprintln!("[open-island] GTK pointer left");
        on_pointer_crossing(false);
        gtk::glib::Propagation::Proceed
    });

    eprintln!(
        "[open-island] layer surface pinned to {WINDOW_LOGICAL_WIDTH}x{WINDOW_LOGICAL_HEIGHT}"
    );

    true
}

/// Collapsed pill hit target: 240×38, horizontally centered in the surface
/// (matches `ui/index.html` CLOSED / the old 340-wide surface).
fn collapsed_bounds() -> Bounds {
    let x = (WINDOW_LOGICAL_WIDTH - PILL_WIDTH) / 2;
    Bounds { x, y: 0, width: PILL_WIDTH, height: PILL_HEIGHT }
}

/// Replaces the Wayland input region with `bounds`. Transparent areas
/// outside it are click-through: clicks land on the window/surface below,
/// exactly like the pre-S3 340×38 surface behaved.
pub fn apply_input_region(gtk_window: &gtk::ApplicationWindow, bounds: Bounds) {
    // `input_shape_combine_region` ADDS to the existing shape; reset first
    // so every update is a replacement, not an accumulation.
    gtk_window.input_shape_combine_region(None);
    let rect = cairo::RectangleInt::new(bounds.x, bounds.y, bounds.width, bounds.height);
    let region = cairo::Region::create_rectangle(&rect);
    gtk_window.input_shape_combine_region(Some(&region));
}

/// Keyboard mode + input region for one island state. Called from the
/// `set_island_bounds` command, always on the GTK main thread.
///
/// - `expanded == true`: `KeyboardMode::OnDemand` so the webview can receive
///   Esc (and so an outside click manifests as a keyboard loss, ADR-8);
///   hit target = the expanded island rect.
/// - `expanded == false`: back to `KeyboardMode::None`; hit target = pill.
pub fn apply_island_state(
    gtk_window: &gtk::ApplicationWindow,
    expanded: bool,
    bounds: Bounds,
) {
    gtk_window.set_keyboard_mode(if expanded {
        KeyboardMode::OnDemand
    } else {
        KeyboardMode::None
    });
    apply_input_region(gtk_window, bounds);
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
