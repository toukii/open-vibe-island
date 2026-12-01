/*
 * pill-path.js — SVG port of the macOS `V6ClosedPillShape.swift` (read-only
 * reference): flat top + bottom semicircle. r defaults to height/2, clamped
 * to width/2 and height, exactly like the Swift `path(in:)`.
 *
 * Swift path (UIKit coordinates, y down):
 *   move (minX, minY) → line (maxX, minY) → line (maxX, maxY - r)
 *   arc center (maxX - r, maxY - r) from 0° to 90°     [bottom-right corner]
 *   line (minX + r, maxY)
 *   arc center (minX + r, maxY - r) from 90° to 180°   [bottom-left corner]
 *   close
 *
 * The two arcs translate to SVG elliptical-arc commands with sweep flag 1
 * (positive-angle direction = clockwise on screen in y-down coordinates),
 * bulging through the outer corner so the bottom is a full semicircle:
 *   M x 0  L x+w 0  L x+w h-r  A r r 0 0 1 x+w-r h  L x+r h  A r r 0 0 1 x h-r  Z
 *
 * S3 morph (ADR-7): the collapsed pill and the opened island share this ONE
 * parametric path — topBar-profile OpenedIslandSurfaceShape is literally
 * `V6ClosedPillShape(cornerRadius: 22)` in the Swift reference. Morphing is
 * therefore smooth per-frame interpolation of (x, w, h, r) — no general
 * path interpolation needed, which is what makes webkit render it 60fps.
 *
 * Exposed as:
 *   OpenIslandShapes.pillPath(width, height, cornerRadius?)   — S2 API
 *   OpenIslandShapes.islandPath(x, width, height, radius)     — S3 morph
 */
(function () {
  "use strict";

  function islandPath(x, width, height, radius) {
    var r = Math.min(radius, width / 2, height);
    return (
      "M " + x + " 0" +
      " L " + (x + width) + " 0" +
      " L " + (x + width) + " " + (height - r) +
      " A " + r + " " + r + " 0 0 1 " + (x + width - r) + " " + height +
      " L " + (x + r) + " " + height +
      " A " + r + " " + r + " 0 0 1 " + x + " " + (height - r) +
      " Z"
    );
  }

  function pillPath(width, height, cornerRadius) {
    var fallback = cornerRadius === undefined || cornerRadius === null;
    var r = Math.min(fallback ? height / 2 : cornerRadius, width / 2, height);
    return islandPath(0, width, height, r);
  }

  window.OpenIslandShapes = { pillPath: pillPath, islandPath: islandPath };
})();
