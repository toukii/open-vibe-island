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

//! State store → webview snapshot (build-plan S2 "tauri state store").
//!
//! Derives the collapsed-pill view model from [`oi_core::SessionState`] and
//! pushes it to the webview as one Tauri event (`session-snapshot`). The
//! webview stays dumb: it renders whatever this snapshot says and recomputes
//! nothing but relative time.
//!
//! Semantics ported from the macOS reference (`AppModel.swift`, read-only):
//! - `bars_mode`: waiting beats running, running beats idle; completed
//!   sessions absorb into idle so the glyph never rests on a "done" pose
//!   (`islandClosedMode`).
//! - grid cell state: attention → waiting (pulse), running → brand color,
//!   otherwise idle at 22% (`agentsGridCell`).
//! - grid order: order of first observation, not `updatedAt` — a session
//!   flipping phase keeps its slot (`_agentsGridObservedSequence`), capped at
//!   7 cells + one overflow tile.
//! - center label: spotlight = first attention session, else first running,
//!   else first surfaced; text = jump-target workspace name, else title
//!   (`islandClosedSpotlight` / `islandClosedLabel`).

use oi_core::events::{AgentEvent, AgentSession, AgentTool, JumpTarget, SessionPhase, Timestamp};
use oi_core::session::SessionState;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// session id → latest jump target of the visible session. Managed Tauri
/// state: the snapshot push (bridge_daemon) keeps it fresh on every reducer
/// change, the `jump_to_session` command reads it on a row click. A separate
/// plain map — the jump path must not touch the reducer or the grid tickets.
#[derive(Clone, Default)]
pub struct SessionDirectory {
    targets: Arc<Mutex<HashMap<String, JumpTarget>>>,
}

impl SessionDirectory {
    pub fn replace(&self, targets: HashMap<String, JumpTarget>) {
        let mut guard = self.targets.lock().expect("session directory mutex poisoned");
        *guard = targets;
    }

    pub fn get(&self, session_id: &str) -> Option<JumpTarget> {
        self.targets
            .lock()
            .expect("session directory mutex poisoned")
            .get(session_id)
            .cloned()
    }
}

/// Stable grid slot per session id (port of the observation-ticket map).
#[derive(Default)]
pub struct GridTickets {
    next: u64,
    tickets: HashMap<String, u64>,
}

impl GridTickets {
    fn contains(&self, id: &str) -> bool {
        self.tickets.contains_key(id)
    }

    fn assign(&mut self, id: &str) -> u64 {
        if let Some(ticket) = self.tickets.get(id) {
            return *ticket;
        }
        let ticket = self.next;
        self.next += 1;
        self.tickets.insert(id.to_string(), ticket);
        ticket
    }

    /// Read-only after the stamp pass; unknown ids sort last.
    fn ticket_of(&self, id: &str) -> u64 {
        self.tickets.get(id).copied().unwrap_or(u64::MAX)
    }

    /// Assigns tickets to first-sight sessions BEFORE any sorting, ordered by
    /// historical `firstSeenAt` (port of `stampAgentsGridObservationTickets`:
    /// slot order is order of first observation, not recency).
    fn stamp(&mut self, surfaced: &[AgentSession]) {
        let mut newcomers: Vec<&AgentSession> =
            surfaced.iter().filter(|s| !self.contains(&s.id)).collect();
        newcomers.sort_by_key(|s| (s.first_seen_at, s.id.clone()));
        for session in newcomers {
            self.assign(&session.id);
        }
    }

    /// Drops tickets of sessions that no longer exist, keeping bounded
    /// history so re-appearing sessions reuse their slot (simplified port of
    /// `pruneAgentsGridObservationTicketsIfNeeded`).
    fn prune(&mut self, live_ids: &std::collections::HashSet<String>) {
        if self.tickets.len() <= 512 {
            return;
        }
        self.tickets.retain(|id, _| live_ids.contains(id));
    }
}

/// Max sessions rendered as tiles before collapsing into one overflow cell
/// (`AppModel.islandClosedRightSlotContent`).
pub const GRID_TILE_CAP: usize = 7;

