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

struct HermesHookInstallationManagerTests {
    private func makeTemporaryDirectory() throws -> URL {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("hermes-hook-manager-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    @Test
    func uninstallRemovesConfigFileThatOnlyHeldManagedHooks() throws {
        let hermesDirectory = try makeTemporaryDirectory()
        defer { try? FileManager.default.removeItem(at: hermesDirectory) }

        let managedBinaryURL = hermesDirectory
            .appendingPathComponent("bin", isDirectory: true)
            .appendingPathComponent(ManagedHooksBinary.binaryName)
        try FileManager.default.createDirectory(
            at: managedBinaryURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try Data("#!/bin/sh\nexit 0\n".utf8).write(to: managedBinaryURL)
        try FileManager.default.setAttributes(
            [.posixPermissions: 0o755],
            ofItemAtPath: managedBinaryURL.path
        )

        let manager = HermesHookInstallationManager(
            hermesDirectory: hermesDirectory,
            managedHooksBinaryURL: managedBinaryURL
        )

        try manager.install(hooksBinaryURL: managedBinaryURL)

        let configURL = hermesDirectory.appendingPathComponent("config.yaml")
        #expect(FileManager.default.fileExists(atPath: configURL.path))
        #expect(try manager.status().managedHooksPresent)

        let status = try manager.uninstall()

        // The config held nothing but the managed hooks block, so uninstall
        // has to delete it — leaving the file behind would keep reporting the
        // hooks as installed after the manifest is gone.
        #expect(!status.managedHooksPresent)
        #expect(!FileManager.default.fileExists(atPath: configURL.path))
    }
}
