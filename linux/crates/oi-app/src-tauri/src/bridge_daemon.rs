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

//! Embedded bridge daemon (build-plan S2): the Tauri app owns the socket.
//!
//! Reuses the oi-core transport ([`oi_core::BridgeListener`], newline-JSON
//! envelopes) and translation layer ([`oi_core::BridgeCore`]) so hook CLIs
//! connect exactly as they would to the standalone debug daemon — same wire
//! format, same approval state machine, same fail-open contract.
//!
//! Threading model (S2 task book: "tokio 任务监听 bridge.sock"):
//! - The accept loop runs as a **tokio blocking task** via
//!   `tauri::async_runtime::spawn_blocking` (the bundled tokio runtime) —
//!   the loop is 100% blocking I/O, so a blocking task is the honest shape.
//! - Each accepted client gets a dedicated `std::thread` reader (hook clients
//!   are short-lived, observer clients stream for their process lifetime).
//! - Snapshot pushes happen on whichever thread observed the change: events
//!   are applied inside `BridgeCore` under its mutex, and `app.emit` is
//!   thread-safe from any thread.
//!
//! Every broadcast event updates the reducer's state (that IS `emit`), and
//! the state store re-derives the pill snapshot and pushes it to the webview
//! (`session-snapshot` event). A 30 s ticker re-pushes so relative age stays
//! fresh without new events (the reference drives the same refresh with a
//! 30 s `TimelineView`).

use crate::lock_watcher::SessionLockState;
use crate::snapshot::{
    build_snapshot, completion_notices, CompletionNotice, GridTickets, SessionDirectory,
};
use oi_core::bridge::{BridgeActions, BridgeCore, ClientId};
use oi_core::discovery::discover_startup_sessions;
use oi_core::events::{SessionPhase, Timestamp};
use oi_core::liveness::{live_session_ids, parent_pid, scan_processes};
use oi_core::transport::{
    BoundedWrite, BridgeCodec, BridgeCommand, BridgeEnvelope, BridgeHello, BridgeListener,
    write_all_fd_bounded,
};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Tauri event the webview subscribes to (`window.__TAURI__.event.listen`).
pub const SNAPSHOT_EVENT: &str = "session-snapshot";

/// Age-refresh cadence; mirrors the reference's 30 s TimelineView.
const AGE_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const LIVENESS_INTERVAL: Duration = Duration::from_secs(2);

type ClientStream = UnixStream;

/// Shared daemon state: the translation layer/reducer, the grid slot tickets,
/// and every connected client's stream (hook clients get responses addressed
/// to them, observers get event broadcasts).
pub struct BridgeHost {
    core: Mutex<BridgeCore>,
    tickets: Mutex<GridTickets>,
    clients: Mutex<HashMap<u64, Arc<Mutex<ClientStream>>>>,
    session_pids: Mutex<HashMap<String, i32>>,
    lock_state: SessionLockState,
}

impl BridgeHost {
    fn client_stream(&self, id: u64) -> Option<Arc<Mutex<ClientStream>>> {
        self.clients
            .lock()
            .expect("clients mutex poisoned")
            .get(&id)
            .cloned()
    }

    fn register_client(&self, id: u64, stream: Arc<Mutex<ClientStream>>) {
        self.clients
            .lock()
            .expect("clients mutex poisoned")
            .insert(id, stream);
    }

    fn remove_client(&self, id: u64) {
        self.clients
            .lock()
            .expect("clients mutex poisoned")
            .remove(&id);
    }

    /// True when the session currently holds an actionable permission
    /// request (the approval card is up). Guards the resolve command so a
    /// stale double-click resolves nothing.
    pub fn has_pending_approval(&self, session_id: &str) -> bool {
        self.core
            .lock()
            .expect("bridge core mutex poisoned")
            .state
            .session(session_id)
            .map(|session| session.permission_request.is_some())
            .unwrap_or(false)
    }
}

