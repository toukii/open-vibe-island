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

/// Guardian review rollouts are internal Codex work, not conversations. Match
/// explicit metadata rather than the word "compact", which is valid user work.
public enum CodexInternalSessionFilter {
    static func isInternalReview(metadata: [String: Any]) -> Bool {
        if metadata["thread_source"] as? String == "guardian_review" { return true }
        let source = metadata["source"] as? [String: Any]
        let subagent = source?["subagent"] as? [String: Any]
        return subagent?["other"] as? String == "guardian"
    }

    public static func isInternalReview(transcriptPath: String?) -> Bool {
        guard let transcriptPath,
              let handle = FileHandle(forReadingAtPath: transcriptPath) else { return false }
        defer { try? handle.close() }
        // session_meta is the first record. Bound reads even for large histories;
        // missing, incomplete or unfamiliar metadata must preserve the session.
        guard let data = try? handle.read(upToCount: 256 * 1_024),
              let line = data.split(separator: 10, maxSplits: 1).first,
              let object = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any],
              object["type"] as? String == "session_meta",
              let payload = object["payload"] as? [String: Any] else { return false }
        return isInternalReview(metadata: payload)
    }
}
