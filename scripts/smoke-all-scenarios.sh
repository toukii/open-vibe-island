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

timestamp="$(date +%Y%m%d-%H%M%S)"
base_dir="${OPEN_ISLAND_HARNESS_ARTIFACT_DIR:-$repo_root/output/harness/smoke-all-$timestamp}"
scenarios=(closed sessionList approvalCard questionCard completionCard longCompletionCard)

mkdir -p "$base_dir"

for scenario in "${scenarios[@]}"; do
    scenario_dir="$base_dir/$scenario"
    echo "Running smoke scenario '$scenario'"
    OPEN_ISLAND_HARNESS_SCENARIO="$scenario" \
    OPEN_ISLAND_HARNESS_ARTIFACT_DIR="$scenario_dir" \
    zsh "$repo_root/scripts/smoke-dev-app.sh"
done

echo "All smoke scenarios passed"
echo "Artifacts written to $base_dir"