/// Starts the daemon + the 30 s age-refresh ticker. Never panics: a bind
/// failure (stale socket held by a live second instance, permission trouble)
/// degrades to "no live data" and logs; the pill still renders.
pub fn start(
    app: AppHandle,
    socket_path: std::path::PathBuf,
    lock_state: SessionLockState,
) {
    // Bind eagerly so startup races (two instances) surface immediately in
    // the log before the accept loop is handed to the background task.
    let listener = match BridgeListener::bind(&socket_path) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!(
                "[open-island] bridge daemon disabled (bind {} failed: {error})",
                socket_path.display()
            );
            return;
        }
    };
    eprintln!(
        "[open-island] bridge daemon listening on {}",
        listener.socket_path().display()
    );

    let host = Arc::new(BridgeHost {
        core: Mutex::new(BridgeCore::new()),
        tickets: Mutex::new(GridTickets::default()),
        clients: Mutex::new(HashMap::new()),
        session_pids: Mutex::new(HashMap::new()),
        lock_state,
    });
    let discovered = discover_startup_sessions();
    let discovered_count = discovered.len();
    let restored = host
        .core
        .lock()
        .expect("bridge core mutex poisoned")
        .state
        .restore_discovered(discovered);
    eprintln!("[open-island] discovery restored={restored} scanned={discovered_count}");
    // Managed handle: the S4 approval buttons inject resolvePermission
    // commands into the same core the socket loop drives (Swift: AppModel is
    // a socket client; on Linux the app IS the server, so the UI command
    // enters at the injected-client id).
    app.manage(BridgeHandle(Arc::clone(&host)));

    // Initial push: the (empty) snapshot tells the webview the store is live.
    push_snapshot(&app, &host);

    let liveness_app = app.clone();
    let liveness_host = Arc::clone(&host);
    let _liveness = std::thread::Builder::new()
        .name("oi-process-liveness".into())
        .spawn(move || loop {
            std::thread::sleep(LIVENESS_INTERVAL);
            let Ok(processes) = scan_processes() else {
                continue;
            };
            let (changed, alive_count, removed) = {
                let mut core = liveness_host.core.lock().expect("bridge core mutex poisoned");
                let session_pids = liveness_host
                    .session_pids
                    .lock()
                    .expect("session pids mutex poisoned")
                    .clone();
                let alive = live_session_ids(&core.state, &processes, &session_pids);
                let alive_count = alive.len();
                let changed = core.state.mark_process_liveness(&alive);
                let removed = core.state.remove_invisible_sessions();
                (changed, alive_count, removed)
            };
            if !changed.is_empty() || removed {
                let mut ids: Vec<String> = changed.into_iter().collect();
                ids.sort();
                eprintln!("[open-island] liveness changed={ids:?} alive={alive_count}");
                push_snapshot(&liveness_app, &liveness_host);
            }
        });

    // Accept loop — a tokio blocking task on the app's bundled runtime.
    let loop_host = Arc::clone(&host);
    let task_app = app.clone();
    let accept_task = tauri::async_runtime::spawn_blocking(move || {
        loop {
            let Ok((mut stream, _info)) = listener.accept() else {
                continue;
            };
            // Nonblocking fd: serve_client polls before reading so the client
            // mutex is held only for microsecond-sized syscalls. A blocking
            // read under the lock wedged directive delivery for as long as
            // the client stayed idle (Sprint 4 E2E finding).
            if let Err(error) = stream.set_nonblocking(true) {
                eprintln!("[open-island] client set_nonblocking failed: {error}");
            }
            let client_id = next_client_id();
            let agent_pid = peer_pid(&stream).and_then(parent_pid);
            let client_stream = Arc::new(Mutex::new(stream));
            loop_host.register_client(client_id.0, Arc::clone(&client_stream));

            // BridgeServer.configureClient: hello is the first envelope on
            // every accepted connection. A failed hello write drops into the
            // per-client loop, which cleans the client up on EOF. Bounded
            // like every server-side write — a wedged peer must not hold up
            // the accept loop (same Sprint 4 finding as dispatch_actions).
            if let Ok(hello) =
                BridgeCodec::encode_line(&BridgeEnvelope::Hello(BridgeHello::default()))
            {
                let guard = client_stream.lock().expect("client mutex poisoned");
                if write_all_fd_bounded(guard.as_raw_fd(), &hello, CLIENT_WRITE_TIMEOUT)
                    != BoundedWrite::Written
                {
                    let mut core = loop_host.core.lock().expect("bridge core mutex poisoned");
                    core.handle_disconnect(client_id);
                    loop_host.remove_client(client_id.0);
                }
            }

            let host = Arc::clone(&loop_host);
            let app = task_app.clone();
            if let Err(error) = std::thread::Builder::new()
                .name("oi-bridge-client".into())
                .spawn(move || serve_client(app, host, client_id, client_stream, agent_pid))
            {
                eprintln!("[open-island] client thread spawn failed: {error}");
                loop_host.remove_client(client_id.0);
            }
        }
    });

    // Surface a panic in the accept loop instead of failing silently.
    tauri::async_runtime::spawn(async move {
        let join_result = accept_task.await;
        if join_result.is_err() {
            eprintln!("[open-island] bridge accept loop crashed: {join_result:?}");
        }
    });

    // 30 s ticker: age badges refresh without new events. A plain blocking
    // thread is enough — there is nothing async to await here.
    let ticker_host = Arc::clone(&host);
    let _ticker = std::thread::Builder::new()
        .name("oi-age-ticker".into())
        .spawn(move || loop {
            std::thread::sleep(AGE_REFRESH_INTERVAL);
            push_snapshot(&app, &ticker_host);
        });
}

