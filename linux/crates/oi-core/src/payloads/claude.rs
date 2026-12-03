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

//! Port of `ClaudeHooks.swift`: the shared Claude-format hook payload used by
//! Claude Code and its forks (qoder / qwen / factory+droid / codebuddy / kimi
//! / zcode), plus its directive encoders.

use super::{clipped, clipped_110, json_preview_string, maybe_json, sorted_keys_json, HookJsonValue};
use crate::events::{
    AgentTool, ClaudePermissionBehavior, ClaudePermissionMode, ClaudePermissionUpdate,
    ClaudeSessionMetadata, ClaudeSessionStartSource, JumpTarget, QuestionOption, QuestionPrompt,
    QuestionPromptItem,
};
use serde::{Deserialize, Serialize};

/// Hook CLI client wait for ordinary (non-blocking) hooks (`OpenIslandHooksCLI`
/// default `send` timeout).
pub const DEFAULT_HOOK_TIMEOUT_SECS: u64 = 45;
/// Claude `PermissionRequest` hook wait — the user approves in the island UI,
/// so the hook stays parked for up to a day (`interactiveClaudeHookTimeout`).
pub const CLAUDE_INTERACTIVE_TIMEOUT_SECS: u64 = 24 * 60 * 60;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaudeHookEventName {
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
    #[serde(rename = "PostToolUseFailure")]
    PostToolUseFailure,
    #[serde(rename = "PermissionRequest")]
    PermissionRequest,
    #[serde(rename = "PermissionDenied")]
    PermissionDenied,
    #[serde(rename = "Notification")]
    Notification,
    #[serde(rename = "Stop")]
    Stop,
    #[serde(rename = "StopFailure")]
    StopFailure,
    #[serde(rename = "SubagentStart")]
    SubagentStart,
    #[serde(rename = "SubagentStop")]
    SubagentStop,
    #[serde(rename = "PreCompact")]
    PreCompact,
}

impl ClaudeHookEventName {
    /// `ClaudeHookEventName.isSubagentLifecycle`.
    pub fn is_subagent_lifecycle(self) -> bool {
        matches!(self, ClaudeHookEventName::SubagentStart | ClaudeHookEventName::SubagentStop)
    }
}

/// Port of `ClaudeHookPayload`. `hook_source` is stamped by the hooks CLI from
/// `--source`; the bridge uses it to resolve which Claude fork produced the
/// event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClaudeHookPayload {
    pub cwd: String,
    #[serde(rename = "hook_event_name")]
    pub hook_event_name: ClaudeHookEventName,
    #[serde(rename = "session_id")]
    pub session_id: String,
    #[serde(rename = "transcript_path", default, skip_serializing_if = "Option::is_none")]
    pub transcript_path: Option<String>,
    #[serde(rename = "permission_mode", default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<ClaudePermissionMode>,
    #[serde(rename = "agent_id", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(rename = "agent_type", default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ClaudeSessionStartSource>,
    #[serde(rename = "tool_name", default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(rename = "tool_input", default, skip_serializing_if = "Option::is_none", with = "maybe_json")]
    pub tool_input: Option<HookJsonValue>,
    #[serde(rename = "tool_use_id", default, skip_serializing_if = "Option::is_none")]
    pub tool_use_id: Option<String>,
    #[serde(rename = "tool_response", default, skip_serializing_if = "Option::is_none", with = "maybe_json")]
    pub tool_response: Option<HookJsonValue>,
    #[serde(rename = "permission_suggestions", default, skip_serializing_if = "Option::is_none")]
    pub permission_suggestions: Option<Vec<ClaudePermissionUpdate>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(rename = "notification_type", default, skip_serializing_if = "Option::is_none")]
    pub notification_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(rename = "stop_hook_active", default, skip_serializing_if = "Option::is_none")]
    pub stop_hook_active: Option<bool>,
    #[serde(rename = "last_assistant_message", default, skip_serializing_if = "Option::is_none")]
    pub last_assistant_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(rename = "error_details", default, skip_serializing_if = "Option::is_none")]
    pub error_details: Option<String>,
    #[serde(rename = "is_interrupt", default, skip_serializing_if = "Option::is_none")]
    pub is_interrupt: Option<bool>,
    #[serde(rename = "agent_transcript_path", default, skip_serializing_if = "Option::is_none")]
    pub agent_transcript_path: Option<String>,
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
    #[serde(rename = "remote", default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<bool>,
    /// Stamped by the hooks CLI from `--source` so the bridge can dispatch the
    /// right `AgentTool`.
    #[serde(rename = "hook_source", default, skip_serializing_if = "Option::is_none")]
    pub hook_source: Option<String>,
}

