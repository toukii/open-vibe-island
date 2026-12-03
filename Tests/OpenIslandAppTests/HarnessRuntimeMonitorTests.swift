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

import Testing
@testable import OpenIslandApp

struct HarnessRuntimeMonitorTests {
    @Test
    func derivesTimingSummaryFromTimelineEvents() {
        let events = [
            HarnessRuntimeEvent(
                category: "milestone",
                name: "applicationDidFinishLaunching",
                message: nil,
                offsetSeconds: 0.001
            ),
            HarnessRuntimeEvent(
                category: "milestone",
                name: "bootstrapStarted",
                message: nil,
                offsetSeconds: 0.010
            ),
            HarnessRuntimeEvent(
                category: "milestone",
                name: "bridgeSkipped",
                message: "Deterministic harness mode active.",
                offsetSeconds: 0.020
            ),
            HarnessRuntimeEvent(
                category: "milestone",
                name: "modelStarted",
                message: nil,
                offsetSeconds: 0.030
            ),
            HarnessRuntimeEvent(
                category: "milestone",
                name: "scenarioLoaded",
                message: "Approval Card",
                offsetSeconds: 0.040
            ),
            HarnessRuntimeEvent(
                category: "milestone",
                name: "overlayPresented",
                message: "Approval Card",
                offsetSeconds: 0.050
            ),
            HarnessRuntimeEvent(
                category: "milestone",
                name: "bootstrapCompleted",
                message: nil,
                offsetSeconds: 0.070
            ),
            HarnessRuntimeEvent(
                category: "milestone",
                name: "captureScheduled",
                message: "1.000s",
                offsetSeconds: 0.080
            ),
            HarnessRuntimeEvent(
                category: "milestone",
                name: "captureStarted",
                message: nil,
                offsetSeconds: 1.080
            ),
            HarnessRuntimeEvent(
                category: "log",
                name: "lastActionMessage",
                message: "Loaded debug scenario: Approval Card.",
                offsetSeconds: 1.100
            ),
        ]

        let artifacts = HarnessRuntimeArtifacts.make(
            events: events,
            logPath: "runtime.log",
            timelinePath: "timeline.json",
            launchToCaptureSeconds: 1.08
        )

        #expect(artifacts.eventCount == events.count)
        #expect(artifacts.latestMessage == "Loaded debug scenario: Approval Card.")
        #expect(artifacts.launchCompleted)
        #expect(artifacts.milestones.map(\.name).contains("bridgeSkipped"))
        #expect(artifacts.timings.bootstrapSeconds == 0.070)
        #expect(artifacts.timings.scenarioLoadSeconds == 0.040)
        #expect(artifacts.timings.overlayPresentedSeconds == 0.050)
        #expect(artifacts.timings.captureStartedSeconds == 1.080)
        #expect(artifacts.timings.launchToCaptureSeconds == 1.08)
    }

    @Test
    func launchIsIncompleteWithoutBootstrapCompleted() {
        let artifacts = HarnessRuntimeArtifacts.make(
            events: [
                HarnessRuntimeEvent(
                    category: "milestone",
                    name: "applicationDidFinishLaunching",
                    message: nil,
                    offsetSeconds: 0.001
                ),
                HarnessRuntimeEvent(
                    category: "log",
                    name: "lastActionMessage",
                    message: "Waiting for agent hook events...",
                    offsetSeconds: 0.010
                ),
            ],
            logPath: "runtime.log",
            timelinePath: "timeline.json",
            launchToCaptureSeconds: 1.0
        )

        #expect(!artifacts.launchCompleted)
        #expect(artifacts.timings.bootstrapSeconds == nil)
    }
}
