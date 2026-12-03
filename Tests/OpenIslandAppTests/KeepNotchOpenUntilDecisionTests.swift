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
import OpenIslandCore

@MainActor
@Suite(.serialized)
struct KeepNotchOpenUntilDecisionTests {
    init() {
        UserDefaults.standard.removeObject(forKey: "app.keepNotchOpenUntilDecision")
    }

    private static func approvalSession(
        id: String = "approval-session",
        transcriptPath: String? = nil
    ) -> AgentSession {
        AgentSession(
            id: id,
            title: "Codex · project",
            tool: .codex,
            attachmentState: .attached,
            phase: .waitingForApproval,
            summary: "Approve command",
            updatedAt: .now,
            permissionRequest: PermissionRequest(
                title: "Approve",
                summary: "Allow edit?",
                affectedPath: "/tmp/file.swift"
            ),
            claudeMetadata: transcriptPath.map { ClaudeSessionMetadata(transcriptPath: $0) }
        )
    }

    @Test
    func preferenceIsOffByDefaultSoClickOutsideStillDismisses() {
        let model = AppModel()
        #expect(model.keepNotchOpenUntilDecision == false)

        model.state = SessionState(sessions: [Self.approvalSession()])
        model.notchStatus = .opened
        model.notchOpenReason = .notification

        #expect(model.shouldBlockDismissWhileAwaitingDecision == false)
    }

    @Test
    func blocksClickOutsideDismissWhileAwaitingApprovalWhenEnabled() {
        let model = AppModel()
        model.keepNotchOpenUntilDecision = true

        model.state = SessionState(sessions: [Self.approvalSession()])
        model.notchStatus = .opened
        model.notchOpenReason = .notification

        #expect(model.shouldBlockDismissWhileAwaitingDecision == true)
    }

    @Test
    func hiddenSubagentAwaitingApprovalDoesNotPinTheIsland() {
        let model = AppModel()
        model.keepNotchOpenUntilDecision = true

        model.state = SessionState(sessions: [
            Self.approvalSession(
                id: "subagent",
                transcriptPath: "/tmp/.claude/projects/p/subagents/agent-1.jsonl"
            ),
        ])
        model.notchStatus = .opened

        #expect(model.surfacedSessions.isEmpty)
        #expect(model.shouldBlockDismissWhileAwaitingDecision == false)
    }

    @Test
    func doesNotBlockWhenPreferenceDisabled() {
        let model = AppModel()
        model.keepNotchOpenUntilDecision = false

        model.state = SessionState(sessions: [
            AgentSession(
                id: "approval-session",
                title: "Codex · project",
                tool: .codex,
                attachmentState: .attached,
                phase: .waitingForApproval,
                summary: "Approve command",
                updatedAt: .now,
                permissionRequest: PermissionRequest(
                    title: "Approve",
                    summary: "Allow edit?",
                    affectedPath: "/tmp/file.swift"
                )
            ),
        ])
        model.notchStatus = .opened

        #expect(model.shouldBlockDismissWhileAwaitingDecision == false)
    }

    @Test
    func doesNotBlockWhenOnlyRunningSessions() {
        let model = AppModel()
        model.state = SessionState(sessions: [
            AgentSession(
                id: "running",
                title: "Claude · project",
                tool: .claudeCode,
                attachmentState: .attached,
                phase: .running,
                summary: "Working",
                updatedAt: .now
            ),
        ])
        model.notchStatus = .opened

        #expect(model.shouldBlockDismissWhileAwaitingDecision == false)
    }

    @Test
    func blocksWhileAwaitingQuestionAnswerWhenEnabled() {
        let model = AppModel()
        model.keepNotchOpenUntilDecision = true
        model.state = SessionState(sessions: [
            AgentSession(
                id: "question-session",
                title: "Codex · project",
                tool: .codex,
                attachmentState: .attached,
                phase: .waitingForAnswer,
                summary: "Which env?",
                updatedAt: .now,
                questionPrompt: QuestionPrompt(
                    title: "Environment",
                    options: ["Prod", "Staging"]
                )
            ),
        ])
        model.notchStatus = .opened

        #expect(model.shouldBlockDismissWhileAwaitingDecision == true)
    }
}
