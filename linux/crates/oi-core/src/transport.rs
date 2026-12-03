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

//! Port of `BridgeTransport.swift` + `BridgeCommandClient.swift` on Linux.
//!
//! Platform deltas from the Swift reference:
//! - `SO_NOSIGPIPE` does not exist on Linux; writes go through `send(2)` with
//!   `MSG_NOSIGNAL` instead.
//! - The stable socket lives at `$XDG_RUNTIME_DIR/open-island/bridge.sock`
//!   (dir 0700, per-user) instead of `~/Library/Application Support`.
//! - Stale socket files are unlinked before bind, matching `bindListener`.
//!
//! The wire format is the reference's newline-delimited JSON envelope:
//! `{"type":"hello"|"event"|"command"|"response", ...}\n`.

use crate::events::{AgentEvent, PermissionResolution, QuestionPrompt, QuestionPromptResponse};
use crate::payloads::{ClaudeHookPayload, CodexHookPayload, OpenCodeHookDirective, OpenCodeHookPayload};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const PROTOCOL_VERSION: i64 = 1;
const DEFAULT_SERVER_LABEL: &str = "local-bridge";

/// Bridge hook timeouts (`docs/hooks.md` "Timeout Policy"): ordinary managed
/// hooks wait 45 s; Claude `PermissionRequest` 24 h; Codex `PermissionRequest`
/// 1 h. The payload decoders expose `client_timeout_secs()` per payload; these
/// constants are the tiers themselves.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct HookTimeouts;

impl HookTimeouts {
    pub const DEFAULT_SECS: u64 = 45;
    pub const CLAUDE_INTERACTIVE_SECS: u64 = 24 * 60 * 60;
    pub const CODEX_INTERACTIVE_SECS: u64 = 60 * 60;
}

// ---------------------------------------------------------------------------
// Socket location
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct BridgeSocketLocation {
    path: PathBuf,
}

impl BridgeSocketLocation {
    /// `$XDG_RUNTIME_DIR/open-island/bridge.sock` (falls back to
    /// `/tmp/open-island-<uid>/bridge.sock` when XDG_RUNTIME_DIR is unset —
    /// e.g. ssh sessions). Unlike /tmp itself, this directory is not subject
    /// to systemd-tmpfiles cleanup.
    pub fn default_path() -> PathBuf {
        if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            if !runtime_dir.is_empty() {
                return Path::new(&runtime_dir)
                    .join("open-island")
                    .join("bridge.sock");
            }
        }
        PathBuf::from(format!("/tmp/open-island-{}-bridge.sock", unsafe {
            libc::getuid()
        }))
    }

    /// `BridgeSocketLocation.currentURL`: `OPEN_ISLAND_SOCKET_PATH` wins, then
    /// the legacy `VIBE_ISLAND_SOCKET_PATH`, then the default.
    pub fn current() -> Self {
        for key in ["OPEN_ISLAND_SOCKET_PATH", "VIBE_ISLAND_SOCKET_PATH"] {
            if let Ok(path) = std::env::var(key) {
                if !path.is_empty() {
                    return Self { path: PathBuf::from(path) };
                }
            }
        }
        Self { path: Self::default_path() }
    }

    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Test helper: unique path under /tmp.
    pub fn unique_test_path() -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        std::env::temp_dir().join(format!("open-island-test-{nanos}-{}.sock", std::process::id()))
    }
}

// ---------------------------------------------------------------------------
// Envelope types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BridgeHello {
    #[serde(rename = "protocolVersion", default = "default_protocol_version")]
    pub protocol_version: i64,
    #[serde(rename = "serverLabel", default = "default_server_label")]
    pub server_label: String,
}

fn default_protocol_version() -> i64 {
    PROTOCOL_VERSION
}

fn default_server_label() -> String {
    DEFAULT_SERVER_LABEL.to_string()
}

impl Default for BridgeHello {
    fn default() -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            server_label: DEFAULT_SERVER_LABEL.to_string(),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BridgeClientRole {
    #[serde(rename = "observer")]
    Observer,
}

/// Port of `BridgeCommand`. Linux MVP registers the Claude / Codex / OpenCode
/// families plus the shared commands; later agents extend this enum the same
/// way `BridgeTransport.swift` does.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeCommand {
    RegisterClient(BridgeClientRole),
    RequestQuestion {
        session_id: String,
        prompt: QuestionPrompt,
    },
    ResolvePermission {
        session_id: String,
        resolution: PermissionResolution,
    },
    AnswerQuestion {
        session_id: String,
        response: QuestionPromptResponse,
    },
    ProcessCodexHook(CodexHookPayload),
    ProcessClaudeHook(ClaudeHookPayload),
    ProcessOpenCodeHook(OpenCodeHookPayload),
}

