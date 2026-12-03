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

//! Hook payload decoders for the three Linux MVP agent families.
//!
//! Reference: `Sources/OpenIslandCore/{Claude,Codex,OpenCode}Hooks.swift` and
//! the wire spec in `docs/hooks.md`. Field names are the agents' snake_case
//! wire keys; the Swift side maps them onto camelCase properties, which these
//! structs mirror via `#[serde(rename)]`.

pub mod claude;
pub mod codex;
pub mod opencode;

pub use claude::{
    ClaudeHookDirective, ClaudeHookEventName, ClaudeHookOutput, ClaudeHookPayload,
    ClaudePermissionRequestDecision, ClaudePreToolUseDirective, CLAUDE_INTERACTIVE_TIMEOUT_SECS,
    DEFAULT_HOOK_TIMEOUT_SECS,
};
pub use codex::{
    CodexHookDirective, CodexHookEventName, CodexHookOutput, CodexHookPayload, CodexHookToolInput,
    CodexPermissionDecision, CODEX_INTERACTIVE_TIMEOUT_SECS,
};
pub use opencode::{OpenCodeHookDirective, OpenCodeHookEventName, OpenCodeHookPayload};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuntimeMultiplexerContext {
    pub terminal_session_id: Option<String>,
    pub tmux_target: Option<String>,
    pub tmux_socket_path: Option<String>,
}

pub fn runtime_multiplexer_context(
    environment: &std::collections::HashMap<String, String>,
) -> RuntimeMultiplexerContext {
    let mut context = RuntimeMultiplexerContext::default();
    if let Some(pane) = environment.get("WEZTERM_PANE").filter(|value| !value.is_empty()) {
        context.terminal_session_id = Some(pane.clone());
    } else if let Some(window) = environment.get("KITTY_WINDOW_ID").filter(|value| !value.is_empty()) {
        context.terminal_session_id = Some(window.clone());
    }
    let Some(pane) = environment.get("TMUX_PANE").filter(|value| !value.is_empty()) else {
        return context;
    };
    context.terminal_session_id = Some(pane.clone());
    context.tmux_socket_path = environment
        .get("TMUX")
        .and_then(|value| value.split(',').next())
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let mut command = std::process::Command::new("tmux");
    if let Some(socket) = &context.tmux_socket_path {
        command.arg("-S").arg(socket);
    }
    let output = command
        .args(["display-message", "-p", "-t", pane, "#{session_name}:#{window_index}.#{pane_index}"])
        .output();
    if let Ok(output) = output {
        if output.status.success() {
            let target = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !target.is_empty() {
                context.tmux_target = Some(target);
            }
        }
    }
    context
}

use serde::Serializer;

/// Arbitrary JSON scalar/container (`CodexHookJSONValue` in Swift). The Rust
/// port uses `serde_json::Value` directly — same variant set and ordering.
pub type HookJsonValue = serde_json::Value;

/// Serializes a `HookJsonValue` so `None` is omitted from the wire, matching
/// Swift's `encodeIfPresent`.
pub mod maybe_json {
    use super::{HookJsonValue, Serializer};
    use serde::{Deserialize, Deserializer, Serialize};

    pub fn serialize<S: Serializer>(
        value: &Option<HookJsonValue>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(value) => value.serialize(serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<HookJsonValue>, D::Error> {
        Option::<HookJsonValue>::deserialize(deserializer)
    }
}

/// Port of the shared `clipped(_:limit:)` preview helper: collapse newlines
/// and tabs to spaces, squeeze runs of spaces, and clip to `limit - 1`
/// characters plus an ellipsis.
pub(crate) fn clipped(value: &str, limit: usize) -> Option<String> {
    let collapsed = value
        .replace(['\n', '\t'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    if collapsed.is_empty() {
        return None;
    }

    let count = collapsed.chars().count();
    if count <= limit {
        return Some(collapsed);
    }

    let head: String = collapsed.chars().take(limit - 1).collect();
    Some(format!("{head}…"))
}

pub(crate) fn clipped_110(value: Option<&str>) -> Option<String> {
    value.and_then(|value| clipped(value, 110))
}

/// Renders an arbitrary JSON value the way Swift's private `stringValue(for:)`
/// helpers do (objects sorted by key, arrays comma-joined) so previews match.
pub(crate) fn json_preview_string(value: &HookJsonValue) -> String {
    match value {
        HookJsonValue::String(text) => text.clone(),
        HookJsonValue::Number(number) => number.to_string(),
        HookJsonValue::Bool(flag) => flag.to_string(),
        HookJsonValue::Null => "null".to_string(),
        HookJsonValue::Array(items) => {
            let rendered = items
                .iter()
                .map(|item| match item {
                    HookJsonValue::String(text) => text.clone(),
                    other => json_preview_string(other),
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("[{rendered}]")
        }
        HookJsonValue::Object(object) => {
            let rendered = sorted_object_entries(object)
                .into_iter()
                .map(|(key, value)| format!("{key}: {}", json_preview_string(value)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{{rendered}}}")
        }
    }
}

/// Sorted-key view over a JSON object.
fn sorted_object_entries(
    map: &serde_json::Map<String, HookJsonValue>,
) -> Vec<(&String, &HookJsonValue)> {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_by(|left, right| left.0.cmp(right.0));
    entries
}

/// Deterministic sorted-keys JSON encoding, matching Swift's
/// `encoder.outputFormatting = [.sortedKeys]` (used for correlation keys and
/// directive stdout).
pub fn sorted_keys_json(value: &HookJsonValue) -> serde_json::Result<String> {
    let mut sorted = value.clone();
    sort_in_place(&mut sorted)?;
    serde_json::to_string(&sorted)
}

fn sort_in_place(value: &mut HookJsonValue) -> serde_json::Result<()> {
    match value {
        HookJsonValue::Object(map) => {
            let sorted: serde_json::Map<String, HookJsonValue> = sorted_object_entries(map)
                .into_iter()
                .map(|(key, value)| Ok((key.clone(), value.clone())))
                .collect::<serde_json::Result<_>>()?;
            *map = sorted;
            for value in map.values_mut() {
                sort_in_place(value)?;
            }
            Ok(())
        }
        HookJsonValue::Array(items) => {
            for item in items.iter_mut() {
                sort_in_place(item)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipped_collapses_whitespace_and_caps_length() {
        assert_eq!(clipped("a\n\tb  c", 110).as_deref(), Some("a b c"));
        let long = "x".repeat(200);
        let result = clipped(&long, 110).unwrap();
        assert_eq!(result.chars().count(), 110);
        assert!(result.ends_with('…'));
    }

    #[test]
    fn sorted_keys_orders_object_keys() {
        let value: HookJsonValue =
            serde_json::from_str(r#"{"zeta":1,"alpha":{"y":2,"b":3}}"#).unwrap();
        let text = sorted_keys_json(&value).unwrap();
        assert_eq!(text, r#"{"alpha":{"b":3,"y":2},"zeta":1}"#);
    }

    #[test]
    fn json_preview_string_renders_objects_sorted() {
        let value: HookJsonValue = serde_json::from_str(r#"{"b":true,"a":[1,"s"]}"#).unwrap();
        assert_eq!(json_preview_string(&value), r#"{a: [1, s], b: true}"#);
    }
}
