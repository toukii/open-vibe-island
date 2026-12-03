// This file is part of Open Island (Linux port) - Wayland/Hyprland
// companion for AI coding agents, based on Open Island.
// Project: https://github.com/toukii/open-vibe-island
//
// Copyright (C) 2026 toukii.
// Based on Open Island by Octane0411 and contributors
// (https://github.com/Octane0411/open-vibe-island).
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

"use strict";

// Feedback round 10 — the steady-state backing contract. The expanded
// panel's ink must not depend on the per-frame morph writes: a resized
// composited layer left WebKitGTK's backing store partially unpainted on
// the real machine ("bare rows floating on the wallpaper", header gone).
// #panel-backdrop is a plain layer that is shown at the expand settle
// (the settled rect), hidden at collapse start, clamped DOWN by shrinking
// retargets and sized exactly at every settle. These tests pin that
// lifecycle without touching the round-8 settle-transfer semantics.

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { Document } = require("./dom-shim.js");

class Clock {
  constructor() {
    this.now = 0;
    this.nextID = 1;
    this.tasks = [];
  }
  setTimeout(fn, delay) {
    const task = { id: this.nextID++, at: this.now + delay, fn, cancelled: false };
    this.tasks.push(task);
    return task.id;
  }
  clearTimeout(id) {
    const task = this.tasks.find((task) => task.id === id);
    if (task) task.cancelled = true;
  }
  advance(milliseconds) {
    const target = this.now + milliseconds;
    for (;;) {
      const task = this.tasks
        .filter((task) => !task.cancelled && task.at <= target)
        .sort((left, right) => left.at - right.at)[0];
      if (!task) break;
      task.cancelled = true;
      this.now = task.at;
      task.fn();
    }
    this.now = target;
  }
}

function load() {
  const ids = [
    "island-path", "pill", "panel-surface", "panel-backdrop", "completion-surface", "completion-card",
    "panel", "sections", "overview", "panel-empty", "panel-close",
  ];
  const document = new Document(ids);
  const title = document.createElement("span");
  title.className = "panel-title";
  document.getElementById("panel").appendChild(title);
  const clock = new Clock();
  const springs = [];
  const curves = [];
  const probes = [];
  const listeners = Object.create(null);
  class Spring {
    constructor(options) {
      this.options = options;
      springs.push(this);
    }
    setTarget() {}
    stop() {}
  }
  class TimingCurve {
    constructor(options) {
      this.options = options;
      curves.push(this);
    }
    start() {}
    stop() {}
  }
  const context = {
    console,
    Date: { now: () => clock.now },
    document,
    location: { search: "" },
    setTimeout: clock.setTimeout.bind(clock),
    clearTimeout: clock.clearTimeout.bind(clock),
    OpenIslandShapes: { islandPath: () => "M0 0" },
    OpenIslandSpring: { Spring, TimingCurve },
    __TAURI__: {
      core: { invoke(name, args) { if (name === "ui_probe") probes.push(args.summary); return Promise.resolve(); } },
      event: { listen(name, callback) { listeners[name] = callback; return Promise.resolve(); } },
    },
  };
  context.window = context;
  vm.createContext(context);
  vm.runInContext(fs.readFileSync(path.join(__dirname, "../island.js"), "utf8"), context);
  return {
    context,
    document,
    clock,
    springs,
    curves,
    probes,
    emit: (name) => listeners[name]?.(),
    backdrop: document.getElementById("panel-backdrop"),
    sections: document.getElementById("sections"),
    settleLastSpring: () => springs[springs.length - 1].options.onSettle(),
    settleLastCurve: () => curves[curves.length - 1].options.onSettle(),
  };
}

function snapshot(sessionCount, now) {
  const sessions = [];
  for (let i = 0; i < sessionCount; i++) {
    sessions.push({
      id: "s" + i, tool: "claudeCode", agent: "Claude Code", brandColor: "#fff",
      phase: "running", attention: false, title: "t" + i, summary: "sum",
      updatedAtMs: now, firstSeenAtMs: now, ageSeconds: 1,
    });
  }
  return { listSessions: sessions, serverNowMs: now };
}

// Drives a full expand: content height `contentHeight` px, settle included.
function openWithContent(harness, contentHeight, now = 0) {
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, now));
  harness.sections.offsetHeight = contentHeight;
  harness.context.OpenIslandIsland.expand("test");
  harness.settleLastSpring();
  return 36 + contentHeight + 10 + 4; // the rect the morph settled on
}

test("expand settle shows the steady backdrop at the settled rect", () => {
  const harness = load();
  const settled = openWithContent(harness, 200);
  assert.ok(harness.backdrop.classList.contains("shown"), "backdrop shown after settle");
  assert.equal(harness.backdrop.style.height, settled + "px", "backdrop height = settled rect");
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
});

test("backdrop stays hidden while the expand morph is still running", () => {
  const harness = load();
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 0));
  harness.sections.offsetHeight = 200;
  harness.context.OpenIslandIsland.expand("test");
  assert.equal(harness.context.OpenIslandIsland.state(), "opening");
  assert.ok(!harness.backdrop.classList.contains("shown"), "no steady ink during the morph");
  harness.settleLastSpring();
  assert.ok(harness.backdrop.classList.contains("shown"));
});