#[derive(Clone, Debug, PartialEq)]
pub enum BridgeCommandTag {
    RegisterClient,
    RequestQuestion,
    ResolvePermission,
    AnswerQuestion,
    ProcessCodexHook,
    ProcessClaudeHook,
    ProcessOpenCodeHook,
}

impl BridgeCommandTag {
    fn as_str(&self) -> &'static str {
        match self {
            BridgeCommandTag::RegisterClient => "registerClient",
            BridgeCommandTag::RequestQuestion => "requestQuestion",
            BridgeCommandTag::ResolvePermission => "resolvePermission",
            BridgeCommandTag::AnswerQuestion => "answerQuestion",
            BridgeCommandTag::ProcessCodexHook => "processCodexHook",
            BridgeCommandTag::ProcessClaudeHook => "processClaudeHook",
            BridgeCommandTag::ProcessOpenCodeHook => "processOpenCodeHook",
        }
    }
}

impl Serialize for BridgeCommand {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        // The OpenCode plugin sends `{"type": "...", "openCodeHook": {...}}`
        // and reads symmetric shapes; match BridgeTransport.swift exactly.
        let mut map = serializer.serialize_map(None)?;
        match self {
            BridgeCommand::RegisterClient(role) => {
                map.serialize_entry("type", BridgeCommandTag::RegisterClient.as_str())?;
                map.serialize_entry("role", role)?;
            }
            BridgeCommand::RequestQuestion { session_id, prompt } => {
                map.serialize_entry("type", BridgeCommandTag::RequestQuestion.as_str())?;
                map.serialize_entry("sessionID", session_id)?;
                map.serialize_entry("prompt", prompt)?;
            }
            BridgeCommand::ResolvePermission { session_id, resolution } => {
                map.serialize_entry("type", BridgeCommandTag::ResolvePermission.as_str())?;
                map.serialize_entry("sessionID", session_id)?;
                map.serialize_entry("resolution", resolution)?;
            }
            BridgeCommand::AnswerQuestion { session_id, response } => {
                map.serialize_entry("type", BridgeCommandTag::AnswerQuestion.as_str())?;
                map.serialize_entry("sessionID", session_id)?;
                map.serialize_entry("response", response)?;
            }
            BridgeCommand::ProcessCodexHook(payload) => {
                map.serialize_entry("type", BridgeCommandTag::ProcessCodexHook.as_str())?;
                map.serialize_entry("codexHook", payload)?;
            }
            BridgeCommand::ProcessClaudeHook(payload) => {
                map.serialize_entry("type", BridgeCommandTag::ProcessClaudeHook.as_str())?;
                map.serialize_entry("claudeHook", payload)?;
            }
            BridgeCommand::ProcessOpenCodeHook(payload) => {
                map.serialize_entry("type", BridgeCommandTag::ProcessOpenCodeHook.as_str())?;
                map.serialize_entry("openCodeHook", payload)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for BridgeCommand {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        let object = raw
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("BridgeCommand must be an object"))?;
        let kind = object
            .get("type")
            .and_then(|value| value.as_str())
            .ok_or_else(|| serde::de::Error::missing_field("type"))?;

        fn field<E: serde::de::Error>(
            object: &serde_json::Map<String, serde_json::Value>,
            key: &'static str,
        ) -> Result<serde_json::Value, E> {
            object
                .get(key)
                .cloned()
                .ok_or_else(|| E::missing_field(key))
        }

        match kind {
            "registerClient" => {
                let role: BridgeClientRole =
                    serde_json::from_value(field(object, "role")?).map_err(serde::de::Error::custom)?;
                Ok(BridgeCommand::RegisterClient(role))
            }
            "requestQuestion" => Ok(BridgeCommand::RequestQuestion {
                session_id: serde_json::from_value(field(object, "sessionID")?)
                    .map_err(serde::de::Error::custom)?,
                prompt: serde_json::from_value(field(object, "prompt")?)
                    .map_err(serde::de::Error::custom)?,
            }),
            "resolvePermission" => Ok(BridgeCommand::ResolvePermission {
                session_id: serde_json::from_value(field(object, "sessionID")?)
                    .map_err(serde::de::Error::custom)?,
                resolution: serde_json::from_value(field(object, "resolution")?)
                    .map_err(serde::de::Error::custom)?,
            }),
            "answerQuestion" => Ok(BridgeCommand::AnswerQuestion {
                session_id: serde_json::from_value(field(object, "sessionID")?)
                    .map_err(serde::de::Error::custom)?,
                response: serde_json::from_value(field(object, "response")?)
                    .map_err(serde::de::Error::custom)?,
            }),
            "processCodexHook" => Ok(BridgeCommand::ProcessCodexHook(
                serde_json::from_value(field(object, "codexHook")?)
                    .map_err(serde::de::Error::custom)?,
            )),
            "processClaudeHook" => Ok(BridgeCommand::ProcessClaudeHook(
                serde_json::from_value(field(object, "claudeHook")?)
                    .map_err(serde::de::Error::custom)?,
            )),
            "processOpenCodeHook" => Ok(BridgeCommand::ProcessOpenCodeHook(
                serde_json::from_value(field(object, "openCodeHook")?)
                    .map_err(serde::de::Error::custom)?,
            )),
            other => Err(serde::de::Error::custom(format!(
                "unknown BridgeCommand type '{other}'"
            ))),
        }
    }
}

/// Port of `BridgeResponse`.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeResponse {
    Acknowledged,
    CodexHookDirective(crate::payloads::CodexHookDirective),
    ClaudeHookDirective(crate::payloads::ClaudeHookDirective),
    OpenCodeHookDirective(OpenCodeHookDirective),
}

