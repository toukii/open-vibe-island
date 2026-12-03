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

//! Port of `CodexHooks.swift`: Codex CLI hook payloads and directive encoders.

use super::{clipped, json_preview_string, HookJsonValue};
use crate::events::{CodexSessionMetadata, JumpTarget};
use serde::{Deserialize, Serialize};

/// Codex `PermissionRequest` hook wait (`CodexHookInstaller
/// .managedInteractiveTimeout`).
pub const CODEX_INTERACTIVE_TIMEOUT_SECS: u64 = 60 * 60;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodexHookEventName {
    #[default]
    #[serde(rename = "SessionStart")]
    SessionStart,
    #[serde(rename = "PreToolUse")]
    PreToolUse,
    #[serde(rename = "PermissionRequest")]
    PermissionRequest,
    #[serde(rename = "PostToolUse")]
    PostToolUse,
    #[serde(rename = "UserPromptSubmit")]
    UserPromptSubmit,
    #[serde(rename = "Stop")]
    Stop,
}

/// Port of `CodexHookToolInput`: extracts `command` / `description` string
/// fields when the input is an object, keeps the raw JSON for previews, and
/// re-encodes as the raw JSON (Swift encodes `rawValue` when present).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodexHookToolInput {
    pub command: Option<String>,
    pub description: Option<String>,
    pub raw_value: Option<HookJsonValue>,
}

impl CodexHookToolInput {
    pub fn from_raw(raw_value: HookJsonValue) -> Self {
        let mut input = Self {
            command: None,
            description: None,
            raw_value: Some(raw_value.clone()),
        };
        if let HookJsonValue::Object(object) = &raw_value {
            input.command = object
                .get("command")
                .and_then(|value| value.as_str())
                .map(str::to_string);
            input.description = object
                .get("description")
                .and_then(|value| value.as_str())
                .map(str::to_string);
        }
        input
    }
}

