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
import Testing
@testable import OpenIslandCore

struct HexEscapedUTF8Tests {
    @Test
    func decodesPythonStyleUTF8PathSegment() {
        // UTF-8 for 診療報酬AI研究所
        let escaped =
            #"\xe8\xa8\xba\xe7\x99\x82\xe5\xa0\xb1\xe9\x85\xacAI\xe7\xa0\x94\xe7\xa9\xb6\xe6\x89\x80"#
        #expect(HexEscapedUTF8.decodeIfNeeded(escaped) == "診療報酬AI研究所")
    }

    @Test
    func decodesEscapedSegmentInsideAbsolutePath() {
        let escaped =
            #"/Users/me/Library/CloudStorage/Drive/\xe8\xa8\xba\xe7\x99\x82\xe5\xa0\xb1\xe9\x85\xacAI\xe7\xa0\x94\xe7\xa9\xb6\xe6\x89\x80"#
        #expect(
            HexEscapedUTF8.decodeIfNeeded(escaped)
                == "/Users/me/Library/CloudStorage/Drive/診療報酬AI研究所"
        )
    }

    @Test
    func stripsPythonBytesLiteralWrapper() {
        let wrapped =
            #"b'\xe8\xa8\xba\xe7\x99\x82\xe5\xa0\xb1\xe9\x85\xacAI\xe7\xa0\x94\xe7\xa9\xb6\xe6\x89\x80'"#
        #expect(HexEscapedUTF8.decodeIfNeeded(wrapped) == "診療報酬AI研究所")
    }

    @Test
    func leavesNormalPathsUnchanged() {
        let path = "/Users/me/Documents/open-island"
        #expect(HexEscapedUTF8.decodeIfNeeded(path) == path)
        #expect(HexEscapedUTF8.decodeIfNeeded("診療報酬") == "診療報酬")
    }

    @Test
    func workspaceNameUsesDecodedLastComponent() {
        let cwd =
            #"/Users/me/Drive/\xe8\xa8\xba\xe7\x99\x82\xe5\xa0\xb1\xe9\x85\xacAI\xe7\xa0\x94\xe7\xa9\xb6\xe6\x89\x80"#
        #expect(WorkspaceNameResolver.workspaceName(for: cwd) == "診療報酬AI研究所")
    }
}