impl BridgeResponse {
    pub fn type_tag(&self) -> &'static str {
        match self {
            BridgeResponse::Acknowledged => "acknowledged",
            BridgeResponse::CodexHookDirective(_) => "codexHookDirective",
            BridgeResponse::ClaudeHookDirective(_) => "claudeHookDirective",
            BridgeResponse::OpenCodeHookDirective(_) => "openCodeHookDirective",
        }
    }
}

impl Serialize for BridgeResponse {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        match self {
            BridgeResponse::Acknowledged => {
                map.serialize_entry("type", "acknowledged")?;
            }
            BridgeResponse::CodexHookDirective(directive) => {
                map.serialize_entry("type", "codexHookDirective")?;
                map.serialize_entry("directive", directive)?;
            }
            BridgeResponse::ClaudeHookDirective(directive) => {
                map.serialize_entry("type", "claudeHookDirective")?;
                map.serialize_entry("directive", directive)?;
            }
            BridgeResponse::OpenCodeHookDirective(directive) => {
                map.serialize_entry("type", "openCodeHookDirective")?;
                map.serialize_entry("directive", directive)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for BridgeResponse {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        let object = raw
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("BridgeResponse must be an object"))?;
        match object.get("type").and_then(|value| value.as_str()) {
            Some("acknowledged") => Ok(BridgeResponse::Acknowledged),
            Some("codexHookDirective") => Ok(BridgeResponse::CodexHookDirective(
                serde_json::from_value(
                    object.get("directive").cloned().unwrap_or_default(),
                )
                .map_err(serde::de::Error::custom)?,
            )),
            Some("claudeHookDirective") => Ok(BridgeResponse::ClaudeHookDirective(
                serde_json::from_value(
                    object.get("directive").cloned().unwrap_or_default(),
                )
                .map_err(serde::de::Error::custom)?,
            )),
            Some("openCodeHookDirective") => Ok(BridgeResponse::OpenCodeHookDirective(
                serde_json::from_value(
                    object.get("directive").cloned().unwrap_or_default(),
                )
                .map_err(serde::de::Error::custom)?,
            )),
            _ => Err(serde::de::Error::custom("unknown BridgeResponse type")),
        }
    }
}

/// Port of `BridgeEnvelope` — adjacent-tag wire shape
/// `{"type":"event","event":{…}}`: the payload rides under a key equal to the
/// lowercase variant name (BridgeTransport.swift `CodingKeys`), NOT serde's
/// internally-tagged flattening.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeEnvelope {
    Hello(BridgeHello),
    /// Boxed: the large payloads (AgentEvent, BridgeCommand) dwarf the other
    /// variants and envelopes sit in line buffers, so the indirection costs
    /// nothing and keeps the enum small (clippy::large_enum_variant).
    Event(Box<AgentEvent>),
    Command(Box<BridgeCommand>),
    Response(BridgeResponse),
}

impl BridgeEnvelope {
    fn type_tag(&self) -> &'static str {
        match self {
            BridgeEnvelope::Hello(_) => "hello",
            BridgeEnvelope::Event(_) => "event",
            BridgeEnvelope::Command(_) => "command",
            BridgeEnvelope::Response(_) => "response",
        }
    }
}

impl Serialize for BridgeEnvelope {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let payload = match self {
            BridgeEnvelope::Hello(payload) => serde_json::to_value(payload),
            BridgeEnvelope::Event(payload) => serde_json::to_value(payload),
            BridgeEnvelope::Command(payload) => serde_json::to_value(payload),
            BridgeEnvelope::Response(payload) => serde_json::to_value(payload),
        }
        .map_err(serde::ser::Error::custom)?;
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("type", self.type_tag())?;
        map.serialize_entry(self.type_tag(), &payload)?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for BridgeEnvelope {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        let object = raw
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("BridgeEnvelope must be a JSON object"))?;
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
            "hello" => from_value(payload).map(BridgeEnvelope::Hello),
            "event" => from_value(payload).map(|event| BridgeEnvelope::Event(Box::new(event))),
            "command" => from_value(payload).map(|command| BridgeEnvelope::Command(Box::new(command))),
            "response" => from_value(payload).map(BridgeEnvelope::Response),
            other => Err(serde::de::Error::custom(format!(
                "unknown BridgeEnvelope type '{other}'"
            ))),
        }
    }
}