/// Approval-card payload for one waiting session — the fields the Deny /
/// Allow Once action area renders (IslandPanelView.swift approval body,
/// ~1748: command preview, affected path, `secondaryActionTitle` Deny and
/// `primaryActionTitle` Allow Once buttons). Present exactly while the
/// reducer holds `permission_request` (incidental running updates preserve
/// it; resolve/complete/question clears it).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalView {
    pub title: String,
    pub summary: String,
    pub affected_path: String,
    pub tool_name: Option<String>,
    pub primary_action_title: String,
    pub secondary_action_title: String,
}

/// One transient completion notification. Unlike the session rows, this is
/// event-scoped: age refreshes carry an empty list, so a completed session does
/// not reopen the card every 30 seconds.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionNotice {
    pub session_id: String,
    pub title: String,
    pub agent: String,
    pub brand_color: String,
    /// Markdown body. Empty selects the completion card's default done label.
    pub summary: String,
    pub completed_at_ms: i64,
}

fn completion_summary(session: &AgentSession) -> String {
    let last_assistant = session
        .codex_metadata
        .as_ref()
        .and_then(|metadata| metadata.last_assistant_message.as_ref())
        .or_else(|| {
            session
                .claude_metadata
                .as_ref()
                .and_then(|metadata| metadata.last_assistant_message.as_ref())
        })
        .or_else(|| {
            session
                .open_code_metadata
                .as_ref()
                .and_then(|metadata| metadata.last_assistant_message.as_ref())
        });
    let summary = last_assistant.unwrap_or(&session.summary).trim();
    if summary == SessionPhase::Completed.display_name() {
        String::new()
    } else {
        summary.to_string()
    }
}

/// Ports AppModel's completion-notification gates: interrupt and an already
/// completed session never notify. Multiple sessions retain broadcast order so
/// the webview can present them as a FIFO rather than replacing each other.
pub fn completion_notices(
    state: &SessionState,
    events: &[AgentEvent],
    completed_before: &std::collections::HashSet<String>,
) -> Vec<CompletionNotice> {
    let mut notified = std::collections::HashSet::new();
    events
        .iter()
        .filter_map(|event| {
            let AgentEvent::SessionCompleted(payload) = event else {
                return None;
            };
            if payload.is_interrupt == Some(true)
                || completed_before.contains(&payload.session_id)
                || !notified.insert(payload.session_id.clone())
            {
                return None;
            }
            let session = state.session(&payload.session_id)?;
            Some(CompletionNotice {
                session_id: session.id.clone(),
                title: session.title.clone(),
                agent: session.tool.display_name().to_string(),
                brand_color: session.tool.brand_color_hex().to_string(),
                summary: completion_summary(session),
                completed_at_ms: payload.timestamp.as_millis(),
            })
        })
        .collect()
}

/// One session row of the snapshot.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub id: String,
    /// Wire name of `AgentTool` (e.g. `claudeCode`).
    pub tool: String,
    /// Human display name (`AgentTool.displayName`).
    pub agent: String,
    /// Per-tool brand color (`AgentTool.brandColorHex`).
    pub brand_color: String,
    /// Wire name of `SessionPhase` (e.g. `running` / `waitingForApproval`).
    pub phase: String,
    /// True while the session needs the user (approval / answer).
    pub attention: bool,
    pub title: String,
    /// Latest activity summary (the "agent action" line).
    pub summary: String,
    /// Milliseconds since 1970; the webview derives relative age from this.
    pub updated_at_ms: i64,
    pub first_seen_at_ms: i64,
    /// Age of the last update in whole seconds, snapped at push time.
    pub age_seconds: i64,
    /// Approval card payload when the session waits for a permission
    /// decision (S4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<ApprovalView>,
}

