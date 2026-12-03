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
 * spring.js — minimal requestAnimationFrame spring animator.
 *
 * Ports the SwiftUI spring semantics the reference uses for chrome
 * animation: `Animation.spring(response:dampingFraction:)`, where
 *   ω (undamped angular frequency) = 2π / response
 *   c (damping coefficient)        = 2 · dampingFraction · ω
 * Integrated with semi-implicit Euler (velocity first), sub-stepped so a
 * dropped frame never explodes the integrator.
 *
 * S2 use: hover scale of the collapsed pill — response 0.38, damping 0.8,
 * target scale 1.028 (`IslandChromeMetrics.closedHoverScale`). The rAF shape
 * (instead of a CSS transition) is deliberate: the same animator drives path
 * morphing in S3, where per-frame interpolation is required regardless
 * (research-report §2.3, risk R3).
 *
 * Exposed as window.OpenIslandSpring.{ Spring, TimingCurve }:
 *   Spring      — SwiftUI `Animation.spring(response:dampingFraction:)`
 *   TimingCurve — SwiftUI `Animation.timingCurve(c0x,c0y,c1x,c1y,duration)`
 */
(function () {
  "use strict";

  var SETTLE_EPSILON = 0.0005;
  var SETTLE_VELOCITY = 0.005;
  var MAX_SUBSTEP = 1 / 60;

  function Spring(options) {
    this.response = (options && options.response) || 0.38;
    this.dampingFraction = (options && options.dampingFraction) || 0.8;
    this.onUpdate = (options && options.onUpdate) || function () {};
    this.onSettle = (options && options.onSettle) || null;

    this.value = (options && options.initial !== undefined) ? options.initial : 0;
    this.velocity = 0;
    this.target = this.value;
    this.raf = null;
    this.lastTime = null;
    this.stopped = false;
  }

  Spring.prototype.setTarget = function (target) {
    this.stopped = false;
    this.target = target;
    if (this.raf === null) {
      this.lastTime = null;
      var self = this;
      this.raf = requestAnimationFrame(function (time) {
        self.frame(time);
      });
    }
  };

  Spring.prototype.frame = function (time) {
    if (this.stopped) { this.raf = null; return; }
    var dt = this.lastTime === null ? MAX_SUBSTEP : (time - this.lastTime) / 1000;
    this.lastTime = time;
    if (dt > 0.25) dt = 0.25; // tab was hidden; don't teleport

    var omega = (2 * Math.PI) / this.response;
    var damping = 2 * this.dampingFraction * omega;
    var substeps = Math.max(1, Math.ceil(dt / MAX_SUBSTEP));
    var h = dt / substeps;

    for (var i = 0; i < substeps; i += 1) {
      var displacement = this.value - this.target;
      var acceleration = -omega * omega * displacement - damping * this.velocity;
      this.velocity += acceleration * h;
      this.value += this.velocity * h;
    }

    var settled =
      Math.abs(this.value - this.target) < SETTLE_EPSILON &&
      Math.abs(this.velocity) < SETTLE_VELOCITY;

    if (settled) {
      this.value = this.target;
      this.velocity = 0;
      this.raf = null;
      this.onUpdate(this.value);
      if (this.onSettle) this.onSettle(this.value);
      return;
    }

    this.onUpdate(this.value);
    var self = this;
    this.raf = requestAnimationFrame(function (next) {
      self.frame(next);
    });
  };

  Spring.prototype.current = function () {
    return this.value;
  };

  /// Hard-stops the rAF loop at the current value (morph retarget/cancel).
  /// The pending frame callback observes `stopped` and never reschedules;
  /// no onUpdate/onSettle fire after this.
  Spring.prototype.stop = function () {
    this.stopped = true;
    this.raf = null;
  };

  /*
   * TimingCurve — cubic-bezier progress driver for the collapse animation
   * (research-report §2.3: 收起 smooth 0.3 = timingCurve(0.4, 0, 0.2, 1,
   * 0.45)). Runs on rAF like Spring and yields normalized progress 0→1;
   * progress at time t solves the classic CSS cubic-bezier x(u)=t with
   * Newton-Raphson, falling back to bisection when Newton misses.
   *
   * new OpenIslandSpring.TimingCurve({
   *   x1, y1, x2, y2, duration,
   *   onUpdate(progress), onSettle(progress)
   * })
   */
  function TimingCurve(options) {
    this.x1 = (options && options.x1 !== undefined) ? options.x1 : 0.4;
    this.y1 = (options && options.y1 !== undefined) ? options.y1 : 0;
    this.x2 = (options && options.x2 !== undefined) ? options.x2 : 0.2;
    this.y2 = (options && options.y2 !== undefined) ? options.y2 : 1;
    this.duration = (options && options.duration) || 0.3; // seconds
    this.onUpdate = (options && options.onUpdate) || function () {};
    this.onSettle = (options && options.onSettle) || null;

    this.elapsed = 0;
    this.raf = null;
    this.lastTime = null;
    this.stopped = false;
  }

  TimingCurve.prototype.start = function () {
    if (this.raf === null) {
      this.lastTime = null;
      var self = this;
      this.raf = requestAnimationFrame(function (time) {
        self.frame(time);
      });
    }
  };

  TimingCurve.prototype.bezierX = function (u) {
    // B(u) with x1/x2; expanded polynomial form.
    var v = 1 - u;
    return 3 * v * v * u * this.x1 + 3 * v * u * u * this.x2 + u * u * u;
  };

  TimingCurve.prototype.bezierY = function (u) {
    var v = 1 - u;
    return 3 * v * v * u * this.y1 + 3 * v * u * u * this.y2 + u * u * u;
  };

  TimingCurve.prototype.progressAt = function (timeSeconds) {
    var t = Math.min(1, Math.max(0, timeSeconds / this.duration));
    if (t <= 0) return 0;
    if (t >= 1) return 1;

    // Solve bezierX(u) = t for u.
    var lo = 0, hi = 1, u = t;
    for (var i = 0; i < 8; i += 1) {
      var x = this.bezierX(u) - t;
      if (Math.abs(x) < 1e-5) break;
      var d = this.derivativeX(u);
      if (Math.abs(d) < 1e-6) break;
      u = u - x / d;
      if (u < lo) { u = lo; hi = (u + hi) / 2; }
      else if (u > hi) { u = hi; lo = (lo + u) / 2; }
    }
    // Bisection polish (Newton can skate off the monotonic region).
    for (var j = 0; j < 24; j += 1) {
      var mid = (lo + hi) / 2;
      if (this.bezierX(mid) < t) lo = mid; else hi = mid;
    }
    u = (lo + hi) / 2;
    return this.bezierY(u);
  };

  TimingCurve.prototype.derivativeX = function (u) {
    var v = 1 - u;
    return 3 * v * v * this.x1 + 6 * v * u * (this.x2 - this.x1) + 3 * u * u * (1 - this.x2);
  };

  TimingCurve.prototype.frame = function (time) {
    if (this.stopped) { this.raf = null; return; }
    var dt = this.lastTime === null ? 1 / 60 : (time - this.lastTime) / 1000;
    this.lastTime = time;
    this.elapsed += Math.min(dt, 0.25); // tab was hidden; don't teleport

    var progress = this.progressAt(this.elapsed);
    if (this.elapsed >= this.duration) {
      this.raf = null;
      this.onUpdate(1);
      if (this.onSettle) this.onSettle(1);
      return;
    }
    this.onUpdate(progress);
    var self = this;
    this.raf = requestAnimationFrame(function (next) {
      self.frame(next);
    });
  };

  /// Same contract as Spring.stop().
  TimingCurve.prototype.stop = function () {
    this.stopped = true;
    this.raf = null;
  };

  window.OpenIslandSpring = { Spring: Spring, TimingCurve: TimingCurve };
})();
