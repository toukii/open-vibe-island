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

struct KimiHooksTests {
    @Test
    func installIntoEmptyConfigEmitsAllManagedBlocks() {
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let mutation = KimiHookInstaller.installConfigTOML(
            existingContents: nil,
            hookCommand: command
        )

        #expect(mutation.changed)
        #expect(mutation.managedHooksPresent)
        let contents = try! #require(mutation.contents)

        for event in ["SessionStart", "UserPromptSubmit", "Stop", "Notification", "PreToolUse", "PostToolUse"] {
            #expect(contents.contains("event = \"\(event)\""))
        }

        #expect(contents.contains(KimiHookInstaller.markerComment))
        #expect(contents.contains("--source kimi"))
        #expect(contents.contains("timeout = \(KimiHookInstaller.managedTimeout)"))
    }

    @Test
    func installPreservesUnrelatedUserHooks() {
        let userToml = """
        default_model = "kimi-for-coding"

        [[hooks]]
        event = "PostToolUse"
        matcher = "WriteFile"
        command = "prettier --write"

        """
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let mutation = KimiHookInstaller.installConfigTOML(
            existingContents: userToml,
            hookCommand: command
        )

        let contents = try! #require(mutation.contents)
        #expect(contents.contains("prettier --write"))
        #expect(contents.contains("default_model = \"kimi-for-coding\""))
        #expect(contents.contains(KimiHookInstaller.markerComment))
    }

    @Test
    func installRemovesEmptyTopLevelHooksArrayPlaceholder() {
        let userToml = """
        default_model = "kimi-code/kimi-for-coding"
        default_thinking = true
        hooks = [] # Kimi may seed this placeholder

        [models."kimi-code/kimi-for-coding"]
        provider = "managed:kimi-code"

        [[hooks]]
        event = "PostToolUse"
        command = "user-hook"

        """
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let mutation = KimiHookInstaller.installConfigTOML(
            existingContents: userToml,
            hookCommand: command
        )

        let contents = try! #require(mutation.contents)
        #expect(contents.contains("hooks = []") == false)
        #expect(contents.contains("[models.\"kimi-code/kimi-for-coding\"]"))
        #expect(contents.contains("command = \"user-hook\""))
        #expect(contents.contains("event = \"SessionStart\""))
    }

    @Test
    func installKeepsNonTopLevelHooksArrayAssignments() {
        let userToml = """
        [harness]
        hooks = []
        embedded = true

        """
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let mutation = KimiHookInstaller.installConfigTOML(
            existingContents: userToml,
            hookCommand: command
        )

        let contents = try! #require(mutation.contents)
        #expect(contents.contains("[harness]\nhooks = []\nembedded = true"))
        #expect(contents.contains("event = \"SessionStart\""))
    }

    @Test
    func installRemovesSpacedEmptyTopLevelHooksArrayPlaceholder() {
        let userToml = """
        default_model = "kimi-code/kimi-for-coding"
        hooks = [ ] # Kimi may seed this placeholder

        """
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let mutation = KimiHookInstaller.installConfigTOML(
            existingContents: userToml,
            hookCommand: command
        )

        let contents = try! #require(mutation.contents)
        #expect(contents.contains("hooks = [ ] # Kimi may seed this placeholder") == false)
        #expect(contents.contains("event = \"SessionStart\""))
    }

    @Test
    func installKeepsHooksArrayAfterCommentedTableHeader() {
        let userToml = """
        [harness] # user-owned table
        hooks = [ ]
        embedded = true

        """
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let mutation = KimiHookInstaller.installConfigTOML(
            existingContents: userToml,
            hookCommand: command
        )

        let contents = try! #require(mutation.contents)
        #expect(contents.contains("[harness] # user-owned table\nhooks = [ ]\nembedded = true"))
        #expect(contents.contains("event = \"SessionStart\""))
    }