// ---------------------------------------------------------------------------
// Codec
// ---------------------------------------------------------------------------

/// Port of `BridgeCodec`: newline-delimited envelope framing with a resumable
/// scan cursor (the Swift comment documents why: restarting the scan each call
/// was O(n²) on multi-megabyte hook payloads).
pub struct BridgeCodec;

impl BridgeCodec {
    pub fn encode_line(envelope: &BridgeEnvelope) -> serde_json::Result<Vec<u8>> {
        let mut line = serde_json::to_vec(envelope)?;
        line.push(b'\n');
        Ok(line)
    }

    /// Decodes every complete envelope in `buffer`, draining consumed bytes.
    /// Malformed envelopes raise `TransportError::MalformedEnvelope` (the
    /// reference closes the connection in that case).
    pub fn decode_lines(
        buffer: &mut Vec<u8>,
        scan_cursor: &mut usize,
    ) -> Result<Vec<BridgeEnvelope>, TransportError> {
        let mut messages = Vec::new();
        loop {
            let search_start = (*scan_cursor).min(buffer.len());
            let newline_index = match buffer[search_start..].iter().position(|byte| *byte == b'\n') {
                Some(offset) => search_start + offset,
                None => {
                    *scan_cursor = buffer.len();
                    break;
                }
            };
            let line: Vec<u8> = buffer[..newline_index].to_vec();
            buffer.drain(..=newline_index);
            *scan_cursor = 0;

            if line.is_empty() {
                continue;
            }

            let envelope: BridgeEnvelope = serde_json::from_slice(&line)
                .map_err(|_| TransportError::MalformedEnvelope)?;
            messages.push(envelope);
        }
        Ok(messages)
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("the bridge transport received malformed data")]
    MalformedEnvelope,
    #[error("the unix socket path is too long for sockaddr_un")]
    SocketPathTooLong,
    #[error("the local bridge listener failed: {0}")]
    ListenerFailed(String),
    #[error("{name} failed with errno {code}")]
    SystemCallFailed { name: &'static str, code: i32 },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to encode the bridge envelope: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("timed out waiting for the local bridge response")]
    ResponseTimedOut,
}

// ---------------------------------------------------------------------------
// Socket helpers
// ---------------------------------------------------------------------------

/// Truncation guard matching `withUnixSocketAddress` (sun_path on Linux holds
/// 108 bytes including the NUL).
fn ensure_path_fits(path: &Path) -> Result<(), TransportError> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.len() >= 108 {
        return Err(TransportError::SocketPathTooLong);
    }
    Ok(())
}

trait OsStrBytes {
    fn as_bytes(&self) -> &[u8];
}

impl OsStrBytes for std::ffi::OsStr {
    fn as_bytes(&self) -> &[u8] {
        std::os::unix::ffi::OsStrExt::as_bytes(self)
    }
}

/// `writeAll` from BridgeTransport.swift, Linux flavor: `send(2)` with
/// `MSG_NOSIGNAL` replaces the macOS `SO_NOSIGPIPE` socket option.
pub fn write_all_fd(fd: i32, mut data: &[u8]) -> Result<(), TransportError> {
    while !data.is_empty() {
        let written = unsafe {
            libc::send(fd, data.as_ptr().cast(), data.len(), libc::MSG_NOSIGNAL)
        };
        if written > 0 {
            data = &data[written as usize..];
            continue;
        }
        if written < 0 {
            let errno = std::io::Error::last_os_error();
            if errno.kind() == std::io::ErrorKind::WouldBlock || errno.raw_os_error() == Some(libc::EINTR) {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            return Err(TransportError::SystemCallFailed {
                name: "send",
                code: errno.raw_os_error().unwrap_or(0),
            });
        }
    }
    Ok(())
}

/// Outcome of a deadline-bounded client write (see `write_all_fd_bounded`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundedWrite {
    Written,
    /// The peer stopped draining its buffer — the write never completed
    /// within the deadline. The caller must treat the client as wedged and
    /// drop it (with the disconnect cleanup), never retry forever.
    TimedOut,
    /// The socket failed (EPIPE / ECONNRESET / …) — the peer is gone.
    Failed,
}

