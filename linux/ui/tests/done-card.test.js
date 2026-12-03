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

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { Document } = require("./dom-shim.js");

const markedSource = fs.readFileSync(path.join(__dirname, "../vendor/marked/marked.min.js"), "utf8");
const doneCardSource = fs.readFileSync(path.join(__dirname, "../done-card.js"), "utf8");
const ids = [
  "completion-card", "completion-title", "completion-agent", "completion-status-dot",
  "completion-markdown", "completion-empty", "completion-queue",
];

function notice(sessionId, summary = "Done") {
  return {
    sessionId,
    title: sessionId + " · repo",
    agent: "Claude Code",
    brandColor: "#d97742",
    summary,
    completedAtMs: Date.now() + Math.random(),
  };
}

function load() {
  const document = new Document(ids);
  document.getElementById("completion-empty").textContent = "完成";
  const timers = [];
  const intervals = [];
  const presented = [];
  const collapsed = [];
  const pops = [];
  const sanitizeCalls = [];
  const probes = [];
  const eventListeners = Object.create(null);
  const island = {
    current: "closed",
    surfaceMode: "list",
    inside: false,
    state() { return this.current; },
    surface() { return this.surfaceMode; },
    pointerInside() { return this.inside; },
    presentCompletion(item) { presented.push(item.sessionId); this.current = "open"; this.surfaceMode = "completion"; },
    collapse(reason) { collapsed.push(reason); this.current = "closed"; this.surfaceMode = "list"; },
  };
  const context = {
    console,
    Date: { now: () => clock.now },
    document,
    location: { search: "" },
    __TAURI__: {
      core: { invoke(name, args) { probes.push(args.summary); return Promise.resolve(); } },
      event: {
        listen(name, callback) {
          (eventListeners[name] ||= []).push(callback);
          return Promise.resolve(() => {
            const list = eventListeners[name];
            const index = list ? list.indexOf(callback) : -1;
            if (index >= 0) list.splice(index, 1);
          });
        },
      },
    },
    OpenIslandIsland: island,
    OpenIslandPill: { pop(id, kind) { pops.push({ id, kind }); } },
    DOMPurify: { sanitize(html, options) { sanitizeCalls.push({ html, options }); return html; } },
    setTimeout(fn, delay) {
      const timer = { fn, delay, cleared: false, ran: false };
      timers.push(timer);
      return timers.length;
    },
    clearTimeout(id) { if (timers[id - 1]) timers[id - 1].cleared = true; },
    setInterval(fn, delay) {
      intervals.push({ fn, delay });
      return intervals.length;
    },
  };
  context.window = context;
  context.globalThis = context;
  vm.createContext(context);
  vm.runInContext(markedSource, context);
  vm.runInContext(doneCardSource, context);
  const clock = { now: 1000 };
  return {
    context, document, timers, intervals, presented, collapsed, pops, sanitizeCalls, probes, island, clock,
    emit(name) { (eventListeners[name] || []).slice().forEach((callback) => callback()); },
  };
}

function finishCurrent(harness, reason = "completion-hover") {
  harness.island.current = "closed";
  harness.context.OpenIslandDoneCard.surfaceClosed(reason, "completion");
}

test("Markdown renders heading, list and code block DOM with explicit sanitization", () => {
  const harness = load();
  harness.context.OpenIslandDoneCard.enqueue(notice("markdown", "# Shipped\n\n- one\n- two\n\n```js\nconst ok = true;\n```"));
  const markdown = harness.document.getElementById("completion-markdown");
  assert.equal(markdown.querySelector("h1").textContent, "Shipped");
  assert.equal(markdown.querySelectorAll("ul li").length, 2);
  assert.match(markdown.querySelector("pre code").textContent, /const ok = true/);
  assert.equal(harness.sanitizeCalls.length, 1);
  const options = harness.sanitizeCalls[0].options;
  assert.ok(options.ALLOWED_TAGS.includes("pre"));
  assert.ok(options.FORBID_TAGS.includes("script"));
  assert.ok(options.FORBID_TAGS.includes("iframe"));
  assert.equal(options.ALLOW_DATA_ATTR, false);
  assert.equal(options.ALLOWED_ATTR.some((name) => /^on/i.test(name)), false);
});

test("completion auto-collapses after exactly ten seconds", () => {
  const harness = load();
  harness.context.OpenIslandDoneCard.enqueue(notice("timeout"));
  assert.equal(harness.timers.length, 1);
  assert.equal(harness.timers[0].delay, 10000);
  harness.timers[0].fn();
  assert.deepEqual(harness.collapsed, ["completion-timeout"]);
  assert.equal(harness.context.OpenIslandDoneCard.getState().hasTimer, false);
});

test("the island-pointer-entered GTK crossing dismisses early and clears the timer", () => {
  const harness = load();
  harness.context.OpenIslandDoneCard.enqueue(notice("hover"));
  harness.emit("island-pointer-entered");
  assert.deepEqual(harness.collapsed, ["completion-hover"]);
  assert.equal(harness.timers[0].cleared, true);
  assert.equal(harness.context.OpenIslandDoneCard.getState().hasTimer, false);
});

test("a stale DOM pointerenter no longer dismisses the card (WebKitGTK layer-surface defect)", () => {
  const harness = load();
  harness.context.OpenIslandDoneCard.enqueue(notice("stale"));
  // C2 regression: pointer parked far away, card re-rendered — the DOM
  // pointerenter must be ignored, the card has to live out its 10s.
  harness.document.getElementById("completion-card").dispatchEvent({ type: "pointerenter" });
  assert.deepEqual(harness.collapsed, []);
  harness.timers[0].fn();
  assert.deepEqual(harness.collapsed, ["completion-timeout"]);
});

