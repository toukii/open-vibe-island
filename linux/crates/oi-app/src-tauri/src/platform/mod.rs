//! Window-platform glue for the Linux shell.
//!
//! Isolation rule (build-plan §1.3): ALL layer-shell / compositor-specific
//! code lives in this module. `oi-core` and `oi-hooks` must never know which
//! windowing technology the shell uses; this is also the single switch point
//! between the layer-shell path and fallback A (degraded floating window).

pub mod layer_shell;

/// Attach the main window to the compositor's overlay layer, anchored to
/// the top edge, horizontally centered.
///
/// Returns `false` when wlr-layer-shell is unsupported by the compositor or
/// the GTK window could not be converted into a layer surface; the caller is
/// expected to fall back to [`apply_degraded_top_center`].
pub fn apply_layer_shell(window: &tauri::WebviewWindow) -> bool {
    layer_shell::attach_top_center_overlay(window)
}

/// Fallback A (build-plan §1.3): a plain always-on-top, borderless,
/// transparent window pinned to the top-center of the monitor.
///
/// Known limits vs. the layer-shell path (risk R8):
/// - z-order is below fullscreen windows,
/// - the window can take focus,
/// - cross-workspace pinning relies on a Hyprland windowrule (see
///   `linux/README.md`); `set_always_on_top` alone covers most cases.
pub fn apply_degraded_top_center(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    layer_shell::apply_degraded_top_center(window)
}
