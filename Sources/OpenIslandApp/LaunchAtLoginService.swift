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
import ServiceManagement

/// Wraps `SMAppService.mainApp` for registering/unregistering Open Island as a
/// login item. `SMAppService.mainApp` is authoritative — the UI reads its
/// status on demand so the toggle stays in sync with System Settings ->
/// General -> Login Items changes that happen outside the app.
@MainActor
final class LaunchAtLoginService {
    static let shared = LaunchAtLoginService()

    /// `.enabled` and `.requiresApproval` both count as "on": if the user
    /// approved, we run at login; if they haven't approved yet, the OS will
    /// prompt them and our registration persists in the meantime.
    var isEnabled: Bool {
        let status = SMAppService.mainApp.status
        return status == .enabled || status == .requiresApproval
    }

    func setEnabled(_ enabled: Bool) throws {
        let service = SMAppService.mainApp
        if enabled {
            guard !isEnabled else { return }
            try service.register()
        } else {
            let status = service.status
            guard status != .notRegistered, status != .notFound else { return }
            try service.unregister()
        }
    }
}
