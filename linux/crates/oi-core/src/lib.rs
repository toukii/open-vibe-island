//! oi-core — portable Linux core of Open Island.
//!
//! Rust port of the platform-independent slice of `Sources/OpenIslandCore`
//! (macOS Swift reference, read-only): newline-JSON Unix-socket bridge
//! transport, hook payload decoders for the Claude / Codex / OpenCode
//! families, the payload → [`events::AgentEvent`] translation layer with the
//! pending-approval state machine, and the pure [`session::SessionState`]
//! reducer. No UI, no Tauri, no platform GUI dependencies.
//!
//! Wire compatibility contract:
//! - Envelope shape matches `BridgeTransport.swift` (`{type: hello|event|
//!   command|response, ...}`), so the bundled OpenCode plugin keeps working
//!   with only a socket-path change.
//! - Hook payload field names match `docs/hooks.md` (snake_case wire keys).
//! - Timestamps are milliseconds since 1970 (Swift `JSONEncoder`
//!   `.millisecondsSince1970`).
//!
//! Porting fidelity notes live next to each item; anything deliberately
//! deferred (transcript discovery, process liveness polling, AppleScript
//! terminal locators, Warp SQLite pane resolution) is listed in the Sprint 1
//! plan and tracked for S4/S6.

pub mod bridge;
pub mod discovery;
pub mod events;
pub mod installers;
pub mod liveness;
pub mod payloads;
pub mod session;
pub mod transport;
pub mod workspace;

pub use bridge::BridgeCore;
pub use events::{AgentEvent, AgentSession, AgentTool, SessionPhase};
pub use session::SessionState;
pub use transport::{
    BridgeCommandClient, BridgeEnvelope, BridgeHello, BridgeListener, BridgeResponse,
    BridgeSocketLocation, HookTimeouts,
};
