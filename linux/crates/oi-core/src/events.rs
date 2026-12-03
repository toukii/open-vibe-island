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

//! Event + session value types ported from `AgentEvent.swift` and
//! `AgentSession.swift`.
//!
//! Timestamps serialize as milliseconds since 1970, matching the Swift
//! `JSONEncoder.dateEncodingStrategy = .millisecondsSince1970` used by
//! `BridgeCodec`. Variant payloads keep the Swift camelCase wire keys; enum
//! cases keep the Swift case names as the `type` discriminator and the payload
//! key (`{"type":"sessionStarted","sessionStarted":{...}}`), so envelopes
//! round-trip against the reference implementation and the bundled OpenCode
//! plugin.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Timestamp (milliseconds since 1970, integer form of Swift's Date wire format)
// ---------------------------------------------------------------------------

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

impl Timestamp {
    pub fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    pub fn as_millis(self) -> i64 {
        self.0
    }

    pub fn now() -> Self {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self(since_epoch.as_millis() as i64)
    }

    pub fn plus_seconds(self, seconds: i64) -> Self {
        Self(self.0 + seconds * 1_000)
    }
}

pub mod timestamp_millis {
    use super::{Timestamp, DESERIALIZE_HELP};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &Timestamp, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(value.as_millis())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Timestamp, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        match raw {
            serde_json::Value::Number(number) => {
                if let Some(millis) = number.as_i64() {
                    Ok(Timestamp::from_millis(millis))
                } else {
                    number
                        .as_f64()
                        .map(|millis| Timestamp::from_millis(millis as i64))
                        .ok_or_else(|| serde::de::Error::custom(DESERIALIZE_HELP))
                }
            }
            _ => Err(serde::de::Error::custom(DESERIALIZE_HELP)),
        }
    }
}

const DESERIALIZE_HELP: &str = "expected milliseconds-since-1970 number";

// ---------------------------------------------------------------------------
// Free function helper for `#[serde(with)]` on Option<Timestamp> fields
// ---------------------------------------------------------------------------