fn peer_pid(stream: &UnixStream) -> Option<i32> {
    let mut credential = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut credential as *mut libc::ucred as *mut libc::c_void,
            &mut length,
        )
    };
    (result == 0).then_some(credential.pid)
}

fn next_client_id() -> ClientId {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    ClientId(NEXT.fetch_add(1, Ordering::Relaxed))
}

fn completed_session_ids(core: &BridgeCore) -> HashSet<String> {
    core.state
        .all_sessions()
        .filter(|session| session.phase == SessionPhase::Completed)
        .map(|session| session.id.clone())
        .collect()
}

/// Managed Tauri state holding the daemon host, so Tauri commands (the S4
/// `resolve_permission` approval button) can drive the same BridgeCore the
/// socket loop serves. `None` state = the daemon failed to bind; commands
/// then report the miss instead of panicking.
pub struct BridgeHandle(pub Arc<BridgeHost>);

/// Injected-client id for commands the app itself originates (the UI). The
/// socket loop hands out ids from 1; 0 is reserved for this in-process path
/// (same convention oi-bridge-dump's stdin driver uses). It never owns a
/// socket, so `handle_disconnect` is never needed for it.
pub const UI_COMMAND_CLIENT: ClientId = ClientId(0);

/// Runs one UI-originated command through the bridge core, broadcasts the
/// resulting events (the blocked hook client receives its directive
/// response), and pushes the refreshed snapshot. This is the local twin of
/// Swift's AppModel sending `.resolvePermission` over the socket.
pub fn submit_ui_command(app: &AppHandle, command: BridgeCommand) {
    let Some(state) = app.try_state::<BridgeHandle>() else {
        eprintln!("[open-island] bridge daemon not running — UI command dropped");
        return;
    };
    let host = &state.0;
    let (actions, notices) = {
        let mut core = host.core.lock().expect("bridge core mutex poisoned");
        let completed_before = completed_session_ids(&core);
        let actions = core.handle_command(UI_COMMAND_CLIENT, command, Timestamp::now());
        let notices = completion_notices(&core.state, &actions.broadcast, &completed_before);
        (actions, notices)
    };
    dispatch_actions(host, &actions);
    push_snapshot_with_notices(app, host, notices);
}

/// Re-publishes the latest reducer state after the lock watcher restores the
/// surface. No-op when the daemon failed to bind or the session re-locked
/// between scheduling and execution.
pub fn refresh_snapshot(app: &AppHandle) {
    let Some(state) = app.try_state::<BridgeHandle>() else {
        return;
    };
    push_snapshot(app, &state.0);
}