/// `write_all_fd` with a hard deadline, for SERVER-side writes to client
/// streams. A unix-socket `send` blocks forever once the peer stops reading
/// a full buffer (dead hook CLI, wedged observer), and `write_all_fd`'s
/// WouldBlock retry loop would then hang the calling thread indefinitely.
/// Every `poll(POLLOUT)` round waits at most the remaining budget; on
/// expiry the caller learns `TimedOut` instead of blocking the daemon.
///
/// This is the Sprint 4 E2E finding: the daemon used to write client
/// responses/broadcasts while holding the shared client map, so one dead
/// peer wedged directive delivery for every other client and stalled the
/// accept loop behind it.
pub fn write_all_fd_bounded(fd: i32, mut data: &[u8], timeout: Duration) -> BoundedWrite {
    let deadline = std::time::Instant::now() + timeout;
    while !data.is_empty() {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return BoundedWrite::TimedOut;
        }
        let mut poll_fd = libc::pollfd {
            fd,
            events: libc::POLLOUT,
            revents: 0,
        };
        // poll's timeout is i32 milliseconds; cap like the deadline math above.
        let wait_ms = remaining.as_millis().min(i32::MAX as u128) as i32;
        let ready = unsafe { libc::poll(&mut poll_fd, 1, wait_ms) };
        if ready < 0 {
            let errno = std::io::Error::last_os_error();
            if errno.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return BoundedWrite::Failed;
        }
        if ready == 0 {
            return BoundedWrite::TimedOut;
        }
        let written = unsafe {
            libc::send(fd, data.as_ptr().cast(), data.len(), libc::MSG_NOSIGNAL)
        };
        if written > 0 {
            data = &data[written as usize..];
            continue;
        }
        if written < 0 {
            let errno = std::io::Error::last_os_error();
            match errno.raw_os_error() {
                Some(libc::EINTR) | Some(libc::EAGAIN) | Some(libc::EWOULDBLOCK) => continue,
                _ => return BoundedWrite::Failed,
            }
        }
    }
    BoundedWrite::Written
}

/// Runs a command and returns its trimmed stdout (`commandOutput`); `None` on
/// any failure. Used by runtime-context probing (tty discovery).
pub fn command_output(executable: &str, arguments: &[&str]) -> Option<String> {
    let output = std::process::Command::new(executable)
        .args(arguments)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_string())
}

// ---------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------

/// Port of `BridgeCommandClient`: one-shot connect → send → await response.
pub struct BridgeCommandClient {
    socket_path: PathBuf,
}

impl BridgeCommandClient {
    pub fn new() -> Self {
        Self {
            socket_path: BridgeSocketLocation::current().path().to_path_buf(),
        }
    }

    pub fn at_path(path: impl Into<PathBuf>) -> Self {
        Self { socket_path: path.into() }
    }

    /// Sends one command and blocks for the first response envelope, at most
    /// `timeout` (the Swift client sets SO_RCVTIMEO/SO_SNDTIMEO; std stream
    /// timeouts are the same mechanism).
    pub fn send(
        &self,
        command: BridgeCommand,
        timeout: Duration,
    ) -> Result<BridgeResponse, TransportError> {
        ensure_path_fits(Path::new(&self.socket_path))?;
        let mut stream = UnixStream::connect(&self.socket_path)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;

        let data = BridgeCodec::encode_line(&BridgeEnvelope::Command(Box::new(command)))?;
        write_all_fd(stream.as_raw_fd(), &data)?;

        let mut buffer: Vec<u8> = Vec::new();
        let mut scan_cursor = 0usize;
        let mut chunk = [0u8; 8_192];
        loop {
            let read = stream.read(&mut chunk)?;
            if read == 0 {
                // Server closed before answering — the caller treats this as
                // fail-open (Swift returns nil).
                return Err(TransportError::ResponseTimedOut);
            }
            buffer.extend_from_slice(&chunk[..read]);
            for envelope in BridgeCodec::decode_lines(&mut buffer, &mut scan_cursor)? {
                if let BridgeEnvelope::Response(response) = envelope {
                    return Ok(response);
                }
            }
        }
    }
}

impl Default for BridgeCommandClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Observer stream client (`LocalBridgeClient`): registers as observer and
/// yields broadcast events.
pub struct BridgeObserverClient {
    stream: MutexStream,
    buffer: Vec<u8>,
    scan_cursor: usize,
}

struct MutexStream(UnixStream);

impl BridgeObserverClient {
    pub fn connect(socket_path: impl AsRef<Path>) -> Result<Self, TransportError> {
        let path = socket_path.as_ref();
        ensure_path_fits(path)?;
        let stream = UnixStream::connect(path)?;
        Ok(Self {
            stream: MutexStream(stream),
            buffer: Vec::new(),
            scan_cursor: 0,
        })
    }

    pub fn register_observer(&mut self) -> Result<BridgeResponse, TransportError> {
        let data = BridgeCodec::encode_line(&BridgeEnvelope::Command(Box::new(
            BridgeCommand::RegisterClient(BridgeClientRole::Observer),
        )))?;
        write_all_fd(self.stream.0.as_raw_fd(), &data)?;
        self.next_response()
    }

    pub fn send_command(&mut self, command: BridgeCommand) -> Result<BridgeResponse, TransportError> {
        let data = BridgeCodec::encode_line(&BridgeEnvelope::Command(Box::new(command)))?;
        write_all_fd(self.stream.0.as_raw_fd(), &data)?;
        self.next_response()
    }

