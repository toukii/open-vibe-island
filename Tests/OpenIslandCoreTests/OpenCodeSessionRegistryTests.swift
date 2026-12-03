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
import OpenIslandCore

@Suite(.serialized)
struct OpenCodeSessionRegistryTests {
    @Test
    func saveAndLoad() throws {
        let tempFileURL = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
            .appendingPathExtension("json")
        defer { try? FileManager.default.removeItem(at: tempFileURL) }

        let registry = OpenCodeSessionRegistry(fileURL: tempFileURL)
        let records = [
            OpenCodeTrackedSessionRecord(
                sessionID: "opencode-1",
                title: "Test Session",
                origin: .live,
                attachmentState: .attached,
                summary: "Testing OpenCode persistence",
                phase: .running,
                updatedAt: Date(),
                openCodeMetadata: OpenCodeSessionMetadata(
                    initialUserPrompt: "Hello",
                    model: "gpt-4"
                )
            )
        ]

        try registry.save(records)
        let loaded = try registry.load()

        #expect(loaded.count == 1)
        #expect(loaded[0].sessionID == "opencode-1")
        #expect(loaded[0].openCodeMetadata?.initialUserPrompt == "Hello")
    }

    @Test
    func loadEmpty() throws {
        let tempFileURL = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
            .appendingPathExtension("json")
        defer { try? FileManager.default.removeItem(at: tempFileURL) }

        let registry = OpenCodeSessionRegistry(fileURL: tempFileURL)
        let loaded = try registry.load()
        #expect(loaded.count == 0)
    }
}