/// Timestamps nested in `Option` fields: `#[serde(with = "timestamp_millis_opt")]`.
pub mod timestamp_millis_opt {
    use super::{timestamp_millis, DESERIALIZE_HELP, Timestamp};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        value: &Option<Timestamp>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(timestamp) => timestamp_millis::serialize(timestamp, serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Timestamp>, D::Error> {
        let raw = Option::<serde_json::Number>::deserialize(deserializer)?;
        match raw {
            None => Ok(None),
            Some(number) => {
                if let Some(millis) = number.as_i64() {
                    return Ok(Some(Timestamp::from_millis(millis)));
                }
                number
                    .as_f64()
                    .map(|millis| Some(Timestamp::from_millis(millis as i64)))
                    .ok_or_else(|| serde::de::Error::custom(DESERIALIZE_HELP))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// AgentTool / SessionOrigin / SessionAttachmentState / SessionPhase
// ---------------------------------------------------------------------------

/// Port of `AgentTool.swift` (display strings and palette included — the S2
/// pill UI reads `brand_color_hex`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentTool {
    #[serde(rename = "claudeCode")]
    ClaudeCode,
    #[serde(rename = "codex")]
    Codex,
    #[serde(rename = "geminiCLI")]
    GeminiCli,
    #[serde(rename = "openCode")]
    OpenCode,
    #[serde(rename = "qoder")]
    Qoder,
    #[serde(rename = "qwenCode")]
    QwenCode,
    #[serde(rename = "factory")]
    Factory,
    #[serde(rename = "codebuddy")]
    Codebuddy,
    #[serde(rename = "cursor")]
    Cursor,
    #[serde(rename = "kimiCLI")]
    KimiCli,
    #[serde(rename = "grokBuild")]
    GrokBuild,
    #[serde(rename = "pi")]
    Pi,
    #[serde(rename = "ohMyPi")]
    OhMyPi,
    #[serde(rename = "zcode")]
    Zcode,
    #[serde(rename = "hermes")]
    Hermes,
}

impl AgentTool {
    pub fn display_name(self) -> &'static str {
        match self {
            AgentTool::ClaudeCode => "Claude Code",
            AgentTool::Codex => "Codex",
            AgentTool::GeminiCli => "Gemini CLI",
            AgentTool::OpenCode => "OpenCode",
            AgentTool::Qoder => "Qoder",
            AgentTool::QwenCode => "Qwen Code",
            AgentTool::Factory => "Factory",
            AgentTool::Codebuddy => "CodeBuddy",
            AgentTool::Cursor => "Cursor",
            AgentTool::KimiCli => "Kimi CLI",
            AgentTool::GrokBuild => "Grok",
            AgentTool::Pi => "Pi",
            AgentTool::OhMyPi => "Oh My Pi",
            AgentTool::Zcode => "ZCode",
            AgentTool::Hermes => "Hermes",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            AgentTool::ClaudeCode => "CLAUDE",
            AgentTool::Codex => "CODEX",
            AgentTool::GeminiCli => "GEMINI",
            AgentTool::OpenCode => "OPENCODE",
            AgentTool::Qoder => "QODER",
            AgentTool::QwenCode => "QWEN",
            AgentTool::Factory => "FACTORY",
            AgentTool::Codebuddy => "CODEBUDDY",
            AgentTool::Cursor => "CURSOR",
            AgentTool::KimiCli => "KIMI",
            AgentTool::GrokBuild => "GROK",
            AgentTool::Pi => "PI",
            AgentTool::OhMyPi => "OMP",
            AgentTool::Zcode => "ZCODE",
            AgentTool::Hermes => "HERMES",
        }
    }

    pub fn is_claude_code_fork(self) -> bool {
        matches!(
            self,
            AgentTool::ClaudeCode
                | AgentTool::Qoder
                | AgentTool::QwenCode
                | AgentTool::Factory
                | AgentTool::Codebuddy
                | AgentTool::KimiCli
        )
    }

    /// Per-tool brand color from the v6 Claude Design handoff (see
    /// `AgentTool.brandColorHex`).
    pub fn brand_color_hex(self) -> &'static str {
        match self {
            AgentTool::ClaudeCode => "#d97742",
            AgentTool::Codex => "#4aa3df",
            AgentTool::Cursor => "#7a5cff",
            AgentTool::GeminiCli => "#42e86b",
            AgentTool::OpenCode => "#ffb547",
            AgentTool::Qoder => "#ff6b9f",
            AgentTool::QwenCode => "#c084fc",
            AgentTool::Factory => "#6e9fff",
            AgentTool::Codebuddy => "#fca5a5",
            AgentTool::KimiCli => "#fde047",
            AgentTool::GrokBuild => "#22d3ee",
            AgentTool::Pi => "#a3e635",
            AgentTool::OhMyPi => "#f472b6",
            AgentTool::Zcode => "#2dd4bf",
            AgentTool::Hermes => "#38bdf8",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionOrigin {
    #[serde(rename = "live")]
    Live,
    #[serde(rename = "demo")]
    Demo,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionAttachmentState {
    #[default]
    #[serde(rename = "stale")]
    Stale,
    #[serde(rename = "attached")]
    Attached,
    #[serde(rename = "detached")]
    Detached,
}

impl SessionAttachmentState {
    pub fn is_live(self) -> bool {
        self == SessionAttachmentState::Attached
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionPhase {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "waitingForApproval")]
    WaitingForApproval,
    #[serde(rename = "waitingForAnswer")]
    WaitingForAnswer,
    #[serde(rename = "completed")]
    Completed,
}

impl SessionPhase {
    pub fn display_name(self) -> &'static str {
        match self {
            SessionPhase::Running => "Running",
            SessionPhase::WaitingForApproval => "Needs approval",
            SessionPhase::WaitingForAnswer => "Needs answer",
            SessionPhase::Completed => "Completed",
        }
    }

    pub fn requires_attention(self) -> bool {
        matches!(
            self,
            SessionPhase::WaitingForApproval | SessionPhase::WaitingForAnswer
        )
    }
}

// ---------------------------------------------------------------------------
// JumpTarget / PermissionRequest / Question prompt types / PermissionResolution
// ---------------------------------------------------------------------------

/// Generates a lowercase hyphenated UUID v4 without pulling in a crate.
/// Swift uses `UUID()` for permission/question ids; the concrete value only
/// has to be unique per process.
pub fn new_uuid() -> String {
    let mut bytes = [0u8; 16];
    let urandom = std::fs::File::open("/dev/urandom")
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut bytes));
    if urandom.is_err() {
        // Fallback: time + address entropy is weaker but only used when
        // /dev/urandom is unreadable, which does not happen on Linux.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        bytes[..8].copy_from_slice(&nanos.to_le_bytes());
        let addr = &bytes as *const _ as usize as u64;
        bytes[8..].copy_from_slice(&addr.to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40; // version 4
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // variant 10
    let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        hex[0..4].concat(),
        hex[4..6].concat(),
        hex[6..8].concat(),
        hex[8..10].concat(),
        hex[10..16].concat()
    )
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JumpTarget {
    #[serde(rename = "terminalApp")]
    pub terminal_app: String,
    #[serde(rename = "workspaceName")]
    pub workspace_name: String,
    #[serde(rename = "paneTitle")]
    pub pane_title: String,
    #[serde(rename = "workingDirectory", default, skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<String>,
    #[serde(rename = "terminalSessionID", default, skip_serializing_if = "Option::is_none")]
    pub terminal_session_id: Option<String>,
    #[serde(rename = "terminalTTY", default, skip_serializing_if = "Option::is_none")]
    pub terminal_tty: Option<String>,
    #[serde(rename = "tmuxTarget", default, skip_serializing_if = "Option::is_none")]
    pub tmux_target: Option<String>,
    #[serde(rename = "tmuxSocketPath", default, skip_serializing_if = "Option::is_none")]
    pub tmux_socket_path: Option<String>,
    #[serde(rename = "warpPaneUUID", default, skip_serializing_if = "Option::is_none")]
    pub warp_pane_uuid: Option<String>,
    #[serde(rename = "codexThreadID", default, skip_serializing_if = "Option::is_none")]
    pub codex_thread_id: Option<String>,
}

impl JumpTarget {
    pub fn new(
        terminal_app: impl Into<String>,
        workspace_name: impl Into<String>,
        pane_title: impl Into<String>,
    ) -> Self {
        Self {
            terminal_app: terminal_app.into(),
            workspace_name: workspace_name.into(),
            pane_title: pane_title.into(),
            working_directory: None,
            terminal_session_id: None,
            terminal_tty: None,
            tmux_target: None,
            tmux_socket_path: None,
            warp_pane_uuid: None,
            codex_thread_id: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PermissionRequest {
    #[serde(rename = "id")]
    pub id: String,
    pub title: String,
    pub summary: String,
    #[serde(rename = "affectedPath")]
    pub affected_path: String,
    #[serde(rename = "primaryActionTitle", default = "default_primary_action")]
    pub primary_action_title: String,
    #[serde(rename = "secondaryActionTitle", default = "default_secondary_action")]
    pub secondary_action_title: String,
    #[serde(rename = "toolName", default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(rename = "toolUseID", default, skip_serializing_if = "Option::is_none")]
    pub tool_use_id: Option<String>,
    #[serde(rename = "suggestedUpdates", default, skip_serializing_if = "Vec::is_empty")]
    pub suggested_updates: Vec<ClaudePermissionUpdate>,
    #[serde(rename = "requiresTerminalApproval", default)]
    pub requires_terminal_approval: bool,
}

fn default_primary_action() -> String {
    "Allow".to_string()
}

fn default_secondary_action() -> String {
    "Deny".to_string()
}

impl PermissionRequest {
    pub fn new(title: impl Into<String>, summary: impl Into<String>, affected_path: impl Into<String>) -> Self {
        Self {
            id: new_uuid(),
            title: title.into(),
            summary: summary.into(),
            affected_path: affected_path.into(),
            primary_action_title: default_primary_action(),
            secondary_action_title: default_secondary_action(),
            tool_name: None,
            tool_use_id: None,
            suggested_updates: Vec::new(),
            requires_terminal_approval: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// When true, the submitted answer is the user's typed text, not the label.
    #[serde(rename = "allowsFreeform", default)]
    pub allows_freeform: bool,
}

impl QuestionOption {
    pub fn new(label: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            id: new_uuid(),
            label: label.into(),
            description: description.into(),
            allows_freeform: false,
        }
    }

    pub fn freeform(label: impl Into<String>, description: impl Into<String>) -> Self {
        let mut option = Self::new(label, description);
        option.allows_freeform = true;
        option
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuestionPromptItem {
    pub question: String,
    pub header: String,
    pub options: Vec<QuestionOption>,
    #[serde(rename = "multiSelect", default)]
    pub multi_select: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuestionPrompt {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<QuestionPromptItem>,
}

impl QuestionPrompt {
    pub fn with_options(title: impl Into<String>, options: Vec<String>) -> Self {
        Self {
            id: new_uuid(),
            title: title.into(),
            options,
            questions: Vec::new(),
        }
    }

    pub fn with_questions(title: impl Into<String>, questions: Vec<QuestionPromptItem>) -> Self {
        let options = questions
            .first()
            .map(|item| item.options.iter().map(|o| o.label.clone()).collect())
            .unwrap_or_default();
        Self {
            id: new_uuid(),
            title: title.into(),
            options,
            questions,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestionAnswerAnnotation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestionPromptResponse {
    #[serde(rename = "rawAnswer", default, skip_serializing_if = "Option::is_none")]
    pub raw_answer: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub annotations: BTreeMap<String, QuestionAnswerAnnotation>,
}

impl QuestionPromptResponse {
    pub fn from_answer(answer: impl Into<String>) -> Self {
        Self {
            raw_answer: Some(answer.into()),
            ..Default::default()
        }
    }

    /// Port of `QuestionPromptResponse.displaySummary`.
    pub fn display_summary(&self) -> String {
        if let Some(raw) = &self.raw_answer {
            if !raw.is_empty() {
                return raw.clone();
            }
        }
        self.answers
            .iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(key, value)| format!("{key}: {value}"))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// User decision sent back through `BridgeCommand::resolvePermission`.
///
/// Wire note: the Swift reference relies on the compiler-synthesized enum
/// Codable here (single-key payload `{"allowOnce":{...}}` / `{"deny":{...}}`).
/// This port encodes the same shape and decodes tolerantly (missing optional
/// keys fall back to the Swift-side defaults).
#[derive(Clone, Debug, PartialEq)]
pub enum PermissionResolution {
    AllowOnce(AllowOnceFields),
    Deny(DenyFields),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AllowOnceFields {
    #[serde(rename = "updatedInput", default, skip_serializing_if = "Option::is_none")]
    pub updated_input: Option<serde_json::Value>,
    #[serde(rename = "updatedPermissions", default, skip_serializing_if = "Vec::is_empty")]
    pub updated_permissions: Vec<ClaudePermissionUpdate>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DenyFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub interrupt: bool,
}

impl Serialize for PermissionResolution {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(1))?;
        match self {
            PermissionResolution::AllowOnce(fields) => {
                map.serialize_entry("allowOnce", fields)?;
            }
            PermissionResolution::Deny(fields) => {
                map.serialize_entry("deny", fields)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for PermissionResolution {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        let object = raw
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("PermissionResolution must be a JSON object"))?;
        if let Some(fields) = object.get("allowOnce") {
            let fields: AllowOnceFields = if fields.is_null() {
                AllowOnceFields::default()
            } else {
                serde_json::from_value(fields.clone()).map_err(serde::de::Error::custom)?
            };
            return Ok(PermissionResolution::AllowOnce(fields));
        }
        if let Some(fields) = object.get("deny") {
            let fields: DenyFields = if fields.is_null() {
                DenyFields::default()
            } else {
                serde_json::from_value(fields.clone()).map_err(serde::de::Error::custom)?
            };
            return Ok(PermissionResolution::Deny(fields));
        }
        Err(serde::de::Error::custom(
            "PermissionResolution needs an 'allowOnce' or 'deny' key",
        ))
    }
}

impl PermissionResolution {
    pub fn allow_once() -> Self {
        PermissionResolution::AllowOnce(AllowOnceFields::default())
    }

    pub fn allow_once_with(
        updated_input: Option<serde_json::Value>,
        updated_permissions: Vec<ClaudePermissionUpdate>,
    ) -> Self {
        PermissionResolution::AllowOnce(AllowOnceFields {
            updated_input,
            updated_permissions,
        })
    }

    pub fn deny(message: Option<String>) -> Self {
        PermissionResolution::Deny(DenyFields {
            message,
            interrupt: false,
        })
    }

    pub fn deny_with(message: Option<String>, interrupt: bool) -> Self {
        PermissionResolution::Deny(DenyFields { message, interrupt })
    }

    pub fn is_approved(&self) -> bool {
        matches!(self, PermissionResolution::AllowOnce(_))
    }

    pub fn allow_once_fields(&self) -> Option<&AllowOnceFields> {
        match self {
            PermissionResolution::AllowOnce(fields) => Some(fields),
            PermissionResolution::Deny(_) => None,
        }
    }

    pub fn deny_message(&self) -> Option<&str> {
        match self {
            PermissionResolution::AllowOnce(_) => None,
            PermissionResolution::Deny(fields) => fields.message.as_deref(),
        }
    }

    pub fn deny_interrupt(&self) -> bool {
        match self {
            PermissionResolution::AllowOnce(_) => false,
            PermissionResolution::Deny(fields) => fields.interrupt,
        }
    }
}

// ---------------------------------------------------------------------------
// Claude permission updates (ClaudeHooks.swift)
// ---------------------------------------------------------------------------

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaudePermissionMode {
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
    #[serde(rename = "auto")]
    Auto,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaudePermissionBehavior {
    #[serde(rename = "allow")]
    Allow,
    #[serde(rename = "deny")]
    Deny,
    #[serde(rename = "ask")]
    Ask,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaudePermissionUpdateDestination {
    #[serde(rename = "userSettings")]
    UserSettings,
    #[serde(rename = "projectSettings")]
    ProjectSettings,
    #[serde(rename = "localSettings")]
    LocalSettings,
    #[serde(rename = "session")]
    Session,
    #[serde(rename = "cliArg")]
    CliArg,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClaudePermissionRuleValue {
    #[serde(rename = "toolName")]
    pub tool_name: String,
    #[serde(rename = "ruleContent", default, skip_serializing_if = "Option::is_none")]
    pub rule_content: Option<String>,
}

/// Wire format mirrors `ClaudePermissionUpdate`'s hand-written Codable:
/// `{"type": "addRules", "destination": ..., "rules": [...], "behavior": ...}`
/// and friends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ClaudePermissionUpdate {
    #[serde(rename = "addRules")]
    AddRules {
        destination: ClaudePermissionUpdateDestination,
        rules: Vec<ClaudePermissionRuleValue>,
        behavior: ClaudePermissionBehavior,
    },
    #[serde(rename = "replaceRules")]
    ReplaceRules {
        destination: ClaudePermissionUpdateDestination,
        rules: Vec<ClaudePermissionRuleValue>,
        behavior: ClaudePermissionBehavior,
    },
    #[serde(rename = "removeRules")]
    RemoveRules {
        destination: ClaudePermissionUpdateDestination,
        rules: Vec<ClaudePermissionRuleValue>,
        behavior: ClaudePermissionBehavior,
    },
    #[serde(rename = "setMode")]
    SetMode {
        destination: ClaudePermissionUpdateDestination,
        mode: ClaudePermissionMode,
    },
    #[serde(rename = "addDirectories")]
    AddDirectories {
        destination: ClaudePermissionUpdateDestination,
        directories: Vec<String>,
    },
    #[serde(rename = "removeDirectories")]
    RemoveDirectories {
        destination: ClaudePermissionUpdateDestination,
        directories: Vec<String>,
    },
}

// ---------------------------------------------------------------------------
// Per-agent session metadata
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodexSessionMetadata {
    #[serde(rename = "transcriptPath", default, skip_serializing_if = "Option::is_none")]
    pub transcript_path: Option<String>,
    #[serde(rename = "initialUserPrompt", default, skip_serializing_if = "Option::is_none")]
    pub initial_user_prompt: Option<String>,
    #[serde(rename = "lastUserPrompt", default, skip_serializing_if = "Option::is_none")]
    pub last_user_prompt: Option<String>,
    #[serde(rename = "lastAssistantMessage", default, skip_serializing_if = "Option::is_none")]
    pub last_assistant_message: Option<String>,
    #[serde(rename = "currentTool", default, skip_serializing_if = "Option::is_none")]
    pub current_tool: Option<String>,
    #[serde(rename = "currentCommandPreview", default, skip_serializing_if = "Option::is_none")]
    pub current_command_preview: Option<String>,
}

impl CodexSessionMetadata {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaudeSessionStartSource {
    #[serde(rename = "startup")]
    Startup,
    #[serde(rename = "resume")]
    Resume,
    #[serde(rename = "clear")]
    Clear,
    #[serde(rename = "compact")]
    Compact,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClaudeSubagentInfo {
    #[serde(rename = "agentID")]
    pub agent_id: String,
    #[serde(rename = "agentType", default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(rename = "taskDescription", default, skip_serializing_if = "Option::is_none")]
    pub task_description: Option<String>,
    #[serde(
        rename = "startedAt",
        default,
        skip_serializing_if = "Option::is_none",
        with = "timestamp_millis_opt"
    )]
    pub started_at: Option<Timestamp>,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaudeTaskStatus {
    #[default]
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "in_progress")]
    InProgress,
    #[serde(rename = "completed")]
    Completed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClaudeTaskInfo {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub status: ClaudeTaskStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClaudeSessionMetadata {
    #[serde(rename = "transcriptPath", default, skip_serializing_if = "Option::is_none")]
    pub transcript_path: Option<String>,
    #[serde(rename = "initialUserPrompt", default, skip_serializing_if = "Option::is_none")]
    pub initial_user_prompt: Option<String>,
    #[serde(rename = "lastUserPrompt", default, skip_serializing_if = "Option::is_none")]
    pub last_user_prompt: Option<String>,
    #[serde(rename = "lastAssistantMessage", default, skip_serializing_if = "Option::is_none")]
    pub last_assistant_message: Option<String>,
    #[serde(rename = "currentTool", default, skip_serializing_if = "Option::is_none")]
    pub current_tool: Option<String>,
    #[serde(rename = "currentToolInputPreview", default, skip_serializing_if = "Option::is_none")]
    pub current_tool_input_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "startupSource", default, skip_serializing_if = "Option::is_none")]
    pub startup_source: Option<ClaudeSessionStartSource>,
    #[serde(rename = "permissionMode", default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<ClaudePermissionMode>,
    #[serde(rename = "agentID", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(rename = "agentType", default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    #[serde(rename = "worktreeBranch", default, skip_serializing_if = "Option::is_none")]
    pub worktree_branch: Option<String>,
    #[serde(rename = "activeSubagents", default, skip_serializing_if = "Vec::is_empty")]
    pub active_subagents: Vec<ClaudeSubagentInfo>,
    #[serde(rename = "activeTasks", default, skip_serializing_if = "Vec::is_empty")]
    pub active_tasks: Vec<ClaudeTaskInfo>,
}

impl ClaudeSessionMetadata {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OpenCodeSessionMetadata {
    #[serde(rename = "initialUserPrompt", default, skip_serializing_if = "Option::is_none")]
    pub initial_user_prompt: Option<String>,
    #[serde(rename = "lastUserPrompt", default, skip_serializing_if = "Option::is_none")]
    pub last_user_prompt: Option<String>,
    #[serde(rename = "lastAssistantMessage", default, skip_serializing_if = "Option::is_none")]
    pub last_assistant_message: Option<String>,
    #[serde(rename = "currentTool", default, skip_serializing_if = "Option::is_none")]
    pub current_tool: Option<String>,
    #[serde(rename = "currentToolInputPreview", default, skip_serializing_if = "Option::is_none")]
    pub current_tool_input_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl OpenCodeSessionMetadata {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

// ---------------------------------------------------------------------------
// AgentSession
// ---------------------------------------------------------------------------

/// Port of `AgentSession.swift`. Defaults mirror the reference's custom
/// `init(from:)` (`attachmentState` → stale, `firstSeenAt` → updatedAt,
/// runtime flags → false).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentSession {
    pub id: String,
    pub title: String,
    pub tool: AgentTool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<SessionOrigin>,
    #[serde(default)]
    pub attachment_state: SessionAttachmentState,
    pub phase: SessionPhase,
    pub summary: String,
    #[serde(rename = "updatedAt", with = "timestamp_millis")]
    pub updated_at: Timestamp,
    #[serde(rename = "firstSeenAt", with = "timestamp_millis")]
    pub first_seen_at: Timestamp,
    #[serde(rename = "permissionRequest", default, skip_serializing_if = "Option::is_none")]
    pub permission_request: Option<PermissionRequest>,
    #[serde(rename = "questionPrompt", default, skip_serializing_if = "Option::is_none")]
    pub question_prompt: Option<QuestionPrompt>,
    #[serde(rename = "jumpTarget", default, skip_serializing_if = "Option::is_none")]
    pub jump_target: Option<JumpTarget>,
    #[serde(rename = "codexMetadata", default, skip_serializing_if = "Option::is_none")]
    pub codex_metadata: Option<CodexSessionMetadata>,
    #[serde(rename = "claudeMetadata", default, skip_serializing_if = "Option::is_none")]
    pub claude_metadata: Option<ClaudeSessionMetadata>,
    #[serde(rename = "openCodeMetadata", default, skip_serializing_if = "Option::is_none")]
    pub open_code_metadata: Option<OpenCodeSessionMetadata>,
    /// Whether this session originates from a remote (SSH) connection.
    #[serde(rename = "isRemote", default, skip_serializing_if = "std::ops::Not::not")]
    pub is_remote: bool,
    /// Whether this session's lifecycle is driven by hook events rather than
    /// process polling.
    #[serde(rename = "isHookManaged", default, skip_serializing_if = "std::ops::Not::not")]
    pub is_hook_managed: bool,
    /// Whether this Codex session originates from the Codex desktop app
    /// rather than the Codex CLI.
    #[serde(rename = "isCodexAppSession", default, skip_serializing_if = "std::ops::Not::not")]
    pub is_codex_app_session: bool,
    /// Whether the agent session has ended (received `SessionEnd` hook).
    #[serde(rename = "isSessionEnded", default, skip_serializing_if = "std::ops::Not::not")]
    pub is_session_ended: bool,
    /// Whether the agent process is currently alive according to process
    /// discovery (liveness polling lands in S6).
    #[serde(rename = "isProcessAlive", default, skip_serializing_if = "std::ops::Not::not")]
    pub is_process_alive: bool,
    /// Consecutive reconciliation polls where the process was not found.
    #[serde(rename = "processNotSeenCount", default)]
    pub process_not_seen_count: u32,
    /// Last liveness signal from a session-scoped extension heartbeat.
    #[serde(rename = "lastHeartbeatAt", default, skip_serializing_if = "Option::is_none", with = "timestamp_millis_opt")]
    pub last_heartbeat_at: Option<Timestamp>,
    /// Startup-only grace anchor for a restored Pi/OMP session.
    #[serde(rename = "heartbeatReconnectStartedAt", default, skip_serializing_if = "Option::is_none", with = "timestamp_millis_opt")]
    pub heartbeat_reconnect_started_at: Option<Timestamp>,
}

impl AgentSession {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        tool: AgentTool,
        phase: SessionPhase,
        summary: impl Into<String>,
        updated_at: Timestamp,
    ) -> Self {
        let updated_at_millis = updated_at;
        Self {
            id: id.into(),
            title: title.into(),
            tool,
            origin: None,
            attachment_state: SessionAttachmentState::Stale,
            phase,
            summary: summary.into(),
            updated_at: updated_at_millis,
            first_seen_at: updated_at_millis,
            permission_request: None,
            question_prompt: None,
            jump_target: None,
            codex_metadata: None,
            claude_metadata: None,
            open_code_metadata: None,
            is_remote: false,
            is_hook_managed: false,
            is_codex_app_session: false,
            is_session_ended: false,
            is_process_alive: false,
            process_not_seen_count: 0,
            last_heartbeat_at: None,
            heartbeat_reconnect_started_at: None,
        }
    }

    pub fn is_demo_session(&self) -> bool {
        self.origin == Some(SessionOrigin::Demo)
    }

    /// Visibility rule for the island UI (AgentSession.isVisibleInIsland).
    pub fn is_visible_in_island(&self) -> bool {
        if self.is_demo_session() {
            return true;
        }
        if self.phase.requires_attention() {
            return true;
        }
        if self.is_codex_app_session {
            if self.is_session_ended {
                return false;
            }
            return self.is_process_alive;
        }
        if self.is_hook_managed {
            return !self.is_session_ended;
        }
        self.is_process_alive
    }
}

// ---------------------------------------------------------------------------
// Event payloads
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionStarted {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    pub title: String,
    pub tool: AgentTool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<SessionOrigin>,
    #[serde(rename = "initialPhase", default = "default_initial_phase")]
    pub initial_phase: SessionPhase,
    pub summary: String,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
    #[serde(rename = "jumpTarget", default, skip_serializing_if = "Option::is_none")]
    pub jump_target: Option<JumpTarget>,
    #[serde(rename = "codexMetadata", default, skip_serializing_if = "Option::is_none")]
    pub codex_metadata: Option<CodexSessionMetadata>,
    #[serde(rename = "claudeMetadata", default, skip_serializing_if = "Option::is_none")]
    pub claude_metadata: Option<ClaudeSessionMetadata>,
    #[serde(rename = "openCodeMetadata", default, skip_serializing_if = "Option::is_none")]
    pub open_code_metadata: Option<OpenCodeSessionMetadata>,
    #[serde(rename = "isRemote", default)]
    pub is_remote: bool,
}

fn default_initial_phase() -> SessionPhase {
    SessionPhase::Running
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionActivityUpdated {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    pub summary: String,
    pub phase: SessionPhase,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PermissionRequested {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    pub request: PermissionRequest,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuestionAsked {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    pub prompt: QuestionPrompt,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionCompleted {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    pub summary: String,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
    #[serde(rename = "isInterrupt", default, skip_serializing_if = "Option::is_none")]
    pub is_interrupt: Option<bool>,
    /// When true, the agent session itself has ended (e.g. Claude's
    /// `SessionEnd` hook), as opposed to a turn-level completion where the
    /// CLI keeps waiting for the next prompt.
    #[serde(rename = "isSessionEnd", default, skip_serializing_if = "Option::is_none")]
    pub is_session_end: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JumpTargetUpdated {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    #[serde(rename = "jumpTarget")]
    pub jump_target: JumpTarget,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CodexSessionMetadataUpdated {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    #[serde(rename = "codexMetadata")]
    pub codex_metadata: CodexSessionMetadata,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClaudeSessionMetadataUpdated {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    #[serde(rename = "claudeMetadata")]
    pub claude_metadata: ClaudeSessionMetadata,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenCodeSessionMetadataUpdated {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    #[serde(rename = "openCodeMetadata")]
    pub open_code_metadata: OpenCodeSessionMetadata,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionHeartbeat {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
    #[serde(rename = "recoverySession", default, skip_serializing_if = "Option::is_none")]
    pub recovery_session: Option<SessionStarted>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionableStateResolved {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    pub summary: String,
    #[serde(with = "timestamp_millis")]
    pub timestamp: Timestamp,
}

/// Port of `AgentEvent`. Linux MVP covers the Claude/Codex/OpenCode families
/// plus the shared lifecycle events; the remaining agents keep their slot in
/// the enum layout and are added alongside their payload decoders.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentEvent {
    SessionStarted(SessionStarted),
    ActivityUpdated(SessionActivityUpdated),
    PermissionRequested(PermissionRequested),
    QuestionAsked(QuestionAsked),
    SessionCompleted(SessionCompleted),
    JumpTargetUpdated(JumpTargetUpdated),
    SessionMetadataUpdated(CodexSessionMetadataUpdated),
    ClaudeSessionMetadataUpdated(ClaudeSessionMetadataUpdated),
    OpenCodeSessionMetadataUpdated(OpenCodeSessionMetadataUpdated),
    SessionHeartbeat(SessionHeartbeat),
    ActionableStateResolved(ActionableStateResolved),
}

impl AgentEvent {
    pub fn type_tag(&self) -> &'static str {
        match self {
            AgentEvent::SessionStarted(_) => "sessionStarted",
            AgentEvent::ActivityUpdated(_) => "activityUpdated",
            AgentEvent::PermissionRequested(_) => "permissionRequested",
            AgentEvent::QuestionAsked(_) => "questionAsked",
            AgentEvent::SessionCompleted(_) => "sessionCompleted",
            AgentEvent::JumpTargetUpdated(_) => "jumpTargetUpdated",
            AgentEvent::SessionMetadataUpdated(_) => "sessionMetadataUpdated",
            AgentEvent::ClaudeSessionMetadataUpdated(_) => "claudeSessionMetadataUpdated",
            AgentEvent::OpenCodeSessionMetadataUpdated(_) => "openCodeSessionMetadataUpdated",
            AgentEvent::SessionHeartbeat(_) => "sessionHeartbeat",
            AgentEvent::ActionableStateResolved(_) => "actionableStateResolved",
        }
    }

    /// Session id carried by every event payload.
    pub fn session_id(&self) -> &str {
        match self {
            AgentEvent::SessionStarted(payload) => &payload.session_id,
            AgentEvent::ActivityUpdated(payload) => &payload.session_id,
            AgentEvent::PermissionRequested(payload) => &payload.session_id,
            AgentEvent::QuestionAsked(payload) => &payload.session_id,
            AgentEvent::SessionCompleted(payload) => &payload.session_id,
            AgentEvent::JumpTargetUpdated(payload) => &payload.session_id,
            AgentEvent::SessionMetadataUpdated(payload) => &payload.session_id,
            AgentEvent::ClaudeSessionMetadataUpdated(payload) => &payload.session_id,
            AgentEvent::OpenCodeSessionMetadataUpdated(payload) => &payload.session_id,
            AgentEvent::SessionHeartbeat(payload) => &payload.session_id,
            AgentEvent::ActionableStateResolved(payload) => &payload.session_id,
        }
    }
}

impl Serialize for AgentEvent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let payload = match self {
            AgentEvent::SessionStarted(payload) => serde_json::to_value(payload),
            AgentEvent::ActivityUpdated(payload) => serde_json::to_value(payload),
            AgentEvent::PermissionRequested(payload) => serde_json::to_value(payload),
            AgentEvent::QuestionAsked(payload) => serde_json::to_value(payload),
            AgentEvent::SessionCompleted(payload) => serde_json::to_value(payload),
            AgentEvent::JumpTargetUpdated(payload) => serde_json::to_value(payload),
            AgentEvent::SessionMetadataUpdated(payload) => serde_json::to_value(payload),
            AgentEvent::ClaudeSessionMetadataUpdated(payload) => serde_json::to_value(payload),
            AgentEvent::OpenCodeSessionMetadataUpdated(payload) => serde_json::to_value(payload),
            AgentEvent::SessionHeartbeat(payload) => serde_json::to_value(payload),
            AgentEvent::ActionableStateResolved(payload) => serde_json::to_value(payload),
        }
        .map_err(serde::ser::Error::custom)?;
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("type", self.type_tag())?;
        map.serialize_entry(self.type_tag(), &payload)?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for AgentEvent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        let object = raw
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("AgentEvent must be a JSON object"))?;
        let type_tag = object
            .get("type")
            .and_then(|value| value.as_str())
            .ok_or_else(|| serde::de::Error::missing_field("type"))?;

        let payload = object
            .get(type_tag)
            .cloned()
            .ok_or_else(|| serde::de::Error::custom(format!("missing payload key '{type_tag}'")))?;

        fn from_value<T: serde::de::DeserializeOwned, E: serde::de::Error>(
            value: serde_json::Value,
        ) -> Result<T, E> {
            serde_json::from_value(value).map_err(E::custom)
        }

        match type_tag {
            "sessionStarted" => from_value(payload).map(AgentEvent::SessionStarted),
            "activityUpdated" => from_value(payload).map(AgentEvent::ActivityUpdated),
            "permissionRequested" => from_value(payload).map(AgentEvent::PermissionRequested),
            "questionAsked" => from_value(payload).map(AgentEvent::QuestionAsked),
            "sessionCompleted" => from_value(payload).map(AgentEvent::SessionCompleted),
            "jumpTargetUpdated" => from_value(payload).map(AgentEvent::JumpTargetUpdated),
            "sessionMetadataUpdated" => from_value(payload).map(AgentEvent::SessionMetadataUpdated),
            "claudeSessionMetadataUpdated" => {
                from_value(payload).map(AgentEvent::ClaudeSessionMetadataUpdated)
            }
            "openCodeSessionMetadataUpdated" => {
                from_value(payload).map(AgentEvent::OpenCodeSessionMetadataUpdated)
            }
            "sessionHeartbeat" => from_value(payload).map(AgentEvent::SessionHeartbeat),
            "actionableStateResolved" => {
                from_value(payload).map(AgentEvent::ActionableStateResolved)
            }
            other => Err(serde::de::Error::custom(format!(
                "unknown AgentEvent type '{other}'"
            ))),
        }
    }
}

/// Port of `SessionState.sessions`' ordering helper: `updatedAt` descending,
/// ties broken by a localized-standard-compare-like natural ordering of the
/// title (Rust has no Foundation; digits sort numerically, ASCII case folded).
pub fn natural_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    let mut left_chars = left.chars().peekable();
    let mut right_chars = right.chars().peekable();
    use std::cmp::Ordering;
    loop {
        match (left_chars.peek().copied(), right_chars.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(l), Some(r)) => {
                if l.is_ascii_digit() && r.is_ascii_digit() {
                    let l_number = take_digits(&mut left_chars);
                    let r_number = take_digits(&mut right_chars);
                    if l_number != r_number {
                        return l_number.cmp(&r_number);
                    }
                    continue;
                }
                let l_folded = l.to_lowercase().next().unwrap_or(l);
                let r_folded = r.to_lowercase().next().unwrap_or(r);
                if l_folded != r_folded {
                    return l_folded.cmp(&r_folded);
                }
                // Keep scanning on case-insensitive equality, but prefer the
                // original characters deterministically when one side ends.
                left_chars.next();
                right_chars.next();
            }
        }
    }
}

fn take_digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u128 {
    let mut number: u128 = 0;
    while let Some(digit) = chars.peek().copied() {
        if let Some(value) = digit.to_digit(10) {
            number = number.saturating_mul(10).saturating_add(value as u128);
            chars.next();
        } else {
            break;
        }
    }
    number
}
