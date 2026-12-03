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

# Validates all .strings files with plutil to catch syntax errors
# (unescaped quotes, bad Unicode, missing semicolons, etc.) early.

set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
failed=0

while IFS= read -r file; do
    if ! plutil -lint "$file" >/dev/null 2>&1; then
        echo "FAIL: $file"
        plutil -lint "$file" 2>&1 | sed 's/^/  /'
        failed=1
    fi
done < <(find "$repo_root/Sources" -name '*.strings' -type f)

if (( failed )); then
    echo ""
    echo "Localizable.strings validation failed. Common causes:"
    echo "  - Chinese quotes "" inside values (use「」or \\\" instead)"
    echo "  - Missing semicolons at end of lines"
    echo "  - Unescaped backslashes or special characters"
    exit 1
fi

echo "All .strings files passed validation."
