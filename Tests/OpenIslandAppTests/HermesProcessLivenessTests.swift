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
struct HermesProcessLivenessTests {
    @Test
    func anyHermesProcessKeepsNonEndedSessionsAlive() {
        let coordinator = ProcessMonitoringCoordinator()
        var state = SessionState()
        state.apply(
            .sessionStarted(
                SessionStarted(
                    sessionID: "hermes-session-1",
                    title: "Hermes · work",
                    tool: .hermes,
                    origin: .live,
                    initialPhase: .running,
                    summary: "Working",
                    timestamp: .now,
                    jumpTarget: JumpTarget(
                        terminalApp: "iTerm2",
                        workspaceName: "work",
                        paneTitle: "hermes",
                        workingDirectory: "/tmp/work",
                        terminalTTY: "/dev/ttys099"
                    )
                )
            )
        )
        coordinator.stateAccessor = { state }

        let processes = [
            ActiveAgentProcessDiscovery.ProcessSnapshot(
                tool: .hermes,
                sessionID: nil,
                workingDirectory: "/tmp/work",
                terminalTTY: "/dev/ttys001"
            ),
        ]

        let alive = coordinator.sessionIDsWithAliveProcesses(
            activeProcesses: processes,
            isCodexAppRunning: false
        )
        #expect(alive.contains("hermes-session-1"))
    }

    @Test
    func endedHermesSessionIsNotKeptAliveByProcessPresence() {
        let coordinator = ProcessMonitoringCoordinator()
        var state = SessionState()
        state.apply(
            .sessionStarted(
                SessionStarted(
                    sessionID: "hermes-session-ended",
                    title: "Hermes · work",
                    tool: .hermes,
                    origin: .live,
                    initialPhase: .running,
                    summary: "Working",
                    timestamp: .now,
                    jumpTarget: JumpTarget(
                        terminalApp: "iTerm2",
                        workspaceName: "work",
                        paneTitle: "hermes",
                        workingDirectory: "/tmp/work",
                        terminalTTY: "/dev/ttys042"
                    )
                )
            )
        )
        state.apply(
            .sessionCompleted(
                SessionCompleted(
                    sessionID: "hermes-session-ended",
                    summary: "Done",
                    timestamp: .now,
                    isSessionEnd: true
                )
            )
        )
        coordinator.stateAccessor = { state }

        let processes = [
            ActiveAgentProcessDiscovery.ProcessSnapshot(
                tool: .hermes,
                sessionID: nil,
                workingDirectory: "/tmp/work",
                terminalTTY: "/dev/ttys042"
            ),
        ]

        let alive = coordinator.sessionIDsWithAliveProcesses(
            activeProcesses: processes,
            isCodexAppRunning: false
        )
        #expect(!alive.contains("hermes-session-ended"))
    }

    @Test
    func noHermesProcessLeavesSessionOutOfAliveSet() {
        let coordinator = ProcessMonitoringCoordinator()
        var state = SessionState()
        state.apply(
            .sessionStarted(
                SessionStarted(
                    sessionID: "hermes-session-orphan",
                    title: "Hermes · work",
                    tool: .hermes,
                    origin: .live,
                    initialPhase: .running,
                    summary: "Working",
                    timestamp: .now
                )
            )
        )
        coordinator.stateAccessor = { state }

        let alive = coordinator.sessionIDsWithAliveProcesses(
            activeProcesses: [],
            isCodexAppRunning: false
        )
        #expect(!alive.contains("hermes-session-orphan"))
    }
}