    fn next_response(&mut self) -> Result<BridgeResponse, TransportError> {
        loop {
            for envelope in BridgeCodec::decode_lines(&mut self.buffer, &mut self.scan_cursor)? {
                if let BridgeEnvelope::Response(response) = envelope {
                    return Ok(response);
                }
            }
            let mut chunk = [0u8; 8_192];
            let read = self.stream.0.read(&mut chunk)?;
            if read == 0 {
                return Err(TransportError::ResponseTimedOut);
            }
            self.buffer.extend_from_slice(&chunk[..read]);
        }
    }

    /// Blocking read of the next broadcast envelope.
    pub fn next_envelope(&mut self) -> Result<BridgeEnvelope, TransportError> {
        loop {
            if let Some(envelope) =
                BridgeCodec::decode_lines(&mut self.buffer, &mut self.scan_cursor)?
                    .into_iter()
                    .next()
            {
                return Ok(envelope);
            }
            let mut chunk = [0u8; 8_192];
            let read = self.stream.0.read(&mut chunk)?;
            if read == 0 {
                return Err(TransportError::Io(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "bridge closed the observer stream",
                )));
            }
            self.buffer.extend_from_slice(&chunk[..read]);
        }
    }

    pub fn stream(&mut self) -> &mut UnixStream {
        &mut self.stream.0
    }
}

// ---------------------------------------------------------------------------
// Listener
// ---------------------------------------------------------------------------

/// Port of `BridgeServer.bindListener`: create the parent directory (0700 on
/// Linux), unlink any stale socket file, bind and listen.
pub struct BridgeListener {
    listener: UnixListener,
    socket_path: PathBuf,
}

impl BridgeListener {
    pub fn bind(socket_path: impl AsRef<Path>) -> Result<Self, TransportError> {
        let path = socket_path.as_ref().to_path_buf();
        ensure_path_fits(&path)?;

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                // Tighten permissions ONLY on a directory this call created.
                // The /tmp fallback path (`/tmp/open-island-<uid>-bridge.sock`)
                // has `/tmp` as its parent: chmod 0700 on it fails with EPERM
                // (root-owned) — which used to make the whole fallback path
                // unusable — and for `$XDG_RUNTIME_DIR` itself it would lock
                // the user out of their own runtime dir. Pre-existing dirs
                // keep whatever mode they already have.
                let parent_is_new = !parent.exists();
                std::fs::create_dir_all(parent)?;
                if parent_is_new {
                    set_dir_permissions_0700(parent)?;
                }
            }
        }

        // Stale socket from a crashed previous instance — remove before bind.
        // (A live previous instance will keep its fd; the file deletion is the
        // same tradeoff BridgeServer.bindListener makes.)
        if let Ok(metadata) = std::fs::symlink_metadata(&path) {
            use std::os::unix::fs::FileTypeExt;
            if metadata.file_type().is_socket() || metadata.file_type().is_file() {
                let _ = std::fs::remove_file(&path);
            }
        }

        let listener = UnixListener::bind(&path).map_err(|error| TransportError::ListenerFailed(error.to_string()))?;
        let _ = set_cloexec(listener.as_raw_fd());

        Ok(Self { listener, socket_path: path })
    }

    pub fn bind_default() -> Result<Self, TransportError> {
        Self::bind(BridgeSocketLocation::current().path())
    }

    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Accept loop callback style: blocks for one connection.
    pub fn accept(&self) -> std::io::Result<(UnixStream, ClientInfo)> {
        let (stream, _addr) = self.listener.accept()?;
        let peer_pid = peer_pid_of(stream.as_raw_fd());
        Ok((stream, ClientInfo { peer_pid }))
    }

    pub fn into_listener(self) -> UnixListener {
        self.listener
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ClientInfo {
    pub peer_pid: Option<u32>,
}

fn peer_pid_of(_fd: i32) -> Option<u32> {
    // SO_PEERCRED would give the pid; not needed by the dump daemon. Kept as a
    // seam for the future fallback daemon's client labeling.
    None
}

fn set_dir_permissions_0700(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(path, permissions)
}

fn set_cloexec(fd: i32) -> std::io::Result<()> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD, 0) };
    if flags < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let result = unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) };
    if result < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Writes bytes to a raw descriptor, ignoring closed-destination errors
