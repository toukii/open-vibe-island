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


set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"

required_files=(
    "README.md"
    "AGENTS.md"
    "docs/index.md"
    "docs/product.md"
    "docs/architecture.md"
    "docs/quality.md"
    "docs/worktree-workflow.md"
    "docs/exec-plans/README.md"
    "docs/references/README.md"
)

for file in "${required_files[@]}"; do
    if [[ ! -f "$file" ]]; then
        echo "missing required file: $file" >&2
        exit 1
    fi
done

while IFS= read -r file; do
    case "$file" in
        docs/review/*)
            continue
            ;;
    esac

    if ! grep -qE '^# ' "$file"; then
        echo "missing top-level heading: $file" >&2
        exit 1
    fi
done < <(find docs -name '*.md' -type f | sort)

while IFS= read -r file; do
    case "$file" in
        docs/index.md|docs/review/*|docs/exec-plans/active/*|docs/exec-plans/completed/*)
            continue
            ;;
    esac

    if ! grep -Fq "$file" docs/index.md; then
        echo "docs index is missing link to: $file" >&2
        exit 1
    fi
done < <(find docs -name '*.md' -type f | sort)

if ! grep -Fq "docs/index.md" README.md; then
    echo "README.md should link to docs/index.md" >&2
    exit 1
fi

if ! grep -Fq "scripts/harness.sh" README.md; then
    echo "README.md should mention scripts/harness.sh" >&2
    exit 1
fi

echo "docs check passed"
