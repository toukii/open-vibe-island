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

struct WarpProcessResolverTests {
    @Test
    func resolveReturnsShellAndServerWhenParentChainReachesTerminalServer() {
        // Simulates the real chain: hook CLI (1000) → claude (900) →
        // zsh (500) → Warp terminal-server (200).
        // The walker climbs from its `startingFrom` argument, so we
        // start at 900 (mimicking what getppid() would return if the
        // hook CLI's own pid were 1000). The expected shellPID is the
        // LAST pid whose parent IS terminal-server — that's 500.
        let parents: [pid_t: pid_t] = [
            900: 500,
            500: 200,
            200: 1,
        ]
        let commands: [pid_t: String] = [
            900: "claude --dangerously-skip-permissions",
            500: "-zsh",
            200: "/Applications/Warp.app/Contents/MacOS/stable terminal-server --parent-pid=199",
            1: "launchd",
        ]

        let ctx = WarpProcessResolver.resolvePaneContext(
            startingFrom: 900,
            parentPIDProvider: { parents[$0] },
            commandProvider: { commands[$0] }
        )

        #expect(ctx == WarpProcessResolver.PaneContext(shellPID: 500, terminalServerPID: 200))
    }

    @Test
    func resolveReturnsNilWhenRunningOutsideWarp() {
        // Simulates a Ghostty-hosted claude: parent chain never reaches
        // a Warp terminal-server, just terminates at launchd.
        let parents: [pid_t: pid_t] = [
            900: 500,
            500: 150,
            150: 1,
        ]
        let commands: [pid_t: String] = [
            900: "claude --dangerously-skip-permissions",
            500: "-zsh",
            150: "/Applications/Ghostty.app/Contents/MacOS/ghostty",
            1: "launchd",
        ]

        let ctx = WarpProcessResolver.resolvePaneContext(
            startingFrom: 900,
            parentPIDProvider: { parents[$0] },
            commandProvider: { commands[$0] }
        )

        #expect(ctx == nil)
    }

    @Test
    func resolveCapsWalkDepthToPreventInfiniteLoops() {
        // Simulates a pathological chain that never terminates. The
        // walker must give up via its depth cap rather than loop
        // forever. Use a cycle: 100 → 200 → 100.
        let parents: [pid_t: pid_t] = [100: 200, 200: 100]
        let commands: [pid_t: String] = [:]  // no Warp terminal-server anywhere

        let ctx = WarpProcessResolver.resolvePaneContext(
            startingFrom: 100,
            parentPIDProvider: { parents[$0] },
            commandProvider: { commands[$0] }
        )

        #expect(ctx == nil)
    }

    @Test
    func isWarpTerminalServerMatchesStableBuild() {
        #expect(WarpProcessResolver.isWarpTerminalServer(
            command: "/Applications/Warp.app/Contents/MacOS/stable terminal-server --parent-pid=8347"
        ))
    }

    @Test
    func isWarpTerminalServerIsCaseInsensitive() {
        // Real `ps` output is lowercase but documented behavior should
        // not depend on case — pin the case-insensitive match so a
        // future Warp version that capitalizes `Warp.app` differently
        // doesn't silently break the resolver.
        #expect(WarpProcessResolver.isWarpTerminalServer(
            command: "/Applications/WARP.APP/Contents/MacOS/stable TERMINAL-SERVER --parent-pid=1"
        ))
    }

    @Test
    func isWarpTerminalServerRejectsMainWarpProcess() {
        // Warp's main GUI process runs the same binary but without the
        // `terminal-server` subcommand. The walker must not treat it as
        // the pane-spawning terminal-server, otherwise the shellPID
        // would point one level too high in the tree.
        #expect(!WarpProcessResolver.isWarpTerminalServer(
            command: "/Applications/Warp.app/Contents/MacOS/stable"
        ))
    }

    @Test
    func isWarpTerminalServerRejectsUnrelatedProcess() {
        #expect(!WarpProcessResolver.isWarpTerminalServer(
            command: "/Applications/Ghostty.app/Contents/MacOS/ghostty"
        ))
    }

    @Test
    func resolveStopsAtMainWarpAncestorWithoutReportingIt() {
        // When the chain reaches Warp's main process (which is NOT a
        // terminal-server), the walker should keep climbing. If the
        // next parent IS launchd, it should give up with nil — we
        // should never report "Warp main" as the terminal-server.
        let parents: [pid_t: pid_t] = [
            900: 500,
            500: 8347,     // Warp main
            8347: 1,       // launchd
        ]
        let commands: [pid_t: String] = [
            900: "claude",
            500: "-zsh",
            8347: "/Applications/Warp.app/Contents/MacOS/stable",  // main, not terminal-server
            1: "launchd",
        ]

        let ctx = WarpProcessResolver.resolvePaneContext(
            startingFrom: 900,
            parentPIDProvider: { parents[$0] },
            commandProvider: { commands[$0] }
        )

        #expect(ctx == nil)
    }
}