impl ClaudeHookPayload {
    // -- Runtime context (withRuntimeContext, Linux-adapted) ---------------

    /// Linux adaptation of `withRuntimeContext`: environment-based terminal
    /// inference + tty discovery. The AppleScript focused-terminal locator and
    /// Warp SQLite pane resolver are macOS-only and intentionally absent; the
    /// `terminal_locator` hook parameter keeps the seam for the S6 Hyprland
    /// lookup.
    #[must_use]
    pub fn with_runtime_context<L>(mut self, environment: &std::collections::HashMap<String, String>, terminal_locator: L) -> Self
    where
        L: Fn(&str) -> (Option<String>, Option<String>, Option<String>),
    {
        if self.terminal_app.is_none() {
            self.terminal_app = infer_terminal_app(environment);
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

        if self.terminal_app.as_deref() == Some("Rex") && self.terminal_session_id.is_none() {
            self.terminal_session_id = environment.get("REX_BLOCK").cloned();
        }

        if self.terminal_app.as_deref() == Some("cmux") && self.terminal_session_id.is_none() {
            self.terminal_session_id = environment.get("CMUX_SURFACE_ID").cloned();
        }

        if is_zellij_terminal_app(self.terminal_app.as_deref()) && self.terminal_session_id.is_none()
        {
            let pane_id = environment.get("ZELLIJ_PANE_ID").cloned().unwrap_or_default();
            let session_name = environment
                .get("ZELLIJ_SESSION_NAME")
                .cloned()
                .unwrap_or_default();
            if !pane_id.is_empty() {
                self.terminal_session_id = Some(format!("{pane_id}:{session_name}"));
            }
        }

        if self.terminal_tty.is_none() {
            self.terminal_tty = current_tty();
        }

        // Ghostty macOS semantics: only SessionStart/UserPromptSubmit may use
        // the focused-terminal locator; later hooks would stamp a stale pane.
        // On Linux the locator is a seam (no AppleScript), so mirror the
        // gating to stay faithful.
        let use_locator = match self.terminal_app.as_deref() {
            Some(app)
                if app.to_lowercase().contains("ghostty")
                    || app.to_lowercase().contains("jetbrains") =>
            {
                false
            }
            Some(app) if is_ghostty_terminal_app(Some(app)) => matches!(
                self.hook_event_name,
                ClaudeHookEventName::SessionStart | ClaudeHookEventName::UserPromptSubmit
            ),
            Some(app) => !should_use_focused_terminal_locator(app),
            None => false,
        };

        if use_locator {
            if let Some(app) = self.terminal_app.clone() {
                let (session_id, tty, title) = terminal_locator(&app);
                if self.terminal_session_id.is_none() {
                    self.terminal_session_id = session_id;
                }
                if self.terminal_tty.is_none() {
                    self.terminal_tty = tty;
                }
                if self.terminal_title.is_none() {
                    self.terminal_title = title;
                }
            }
        }

        self
    }

    // -- Derived presentation values ----------------------------------------

    pub fn workspace_name(&self) -> String {
        crate::workspace::WorkspaceNameResolver::workspace_name(&self.cwd)
    }

    pub fn worktree_branch(&self) -> Option<String> {
        crate::workspace::WorkspaceNameResolver::worktree_branch(&self.cwd)
    }

    pub fn session_title(&self) -> String {
        format!("{} · {}", self.resolved_agent_tool().display_name(), self.workspace_name())
    }

    /// `AgentTool` resolved from the CLI-stamped `hook_source`.
    pub fn resolved_agent_tool(&self) -> AgentTool {
        match self.hook_source.as_deref() {
            Some("qoder") => AgentTool::Qoder,
            Some("qwen") => AgentTool::QwenCode,
            Some("factory") | Some("droid") => AgentTool::Factory,
            Some("codebuddy") => AgentTool::Codebuddy,
            Some("kimi") => AgentTool::KimiCli,
            Some("zcode") => AgentTool::Zcode,
            _ => AgentTool::ClaudeCode,
        }
    }

    pub fn default_jump_target(&self) -> JumpTarget {
        let mut target = JumpTarget::new(
            self.terminal_app.clone().unwrap_or_else(|| "Unknown".to_string()),
            self.workspace_name(),
            self.terminal_title.clone().unwrap_or_else(|| {
                format!(
                    "{} {}",
                    self.resolved_agent_tool().display_name(),
                    self.session_id.chars().take(8).collect::<String>()
                )
            }),
        );
        target.working_directory = Some(self.cwd.clone());
        target.terminal_session_id = self.terminal_session_id.clone();
        target.terminal_tty = self.terminal_tty.clone();
        target.tmux_target = self.tmux_target.clone();
        target.tmux_socket_path = self.tmux_socket_path.clone();
        target
    }

    pub fn default_claude_metadata(&self) -> ClaudeSessionMetadata {
        ClaudeSessionMetadata {
            transcript_path: self
                .transcript_path
                .clone()
                .or_else(|| self.agent_transcript_path.clone()),
            initial_user_prompt: self
                .prompt
                .clone()
                .or_else(|| self.prompt_preview()),
            last_user_prompt: self
                .prompt
                .clone()
                .or_else(|| self.prompt_preview()),
            last_assistant_message: self
                .last_assistant_message
                .clone()
                .or_else(|| self.assistant_message_preview()),
            current_tool: self.tool_name.clone(),
            current_tool_input_preview: self.tool_input_preview(),
            model: self.model.clone(),
            startup_source: self.source,
            permission_mode: self.permission_mode,
            agent_id: self.agent_id.clone(),
            agent_type: self.agent_type.clone(),
            worktree_branch: self.worktree_branch(),
            active_subagents: Vec::new(),
            active_tasks: Vec::new(),
        }
    }

    pub fn implicit_start_summary(&self) -> String {
        let agent = self.resolved_agent_tool().display_name();
        let workspace = self.workspace_name();
        match self.hook_event_name {
            ClaudeHookEventName::SessionStart => match self.source {
                Some(ClaudeSessionStartSource::Resume) => {
                    format!("Resumed {agent} session in {workspace}.")
                }
                Some(ClaudeSessionStartSource::Clear) => {
                    format!("Cleared {agent} context in {workspace}.")
                }
                Some(ClaudeSessionStartSource::Compact) => {
                    format!("Compacted {agent} context in {workspace}.")
                }
                Some(ClaudeSessionStartSource::Startup) | None => {
                    format!("Started {agent} session in {workspace}.")
                }
            },
            ClaudeHookEventName::UserPromptSubmit => {
                format!("{agent} received a new prompt in {workspace}.")
            }
            ClaudeHookEventName::PreToolUse => {
                format!("{agent} is preparing {} in {workspace}.", self.tool_name.as_deref().unwrap_or("a tool"))
            }
            ClaudeHookEventName::PostToolUse => {
                format!("{agent} finished {} in {workspace}.", self.tool_name.as_deref().unwrap_or("a tool"))
            }
            ClaudeHookEventName::PostToolUseFailure => {
                format!("{agent} hit a tool error in {workspace}.")
            }
            ClaudeHookEventName::PermissionRequest => {
                format!("{agent} needs approval in {workspace}.")
            }
            ClaudeHookEventName::PermissionDenied => {
                format!("{agent} permission was denied in {workspace}.")
            }
            ClaudeHookEventName::Notification => {
                format!("{agent} sent a notification in {workspace}.")
            }
            ClaudeHookEventName::Stop => {
                format!("{agent} completed a turn in {workspace}.")
            }
            ClaudeHookEventName::StopFailure => {
                format!("{agent} failed to finish a turn in {workspace}.")
            }
            ClaudeHookEventName::SubagentStart => {
                format!("{agent} started a subagent in {workspace}.")
            }
            ClaudeHookEventName::SubagentStop => {
                format!("{agent} finished a subagent in {workspace}.")
            }
            ClaudeHookEventName::PreCompact => {
                format!("{agent} is compacting the conversation in {workspace}.")
            }
            ClaudeHookEventName::SessionEnd => {
                format!("{agent} session ended in {workspace}.")
            }
        }
    }

    /// `notificationType`/`subtype` marks Claude's idle/away backstops.
    pub fn is_idle_notification(&self) -> bool {
        [self.notification_type.as_deref(), self.subtype.as_deref()]
            .into_iter()
            .flatten()
            .map(|value| value.trim().to_lowercase())
            .any(|value| value == "idle_prompt" || value == "away_summary")
    }

    pub fn prompt_preview(&self) -> Option<String> {
        clipped_110(self.prompt.as_deref())
    }

    pub fn assistant_message_preview(&self) -> Option<String> {
        clipped_110(self.last_assistant_message.as_deref())
    }

    /// For object tool inputs, surface the most relevant field instead of the
    /// whole serialized structure.
    pub fn tool_input_preview(&self) -> Option<String> {
        if let Some(HookJsonValue::Object(object)) = &self.tool_input {
            const KEY_PRIORITY: [&str; 8] = [
                "command", "file_path", "pattern", "query", "prompt", "description", "skill",
                "url",
            ];
            for key in KEY_PRIORITY {
                if let Some(HookJsonValue::String(text)) = object.get(key) {
                    if !text.is_empty() {
                        return clipped(text, 110);
                    }
                }
            }
        }
        self.tool_input.as_ref().map(|value| {
            clipped(&json_preview_string(value), 110).unwrap_or_default()
        })
    }

    pub fn tool_response_preview(&self) -> Option<String> {
        self.tool_response
            .as_ref()
            .and_then(|value| clipped(&json_preview_string(value), 110))
    }

    pub fn notification_preview(&self) -> Option<String> {
        let preview = [self.title.as_deref(), self.message.as_deref()]
            .into_iter()
            .flatten()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        clipped(&preview, 110)
    }

    /// Correlation key matching preToolUse ↔ permissionRequest tool contexts.
    pub fn permission_correlation_key(&self) -> String {
        let input = self
            .serialized_tool_input()
            .unwrap_or_else(|| "<none>".to_string());
        format!(
            "{}|{}|{}",
            self.session_id,
            self.tool_name.as_deref().unwrap_or("<unknown>"),
            input
        )
    }

    pub fn serialized_tool_input(&self) -> Option<String> {
        self.tool_input
            .as_ref()
            .and_then(|value| sorted_keys_json(value).ok())
    }

    /// Port of `ClaudeHookPayload.questionPrompt` — parses AskUserQuestion
    /// tool input and always appends the client-side "Other" freeform option.
    pub fn question_prompt(&self) -> Option<QuestionPrompt> {
        if self.tool_name.as_deref() != Some("AskUserQuestion") {
            return None;
        }
        let HookJsonValue::Object(root) = self.tool_input.as_ref()? else {
            return None;
        };
        let HookJsonValue::Array(raw_questions) = root.get("questions")? else {
            return None;
        };

        let mut questions = Vec::new();
        for raw_question in raw_questions {
            let HookJsonValue::Object(question_object) = raw_question else {
                continue;
            };
            let (Some(HookJsonValue::String(question_text)), Some(HookJsonValue::String(header))) = (
                question_object.get("question"),
                question_object.get("header"),
            ) else {
                continue;
            };
            let HookJsonValue::Array(raw_options) = question_object.get("options")? else {
                continue;
            };

            let mut options = Vec::new();
            for raw_option in raw_options {
                let HookJsonValue::Object(option_object) = raw_option else {
                    continue;
                };
                let Some(HookJsonValue::String(label)) = option_object.get("label") else {
                    continue;
                };
                let description = option_object
                    .get("description")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                options.push(QuestionOption::new(label.clone(), description));
            }

            if options.is_empty() {
                continue;
            }

            // CLIs add "Other" client-side and tell the model not to include
            // one; mirror that here.
            options.push(QuestionOption::freeform("Other", ""));

            questions.push(QuestionPromptItem {
                question: question_text.clone(),
                header: header.clone(),
                multi_select: question_object
                    .get("multiSelect")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false),
                options,
            });
        }

        if questions.is_empty() {
            return None;
        }

        let title = if questions.len() == 1 {
            questions[0].question.clone()
        } else {
            format!("Claude has {} questions for you.", questions.len())
        };

        Some(QuestionPrompt::with_questions(title, questions))
    }

