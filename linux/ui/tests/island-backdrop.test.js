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

// Feedback round 11 — the RESIDENT backing contract. Round 10 gave the
// settled panel a plain, never-composited ink layer (#panel-backdrop)
// because WebKitGTK loses the backing store of resized composited layers
// ("bare rows floating on the wallpaper"). But it showed that layer only
// at the expand settle and dropped it at collapse start, so the morph
// windows themselves still rode the per-frame SVG-path/::before writes —
// the silhouette could blink while the pointer travelled pill → list.
// Round 11 keeps the layer resident through the WHOLE interaction:
//   shown  on the morph's first frame, at the rect the SVG paints now;
//   follow every animation frame (integer-dedupe left/width/height/
//          bottom-radius == the interpolated rect);
//   hidden only after the collapse has fully settled onto the closed pill.
// These tests pin that lifecycle without touching the round-8
// settle-transfer semantics.

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { Document } = require("./dom-shim.js");

const CLOSED = { x: 90, y: 0, w: 240, h: 38, r: 19 };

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
    islandPath: document.getElementById("island-path"),
    settleLastSpring: () => springs[springs.length - 1].options.onSettle(),
    settleLastCurve: () => curves[curves.length - 1].options.onSettle(),
    // Drives one morph frame: onUpdate(progress) repaints the interpolated
    // rect through the exact code path every real animation frame takes.
    updateLastSpring: (progress) => springs[springs.length - 1].options.onUpdate(progress),
    updateLastCurve: (progress) => curves[curves.length - 1].options.onUpdate(progress),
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

function lerp(a, b, t) {
  return a + (b - a) * t;
}

// The backing's expected inline geometry for a rect the morph just painted.
function expectGeometry(rect) {
  return {
    height: Math.round(rect.h) + "px",
    left: Math.round(rect.x) + "px",
    width: Math.round(rect.w) + "px",
    radius: "0px 0px " + Math.round(rect.r) + "px " + Math.round(rect.r) + "px",
  };
}

function assertBackdropMatches(harness, rect, label) {
  const want = expectGeometry(rect);
  const style = harness.backdrop.style;
  assert.equal(style.height, want.height, label + " height");
  assert.equal(style.left, want.left, label + " left");
  assert.equal(style.width, want.width, label + " width");
  assert.equal(style.borderRadius, want.radius, label + " bottom radius");
}

test("expand settle lands the steady backdrop on the settled rect", () => {
  const harness = load();
  const settled = openWithContent(harness, 200);
  assert.ok(harness.backdrop.classList.contains("shown"), "backdrop shown after settle");
  assertBackdropMatches(harness, { x: 0, w: 420, h: settled, r: 22 }, "settled");
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
});

test("backdrop appears on the morph's FIRST frame at the from rect (pixel-identical)", () => {
  const harness = load();
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 0));
  harness.sections.offsetHeight = 200;
  harness.context.OpenIslandIsland.expand("test");
  // Not settled yet — the SVG still paints the closed pill, and the
  // resident ink must already cover exactly that rect: no pop, no gap
  // between "pill ink" and "panel ink".
  assert.equal(harness.context.OpenIslandIsland.state(), "opening");
  assert.ok(harness.backdrop.classList.contains("shown"), "shown from the first frame");
  assertBackdropMatches(harness, CLOSED, "first frame");
  assert.ok(harness.islandPath.getAttribute("d"), "SVG silhouette painted");
  harness.settleLastSpring();
  assert.ok(harness.backdrop.classList.contains("shown"));
});

