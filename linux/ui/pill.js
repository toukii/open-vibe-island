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

/*
 * pill.js — renderer for the collapsed pill (S2) + its expand entry (S3).
 *
 * Data flow: the Rust state store pushes `session-snapshot` events (see
 * crates/oi-app/src-tauri/src/{bridge_daemon,snapshot}.rs); this file only
 * renders. No framework, no build chain — window.__TAURI__ from
 * withGlobalTauri provides event.listen / core.invoke (ADR-5).
 *
 * The pill silhouette itself is owned by island.js (the S3 morph drives the
 * one shared SVG path); this file keeps the pill's CONTENT alive and hands
 * clicks to the island shell.
 *
 * Ports the reference renderers (read-only Swift):
 * - V6RightSlotView.balancedRows / cellGeometry / splitIntoRows
 * - AppModel.agentsGridCell (attention→waiting, running→brand, else idle)
 * - AppModel.islandClosedRightSlotContent cap (≤9 all tiles, else 7+overflow)
 */

(function () {
  "use strict";

  var barsEl = document.getElementById("bars");
  var labelEl = document.getElementById("label");
  var gridEl = document.getElementById("grid");
  var pillEl = document.getElementById("pill");

  // --------------------------------------------------------------------
  // Hover spring (spring.js) — only meaningful while collapsed; island.js
  // flips data-state on <body> so the transform is inert otherwise.
  // --------------------------------------------------------------------

  // IslandChromeMetrics.closedHoverScale + its spring parameters.
  var HOVER_SCALE = 1.028;
  var HOVER_RESPONSE = 0.38;
  var HOVER_DAMPING = 0.8;

  function setupHover() {
    if (!window.OpenIslandSpring) return;
    var spring = new window.OpenIslandSpring.Spring({
      response: HOVER_RESPONSE,
      dampingFraction: HOVER_DAMPING,
      initial: 1,
      onUpdate: function (value) {
        if (document.body.getAttribute("data-island") !== "closed") return;
        pillEl.style.transform = "scale(" + value + ")";
      },
    });
    pillEl.addEventListener("mouseenter", function () {
      if (document.body.getAttribute("data-island") !== "closed") return;
      spring.setTarget(HOVER_SCALE);
    });
    pillEl.addEventListener("mouseleave", function () {
      spring.setTarget(1);
    });
  }

  // --------------------------------------------------------------------
  // Attention pop (S4) — mac `notchPop` port (OverlayUICoordinator.swift:242
  // + IslandPanelView.swift:78,304): while the panel is COLLAPSED, a new
  // attention session pops the pill — spring(response 0.3, dampingFraction
  // 0.5) scaling to 1.04 anchored top, holding 0.3s (the mac popping
  // status), then settling back to 1. The panel-open case pops nothing:
  // the session is already on screen.
  // --------------------------------------------------------------------

  var POP_SCALE = 1.04;
  var POP_RESPONSE = 0.3;
  var POP_DAMPING = 0.5;
  var POP_HOLD_MS = 300; // mac notchPop's 0.3s popping status window

  var popSpring = null;
  var popTimer = null;
  // Attention ids seen in the previous snapshot — only NEW arrivals pop.
  var seenAttention = Object.create(null);

  function islandCollapsed() {
    // pill.js parses before island.js sets the attribute; unset = closed.
    return (document.body.getAttribute("data-island") || "closed") === "closed";
  }

  function popPill(sessionId, kind) {
    if (!window.OpenIslandSpring || !islandCollapsed()) return;
    if (popSpring) cancelPop();
    popSpring = new window.OpenIslandSpring.Spring({
      response: POP_RESPONSE,
      dampingFraction: POP_DAMPING,
      initial: 1,
      onUpdate: function (value) {
        if (!islandCollapsed()) {
          // Expanded mid-pop: drop the transform, the island owns the shape.
          cancelPop();
          return;
        }
        pillEl.style.transform = "scale(" + value + ")";
      },
      onSettle: function (value) {
        // The return leg (target 1) ends the pop; the out leg (1.04) keeps it.
        if (Math.abs(value - 1) < 0.01) {
          popSpring = null;
          pillEl.style.transform = "";
        }
      },
    });
    popSpring.setTarget(POP_SCALE);
    popTimer = setTimeout(function () {
      popTimer = null;
      if (popSpring) popSpring.setTarget(1);
    }, POP_HOLD_MS);
    probePill((kind || "attention") + " popping session=" + sessionId + " scale=" + POP_SCALE);
  }

  function cancelPop() {
    if (popTimer) { clearTimeout(popTimer); popTimer = null; }
    if (popSpring) { popSpring.stop(); popSpring = null; }
    pillEl.style.transform = "";
  }

  // Diff this snapshot's attention ids against the previous push: a session
  // id not seen before (and the panel collapsed) fires exactly one pop.
  // Age-refresh pushes repeat the same ids and pop nothing.
  function trackAttention(snapshot) {
    var rows = snapshot.listSessions || snapshot.sessions || [];
    var now = Object.create(null);
    var fresh = null;
    rows.forEach(function (session) {
      if (!session.attention) return;
      now[session.id] = true;
      if (!seenAttention[session.id] && !fresh) fresh = session;
    });
    seenAttention = now;
    if (fresh) popPill(fresh.id);
  }

  // --------------------------------------------------------------------
  // AgentsGrid layout (V6RightSlotView)
  // --------------------------------------------------------------------

  function balancedRows(n) {
    if (n < 1) return [];
    if (n === 1) return [1];
    if (n === 2) return [2];
    if (n === 3) return [3];
    if (n === 4) return [2, 2];
    if (n === 5) return [3, 2];
    if (n === 6) return [3, 3];
    if (n === 7) return [4, 3];
    if (n === 8) return [4, 4];
    if (n === 9) return [3, 3, 3];
    return [4, 4];
  }

  function cellGeometry(rowCount) {
    // ≥3 rows shrink so the matrix fits the pill's vertical budget (~20pt).
    // One step smaller than the reference since the 240-wide pill (feedback
    // round 2) leaves the grid less breathing room; colors are untouched.
    return rowCount >= 3
      ? { cell: 5, gap: 1.5, radius: 1 }
      : { cell: 7, gap: 2, radius: 1.5 };
  }

  function cellState(session) {
    if (session.attention) return "waiting";
    if (session.phase === "running") return "running";
    return "idle";
  }

  function makeCell(className, color, text) {
    var cell = document.createElement("span");
    cell.className = className;
    if (color) cell.style.background = color;
    if (text) cell.textContent = text;
    return cell;
  }

  function renderGrid(sessions, overflow) {
    gridEl.textContent = "";

    // `sessions` is already capped server-side (≤9 tiles, else 7 + overflow).
    var tiles = sessions || [];
    var hidden = overflow || 0;

    var rowSizes = balancedRows(tiles.length + (hidden > 0 ? 1 : 0));
    if (rowSizes.length === 0) {
      gridEl.removeAttribute("data-rows");
      return;
    }
    gridEl.setAttribute("data-rows", String(rowSizes.length));

    var index = 0;
    rowSizes.forEach(function (size) {
      var row = document.createElement("span");
      row.className = "grid-row";
      for (var i = 0; i < size; i += 1) {
        if (index < tiles.length) {
          var session = tiles[index];
          row.appendChild(makeCell("cell state-" + cellState(session), session.brandColor));
          index += 1;
        } else {
          row.appendChild(makeCell("cell overflow", null, "+" + hidden));
          index += 1;
        }
      }
      gridEl.appendChild(row);
    });
  }

  // --------------------------------------------------------------------
  // Snapshot render
  // --------------------------------------------------------------------

  function probePill(summary) {
    var tauri = window.__TAURI__;
    if (tauri && tauri.core && typeof tauri.core.invoke === "function") {
      tauri.core.invoke("ui_probe", { summary: summary }).catch(function () { /* best-effort */ });
    }
  }

  function render(snapshot) {
    if (!snapshot) return;

    barsEl.setAttribute("data-mode", snapshot.barsMode || "idle");
    labelEl.textContent = snapshot.label || "";
    renderGrid(snapshot.sessions, snapshot.overflow);
    trackAttention(snapshot);
    if (window.OpenIslandDoneCard) {
      window.OpenIslandDoneCard.enqueueMany(snapshot.completionNotices);
    }

    // End-to-end trace for real-machine verification: hook payload →
    // reducer → snapshot → webview render, one line in the app log. The
    // approval list names the sessions whose snapshot rows carry the S4
    // approval-card payload (preview + Deny / Allow Once).
    var phases = (snapshot.sessions || [])
      .map(function (s) { return s.tool + ":" + s.phase; })
      .join(",");
    var approvals = (snapshot.listSessions || snapshot.sessions || [])
      .filter(function (s) { return s.approval; })
      .map(function (s) { return s.id + "(" + (s.approval.affectedPath || "-") + ")"; })
      .join(",");
    probePill(
      "bars=" + (snapshot.barsMode || "idle") +
        " label=" + (snapshot.label || "-") +
        " running=" + snapshot.runningCount +
        " waiting=" + snapshot.waitingCount +
        " done=" + snapshot.completedCount +
        (approvals ? " approval=[" + approvals + "]" : "") +
        " cells=[" + phases + "]"
    );
  }

  function payloadOf(event) {
    if (!event) return null;
    if (typeof event.payload === "string") {
      try {
        return JSON.parse(event.payload);
      } catch (_) {
        return null;
      }
    }
    return event.payload;
  }

  function connect() {
    var tauri = window.__TAURI__;
    if (tauri && tauri.event && typeof tauri.event.listen === "function") {
      tauri.event.listen("session-snapshot", function (event) {
        render(payloadOf(event));
        if (window.OpenIslandIsland) {
          window.OpenIslandIsland.renderSnapshot(payloadOf(event));
        }
      });
      return true;
    }
    return false;
  }

  // --------------------------------------------------------------------
  // Demo driver (?demo=1) — visual checks in a plain browser without the
  // daemon. Live data wins when both are available.
  // --------------------------------------------------------------------

  function demoLoop() {
    function claude(phase, attention) {
      return {
        id: "demo-claude",
        tool: "claudeCode",
        agent: "Claude Code",
        brandColor: "#d97742",
        phase: phase,
        attention: attention,
        title: "Claude Code · open-island",
        summary: "Running Bash",
        updatedAtMs: Date.now(),
        firstSeenAtMs: Date.now(),
        ageSeconds: 0,
      };
    }
    function codex(phase, attention) {
      return {
        id: "demo-codex",
        tool: "codex",
        agent: "Codex",
        brandColor: "#4aa3df",
        phase: phase,
        attention: attention,
        title: "Codex · repo",
        summary: "Working",
        updatedAtMs: Date.now(),
        firstSeenAtMs: Date.now(),
        ageSeconds: 0,
      };
    }
    function fill(n, phase, attention) {
      var out = [];
      for (var i = 0; i < n; i += 1) {
        out.push({
          id: "demo-" + i,
          tool: i % 2 ? "codex" : "claudeCode",
          agent: i % 2 ? "Codex" : "Claude Code",
          brandColor: i % 2 ? "#4aa3df" : "#d97742",
          phase: phase,
          attention: attention,
          title: "session " + i,
          summary: "Working on task " + i,
          updatedAtMs: Date.now(),
          firstSeenAtMs: Date.now(),
          ageSeconds: 0,
        });
      }
      return out;
    }

    var now = Date.now();
    var stages = [
      { sessions: [], listSessions: [], barsMode: "idle", label: null, runningCount: 0, waitingCount: 0, completedCount: 0, serverNowMs: now },
      { sessions: [claude("running", false)], listSessions: [claude("running", false)], barsMode: "running", label: "open-island", runningCount: 1, waitingCount: 0, completedCount: 0, serverNowMs: now },
      { sessions: [claude("running", false), codex("completed", false)], listSessions: [claude("running", false), codex("completed", false)], barsMode: "running", label: "open-island", runningCount: 1, waitingCount: 0, completedCount: 1, serverNowMs: now },
      { sessions: [claude("waitingForApproval", true), codex("completed", false)], listSessions: [claude("waitingForApproval", true), codex("completed", false)], barsMode: "waiting", label: "open-island", runningCount: 0, waitingCount: 1, completedCount: 1, serverNowMs: now },
      { sessions: fill(7, "running", false), listSessions: fill(20, "running", false), overflow: 0, barsMode: "running", label: "20 sessions", runningCount: 20, waitingCount: 0, completedCount: 0, serverNowMs: now },
      { sessions: fill(7, "completed", false), listSessions: fill(10, "completed", false), overflow: 3, barsMode: "idle", label: "10 sessions", runningCount: 0, waitingCount: 0, completedCount: 10, serverNowMs: now },
    ];
    var step = 0;
    function tick() {
      render(stages[step % stages.length]);
      if (window.OpenIslandIsland) {
        window.OpenIslandIsland.renderSnapshot(stages[step % stages.length]);
      }
      step += 1;
    }
    tick();
    setInterval(tick, 2200);
  }

  window.OpenIslandPill = {
    pop: function (sessionId, kind) { popPill(sessionId, kind); },
  };

  setupHover();

  // Expand entry (S3): click the pill → island shell morph. The handler is
  // registered by island.js; guarded so load order never breaks the pill.
  pillEl.addEventListener("click", function () {
    if (window.OpenIslandIsland) window.OpenIslandIsland.expand("pill-click");
  });

  var live = connect();
  if (!live && window.location.search.indexOf("demo") !== -1) {
    demoLoop();
  }
})();