impl Serialize for CodexHookToolInput {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.raw_value {
            Some(raw) => raw.serialize(serializer),
            None => {
                use serde::ser::SerializeMap;
                let count = self.command.is_some() as usize + self.description.is_some() as usize;
                let mut map = serializer.serialize_map(Some(count))?;
                if let Some(command) = &self.command {
                    map.serialize_entry("command", command)?;
                }
                if let Some(description) = &self.description {
                    map.serialize_entry("description", description)?;
                }
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for CodexHookToolInput {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = HookJsonValue::deserialize(deserializer)?;
        Ok(Self::from_raw(raw))
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodexPermissionMode {
    #[default]
    #[serde(rename = "default")]
    Default,
    #[serde(rename = "acceptEdits")]
    AcceptEdits,
    #[serde(rename = "plan")]
    Plan,
    #[serde(rename = "dontAsk")]
    DontAsk,
    #[serde(rename = "bypassPermissions")]
    BypassPermissions,
}

/// Port of `CodexHookPayload`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodexHookPayload {
    pub cwd: String,
    #[serde(rename = "hook_event_name")]
    pub hook_event_name: CodexHookEventName,
    pub model: String,
    #[serde(rename = "permission_mode", default)]
    pub permission_mode: CodexPermissionMode,
    #[serde(rename = "session_id")]
    pub session_id: String,
    #[serde(rename = "terminal_app", default, skip_serializing_if = "Option::is_none")]
    pub terminal_app: Option<String>,
    #[serde(rename = "terminal_session_id", default, skip_serializing_if = "Option::is_none")]
    pub terminal_session_id: Option<String>,
    #[serde(rename = "terminal_tty", default, skip_serializing_if = "Option::is_none")]
    pub terminal_tty: Option<String>,
    #[serde(rename = "terminal_title", default, skip_serializing_if = "Option::is_none")]
    pub terminal_title: Option<String>,
    #[serde(rename = "tmux_target", default, skip_serializing_if = "Option::is_none")]
    pub tmux_target: Option<String>,
    #[serde(rename = "tmux_socket_path", default, skip_serializing_if = "Option::is_none")]
    pub tmux_socket_path: Option<String>,
    #[serde(rename = "warp_pane_uuid", default, skip_serializing_if = "Option::is_none")]
    pub warp_pane_uuid: Option<String>,
    #[serde(rename = "transcript_path", default, skip_serializing_if = "Option::is_none")]
    pub transcript_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(rename = "turn_id", default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(rename = "tool_name", default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(rename = "tool_use_id", default, skip_serializing_if = "Option::is_none")]
    pub tool_use_id: Option<String>,
    #[serde(rename = "tool_input", default, skip_serializing_if = "Option::is_none")]
    pub tool_input: Option<CodexHookToolInput>,
    #[serde(rename = "tool_response", default, skip_serializing_if = "Option::is_none")]
    pub tool_response: Option<HookJsonValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(rename = "stop_hook_active", default, skip_serializing_if = "Option::is_none")]
    pub stop_hook_active: Option<bool>,
    #[serde(rename = "last_assistant_message", default, skip_serializing_if = "Option::is_none")]
    pub last_assistant_message: Option<String>,
}

/// Extracts the user-visible prompt segment from desktop/rollout noise
/// (`CodexRolloutReducer.userVisiblePromptSegment`).
pub fn user_visible_prompt_segment(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    for marker in ["## My request for Codex:", "## My request:"] {
        if let Some(position) = trimmed.rfind(marker) {
            let request = trimmed[position + marker.len()..].trim();
            return if request.is_empty() {
                None
            } else {
                Some(request.to_string())
            };
        }
    }

    // Desktop context messages are transport metadata; keep the real prompt
    // that follows the context block.
    if trimmed.starts_with("<external_codex_apps_") || trimmed.starts_with("<in-app-browser-context")
    {
        if let Some(open_end) = trimmed.find('>') {
            let tag = &trimmed[1..open_end];
            let tag = tag.split_whitespace().next().unwrap_or("");
            let closing = format!("</{tag}>");
            if let Some(end) = trimmed.find(&closing) {
                return user_visible_prompt_segment(&trimmed[end + closing.len()..]);
            }
        }
    }

    const REPLY_TAG: &str = "send_user_message_question_reply";
    let opening = format!("<{REPLY_TAG}>");
    if let Some(rest) = trimmed.strip_prefix(&opening) {
        if let Some(end) = rest.find(&format!("</{REPLY_TAG}>")) {
            let body = &rest[..end];
            if let Ok(replies) = serde_json::from_str::<Vec<serde_json::Value>>(body) {
                let answers = replies
                    .iter()
                    .filter_map(|reply| reply.get("answer").and_then(|value| value.as_str()))
                    .map(str::trim)
                    .filter(|answer| !answer.is_empty())
                    .collect::<Vec<_>>();
                return if answers.is_empty() {
                    None
                } else {
                    Some(answers.join("; "))
                };
            }
        }
    }

    if is_injected_prompt_block(trimmed) {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn is_injected_prompt_block(text: &str) -> bool {
    text.starts_with("<recommended_plugins>")
        || text.starts_with("<external_codex_apps_")
        || text.starts_with("<in-app-browser-context")
        || text.starts_with("<send_user_message_question_reply>")
        || text.starts_with("# AGENTS.md instructions")
        || text.starts_with("# Files mentioned by the user:")
        || text.starts_with("# Chrome tabs:")
        || text.starts_with("## Referenced chats with Codex:")
        || text.starts_with("<image name=")
        || text == "</image>"
        || text.starts_with("<environment_context>")
        || text.starts_with("<permissions instructions>")
        || text.starts_with("<collaboration_mode>")
        || text.starts_with("<skills_instructions>")
}

impl CodexHookPayload {
    #[must_use]
    pub fn with_runtime_context(
        mut self,
        environment: &std::collections::HashMap<String, String>,
    ) -> Self {
        if self.terminal_app.is_none() {
            self.terminal_app = super::claude::infer_terminal_app(environment);
        }
        let multiplexer = super::runtime_multiplexer_context(environment);
        if self.terminal_session_id.is_none() {
            self.terminal_session_id = multiplexer.terminal_session_id;
        }
        if self.tmux_target.is_none() {
            self.tmux_target = multiplexer.tmux_target;
        }
        if self.tmux_socket_path.is_none() {
            self.tmux_socket_path = multiplexer.tmux_socket_path;
        }
        if self.terminal_tty.is_none() {
            self.terminal_tty = super::claude::current_tty();
        }
        self
    }

    pub fn workspace_name(&self) -> String {
        crate::workspace::WorkspaceNameResolver::workspace_name(&self.cwd)
    }

    pub fn worktree_branch(&self) -> Option<String> {
        crate::workspace::WorkspaceNameResolver::worktree_branch(&self.cwd)
    }

    pub fn session_title(&self) -> String {
        format!("Codex · {}", self.workspace_name())
    }

    pub fn default_jump_target(&self) -> JumpTarget {
        let mut target = JumpTarget::new(
            self.terminal_app.clone().unwrap_or_else(|| "Unknown".to_string()),
            self.workspace_name(),
            self.terminal_title.clone().unwrap_or_else(|| {
                format!("Codex {}", self.session_id.chars().take(8).collect::<String>())
            }),
        );
        target.working_directory = Some(self.cwd.clone());
        target.terminal_session_id = self.terminal_session_id.clone();
        target.terminal_tty = self.terminal_tty.clone();
        target.tmux_target = self.tmux_target.clone();
        target.tmux_socket_path = self.tmux_socket_path.clone();
        target.warp_pane_uuid = self.warp_pane_uuid.clone();
        // For Codex.app sessions, the session id is the thread id — used for
        // the codex://threads/<id> deep-link jump.
        if self.terminal_app.as_deref() == Some("Codex.app") {
            target.codex_thread_id = Some(self.session_id.clone());
        }
        target
    }

    pub fn default_codex_metadata(&self) -> CodexSessionMetadata {
        CodexSessionMetadata {
            transcript_path: self.transcript_path.clone(),
            initial_user_prompt: self
                .prompt
                .as_deref()
                .and_then(user_visible_prompt_segment),
            last_user_prompt: self
                .prompt
                .as_deref()
                .and_then(user_visible_prompt_segment),
            last_assistant_message: self.last_assistant_message.clone(),
            current_tool: self.tool_name.clone(),
            current_command_preview: self.command_preview(),
        }
    }

    pub fn implicit_start_summary(&self) -> String {
        let workspace = self.workspace_name();
        match self.hook_event_name {
            CodexHookEventName::SessionStart => {
                if self.source.as_deref() == Some("resume") {
                    format!("Resumed Codex session in {workspace}.")
                } else {
                    format!("Started Codex session in {workspace}.")
                }
            }
            CodexHookEventName::PreToolUse => {
                format!("Codex is preparing a Bash command in {workspace}.")
            }
            CodexHookEventName::PermissionRequest => {
                format!("Codex is waiting for permission approval in {workspace}.")
            }
            CodexHookEventName::PostToolUse => {
                format!("Codex reported a Bash result in {workspace}.")
            }
            CodexHookEventName::UserPromptSubmit => {
                format!("Codex received a new prompt in {workspace}.")
            }
            CodexHookEventName::Stop => {
                format!("Codex completed a turn in {workspace}.")
            }
        }
    }

    pub fn command_text(&self) -> Option<&str> {
        self.tool_input.as_ref().and_then(|input| input.command.as_deref())
    }

    pub fn command_preview(&self) -> Option<String> {
        self.command_text().and_then(|text| clipped(text, 110))
    }

    pub fn permission_request_title(&self) -> String {
        let Some(tool_name) = &self.tool_name else {
            return "Approve Codex action".to_string();
        };
        if tool_name.is_empty() {
            return "Approve Codex action".to_string();
        }
        if is_bash_tool_name(tool_name) {
            return "Run Bash command".to_string();
        }
        if tool_name == "apply_patch" {
            return "Apply code patch".to_string();
        }
        format!("Approve {tool_name}")
    }

    pub fn permission_request_summary(&self) -> String {
        if let Some(description) = self
            .tool_input
            .as_ref()
            .and_then(|input| input.description.as_deref())
            .and_then(|text| clipped(text, 110))
        {
            if !description.is_empty() {
                return description;
            }
        }

        if let Some(command_preview) = self.command_preview() {
            return format!("Codex wants to run: {command_preview}");
        }

        if let Some(tool_name) = &self.tool_name {
            if !tool_name.is_empty() {
                return format!("Codex wants to use {tool_name}.");
            }
        }

        "Codex is requesting permission.".to_string()
    }

    pub fn permission_request_affected_path(&self) -> String {
        if let Some(command) = self.command_text() {
            return command.to_string();
        }
        if let Some(description) = self
            .tool_input
            .as_ref()
            .and_then(|input| input.description.as_deref())
        {
            return description.to_string();
        }
        if let Some(tool_name) = &self.tool_name {
            return tool_name.clone();
        }
        "Permission request".to_string()
    }

    pub fn prompt_preview(&self) -> Option<String> {
        self.prompt
            .as_deref()
            .and_then(user_visible_prompt_segment)
            .and_then(|segment| clipped(&segment, 110))
    }

    pub fn assistant_message_preview(&self) -> Option<String> {
        clipped(self.last_assistant_message.as_deref()?, 110)
    }

    pub fn tool_response_preview(&self) -> Option<String> {
        self.tool_response
            .as_ref()
            .map(|value| clipped(&json_preview_string(value), 110))
            .unwrap_or(None)
    }

    pub fn client_timeout_secs(&self) -> u64 {
        if self.hook_event_name == CodexHookEventName::PermissionRequest {
            CODEX_INTERACTIVE_TIMEOUT_SECS
        } else {
            super::claude::DEFAULT_HOOK_TIMEOUT_SECS
        }
    }
}

fn is_bash_tool_name(tool_name: &str) -> bool {
    let normalized = tool_name.to_lowercase();
    normalized == "bash" || normalized == "shell"
}

// ---------------------------------------------------------------------------
// Directives
// ---------------------------------------------------------------------------

/// `{"behavior": "allow"}` / `{"behavior": "deny", "message": ...}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "behavior")]
pub enum CodexPermissionDecision {
    #[serde(rename = "allow")]
    #[default]
    Allow,
    #[serde(rename = "deny")]
    Deny {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
}

/// `{"type": "deny", "reason": ...}` (PreToolUse legacy block) /
/// `{"type": "permissionRequest", "decision": {...}}`.
#[derive(Clone, Debug, PartialEq)]
pub enum CodexHookDirective {
    Deny { reason: String },
    PermissionRequest(CodexPermissionDecision),
}

impl Serialize for CodexHookDirective {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::Deny { reason } => {
                map.serialize_entry("type", "deny")?;
                map.serialize_entry("reason", reason)?;
            }
            Self::PermissionRequest(decision) => {
                map.serialize_entry("type", "permissionRequest")?;
                map.serialize_entry("decision", decision)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for CodexHookDirective {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        let object = raw
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("CodexHookDirective must be an object"))?;
        match object.get("type").and_then(|value| value.as_str()) {
            Some("deny") => {
                let reason = object
                    .get("reason")
                    .and_then(|value| value.as_str())
                    .ok_or_else(|| serde::de::Error::missing_field("reason"))?;
                Ok(CodexHookDirective::Deny {
                    reason: reason.to_string(),
                })
            }
            Some("permissionRequest") => {
                let decision: CodexPermissionDecision = serde_json::from_value(
                    object.get("decision").cloned().unwrap_or_default(),
                )
                .map_err(serde::de::Error::custom)?;
                Ok(CodexHookDirective::PermissionRequest(decision))
            }
            _ => Err(serde::de::Error::custom("unknown CodexHookDirective type")),
        }
    }
}

/// Port of `CodexHookOutputEncoder.standardOutput`.
pub struct CodexHookOutput;

impl CodexHookOutput {
    pub fn encode(directive: &CodexHookDirective) -> serde_json::Result<Option<Vec<u8>>> {
        let payload = match directive {
            CodexHookDirective::Deny { reason } => serde_json::json!({
                "decision": "block",
                "reason": reason,
            }),
            CodexHookDirective::PermissionRequest(decision) => serde_json::json!({
                "continue": true,
                "hookSpecificOutput": {
                    "hookEventName": "PermissionRequest",
                    "decision": decision,
                },
            }),
        };
        let mut line = serde_json::to_vec(&payload)?;
        line.push(b'\n');
        Ok(Some(line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_description_only_tool_input() {
        // Fixture mirrored from CodexHooksTests.codexPermissionRequestPayloadAcceptsDescriptionOnlyToolInput
        let payload: CodexHookPayload = serde_json::from_str(
            r#"{
              "cwd": "/tmp/demo",
              "hook_event_name": "PermissionRequest",
              "model": "gpt-5-codex",
              "permission_mode": "default",
              "session_id": "s1",
              "tool_name": "apply_patch",
              "tool_input": {
                "description": "Apply a focused patch to Sources/App.swift",
                "path": "Sources/App.swift"
              },
              "transcript_path": null,
              "turn_id": "turn-1"
            }"#,
        )
        .unwrap();

        assert_eq!(payload.hook_event_name, CodexHookEventName::PermissionRequest);
        assert_eq!(payload.tool_input.as_ref().unwrap().command, None);
        assert_eq!(
            payload.tool_input.as_ref().unwrap().description.as_deref(),
            Some("Apply a focused patch to Sources/App.swift")
        );
        assert_eq!(payload.permission_request_title(), "Apply code patch");
        assert_eq!(
            payload.permission_request_summary(),
            "Apply a focused patch to Sources/App.swift"
        );
    }

    #[test]
    fn desktop_context_does_not_become_prompt_metadata() {
        // Fixture mirrored from CodexHooksTests.desktopHookContextDoesNotBecomePromptMetadata
        let context = r#"<external_codex_apps_open_page>{"page_id":null}</external_codex_apps_open_page>"#;
        let mut payload = CodexHookPayload {
            cwd: "/tmp/project".into(),
            hook_event_name: CodexHookEventName::UserPromptSubmit,
            model: "test".into(),
            permission_mode: CodexPermissionMode::Default,
            session_id: "desktop-session".into(),
            prompt: Some(context.to_string()),
            ..Default::default()
        };
        assert_eq!(payload.default_codex_metadata().initial_user_prompt, None);
        assert_eq!(payload.prompt_preview(), None);

        payload.prompt = Some(format!("{context}\nPlease fix jumping"));
        assert_eq!(
            payload.default_codex_metadata().last_user_prompt.as_deref(),
            Some("Please fix jumping")
        );
        assert_eq!(payload.prompt_preview().as_deref(), Some("Please fix jumping"));
    }

    #[test]
    fn deny_directive_encodes_legacy_block() {
        let bytes = CodexHookOutput::encode(&CodexHookDirective::Deny {
            reason: "Blocked by Open Island".into(),
        })
        .unwrap()
        .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["decision"], serde_json::json!("block"));
        assert_eq!(value["reason"], serde_json::json!("Blocked by Open Island"));
    }

    #[test]
    fn permission_allow_encodes_doc_shape() {
        let bytes = CodexHookOutput::encode(&CodexHookDirective::PermissionRequest(
            CodexPermissionDecision::Allow,
        ))
        .unwrap()
        .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["continue"], serde_json::json!(true));
        assert_eq!(
            value["hookSpecificOutput"]["hookEventName"],
            serde_json::json!("PermissionRequest")
        );
        assert_eq!(
            value["hookSpecificOutput"]["decision"]["behavior"],
            serde_json::json!("allow")
        );
    }
}
