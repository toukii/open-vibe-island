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

//! Port of `OpenCodeHooks.swift`: the payload the bundled OpenCode plugin
//! sends over the bridge socket (`processOpenCodeHook`).

use super::{clipped_110, HookJsonValue};
use crate::events::{JumpTarget, OpenCodeSessionMetadata, QuestionOption, QuestionPrompt, QuestionPromptItem};
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpenCodeHookEventName {
    #[default]
    #[serde(rename = "SessionStart")]
    SessionStart,
    #[serde(rename = "SessionEnd")]
    SessionEnd,
    #[serde(rename = "UserPromptSubmit")]
    UserPromptSubmit,
    #[serde(rename = "PreToolUse")]
    PreToolUse,
    #[serde(rename = "PostToolUse")]
    PostToolUse,
    #[serde(rename = "PermissionRequest")]
    PermissionRequest,
    #[serde(rename = "QuestionAsked")]
    QuestionAsked,
    #[serde(rename = "Stop")]
    Stop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenCodeQuestionOptionPayload {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "allowsFreeform", default, skip_serializing_if = "Option::is_none")]
    pub allows_freeform: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenCodeQuestionPayload {
    pub question: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    pub options: Vec<OpenCodeQuestionOptionPayload>,
    #[serde(rename = "multiSelect", default, skip_serializing_if = "Option::is_none")]
    pub multi_select: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OpenCodeHookPayload {
    #[serde(rename = "hook_event_name")]
    pub hook_event_name: OpenCodeHookEventName,
    #[serde(rename = "session_id")]
    pub session_id: String,
    pub cwd: String,
    #[serde(rename = "tool_name", default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Previews arrive as truncated JSON strings from the plugin.
    #[serde(rename = "tool_input", default, skip_serializing_if = "Option::is_none")]
    pub tool_input: Option<String>,
    #[serde(rename = "permission_id", default, skip_serializing_if = "Option::is_none")]
    pub permission_id: Option<String>,
    #[serde(rename = "permission_title", default, skip_serializing_if = "Option::is_none")]
    pub permission_title: Option<String>,
    #[serde(rename = "permission_description", default, skip_serializing_if = "Option::is_none")]
    pub permission_description: Option<String>,
    #[serde(rename = "question_id", default, skip_serializing_if = "Option::is_none")]
    pub question_id: Option<String>,
    #[serde(rename = "question_text", default, skip_serializing_if = "Option::is_none")]
    pub question_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<OpenCodeQuestionPayload>>,
    #[serde(rename = "message_content", default, skip_serializing_if = "Option::is_none")]
    pub message_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(rename = "last_assistant_message", default, skip_serializing_if = "Option::is_none")]
    pub last_assistant_message: Option<String>,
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
}

impl OpenCodeHookPayload {
    /// Port of `OpenCodeHookPayload.questionPrompt`: structured items win;
    /// otherwise fall back to `question_text`.
    pub fn question_prompt(&self) -> QuestionPrompt {
        let mut items = Vec::new();
        for question in self.questions.as_deref().unwrap_or_default() {
            let mut options = Vec::new();
            for option in &question.options {
                let label = option.label.trim();
                if label.is_empty() {
                    continue;
                }
                options.push(QuestionOption::new(
                    label.to_string(),
                    option.description.clone().unwrap_or_default(),
                ));
                if let Some(true) = option.allows_freeform {
                    if let Some(last) = options.last_mut() {
                        last.allows_freeform = true;
                    }
                }
            }

            let question_text = question.question.trim();
            if question_text.is_empty() || options.is_empty() {
                continue;
            }

            items.push(QuestionPromptItem {
                question: question_text.to_string(),
                header: question.header.clone().unwrap_or_else(|| "Question".to_string()),
                multi_select: question.multi_select.unwrap_or(false),
                options,
            });
        }

        if !items.is_empty() {
            let title = if items.len() == 1 {
                items[0].question.clone()
            } else {
                format!("OpenCode has {} questions for you.", items.len())
            };
            return QuestionPrompt::with_questions(title, items);
        }

        QuestionPrompt::with_options(
            self.question_text
                .clone()
                .unwrap_or_else(|| "OpenCode has a question for you.".to_string()),
            Vec::new(),
        )
    }

