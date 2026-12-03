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

/// Tri-state record of whether the user wants a given agent's hooks installed.
///
/// `untouched` is the default for a never-seen agent. Once the user makes a
/// decision — in onboarding or settings — the value becomes either
/// `installed` or `uninstalled`. The startup flow must honour `uninstalled`
/// and never silently reinstall.
public enum AgentHookIntent: String, Codable, Sendable, CaseIterable {
    case untouched
    case installed
    case uninstalled
}

/// Canonical identifier for every agent whose hooks Open Island manages.
///
/// Raw values are stable on-disk keys (used in UserDefaults); do not rename
/// existing cases without a migration.
public enum AgentIdentifier: String, Codable, Sendable, CaseIterable {
    case claudeCode
    case codex
    case cursor
    case qoder
    case qwenCode
    case factory
    case codebuddy
    case openCode
    case gemini
    case kimi
    case grok
    case pi
    case ohMyPi
    case zcode
    case hermes
    case claudeUsageBridge
}