    pub fn permission_request_title(&self) -> String {
        match self.tool_name.as_deref() {
            Some("ExitPlanMode") => "Exit plan mode".to_string(),
            Some("AskUserQuestion") => "Answer Claude's questions".to_string(),
            Some(tool_name) => format!("Allow {tool_name}"),
            None => "Allow Claude tool".to_string(),
        }
    }

    pub fn permission_request_summary(&self) -> String {
        if self.tool_name.as_deref() == Some("ExitPlanMode") {
            return "Claude wants to exit plan mode and start implementation.".to_string();
        }

        if let Some(prompt) = self.question_prompt() {
            return prompt.title;
        }

        if let Some(preview) = self.notification_preview() {
            return preview;
        }

        let agent = self.resolved_agent_tool().display_name();

        if let Some(tool_name) = &self.tool_name {
            return format!("{agent} wants to run {tool_name}.");
        }

        format!("{agent} needs permission to continue.")
    }

    pub fn permission_affected_path(&self) -> String {
        if let Some(explicit) = self.extracted_path_value() {
            if !explicit.is_empty() {
                return explicit;
            }
        }

        if let Some(preview) = self.tool_input_preview() {
            if !preview.is_empty() {
                return preview;
            }
        }

        self.cwd.clone()
    }

    fn extracted_path_value(&self) -> Option<String> {
        const CANDIDATE_KEYS: [&str; 5] = [
            "file_path",
            "path",
            "notebook_path",
            "target_file",
            "working_directory",
        ];
        let HookJsonValue::Object(root) = self.tool_input.as_ref()? else {
            return None;
        };
        for key in CANDIDATE_KEYS {
            if let Some(HookJsonValue::String(value)) = root.get(key) {
                if !value.is_empty() {
                    return Some(value.clone());
                }
            }
        }
        None
    }

