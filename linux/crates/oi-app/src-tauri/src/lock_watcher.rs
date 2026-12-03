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

//! Session-lock privacy guard for the island layer surface.
//!
//! systemd's `LockedHint` is the primary, lock-implementation-independent
//! signal. A `/proc/*/comm` scan covers lock screens that do not set the
//! hint. The two signals are ORed: the island returns only when the hint is
//! clear and no known lock process survives.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;
use tauri::{AppHandle, WebviewWindow};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const LOCK_PROCESSES: [&str; 6] = [
    "hyprlock", "swaylock", "gtklock", "waylock", "i3lock", "xlock",
];

/// Cheap cross-thread view of the last completed lock-watcher poll.
/// Snapshot pushes read this before emitting, so a hidden webview is never
/// needlessly redrawn with private session content.
#[derive(Clone, Default)]
pub struct SessionLockState {
    locked: Arc<AtomicBool>,
}

impl SessionLockState {
    pub fn is_locked(&self) -> bool {
        self.locked.load(Ordering::Relaxed)
    }

    fn set(&self, locked: bool) {
        self.locked.store(locked, Ordering::Relaxed);
    }
}

/// Shows the initially hidden window only when the session is unlocked, then
/// polls both lock signals forever. The first poll is synchronous to avoid a
/// launch-while-locked privacy race; subsequent GTK calls happen only on an
/// actual locked/unlocked transition.
pub fn start(app: AppHandle, window: WebviewWindow) -> tauri::Result<SessionLockState> {
    let state = SessionLockState::default();
    let session_id = current_session_id();
    if session_id.is_none() {
        eprintln!("[open-island] lock watcher: session id unavailable; using process fallback");
    }

    let initial_hint = session_id.as_deref().and_then(read_locked_hint);
    let initial_locked = initial_hint.unwrap_or(false) || lock_process_alive();
    state.set(initial_locked);

    if initial_locked {
        eprintln!("[open-island] session locked → hiding island");
    } else {
        window.show()?;
    }

    let watcher_state = state.clone();
    let watcher_window = window.clone();
    let watcher_app = app.clone();
    let spawn = std::thread::Builder::new()
        .name("oi-lock-watcher".into())
        .spawn(move || {
            let mut was_locked = initial_locked;
            // If loginctl transiently fails after reporting yes, fail closed
            // rather than restoring private content on an unknown hint.
            let mut hint_locked = initial_hint.unwrap_or(false);

            loop {
                std::thread::sleep(POLL_INTERVAL);
                if let Some(locked) = session_id.as_deref().and_then(read_locked_hint) {
                    hint_locked = locked;
                }
                let process_locked = lock_process_alive();
                let locked = hint_locked || process_locked;
                if locked == was_locked {
                    continue;
                }

                was_locked = locked;
                watcher_state.set(locked);
                if locked {
                    eprintln!("[open-island] session locked → hiding island");
                    let window = watcher_window.clone();
                    if let Err(error) = watcher_window.run_on_main_thread(move || {
                        if let Err(error) = window.hide() {
                            eprintln!("[open-island] lock hide failed: {error}");
                        }
                    }) {
                        eprintln!("[open-island] lock hide dispatch failed: {error}");
                    }
                } else {
                    eprintln!("[open-island] session unlocked → restoring island");
                    let window = watcher_window.clone();
                    let app = watcher_app.clone();
                    if let Err(error) = watcher_window.run_on_main_thread(move || {
                        if let Err(error) = window.show() {
                            eprintln!("[open-island] unlock show failed: {error}");
                            return;
                        }
                        // The hidden interval intentionally emitted nothing.
                        // Re-push only after the surface is visible again.
                        crate::bridge_daemon::refresh_snapshot(&app);
                    }) {
                        eprintln!("[open-island] unlock show dispatch failed: {error}");
                    }
                }
            }
        });

    if let Err(error) = spawn {
        eprintln!("[open-island] lock watcher thread spawn failed: {error}");
    }
    Ok(state)
}

fn current_session_id() -> Option<String> {
    if let Some(id) = std::env::var("XDG_SESSION_ID")
        .ok()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
    {
        return Some(id);
    }

    let output = std::process::Command::new("loginctl")
        .args(["list-sessions", "--no-legend"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let preferred_seat = std::env::var("XDG_SEAT").ok();
    parse_session_list(
        &String::from_utf8_lossy(&output.stdout),
        unsafe { libc::getuid() },
        preferred_seat.as_deref(),
    )
}

/// `list-sessions --no-legend` columns start as SESSION UID USER SEAT ….
/// Prefer the current user's graphical seat; a lingering `manager` session
/// must not win over the Wayland session merely by sorting first.
fn parse_session_list(output: &str, uid: u32, preferred_seat: Option<&str>) -> Option<String> {
    let mut first_for_user = None;
    let mut first_with_seat = None;
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let Some(id) = fields.next() else { continue };
        let Some(session_uid) = fields.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let _user = fields.next();
        let seat = fields.next().unwrap_or("-");
        if session_uid != uid {
            continue;
        }
        first_for_user.get_or_insert_with(|| id.to_string());
        if preferred_seat == Some(seat) {
            return Some(id.to_string());
        }
        if seat != "-" {
            first_with_seat.get_or_insert_with(|| id.to_string());
        }
    }
    first_with_seat.or(first_for_user)
}

fn read_locked_hint(session_id: &str) -> Option<bool> {
    let output = std::process::Command::new("loginctl")
        .args(["show-session", session_id, "-p", "LockedHint", "--value"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    match String::from_utf8_lossy(&output.stdout).trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

/// Exact `/proc/<pid>/comm` matching avoids both pgrep forks and substring
/// false positives (for example, an editor whose argv mentions hyprlock).
fn lock_process_alive() -> bool {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .bytes()
            .all(|b| b.is_ascii_digit())
        {
            continue;
        }
        let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) else {
            continue;
        };
        if is_lock_process_comm(comm.trim_end()) {
            return true;
        }
    }
    false
}

fn is_lock_process_comm(comm: &str) -> bool {
    LOCK_PROCESSES.contains(&comm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_process_names_match_comm_exactly() {
        for name in LOCK_PROCESSES {
            assert!(is_lock_process_comm(name));
        }
        assert!(!is_lock_process_comm("not-hyprlock"));
        assert!(!is_lock_process_comm("hyprlock-helper"));
        assert!(!is_lock_process_comm("oi-app"));
    }

    #[test]
    fn session_fallback_prefers_the_users_graphical_seat() {
        let list = concat!(
            "  1 1000 toukii -     1132 manager -    no -\n",
            "  2 1000 toukii seat0 1165 user    tty1 no -\n",
            "  9 1001 other  seat1 2000 user    tty2 no -\n",
        );
        assert_eq!(
            parse_session_list(list, 1000, Some("seat0")).as_deref(),
            Some("2")
        );
        assert_eq!(parse_session_list(list, 1000, None).as_deref(), Some("2"));
        assert_eq!(parse_session_list(list, 1001, None).as_deref(), Some("9"));
    }

    #[test]
    fn session_fallback_still_handles_a_single_manager_session() {
        let list = "  1 1000 toukii - 1132 manager - no -\n";
        assert_eq!(parse_session_list(list, 1000, None).as_deref(), Some("1"));
        assert_eq!(parse_session_list(list, 1002, None), None);
    }

    #[test]
    fn lock_state_is_a_shared_atomic_snapshot() {
        let state = SessionLockState::default();
        let observer = state.clone();
        assert!(!observer.is_locked());
        state.set(true);
        assert!(observer.is_locked());
        state.set(false);
        assert!(!observer.is_locked());
    }
}
