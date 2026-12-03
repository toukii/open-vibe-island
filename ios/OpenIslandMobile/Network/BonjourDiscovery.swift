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
import Network
import os

/// Discovered Mac running Open Island.
struct DiscoveredMac: Identifiable, Hashable {
    let id: String          // NWBrowser.Result identifier
    let name: String        // Human-readable Mac name from Bonjour TXT or service name
    let endpoint: NWEndpoint

    func hash(into hasher: inout Hasher) {
        hasher.combine(id)
    }

    static func == (lhs: DiscoveredMac, rhs: DiscoveredMac) -> Bool {
        lhs.id == rhs.id
    }
}

/// Uses NWBrowser to discover macOS instances advertising `_openisland._tcp`.
@MainActor
final class BonjourDiscovery: ObservableObject {
    private static let logger = Logger(subsystem: "app.openisland.mobile", category: "BonjourDiscovery")
    private static let serviceType = "_openisland._tcp"

    @Published private(set) var discoveredMacs: [DiscoveredMac] = []
    @Published private(set) var isSearching = false

    private var browser: NWBrowser?

    func startBrowsing() {
        stopBrowsing()

        let params = NWParameters()
        params.includePeerToPeer = true

        let browser = NWBrowser(for: .bonjour(type: Self.serviceType, domain: nil), using: params)

        browser.stateUpdateHandler = { [weak self] state in
            Task { @MainActor [weak self] in
                switch state {
                case .ready:
                    self?.isSearching = true
                    Self.logger.info("Bonjour browser ready")
                case let .failed(error):
                    Self.logger.error("Bonjour browser failed: \(error.localizedDescription)")
                    self?.isSearching = false
                case .cancelled:
                    self?.isSearching = false
                default:
                    break
                }
            }
        }

        browser.browseResultsChangedHandler = { [weak self] results, _ in
            Task { @MainActor [weak self] in
                self?.updateDiscoveredMacs(from: results)
            }
        }

        browser.start(queue: .main)
        self.browser = browser
    }

    func stopBrowsing() {
        browser?.cancel()
        browser = nil
        isSearching = false
        discoveredMacs = []
    }

    // MARK: - Private

    private func updateDiscoveredMacs(from results: Set<NWBrowser.Result>) {
        discoveredMacs = results.compactMap { result in
            let name: String
            let id: String

            switch result.endpoint {
            case let .service(serviceName, serviceType, domain, _):
                name = serviceName
                // Use full service identity to avoid collisions when multiple Macs share a name
                id = "\(serviceName).\(serviceType).\(domain ?? "local")"
            default:
                name = "Unknown Mac"
                id = "\(result.endpoint)"
            }

            return DiscoveredMac(id: id, name: name, endpoint: result.endpoint)
        }

        Self.logger.info("Discovered \(self.discoveredMacs.count) Mac(s)")
    }
}