    /// How long the hook CLI may wait on the bridge for this payload before
    /// failing open (`OpenIslandHooksCLI` timeout tiers).
    pub fn client_timeout_secs(&self) -> u64 {
        if self.hook_event_name == ClaudeHookEventName::PermissionRequest {
            CLAUDE_INTERACTIVE_TIMEOUT_SECS
        } else {
            DEFAULT_HOOK_TIMEOUT_SECS
        }
    }
}

// ---------------------------------------------------------------------------
// Runtime context helpers (Linux)
// ---------------------------------------------------------------------------

fn is_ghostty_terminal_app(terminal_app: Option<&str>) -> bool {
    terminal_app
        .map(|app| app.to_lowercase().contains("ghostty"))
        .unwrap_or(false)
}

fn is_zellij_terminal_app(terminal_app: Option<&str>) -> bool {
    terminal_app.map(|app| app.to_lowercase() == "zellij").unwrap_or(false)
}

fn should_use_focused_terminal_locator(terminal_app: &str) -> bool {
    let lower = terminal_app.to_lowercase();
    if lower.contains("ghostty") || lower.contains("jetbrains") {
        return false;
    }
    const NO_LOCATOR_TERMINAL_APPS: [&str; 16] = [
        "cmux",
        "kaku",
        "rex",
        "wezterm",
        "zellij",
        "vs code",
        "vs code insiders",
        "cursor",
        "windsurf",
        "trae",
        "intellij idea",
        "webstorm",
        "pycharm",
        "goland",
        "clion",
        "rubymine",
    ];
    !NO_LOCATOR_TERMINAL_APPS.contains(&lower.as_str())
}