test("animation-window invariant: backing follows the painted rect on every expand frame", () => {
  const harness = load();
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 0));
  harness.sections.offsetHeight = 200;
  harness.context.OpenIslandIsland.expand("test");
  const target = { x: 0, w: 420, h: 250, r: 22 };
  // Sample the morph densely, the way real 60fps frames would: at every
  // sampled frame the resident ink must be shown and match the rect the
  // SVG just painted — an empty window anywhere in the transition is the
  // defect this round exists to kill.
  for (const t of [0, 0.05, 0.12, 0.25, 0.4, 0.55, 0.7, 0.85, 0.95]) {
    harness.updateLastSpring(t);
    const painted = {
      x: lerp(CLOSED.x, target.x, t),
      w: lerp(CLOSED.w, target.w, t),
      h: lerp(CLOSED.h, target.h, t),
      r: lerp(CLOSED.r, target.r, t),
    };
    assert.ok(harness.backdrop.classList.contains("shown"), "shown at t=" + t);
    assertBackdropMatches(harness, painted, "t=" + t);
    assert.ok(harness.islandPath.getAttribute("d"), "silhouette never cleared at t=" + t);
  }
  harness.settleLastSpring();
  assertBackdropMatches(harness, target, "settle");
});

test("collapse retains the backdrop through the shrink and hides it at the closed settle", () => {
  const harness = load();
  const settled = openWithContent(harness, 200);
  harness.context.OpenIslandIsland.collapse("close-button");
  // NOT hidden at collapse start anymore: the ink follows the shrinking
  // silhouette frame by frame instead of trusting the cross-fading
  // ::before/SVG writes through the whole 0.3s window.
  assert.equal(harness.context.OpenIslandIsland.state(), "closing");
  assert.ok(harness.backdrop.classList.contains("shown"), "retained at collapse start");
  harness.updateLastCurve(0.5);
  const mid = { x: lerp(0, CLOSED.x, 0.5), w: lerp(420, CLOSED.w, 0.5), h: lerp(settled, CLOSED.h, 0.5), r: lerp(22, CLOSED.r, 0.5) };
  assert.ok(harness.backdrop.classList.contains("shown"), "retained mid-shrink");
  assertBackdropMatches(harness, mid, "mid-shrink");
  harness.updateLastCurve(0.9);
  const late = { x: lerp(0, CLOSED.x, 0.9), w: lerp(420, CLOSED.w, 0.9), h: lerp(settled, CLOSED.h, 0.9), r: lerp(22, CLOSED.r, 0.9) };
  assert.ok(harness.backdrop.classList.contains("shown"), "retained late-shrink");
  assertBackdropMatches(harness, late, "late-shrink");
  // The settle lands the SVG on the closed pill first (applyRect), THEN
  // hides the identical-geometry backing — pixel-identical swap.
  harness.settleLastCurve();
  assert.equal(harness.context.OpenIslandIsland.state(), "closed");
  assertBackdropMatches(harness, CLOSED, "closed settle");
  assert.ok(!harness.backdrop.classList.contains("shown"), "hidden only after the settle");
});

test("reversed expand (collapse mid-morph) keeps the ink but never arms it after the closed settle", () => {
  const harness = load();
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 0));
  harness.sections.offsetHeight = 200;
  harness.context.OpenIslandIsland.expand("test");
  harness.context.OpenIslandIsland.collapse("close-button");
  // Mid-reversal: the ink follows the shape back down — the collapse window
  // must not blink either.
  assert.ok(harness.backdrop.classList.contains("shown"), "ink follows the reversal");
  harness.updateLastCurve(0.6);
  assert.ok(harness.backdrop.classList.contains("shown"), "still inked mid-reversal");
  harness.settleLastCurve();
  assert.equal(harness.context.OpenIslandIsland.state(), "closed");
  assert.ok(!harness.backdrop.classList.contains("shown"), "dropped expand settle must not leave ink armed");
});

test("settle transfer: retarget-interrupted expand still lands the backdrop at the landed rect", () => {
  const harness = load();
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(2, 0));
  harness.sections.offsetHeight = 120;
  harness.context.OpenIslandIsland.expand("test");
  // Taller content arrives mid-morph: the retarget cancels the expand and
  // inherits its settle (round 8) — the backdrop must land on the rect
  // the morph actually lands on, not the interrupted expand's target,
  // and must be shown throughout the interruption window.
  assert.ok(harness.backdrop.classList.contains("shown"), "shown through the interrupted expand");
  harness.sections.offsetHeight = 260;
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(4, 100));
  assert.ok(harness.backdrop.classList.contains("shown"), "shown through the retarget");
  harness.settleLastSpring();
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
  assert.ok(harness.backdrop.classList.contains("shown"));
  assertBackdropMatches(harness, { x: 0, w: 420, h: 36 + 260 + 10 + 4, r: 22 }, "landed");
});

