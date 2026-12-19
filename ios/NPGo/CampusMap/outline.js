// The outline of a building, taken from the map picture itself.
//
// The map's buildings are drawn in one flat colour (RGB 252, 248, 190). Given a picture of the map
// and a point inside a building (where its label is), this finds every pixel of that colour that is
// joined to the point and walks round the edge. It works on the picture the person is looking at,
// so the outline is exactly the building they see, whatever other maps say.
(function (root) {
  'use strict';

  var FILL = [252, 248, 190];

  // 1 where the pixel is the building colour (a little leeway for the picture being scaled).
  function fillMask(data, w, h, tol) {
    var m = new Uint8Array(w * h), i, p;
    for (i = 0, p = 0; i < m.length; i++, p += 4) {
      if (Math.abs(data[p] - FILL[0]) <= tol && Math.abs(data[p + 1] - FILL[1]) <= tol && Math.abs(data[p + 2] - FILL[2]) <= tol) { m[i] = 1; }
    }
    return m;
  }

  // A pixel stays only if all eight around it are set (thin lines and edges disappear).
  function erode(m, w, h) {
    var out = new Uint8Array(w * h), x, y;
    for (y = 1; y < h - 1; y++) {
      for (x = 1; x < w - 1; x++) {
        var i = y * w + x;
        if (m[i] && m[i - 1] && m[i + 1] && m[i - w] && m[i + w] && m[i - w - 1] && m[i - w + 1] && m[i + w - 1] && m[i + w + 1]) { out[i] = 1; }
      }
    }
    return out;
  }

  // Every pixel next to a set pixel, but only where the original was set too.
  function dilateWithin(m, w, h, within) {
    var out = new Uint8Array(w * h), x, y;
    for (y = 0; y < h; y++) {
      for (x = 0; x < w; x++) {
        var i = y * w + x;
        if (!within[i]) { continue; }
        if (m[i] || (x > 0 && m[i - 1]) || (x < w - 1 && m[i + 1]) || (y > 0 && m[i - w]) || (y < h - 1 && m[i + w]) ||
            (x > 0 && y > 0 && m[i - w - 1]) || (x < w - 1 && y > 0 && m[i - w + 1]) ||
            (x > 0 && y < h - 1 && m[i + w - 1]) || (x < w - 1 && y < h - 1 && m[i + w + 1])) { out[i] = 1; }
      }
    }
    return out;
  }

  // The set pixel nearest to (sx, sy), within maxr.
  function nearestSet(m, w, h, sx, sy, maxr) {
    var best = -1, bd = 1e18, x, y;
    var x0 = Math.max(0, sx - maxr), x1 = Math.min(w - 1, sx + maxr), y0 = Math.max(0, sy - maxr), y1 = Math.min(h - 1, sy + maxr);
    for (y = y0; y <= y1; y++) {
      for (x = x0; x <= x1; x++) {
        if (!m[y * w + x]) { continue; }
        var d = (x - sx) * (x - sx) + (y - sy) * (y - sy);
        if (d < bd && d <= maxr * maxr) { bd = d; best = y * w + x; }
      }
    }
    return best;
  }

  // The pixels joined to start (4-connected).
  function component(m, w, h, start) {
    var out = new Uint8Array(w * h), stack = [start];
    out[start] = 1;
    while (stack.length) {
      var i = stack.pop(), x = i % w, y = (i - x) / w;
      if (x > 0 && m[i - 1] && !out[i - 1]) { out[i - 1] = 1; stack.push(i - 1); }
      if (x < w - 1 && m[i + 1] && !out[i + 1]) { out[i + 1] = 1; stack.push(i + 1); }
      if (y > 0 && m[i - w] && !out[i - w]) { out[i - w] = 1; stack.push(i - w); }
      if (y < h - 1 && m[i + w] && !out[i + w]) { out[i + w] = 1; stack.push(i + w); }
    }
    return out;
  }

  // Lettering and other marks inside the building are holes in the colour: fill them in.
  function fillHoles(m, w, h) {
    var outside = new Uint8Array(w * h), stack = [], x, y;
    function seed(i) { if (!m[i] && !outside[i]) { outside[i] = 1; stack.push(i); } }
    for (x = 0; x < w; x++) { seed(x); seed((h - 1) * w + x); }
    for (y = 0; y < h; y++) { seed(y * w); seed(y * w + w - 1); }
    while (stack.length) {
      var i = stack.pop(), px = i % w, py = (i - px) / w;
      if (px > 0) { seed(i - 1); }
      if (px < w - 1) { seed(i + 1); }
      if (py > 0) { seed(i - w); }
      if (py < h - 1) { seed(i + w); }
    }
    var out = new Uint8Array(w * h);
    for (var k = 0; k < out.length; k++) { out[k] = outside[k] ? 0 : 1; }
    return out;
  }

  // The outer edge, as corner points of the pixel grid, clockwise (y down). The shape has no holes.
  function contour(m, w, h) {
    var next = {}, first = -1, x, y;
    function key(px, py) { return py * (w + 1) + px; }
    function add(ax, ay, bx, by) {
      var k = key(ax, ay);
      (next[k] || (next[k] = [])).push([bx, by]);
    }
    for (y = 0; y < h; y++) {
      for (x = 0; x < w; x++) {
        if (!m[y * w + x]) { continue; }
        if (first < 0) { first = y * w + x; }
        if (y === 0 || !m[(y - 1) * w + x]) { add(x, y, x + 1, y); }
        if (x === w - 1 || !m[y * w + x + 1]) { add(x + 1, y, x + 1, y + 1); }
        if (y === h - 1 || !m[(y + 1) * w + x]) { add(x + 1, y + 1, x, y + 1); }
        if (x === 0 || !m[y * w + x - 1]) { add(x, y + 1, x, y); }
      }
    }
    if (first < 0) { return null; }
    var sx = first % w, sy = (first - sx) / w;
    var pts = [], cx = sx, cy = sy, dx = 1, dy = 0, guard = 0, limit = 4 * (w + h) * 40;
    // Start with the top edge of the first pixel (it has nothing above it), heading east.
    pts.push([cx, cy]);
    cx += 1;
    while (!(cx === sx && cy === sy) && guard++ < limit) {
      pts.push([cx, cy]);
      var options = next[key(cx, cy)];
      if (!options || !options.length) { return null; }
      var pick = options[0];
      if (options.length > 1) {
        // A corner where two parts touch: keep to the outside (turn left of the way we came).
        var bestTurn = -9;
        options.forEach(function (o) {
          var ox = o[0] - cx, oy = o[1] - cy;
          var turn = -(dx * oy - dy * ox);      // clockwise path, y down: larger = more to the left
          if (turn > bestTurn) { bestTurn = turn; pick = o; }
        });
      }
      dx = pick[0] - cx; dy = pick[1] - cy;
      cx = pick[0]; cy = pick[1];
    }
    if (guard >= limit) { return null; }
    return pts;
  }

  function perpendicular(p, a, b) {
    var dx = b[0] - a[0], dy = b[1] - a[1], len2 = dx * dx + dy * dy;
    if (len2 === 0) { return Math.hypot(p[0] - a[0], p[1] - a[1]); }
    var t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2));
    return Math.hypot(p[0] - (a[0] + t * dx), p[1] - (a[1] + t * dy));
  }

  // Ramer-Douglas-Peucker on an open run of points.
  function rdp(pts, eps) {
    if (pts.length < 3) { return pts.slice(); }
    var keep = new Uint8Array(pts.length), stack = [[0, pts.length - 1]];
    keep[0] = 1; keep[pts.length - 1] = 1;
    while (stack.length) {
      var seg = stack.pop(), a = seg[0], b = seg[1], far = -1, fd = 0;
      for (var i = a + 1; i < b; i++) {
        var d = perpendicular(pts[i], pts[a], pts[b]);
        if (d > fd) { fd = d; far = i; }
      }
      if (far >= 0 && fd > eps) { keep[far] = 1; stack.push([a, far], [far, b]); }
    }
    var out = [];
    for (var k = 0; k < pts.length; k++) { if (keep[k]) { out.push(pts[k]); } }
    return out;
  }

  // A closed ring: split at the two points furthest apart so the ends are corners.
  function simplifyRing(pts, eps) {
    if (pts.length < 8) { return pts; }
    var a = 0, b = 0, best = -1, i;
    for (i = 1; i < pts.length; i++) {
      var d = Math.hypot(pts[i][0] - pts[0][0], pts[i][1] - pts[0][1]);
      if (d > best) { best = d; a = i; }
    }
    best = -1;
    for (i = 0; i < pts.length; i++) {
      var d2 = Math.hypot(pts[i][0] - pts[a][0], pts[i][1] - pts[a][1]);
      if (d2 > best) { best = d2; b = i; }
    }
    var lo = Math.min(a, b), hi = Math.max(a, b);
    var one = rdp(pts.slice(lo, hi + 1), eps);
    var two = rdp(pts.slice(hi).concat(pts.slice(0, lo + 1)), eps);
    return one.slice(0, -1).concat(two.slice(0, -1));
  }

  // data: RGBA pixels of a w x h picture. seed: [x, y] a point in or beside the building (its label).
  // opts: { reach: how far from the seed the building colour may be (pixels), minArea, maxArea (pixels),
  //         tol, eps }. Returns { ring: [[x, y], ...], area, touchesEdge } or null.
  function trace(data, w, h, seed, opts) {
    opts = opts || {};
    var sx = Math.round(seed[0]), sy = Math.round(seed[1]);
    if (!(sx >= 0 && sx < w && sy >= 0 && sy < h)) { return null; }
    var mask = fillMask(data, w, h, opts.tol === undefined ? 9 : opts.tol);
    var core = erode(mask, w, h);
    var start = nearestSet(core, w, h, sx, sy, opts.reach || 24);
    if (start < 0) { return null; }
    var comp = component(core, w, h, start);
    comp = dilateWithin(comp, w, h, mask);
    comp = fillHoles(comp, w, h);
    var area = 0, k, touches = false, x, y;
    for (k = 0; k < comp.length; k++) { area += comp[k]; }
    if (area < (opts.minArea || 400) || area > (opts.maxArea || 1e9)) { return null; }
    for (x = 0; x < w; x++) { if (comp[x] || comp[(h - 1) * w + x]) { touches = true; break; } }
    if (!touches) { for (y = 0; y < h; y++) { if (comp[y * w] || comp[y * w + w - 1]) { touches = true; break; } } }
    var ring = contour(comp, w, h);
    if (!ring || ring.length < 4) { return null; }
    ring = simplifyRing(ring, opts.eps || 1.5);
    if (ring.length < 3) { return null; }
    return { ring: ring, area: area, touchesEdge: touches };
  }

  // ---- Finding the label of a place among the words read off the picture --------------------------

  function squash(text) { return String(text || '').toLowerCase().replace(/[^a-z0-9]/g, ''); }

  // boxes: [{t, x, y, w, h}] in picture pixels. Returns the box whose text is the place's label
  // ("Blk 37", "Munch", ...) nearest to (cx, cy), or null.
  function findLabel(boxes, place, cx, cy) {
    var nameKey = squash(place.name), wantBlock = place.kind === 'block' && place.mark ? String(place.mark) : '';
    var best = null, bd = 1e18;
    (boxes || []).forEach(function (b) {
      var t = squash(b.t), ok = false;
      if (!t) { return; }
      if (wantBlock) {
        ok = t === 'blk' + wantBlock || t === 'block' + wantBlock;
      } else if (nameKey.length >= 4) {
        ok = t === nameKey || (t.length >= 5 && nameKey.indexOf(t) === 0) || (t.length >= 6 && t.indexOf(nameKey) >= 0);
      }
      if (!ok) { return; }
      var d = Math.hypot(b.x + b.w / 2 - cx, b.y + b.h / 2 - cy);
      if (d < bd) { bd = d; best = b; }
    });
    return best;
  }

  root.NPOutline = { trace: trace, findLabel: findLabel, fillMask: fillMask, contour: contour, FILL: FILL };
  if (typeof module !== 'undefined' && module.exports) { module.exports = root.NPOutline; }
})(typeof window !== 'undefined' ? window : (typeof globalThis !== 'undefined' ? globalThis : this));