/// Port of `ClaudeHookPayload.inferTerminalApp` with Linux additions:
/// tmux/kitty detection and the WezTerm TERM_PROGRAM case. Multiplexers and
/// desktop-host markers are checked before `TERM_PROGRAM` (authoritative
/// signals that do not leak), matching the reference ordering.
pub fn infer_terminal_app(environment: &std::collections::HashMap<String, String>) -> Option<String> {
    fn has(environment: &std::collections::HashMap<String, String>, key: &str) -> bool {
        environment.get(key).map(|value| !value.is_empty()).unwrap_or(false)
    }

    // Multiplexers first: their pane context outranks the host terminal.
    if environment.contains_key("CMUX_WORKSPACE_ID") || environment.contains_key("CMUX_SOCKET_PATH") {
        return Some("cmux".to_string());
    }
    if environment.contains_key("ZELLIJ") {
        return Some("Zellij".to_string());
    }
    // Linux addition: tmux is in the MVP jump matrix (kitty + tmux).
    if environment.contains_key("TMUX") {
        return Some("tmux".to_string());
    }

    if environment.get("CLAUDE_CODE_ENTRYPOINT").map(|value| value == "claude-desktop").unwrap_or(false)
        || environment
            .get("__CFBundleIdentifier")
            .map(|value| value.to_lowercase() == "com.anthropic.claudefordesktop")
            .unwrap_or(false)
    {
        return Some("Claude.app".to_string());
    }

    if has(environment, "CONDUCTOR_SESSION_ID")
        || has(environment, "CONDUCTOR_WORKSPACE_ID")
        || environment
            .get("__CFBundleIdentifier")
            .map(|value| value.to_lowercase() == "com.conductor.app")
            .unwrap_or(false)
    {
        return Some("Conductor".to_string());
    }

    if let Some(term_program) = environment.get("TERM_PROGRAM").map(|value| value.to_lowercase()) {
        if !term_program.is_empty() {
            match term_program.as_str() {
                "apple_terminal" => return Some("Terminal".to_string()),
                "iterm.app" | "iterm2" => return Some("iTerm".to_string()),
                value if value.contains("warp") => return Some("Warp".to_string()),
                value if value.contains("ghostty") => return Some("Ghostty".to_string()),
                value if value.contains("kitty") => return Some("kitty".to_string()),
                "kaku" => return Some("Kaku".to_string()),
                "rex" => return Some("Rex".to_string()),
                "wezterm" => return Some("WezTerm".to_string()),
                "vscode" => {
                    if environment.contains_key("CURSOR_TRACE_ID") {
                        return Some("Cursor".to_string());
                    }
                    return Some("VS Code".to_string());
                }
                "vscode-insiders" => return Some("VS Code Insiders".to_string()),
                "windsurf" => return Some("Windsurf".to_string()),
                "trae" => return Some("Trae".to_string()),
                "zed" => return Some("Zed".to_string()),
                _ => {}
            }
        }
    }

    // Env-var fallbacks (GUI-inheritance leak-prone; only consulted when
    // TERM_PROGRAM gave nothing).
    if environment.contains_key("ITERM_SESSION_ID")
        || environment.get("LC_TERMINAL").map(|value| value == "iTerm2").unwrap_or(false)
    {
        return Some("iTerm".to_string());
    }
    if environment.contains_key("WARP_IS_LOCAL_SHELL_SESSION") {
        return Some("Warp".to_string());
    }
    if environment.contains_key("GHOSTTY_RESOURCES_DIR") {
        return Some("Ghostty".to_string());
    }
    // Linux additions for terminals that never set TERM_PROGRAM.
    if environment.contains_key("KITTY_WINDOW_ID") {
        return Some("kitty".to_string());
    }
    if environment.contains_key("ALACRITTY_LOG") || environment.contains_key("ALACRITTY_WINDOW_ID") {
        return Some("Alacritty".to_string());
    }

    if let Some(terminal_emulator) = environment.get("TERMINAL_EMULATOR").map(|value| value.to_lowercase()) {
        if terminal_emulator.contains("jetbrains") {
            return Some("IntelliJ IDEA".to_string());
        }
    }

    None
}

