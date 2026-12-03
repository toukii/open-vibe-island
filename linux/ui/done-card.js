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

(function () {
  "use strict";

  var AUTO_COLLAPSE_MS = 10000;
  // Defect 3 fuse: how long a card may sit with no timer and no collapse
  // progress before the zombie recovery force-resets it (the legit
  // dismiss → surfaceClosed window is the ~450ms morph watchdog).
  var ZOMBIE_RECOVERY_MS = 12000;
  var ZOMBIE_CHECK_MS = 2000;
  var MAX_SEEN = 256;
  var SANITIZE_OPTIONS = {
    ALLOWED_TAGS: [
      "a", "abbr", "b", "blockquote", "br", "code", "del", "details", "div",
      "em", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "i", "kbd", "li",
      "ol", "p", "pre", "s", "span", "strong", "summary", "table", "tbody",
      "td", "th", "thead", "tr", "ul",
    ],
    ALLOWED_ATTR: ["align", "class", "colspan", "href", "open", "rowspan", "start", "title", "type"],
    FORBID_TAGS: ["script", "iframe", "object", "embed", "form", "style", "link", "meta", "base"],
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: true,
  };

  var titleEl = document.getElementById("completion-title");
  var agentEl = document.getElementById("completion-agent");
  var dotEl = document.getElementById("completion-status-dot");
  var markdownEl = document.getElementById("completion-markdown");
  var emptyEl = document.getElementById("completion-empty");
  var queueEl = document.getElementById("completion-queue");
  var queue = [];
  var active = null;
  var timer = null;
  var closing = false;
  var seen = Object.create(null);
  var seenOrder = [];
  // Unbinds the GTK crossing hover-dismiss listener; set while a card is
  // up, cleared on dismiss/reset.
  var hoverUnlisten = null;
  // First stamp of the current stuck state (active card, no timer) for the
  // zombie fuse below; null while the card is healthy.
  var stuckSince = null;

  function probe(summary) {
    var tauri = window.__TAURI__;
    if (tauri && tauri.core && typeof tauri.core.invoke === "function") {
      tauri.core.invoke("ui_probe", { summary: summary }).catch(function () {});
    }
  }

  function updateQueue() {
    queueEl.textContent = queue.length ? queue.length + " more queued" : "";
    queueEl.setAttribute("data-count", String(queue.length));
  }

  function markdownProbe() {
    var eventHandlers = 0;
    markdownEl.querySelectorAll("*").forEach(function (node) {
      Array.prototype.forEach.call(node.attributes || [], function (attribute) {
        if (/^on/i.test(attribute.name)) eventHandlers += 1;
      });
    });
    return " headings=" + markdownEl.querySelectorAll("h1,h2,h3,h4,h5,h6").length +
      " lists=" + markdownEl.querySelectorAll("ul,ol").length +
      " codeBlocks=" + markdownEl.querySelectorAll("pre code").length +
      " scripts=" + markdownEl.querySelectorAll("script,iframe").length +
      " handlers=" + eventHandlers;
  }

  function render(notice) {
    titleEl.textContent = notice.title || notice.agent || notice.sessionId;
    agentEl.textContent = notice.agent || "";
    dotEl.style.background = notice.brandColor || "#6fb982";
    var summary = (notice.summary || "").trim();
    emptyEl.style.display = summary ? "none" : "";
    markdownEl.style.display = summary ? "" : "none";
    if (summary) {
      var html = window.marked.parse(summary, { gfm: true, breaks: false });
      markdownEl.innerHTML = window.DOMPurify.sanitize(html, SANITIZE_OPTIONS);
    } else {
      markdownEl.innerHTML = "";
    }
    updateQueue();
    probe("completion card session=" + notice.sessionId + markdownProbe());
  }

  function clearTimer() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  // --------------------------------------------------------------------
  // Hover dismissal — GTK crossings, NOT DOM pointerenter.
  //
  // WebKitGTK DOM pointer events on the layer surface are not a truth
  // source: after one real hover the element's hover state sticks and a
  // re-render re-dispatches a synthetic pointerenter (real-machine
  // evidence: cards presented with the pointer parked at (100,500) still
  // dismissed with reason=hover seconds later, with no "GTK pointer
  // entered" line). Third incident of the family, after the island-blur
  // :hover stick and the panel pointerleave that never fired. While a
  // card is up the island's input region IS the card, so the GTK
  // `island-pointer-entered` crossing (layer_shell.rs enter-notify) means
  // the pointer genuinely touched it — same semantics as before ("touch
  // the card → dismiss early"), reliable source. Bound only for the
  // active card's lifetime and unbound on dismiss/reset.
  // --------------------------------------------------------------------

  function bindHoverDismiss() {
    var tauri = window.__TAURI__;
    if (hoverUnlisten || !tauri || !tauri.event || typeof tauri.event.listen !== "function") return;
    var registration = tauri.event.listen("island-pointer-entered", function () {
      dismiss("hover");
    });
    hoverUnlisten = function () {
      hoverUnlisten = null;
      if (registration && typeof registration.then === "function") {
        registration
          .then(function (unlisten) {
            if (typeof unlisten === "function") unlisten();
          })
          .catch(function () { /* best-effort */ });
      }
    };
  }

  function unbindHoverDismiss() {
    if (hoverUnlisten) hoverUnlisten();
  }

  // --------------------------------------------------------------------
  // Pump pointer guard (defect 2): pump() used to check only the island
  // state, so a card could present the moment a list collapse settled
  // while the pointer was still parked on the island — the card covered
  // whatever the user was reading, and completion mode blocks the
  // pointer-leave dismissal, so it read as "the list went away and the
  // island won't collapse". While the GTK pointer is inside the island's
  // input region the queue simply waits; the island-pointer-left crossing
  // (retry listener at the bottom) pumps again.
  // --------------------------------------------------------------------

  function pointerInsideIsland() {
    var island = window.OpenIslandIsland;
    return Boolean(island && typeof island.pointerInside === "function" && island.pointerInside());
  }

  function dismiss(reason) {
    if (!active || closing) return;
    clearTimer();
    closing = true;
    unbindHoverDismiss();
    probe("completion dismiss session=" + active.sessionId + " reason=" + reason);
    window.OpenIslandIsland.collapse("completion-" + reason);
  }

  function pump() {
    if (active || closing || !queue.length) return;
    var island = window.OpenIslandIsland;
    if (!island || typeof island.presentCompletion !== "function") return;
    // Pointer first, state second: hovering the open list (state "open"
    // AND pointer inside) must leave the same "queue waiting" evidence
    // line as a collapsed surface with the cursor parked on the pill.
    if (pointerInsideIsland()) {
      probe("completion pump deferred session=" + queue[0].sessionId + " queued=" + queue.length + " reason=pointer-inside");
      return;
    }
    if (island.state() !== "closed") return;
    active = queue.shift();
    render(active);
    if (window.OpenIslandPill) window.OpenIslandPill.pop(active.sessionId, "completion");
    island.presentCompletion(active);
    bindHoverDismiss();
    probe("completion present session=" + active.sessionId + " queued=" + queue.length + " timeoutMs=" + AUTO_COLLAPSE_MS);
    timer = setTimeout(function () { dismiss("timeout"); }, AUTO_COLLAPSE_MS);
  }

  function enqueue(notice) {
    if (!notice || !notice.sessionId || notice.isInterrupt === true) return;
    var key = notice.sessionId + ":" + notice.completedAtMs;
    if (seen[key]) return;
    seen[key] = true;
    seenOrder.push(key);
    if (seenOrder.length > MAX_SEEN) delete seen[seenOrder.shift()];
    queue.push(notice);
    updateQueue();
    pump();
  }

  function enqueueMany(notices) {
    (notices || []).forEach(enqueue);
  }

  function surfaceClosed(reason, surface) {
    if (surface === "completion" && active) {
      probe("completion closed session=" + active.sessionId + " reason=" + reason);
      clearTimer();
      active = null;
      closing = false;
      unbindHoverDismiss();
    }
    updateQueue();
    pump();
  }

  // --------------------------------------------------------------------
  // Zombie recovery fuse (defect 3). dismiss() clears the 10s timer and
  // blocks every later dismissal path (`if (!active || closing) return`),
  // so the only exit left is the island collapse's onSettle →
  // surfaceClosed callback. The morph watchdog forces that settle, but if
  // surfaceClosed is ever missed the card wedges forever: the queue stops
  // pumping and the surface may stay stuck on the stale card. Healthy
  // states always have a timer (showing) or resolve within the ~450ms
  // collapse window (dismissed). A card that is neither timing out nor
  // progressing for ZOMBIE_RECOVERY_MS is a zombie: force the reset
  // through the normal surfaceClosed path — collapsing the island first
  // when it still shows the stale completion surface — with a probe line
  // so the recovery is visible in the real-machine log.
  // --------------------------------------------------------------------

  function checkZombieRecovery() {
    if (!active || timer !== null) {
      stuckSince = null;
      return;
    }
    var now = Date.now();
    if (stuckSince === null) {
      stuckSince = now;
      return;
    }
    if (now - stuckSince < ZOMBIE_RECOVERY_MS) return;
    var session = active.sessionId;
    var wasClosing = closing;
    stuckSince = null;
    probe("completion zombie-recovery session=" + session + " closing=" + wasClosing);
    var island = window.OpenIslandIsland;
    if (island && typeof island.collapse === "function" && typeof island.state === "function" &&
        (island.state() === "open" || island.state() === "opening") &&
        (!island.surface || island.surface() === "completion")) {
      island.collapse("completion-zombie-recovery");
    }
    surfaceClosed("zombie-recovery", "completion");
  }

  // Pointer-left retry (defect 2): the deferred queue resumes exactly when
  // the pointer crosses back out of the island's input region.
  (function setupPumpRetry() {
    var tauri = window.__TAURI__;
    if (!tauri || !tauri.event || typeof tauri.event.listen !== "function") return;
    tauri.event.listen("island-pointer-left", function () {
      pump();
    });
  })();

  // Defect 3 heartbeat.
  setInterval(checkZombieRecovery, ZOMBIE_CHECK_MS);

  window.OpenIslandDoneCard = {
    enqueue: enqueue,
    enqueueMany: enqueueMany,
    surfaceClosed: surfaceClosed,
    getState: function () {
      return {
        active: active ? active.sessionId : null,
        queued: queue.map(function (notice) { return notice.sessionId; }),
        hasTimer: timer !== null,
        closing: closing,
      };
    },
  };
})();
