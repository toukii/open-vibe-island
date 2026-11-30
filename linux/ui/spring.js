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
 * Exposed as window.OpenIslandSpring.Spring({ response, dampingFraction,
 * initial, onUpdate(value), onSettle() }).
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
  }

  Spring.prototype.setTarget = function (target) {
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

  window.OpenIslandSpring = { Spring: Spring };
})();