/// `tty` binary first, parent-process `ps` fallback (`currentTTY()` on Linux
/// both paths exist on Arch).
pub(crate) fn current_tty() -> Option<String> {
    if let Some(tty) = crate::transport::command_output("/usr/bin/tty", &[]) {
        if !tty.contains("not a tty") {
            return Some(tty);
        }
    }
    parent_process_tty()
}

fn parent_process_tty() -> Option<String> {
    let ppid = unsafe { libc::getppid() };
    let raw = crate::transport::command_output("/usr/bin/ps", &["-p", &ppid.to_string(), "-o", "tty="])?;
    let tty = raw.trim();
    if tty.is_empty() || tty == "??" || tty == "-" {
        return None;
    }
    Some(if tty.starts_with("/dev/") {
        tty.to_string()
    } else {
        format!("/dev/{tty}")
    })
}

// ---------------------------------------------------------------------------
// Directives (bridge → hook stdout)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClaudePreToolUseDirective {
    #[serde(rename = "permissionDecision", default, skip_serializing_if = "Option::is_none")]
    pub permission_decision: Option<ClaudePermissionBehavior>,
    #[serde(rename = "permissionDecisionReason", default, skip_serializing_if = "Option::is_none")]
    pub permission_decision_reason: Option<String>,
    #[serde(rename = "updatedInput", default, skip_serializing_if = "Option::is_none")]
    pub updated_input: Option<HookJsonValue>,
    #[serde(rename = "additionalContext", default, skip_serializing_if = "Option::is_none")]
    pub additional_context: Option<String>,
}

/// `{"behavior": "allow", ...}` / `{"behavior": "deny", ...}`.
#[derive(Clone, Debug, PartialEq)]
pub enum ClaudePermissionRequestDecision {
    Allow {
        updated_input: Option<HookJsonValue>,
        updated_permissions: Vec<ClaudePermissionUpdate>,
    },
    Deny {
        message: Option<String>,
        interrupt: bool,
    },
}

impl ClaudePermissionRequestDecision {
    pub fn allow() -> Self {
        Self::Allow {
            updated_input: None,
            updated_permissions: Vec::new(),
        }
    }

    pub fn deny_default() -> Self {
        Self::Deny {
            message: None,
            interrupt: false,
        }
    }
}