    pub fn workspace_name(&self) -> String {
        crate::workspace::WorkspaceNameResolver::workspace_name(&self.cwd)
    }

    pub fn session_title(&self) -> String {
        format!("OpenCode · {}", self.workspace_name())
    }

    pub fn default_jump_target(&self) -> JumpTarget {
        let mut target = JumpTarget::new(
            self.terminal_app.clone().unwrap_or_else(|| "Unknown".to_string()),
            self.workspace_name(),
            self.terminal_title.clone().unwrap_or_else(|| {
                format!(
                    "OpenCode {}",
                    self.session_id.chars().take(8).collect::<String>()
                )
            }),
        )
        .with_working_directory(self.cwd.clone())
        .with_terminal_session_id(self.terminal_session_id.clone())
        .with_terminal_tty(self.terminal_tty.clone());
        target.tmux_target = self.tmux_target.clone();
        target.tmux_socket_path = self.tmux_socket_path.clone();
        target
    }

    pub fn default_open_code_metadata(&self) -> OpenCodeSessionMetadata {
        OpenCodeSessionMetadata {
            initial_user_prompt: self.prompt.clone().or_else(|| self.prompt_preview()),
            last_user_prompt: self.prompt.clone().or_else(|| self.prompt_preview()),
            last_assistant_message: self
                .last_assistant_message
                .clone()
                .or_else(|| self.assistant_message_preview()),
            current_tool: self.tool_name.clone(),
            current_tool_input_preview: self.tool_input_preview(),
            model: self.model.clone(),
        }
    }

    pub fn implicit_start_summary(&self) -> String {
        let workspace = self.workspace_name();
        match self.hook_event_name {
            OpenCodeHookEventName::SessionStart => {
                format!("Started OpenCode session in {workspace}.")
            }
            OpenCodeHookEventName::SessionEnd => {
                format!("OpenCode session ended in {workspace}.")
            }
            OpenCodeHookEventName::UserPromptSubmit => {
                format!("OpenCode received a new prompt in {workspace}.")
            }
            OpenCodeHookEventName::PreToolUse => {
                format!(
                    "OpenCode is preparing {} in {workspace}.",
                    self.tool_name.as_deref().unwrap_or("a tool")
                )
            }
            OpenCodeHookEventName::PostToolUse => {
                format!(
                    "OpenCode finished {} in {workspace}.",
                    self.tool_name.as_deref().unwrap_or("a tool")
                )
            }
            OpenCodeHookEventName::PermissionRequest => {
                format!("OpenCode needs approval in {workspace}.")
            }
            OpenCodeHookEventName::QuestionAsked => {
                format!("OpenCode has a question in {workspace}.")
            }
            OpenCodeHookEventName::Stop => {
                format!("OpenCode completed a turn in {workspace}.")
            }
        }
    }

    pub fn prompt_preview(&self) -> Option<String> {
        clipped_110(self.prompt.as_deref())
    }

    pub fn assistant_message_preview(&self) -> Option<String> {
        clipped_110(self.last_assistant_message.as_deref())
    }

    pub fn tool_input_preview(&self) -> Option<String> {
        clipped_110(self.tool_input.as_deref())
    }

    pub fn client_timeout_secs(&self) -> u64 {
        super::claude::DEFAULT_HOOK_TIMEOUT_SECS
    }
}

impl JumpTarget {
    pub fn with_working_directory(mut self, value: String) -> Self {
        self.working_directory = Some(value);
        self
    }

