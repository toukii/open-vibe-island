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

struct HarnessLaunchConfigurationTests {
    @Test
    func defaultsMatchNormalAppLaunch() {
        let configuration = HarnessLaunchConfiguration(environment: [:])

        #expect(configuration.scenario == nil)
        #expect(!configuration.disablesOverlayEventMonitoring)
        #expect(!configuration.presentOverlay)
        #expect(configuration.shouldStartBridge)
        #expect(configuration.shouldPerformBootAnimation)
        #expect(configuration.captureDelay == nil)
        #expect(configuration.autoExitAfter == nil)
        #expect(configuration.artifactDirectoryURL == nil)
    }

    @Test
    func harnessScenariosDisableOverlayEventMonitoring() {
        let closed = HarnessLaunchConfiguration(
            environment: ["OPEN_ISLAND_HARNESS_SCENARIO": "closed"]
        )
        let opened = HarnessLaunchConfiguration(
            environment: ["OPEN_ISLAND_HARNESS_SCENARIO": "sessionList"]
        )

        #expect(closed.disablesOverlayEventMonitoring)
        #expect(opened.disablesOverlayEventMonitoring)
    }

    @Test
    func interactiveHarnessKeepsOverlayEventMonitoringEnabled() {
        let configuration = HarnessLaunchConfiguration(
            environment: [
                "OPEN_ISLAND_HARNESS_SCENARIO": "closed",
                "OPEN_ISLAND_HARNESS_INTERACTIVE": "1",
            ]
        )

        #expect(!configuration.disablesOverlayEventMonitoring)
    }

    @Test
    func parsesScenarioFlagsAndAutoExit() {
        let configuration = HarnessLaunchConfiguration(
            environment: [
                "OPEN_ISLAND_HARNESS_SCENARIO": "approvalcard",
                "OPEN_ISLAND_HARNESS_PRESENT_OVERLAY": "true",
                "OPEN_ISLAND_HARNESS_START_BRIDGE": "no",
                "OPEN_ISLAND_HARNESS_BOOT_ANIMATION": "off",
                "OPEN_ISLAND_HARNESS_CAPTURE_DELAY_SECONDS": "1.5",
                "OPEN_ISLAND_HARNESS_AUTO_EXIT_SECONDS": "2.5",
                "OPEN_ISLAND_HARNESS_ARTIFACT_DIR": "/tmp/open-island-artifacts",
            ]
        )

        #expect(configuration.scenario == .approvalCard)
        #expect(configuration.presentOverlay)
        #expect(!configuration.shouldStartBridge)
        #expect(!configuration.shouldPerformBootAnimation)
        #expect(configuration.captureDelay == 1.5)
        #expect(configuration.autoExitAfter == 2.5)
        #expect(configuration.artifactDirectoryURL?.path == "/tmp/open-island-artifacts")
    }

    @Test
    func ignoresInvalidInputs() {
        let configuration = HarnessLaunchConfiguration(
            environment: [
                "OPEN_ISLAND_HARNESS_SCENARIO": "missing",
                "OPEN_ISLAND_HARNESS_PRESENT_OVERLAY": "unexpected",
                "OPEN_ISLAND_HARNESS_CAPTURE_DELAY_SECONDS": "0",
                "OPEN_ISLAND_HARNESS_AUTO_EXIT_SECONDS": "-1",
                "OPEN_ISLAND_HARNESS_ARTIFACT_DIR": "   ",
            ]
        )

        #expect(configuration.scenario == nil)
        #expect(!configuration.presentOverlay)
        #expect(configuration.captureDelay == nil)
        #expect(configuration.autoExitAfter == nil)
        #expect(configuration.artifactDirectoryURL == nil)
    }
}
