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

public struct PiTrackedSessionRecord: Equatable, Codable, Sendable {
    public var sessionID: String
    public var title: String
    public var tool: AgentTool
    public var origin: SessionOrigin?
    public var attachmentState: SessionAttachmentState
    public var summary: String
    public var phase: SessionPhase
    public var updatedAt: Date
    public var firstSeenAt: Date?
    public var jumpTarget: JumpTarget?
    public var piMetadata: PiSessionMetadata?

    public init(session: AgentSession) {
        sessionID = session.id
        title = session.title
        tool = session.tool
        origin = session.origin
        attachmentState = session.attachmentState
        summary = session.summary
        phase = session.phase
        updatedAt = session.updatedAt
        firstSeenAt = session.firstSeenAt
        jumpTarget = session.jumpTarget
        piMetadata = session.piMetadata
    }

    public var session: AgentSession {
        AgentSession(
            id: sessionID,
            title: title,
            tool: tool,
            origin: origin,
            attachmentState: attachmentState,
            phase: phase,
            summary: summary,
            updatedAt: updatedAt,
            firstSeenAt: firstSeenAt,
            jumpTarget: jumpTarget,
            piMetadata: piMetadata
        )
    }

    public func restorableSession(at restoredAt: Date) -> AgentSession {
        var restored = session
        restored.attachmentState = .stale

        if restored.origin != .demo {
            restored.isHookManaged = true
            restored.heartbeatReconnectStartedAt = restoredAt
        }

        return restored
    }
}

public final class PiSessionRegistry: @unchecked Sendable {
    public let fileURL: URL
    private let fileManager: FileManager

    public static var defaultFileURL: URL {
        CodexSessionStore.defaultDirectoryURL.appendingPathComponent("pi-session-registry.json")
    }

    public init(
        fileURL: URL = PiSessionRegistry.defaultFileURL,
        fileManager: FileManager = .default
    ) {
        self.fileURL = fileURL
        self.fileManager = fileManager
    }

    public func load() throws -> [PiTrackedSessionRecord] {
        guard fileManager.fileExists(atPath: fileURL.path) else { return [] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try decoder.decode([PiTrackedSessionRecord].self, from: Data(contentsOf: fileURL))
    }

    public func save(_ records: [PiTrackedSessionRecord]) throws {
        try fileManager.createDirectory(
            at: fileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(records).write(to: fileURL, options: .atomic)
    }
}
