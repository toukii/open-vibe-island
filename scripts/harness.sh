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

if (( $# == 0 )); then
    steps=(docs test build)
else
    steps=("$@")
fi

run_step() {
    local step="$1"

    case "$step" in
        docs)
            echo "==> docs"
            zsh "$repo_root/scripts/check-docs.sh"
            ;;
        test)
            echo "==> test"
            zsh "$repo_root/scripts/test-clt.sh"
            ;;
        lint)
            echo "==> lint"
            zsh "$repo_root/scripts/lint-strings.sh"
            ;;
        build)
            echo "==> build"
            swift build
            ;;
        smoke)
            echo "==> smoke"
            zsh "$repo_root/scripts/smoke-dev-app.sh"
            ;;
        smoke-all)
            echo "==> smoke-all"
            zsh "$repo_root/scripts/smoke-all-scenarios.sh"
            ;;
        ci)
            run_step lint
            run_step docs
            run_step test
            run_step build
            ;;
        all)
            run_step docs
            run_step test
            run_step build
            run_step smoke-all
            ;;
        *)
            echo "usage: scripts/harness.sh [docs|test|build|smoke|smoke-all|ci|all] ..." >&2
            exit 64
            ;;
    esac
}

for step in "${steps[@]}"; do
    run_step "$step"
done
