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

/// Pins the multi-pending cleanup contract for `WatchNotificationRelay`.
/// `removePendingRequestBySession` (the previous implementation) only ever
/// removed the first matching entry; concurrent permission/question prompts
/// for one session left every later entry pinned in `pendingRequests` and
/// the watch SSE stream stuck on stale "actionable" badges.
struct WatchNotificationRelayTests {
    @Test
    func resolvingActionableStateClearsAllPendingRequestsForSession() {
        let relay = WatchNotificationRelay()
        let session = AgentSession(
            id: "session-multi",
            title: "Multi-pending session",
            tool: .claudeCode,
            phase: .running,
            summary: "Spawned subagents",
            updatedAt: Date(timeIntervalSince1970: 1_000)
        )

        // Two distinct permissions for the same session — the realistic
        // case is a fan-out where multiple Claude subagents each ask for
        // approval before the parent session resolves.
        relay.notifyEvent(
            .permissionRequested(
                PermissionRequested(
                    sessionID: session.id,
                    request: PermissionRequest(
                        title: "Edit a.swift",
                        summary: "Sub A",
                        affectedPath: "Sources/A.swift"
                    ),
                    timestamp: Date(timeIntervalSince1970: 1_001)
                )
            ),
            session: session
        )
        relay.notifyEvent(
            .permissionRequested(
                PermissionRequested(
                    sessionID: session.id,
                    request: PermissionRequest(
                        title: "Edit b.swift",
                        summary: "Sub B",
                        affectedPath: "Sources/B.swift"
                    ),
                    timestamp: Date(timeIntervalSince1970: 1_002)
                )
            ),
            session: session
        )

        #expect(relay.pendingRequestCountForTests(sessionID: session.id) == 2)

        relay.notifyEvent(
            .actionableStateResolved(
                ActionableStateResolved(
                    sessionID: session.id,
                    summary: "User answered both",
                    timestamp: Date(timeIntervalSince1970: 1_003)
                )
            ),
            session: session
        )

        #expect(relay.pendingRequestCountForTests(sessionID: session.id) == 0)
        #expect(relay.pendingRequestCountForTests() == 0)
    }

    @Test
    func resolvingOneSessionLeavesOtherSessionsUntouched() {
        let relay = WatchNotificationRelay()
        let sessionA = AgentSession(
            id: "session-A",
            title: "A",
            tool: .claudeCode,
            phase: .running,
            summary: "A",
            updatedAt: Date(timeIntervalSince1970: 1_000)
        )
        let sessionB = AgentSession(
            id: "session-B",
            title: "B",
            tool: .codex,
            phase: .running,
            summary: "B",
            updatedAt: Date(timeIntervalSince1970: 1_000)
        )

        relay.notifyEvent(
            .permissionRequested(
                PermissionRequested(
                    sessionID: sessionA.id,
                    request: PermissionRequest(
                        title: "A",
                        summary: "A",
                        affectedPath: "/A"
                    ),
                    timestamp: Date(timeIntervalSince1970: 1_001)
                )
            ),
            session: sessionA
        )
        relay.notifyEvent(
            .permissionRequested(
                PermissionRequested(
                    sessionID: sessionB.id,
                    request: PermissionRequest(
                        title: "B",
                        summary: "B",
                        affectedPath: "/B"
                    ),
                    timestamp: Date(timeIntervalSince1970: 1_002)
                )
            ),
            session: sessionB
        )

        #expect(relay.pendingRequestCountForTests() == 2)

        relay.notifyEvent(
            .actionableStateResolved(
                ActionableStateResolved(
                    sessionID: sessionA.id,
                    summary: "Resolved A",
                    timestamp: Date(timeIntervalSince1970: 1_003)
                )
            ),
            session: sessionA
        )

        #expect(relay.pendingRequestCountForTests(sessionID: sessionA.id) == 0)
        #expect(relay.pendingRequestCountForTests(sessionID: sessionB.id) == 1)
    }
}