/// The aggregate pill view model. Field names are camelCase so the static
/// webview reads it without a mapping layer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PillSnapshot {
    /// Grid tiles, ordered by observation ticket (see module docs). Capped
    /// per `islandClosedRightSlotContent`: ≤9 sessions all render, more
    /// collapse to [`GRID_TILE_CAP`] tiles + one overflow cell (`overflow`).
    pub sessions: Vec<SessionView>,
    /// Sessions hidden behind the overflow cell (0 when none).
    pub overflow: usize,
    /// The full surfaced session set for the expanded list (S3), uncapped —
    /// the pill grid caps at 7+overflow, the list shows everything and
    /// scrolls past 560 px (`IslandPanelView.maxSessionListHeight`).
    pub list_sessions: Vec<SessionView>,
    /// `idle | running | waiting` — the UnifiedBars aggregate state.
    pub bars_mode: &'static str,
    /// Spotlight center label (workspace/title), `None` when nothing lives.
    pub label: Option<String>,
    pub running_count: usize,
    pub waiting_count: usize,
    pub completed_count: usize,
    /// New non-interrupt completions from this command step only (S5).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub completion_notices: Vec<CompletionNotice>,
    /// Server clock at push time (ms since 1970) for age interpolation.
    pub server_now_ms: i64,
}

/// Wire names without hand-maintained string tables: reuse the serde impls.
fn phase_wire_name(phase: SessionPhase) -> String {
    serde_json::to_value(phase)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| "running".to_string())
}

fn tool_wire_name(tool: AgentTool) -> String {
    serde_json::to_value(tool)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| "claudeCode".to_string())
}

fn session_view(session: &AgentSession, now: Timestamp) -> SessionView {
    SessionView {
        id: session.id.clone(),
        tool: tool_wire_name(session.tool),
        agent: session.tool.display_name().to_string(),
        brand_color: session.tool.brand_color_hex().to_string(),
        phase: phase_wire_name(session.phase),
        attention: session.phase.requires_attention(),
        title: session.title.clone(),
        summary: session.summary.clone(),
        updated_at_ms: session.updated_at.as_millis(),
        first_seen_at_ms: session.first_seen_at.as_millis(),
        age_seconds: ((now.as_millis() - session.updated_at.as_millis()) / 1_000).max(0),
        approval: session.permission_request.as_ref().map(|request| ApprovalView {
            title: request.title.clone(),
            summary: request.summary.clone(),
            affected_path: request.affected_path.clone(),
            tool_name: request.tool_name.clone(),
            primary_action_title: request.primary_action_title.clone(),
            secondary_action_title: request.secondary_action_title.clone(),
        }),
    }
}

/// Spotlight text for the center label (`islandClosedLabel` sessionName
/// semantics: workspace name first, then title).
fn spotlight_label(sessions: &[AgentSession]) -> Option<String> {
    let spotlight = sessions
        .iter()
        .find(|s| s.phase.requires_attention())
        .or_else(|| sessions.iter().find(|s| s.phase == SessionPhase::Running))
        .or_else(|| sessions.first())?;

    if let Some(workspace) = spotlight
        .jump_target
        .as_ref()
        .map(|t| t.workspace_name.trim())
        .filter(|w| !w.is_empty())
    {
        return Some(workspace.to_string());
    }
    let title = spotlight.title.trim();
    if title.is_empty() {
        Some(spotlight.tool.display_name().to_string())
    } else {
        Some(title.to_string())
    }
}

/// Derives the aggregate bars mode (`islandClosedMode`): waiting > running >
/// idle; completed never stops the glyph on a done pose.
pub fn bars_mode(sessions: &[AgentSession]) -> &'static str {
    if sessions.iter().any(|s| s.phase.requires_attention()) {
        "waiting"
    } else if sessions.iter().any(|s| s.phase == SessionPhase::Running) {
        "running"
    } else {
        "idle"
    }
}

