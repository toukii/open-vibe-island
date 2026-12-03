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

// Feedback round 8 — the state-machine hole this file pins down: a height
// retarget (renderSnapshot while still opening, or the round-7 auto-heal)
// cancels the in-flight expand animation, and with it the expand's settle
// callback — state stayed "opening" forever, pointer-leave dismissal died,
// and the panel hung half-faded. The settle must transfer to the
// interrupting animator. Reversals keep the old drop semantics.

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
  return { context, document, clock, springs, curves, probes, emit: (name) => listeners[name]?.() };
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

test("retarget mid-expand transfers the settle: state reaches open and dismissal arms", () => {
  const harness = load();
  const sections = harness.document.getElementById("sections");
  harness.context.OpenIslandIsland.expand("test");
  assert.equal(harness.context.OpenIslandIsland.state(), "opening");

  // The panel is still morphing when a snapshot arrives whose content is
  // taller — renderSnapshot retargets, cancelling the expand mid-flight.
  sections.offsetHeight = 200;
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(4, 0));
  assert.equal(harness.context.OpenIslandIsland.state(), "opening", "still opening right after retarget");

  // The retarget's own spring settles → the interrupted expand's settle
  // must run (this is the hole: it used to be lost forever).
  harness.springs[harness.springs.length - 1].options.onSettle();
  assert.equal(harness.context.OpenIslandIsland.state(), "open", "settle transferred: state reaches open");
  assert.ok(harness.probes.some((p) => p.startsWith("panel open reason=test")), "expand settle probe fired");

  // And with state open, pointer-leave dismissal is armed again.
  harness.emit("island-pointer-left");
  harness.clock.advance(300);
  assert.equal(harness.context.OpenIslandIsland.state(), "closing");
});

test("retarget's watchdog also runs the transferred settle (no spring settle needed)", () => {
  const harness = load();
  const sections = harness.document.getElementById("sections");
  harness.context.OpenIslandIsland.expand("test");
  sections.offsetHeight = 260;
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(6, 0));
  // Neither spring ever settles; the 1200ms watchdog commits.
  harness.clock.advance(1201);
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
  assert.ok(harness.probes.some((p) => p.startsWith("panel open reason=test")));
});

test("collapse mid-expand still drops the expand settle (reversal semantics)", () => {
  const harness = load();
  harness.context.OpenIslandIsland.expand("test");
  harness.context.OpenIslandIsland.collapse("close-button");
  harness.curves[harness.curves.length - 1].options.onSettle();
  assert.equal(harness.context.OpenIslandIsland.state(), "closed");
  assert.ok(!harness.probes.some((p) => p.startsWith("panel open reason=")), "expand settle dropped on reversal");
});

test("expand mid-collapse drops the collapse settle (reversal semantics)", () => {
  const harness = load();
  const sections = harness.document.getElementById("sections");
  sections.offsetHeight = 160;
  harness.context.OpenIslandIsland.expand("first");
  harness.springs[harness.springs.length - 1].options.onSettle();
  assert.equal(harness.context.OpenIslandIsland.state(), "open");

  harness.context.OpenIslandIsland.collapse("pointer-leave");
  // Collapse is mid-flight when the pill is clicked again.
  harness.context.OpenIslandIsland.expand("second");
  harness.springs[harness.springs.length - 1].options.onSettle();
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
  assert.ok(!harness.probes.some((p) => p.includes("panel closed reason=pointer-leave")), "collapse settle dropped on reversal");
  assert.ok(harness.probes.some((p) => p.startsWith("panel open reason=second")));
});

test("chained retargets keep exactly one pending settle (no settle storm)", () => {
  const harness = load();
  const sections = harness.document.getElementById("sections");
  harness.context.OpenIslandIsland.expand("test");
  for (let round = 1; round <= 5; round++) {
    sections.offsetHeight = 100 + round * 40;
    harness.context.OpenIslandIsland.renderSnapshot(snapshot(round + 1, round));
  }
  harness.springs[harness.springs.length - 1].options.onSettle();
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
  const settleProbes = harness.probes.filter((p) => p.startsWith("panel open reason="));
  assert.equal(settleProbes.length, 1, "settle runs exactly once regardless of retarget count");
});
