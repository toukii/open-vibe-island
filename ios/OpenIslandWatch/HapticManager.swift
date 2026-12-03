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

import WatchKit

enum HapticManager {
    static func play(for message: WatchMessage) {
        switch message {
        case .permissionRequest:
            WKInterfaceDevice.current().play(.notification)
        case .question:
            WKInterfaceDevice.current().play(.directionUp)
        case .sessionCompleted:
            WKInterfaceDevice.current().play(.success)
        case .resolved:
            break
        }
    }

    static func playConfirmation() {
        WKInterfaceDevice.current().play(.click)
    }
}
