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
import os

/// Parses and delivers Server-Sent Events from the macOS WatchHTTPEndpoint.
final class SSEClient: NSObject, @unchecked Sendable {
    private static let logger = Logger(subsystem: "app.openisland.mobile", category: "SSEClient")

    private let baseURL: URL
    private let token: String
    private var task: URLSessionDataTask?
    private var session: URLSession?
    private var buffer = ""

    /// Called on main queue when an SSE event is received.
    var onEvent: (@MainActor (String, Data) -> Void)?

    /// Called on main queue when the connection is lost.
    var onDisconnect: (@MainActor () -> Void)?

    /// Called on main queue when a 401 Unauthorized response is received.
    var onUnauthorized: (@MainActor () -> Void)?

    init(baseURL: URL, token: String) {
        self.baseURL = baseURL
        self.token = token
        super.init()
    }

    func connect() {
        disconnect()

        let config = URLSessionConfiguration.default
        config.timeoutIntervalForRequest = .infinity
        config.timeoutIntervalForResource = .infinity

        let urlSession = URLSession(configuration: config, delegate: self, delegateQueue: nil)
        self.session = urlSession

        var request = URLRequest(url: baseURL.appendingPathComponent("events"))
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("text/event-stream", forHTTPHeaderField: "Accept")

        let task = urlSession.dataTask(with: request)
        self.task = task
        task.resume()

        Self.logger.info("SSE connecting to \(self.baseURL.absoluteString)/events")
    }

    func disconnect() {
        task?.cancel()
        task = nil
        session?.invalidateAndCancel()
        session = nil
        buffer = ""
    }

    // MARK: - SSE Parsing

    private func processBuffer() {
        // SSE format: "event: <type>\ndata: <json>\n\n"
        while let range = buffer.range(of: "\n\n") {
            let block = String(buffer[buffer.startIndex..<range.lowerBound])
            buffer = String(buffer[range.upperBound...])

            parseSSEBlock(block)
        }
    }

    private func parseSSEBlock(_ block: String) {
        var eventType: String?
        var dataLines: [String] = []

        for line in block.components(separatedBy: "\n") {
            if line.hasPrefix("event: ") {
                eventType = String(line.dropFirst("event: ".count))
            } else if line.hasPrefix("data: ") {
                dataLines.append(String(line.dropFirst("data: ".count)))
            } else if line == "data" {
                // Bare "data" field per SSE spec = empty line in payload
                dataLines.append("")
            } else if line.hasPrefix(":") {
                // Comment line (keepalive), ignore
                continue
            }
        }

        guard let eventType, !dataLines.isEmpty else {
            return
        }

        // SSE spec: multiple data lines are joined with "\n"
        let dataString = dataLines.joined(separator: "\n")
        guard let data = dataString.data(using: .utf8) else {
            return
        }

        Self.logger.info("SSE received event: \(eventType)")

        let handler = self.onEvent
        Task { @MainActor in
            handler?(eventType, data)
        }
    }
}

// MARK: - URLSessionDataDelegate

extension SSEClient: URLSessionDataDelegate {
    func urlSession(
        _ session: URLSession,
        dataTask: URLSessionDataTask,
        didReceive response: URLResponse,
        completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
    ) {
        if let httpResponse = response as? HTTPURLResponse, httpResponse.statusCode == 401 {
            Self.logger.warning("SSE received 401 Unauthorized")
            let handler = self.onUnauthorized
            Task { @MainActor in
                handler?()
            }
            completionHandler(.cancel)
            return
        }
        completionHandler(.allow)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard let text = String(data: data, encoding: .utf8) else { return }
        buffer += text
        processBuffer()
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        if let error {
            Self.logger.warning("SSE connection ended: \(error.localizedDescription)")
        } else {
            Self.logger.info("SSE connection completed")
        }

        let handler = self.onDisconnect
        Task { @MainActor in
            handler?()
        }
    }
}
