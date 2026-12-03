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
import WatchKit
import UserNotifications

@main
struct OpenIslandWatchApp: App {
    @WKApplicationDelegateAdaptor(AppDelegate.self) var appDelegate

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environmentObject(WatchSessionManager.shared)
        }
    }
}

final class AppDelegate: NSObject, WKApplicationDelegate {
    func applicationDidFinishLaunching() {
        WatchSessionManager.shared.activate()
        registerNotifications()
    }

    private func registerNotifications() {
        let center = UNUserNotificationCenter.current()
        center.requestAuthorization(options: [.alert, .sound, .badge]) { granted, error in
            if let error {
                print("Watch notification auth error: \(error)")
            }
        }

        // Permission request category: Allow + Deny
        let allowAction = UNNotificationAction(identifier: "ALLOW", title: "Allow", options: [.foreground])
        let denyAction = UNNotificationAction(identifier: "DENY", title: "Deny", options: [.destructive])
        let permissionCategory = UNNotificationCategory(
            identifier: "PERMISSION_REQUEST",
            actions: [allowAction, denyAction],
            intentIdentifiers: []
        )

        // Question category: handled dynamically, just register a base
        let questionCategory = UNNotificationCategory(
            identifier: "QUESTION",
            actions: [],
            intentIdentifiers: []
        )

        // Completion: no actions
        let completionCategory = UNNotificationCategory(
            identifier: "SESSION_COMPLETED",
            actions: [],
            intentIdentifiers: []
        )

        center.setNotificationCategories([permissionCategory, questionCategory, completionCategory])
        center.delegate = WatchSessionManager.shared
    }
}
