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

import SwiftUI

struct EventCardView: View {
    let event: PendingWatchEvent
    @EnvironmentObject var sessionManager: WatchSessionManager

    var body: some View {
        switch event.message {
        case .permissionRequest(let payload):
            permissionCard(payload)
        case .question(let payload):
            questionCard(payload)
        case .sessionCompleted(let payload):
            completionCard(payload)
        case .resolved:
            EmptyView()
        }
    }

    // MARK: - Permission Request Card

    private func permissionCard(_ payload: WatchMessage.PermissionPayload) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(payload.agentTool, systemImage: "lock.shield")
                .font(.caption2)
                .foregroundStyle(.orange)

            Text(payload.title)
                .font(.headline)

            Text(payload.summary)
                .font(.caption)
                .foregroundStyle(.secondary)

            if let dir = payload.workingDirectory {
                Text(dir)
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.head)
            }

            HStack {
                Button("Allow") {
                    sessionManager.resolve(requestID: payload.requestID, action: "allow")
                }
                .buttonStyle(.borderedProminent)
                .tint(.green)

                Button(role: .destructive) {
                    sessionManager.resolve(requestID: payload.requestID, action: "deny")
                } label: {
                    Text("Deny")
                }
                .buttonStyle(.bordered)
            }

            Text(event.receivedAt, style: .relative)
                .font(.caption2)
                .foregroundStyle(.tertiary)
        }
    }

    // MARK: - Question Card

    private func questionCard(_ payload: WatchMessage.QuestionPayload) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(payload.agentTool, systemImage: "questionmark.bubble")
                .font(.caption2)
                .foregroundStyle(.blue)

            Text(payload.title)
                .font(.headline)

            ForEach(payload.options, id: \.self) { option in
                Button(option) {
                    sessionManager.resolve(requestID: payload.requestID, action: option)
                }
                .buttonStyle(.bordered)
            }

            Text(event.receivedAt, style: .relative)
                .font(.caption2)
                .foregroundStyle(.tertiary)
        }
    }

    // MARK: - Session Completed Card

    private func completionCard(_ payload: WatchMessage.CompletionPayload) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(payload.agentTool, systemImage: "checkmark.circle.fill")
                .font(.caption2)
                .foregroundStyle(.green)

            Text(payload.summary)
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(3)

            Text(event.receivedAt, style: .relative)
                .font(.caption2)
                .foregroundStyle(.tertiary)
        }
    }
}
