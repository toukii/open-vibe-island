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

/// App-level resource bundle accessor that searches both Contents/Resources/
/// (signed .app bundles) and the .app root (SPM default / dev builds).
///
/// SPM's auto-generated `Bundle.module` only searches the .app root, which
/// breaks code signing (macOS rejects "unsealed contents" at the bundle root).
/// Use `Bundle.appResources` instead of `Bundle.module` throughout the app.
enum ResourceBundle {
    static let bundle: Bundle = {
        let bundleName = "OpenIsland_OpenIslandApp"

        let candidates = [
            // Signed .app: Contents/Resources/
            Bundle.main.resourceURL,
            // SPM default / dev builds: .app root
            Bundle.main.bundleURL,
        ]

        for candidate in candidates {
            if let url = candidate?.appendingPathComponent(bundleName + ".bundle"),
               let bundle = Bundle(url: url)
            {
                return bundle
            }
        }

        // Last resort: SPM's generated accessor (works in dev via hardcoded .build/ path)
        return .module
    }()
}

extension Bundle {
    /// Use this instead of `Bundle.module` for resource lookups.
    static var appResources: Bundle { ResourceBundle.bundle }
}