/// Builds the snapshot from the current reducer state. `surfaced` filters via
/// `AgentSession.is_visible_in_island` (hook-managed sessions drop out at
/// SessionEnd, matching the reference bucket behavior for this slice).
pub fn build_snapshot(
    state: &SessionState,
    tickets: &mut GridTickets,
    now: Timestamp,
) -> PillSnapshot {
    let surfaced: Vec<AgentSession> = state
        .sessions()
        .into_iter()
        .filter(|s| s.is_visible_in_island())
        .collect();

    // Stamp tickets for newcomers first (first-observation order), then sort
    // by ticket — sorting must never assign tickets as a side effect.
    tickets.stamp(&surfaced);
    let mut ordered: Vec<&AgentSession> = surfaced.iter().collect();
    ordered.sort_by_key(|s| (tickets.ticket_of(&s.id), s.id.clone()));
    let live_ids: std::collections::HashSet<String> =
        surfaced.iter().map(|s| s.id.clone()).collect();
    tickets.prune(&live_ids);

    // Expanded list (S3): the full surfaced set, uncapped.
    let list_sessions: Vec<SessionView> = ordered
        .iter()
        .map(|session| session_view(session, now))
        .collect();

    // Tile cap (AppModel.islandClosedRightSlotContent): ≤9 all, else 7 + N.
    let (tile_sessions, overflow) = if ordered.len() > 9 {
        let overflow = ordered.len() - GRID_TILE_CAP;
        (ordered[..GRID_TILE_CAP].to_vec(), overflow)
    } else {
        (ordered, 0)
    };
    let sessions: Vec<SessionView> = tile_sessions
        .iter()
        .map(|session| session_view(session, now))
        .collect();

    let running_count = surfaced
        .iter()
        .filter(|s| s.phase == SessionPhase::Running)
        .count();
    let waiting_count = surfaced.iter().filter(|s| s.phase.requires_attention()).count();
    let completed_count = surfaced
        .iter()
        .filter(|s| s.phase == SessionPhase::Completed)
        .count();

    PillSnapshot {
        label: spotlight_label(&surfaced),
        bars_mode: bars_mode(&surfaced),
        running_count,
        waiting_count,
        completed_count,
        sessions,
        list_sessions,
        overflow,
        completion_notices: Vec::new(),
        server_now_ms: now.as_millis(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oi_core::events::{
        AgentEvent, SessionActivityUpdated, SessionCompleted, SessionOrigin, SessionStarted,
    };

    fn started_event(id: &str, tool: AgentTool, at: i64) -> AgentEvent {
        AgentEvent::SessionStarted(SessionStarted {
            session_id: id.into(),
            title: format!("{} · repo", tool.display_name()),
            tool,
            origin: Some(SessionOrigin::Live),
            initial_phase: SessionPhase::Completed,
            summary: "Started".into(),
            timestamp: Timestamp::from_millis(at),
            jump_target: None,
            codex_metadata: None,
            claude_metadata: None,
            open_code_metadata: None,
            is_remote: false,
        })
    }

    fn activity(id: &str, phase: SessionPhase, at: i64) -> AgentEvent {
        AgentEvent::ActivityUpdated(SessionActivityUpdated {
            session_id: id.into(),
            summary: "Working".into(),
            phase,
            timestamp: Timestamp::from_millis(at),
        })
    }

    fn completed(id: &str, at: i64, session_end: bool) -> AgentEvent {
        AgentEvent::SessionCompleted(SessionCompleted {
            session_id: id.into(),
            summary: "Done".into(),
            timestamp: Timestamp::from_millis(at),
            is_interrupt: None,
            is_session_end: Some(session_end),
        })
    }

    #[test]
    fn bars_mode_waiting_beats_running_beats_idle() {
        let mut state = SessionState::new();
        state.apply(&started_event("a", AgentTool::ClaudeCode, 1_000));
        let mut tickets = GridTickets::default();
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(2_000));
        assert_eq!(snapshot.bars_mode, "idle", "claude SessionStart alone is completed→idle");

        state.apply(&activity("a", SessionPhase::Running, 1_100));
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(2_000));
        assert_eq!(snapshot.bars_mode, "running");

        state.apply(&started_event("b", AgentTool::Codex, 1_200));
        state.apply(&activity("b", SessionPhase::WaitingForApproval, 1_300));
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(2_000));
        assert_eq!(snapshot.bars_mode, "waiting", "attention beats running");
        assert_eq!(snapshot.waiting_count, 1);
        assert_eq!(snapshot.running_count, 1);
    }

    #[test]
    fn session_end_removes_the_grid_cell_and_label() {
        let mut state = SessionState::new();
        state.apply(&started_event("a", AgentTool::ClaudeCode, 1_000));
        state.apply(&activity("a", SessionPhase::Running, 1_100));
        let mut tickets = GridTickets::default();
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(2_000));
        assert_eq!(snapshot.sessions.len(), 1);
        assert!(snapshot.label.is_some());

        state.apply(&completed("a", 1_500, true));
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(2_000));
        assert!(
            snapshot.sessions.is_empty(),
            "SessionEnd must drop the hook-managed session from the pill"
        );
        assert!(snapshot.label.is_none());
        assert_eq!(snapshot.bars_mode, "idle");
    }

    #[test]
    fn turn_completion_stays_visible_as_idle_cell() {
        let mut state = SessionState::new();
        state.apply(&started_event("a", AgentTool::Codex, 1_000));
        state.apply(&activity("a", SessionPhase::Running, 1_100));
        state.apply(&completed("a", 1_500, false));
        let mut tickets = GridTickets::default();
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(2_000));
        assert_eq!(snapshot.sessions.len(), 1);
        assert_eq!(snapshot.sessions[0].phase, "completed");
        assert_eq!(snapshot.completed_count, 1);
        assert_eq!(snapshot.bars_mode, "idle");
        assert_eq!(snapshot.sessions[0].age_seconds, 0);
    }

    #[test]
    fn grid_slots_follow_first_observation_not_recency() {
        let mut state = SessionState::new();
        state.apply(&started_event("first", AgentTool::ClaudeCode, 1_000));
        state.apply(&started_event("second", AgentTool::Codex, 2_000));
        let mut tickets = GridTickets::default();

        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(3_000));
        let ids: Vec<&str> = snapshot.sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["first", "second"]);

        // The OLDER session gets new activity: updatedAt flips the sort in
        // SessionState.sessions, but the grid keeps its observation order.
        state.apply(&activity("first", SessionPhase::Running, 4_000));
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(5_000));
        let ids: Vec<&str> = snapshot.sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["first", "second"], "slots are stable across phase churn");

        // Dropped sessions prune eventually; tickets stay bounded.
        state.apply(&completed("first", 5_000, true));
        state.apply(&completed("second", 5_000, true));
        for i in 0..600 {
            let id = format!("churn-{i}");
            state.apply(&started_event(&id, AgentTool::Codex, 6_000 + i));
            state.apply(&completed(&id, 6_000 + i, true));
        }
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(9_999));
        assert!(snapshot.sessions.is_empty());
        assert!(tickets.tickets.len() <= 512, "prune must keep the ticket map bounded");
    }

    #[test]
    fn sessions_over_nine_collapse_to_seven_tiles_plus_overflow() {
        let mut state = SessionState::new();
        for i in 0..12 {
            let id = format!("s{i}");
            state.apply(&started_event(&id, AgentTool::Codex, 1_000 + i));
        }
        let mut tickets = GridTickets::default();
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(5_000));
        assert_eq!(snapshot.sessions.len(), 7, "tiles capped at 7");
        assert_eq!(snapshot.overflow, 5, "rest hidden behind +N");
        // First-seen order preserved within the cap.
        assert_eq!(snapshot.sessions[0].id, "s0");
        assert_eq!(snapshot.sessions[6].id, "s6");

        // Dropping sessions back to 9 renders all tiles again (no overflow).
        for i in 0..3 {
            let id = format!("s{i}");
            state.apply(&completed(&id, 5_000 + i, true));
        }
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(5_100));
        assert_eq!(snapshot.sessions.len(), 9);
        assert_eq!(snapshot.overflow, 0);
        assert_eq!(snapshot.bars_mode, "idle");
    }

    #[test]
    fn list_sessions_is_uncapped_while_grid_stays_capped() {
        let mut state = SessionState::new();
        for i in 0..20 {
            let id = format!("s{i}");
            state.apply(&started_event(&id, AgentTool::Codex, 1_000 + i));
            state.apply(&activity(&id, SessionPhase::Running, 1_100 + i));
        }
        let mut tickets = GridTickets::default();
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(5_000));

        // Expanded list (S3): every surfaced session, first-seen order.
        assert_eq!(snapshot.list_sessions.len(), 20);
        assert_eq!(snapshot.list_sessions[0].id, "s0");
        assert_eq!(snapshot.list_sessions[19].id, "s19");
        // Collapsed grid: unchanged 7 + overflow cap.
        assert_eq!(snapshot.sessions.len(), 7);
        assert_eq!(snapshot.overflow, 13);
        assert_eq!(snapshot.running_count, 20);
    }

    #[test]
    fn spotlight_prefers_attention_then_running_then_first() {
        let mut state = SessionState::new();
        state.apply(&started_event("done", AgentTool::Codex, 1_000));
        state.apply(&started_event("busy", AgentTool::ClaudeCode, 2_000));
        state.apply(&activity("busy", SessionPhase::Running, 2_100));
        state.apply(&started_event("stuck", AgentTool::Codex, 3_000));
        state.apply(&activity("stuck", SessionPhase::WaitingForAnswer, 3_100));
        let mut tickets = GridTickets::default();

        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(4_000));
        assert_eq!(snapshot.label.as_deref(), Some("Codex · repo"), "attention session spotlit first");

        state.apply(&activity("stuck", SessionPhase::Running, 3_200));
        state.apply(&completed("stuck", 3_300, false));
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(4_500));
        assert_eq!(snapshot.label.as_deref(), Some("Claude Code · repo"), "running spotlit next");

        assert_eq!(snapshot.sessions.len(), 3);
        assert!(snapshot.sessions.iter().all(|s| s.brand_color.starts_with('#')));
        // Grid order is ticket order (done → busy → stuck), not recency.
        assert_eq!(snapshot.sessions[1].tool, "claudeCode");
        assert_eq!(snapshot.sessions[1].brand_color, "#d97742");
    }

    /// The static webview (linux/ui/pill.js + island.js) reads the snapshot
    /// straight off the wire, no mapping layer (ADR-5): every key the JS
    /// touches must serialize camelCase. Guards the serde rename against
    /// regressions like the one found by the S3 real-machine check (a
    /// missing `rename_all` shipped snake_case and silently blanked
    /// barsMode / listSessions / ages).
    #[test]
    fn snapshot_wire_keys_are_camelcase_for_the_webview() {
        let mut state = SessionState::new();
        state.apply(&started_event("a", AgentTool::ClaudeCode, 1_000));
        state.apply(&activity("a", SessionPhase::Running, 1_100));
        let mut tickets = GridTickets::default();
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(2_000));

        let json = serde_json::to_value(&snapshot).unwrap();
        for key in [
            "barsMode",
            "listSessions",
            "runningCount",
            "waitingCount",
            "completedCount",
            "serverNowMs",
        ] {
            assert!(json.get(key).is_some(), "PillSnapshot must serialize `{key}`");
        }

        let row = &json["listSessions"][0];
        for key in ["brandColor", "updatedAtMs", "firstSeenAtMs", "ageSeconds"] {
            assert!(row.get(key).is_some(), "SessionView must serialize `{key}`");
        }
    }

    /// S4 approval card wire contract: while the reducer holds
    /// `permission_request` the row carries the camelCase approval payload
    /// the Deny / Allow Once buttons read; resolving drops it.
    #[test]
    fn approval_card_payload_rides_the_snapshot_until_resolved() {
        let mut state = SessionState::new();
        state.apply(&started_event("a", AgentTool::ClaudeCode, 1_000));
        let mut request = oi_core::events::PermissionRequest::new(
            "Allow Bash command",
            "Claude Code wants to run ls -la",
            "ls -la",
        );
        request.tool_name = Some("Bash".into());
        state.apply(&AgentEvent::PermissionRequested(
            oi_core::events::PermissionRequested {
                session_id: "a".into(),
                request,
                timestamp: Timestamp::from_millis(1_500),
            },
        ));
        // Incidental running updates must NOT clear the card (reducer port).
        state.apply(&activity("a", SessionPhase::Running, 1_600));

        let mut tickets = GridTickets::default();
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(2_000));
        let row = &snapshot.list_sessions[0];
        assert_eq!(row.phase, "waitingForApproval");
        let approval = row.approval.as_ref().expect("approval card rides the snapshot");
        assert_eq!(approval.title, "Allow Bash command");
        assert_eq!(approval.affected_path, "ls -la");
        assert_eq!(approval.tool_name.as_deref(), Some("Bash"));
        assert_eq!(approval.primary_action_title, "Allow");
        assert_eq!(approval.secondary_action_title, "Deny");

        // Wire keys camelCase for the static webview (ADR-5).
        let json = serde_json::to_value(row).unwrap();
        let approval = &json["approval"];
        for key in [
            "title",
            "summary",
            "affectedPath",
            "primaryActionTitle",
            "secondaryActionTitle",
        ] {
            assert!(approval.get(key).is_some(), "ApprovalView must serialize `{key}`");
        }

        state.resolve_permission(
            "a",
            &oi_core::events::PermissionResolution::allow_once(),
            Timestamp::from_millis(2_500),
        );
        let snapshot = build_snapshot(&state, &mut tickets, Timestamp::from_millis(3_000));
        assert!(snapshot.list_sessions[0].approval.is_none(), "resolved card drops");
    }

    #[test]
    fn completion_notice_prefers_markdown_assistant_message_and_suppresses_repeats() {
        let mut state = SessionState::new();
        state.apply(&started_event("a", AgentTool::ClaudeCode, 1_000));
        state.apply(&activity("a", SessionPhase::Running, 1_100));
        state.apply(&AgentEvent::ClaudeSessionMetadataUpdated(
            oi_core::events::ClaudeSessionMetadataUpdated {
                session_id: "a".into(),
                claude_metadata: oi_core::events::ClaudeSessionMetadata {
                    last_assistant_message: Some("# Shipped\n\n- Markdown body".into()),
                    ..Default::default()
                },
                timestamp: Timestamp::from_millis(1_400),
            },
        ));
        let event = completed("a", 1_500, false);
        state.apply(&event);

        let notices = completion_notices(&state, &[event.clone()], &Default::default());
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].session_id, "a");
        assert_eq!(notices[0].summary, "# Shipped\n\n- Markdown body");
        assert_eq!(notices[0].completed_at_ms, 1_500);

        let completed_before = std::collections::HashSet::from(["a".to_string()]);
        assert!(completion_notices(&state, &[event], &completed_before).is_empty());
    }

    #[test]
    fn completion_notice_skips_interrupt_and_uses_default_for_empty_summary() {
        let mut state = SessionState::new();
        state.apply(&started_event("a", AgentTool::ClaudeCode, 1_000));
        state.apply(&activity("a", SessionPhase::Running, 1_100));
        let event = AgentEvent::SessionCompleted(SessionCompleted {
            session_id: "a".into(),
            summary: "Completed".into(),
            timestamp: Timestamp::from_millis(1_500),
            is_interrupt: None,
            is_session_end: None,
        });
        state.apply(&event);
        let notices = completion_notices(&state, &[event], &Default::default());
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].summary, "");

        state.apply(&started_event("b", AgentTool::ClaudeCode, 2_000));
        state.apply(&activity("b", SessionPhase::Running, 2_100));
        let interrupt = AgentEvent::SessionCompleted(SessionCompleted {
            session_id: "b".into(),
            summary: "Interrupted".into(),
            timestamp: Timestamp::from_millis(2_500),
            is_interrupt: Some(true),
            is_session_end: None,
        });
        state.apply(&interrupt);
        assert!(completion_notices(&state, &[interrupt], &Default::default()).is_empty());
    }

    #[test]
    fn completion_notices_keep_multiple_sessions_in_event_order() {
        let mut state = SessionState::new();
        for id in ["first", "second"] {
            state.apply(&started_event(id, AgentTool::Codex, 1_000));
            state.apply(&activity(id, SessionPhase::Running, 1_100));
        }
        let events = vec![
            completed("first", 2_000, false),
            completed("second", 2_100, false),
        ];
        for event in &events {
            state.apply(event);
        }
        let notices = completion_notices(&state, &events, &Default::default());
        let ids: Vec<&str> = notices
            .iter()
            .map(|notice| notice.session_id.as_str())
            .collect();
        assert_eq!(ids, vec!["first", "second"]);
    }
}
