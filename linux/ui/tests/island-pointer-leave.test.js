"use strict";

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
    "island-path", "pill", "panel-surface", "completion-surface", "completion-card",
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

function settleExpansion(harness) {
  harness.springs[harness.springs.length - 1].options.onSettle();
}

test("leaving a settled list collapses after 300ms with pointer-leave reason", () => {
  const harness = load();
  harness.context.OpenIslandIsland.expand("test");
  settleExpansion(harness);
  harness.emit("island-pointer-left");
  harness.clock.advance(299);
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
  harness.clock.advance(1);
  assert.equal(harness.context.OpenIslandIsland.state(), "closing");
  harness.curves[harness.curves.length - 1].options.onSettle();
  assert.equal(harness.context.OpenIslandIsland.state(), "closed");
  assert.ok(harness.probes.includes("panel closed reason=pointer-leave"));
});

test("returning after 100ms cancels the pending pointer-leave collapse", () => {
  const harness = load();
  harness.context.OpenIslandIsland.expand("test");
  settleExpansion(harness);
  harness.emit("island-pointer-left");
  harness.clock.advance(100);
  harness.emit("island-pointer-entered");
  harness.clock.advance(500);
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
});

test("pointer-leave is not armed while the expansion is still settling", () => {
  const harness = load();
  harness.context.OpenIslandIsland.expand("test");
  harness.emit("island-pointer-left");
  harness.clock.advance(300);
  assert.equal(harness.context.OpenIslandIsland.state(), "opening");
});

test("pending approval cards keep their existing no-leave-dismissal semantics", () => {
  const harness = load();
  harness.context.OpenIslandIsland.renderSnapshot({
    serverNowMs: 1,
    listSessions: [{
      id: "approval", phase: "waitingForApproval", attention: true, title: "Approval",
      summary: "Allow command", agent: "Claude Code", brandColor: "#d97742",
      updatedAtMs: 1, firstSeenAtMs: 1, approval: {
        title: "Allow", summary: "Run command", affectedPath: "ls",
        primaryActionTitle: "Allow Once", secondaryActionTitle: "Deny",
      },
    }],
  });
  harness.context.OpenIslandIsland.expand("test");
  settleExpansion(harness);
  harness.emit("island-pointer-left");
  harness.clock.advance(300);
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
});

test("completion surface never uses the list pointer-leave path", () => {
  const harness = load();
  harness.context.OpenIslandIsland.presentCompletion();
  settleExpansion(harness);
  harness.emit("island-pointer-left");
  harness.clock.advance(300);
  assert.equal(harness.context.OpenIslandIsland.state(), "open");
  assert.equal(harness.context.OpenIslandIsland.surface(), "completion");
});

test("sticky DOM hover no longer suppresses a genuine outside blur", () => {
  const harness = load();
  harness.document.body.matches = () => true;
  harness.context.OpenIslandIsland.expand("test");
  settleExpansion(harness);
  harness.clock.advance(1000);
  harness.emit("island-blur");
  assert.equal(harness.context.OpenIslandIsland.state(), "closing");
  harness.curves[harness.curves.length - 1].options.onSettle();
  assert.ok(harness.probes.includes("panel closed reason=click-outside"));
});

test("pointerInside exposes the GTK crossing state for the done-card pump guard", () => {
  const harness = load();
  assert.equal(harness.context.OpenIslandIsland.pointerInside(), false);
  harness.emit("island-pointer-entered");
  assert.equal(harness.context.OpenIslandIsland.pointerInside(), true);
  harness.emit("island-pointer-left");
  assert.equal(harness.context.OpenIslandIsland.pointerInside(), false);
  assert.ok(harness.probes.includes("GTK pointer-entered state=closed surface=list"));
});
