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

struct SafeFileDescriptorWriterTests {
    @Test
    func writesToAvailablePipe() throws {
        let pipe = Pipe()
        let data = Data("hook diagnostic\n".utf8)

        SafeFileDescriptorWriter.write(data, to: pipe.fileHandleForWriting.fileDescriptor)
        try pipe.fileHandleForWriting.close()

        #expect(try pipe.fileHandleForReading.readToEnd() == data)
    }

    @Test
    func ignoresClosedFileDescriptor() throws {
        let pipe = Pipe()
        let fileDescriptor = pipe.fileHandleForWriting.fileDescriptor
        try pipe.fileHandleForWriting.close()

        SafeFileDescriptorWriter.write(Data("discarded".utf8), to: fileDescriptor)
    }

    @Test
    func ignoresPipeWithoutReader() throws {
        let pipe = Pipe()
        try pipe.fileHandleForReading.close()

        SafeFileDescriptorWriter.write(
            Data("discarded".utf8),
            to: pipe.fileHandleForWriting.fileDescriptor
        )
        try pipe.fileHandleForWriting.close()
    }
}
