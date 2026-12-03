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

/// Centralizes the per-process hook skip environment contract.
/// 集中管理“单次子进程跳过 hook”的环境变量协议。
public enum HookSkipConfiguration {
    /// Preferred Open Island environment key for disabling hooks in this process.
    /// Open Island 推荐使用的当前进程 hook 跳过开关。
    public static let openIslandSkipKey = "OPEN_ISLAND_SKIP_HOOKS"
    /// Compatibility alias used by existing Vibe Island integrations.
    /// 兼容已有 Vibe Island 集成使用的旧开关。
    public static let legacyVibeIslandSkipKey = "VIBE_ISLAND_SKIP"

    /// Returns true when the provided environment explicitly requests hook no-op mode.
    /// 当传入环境显式要求跳过 hook 时返回 true。
    public static func shouldSkipHooks(environment: [String: String]) -> Bool {
        isTruthy(environment[openIslandSkipKey])
            || isTruthy(environment[legacyVibeIslandSkipKey])
    }

    /// Interprets common shell-friendly truthy values and treats everything else as false.
    /// 只接受常见 shell 友好的真值，其它值都按 false 处理。
    private static func isTruthy(_ value: String?) -> Bool {
        guard let value else { return false }
        switch value.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "1", "true", "yes", "on":
            return true
        default:
            return false
        }
    }
}