test("shrinking retarget retracts the ink in lockstep with the morph", () => {
  const harness = load();
  const settled = openWithContent(harness, 200);
  // Content shrinks (session removed): no start-time clamp — the backing
  // follows the retarget's own animation frame by frame, so it never pokes
  // below the collapsing silhouette for the whole 0.42s.
  harness.sections.offsetHeight = 100;
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(1, 50));
  assertBackdropMatches(harness, { x: 0, w: 420, h: settled, r: 22 }, "retarget start (morph not moved yet)");
  assert.ok(harness.backdrop.classList.contains("shown"));
  harness.updateLastSpring(0.5);
  assertBackdropMatches(harness, { x: 0, w: 420, h: lerp(settled, 150, 0.5), r: 22 }, "mid-shrink retarget");
  harness.settleLastSpring();
  assertBackdropMatches(harness, { x: 0, w: 420, h: 36 + 100 + 10 + 4, r: 22 }, "retarget settle");
});

test("growing retarget extends the ink in lockstep with the morph", () => {
  const harness = load();
  const first = openWithContent(harness, 120);
  // Growth follows the shape as it grows — no uncovered strip waiting for
  // the settle while the composited cross-fade is most likely to drop ink.
  harness.sections.offsetHeight = 240;
  harness.context.OpenIslandIsland.renderSnapshot(snapshot(3, 50));
  assertBackdropMatches(harness, { x: 0, w: 420, h: first, r: 22 }, "retarget start (morph not moved yet)");
  harness.updateLastSpring(0.5);
  assertBackdropMatches(harness, { x: 0, w: 420, h: lerp(first, 36 + 240 + 10 + 4, 0.5), r: 22 }, "mid-growth retarget");
  harness.settleLastSpring();
  assertBackdropMatches(harness, { x: 0, w: 420, h: 36 + 240 + 10 + 4, r: 22 }, "retarget settle");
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

test("pointer-leave collapse keeps the island inked through the grace window and the shrink", () => {
  const harness = load();
  openWithContent(harness, 200);
  // The user's exact journey: pointer leaves the EXPANDED rect (pill area
  // included) only when it truly exits the island → 300ms grace →
  // collapse. Through all of it the dark base never drops.
  harness.emit("island-pointer-left");
  assert.ok(harness.backdrop.classList.contains("shown"), "inked during the 300ms grace");
  harness.clock.advance(299);
  assert.ok(harness.backdrop.classList.contains("shown"));
  assert.equal(harness.context.OpenIslandIsland.state(), "open", "grace not yet expired");
  harness.clock.advance(1);
  assert.equal(harness.context.OpenIslandIsland.state(), "closing");
  assert.ok(harness.backdrop.classList.contains("shown"), "inked at collapse start");
  harness.updateLastCurve(0.5);
  assert.ok(harness.backdrop.classList.contains("shown"), "inked mid-shrink");
  harness.settleLastCurve();
  assert.ok(!harness.backdrop.classList.contains("shown"), "hidden only at the closed settle");
});

test("backdrop probes bracket the morph windows (real-machine evidence)", () => {
  const harness = load();
  openWithContent(harness, 200);
  const shown = harness.probes.find((p) => p.startsWith("backdrop shown"));
  assert.ok(shown, "appearance probe fired");
  assert.ok(shown.includes("rect=240x38 at x=90 r=19"), "first-frame probe carries the from rect: " + shown);
  // Idempotent settles must not spam the probe (settle-transfer path).
  const shownCount = harness.probes.filter((p) => p.startsWith("backdrop shown")).length;
  assert.equal(shownCount, 1, "one appearance per expand cycle");
  harness.context.OpenIslandIsland.collapse("close-button");
  harness.settleLastCurve();
  assert.ok(harness.probes.some((p) => p === "backdrop hidden"), "hidden probe fired at the closed settle");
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