    pub fn with_terminal_session_id(mut self, value: Option<String>) -> Self {
        self.terminal_session_id = value;
        self
    }

    pub fn with_terminal_tty(mut self, value: Option<String>) -> Self {
        self.terminal_tty = value;
        self
    }
}

/// `{"type": "allow"}` / `{"type": "deny", "reason": ...}` /
/// `{"type": "answer", "text": ...}` (OpenCodeHookDirective).
#[derive(Clone, Debug, PartialEq)]
pub enum OpenCodeHookDirective {
    Allow,
    Deny { reason: Option<String> },
    Answer { text: String },
}

impl Serialize for OpenCodeHookDirective {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::Allow => {
                map.serialize_entry("type", "allow")?;
            }
            Self::Deny { reason } => {
                map.serialize_entry("type", "deny")?;
                if let Some(reason) = reason {
                    map.serialize_entry("reason", reason)?;
                }
            }
            Self::Answer { text } => {
                map.serialize_entry("type", "answer")?;
                map.serialize_entry("text", text)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for OpenCodeHookDirective {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(field_identifier)]
        enum Field {
            #[serde(rename = "type")]
            Type,
            #[serde(rename = "reason")]
            Reason,
            #[serde(rename = "text")]
            Text,
            #[serde(other)]
            Other,
        }

        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = OpenCodeHookDirective;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an OpenCode directive object")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> Result<Self::Value, M::Error> {
                let mut kind: Option<String> = None;
                let mut reason = None;
                let mut text = None;
                while let Some(key) = map.next_key::<Field>()? {
                    match key {
                        Field::Type => kind = Some(map.next_value()?),
                        Field::Reason => reason = map.next_value()?,
                        Field::Text => text = map.next_value()?,
                        Field::Other => {
                            let _: serde::de::IgnoredAny = map.next_value()?;
                        }
                    }
                }
                match kind.as_deref() {
                    Some("allow") => Ok(OpenCodeHookDirective::Allow),
                    Some("deny") => Ok(OpenCodeHookDirective::Deny { reason }),
                    Some("answer") => Ok(OpenCodeHookDirective::Answer {
                        text: text.ok_or_else(|| serde::de::Error::missing_field("text"))?,
                    }),
                    _ => Err(serde::de::Error::missing_field("type")),
                }
            }
        }

        deserializer.deserialize_map(Visitor)
    }
}

// The plugin never reads raw JSON containers for opencode payloads; this alias
// keeps the module symmetric with the other decoders.
pub type OpenCodeRawValue = HookJsonValue;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structured_questions_become_prompt_items() {
        let payload: OpenCodeHookPayload = serde_json::from_str(
            r#"{
              "hook_event_name": "QuestionAsked",
              "session_id": "opencode-1",
              "cwd": "/tmp/repo",
              "questions": [
                {
                  "question": "Which environment?",
                  "header": "Env",
                  "multi_select": false,
                  "options": [
                    {"label": "Production", "description": "Use production"},
                    {"label": "Staging", "description": "Use staging"}
                  ]
                }
              ]
            }"#,
        )
        .unwrap();

        let prompt = payload.question_prompt();
        assert_eq!(prompt.title, "Which environment?");
        assert_eq!(prompt.questions.len(), 1);
        assert_eq!(prompt.questions[0].header, "Env");
        assert_eq!(
            prompt.questions[0].options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(),
            ["Production", "Staging"]
        );
    }

    #[test]
    fn question_text_fallback_becomes_options_only_prompt() {
        let payload: OpenCodeHookPayload = serde_json::from_str(
            r#"{
              "hook_event_name": "QuestionAsked",
              "session_id": "opencode-2",
              "cwd": "/tmp/repo",
              "question_text": "Proceed with reset?"
            }"#,
        )
        .unwrap();

        let prompt = payload.question_prompt();
        assert_eq!(prompt.title, "Proceed with reset?");
        assert!(prompt.questions.is_empty());
    }
}