/// Per-client read loop: decode command envelopes, drive the core, write the
/// addressed responses on the client's own stream, broadcast events to every
/// connected client (observers — hook clients disconnect after the response).
fn serve_client(
    app: AppHandle,
    host: Arc<BridgeHost>,
    client_id: ClientId,
    stream: Arc<Mutex<ClientStream>>,
    agent_pid: Option<i32>,
) {
    let mut buffer: Vec<u8> = Vec::new();
    let mut scan_cursor = 0usize;
    let mut chunk = [0u8; 8_192];

    // Snapshot the fd once: it is stable for the UnixStream's lifetime and
    // outlives this loop (the Arc<Mutex<ClientStream>> in the client map is
    // dropped only after remove_client below).
    let fd = stream
        .lock()
        .expect("client mutex poisoned")
        .as_raw_fd();

    loop {
        // Poll WITHOUT holding the client mutex: dispatch_actions must be
        // able to lock this stream and write a directive while this client
        // sits idle waiting for one. Locks are only taken around the read
        // syscall itself, which on a POLLIN-gated nonblocking fd completes
        // immediately.
        let mut poll_fd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut poll_fd, 1, 500) };
        if ready == 0 {
            continue;
        }
        if ready < 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            break;
        }
        if poll_fd.revents & libc::POLLNVAL != 0 {
            break;
        }
        let read = {
            let mut guard = stream.lock().expect("client mutex poisoned");
            guard.read(&mut chunk)
        };
        let read = match read {
            Ok(0) => break,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(_) => break,
            Ok(read) => read,
        };
        buffer.extend_from_slice(&chunk[..read]);

        let envelopes = match BridgeCodec::decode_lines(&mut buffer, &mut scan_cursor) {
            Ok(envelopes) => envelopes,
            Err(_) => break, // malformed envelope → drop the client (Swift behavior)
        };

        let mut handled_any = false;
        let mut notices = Vec::new();
        for envelope in envelopes {
            let BridgeEnvelope::Command(command) = envelope else {
                continue;
            };
            let (actions, command_notices) = {
                let mut core = host.core.lock().expect("bridge core mutex poisoned");
                let completed_before = completed_session_ids(&core);
                let actions = core.handle_command(client_id, *command, Timestamp::now());
                let notices =
                    completion_notices(&core.state, &actions.broadcast, &completed_before);
                (actions, notices)
            };
            if let Some(agent_pid) = agent_pid {
                let mut pids = host.session_pids.lock().expect("session pids mutex poisoned");
                for event in &actions.broadcast {
                    let session_id = event.session_id();
                    if pids.get(session_id) != Some(&agent_pid) {
                        eprintln!("[open-island] liveness attach session={session_id} pid={agent_pid}");
                    }
                    pids.insert(session_id.to_string(), agent_pid);
                }
            }
            handled_any = true;
            notices.extend(command_notices);
            dispatch_actions(&host, &actions);
        }

        if handled_any {
            // The reducer state moved; push the derived snapshot. Completion
            // notices ride this push only, never the 30-second age refresh.
            push_snapshot_with_notices(&app, &host, notices);
        }
    }

    {
        let mut core = host.core.lock().expect("bridge core mutex poisoned");
        core.handle_disconnect(client_id);
    }
    host.remove_client(client_id.0);
}

/// Per-envelope write budget before a client is declared wedged and dropped
/// (with the disconnect cleanup that releases its pending approvals).
/// Generous for a healthy peer — a compliant unix-stream write completes in
/// microseconds — and decisive for a dead one: `send(2)` on a full buffer
/// whose peer never reads blocks forever, which is exactly what one dead
/// hook CLI did to the pre-fix daemon (Sprint 4 E2E finding: the write held
/// the client map, wedged directive delivery for every other client and
/// stalled the accept loop behind it — backlog pile-up, silent approvals).
const CLIENT_WRITE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

