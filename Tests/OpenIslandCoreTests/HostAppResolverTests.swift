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

struct HostAppResolverTests {
    @Test
    func resolvesOutermostBundleForNestedHelpers() {
        #expect(HostAppResolver.outermostAppBundle(containing: "/Applications/Superset.app/Contents/MacOS/Superset")?.path == "/Applications/Superset.app")
        #expect(HostAppResolver.outermostAppBundle(
            containing: "/Applications/Yab.app/Contents/Frameworks/Yab Helper.app/Contents/MacOS/Yab Helper"
        )?.path == "/Applications/Yab.app")
        #expect(HostAppResolver.outermostAppBundle(containing: "/opt/homebrew/bin/fish") == nil)
        #expect(HostAppResolver.outermostAppBundle(containing: "/Users/u/project.app/bin/runner") == nil)
        #expect(HostAppResolver.outermostAppBundle(containing: "/Applications/Codex.app/Contents/Resources/codex") == nil)
    }

    @Test
    func appNamePrefersInfoPlistOverBundleFolderName() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let bundle = root.appendingPathComponent("yab.app")
        try FileManager.default.createDirectory(at: bundle.appendingPathComponent("Contents"), withIntermediateDirectories: true)

        #expect(HostAppResolver.appName(for: bundle) == "yab")

        try (["CFBundleName": "Yab"] as NSDictionary).write(to: bundle.appendingPathComponent("Contents/Info.plist"))
        #expect(HostAppResolver.appName(for: bundle) == "Yab")
    }
}