impl Serialize for ClaudePermissionRequestDecision {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::Allow {
                updated_input,
                updated_permissions,
            } => {
                map.serialize_entry("behavior", "allow")?;
                if let Some(input) = updated_input {
                    map.serialize_entry("updatedInput", input)?;
                }
                if !updated_permissions.is_empty() {
                    map.serialize_entry("updatedPermissions", updated_permissions)?;
                }
            }
            Self::Deny { message, interrupt } => {
                map.serialize_entry("behavior", "deny")?;
                if let Some(message) = message {
                    map.serialize_entry("message", message)?;
                }
                if *interrupt {
                    map.serialize_entry("interrupt", &true)?;
                }
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for ClaudePermissionRequestDecision {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "camelCase")]
        enum Field {
            Behavior,
            UpdatedInput,
            UpdatedPermissions,
            Message,
            Interrupt,
            #[serde(other)]
            Other,
        }

        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = ClaudePermissionRequestDecision;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a Claude permission decision object")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> Result<Self::Value, M::Error> {
                let mut behavior: Option<String> = None;
                let mut updated_input = None;
                let mut updated_permissions = Vec::new();
                let mut message = None;
                let mut interrupt = false;
                while let Some(key) = map.next_key::<Field>()? {
                    match key {
                        Field::Behavior => behavior = Some(map.next_value()?),
                        Field::UpdatedInput => updated_input = map.next_value()?,
                        Field::UpdatedPermissions => updated_permissions = map.next_value()?,
                        Field::Message => message = map.next_value()?,
                        Field::Interrupt => interrupt = map.next_value()?,
                        Field::Other => {
                            let _: serde::de::IgnoredAny = map.next_value()?;
                        }
                    }
                }
                match behavior.as_deref() {
                    Some("allow") => Ok(ClaudePermissionRequestDecision::Allow {
                        updated_input,
                        updated_permissions,
                    }),
                    Some("deny") => Ok(ClaudePermissionRequestDecision::Deny { message, interrupt }),
                    _ => Err(serde::de::Error::missing_field("behavior")),
                }
            }
        }

        deserializer.deserialize_map(Visitor)
    }
}

/// `{"type": "preToolUse", "directive": {...}}` /
/// `{"type": "permissionRequest", "directive": {...}}`.
#[derive(Clone, Debug, PartialEq)]
pub enum ClaudeHookDirective {
    PreToolUse(ClaudePreToolUseDirective),
    PermissionRequest(ClaudePermissionRequestDecision),
}

impl Serialize for ClaudeHookDirective {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(2))?;
        match self {
            Self::PreToolUse(directive) => {
                map.serialize_entry("type", "preToolUse")?;
                map.serialize_entry("directive", directive)?;
            }
            Self::PermissionRequest(decision) => {
                map.serialize_entry("type", "permissionRequest")?;
                map.serialize_entry("directive", decision)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for ClaudeHookDirective {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        let object = raw
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("ClaudeHookDirective must be an object"))?;
        match object.get("type").and_then(|value| value.as_str()) {
            Some("preToolUse") => {
                let directive: ClaudePreToolUseDirective = object
                    .get("directive")
                    .map(|value| serde_json::from_value(value.clone()))
                    .transpose()
                    .map_err(serde::de::Error::custom)?
                    .unwrap_or_default();
                Ok(ClaudeHookDirective::PreToolUse(directive))
            }
            Some("permissionRequest") => {
                let decision: ClaudePermissionRequestDecision = serde_json::from_value(
                    object.get("directive").cloned().unwrap_or_default(),
                )
                .map_err(serde::de::Error::custom)?;
                Ok(ClaudeHookDirective::PermissionRequest(decision))
            }
            _ => Err(serde::de::Error::custom("unknown ClaudeHookDirective type")),
        }
    }
}

/// Port of `ClaudeHookOutputEncoder.standardOutput`: the JSON the hook CLI
/// writes to stdout when the bridge returned a Claude directive, `None` when
/// nothing may be written. Shapes match `docs/hooks.md` ("PreToolUse directive
/// response" / "PermissionRequest directive response").
pub struct ClaudeHookOutput;

