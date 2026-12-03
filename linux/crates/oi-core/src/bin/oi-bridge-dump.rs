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

//! oi-bridge-dump — temporary debug daemon for the Sprint 1 data path.
//!
//! Binds the bridge socket, accepts hook/observer connections, drives
//! [`oi_core::BridgeCore`], and prints every broadcast event as one JSON line
//! on stdout. Also reads stdin line-by-line as command envelopes
//! (`resolvePermission` / `answerQuestion` / hook commands), which makes it a
//! manual driver for the approval loop before the island UI exists — and the
//! seed of the future fallback daemon.
//!
//! Usage:
//! ```text
//! oi-bridge-dump [--socket <path>]
//! ```
//! Default socket: `OPEN_ISLAND_SOCKET_PATH`, else
//! `$XDG_RUNTIME_DIR/open-island/bridge.sock`.

use oi_core::bridge::{BridgeActions, BridgeCore, ClientId};
use oi_core::events::Timestamp;
use oi_core::transport::{
    BridgeCodec, BridgeEnvelope, BridgeHello, BridgeListener, BridgeResponse,
    BridgeSocketLocation, write_all_fd,
};
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn main() {
    let mut socket_path = BridgeSocketLocation::current().path().to_path_buf();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--socket" {
            if let Some(path) = args.next() {
                socket_path = path.into();
            }
        } else if arg == "--help" || arg == "-h" {
            eprintln!("usage: oi-bridge-dump [--socket <path>]");
            std::process::exit(0);
        }
    }

    let listener = match BridgeListener::bind(&socket_path) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("[oi-bridge-dump] failed to bind {}: {error}", socket_path.display());
            std::process::exit(1);
        }
    };
    eprintln!("[oi-bridge-dump] listening on {}", listener.socket_path().display());

    let core = Arc::new(Mutex::new(BridgeCore::new()));
    let next_client_id = AtomicU64::new(1);
    // client id → stream the server writes responses/hello to
    let clients: Arc<Mutex<HashMap<u64, UnixStream>>> = Arc::new(Mutex::new(HashMap::new()));

    // stdin: one command envelope per line, fed into the same core (manual
    // approval driver / future daemon control path).
    {
        let core = Arc::clone(&core);
        let clients = Arc::clone(&clients);
        let stdin = std::io::stdin();
        std::thread::spawn(move || {
            for line in stdin.lock().lines() {
                let Ok(line) = line else { break };
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(envelope) = serde_json::from_str::<BridgeEnvelope>(trimmed) else {
                    eprintln!("[oi-bridge-dump] ignoring malformed stdin line: {trimmed}");
                    continue;
                };
                let BridgeEnvelope::Command(command) = envelope else {
                    eprintln!("[oi-bridge-dump] stdin only accepts command envelopes");
                    continue;
                };
                let actions = {
                    let mut guard = core.lock().expect("bridge core mutex poisoned");
                    guard.handle_command(ClientId(0), *command, Timestamp::now())
                };
                apply_actions(&clients, actions);
            }
            eprintln!("[oi-bridge-dump] stdin closed; keeping socket open");
        });
    }

    loop {
        let Ok((stream, _info)) = listener.accept() else {
            continue;
        };
        let client_id = ClientId(next_client_id.fetch_add(1, Ordering::SeqCst));
        clients
            .lock()
            .expect("clients mutex poisoned")
            .insert(client_id.0, stream.try_clone().expect("clone client stream"));

        {
            // BridgeServer.configureClient: hello is the first envelope on
            // every accepted connection.
            let hello = BridgeCodec::encode_line(&BridgeEnvelope::Hello(BridgeHello::default()))
                .expect("hello encodes");
            let _ = write_all_fd(stream.as_raw_fd(), &hello);
        }

        let core = Arc::clone(&core);
        let clients = Arc::clone(&clients);
        std::thread::spawn(move || {
            serve_client(core, clients, client_id, stream);
        });
    }
}

fn serve_client(
    core: Arc<Mutex<BridgeCore>>,
    clients: Arc<Mutex<HashMap<u64, UnixStream>>>,
    client_id: ClientId,
    mut stream: UnixStream,
) {
    let mut buffer: Vec<u8> = Vec::new();
    let mut scan_cursor = 0usize;
    let mut chunk = [0u8; 8_192];

    loop {
        let read = match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        buffer.extend_from_slice(&chunk[..read]);

        let envelopes = match BridgeCodec::decode_lines(&mut buffer, &mut scan_cursor) {
            Ok(envelopes) => envelopes,
            Err(_) => break, // malformed envelope → drop the client (Swift behavior)
        };

        for envelope in envelopes {
            let BridgeEnvelope::Command(command) = envelope else {
                continue;
            };
            let actions = {
                let mut guard = core.lock().expect("bridge core mutex poisoned");
                guard.handle_command(client_id, *command, Timestamp::now())
            };
            apply_actions(&clients, actions);
        }
    }

    {
        let mut guard = core.lock().expect("bridge core mutex poisoned");
        guard.handle_disconnect(client_id);
    }
    clients.lock().expect("clients mutex poisoned").remove(&client_id.0);
    eprintln!("[oi-bridge-dump] client {} disconnected", client_id.0);
}

fn apply_actions(
    clients: &Arc<Mutex<HashMap<u64, UnixStream>>>,
    actions: BridgeActions,
) {
    for event in &actions.broadcast {
        // One JSON line per event on stdout; flush so `| tee` stays live.
        let mut stdout = std::io::stdout().lock();
        let _ = writeln!(stdout, "{}", serde_json::json!({
            "type": "event",
            "event": event,
        }));
        let _ = stdout.flush();
    }

    let mut addressed: Vec<(u64, &BridgeResponse)> = actions
        .responses
        .iter()
        .map(|(client, response)| (client.0, response))
        .collect();

    let mut guard = clients.lock().expect("clients mutex poisoned");
    // Broadcast events to registered observers would live here once role
    // tracking lands with the app; the dump prints to stdout instead.
    for (client, response) in addressed.drain(..) {
        if let Some(stream) = guard.get_mut(&client) {
            if let Ok(envelope) = BridgeCodec::encode_line(&BridgeEnvelope::Response(response.clone()))
            {
                let _ = write_all_fd(stream.as_raw_fd(), &envelope);
            }
        }
    }
}
