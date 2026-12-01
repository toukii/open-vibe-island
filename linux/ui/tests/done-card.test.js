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
  const presented = [];
  const collapsed = [];
  const pops = [];
  const sanitizeCalls = [];
  const probes = [];
  const island = {
    current: "closed",
    state() { return this.current; },
    presentCompletion(item) { presented.push(item.sessionId); this.current = "open"; },
    collapse(reason) { collapsed.push(reason); this.current = "closed"; },
  };
  const context = {
    console,
    document,
    location: { search: "" },
    __TAURI__: { core: { invoke(name, args) { probes.push(args.summary); return Promise.resolve(); } } },
    OpenIslandIsland: island,
    OpenIslandPill: { pop(id, kind) { pops.push({ id, kind }); } },
    DOMPurify: { sanitize(html, options) { sanitizeCalls.push({ html, options }); return html; } },
    setTimeout(fn, delay) {
      const timer = { fn, delay, cleared: false, ran: false };
      timers.push(timer);
      return timers.length;
    },
    clearTimeout(id) { if (timers[id - 1]) timers[id - 1].cleared = true; },
  };
  context.window = context;
  context.globalThis = context;
  vm.createContext(context);
  vm.runInContext(markedSource, context);
  vm.runInContext(doneCardSource, context);
  return { context, document, timers, presented, collapsed, pops, sanitizeCalls, probes, island };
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

test("pointer entering the card dismisses early and clears the timer", () => {
  const harness = load();
  harness.context.OpenIslandDoneCard.enqueue(notice("hover"));
  harness.document.getElementById("completion-card").dispatchEvent({ type: "pointerenter" });
  assert.deepEqual(harness.collapsed, ["completion-hover"]);
  assert.equal(harness.timers[0].cleared, true);
  assert.equal(harness.context.OpenIslandDoneCard.getState().hasTimer, false);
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
