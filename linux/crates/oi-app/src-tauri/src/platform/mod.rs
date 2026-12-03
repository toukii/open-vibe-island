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

//! Window-platform glue for the Linux shell.
//!
//! Isolation rule (build-plan §1.3): ALL layer-shell / compositor-specific
//! code lives in this module. `oi-core` and `oi-hooks` must never know which
//! windowing technology the shell uses; this is also the single switch point
//! between the layer-shell path and fallback A (degraded floating window).

pub mod layer_shell;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::WebviewWindow;

/// Whether the island is currently expanded (OnDemand keyboard holder).
/// Shared between the setup-time `is-active` hook and the
/// `set_island_bounds` command; both run on the GTK main thread, a relaxed
/// atomic is only used to dodge `!Send` GTK types in stored closures.
#[derive(Clone, Default)]
pub struct SurfaceState {
    expanded: Arc<AtomicBool>,
    pointer_inside: Arc<AtomicBool>,
}

impl SurfaceState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pointer_inside(&self) -> bool {
        self.pointer_inside.load(Ordering::Relaxed)
    }
}

/// Attach the main window to the compositor's overlay layer, anchored to
/// the top edge, horizontally centered, permanently at the opened island
/// size (ADR-6), with the collapsed pill as the initial hit target.
///
/// Returns `false` when wlr-layer-shell is unsupported by the compositor or
/// the GTK window could not be converted into a layer surface; the caller is
/// expected to fall back to [`apply_degraded_top_center`].
pub fn apply_layer_shell(
    window: &WebviewWindow,
    state: SurfaceState,
    on_keyboard_lost: impl Fn() + 'static,
    on_pointer_crossing: impl Fn(bool) + 'static,
) -> bool {
    layer_shell::attach_top_center_overlay(
        window,
        state.expanded,
        state.pointer_inside,
        on_keyboard_lost,
        on_pointer_crossing,
    )
}

/// Applies one island state from the webview: keyboard mode (None ↔
/// OnDemand) plus the input region (pill rect ↔ expanded island rect).
/// Bounds are logical pixels relative to the surface, measured by the UI.
///
/// GTK calls must land on the main thread, so this is invoked through
/// `run_on_main_thread` from the Tauri command.
pub fn apply_island_state(window: &WebviewWindow, state: &SurfaceState, expanded: bool, bounds: layer_shell::Bounds) {
    state
        .expanded
        .store(expanded, Ordering::Relaxed);
    if let Ok(gtk_window) = window.gtk_window() {
        layer_shell::apply_island_state(&gtk_window, expanded, bounds);
    }
}

/// Fallback A (build-plan §1.3): a plain always-on-top, borderless,
/// transparent window pinned to the top-center of the monitor.
///
/// Known limits vs. the layer-shell path (risk R8):
/// - z-order is below fullscreen windows,
/// - the window can take focus,
/// - cross-workspace pinning relies on a Hyprland windowrule (see
///   `linux/README.md`); `set_always_on_top` alone covers most cases.
pub fn apply_degraded_top_center(window: &WebviewWindow) -> tauri::Result<()> {
    layer_shell::apply_degraded_top_center(window)
}
