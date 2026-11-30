/*
 * pill.js — S2 renderer for the live collapsed pill.
 *
 * Data flow: the Rust state store pushes `session-snapshot` events (see
 * crates/oi-app/src-tauri/src/{bridge_daemon,snapshot}.rs); this file only
 * renders. No framework, no build chain — window.__TAURI__ from
 * withGlobalTauri provides event.listen / core.invoke (ADR-5).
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
  // Pill silhouette (shapes/pill-path.js) + hover spring (spring.js)
  // --------------------------------------------------------------------

  function setupShape() {
    var pathEl = document.getElementById("pill-path");
    if (!pathEl || !window.OpenIslandShapes) return;
    // Match the fixed surface geometry (tauri.conf.json windows[0]).
    pathEl.setAttribute("d", window.OpenIslandShapes.pillPath(340, 38));
  }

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
        pillEl.style.transform = "scale(" + value + ")";
      },
    });
    pillEl.addEventListener("mouseenter", function () {
      spring.setTarget(HOVER_SCALE);
    });
    pillEl.addEventListener("mouseleave", function () {
      spring.setTarget(1);
    });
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
    return rowCount >= 3
      ? { cell: 6, gap: 1.5, radius: 1 }
      : { cell: 8, gap: 2, radius: 1.5 };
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

  function render(snapshot) {
    if (!snapshot) return;

    barsEl.setAttribute("data-mode", snapshot.barsMode || "idle");
    labelEl.textContent = snapshot.label || "";
    renderGrid(snapshot.sessions, snapshot.overflow);

    // End-to-end trace for real-machine verification: hook payload →
    // reducer → snapshot → webview render, one line in the app log.
    var tauri = window.__TAURI__;
    if (tauri && tauri.core && typeof tauri.core.invoke === "function") {
      var phases = (snapshot.sessions || [])
        .map(function (s) { return s.tool + ":" + s.phase; })
        .join(",");
      tauri.core.invoke("ui_probe", {
        summary:
          "bars=" + (snapshot.barsMode || "idle") +
          " label=" + (snapshot.label || "-") +
          " running=" + snapshot.runningCount +
          " waiting=" + snapshot.waitingCount +
          " done=" + snapshot.completedCount +
          " cells=[" + phases + "]",
      }).catch(function () { /* probe is best-effort */ });
    }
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
          brandColor: i % 2 ? "#4aa3df" : "#d97742",
          phase: phase,
          attention: attention,
          title: "session " + i,
          summary: "",
          updatedAtMs: Date.now(),
          firstSeenAtMs: Date.now(),
          ageSeconds: 0,
        });
      }
      return out;
    }

    var stages = [
      { sessions: [], barsMode: "idle", label: null, runningCount: 0, waitingCount: 0, completedCount: 0, serverNowMs: Date.now() },
      { sessions: [claude("running", false)], barsMode: "running", label: "open-island", runningCount: 1, waitingCount: 0, completedCount: 0, serverNowMs: Date.now() },
      { sessions: [claude("running", false), codex("completed", false)], barsMode: "running", label: "open-island", runningCount: 1, waitingCount: 0, completedCount: 1, serverNowMs: Date.now() },
      { sessions: [claude("waitingForApproval", true), codex("completed", false)], barsMode: "waiting", label: "open-island", runningCount: 0, waitingCount: 1, completedCount: 1, serverNowMs: Date.now() },
      { sessions: fill(7, "running", false), barsMode: "running", label: "7 sessions", runningCount: 7, waitingCount: 0, completedCount: 0, serverNowMs: Date.now() },
      { sessions: fill(7, "completed", false), overflow: 3, barsMode: "idle", label: "10 sessions", runningCount: 0, waitingCount: 0, completedCount: 10, serverNowMs: Date.now() },
    ];
    var step = 0;
    function tick() {
      render(stages[step % stages.length]);
      step += 1;
    }
    tick();
    setInterval(tick, 2200);
  }

  setupShape();
  setupHover();

  var live = connect();
  if (!live && window.location.search.indexOf("demo") !== -1) {
    demoLoop();
  }
})();