impl ClaudeHookOutput {
    pub fn encode(directive: &ClaudeHookDirective) -> serde_json::Result<Option<Vec<u8>>> {
        let hook_specific_output = match directive {
            ClaudeHookDirective::PreToolUse(payload) => {
                let mut output = serde_json::Map::new();
                output.insert(
                    "hookEventName".to_string(),
                    serde_json::Value::String("PreToolUse".to_string()),
                );
                if let Some(decision) = payload.permission_decision {
                    output.insert("permissionDecision".to_string(), serde_json::to_value(decision)?);
                }
                if let Some(reason) = &payload.permission_decision_reason {
                    output.insert(
                        "permissionDecisionReason".to_string(),
                        serde_json::Value::String(reason.clone()),
                    );
                }
                if let Some(input) = &payload.updated_input {
                    output.insert("updatedInput".to_string(), input.clone());
                }
                if let Some(context) = &payload.additional_context {
                    output.insert(
                        "additionalContext".to_string(),
                        serde_json::Value::String(context.clone()),
                    );
                }
                serde_json::Value::Object(output)
            }
            ClaudeHookDirective::PermissionRequest(decision) => serde_json::json!({
                "hookEventName": "PermissionRequest",
                "decision": decision,
            }),
        };

        let mut line = serde_json::to_vec(&serde_json::json!({
            "continue": true,
            "suppressOutput": true,
            "hookSpecificOutput": hook_specific_output,
        }))?;
        line.push(b'\n');
        Ok(Some(line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_away_summary_notification_fixture() {
        // Fixture mirrored from ClaudeHooksTests.claudeNotificationSubtypeCanIdentifyAwaySummary
        let payload: ClaudeHookPayload = serde_json::from_str(
            r#"{
              "cwd": "/tmp/worktree",
              "hook_event_name": "Notification",
              "session_id": "claude-away-summary",
              "subtype": "away_summary",
              "message": "Claude produced an away summary."
            }"#,
        )
        .unwrap();
        assert_eq!(payload.subtype.as_deref(), Some("away_summary"));
        assert!(payload.is_idle_notification());
        assert_eq!(payload.resolved_agent_tool(), AgentTool::ClaudeCode);
    }

    #[test]
    fn question_prompt_appends_other_freeform() {
        let payload = ClaudeHookPayload {
            cwd: "/tmp".into(),
            hook_event_name: ClaudeHookEventName::PreToolUse,
            session_id: "s1".into(),
            tool_name: Some("AskUserQuestion".into()),
            tool_input: Some(
                serde_json::json!({
                    "questions": [{
                        "question": "Pick one",
                        "header": "Pick",
                        "options": [
                            {"label": "Production", "description": ""},
                            {"label": "Staging", "description": ""},
                        ],
                    }]
                }),
            ),
            ..Default::default()
        };

        let prompt = payload.question_prompt().unwrap();
        let options = &prompt.questions[0].options;
        assert_eq!(
            options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(),
            ["Production", "Staging", "Other"]
        );
        assert!(options.last().unwrap().allows_freeform);
        assert!(options[..options.len() - 1].iter().all(|o| !o.allows_freeform));
    }

    #[test]
    fn resolved_agent_tool_maps_fork_sources() {
        for (source, expected) in [
            ("qoder", AgentTool::Qoder),
            ("qwen", AgentTool::QwenCode),
            ("factory", AgentTool::Factory),
            ("droid", AgentTool::Factory),
            ("codebuddy", AgentTool::Codebuddy),
            ("kimi", AgentTool::KimiCli),
            ("zcode", AgentTool::Zcode),
            ("claude", AgentTool::ClaudeCode),
        ] {
            let payload = ClaudeHookPayload {
                hook_source: Some(source.into()),
                cwd: "/tmp/demo".into(),
                hook_event_name: ClaudeHookEventName::SessionStart,
                session_id: "s1".into(),
                ..Default::default()
            };
            assert_eq!(payload.resolved_agent_tool(), expected, "source={source}");
        }
    }

    #[test]
    fn infer_terminal_app_prefers_tmux_and_zellij_over_term_program() {
        let mut env = std::collections::HashMap::new();
        env.insert("ZELLIJ".to_string(), "0".to_string());
        env.insert("TERM_PROGRAM".to_string(), "ghostty".to_string());
        assert_eq!(infer_terminal_app(&env).as_deref(), Some("Zellij"));

        let mut env = std::collections::HashMap::new();
        env.insert("TMUX".to_string(), "/tmp/tmux-0/default,1,0".to_string());
        assert_eq!(infer_terminal_app(&env).as_deref(), Some("tmux"));
    }

    #[test]
    fn permission_request_encoder_matches_doc_shape() {
        let decision = ClaudePermissionRequestDecision::Deny {
            message: Some("Permission denied in Open Island.".into()),
            interrupt: true,
        };
        let bytes = ClaudeHookOutput::encode(&ClaudeHookDirective::PermissionRequest(decision))
            .unwrap()
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["continue"], serde_json::json!(true));
        assert_eq!(value["suppressOutput"], serde_json::json!(true));
        assert_eq!(
            value["hookSpecificOutput"]["hookEventName"],
            serde_json::json!("PermissionRequest")
        );
        assert_eq!(
            value["hookSpecificOutput"]["decision"]["behavior"],
            serde_json::json!("deny")
        );
        assert_eq!(
            value["hookSpecificOutput"]["decision"]["interrupt"],
            serde_json::json!(true)
        );
    }
}