/// Writes responses to their addressed clients and event broadcasts to every
/// connected client. Addressed clients that already disconnected are skipped
/// (their pending state was released by `handle_disconnect`).
///
/// Lock discipline (the Sprint 4 wedge fix): the client map is SNAPSHOT under
/// the lock and released before any socket write. Each client's own stream
/// mutex guards only its own bounded write, so one wedged peer can never
/// block another client's directive delivery or the accept loop (which takes
/// the map lock in `register_client`). A write that times out or fails drops
/// the client with the same cleanup a real disconnect gets — pending
/// approvals release, the UI card falls (timeout state machine), and a later
/// resolve takes the "no longer active" no-op path.
fn dispatch_actions(host: &BridgeHost, actions: &BridgeActions) {
    let snapshot: Vec<(u64, Arc<Mutex<ClientStream>>)> = {
        let clients = host.clients.lock().expect("clients mutex poisoned");
        clients
            .iter()
            .map(|(id, stream)| (*id, Arc::clone(stream)))
            .collect()
    };
    if snapshot.is_empty() {
        return;
    }

    let mut wedged: Vec<u64> = Vec::new();

    if !actions.broadcast.is_empty() {
        let mut event_envelopes = Vec::new();
        for event in &actions.broadcast {
            if let Ok(envelope) =
                BridgeCodec::encode_line(&BridgeEnvelope::Event(Box::new(event.clone())))
            {
                event_envelopes.push(envelope);
            }
        }
        for (id, client) in &snapshot {
            let guard = client.lock().expect("client mutex poisoned");
            let mut delivered = true;
            for envelope in &event_envelopes {
                // Fire-and-forget: a dead client's stream write marks it
                // wedged below instead of surfacing here.
                if write_all_fd_bounded(guard.as_raw_fd(), envelope, CLIENT_WRITE_TIMEOUT)
                    != BoundedWrite::Written
                {
                    delivered = false;
                    break;
                }
            }
            if !delivered {
                wedged.push(*id);
            }
        }
    }

    for (client_id, response) in &actions.responses {
        let Some(client) = snapshot
            .iter()
            .find(|(id, _)| *id == client_id.0)
            .map(|(_, stream)| Arc::clone(stream))
        else {
            continue;
        };
        if let Ok(envelope) = BridgeCodec::encode_line(&BridgeEnvelope::Response(response.clone()))
        {
            let guard = client.lock().expect("client mutex poisoned");
            if write_all_fd_bounded(guard.as_raw_fd(), &envelope, CLIENT_WRITE_TIMEOUT)
                != BoundedWrite::Written
            {
                wedged.push(client_id.0);
            }
        }
    }

    wedged.sort_unstable();
    wedged.dedup();
    for id in wedged {
        eprintln!(
            "[open-island] client {id} wedged its stream write — dropping with pending release"
        );
        {
            let mut core = host.core.lock().expect("bridge core mutex poisoned");
            core.handle_disconnect(ClientId(id));
        }
        host.remove_client(id);
    }
}

/// Rebuilds the pill snapshot from the reducer state and emits it to the
/// webview. Cheap (a handful of sessions) and idempotent. Also refreshes the
/// session directory (id → jump target) the row-click jump command reads.
fn push_snapshot(app: &AppHandle, host: &BridgeHost) {
    push_snapshot_with_notices(app, host, Vec::new());
}

fn push_snapshot_with_notices(app: &AppHandle, host: &BridgeHost, notices: Vec<CompletionNotice>) {
    if host.lock_state.is_locked() {
        return;
    }
    let (snapshot, jump_targets) = {
        let core = host.core.lock().expect("bridge core mutex poisoned");
        let mut tickets = host.tickets.lock().expect("tickets mutex poisoned");
        let mut snapshot = build_snapshot(&core.state, &mut tickets, Timestamp::now());
        snapshot.completion_notices = notices;
        let jump_targets = core
            .state
            .sessions()
            .into_iter()
            .filter(|session| session.is_visible_in_island())
            .filter_map(|session| {
                session
                    .jump_target
                    .clone()
                    .map(|target| (session.id.clone(), target))
            })
            .collect();
        (snapshot, jump_targets)
    };
    if let Some(directory) = app.try_state::<SessionDirectory>() {
        directory.replace(jump_targets);
    }
    if let Err(error) = app.emit(SNAPSHOT_EVENT, &snapshot) {
        eprintln!("[open-island] snapshot emit failed: {error}");
    }
}
