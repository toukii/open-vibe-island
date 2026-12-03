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

import Darwin
import Foundation

package enum SafeFileDescriptorWriter {
    /// Writes without allowing an unavailable pipe or descriptor to terminate the hook process.
    package static func write(_ data: Data, to fileDescriptor: Int32 = STDERR_FILENO) {
        guard fcntl(fileDescriptor, F_SETNOSIGPIPE, 1) != -1 else {
            return
        }

        data.withUnsafeBytes { buffer in
            guard let baseAddress = buffer.baseAddress else {
                return
            }

            var offset = 0
            while offset < buffer.count {
                let bytesWritten = Darwin.write(
                    fileDescriptor,
                    baseAddress.advanced(by: offset),
                    buffer.count - offset
                )

                if bytesWritten > 0 {
                    offset += bytesWritten
                } else if bytesWritten == -1, errno == EINTR {
                    continue
                } else {
                    return
                }
            }
        }
    }
}