    @Test
    func installKeepsHooksTextInsideMultilineStrings() {
        let userToml = #"""
        basic_message = """
        hooks = []
        """
        literal_message = '''
        hooks = [ ]
        '''
        hooks = [ ] # actual placeholder

        """#
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let mutation = KimiHookInstaller.installConfigTOML(
            existingContents: userToml,
            hookCommand: command
        )

        let contents = try! #require(mutation.contents)
        #expect(contents.contains("hooks = [ ] # actual placeholder") == false)
        #expect(contents.contains(#"""
        basic_message = """
        hooks = []
        """
        """#))
        #expect(contents.contains("literal_message = '''\nhooks = [ ]\n'''"))
    }

    @Test
    func installKeepsNonEmptyTopLevelHooksArrayWithStrings() {
        let userToml = #"""
        default_model = "kimi-code/kimi-for-coding"
        hooks = ["user-hook"]

        """#
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let mutation = KimiHookInstaller.installConfigTOML(
            existingContents: userToml,
            hookCommand: command
        )

        let contents = try! #require(mutation.contents)
        #expect(contents.contains(#"hooks = ["user-hook"]"#))
        #expect(contents.contains("event = \"SessionStart\""))
    }

    @Test
    func installRemovesEmptyTopLevelHooksArrayFromCRLFConfig() {
        let userToml = "default_model = \"kimi-code/kimi-for-coding\"\r\nhooks = []\r\n"
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let mutation = KimiHookInstaller.installConfigTOML(
            existingContents: userToml,
            hookCommand: command
        )

        let contents = try! #require(mutation.contents)
        #expect(contents.contains("hooks = []") == false)
        #expect(contents.contains("event = \"SessionStart\""))
    }

    @Test
    func reinstallIsIdempotent() {
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let firstInstall = KimiHookInstaller.installConfigTOML(
            existingContents: nil,
            hookCommand: command
        )
        let secondInstall = KimiHookInstaller.installConfigTOML(
            existingContents: firstInstall.contents,
            hookCommand: command
        )

        #expect(secondInstall.contents == firstInstall.contents)
        #expect(secondInstall.changed == false)
    }

    @Test
    func uninstallRemovesManagedBlocksAndKeepsUserHooks() {
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let userToml = """
        default_model = "kimi-for-coding"

        [[hooks]]
        event = "PostToolUse"
        matcher = "WriteFile"
        command = "prettier --write"

        """
        let installed = KimiHookInstaller.installConfigTOML(
            existingContents: userToml,
            hookCommand: command
        )

        let uninstall = KimiHookInstaller.uninstallConfigTOML(
            existingContents: installed.contents,
            managedCommand: command
        )

        #expect(uninstall.changed)
        let remaining = try! #require(uninstall.contents)
        #expect(remaining.contains("prettier --write"))
        #expect(remaining.contains("default_model"))
        #expect(remaining.contains(KimiHookInstaller.markerComment) == false)
        #expect(remaining.contains("--source kimi") == false)
    }

    @Test
    func uninstallHandlesEmptyInputGracefully() {
        let emptyMutation = KimiHookInstaller.uninstallConfigTOML(
            existingContents: nil,
            managedCommand: nil
        )
        #expect(emptyMutation.contents == nil)
        #expect(emptyMutation.changed == false)

        let blankMutation = KimiHookInstaller.uninstallConfigTOML(
            existingContents: "",
            managedCommand: "anything"
        )
        #expect(blankMutation.contents == nil)
        #expect(blankMutation.changed == false)
    }

    @Test
    func uninstallFallsBackToCommandMatchForMarkerlessEntries() {
        // Older installs (or third-party tooling mimicking our command) may lack the marker.
        // Uninstall should still clean them up when given the exact managed command.
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let legacyToml = """
        [[hooks]]
        event = "UserPromptSubmit"
        command = \(tomlQuoted(command))
        timeout = 45

        [[hooks]]
        event = "PostToolUse"
        command = "other-tool"

        """

        let mutation = KimiHookInstaller.uninstallConfigTOML(
            existingContents: legacyToml,
            managedCommand: command
        )

        #expect(mutation.changed)
        let remaining = try! #require(mutation.contents)
        #expect(remaining.contains("other-tool"))
        #expect(remaining.contains("--source kimi") == false)
    }

    @Test
    func uninstallReducesToNilWhenFileOnlyHadManagedContent() {
        let command = KimiHookInstaller.hookCommand(for: "/opt/open-island/OpenIslandHooks")
        let installed = KimiHookInstaller.installConfigTOML(
            existingContents: nil,
            hookCommand: command
        )

        let mutation = KimiHookInstaller.uninstallConfigTOML(
            existingContents: installed.contents,
            managedCommand: command
        )

        #expect(mutation.changed)
        #expect(mutation.contents == nil)
    }

    @Test
    func resolvedAgentToolMapsKimiSource() {
        var payload = ClaudeHookPayload(
            cwd: "/tmp",
            hookEventName: .sessionStart,
            sessionID: "kimi-session-1"
        )
        payload.hookSource = "kimi"

        #expect(payload.resolvedAgentTool == .kimiCLI)
    }

    // Matches the quoting KimiHookInstaller writes into config.toml so the test's
    // synthetic "legacy" entry decodes through the same path the installer uses.
    private func tomlQuoted(_ value: String) -> String {
        let escaped = value
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
        return "\"\(escaped)\""
    }
}