/// (`SafeFileDescriptorWriter` semantics for hook stderr logging).
pub fn write_fd_ignoring_errors(fd: i32, data: &[u8]) {
    let mut remaining = data;
    while !remaining.is_empty() {
        let written =
            unsafe { libc::write(fd, remaining.as_ptr().cast(), remaining.len()) };
        if written <= 0 {
            return;
        }
        remaining = &remaining[written as usize..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{AgentTool, SessionOrigin, SessionPhase, SessionStarted, Timestamp};

    /// A healthy peer receives the whole payload; the write completes well
    /// inside the deadline. Guards the poll(2)+send loop's happy path.
    #[test]
    fn bounded_write_completes_against_healthy_peer() {
        let mut fds = [0 as libc::c_int; 2];
        assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr()) }, 0);
        let (a, b) = (fds[0], fds[1]);
        let payload: Vec<u8> = (0..64 * 1024).map(|i| (i % 251) as u8).collect();
        let outcome = write_all_fd_bounded(a, &payload, Duration::from_secs(5));
        assert!(matches!(outcome, BoundedWrite::Written));
        let mut received = vec![0u8; payload.len()];
        use std::io::Read as _;
        use std::os::unix::io::FromRawFd as _;
        let mut peer = unsafe { std::mem::ManuallyDrop::new(std::fs::File::from_raw_fd(b)) };
        peer.read_exact(&mut received).expect("peer reads payload");
        assert_eq!(received, payload);
        unsafe {
            libc::close(a);
            libc::close(b);
        }
    }

    /// A peer that never reads and a full receive buffer must produce
    /// TimedOut within the deadline instead of blocking forever — this is
    /// the anti-wedge guarantee behind CLIENT_WRITE_TIMEOUT (Sprint 4:
    /// one dead client must not freeze dispatch for everyone else).
    #[test]
    fn bounded_write_times_out_when_peer_never_reads() {
        let mut fds = [0 as libc::c_int; 2];
        assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr()) }, 0);
        let (a, b) = (fds[0], fds[1]);
        // Tiny receive buffer so the pair fills quickly.
        unsafe {
            let buf: libc::c_int = 4096;
            libc::setsockopt(b, libc::SOL_SOCKET, libc::SO_RCVBUF,
                             &buf as *const libc::c_int as *const libc::c_void,
                             std::mem::size_of::<libc::c_int>() as libc::socklen_t);
            let flags = libc::fcntl(a, libc::F_GETFL, 0);
            libc::fcntl(a, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
        // Saturate the pipe first so the bounded write below has nowhere to go.
        let chunk = vec![0xABu8; 4096];
        for _ in 0..64 {
            let n = unsafe { libc::send(a, chunk.as_ptr().cast(), chunk.len(), libc::MSG_NOSIGNAL) };
            if n < 0 {
                let err = std::io::Error::last_os_error();
                assert!(matches!(err.raw_os_error(), Some(libc::EAGAIN)), "unexpected errno {err}");
                break;
            }
        }
        let started = std::time::Instant::now();
        let outcome = write_all_fd_bounded(a, &vec![0xCDu8; 1024 * 1024], Duration::from_millis(500));
        let elapsed = started.elapsed();
        assert!(matches!(outcome, BoundedWrite::TimedOut), "expected TimedOut, got {outcome:?}");
        assert!(elapsed >= Duration::from_millis(400), "returned too early: {elapsed:?}");
        assert!(elapsed < Duration::from_secs(5), "deadline not respected: {elapsed:?}");
        unsafe {
            libc::close(a);
            libc::close(b);
        }
    }

    #[test]
    fn envelope_round_trips_through_line_codec() {
        // Port of BridgeCodecLineScanTests.bridgeEnvelopeRoundTripsThroughLineCodec
        let envelope = BridgeEnvelope::Event(Box::new(AgentEvent::SessionStarted(SessionStarted {
            session_id: "session-1".into(),
            title: "Codex · repo".into(),
            tool: AgentTool::Codex,
            origin: Some(SessionOrigin::Live),
            initial_phase: SessionPhase::Running,
            summary: "Started".into(),
            timestamp: Timestamp::from_millis(7_000),
            jump_target: None,
            codex_metadata: None,
            claude_metadata: None,
            open_code_metadata: None,
            is_remote: false,
        })));

        let mut buffer = BridgeCodec::encode_line(&envelope).unwrap();
        buffer.extend_from_slice(&BridgeCodec::encode_line(&BridgeEnvelope::Hello(
            BridgeHello::default(),
        ))
        .unwrap());
        let mut cursor = 0usize;
        let decoded = BridgeCodec::decode_lines(&mut buffer, &mut cursor).unwrap();
        assert_eq!(decoded, vec![envelope, BridgeEnvelope::Hello(BridgeHello::default())]);
        assert!(buffer.is_empty());
    }

    #[test]
    fn partial_lines_stay_buffered_and_resume_linearly() {
        let envelope = BridgeEnvelope::Response(BridgeResponse::Acknowledged);
        let full = BridgeCodec::encode_line(&envelope).unwrap();
        let mut buffer: Vec<u8> = Vec::new();
        let mut cursor = 0usize;

        buffer.extend_from_slice(&full[..3]);
        assert!(BridgeCodec::decode_lines(&mut buffer, &mut cursor).unwrap().is_empty());

        buffer.extend_from_slice(&full[3..]);
        let decoded = BridgeCodec::decode_lines(&mut buffer, &mut cursor).unwrap();
        assert_eq!(decoded, vec![envelope]);

        // Blank lines are skipped like the reference codec.
        buffer.extend_from_slice(b"\n\n");
        assert!(BridgeCodec::decode_lines(&mut buffer, &mut cursor).unwrap().is_empty());
        assert!(buffer.is_empty());
    }

    #[test]
    fn malformed_envelope_raises_and_does_not_panic() {
        let mut buffer = b"{not json}\n".to_vec();
        let mut cursor = 0usize;
        assert!(matches!(
            BridgeCodec::decode_lines(&mut buffer, &mut cursor),
            Err(TransportError::MalformedEnvelope)
        ));
    }

    #[test]
    fn opencode_plugin_command_shape_parses() {
        // Exactly what Resources/open-island-opencode.js writes.
        let raw = br#"{"type":"command","command":{"type":"processOpenCodeHook","openCodeHook":{"hook_event_name":"SessionStart","session_id":"opencode-1","cwd":"/tmp/repo"}}}"#;
        let envelope: BridgeEnvelope = serde_json::from_slice(raw).unwrap();
        match envelope {
            BridgeEnvelope::Command(command) => {
                let BridgeCommand::ProcessOpenCodeHook(payload) = *command else {
                    panic!("unexpected command envelope");
                };
                assert_eq!(payload.session_id, "opencode-1");
            }
            other => panic!("unexpected envelope: {other:?}"),
        }
    }

    #[test]
    fn socket_env_override_type_precedence() {
        // Documented escape hatch; assert the from_path seam (env precedence
        // is exercised end-to-end in the smoke test via OPEN_ISLAND_SOCKET_PATH).
        let location = BridgeSocketLocation::from_path("/tmp/custom.sock");
        assert_eq!(location.path().to_str(), Some("/tmp/custom.sock"));
    }

    fn directory_mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode()
    }

    /// Regression: binding into a PRE-EXISTING directory must not chmod it.
    /// The /tmp fallback path used to fail with EPERM because bind() set
    /// 0700 on root-owned /tmp; it must now succeed and leave /tmp alone.
    #[test]
    fn bind_into_preexisting_directory_keeps_its_mode() {
        let dir = std::env::temp_dir().join(format!(
            "oi-bind-existing-{}-{}",
            std::process::id(),
            Timestamp::now().as_millis()
        ));
        std::fs::create_dir(&dir).unwrap();
        // A mode WE do not own the decision to change: 0755. If bind() chmods
        // it (the old behavior), this assertion catches the regression.
        std::fs::set_permissions(&dir, {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&dir).unwrap().permissions();
            p.set_mode(0o755);
            p
        })
        .unwrap();
        let mode_before = directory_mode(&dir);

        let socket = dir.join("bridge.sock");
        let listener = BridgeListener::bind(&socket).expect("bind into existing dir must succeed");
        assert!(socket.exists());
        assert_eq!(directory_mode(&dir), mode_before, "existing dir mode must be untouched");
        drop(listener);
        let _ = std::fs::remove_file(&socket);
        let _ = std::fs::remove_dir(&dir);
    }

    /// The actual /tmp fallback shape: parent is the system /tmp itself
    /// (root-owned, sticky). bind() must succeed there and must not attempt
    /// (or need) a chmod on it.
    #[test]
    fn bind_into_system_tmp_fallback_succeeds() {
        let tmp = std::env::temp_dir();
        let mode_before = directory_mode(&tmp);
        let socket = tmp.join(format!("oi-bind-tmp-{}-{}.sock", std::process::id(), Timestamp::now().as_millis()));

        let listener = BridgeListener::bind(&socket).expect("bind with /tmp parent must not fail");
        assert!(socket.exists());
        assert_eq!(directory_mode(&tmp), mode_before, "/tmp mode must be untouched");
        drop(listener);
        let _ = std::fs::remove_file(&socket);
    }

    /// Directories this call CREATES are still tightened to 0700 (R4:
    /// per-user private bridge dir).
    #[test]
    fn bind_creates_missing_directory_with_0700() {
        let base = std::env::temp_dir().join(format!(
            "oi-bind-fresh-{}-{}",
            std::process::id(),
            Timestamp::now().as_millis()
        ));
        let dir = base.join("open-island");
        let socket = dir.join("bridge.sock");

        let listener = BridgeListener::bind(&socket).expect("bind must create the parent dir");
        assert!(socket.exists());
        assert_eq!(directory_mode(&dir) & 0o777, 0o700, "created bridge dir must be 0700");
        drop(listener);
        let _ = std::fs::remove_file(&socket);
        let _ = std::fs::remove_dir_all(&base);
    }
}
