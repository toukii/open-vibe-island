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

struct OpenCodePluginInstallationManagerTests {
    @Test
    func statusDetectsOutdatedManagedPlugin() throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }

        let manager = OpenCodePluginInstallationManager(openCodeConfigDirectory: directory)
        let currentPlugin = Data("current plugin".utf8)
        let installed = try manager.install(pluginSourceData: currentPlugin)

        #expect(installed.isCurrent)

        let updatedPlugin = Data("updated plugin".utf8)
        let outdated = try manager.status(expectedPluginData: updatedPlugin)

        #expect(outdated.isInstalled)
        #expect(!outdated.isCurrent)
    }

    @Test
    func statusDoesNotAssumePluginIsCurrentWithoutExpectedData() throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }

        let manager = OpenCodePluginInstallationManager(openCodeConfigDirectory: directory)
        _ = try manager.install(pluginSourceData: Data("plugin".utf8))

        #expect(!(try manager.status()).isCurrent)
    }
}
