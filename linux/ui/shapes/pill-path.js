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
 *   M 0 0  L w 0  L w h-r  A r r 0 0 1 w-r h  L r h  A r r 0 0 1 0 h-r  Z
 *
 * Exposed as window.OpenIslandShapes.pillPath(width, height, cornerRadius?).
 */
(function () {
  "use strict";

  function pillPath(width, height, cornerRadius) {
    var fallback = cornerRadius === undefined || cornerRadius === null;
    var r = Math.min(fallback ? height / 2 : cornerRadius, width / 2, height);
    return (
      "M 0 0" +
      " L " + width + " 0" +
      " L " + width + " " + (height - r) +
      " A " + r + " " + r + " 0 0 1 " + (width - r) + " " + height +
      " L " + r + " " + height +
      " A " + r + " " + r + " 0 0 1 0 " + (height - r) +
      " Z"
    );
  }

  window.OpenIslandShapes = { pillPath: pillPath };
})();
