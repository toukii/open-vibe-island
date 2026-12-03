#!/bin/zsh
# This file is part of Open Island - native macOS companion for AI
# coding agents.
# Project: https://github.com/Octane0411/open-vibe-island
#
# Copyright (C) 2026 Octane0411 and Open Island contributors.
# Part of the toukii fork (https://github.com/toukii/open-vibe-island), which contains substantial modifications since 2026-12-01.
#
# This program is free software: you can redistribute it and/or modify it
# under the terms of the GNU General Public License as published by the
# Free Software Foundation, version 3 of the License.
#
# This program is distributed in the hope that it will be useful, but
# WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU
# General Public License for more details.
#
# You should have received a copy of the GNU General Public License along
# with this program. If not, see <https://www.gnu.org/licenses/>.
#
# SPDX-License-Identifier: GPL-3.0


# Runs the test suite with Swift Testing on Command Line Tools-only setups,
# where plain `swift test` fails with "no such module 'Testing'". Full Xcode
# toolchains provide Testing natively, so they use plain `swift test`.

set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
developer_dir="$(xcode-select -p 2>/dev/null || true)"
testing_frameworks="$developer_dir/Library/Developer/Frameworks"

cd "$repo_root"

if [[ -z "$developer_dir" || ! -d "$testing_frameworks/Testing.framework" ]]; then
    # Xcode toolchains bundle Swift Testing into the toolchain itself.
    exec swift test "$@"
fi

swift test \
    --enable-swift-testing \
    -Xswiftc -F \
    -Xswiftc "$testing_frameworks" \
    -Xlinker "-F$testing_frameworks" \
    -Xlinker -rpath \
    -Xlinker "$testing_frameworks" \
    -Xlinker -rpath \
    -Xlinker "$developer_dir/Library/Developer/usr/lib" \
    "$@"