test("multiple completions present sequentially in FIFO order with shared popping", () => {
  const harness = load();
  const done = harness.context.OpenIslandDoneCard;
  done.enqueueMany([notice("first", "one"), notice("second", "two"), notice("third", "three")]);
  assert.deepEqual(harness.presented, ["first"]);
  assert.deepEqual(Array.from(done.getState().queued), ["second", "third"]);
  assert.equal(harness.document.getElementById("completion-title").textContent, "first · repo");

  finishCurrent(harness);
  assert.deepEqual(harness.presented, ["first", "second"]);
  assert.equal(harness.document.getElementById("completion-title").textContent, "second · repo");
  finishCurrent(harness);
  assert.deepEqual(harness.presented, ["first", "second", "third"]);
  assert.deepEqual(Array.from(done.getState().queued), []);
  assert.deepEqual(harness.pops.map((pop) => pop.kind), ["completion", "completion", "completion"]);
});

test("notifications wait while the user has the session list open", () => {
  const harness = load();
  harness.island.current = "open";
  harness.context.OpenIslandDoneCard.enqueue(notice("queued"));
  assert.deepEqual(harness.presented, []);
  harness.island.current = "closed";
  harness.context.OpenIslandDoneCard.surfaceClosed("esc", "list");
  assert.deepEqual(harness.presented, ["queued"]);
});

test("cards queue while the GTK pointer is on the island and pump after it leaves", () => {
  const harness = load();
  // User browsing the open list: pointer inside, island open.
  harness.island.current = "open";
  harness.island.inside = true;
  harness.context.OpenIslandDoneCard.enqueue(notice("deferred"));
  assert.deepEqual(harness.presented, []);
  assert.ok(harness.probes.some((summary) => summary.includes("pump deferred")));
  assert.equal(harness.context.OpenIslandDoneCard.getState().hasTimer, false);
  // List collapsed (Esc/leave), cursor still parked on the surface.
  harness.island.current = "closed";
  harness.context.OpenIslandDoneCard.enqueue(notice("second"));
  assert.deepEqual(harness.presented, []);
  assert.equal(harness.context.OpenIslandDoneCard.getState().hasTimer, false);
  // The pointer crosses out: the first card pumps, the second follows.
  harness.island.inside = false;
  harness.emit("island-pointer-left");
  assert.deepEqual(harness.presented, ["deferred"]);
  assert.equal(harness.context.OpenIslandDoneCard.getState().hasTimer, true);
  finishCurrent(harness);
  assert.deepEqual(harness.presented, ["deferred", "second"]);
});

test("interrupt completion and duplicate delivery never pop a card", () => {
  const harness = load();
  const done = harness.context.OpenIslandDoneCard;
  const interrupted = notice("interrupt");
  interrupted.isInterrupt = true;
  done.enqueue(interrupted);
  const repeated = notice("repeat");
  done.enqueue(repeated);
  done.enqueue(repeated);
  assert.deepEqual(harness.presented, ["repeat"]);
  assert.equal(harness.timers.length, 1);
});

test("empty summary renders the default done label", () => {
  const harness = load();
  harness.context.OpenIslandDoneCard.enqueue(notice("empty", "  \n"));
  assert.equal(harness.document.getElementById("completion-empty").textContent, "完成");
  assert.equal(harness.document.getElementById("completion-empty").style.display, "");
  assert.equal(harness.document.getElementById("completion-markdown").style.display, "none");
});

test("a dismissed card that never receives surfaceClosed self-heals after 12s", () => {
  const harness = load();
  const done = harness.context.OpenIslandDoneCard;
  done.enqueue(notice("zombie"));
  // Timeout dismisses the card, but this harness's island stub never calls
  // surfaceClosed — the exact wedge the fuse exists for (defect 3).
  harness.timers[0].fn();
  assert.equal(done.getState().active, "zombie");
  assert.equal(done.getState().closing, true);
  assert.equal(done.getState().hasTimer, false);
  // First heartbeat stamps the stuck state; nothing happens before 12s.
  harness.intervals.forEach((task) => task.fn());
  harness.clock.now += 11999;
  harness.intervals.forEach((task) => task.fn());
  assert.equal(done.getState().active, "zombie");
  harness.clock.now += 1;
  harness.intervals.forEach((task) => task.fn());
  assert.equal(done.getState().active, null);
  assert.equal(done.getState().closing, false);
  assert.equal(harness.context.OpenIslandDoneCard.getState().hasTimer, false);
  assert.ok(harness.probes.some((summary) => summary.includes("zombie-recovery session=zombie")));
});

test("a healthy card showing its 10s timer never trips the zombie fuse", () => {
  const harness = load();
  const done = harness.context.OpenIslandDoneCard;
  done.enqueue(notice("healthy"));
  harness.clock.now += 60000;
  harness.intervals.forEach((task) => task.fn());
  assert.equal(done.getState().active, "healthy");
  assert.equal(done.getState().closing, false);
  assert.deepEqual(harness.collapsed, []);
  harness.probes.forEach((summary) => {
    assert.equal(summary.includes("zombie-recovery"), false);
  });
});

test("a normal dismiss + surfaceClosed cycle never trips the zombie fuse", () => {
  const harness = load();
  const done = harness.context.OpenIslandDoneCard;
  done.enqueue(notice("normal"));
  harness.timers[0].fn(); // timeout → dismiss → collapse
  finishCurrent(harness); // surfaceClosed arrives right after the morph
  harness.clock.now += 60000;
  harness.intervals.forEach((task) => task.fn());
  assert.ok(harness.probes.some((summary) => summary.includes("zombie-recovery")) === false);
});
