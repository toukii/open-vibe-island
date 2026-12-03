// This file is part of Open Island - native macOS companion for AI
// coding agents.
// Project: https://github.com/Octane0411/open-vibe-island
//
// Copyright (C) 2026 Octane0411 and Open Island contributors.
// Part of the toukii fork (https://github.com/toukii/open-vibe-island), which contains substantial modifications since 2026-12-01.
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

import Foundation
import Testing
@testable import OpenIslandCore

/// Pins `BridgeServer.mergeJumpTargetPreservingExistingResolvedFields`
/// behavior on two "resolved" fields — `terminalSessionID` and
/// `warpPaneUUID`. Both fields are determined at hook time by
/// potentially-flaky runtime probes (AppleScript locators, SQLite
/// reads, process-tree walks), so when a later hook fails to re-resolve
/// them the merged jumpTarget must carry forward the previous value
/// instead of clearing it.
struct BridgeServerJumpTargetMergeTests {
    @Test
    func preservesWarpPaneUUIDWhenIncomingIsNilAndExistingHasValue() {
        // Regression for PR #266 Codex review [P2]:
        // When `warpPaneResolver` returns nil during a transient
        // state (pgrep race, SQLite lock, Warp startup), the incoming
        // jumpTarget has `warpPaneUUID = nil`. Without preservation
        // the session's good uuid would be overwritten, permanently
        // demoting precision jump to bare activation for the rest
        // of the session.
        let existing = JumpTarget(
            terminalApp: "Warp",
            workspaceName: "demo",
            paneTitle: "Claude demo",
            workingDirectory: "/tmp/demo",
            warpPaneUUID: "D1A5DF3027E44FC080FE2656FAF2BA2E"
        )
        let incoming = JumpTarget(
            terminalApp: "Warp",
            workspaceName: "demo",
            paneTitle: "Claude demo",
            workingDirectory: "/tmp/demo",
            warpPaneUUID: nil
        )

        let merged = BridgeServer.mergeJumpTargetPreservingExistingResolvedFields(
            incoming: incoming,
            existing: existing
        )

        #expect(merged.warpPaneUUID == "D1A5DF3027E44FC080FE2656FAF2BA2E")
    }

    @Test
    func overwritesWarpPaneUUIDWhenIncomingHasValue() {
        // When the incoming hook successfully re-resolves the uuid,
        // it MUST win — the shell or pane may have moved since the
        // last hook. Only nil-valued incoming fields are preserved.
        let existing = JumpTarget(
            terminalApp: "Warp",
            workspaceName: "demo",
            paneTitle: "Claude demo",
            workingDirectory: "/tmp/demo",
            warpPaneUUID: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        )
        let incoming = JumpTarget(
            terminalApp: "Warp",
            workspaceName: "demo",
            paneTitle: "Claude demo",
            workingDirectory: "/tmp/demo",
            warpPaneUUID: "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB"
        )

        let merged = BridgeServer.mergeJumpTargetPreservingExistingResolvedFields(
            incoming: incoming,
            existing: existing
        )

        #expect(merged.warpPaneUUID == "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB")
    }

    @Test
    func preservesTerminalSessionIDWhenIncomingIsNil() {
        // Documents the pre-existing Ghostty-session-ID preservation
        // behavior, now also routed through the shared helper. Only
        // SessionStart hooks actually query Ghostty's focused-terminal
        // locator; later hooks leave the field nil deliberately, and
        // we must not overwrite the captured ID with that nil.
        let existing = JumpTarget(
            terminalApp: "Ghostty",
            workspaceName: "demo",
            paneTitle: "Claude demo",
            workingDirectory: "/tmp/demo",
            terminalSessionID: "ghostty-session-42"
        )
        let incoming = JumpTarget(
            terminalApp: "Ghostty",
            workspaceName: "demo",
            paneTitle: "Claude demo",
            workingDirectory: "/tmp/demo",
            terminalSessionID: nil
        )

        let merged = BridgeServer.mergeJumpTargetPreservingExistingResolvedFields(
            incoming: incoming,
            existing: existing
        )

        #expect(merged.terminalSessionID == "ghostty-session-42")
    }

    @Test
    func doesNotInventValuesWhenBothSidesAreNil() {
        // Preservation only activates when there is an existing value
        // to carry forward. When both sides are nil, the merged field
        // stays nil — the helper must not fabricate state.
        let existing = JumpTarget(
            terminalApp: "Warp",
            workspaceName: "demo",
            paneTitle: "Claude demo",
            workingDirectory: "/tmp/demo",
            warpPaneUUID: nil
        )
        let incoming = JumpTarget(
            terminalApp: "Warp",
            workspaceName: "demo",
            paneTitle: "Claude demo",
            workingDirectory: "/tmp/demo",
            warpPaneUUID: nil
        )

        let merged = BridgeServer.mergeJumpTargetPreservingExistingResolvedFields(
            incoming: incoming,
            existing: existing
        )

        #expect(merged.warpPaneUUID == nil)
        #expect(merged.terminalSessionID == nil)
    }

    @Test
    func treatsMissingExistingJumpTargetAsNoPreservation() {
        // Edge case: the session has no jumpTarget yet at all (maybe
        // it was just created). The merge helper should pass through
        // the incoming jumpTarget unchanged — there is nothing to
        // preserve.
        let incoming = JumpTarget(
            terminalApp: "Warp",
            workspaceName: "demo",
            paneTitle: "Claude demo",
            workingDirectory: "/tmp/demo",
            warpPaneUUID: "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC"
        )

        let merged = BridgeServer.mergeJumpTargetPreservingExistingResolvedFields(
            incoming: incoming,
            existing: nil
        )

        #expect(merged.warpPaneUUID == "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC")
    }
}
