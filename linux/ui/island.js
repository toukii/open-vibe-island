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
 * island.js — S3 island shell: pill ↔ expanded surface morph + session list.
 *
 * Ports the macOS reference (all read-only Swift):
 * - OverlayPanelController: the window is permanently the OPENED size and
 *   never resizes; closed/opened are two cross-fading surfaces inside it.
 *   The Linux layer surface mirrors that (ADR-6): 420x610 always (feedback
 *   round 2 narrowed the mac 520), input region follows the visible shape
 *   via the `set_island_bounds` command.
 * - OpenedIslandSurfaceShape(.topBar) = V6ClosedPillShape(cornerRadius: 22):
 *   collapsed (240×38, r19) and expanded (420×H, r22) share ONE parametric
 *   path, so the morph is a per-frame (x, w, h, r) interpolation — no
 *   general path morphing, which is what keeps it smooth in webkit (ADR-7).
 * - IslandPanelView.swift:556–864: overview header, state sections
 *   (Needs approval / Needs answer / In progress / Just done / Idle) with
 *   count badges, two-line rows (dot + title / summary + monospace age,
 *   feedback round 2), AutoHeightScrollView cap 560px.
 * - Dismiss entries (ADR-8, amended feedback round 4): Esc keydown, the
 *   header close button, and click outside = keyboard loss while expanded
 *   (`island-blur` event from the GTK is-active hook, ignored while the
 *   pointer is over the surface). Pointer-leave dismissal was REMOVED:
 *   the cursor must be able to traverse the expanded list — gaps
 *   included — without collapsing the island.
 *
 * Animation parameters (research-report §2.3):
 *   expand:  spring(response 0.42, dampingFraction 0.8)
 *   collapse: timingCurve(0.4, 0, 0.2, 1, 0.45) over 0.30s
 *   cross-fade: easeOut 0.18s; the revealed layer waits 0.06s — less than
 *   the 0.18s fade of the layer being dismissed — so the two content
 *   layers overlap and some island content is visible at every instant
 *   (feedback round 4: no "island disappears" gap during the morph; the
 *   silhouette itself never disappears, ADR-7 keeps interpolating the
 *   path). Content layers are never unmounted (no display:none) —
 *   opacity + pointer-events only, which also makes every fade run
 *   deterministically instead of being skipped when a layer re-enters
 *   from display:none.
 *
 * Feedback round 10: the OPEN panel's steady ink no longer rides the
 * per-frame morph writes at all — #panel-backdrop (plain, never
 * composited) unconditionally covers the full expanded rect from the
 * expand settle until collapse starts, because WebKitGTK can leave a
 * resized composited layer partially unpainted ("bare rows floating on
 * the wallpaper"). .panel-surface also dropped will-change: opacity —
 * no permanent compositing layer, so row hovers repaint only the row's
 * rect and the header stops flickering.
 *
 * Feedback round 11: the settle-only lifecycle left the TRANSITION
 * windows (expand morph, collapse morph, height retargets) riding
 * exactly the per-frame writes round 10 distrusted — the silhouette
 * could blink out at the top while the pointer travelled pill → list.
 * The backdrop is now RESIDENT through the whole interaction: shown on
 * the morph's first frame at the rect the SVG already paints, following
 * every animation frame (integer-dedupe geometry writes), and hidden
 * only after the collapse has fully settled back onto the closed pill.
 * See the backing section below for the write-policy evaluation.
 */

(function () {
  "use strict";

  // --------------------------------------------------------------------
  // Geometry — must match platform/layer_shell.rs WINDOW_LOGICAL_*.
  // Feedback round 2 narrowed the shell: surface 420 (mac 520), collapsed
  // pill 240x38; radii and height are unchanged.
  // --------------------------------------------------------------------

  var SURFACE_W = 420;
  var SURFACE_H = 610;
  var CLOSED = { x: 90, y: 0, w: 240, h: 38, r: 19 };
  var OPEN_BASE = { x: 0, y: 0, w: 420, h: 610, r: 22 };
  var HEADER_H = 36;
  var FOOTER_H = 10;
  var V_PADDING = 2;
  var LIST_CAP = 560; // IslandPanelView.maxSessionListHeight

  // IslandDesignPalette.Status (IslandDesignPalette.swift).
  var TINT = {
    approval: "#f4a4a4",
    answer: "#ffd58a",
    running: "#6ea7ff",
    completed: "#6fb982",
    inactive: "rgba(241, 234, 217, 0.38)",
    idleSection: "rgba(241, 234, 217, 0.35)",
  };

  // AgentSession thresholds (AgentSession+Presentation.swift).
  var STALE_COMPLETED_S = 5 * 60;     // Just done → Idle fold
  var ACTIVITY_THRESHOLD_S = 20 * 60; // presence active → inactive

  var EXPAND_RESPONSE = 0.42;
  var EXPAND_DAMPING = 0.8;
  var COLLAPSE_DURATION = 0.3;
  // island-blur suppression (feedback round 2, "close button cannot be
  // clicked"): the real-machine log showed every expand followed by a
  // transient OnDemand keyboard acquire/lose bounce (GTK is-active flip)
  // right at the open settle, and in-surface clicks also churn focus —
  // both collapsed the panel via the ADR-8 "click outside" path before any
  // interaction could land. Blur events are ignored (a) for a short window
  // after the expand settles, (b) within a window after a pointerdown that
  // hit the surface (an outside click can never produce one — the Wayland
  // input region excludes it), and (c) whenever the pointer is still over
  // the surface rectangle — :hover on <body> tracks exactly that, and a
  // real outside click clears it before the focus change lands (feedback
  // round 4: the pointer must be free to rest anywhere on the island,
  // row gaps included, without the panel folding). Each suppression leaves
  // a probe line as evidence.
  var BLUR_GRACE_AFTER_EXPAND_MS = 900;
  var BLUR_GRACE_INSIDE_CLICK_MS = 400;
  var POINTER_LEAVE_GRACE_MS = 300;

  // --------------------------------------------------------------------
  // Elements + state
  // --------------------------------------------------------------------

  var bodyEl = document.body;
  var pathEl = document.getElementById("island-path");
  var backdropEl = document.getElementById("panel-backdrop");
  var pillEl = document.getElementById("pill");
  var panelSurfaceEl = document.getElementById("panel-surface");
  var completionSurfaceEl = document.getElementById("completion-surface");
  var completionCardEl = document.getElementById("completion-card");
  var panelEl = document.getElementById("panel");
  var sectionsEl = document.getElementById("sections");
  var overviewEl = document.getElementById("overview");
  var emptyEl = document.getElementById("panel-empty");

  // closed | opening | open | closing — drives CSS cross-fade via
  // body[data-island].
  var state = "closed";
  var surfaceMode = "list";
  var fromRect = CLOSED;
  var toRect = CLOSED;
  var animator = null;
  var lastSnapshot = null;
  // island-blur suppression state (see the grace constants above).
  var expandedAt = 0;
  var lastInsidePointerAt = 0;
  // Last rect painted by the morph animator — exactly where the animation
  // stands; null while fully collapsed.
  var lastPainted = null;
  // Session id → { el, key } for DOM-stable rows. Section headers are keyed
  // too: reconciliation must not clear the container and temporarily detach
  // the hovered row on every snapshot.
  var rowCache = Object.create(null);
  var sectionCache = Object.create(null);
  var hoveredRow = null;
  // Last compositor bounds actually requested. Identical snapshots must not
  // remap the Wayland input region or churn GTK keyboard focus.
  var lastPushedBounds = null;
  var pointerLeaveTimer = null;
  // GTK crossing truth: is the pointer inside the island's input region?
  // Maintained from island-pointer-entered / island-pointer-left (GDK
  // enter/leave-notify, layer_shell.rs). DOM :hover / pointerenter are NOT
  // consulted — they stick on layer surfaces. Exposed for the done-card
  // pump guard: a completion card must not present under a hovering
  // pointer.
  var pointerInside = false;

  function cancelPointerLeave() {
    if (pointerLeaveTimer !== null) {
      clearTimeout(pointerLeaveTimer);
      pointerLeaveTimer = null;
    }
  }

  function hasPendingApprovalCard() {
    return (lastSnapshot && lastSnapshot.listSessions || []).some(function (session) {
      return Boolean(session.approval);
    });
  }

  function pointerLeaveAllowed() {
    return state === "open" && surfaceMode === "list" && !hasPendingApprovalCard();
  }

  function setupPointerLeave() {
    var tauri = window.__TAURI__;
    if (!tauri || !tauri.event || typeof tauri.event.listen !== "function") return;
    tauri.event.listen("island-pointer-entered", function () {
      pointerInside = true;
      probe("GTK pointer-entered state=" + state + " surface=" + surfaceMode);
      cancelPointerLeave();
    });
    tauri.event.listen("island-pointer-left", function () {
      pointerInside = false;
      probe("GTK pointer-left state=" + state + " surface=" + surfaceMode);
      if (!pointerLeaveAllowed()) return;
      cancelPointerLeave();
      probe("pointer-leave grace=300ms");
      pointerLeaveTimer = setTimeout(function () {
        pointerLeaveTimer = null;
        if (pointerLeaveAllowed()) collapse("pointer-leave");
      }, POINTER_LEAVE_GRACE_MS);
    });
  }

  function setBodyState(next) {
    state = next;
    bodyEl.setAttribute("data-island", next === "open" || next === "opening" ? "open" : "closed");
  }

  function setSurfaceMode(next) {
    surfaceMode = next;
    bodyEl.setAttribute("data-surface", next);
  }

  function lerpRect(a, b, t) {
    return {
      x: a.x + (b.x - a.x) * t,
      y: a.y + (b.y - a.y) * t,
      w: a.w + (b.w - a.w) * t,
      h: a.h + (b.h - a.h) * t,
      r: a.r + (b.r - a.r) * t,
    };
  }

  function applyRect(rect) {
    if (window.OpenIslandShapes) {
      pathEl.setAttribute("d", window.OpenIslandShapes.islandPath(rect.x, rect.w, rect.h, rect.r));
    }
    // Both opaque backings follow the morph rect; content stays fixed at 420px.
    [panelSurfaceEl, completionSurfaceEl].forEach(function (surface) {
      surface.style.height = rect.h + "px";
      surface.style.setProperty("--surface-x", rect.x + "px");
      surface.style.setProperty("--surface-w", rect.w + "px");
      surface.style.setProperty("--surface-r", rect.r + "px");
    });
    // The resident backing follows the SAME rect every frame (round 11):
    // per-animation-frame, integer-dedupe, no-op while hidden (closed /
    // completion surface). This one call covers every morph update, every
    // retarget frame and every settle — the ink can never fall behind the
    // shape.
    trackBackdrop(rect);
  }

  // --------------------------------------------------------------------
  // Resident panel backing (feedback rounds 10 → 11). Round 10 moved the
  // steady OPEN ink onto #panel-backdrop — a plain, never-composited
  // layer — because WebKitGTK does not reliably repaint a resized
  // composited layer: the cross-fading .panel-surface was left partially
  // unpainted ("bare rows floating on the wallpaper", header gone). But
  // round 10 showed the layer only at the expand SETTLE and dropped it at
  // collapse start, so the transition windows themselves (expand ~0.42s,
  // collapse ~0.3s, height retargets) still rode exactly the per-frame
  // SVG-path/::before writes the fix existed to avoid — the user kept
  // seeing the top of the silhouette blink while moving pill → list.
  //
  // Round 11: the backing is resident through the whole interaction.
  //   shown  — on the morph's FIRST frame, at the rect the SVG paints
  //             right now (pixel-identical appearance, no pop);
  //   follow — every animation frame, left/width/height/bottom-radius
  //             matching the interpolated rect (the same parametric
  //             family as OpenIslandShapes.islandPath: flat top, bottom
  //             radius r), so no frame of the transition lacks an
  //             opaque dark base wherever the island exists;
  //   hidden — only AFTER the collapse has fully settled, when the SVG
  //             already paints the identical closed-pill rect.
  //
  // Write policy, evaluated against the round-10 compositing fear:
  //   - Per-frame writes are SAFE here precisely because this element
  //     never rides a compositor layer (no transform/opacity/filter/
  //     will-change/transition — pill.css forbids them). height/left/
  //     width/border-radius changes are main-thread layout + solid-fill
  //     repaint: the reliable path, unlike the composited surface that
  //     glitched. This is the same property that made the round-10 fix
  //     work at all.
  //   - A throttle (every 3 frames / Δ>8px) would lag the moving edge —
  //     growth leaves an uncovered strip exactly while the composited
  //     cross-fade is most likely to drop ink, shrink pokes below the
  //     silhouette; "anchor at the start height, correct at the end" is
  //     off by the whole travel distance. Both re-open the empty window
  //     they exist to close.
  //   - Chosen: exact follow, throttled only by integer dedupe — the
  //     spring tail writes sub-pixel deltas that round to unchanged
  //     values and cost nothing.
  // --------------------------------------------------------------------

  function backdropShown() {
    return Boolean(backdropEl && backdropEl.classList.contains("shown"));
  }

  // Integer-dedupe geometry write. border-radius must be written in its
  // normalized form ("0px 0px 22px 22px") or browsers re-serialize the
  // shorthand on read and defeat the dedupe.
  function writeBackdropGeometry(rect) {
    if (!backdropEl) return;
    var height = Math.round(rect.h) + "px";
    var left = Math.round(rect.x) + "px";
    var width = Math.round(rect.w) + "px";
    var radius = "0px 0px " + Math.round(rect.r) + "px " + Math.round(rect.r) + "px";
    if (backdropEl.style.height !== height) backdropEl.style.height = height;
    if (backdropEl.style.left !== left) backdropEl.style.left = left;
    if (backdropEl.style.width !== width) backdropEl.style.width = width;
    if (backdropEl.style.borderRadius !== radius) backdropEl.style.borderRadius = radius;
  }

  function trackBackdrop(rect) {
    if (!backdropShown()) return;
    writeBackdropGeometry(rect);
  }

  function showBackdrop(rect) {
    if (!backdropEl) return;
    var wasHidden = !backdropShown();
    writeBackdropGeometry(rect);
    backdropEl.classList.add("shown");
    if (wasHidden) {
      // Real-machine evidence: the resident ink's appearance bracketing
      // the morph start / panel-open probe lines.
      probe(
        "backdrop shown rect=" + Math.round(rect.w) + "x" + Math.round(rect.h) +
          " at x=" + Math.round(rect.x) + " r=" + Math.round(rect.r)
      );
    }
  }

  function hideBackdrop() {
    if (!backdropEl) return;
    if (backdropShown()) probe("backdrop hidden");
    backdropEl.classList.remove("shown");
  }

  function currentRect() {
    // The last painted rect is exactly where the animation stands.
    return lastPainted ? lastPainted : (state === "closed" ? CLOSED : toRect);
  }

  function cancelAnimator() {
    if (animator) {
      animator.cancel();
      animator = null;
    }
  }

  function animateRect(target, driverFactory, onDone) {
    // Settle transfer (feedback round 8, state-machine hole): when a retarget
    // cancels an in-flight expand, the expand's onDone (which flips state to
    // "open" and arms the dismiss entries) used to die with it — the machine
    // stuck in "opening" forever (pointer-leave dead, panel half-faded).
    // The interrupted expand's settle now survives: it transfers to THIS
    // animator and runs when this one finishes. Reversals keep the original
    // semantics — a collapse (this or interrupted) never inherits or begets
    // an expand settle: its closed-settle is the final word.
    var inheritedDone = null;
    if (
      animator &&
      typeof animator.pendingDone === "function" &&
      !animator.isCollapse
    ) {
      inheritedDone = animator.pendingDone;
    }
    if (target === CLOSED) inheritedDone = null;
    cancelAnimator();
    fromRect = currentRect();
    toRect = target;
    var driver = null;
    var watchdog = null;
    var finished = false;

    function runDone() {
      if (inheritedDone) inheritedDone();
      if (onDone) onDone();
    }

    function finish() {
      if (finished) return;
      finished = true;
      if (watchdog !== null) clearTimeout(watchdog);
      if (driver) driver.cancel();
      animator = null;
      lastPainted = toRect;
      // applyRect lands the exact settled rect on the SVG, the surfaces and
      // (when shown) the resident backing — the integer dedupe makes this
      // free when the animator's last frame already painted the same
      // rounded values. runDone then shows (expand, idempotent) or hides
      // (collapse settle) the backdrop.
      applyRect(toRect);
      runDone();
    }

    driver = driverFactory(function (progress) {
      if (finished) return;
      lastPainted = lerpRect(fromRect, toRect, progress);
      applyRect(lastPainted);
    }, finish);
    animator = {
      cancel: function () {
        if (finished) return;
        finished = true;
        if (watchdog !== null) clearTimeout(watchdog);
        if (driver) driver.cancel();
      },
      pendingDone: runDone,
      isCollapse: target === CLOSED,
    };
    watchdog = setTimeout(function () {
      probe("morph watchdog committed target=" + Math.round(target.w) + "x" + Math.round(target.h));
      finish();
    }, target === CLOSED ? 450 : 1200);
  }

  // --------------------------------------------------------------------
  // Tauri plumbing
  // --------------------------------------------------------------------

  function invoke(name, args) {
    var tauri = window.__TAURI__;
    if (tauri && tauri.core && typeof tauri.core.invoke === "function") {
      tauri.core.invoke(name, args).catch(function () { /* best-effort */ });
    }
  }

  function probe(summary) {
    invoke("ui_probe", { summary: summary });
  }

  function pushBounds(expanded, rect) {
    var rounded = {
      expanded: expanded,
      x: Math.round(rect.x),
      y: Math.round(rect.y),
      width: Math.round(rect.w),
      height: Math.round(rect.h),
    };
    var key = [rounded.expanded, rounded.x, rounded.y, rounded.width, rounded.height].join(":");
    if (key === lastPushedBounds) return;
    lastPushedBounds = key;
    invoke("set_island_bounds", rounded);
  }

  // --------------------------------------------------------------------
  // Expanded content — sections + rows (IslandPanelView.swift:556–864)
  // --------------------------------------------------------------------

  function ageSeconds(session, serverNowMs) {
    return Math.max(0, Math.floor((serverNowMs - session.updatedAtMs) / 1000));
  }

  function ageBadge(ageSec) {
    if (ageSec < 60) return "<1m";
    if (ageSec < 3600) return Math.max(1, Math.floor(ageSec / 60)) + "m";
    if (ageSec < 86400) return Math.max(1, Math.floor(ageSec / 3600)) + "h";
    return Math.max(1, Math.floor(ageSec / 86400)) + "d";
  }

  function isAttention(session) {
    return session.phase === "waitingForApproval" || session.phase === "waitingForAnswer";
  }

  // AgentSession.islandPresence + Status.tint(for:phase, presence:).
  function presenceOf(session, ageSec) {
    if (session.phase === "running") return "running";
    if (isAttention(session)) return "active";
    return ageSec <= ACTIVITY_THRESHOLD_S ? "active" : "inactive";
  }

  function statusTint(session, presence) {
    if (session.phase === "waitingForApproval") return TINT.approval;
    if (session.phase === "waitingForAnswer") return TINT.answer;
    if (session.phase === "running") return TINT.running;
    if (presence === "inactive") return TINT.inactive;
    return TINT.completed;
  }

  // AppModel.stateGroupedSections — order matters, empty sections dropped.
  function buildSections(sessions, serverNowMs) {
    var withAge = sessions.map(function (session) {
      var ageSec = ageSeconds(session, serverNowMs);
      return { session: session, ageSec: ageSec, presence: presenceOf(session, ageSec) };
    });
    function pick(pred) {
      return withAge.filter(pred);
    }
    var sections = [
      { id: "approval", title: "Needs approval", tint: TINT.approval, tintedLabel: true,
        items: pick(function (e) { return e.session.phase === "waitingForApproval"; }) },
      { id: "answer", title: "Needs answer", tint: TINT.answer, tintedLabel: true,
        items: pick(function (e) { return e.session.phase === "waitingForAnswer"; }) },
      { id: "running", title: "In progress", tint: TINT.running, tintedLabel: false,
        items: pick(function (e) { return e.session.phase === "running"; }) },
      { id: "done", title: "Just done", tint: TINT.completed, tintedLabel: false,
        items: pick(function (e) {
          return e.session.phase === "completed" && e.ageSec < STALE_COMPLETED_S;
        }) },
      { id: "idle", title: "Idle", tint: TINT.idleSection, tintedLabel: false,
        items: pick(function (e) {
          return e.session.phase === "completed" && e.ageSec >= STALE_COMPLETED_S;
        }) },
    ].filter(function (section) { return section.items.length > 0; });
    return sections;
  }

  // SessionOverviewItems: total + waiting + running + done + idle, only
  // non-zero kept (total always kept when any session exists). "waiting"
  // aggregates BOTH attention sections (Needs approval + Needs answer),
  // matching AppModel's waiting count — it has no section of its own.
  function buildOverview(sections) {
    var sectionCount = function (id) {
      var section = sections.find(function (s) { return s.id === id; });
      return section ? section.items.length : 0;
    };
    var count = function (id) {
      if (id === "waiting") {
        return sectionCount("approval") + sectionCount("answer");
      }
      return sectionCount(id);
    };
    var total = sections.reduce(function (sum, s) { return sum + s.items.length; }, 0);
    var items = [{ id: "total", title: "total", compact: String(total), count: total, tint: null }];
    [
      { id: "waiting", title: "waiting", compact: "wait", tint: "#e7a762" },
      { id: "running", title: "running", compact: "run", tint: TINT.running },
      { id: "done", title: "done", compact: "done", tint: TINT.completed },
      { id: "idle", title: "idle", compact: "idle", tint: TINT.idleSection },
    ].forEach(function (spec) {
      var n = count(spec.id);
      if (n > 0) items.push({ id: spec.id, title: spec.title, compact: spec.compact, count: n, tint: spec.tint });
    });
    return items;
  }

  function el(tag, className) {
    var node = document.createElement(tag);
    if (className) node.className = className;
    return node;
  }

  // --------------------------------------------------------------------
  // Approval card (S4, IslandPanelView.swift approvalActionBody ~1748)
  //
  // Ports the mac approval body's semantics: a command/summary preview box
  // (white 0.045 fill, r7) above Deny (secondary) + Allow Once
  // (primary/warning) buttons — titles come from the permission request
  // payload so forks can rename them (Swift secondaryActionTitle /
  // primaryActionTitle). Button clicks MUST NOT reach the row's jump
  // handler: stopPropagation before the invoke, matching the Swift button
  // sitting inside the row's tap target.
  // --------------------------------------------------------------------

  // One step of the mac onApprove flow: invoke the resolve_permission
  // command (Swift: AppModel.resolvePermission over the socket). The bridge
  // resolves the pending interaction, the blocked hook receives its
  // directive on its own stream, and the refreshed snapshot drops the card.
  // Errors come back as strings — toast them, never crash the shell.
  function resolveApproval(event, sessionId, decision) {
    event.stopPropagation();
    var tauri = window.__TAURI__;
    if (!tauri || !tauri.core || typeof tauri.core.invoke !== "function") {
      return; // plain-browser demo mode: no Tauri, no resolve
    }
    probe("approval action session=" + sessionId + " decision=" + decision);
    tauri.core
      .invoke("resolve_permission", { sessionId: sessionId, decision: decision })
      .then(function () {
        probe("approval resolved session=" + sessionId + " decision=" + decision);
      })
      .catch(function (error) {
        probe("approval miss session=" + sessionId + " decision=" + decision + " error=" + error);
        showToast(String(error));
      });
  }

  function makeApprovalButton(kind, title, sessionId, decision) {
    var button = el("button", "approval-btn " + kind);
    button.type = "button";
    button.textContent = title;
    button.addEventListener("click", function (event) {
      resolveApproval(event, sessionId, decision);
    });
    return button;
  }

  function makeApprovalCard(entry) {
    var approval = entry.session.approval;
    var card = el("div", "approval-card");

    // Command/summary preview box (Swift: commandPreviewText monospace
    // semibold + affectedPath/summary detail line, white 0.045 r7 fill).
    var commandText = approval.affectedPath || approval.summary || "";
    var preview = el("div", "approval-preview");
    var command = el("span", "approval-command");
    command.textContent = commandText;
    preview.appendChild(command);
    var detailText = approval.summary || "";
    if (detailText && detailText !== commandText) {
      var detail = el("span", "approval-path");
      detail.textContent = detailText;
      preview.appendChild(detail);
    }
    card.appendChild(preview);

    var actions = el("div", "approval-actions");
    actions.appendChild(makeApprovalButton(
      "secondary",
      approval.secondaryActionTitle || "Deny",
      entry.session.id,
      "deny"
    ));
    actions.appendChild(makeApprovalButton(
      "primary",
      approval.primaryActionTitle || "Allow Once",
      entry.session.id,
      "allow"
    ));
    card.appendChild(actions);
    return card;
  }

  // Two-line row (feedback round 2): line 1 = dot + title, line 2 =
  // summary + age. The agent badge is dropped — the title and the dot/section
  // tint already carry agent identity, and the narrower panel prefers one
  // ellipsized text column ( IslandSessionRow port, badge omitted).
  function makeRow(entry) {
    var session = entry.session;
    var row = el("div", "row");
    row.setAttribute("data-id", session.id);

    var line1 = el("div", "row-line");
    var dot = el("span", "dot");
    line1.appendChild(dot);
    var title = el("span", "row-title");
    line1.appendChild(title);
    row.appendChild(line1);

    var line2 = el("div", "row-line row-line2");
    var summary = el("span", "row-summary");
    line2.appendChild(summary);
    var age = el("span", "age");
    line2.appendChild(age);
    row.appendChild(line2);

    // S4: pending permission request upgrades the row to an approval card
    // (preview box + Deny / Allow Once). Without a payload the row stays
    // the plain two-line jump target.
    if (session.approval) {
      row.appendChild(makeApprovalCard(entry));
    }

    row.addEventListener("pointerenter", function () {
      hoveredRow = row;
      probe("row-hover enter session=" + session.id);
    });
    row.addEventListener("pointerleave", function () {
      if (hoveredRow === row) hoveredRow = null;
      probe("row-hover leave session=" + session.id);
    });

    updateRow(row, entry);
    return row;
  }

  function setText(node, text) {
    if (node.textContent !== text) node.textContent = text;
  }

  function updateRow(row, entry) {
    var session = entry.session;
    var stale = session.phase === "completed" && entry.ageSec >= STALE_COMPLETED_S;
    var nextClass = "row presence-" + entry.presence + " phase-" + session.phase;
    if (stale) nextClass += " stale";
    if (entry.presence === "inactive") nextClass += " presence-inactive";
    if (row.className !== nextClass) row.className = nextClass;

    var tint = statusTint(session, entry.presence);
    var dot = row.querySelector(".dot");
    dot.classList.toggle("pulse", entry.presence === "running" || isAttention(session));
    if (dot.style.getPropertyValue("--dot-tint") !== tint) {
      dot.style.background = tint;
      dot.style.setProperty("--dot-tint", tint);
    }

    setText(row.querySelector(".row-title"), session.title || session.agent);
    var summary = row.querySelector(".row-summary");
    var summaryText = session.summary || "";
    setText(summary, summaryText);
    var summaryDisplay = summaryText ? "" : "none";
    if (summary.style.display !== summaryDisplay) summary.style.display = summaryDisplay;

    var age = row.querySelector(".age");
    setText(age, ageBadge(entry.ageSec));
    var ageColor = entry.presence === "inactive"
      ? "rgba(241, 234, 217, 0.32)"
      : "rgba(241, 234, 217, 0.45)";
    if (age.style.color !== ageColor) age.style.color = ageColor;
  }

  function hexWithAlpha(hex, alpha) {
    var m = /^#([0-9a-f]{6})$/i.exec(hex || "");
    if (!m) return hex;
    var n = parseInt(m[1], 16);
    return "rgba(" + ((n >> 16) & 255) + "," + ((n >> 8) & 255) + "," + (n & 255) + "," + alpha + ")";
  }

  function makeSectionHeader(section) {
    var header = el("div", "section-header");
    header.appendChild(el("span", "section-dot"));
    header.appendChild(el("span", "section-title"));
    header.appendChild(el("span", "section-count"));
    updateSectionHeader(header, section);
    return header;
  }

  function updateSectionHeader(header, section) {
    var dot = header.querySelector(".section-dot");
    if (dot.style.background !== section.tint) dot.style.background = section.tint;
    var title = header.querySelector(".section-title");
    setText(title, section.title.toUpperCase());
    title.classList.toggle("tinted", section.tintedLabel);
    var tint = section.tintedLabel ? hexWithAlpha(section.tint, 0.86) : "";
    if (title.style.color !== tint) title.style.color = tint;
    setText(header.querySelector(".section-count"), String(section.items.length));
  }

  // Only the approval card changes a row's child structure. Phase/presence
  // changes update classes in place: rebuilding a running row when it becomes
  // completed would throw away :hover even though its visual layout is equal.
  function rowKey(entry) {
    return entry.session.approval ? "card" : "row";
  }

  // One ui-render evidence line per approval card appearance (S4 real-machine
  // trace: the card payload rode the snapshot all the way to the DOM).
  var approvalProbed = Object.create(null);

  // Ordered, in-place reconciliation. Appending an already attached node (or
  // clearing the container first) removes it from the document and resets
  // :hover; only move a node when its desired position actually differs.
  function reconcileChildren(parent, desired) {
    var stats = { inserts: 0, moves: 0, removes: 0 };
    desired.forEach(function (node, index) {
      var current = parent.childNodes[index] || null;
      if (current === node) return;
      var attached = node.parentNode === parent;
      parent.insertBefore(node, current);
      if (attached) stats.moves += 1;
      else stats.inserts += 1;
    });
    while (parent.childNodes.length > desired.length) {
      parent.removeChild(parent.childNodes[parent.childNodes.length - 1]);
      stats.removes += 1;
    }
    return stats;
  }

  function renderSections(sections) {
    var seen = Object.create(null);
    var seenSections = Object.create(null);
    var desired = [];
    var hoverBefore = hoveredRow;

    sections.forEach(function (section) {
      seenSections[section.id] = true;
      var header = sectionCache[section.id];
      if (!header) {
        header = makeSectionHeader(section);
        sectionCache[section.id] = header;
      } else {
        updateSectionHeader(header, section);
      }
      desired.push(header);

      section.items.forEach(function (entry) {
        var id = entry.session.id;
        seen[id] = true;
        var cached = rowCache[id];
        var row;
        if (cached && cached.el && cached.key === rowKey(entry)) {
          row = cached.el;
          updateRow(row, entry);
        } else {
          row = makeRow(entry);
        }
        rowCache[id] = { el: row, key: rowKey(entry) };
        if (entry.session.approval) {
          if (!approvalProbed[id]) {
            approvalProbed[id] = true;
            probe(
              "approval card session=" + id +
                " command=" + (entry.session.approval.affectedPath || "-") +
                " primary=" + (entry.session.approval.primaryActionTitle || "Allow Once") +
                " secondary=" + (entry.session.approval.secondaryActionTitle || "Deny")
            );
          }
        } else {
          delete approvalProbed[id];
        }
        desired.push(row);
      });
    });

    var stats = reconcileChildren(sectionsEl, desired);
    Object.keys(rowCache).forEach(function (id) {
      if (!seen[id]) {
        if (hoveredRow === rowCache[id].el) hoveredRow = null;
        delete rowCache[id];
        delete approvalProbed[id];
      }
    });
    Object.keys(sectionCache).forEach(function (id) {
      if (!seenSections[id]) delete sectionCache[id];
    });
    var emptyDisplay = sections.length === 0 ? "" : "none";
    if (emptyEl.style.display !== emptyDisplay) emptyEl.style.display = emptyDisplay;

    // Real-machine evidence for the original defect: with the pointer resting
    // on a row, an identical snapshot must keep the exact same row attached
    // and perform zero inserts/moves/removes.
    if (hoverBefore) {
      var id = hoverBefore.getAttribute("data-id");
      if (hoveredRow === hoverBefore && hoverBefore.parentNode === sectionsEl) {
        probe(
          "row-hover preserved session=" + id +
            " inserts=" + stats.inserts + " moves=" + stats.moves + " removes=" + stats.removes
        );
      } else {
        probe("row-hover interrupted session=" + id);
      }
    }
  }

  function renderOverview(sections) {
    var items = buildOverview(sections);
    overviewEl.textContent = "";
    items.forEach(function (item) {
      var metric = el("span", "metric");
      if (item.tint) {
        var dot = el("span", "metric-dot");
        dot.style.background = item.tint;
        metric.appendChild(dot);
      }
      var text = el("span", "metric-text");
      text.textContent = item.id === "total"
        ? item.count + " " + item.title
        : item.count + " " + item.title;
      if (!item.tint) text.classList.add("dim");
      metric.appendChild(text);
      // renderOverviewText()'s contract: count + full title + compact title
      // (ViewThatFits swaps between the last two).
      metric.setAttribute("data-count", String(item.count));
      metric.setAttribute("data-title", item.title);
      metric.setAttribute("data-compact", item.compact);
      overviewEl.appendChild(metric);
    });
    // ViewThatFits port: fall back to compact titles when the full row would
    // clip (one forced reflow, cheap at this size). Reserved width is
    // measured off the title element so the narrower 420 panel compacts at
    // the right point instead of a magic constant.
    var titleEl = panelEl.querySelector(".panel-title");
    var reserved = (titleEl ? titleEl.offsetWidth : 64) + 42; // + 16px pads + 10px gap
    var available = panelEl.clientWidth - reserved;
    if (overviewEl.scrollWidth > available && available > 0) {
      overviewEl.setAttribute("data-compact", "true");
    } else {
      overviewEl.removeAttribute("data-compact");
    }
    renderOverviewText();
  }

  function renderOverviewText() {
    var compact = overviewEl.getAttribute("data-compact") === "true";
    overviewEl.querySelectorAll(".metric").forEach(function (metric) {
      var count = metric.getAttribute("data-count");
      var full = metric.getAttribute("data-compact"); // compact title text
      var title = metric.getAttribute("data-title");
      var textNode = metric.querySelector(".metric-text");
      if (!textNode) return;
      textNode.textContent = compact ? count + " " + full : count + " " + title;
    });
  }

  // Measures the natural content height and derives the target island rect.
  function measureOpenRect() {
    var listHeight = sectionsEl.offsetHeight + (emptyEl.style.display === "none" ? 0 : emptyEl.offsetHeight);
    var visible = Math.min(listHeight, LIST_CAP);
    var panelH = HEADER_H + visible + FOOTER_H;
    var rect = {
      x: OPEN_BASE.x,
      y: OPEN_BASE.y,
      w: OPEN_BASE.w,
      h: Math.min(panelH + V_PADDING * 2, SURFACE_H),
      r: OPEN_BASE.r,
    };
    return rect;
  }

  function measureCompletionRect() {
    return {
      x: OPEN_BASE.x,
      y: OPEN_BASE.y,
      w: OPEN_BASE.w,
      h: Math.min(completionCardEl.offsetHeight + V_PADDING * 2, SURFACE_H),
      r: OPEN_BASE.r,
    };
  }

  function renderPanel(snapshot) {
    var sections = buildSections(snapshot.listSessions || [], snapshot.serverNowMs);
    renderSections(sections);
    renderOverview(sections);
    return sections;
  }

  // --------------------------------------------------------------------
  // Expand / collapse (ADR-7 morph)
  // --------------------------------------------------------------------

  function expand(reason, mode) {
    if (state === "open" || state === "opening") return;

    cancelPointerLeave();
    var completion = mode === "completion";
    setSurfaceMode(completion ? "completion" : "list");
    if (completion) {
      // The completion surface carries its own ink; the steady-state
      // backdrop belongs to the session list only.
      hideBackdrop();
    }
    if (!completion) {
      renderPanel(lastSnapshot || { listSessions: [], serverNowMs: Date.now() });
    }

    setBodyState("opening");
    expandedAt = Date.now();
    var target = completion ? measureCompletionRect() : measureOpenRect();
    // Timing evidence for the real-machine log: morph start + the settle
    // "panel open" line bracket the transition; the SVG path is rewritten
    // on every in-between frame (never cleared), so the island silhouette
    // is visible throughout (ADR-7).
    var from = currentRect();
    probe(
      "morph start expand from=" + Math.round(from.w) + "x" + Math.round(from.h) +
        " to=" + Math.round(target.w) + "x" + Math.round(target.h)
    );
    if (!completion) {
      // Round 11: the resident ink appears on the morph's FIRST frame, at
      // the exact rect the SVG paints right now — pixel-identical, no pop —
      // and then follows every frame via applyRect/trackBackdrop. The
      // animation window no longer rides the per-frame morph writes alone;
      // the top region stays solid from the first frame to the settle.
      showBackdrop(from);
    }

    animateRect(target, function (onUpdate, onSettle) {
      var spring = new window.OpenIslandSpring.Spring({
        response: EXPAND_RESPONSE,
        dampingFraction: EXPAND_DAMPING,
        initial: 0,
        onUpdate: onUpdate,
        onSettle: onSettle,
      });
      spring.setTarget(1);
      return { cancel: function () { spring.stop(); } };
    }, function () {
      setBodyState("open");
      pushBounds(true, toRect);
      expandedAt = Date.now();
      // Land the resident ink on the exact settled rect — pixel-identical
      // to what every morph frame already painted. Idempotent: the layer
      // has been shown and following since the morph's first frame. The
      // settle transfer (round 8) routes here even when a retarget
      // interrupted the expand — toRect then reads the retarget's target,
      // which is the rect the morph actually landed on.
      if (!completion) showBackdrop(toRect);
      var counts = panelCountsLine();
      probe("panel open reason=" + reason + " rect=" + Math.round(toRect.w) + "x" + Math.round(toRect.h) + counts);
    });

    // The first measure ran on freshly mutated DOM; re-measure after layout
    // settles so a short read cannot clip the last row (feedback round 7).
    scheduleExpandRemeasure();

    pushBounds(true, target);
    pillEl.classList.add("hidden");
  }

  function presentCompletion() {
    expand("completion", "completion");
  }

  function collapse(reason) {
    if (state === "closed" || state === "closing") return;

    cancelPointerLeave();
    // Round 11: the ink no longer steps down at collapse START. The
    // backdrop follows the shrinking rect frame by frame (applyRect →
    // trackBackdrop) and hides only at the closed settle, where the SVG
    // already paints the identical pill rect — so the swap is
    // pixel-identical in both directions and no frame of the collapse
    // lacks the dark base.
    var closingSurface = surfaceMode;
    setBodyState("closing");
    var from = currentRect();
    probe(
      "morph start collapse from=" + Math.round(from.w) + "x" + Math.round(from.h) + " to=240x38"
    );

    animateRect(CLOSED, function (onUpdate, onSettle) {
      var curve = new window.OpenIslandSpring.TimingCurve({
        x1: 0.4, y1: 0, x2: 0.2, y2: 1,
        duration: COLLAPSE_DURATION,
        onUpdate: onUpdate,
        onSettle: onSettle,
      });
      curve.start();
      return { cancel: function () { curve.stop(); } };
    }, function () {
      setBodyState("closed");
      lastPainted = null;
      fromRect = toRect = CLOSED;
      applyRect(CLOSED);
      // applyRect just landed the resident backing on the closed pill rect
      // — the SVG paints the identical silhouette underneath — so hiding
      // here (round 11: retained through the WHOLE collapse, hidden only
      // at the settle) is pixel-identical. No-op when it was never shown
      // (completion surface).
      hideBackdrop();
      setSurfaceMode("list");
      probe("panel closed reason=" + reason);
      if (window.OpenIslandDoneCard) {
        window.OpenIslandDoneCard.surfaceClosed(reason, closingSurface);
      }
    });

    pushBounds(false, CLOSED);
    pillEl.classList.remove("hidden");
  }

  // --------------------------------------------------------------------
  // Height auto-heal (feedback round 7): the expand-time measurement ran
  // before the freshly reconciled rows fully settled — the real-machine log
  // shows the SAME content measuring 178px on one expand and 153px on the
  // next, the short one clipping the last row ("展示不全"). Whatever the
  // WebKit layout timing cause, the panel height must track the CONTENT, so
  // a ResizeObserver re-measures whenever #sections (or the completion
  // card) actually lays out at a different height, and expand schedules a
  // double-rAF re-measure as well. retargetOpen already no-ops on deltas
  // under 1px, so this is quiet when nothing moves.
  // --------------------------------------------------------------------
  function remeasureOpenSurface() {
    if (state !== "open" && state !== "opening") return;
    retargetOpen(surfaceMode === "completion" ? measureCompletionRect() : measureOpenRect());
  }

  function setupHeightAutoHeal() {
    if (typeof ResizeObserver !== "function") return; // very old WebKit: keep legacy behavior
    var observer = new ResizeObserver(function () {
      // Runs after layout, so measureOpenRect sees settled row heights.
      remeasureOpenSurface();
    });
    observer.observe(sectionsEl);
    if (completionCardEl) observer.observe(completionCardEl);
    if (emptyEl && emptyEl !== sectionsEl) observer.observe(emptyEl);
  }

  function scheduleExpandRemeasure() {
    if (typeof requestAnimationFrame !== "function") return;
    requestAnimationFrame(function () {
      requestAnimationFrame(function () {
        remeasureOpenSurface();
      });
    });
  }

  function panelCountsLine() {
    var byPhase = {};
    (lastSnapshot && lastSnapshot.listSessions || []).forEach(function (s) {
      byPhase[s.phase] = (byPhase[s.phase] || 0) + 1;
    });
    var parts = Object.keys(byPhase).sort().map(function (p) { return p + ":" + byPhase[p]; });
    return " sections=[" + parts.join(",") + "] list=" + (lastSnapshot ? (lastSnapshot.listSessions || []).length : 0);
  }

  // Retargets the open-shape height (auto-height) without replaying the
  // full pill↔island morph.
  function retargetOpen(newRect) {
    if (state !== "open" && state !== "opening") return;
    if (Math.abs(newRect.h - toRect.h) < 1 && newRect.w === toRect.w) return;
    // Round 11: the resident backing follows this retarget's own morph
    // frame by frame (applyRect → trackBackdrop) — shrinks retract the ink
    // in lockstep with the silhouette (no start-time clamp, no poke
    // window), growth extends it with the shape (no uncovered strip), and
    // the settle lands the exact rect.
    probe("panel retarget from=" + Math.round(toRect.w) + "x" + Math.round(toRect.h) +
      " to=" + Math.round(newRect.w) + "x" + Math.round(newRect.h));
    pushBounds(true, newRect);
    animateRect(newRect, function (onUpdate, onSettle) {
      var spring = new window.OpenIslandSpring.Spring({
        response: EXPAND_RESPONSE,
        dampingFraction: EXPAND_DAMPING,
        initial: 0,
        onUpdate: onUpdate,
        onSettle: onSettle,
      });
      spring.setTarget(1);
      return { cancel: function () { spring.stop(); } };
    }, null);
  }

  // --------------------------------------------------------------------
  // Row click → jump to the session's window (feedback round 3)
  // --------------------------------------------------------------------

  var TOAST_MS = 2000;
  var toastTimer = null;

  function ensureToastEl() {
    var toast = document.getElementById("panel-toast");
    if (!toast) {
      toast = el("div", "panel-toast");
      toast.id = "panel-toast";
      toast.setAttribute("role", "status");
      panelSurfaceEl.appendChild(toast);
    }
    return toast;
  }

  // In-island hint bar, floats up for 2s then fades ("cannot find the
  // window" and friends). Lives inside .panel-surface, so it is only
  // reachable while the island is open and stays inside the input region.
  function showToast(text) {
    var toast = ensureToastEl();
    toast.textContent = text;
    toast.classList.add("show");
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(function () {
      toast.classList.remove("show");
      toastTimer = null;
    }, TOAST_MS);
  }

  // Event delegation on the list container: row DOM is reused across the
  // 30s age pushes, so one listener outlives every re-render.
  function setupRowJump() {
    sectionsEl.addEventListener("click", function (event) {
      if (state !== "open" && state !== "opening") return;
      var target = event.target;
      var row = target && typeof target.closest === "function" ? target.closest(".row") : null;
      if (!row) return;
      var sessionId = row.getAttribute("data-id");
      if (!sessionId) return;

      var tauri = window.__TAURI__;
      if (!tauri || !tauri.core || typeof tauri.core.invoke !== "function") {
        return; // plain-browser demo mode: no Tauri, no jump
      }
      var titleEl = row.querySelector(".row-title");
      var label = (titleEl && titleEl.textContent) || sessionId;
      probe("jump click session=" + sessionId);
      tauri.core
        .invoke("jump_to_session", { sessionId: sessionId })
        .then(function () {
          // Focus moved to the terminal; dismiss like the popovers do.
          collapse("jump");
        })
        .catch(function (error) {
          probe("jump miss session=" + sessionId + " error=" + error);
          showToast("找不到「" + label + "」的窗口");
        });
    });
  }

  // --------------------------------------------------------------------
  // Snapshot entry point (called by pill.js's listener)
  // --------------------------------------------------------------------

  // Diagnostic dump (feedback round 8): one compact log line per snapshot
  // push carrying the LIVE DOM truth — surface height, section titles, row
  // geometry, scroll state, pill layer. Runs without user interaction (the
  // 30s ticker pushes snapshots), so any "展示不全" report can be matched
  // against what the DOM actually holds at that moment.
  var lastDomDumpMs = 0;
  function dumpDomState() {
    try {
      var now = Date.now();
      if (now - lastDomDumpMs < 5000) return;
      lastDomDumpMs = now;
      var body = document.body;
      var surface = document.getElementById("panel-surface");
      var scroll = document.getElementById("panel-scroll");
      var rows = sectionsEl ? sectionsEl.querySelectorAll(".row") : [];
      var secs = sectionsEl ? sectionsEl.querySelectorAll(".section-header") : [];
      var rowBits = [];
      for (var i = 0; i < rows.length && i < 8; i++) {
        var r = rows[i];
        rowBits.push(Math.round(r.offsetTop) + "/" + Math.round(r.offsetHeight) + "px" +
          (r.style.display === "none" || r.classList.contains("hidden") ? "/HIDDEN" : ""));
      }
      var sectionBits = [];
      for (var j = 0; j < secs.length; j++) {
        sectionBits.push((secs[j].getAttribute("data-section") || secs[j].textContent || "?").toString().trim().slice(0, 14));
      }
      probe(
        "dom state=" + (body.getAttribute("data-island") || "?") +
        "/" + (body.getAttribute("data-surface") || "?") +
        " surf=" + (surface ? Math.round(parseFloat(surface.style.height) || 0) : "?") + "px" +
        " back=" + (backdropShown()
          ? Math.round(parseFloat(backdropEl.style.height) || 0) + "px"
          : "off") +
        " pill=" + (pillEl && pillEl.classList.contains("hidden") ? "hidden" : "visible") +
        " sections=[" + sectionBits.join(",") + "]" +
        " rows=" + rows.length + "[" + rowBits.join(" ") + "]" +
        " scroll=" + (scroll ? Math.round(scroll.scrollTop) + "/" + Math.round(scroll.clientHeight) + "/" + Math.round(scroll.scrollHeight) : "?")
      );
    } catch (error) {
      probe("dom dump failed: " + error.message);
    }
  }

  function renderSnapshot(snapshot) {
    lastSnapshot = snapshot;
    if (!snapshot) return;
    if (state === "open" || state === "opening") {
      if (surfaceMode === "completion") {
        retargetOpen(measureCompletionRect());
      } else {
        renderPanel(snapshot);
        retargetOpen(measureOpenRect());
      }
    }
    dumpDomState();
  }

  // --------------------------------------------------------------------
  // Dismiss entries (ADR-8, final two-round user decision): Esc, click outside,
  // the close button, and pointer-leave after 300ms. The last entry is armed
  // only after the list settles; completion cards keep their own hover rule.
  // --------------------------------------------------------------------

  function setupDismiss() {
    // 1. Esc — works while the island holds OnDemand keyboard.
    document.addEventListener("keydown", function (event) {
      if (event.key === "Escape") collapse("esc");
    });

    // Track in-surface presses: the Wayland input region means a pointerdown
    // HERE can only be an inside click, so a blur right after one is focus
    // churn, not "clicked outside" (suppression window below).
    document.body.addEventListener("pointerdown", function () {
      lastInsidePointerAt = Date.now();
    }, true);

    // 2. Click outside = keyboard loss while expanded. GTK crossing state
    //    filters pointer-inside focus churn before this event is emitted;
    //    WebKit's :hover is deliberately not consulted (it sticks on layer
    //    surfaces). The remaining windows suppress expand/click focus churn.
    var tauri = window.__TAURI__;
    if (tauri && tauri.event && typeof tauri.event.listen === "function") {
      tauri.event.listen("island-blur", function () {
        if (state !== "open" && state !== "opening") return;
        var now = Date.now();
        if (now - expandedAt < BLUR_GRACE_AFTER_EXPAND_MS) {
          probe("island-blur suppressed expand-grace (" + (now - expandedAt) + "ms)");
          return;
        }
        if (now - lastInsidePointerAt < BLUR_GRACE_INSIDE_CLICK_MS) {
          probe("island-blur suppressed inside-click (" + (now - lastInsidePointerAt) + "ms)");
          return;
        }
        collapse("click-outside");
      });
    }
  }

  // Close button (feedback round 2): a visible header affordance alongside
  // Esc and click-outside; since round 4 it is one of exactly three
  // dismiss entries.
  function setupCloseButton() {
    var button = document.getElementById("panel-close");
    if (!button) return;
    button.addEventListener("click", function (event) {
      event.stopPropagation();
      if (state === "open" || state === "opening") collapse("close-button");
    });
  }

  // --------------------------------------------------------------------
  // Init
  // --------------------------------------------------------------------

  function init() {
    if (!window.OpenIslandShapes || !window.OpenIslandSpring) {
      // Scripts load in order; this cannot happen, but fail safe to a
      // visible pill rather than a blank surface.
      if (pathEl && window.OpenIslandShapes) applyRect(CLOSED);
      return;
    }
    applyRect(CLOSED);
    setSurfaceMode("list");
    setBodyState("closed");
    setupDismiss();
    setupPointerLeave();
    setupHeightAutoHeal();
    setupCloseButton();
    setupRowJump();

    // Demo hook for plain-browser checks (?demo=1&open=1).
    if (window.location.search.indexOf("open=1") !== -1) {
      setTimeout(function () { expand("demo"); }, 300);
    }
  }

  window.OpenIslandIsland = {
    expand: expand,
    presentCompletion: presentCompletion,
    collapse: collapse,
    renderSnapshot: renderSnapshot,
    state: function () { return state; },
    surface: function () { return surfaceMode; },
    // GTK crossing truth for the done-card pump guard (defect 2): true while
    // the pointer is inside the island's input region — pill or expanded
    // shape alike.
    pointerInside: function () { return pointerInside; },
  };

  init();
})();
