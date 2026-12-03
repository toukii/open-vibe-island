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
import WatchConnectivity
import os

final class WatchConnectivityManager: NSObject, @unchecked Sendable {
    static let shared = WatchConnectivityManager()

    private static let logger = Logger(subsystem: "app.openisland.mobile", category: "WatchConnectivity")

    /// Called when Watch sends back a resolution decision (requestID, action).
    var onResolution: ((String, String) -> Void)?

    private let session: WCSession

    private override init() {
        self.session = WCSession.default
        super.init()
    }

    func activate() {
        guard WCSession.isSupported() else {
            Self.logger.warning("WatchConnectivity not supported on this device")
            return
        }
        session.delegate = self
        session.activate()
        Self.logger.info("WCSession activation requested")
    }

    func sendEvent(_ message: WatchMessage) {
        guard session.activationState == .activated else {
            Self.logger.warning("WCSession not activated, dropping message")
            return
        }

        guard session.isPaired else {
            Self.logger.debug("No paired Watch, dropping message")
            return
        }

        let payload: [String: Any]
        do {
            let data = try JSONEncoder().encode(message)
            payload = ["payload": data]
        } catch {
            Self.logger.error("Failed to encode WatchMessage: \(error.localizedDescription)")
            return
        }

        // Always try sendMessage first (isReachable can be stale), fallback to transferUserInfo
        session.sendMessage(payload, replyHandler: { [weak self] reply in
            Self.logger.debug("Watch replied to message")
            self?.handleIncomingMessage(reply)
        }, errorHandler: { error in
            Self.logger.info("sendMessage failed, queuing via transferUserInfo: \(error.localizedDescription)")
            self.session.transferUserInfo(payload)
        })
    }
}

// MARK: - WCSessionDelegate

extension WatchConnectivityManager: WCSessionDelegate {
    func session(_ session: WCSession, activationDidCompleteWith activationState: WCSessionActivationState, error: (any Error)?) {
        if let error {
            Self.logger.error("WCSession activation failed: \(error.localizedDescription)")
        } else {
            Self.logger.info("WCSession activated: \(activationState.rawValue)")
        }
    }

    func sessionDidBecomeInactive(_ session: WCSession) {
        Self.logger.info("WCSession became inactive")
    }

    func sessionDidDeactivate(_ session: WCSession) {
        Self.logger.info("WCSession deactivated, reactivating")
        session.activate()
    }

    func session(_ session: WCSession, didReceiveMessage message: [String: Any]) {
        handleIncomingMessage(message)
    }

    func session(_ session: WCSession, didReceiveMessage message: [String: Any], replyHandler: @escaping ([String: Any]) -> Void) {
        handleIncomingMessage(message)
        replyHandler(["status": "ok"])
    }

    func session(_ session: WCSession, didReceiveUserInfo userInfo: [String: Any] = [:]) {
        handleIncomingMessage(userInfo)
    }

    private func handleIncomingMessage(_ message: [String: Any]) {
        guard let data = message["payload"] as? Data else {
            Self.logger.warning("Received message without payload")
            return
        }

        do {
            let response = try JSONDecoder().decode(WatchResponse.self, from: data)
            switch response {
            case let .resolution(requestID, action):
                Self.logger.info("Watch resolution: \(requestID) -> \(action)")
                onResolution?(requestID, action)
            }
        } catch {
            Self.logger.error("Failed to decode WatchResponse: \(error.localizedDescription)")
        }
    }
}
