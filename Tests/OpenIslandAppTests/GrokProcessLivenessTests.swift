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
@testable import OpenIslandApp
@testable import OpenIslandCore

@MainActor
struct GrokProcessLivenessTests {
    @Test
    func anyGrokProcessKeepsUnmatchedNonEndedSessionsAlive() {
        let coordinator = ProcessMonitoringCoordinator()
        var session = AgentSession(
            id: "grok-uuid-1",
            title: "Grok · work",
            tool: .grokBuild,
            phase: .running,
            summary: "Working",
            updatedAt: .now,
            jumpTarget: JumpTarget(
                terminalApp: "Terminal",
                workspaceName: "work",
                paneTitle: "Grok",
                workingDirectory: "/tmp/work",
                terminalTTY: "/dev/ttys099"
            )
        )
        session.isHookManaged = true
        session.isSessionEnded = false

        coordinator.stateAccessor = { SessionState(sessions: [session]) }

        // Process has no sessionID and a different TTY → no unique match.
        let processes = [
            ActiveAgentProcessDiscovery.ProcessSnapshot(
                tool: .grokBuild,
                sessionID: nil,
                workingDirectory: "/tmp/other",
                terminalTTY: "/dev/ttys001"
            ),
        ]

        let alive = coordinator.sessionIDsWithAliveProcesses(
            activeProcesses: processes,
            isCodexAppRunning: false
        )
        #expect(alive.contains("grok-uuid-1"))
    }

    @Test
    func uniqueTTYMatchClaimsSingleGrokSession() {
        let coordinator = ProcessMonitoringCoordinator()
        var session = AgentSession(
            id: "grok-uuid-tty",
            title: "Grok · work",
            tool: .grokBuild,
            phase: .running,
            summary: "Working",
            updatedAt: .now,
            jumpTarget: JumpTarget(
                terminalApp: "Terminal",
                workspaceName: "work",
                paneTitle: "Grok",
                workingDirectory: "/tmp/work",
                terminalTTY: "/dev/ttys042"
            )
        )
        session.isHookManaged = true

        coordinator.stateAccessor = { SessionState(sessions: [session]) }

        let processes = [
            ActiveAgentProcessDiscovery.ProcessSnapshot(
                tool: .grokBuild,
                sessionID: nil,
                workingDirectory: "/tmp/work",
                terminalTTY: "/dev/ttys042"
            ),
        ]

        let alive = coordinator.sessionIDsWithAliveProcesses(
            activeProcesses: processes,
            isCodexAppRunning: false
        )
        #expect(alive == ["grok-uuid-tty"])
    }

    @Test
    func endedGrokSessionIsNotKeptAliveByProcessPresence() {
        let coordinator = ProcessMonitoringCoordinator()
        var session = AgentSession(
            id: "grok-uuid-ended",
            title: "Grok · work",
            tool: .grokBuild,
            phase: .completed,
            summary: "Done",
            updatedAt: .now,
            jumpTarget: JumpTarget(
                terminalApp: "Terminal",
                workspaceName: "work",
                paneTitle: "Grok",
                workingDirectory: "/tmp/work",
                terminalTTY: "/dev/ttys042"
            )
        )
        session.isHookManaged = true
        session.isSessionEnded = true

        coordinator.stateAccessor = { SessionState(sessions: [session]) }

        let processes = [
            ActiveAgentProcessDiscovery.ProcessSnapshot(
                tool: .grokBuild,
                sessionID: nil,
                workingDirectory: "/tmp/work",
                terminalTTY: "/dev/ttys042"
            ),
        ]

        let alive = coordinator.sessionIDsWithAliveProcesses(
            activeProcesses: processes,
            isCodexAppRunning: false
        )
        #expect(!alive.contains("grok-uuid-ended"))
    }

    @Test
    func noGrokProcessLeavesSessionOutOfAliveSet() {
        let coordinator = ProcessMonitoringCoordinator()
        var session = AgentSession(
            id: "grok-uuid-orphan",
            title: "Grok · work",
            tool: .grokBuild,
            phase: .running,
            summary: "Working",
            updatedAt: .now
        )
        session.isHookManaged = true

        coordinator.stateAccessor = { SessionState(sessions: [session]) }

        let alive = coordinator.sessionIDsWithAliveProcesses(
            activeProcesses: [],
            isCodexAppRunning: false
        )
        #expect(!alive.contains("grok-uuid-orphan"))
    }
}