test("collapse start hides the steady backdrop immediately", () => {
  const harness = load();
  openWithContent(harness, 200);
  harness.context.OpenIslandIsland.collapse("close-button");
  // Hidden the moment collapse starts — the morph ink (::before + SVG
  // path) takes over, and the full-rect backdrop cannot linger as a ghost
  // above the shrinking silhouette.
  assert.ok(!harness.backdrop.classList.contains("shown"), "hidden at collapse start, not at settle");
  harness.settleLastCurve();
  assert.equal(harness.context.OpenIslandIsland.state(), "closed");
  assert.ok(!harness.backdrop.classList.contains("shown"));
});

test("reversed expand (collapse mid-morph) never arms the backdrop", () => {
  const harness = load();
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 0));
  harness.sections.offsetHeight = 200;
  harness.context.OpenIslandIsland.expand("test");
  harness.context.OpenIslandIsland.collapse("close-button");
  harness.settleLastCurve();
  assert.equal(harness.context.OpenIslandIsland.state(), "closed");
  assert.ok(!harness.backdrop.classList.contains("shown"), "dropped expand settle must not show ink");
});

test("settle transfer: retarget-interrupted expand still shows the backdrop at the landed rect", () => {
  const harness = load();
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 0));
  harness.sections.offsetHeight = 120;
  harness.context.OpenIslandIsland.expand("test");
  // Taller content arrives mid-morph: the retarget cancels the expand and
  // inherits its settle (round 8) — the backdrop must appear at the rect
  // the morph actually lands on, not the interrupted expand's target.
  harness.sections.offsetHeight = 260;
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(4, 100));
  harness.settleLastSpring();
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
  assert.ok(harness.backdrop.classList.contains("shown"));
  assert.equal(harness.backdrop.style.height, (36 + 260 + 10 + 4) + "px");
});

test("shrinking retarget clamps the steady ink down immediately", () => {
  const harness = load();
  openWithContent(harness, 200);
  // Content shrinks (session removed): retarget starts, spring still
  // animating — the ink must already be retracted so it never pokes below
  // the collapsing silhouette.
  harness.sections.offsetHeight = 100;
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(1, 50));
  assert.equal(harness.backdrop.style.height, (36 + 100 + 10 + 4) + "px", "clamped down at retarget start");
  assert.ok(harness.backdrop.classList.contains("shown"));
  harness.settleLastSpring();
  assert.equal(harness.backdrop.style.height, (36 + 100 + 10 + 4) + "px");
});

test("growing retarget only extends the steady ink at its settle", () => {
  const harness = load();
  const first = openWithContent(harness, 120);
  // The morph ink covers the growth direction, so the backdrop may stay
  // behind until the retarget lands — no early full-rect poke.
  harness.sections.offsetHeight = 240;
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(3, 50));
  assert.equal(harness.backdrop.style.height, first + "px", "not extended mid-retarget");
  harness.settleLastSpring();
  assert.equal(harness.backdrop.style.height, (36 + 240 + 10 + 4) + "px", "exact height at settle");
});

test("fractional settle rects round to whole pixels", () => {
  const harness = load();
  openWithContent(harness, 200);
  // A retarget driven to a fractional height (lerp leftovers) still lands
  // an integer backing height.
  harness.sections.offsetHeight = 201.5;
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 60));
  harness.settleLastSpring();
  assert.equal(harness.backdrop.style.height, "252px");
});

test("completion surface never rides the steady backdrop", () => {
  const harness = load();
  harness.document.getElementById("completion-card").offsetHeight = 80;
  harness.context.OpenIslandIsland.presentCompletion();
  harness.settleLastSpring();
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
  assert.equal(harness.context.OpenIslandIsland.surface(), "completion");
  assert.ok(!harness.backdrop.classList.contains("shown"), "completion carries its own ink");
  harness.context.OpenIslandIsland.collapse("test");
  assert.ok(!harness.backdrop.classList.contains("shown"));
  harness.settleLastCurve();
  assert.ok(!harness.backdrop.classList.contains("shown"));
});

test("dom state probe reports the steady backing alongside surf", () => {
  const harness = load();
  openWithContent(harness, 200, 0);
  // dumpDomState throttles to one line per 5s — jump past it and push a
  // snapshot so the evidence line fires with the panel open.
  harness.clock.advance(5001);
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 5001));
  const openLine = harness.probes.find((p) => p.startsWith("dom state=open") && p.includes(" back="));
  assert.ok(openLine, "probe line carries the backing state");
  assert.ok(openLine.includes(" back=250px"), "shown backing reports its height: " + openLine);

  harness.context.OpenIslandIsland.collapse("test");
  harness.settleLastCurve();
  harness.clock.advance(5001);
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 10002));
  const closedLine = harness.probes.find((p) => p.startsWith("dom state=closed") && p.includes(" back="));
  assert.ok(closedLine.includes(" back=off"), "hidden backing reports off: " + closedLine);
});
