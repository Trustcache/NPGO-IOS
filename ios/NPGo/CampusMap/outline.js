// The outline of a building, taken from the map's own tile pictures.
//
// The map's buildings are drawn in one flat colour (RGB 252, 248, 190). Given the pictures of the
// tiles round a place, this finds every pixel of that colour that is joined to the place and walks
// round the edge. Thin things stuck to a building (a covered walkway, a railing) are cut off. The
// outline is exactly the building the map draws, whatever other maps say.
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

  // The box round the set pixels: [x0, y0, x1, y1] (inclusive), or null when none is set. The filters
  // below only look inside it (a building fills a small part of the picture), so they give the same
  // answer much faster than going over every pixel.
  function bounds(m, w, h) {
    var x0 = w, x1 = -1, y0 = h, y1 = -1, x, y, row;
    for (y = 0; y < h; y++) {
      row = y * w;
      for (x = 0; x < w; x++) {
        if (m[row + x]) {
          if (x < x0) { x0 = x; }
          if (x > x1) { x1 = x; }
          if (y < y0) { y0 = y; }
          if (y > y1) { y1 = y; }
        }
      }
    }
    return x1 < 0 ? null : [x0, y0, x1, y1];
  }

  // The rows that hold set pixels, as indexes into the picture: [first, end), or null when none.
  function span(m, w, h) {
    var bb = bounds(m, w, h);
    return bb ? [bb[1] * w, (bb[3] + 1) * w] : null;
  }

  // Every pixel next to a set pixel, but only where the original was set too.
  function dilateWithin(m, w, h, within) {
    var out = new Uint8Array(w * h), x, y, bb = bounds(m, w, h);
    if (!bb) { return out; }
    var ya = Math.max(0, bb[1] - 1), yb = Math.min(h - 1, bb[3] + 1), xa = Math.max(0, bb[0] - 1), xb = Math.min(w - 1, bb[2] + 1);
    for (y = ya; y <= yb; y++) {
      for (x = xa; x <= xb; x++) {
        var i = y * w + x;
        if (!within[i]) { continue; }
        if (m[i] || (x > 0 && m[i - 1]) || (x < w - 1 && m[i + 1]) || (y > 0 && m[i - w]) || (y < h - 1 && m[i + w]) ||
            (x > 0 && y > 0 && m[i - w - 1]) || (x < w - 1 && y > 0 && m[i - w + 1]) ||
            (x > 0 && y < h - 1 && m[i + w - 1]) || (x < w - 1 && y < h - 1 && m[i + w + 1])) { out[i] = 1; }
      }
    }
    return out;
  }

  // Sums over square windows, for the box filters below: only the part of the picture from (ox, oy),
  // bw x bh pixels, is summed; I[(y + 1) * (bw + 1) + x + 1] is the count of set pixels above and to
  // the left of (ox + x, oy + y), the pixel itself included.
  function integral(m, w, ox, oy, bw, bh) {
    var W = bw + 1, I = new Int32Array(W * (bh + 1)), x, y;
    for (y = 0; y < bh; y++) {
      var row = 0, src = (oy + y) * w + ox, dst = (y + 1) * W + 1, up = y * W + 1;
      for (x = 0; x < bw; x++) {
        row += m[src + x];
        I[dst + x] = I[up + x] + row;
      }
    }
    return I;
  }

  // Set only where the whole square of radius r around the pixel is set. Nothing outside the box round
  // the set pixels can pass; a square that reaches past the picture does not pass either.
  function erodeBox(m, w, h, r) {
    var out = new Uint8Array(w * h), bb = bounds(m, w, h), x, y;
    if (!bb) { return out; }
    var ox = bb[0], oy = bb[1], bw = bb[2] - bb[0] + 1, bh = bb[3] - bb[1] + 1;
    var I = integral(m, w, ox, oy, bw, bh), W = bw + 1, full = (2 * r + 1) * (2 * r + 1);
    var ya = Math.max(r, oy), yb = Math.min(h - 1 - r, bb[3]), xa = Math.max(r, ox), xb = Math.min(w - 1 - r, bb[2]);
    for (y = ya; y <= yb; y++) {
      for (x = xa; x <= xb; x++) {
        // The square must lie inside the box too, or it has an unset pixel in it.
        var x0 = x - r - ox, y0 = y - r - oy, x1 = x + r - ox, y1 = y + r - oy;
        if (x0 < 0 || y0 < 0 || x1 >= bw || y1 >= bh) { continue; }
        if (I[(y1 + 1) * W + x1 + 1] - I[y0 * W + x1 + 1] - I[(y1 + 1) * W + x0] + I[y0 * W + x0] === full) { out[y * w + x] = 1; }
      }
    }
    return out;
  }

  // Set where anything within the square of radius r is set.
  function dilateBox(m, w, h, r) {
    var out = new Uint8Array(w * h), bb = bounds(m, w, h), x, y;
    if (!bb) { return out; }
    var ox = bb[0], oy = bb[1], bw = bb[2] - bb[0] + 1, bh = bb[3] - bb[1] + 1;
    var I = integral(m, w, ox, oy, bw, bh), W = bw + 1;
    var ya = Math.max(0, oy - r), yb = Math.min(h - 1, bb[3] + r), xa = Math.max(0, ox - r), xb = Math.min(w - 1, bb[2] + r);
    for (y = ya; y <= yb; y++) {
      var y0 = Math.max(0, y - r - oy), y1 = Math.min(bh - 1, y + r - oy);
      for (x = xa; x <= xb; x++) {
        var x0 = Math.max(0, x - r - ox), x1 = Math.min(bw - 1, x + r - ox);
        if (I[(y1 + 1) * W + x1 + 1] - I[y0 * W + x1 + 1] - I[(y1 + 1) * W + x0] + I[y0 * W + x0] > 0) { out[y * w + x] = 1; }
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

  // The pixels joined to start (4-connected), as a list of indices; the ones in `skip` are not taken
  // and every one found is put in `skip`.
  function flood(m, w, h, start, skip) {
    var list = [start], stack = [start];
    skip[start] = 1;
    while (stack.length) {
      var i = stack.pop(), x = i % w, y = (i - x) / w;
      if (x > 0 && m[i - 1] && !skip[i - 1]) { skip[i - 1] = 1; list.push(i - 1); stack.push(i - 1); }
      if (x < w - 1 && m[i + 1] && !skip[i + 1]) { skip[i + 1] = 1; list.push(i + 1); stack.push(i + 1); }
      if (y > 0 && m[i - w] && !skip[i - w]) { skip[i - w] = 1; list.push(i - w); stack.push(i - w); }
      if (y < h - 1 && m[i + w] && !skip[i + w]) { skip[i + w] = 1; list.push(i + w); stack.push(i + w); }
    }
    return list;
  }

  // Lettering and other marks inside the building are holes in the colour: fill them in. Only the box
  // round the shape (and a rim of one pixel) is looked at; what lies beyond it is all outside.
  function fillHoles(m, w, h) {
    var bb = bounds(m, w, h), out = new Uint8Array(w * h);
    if (!bb) { return out; }
    var xa = Math.max(0, bb[0] - 1), xb = Math.min(w - 1, bb[2] + 1), ya = Math.max(0, bb[1] - 1), yb = Math.min(h - 1, bb[3] + 1);
    var outside = new Uint8Array(w * h), stack = [], x, y;
    function seed(i) { if (!m[i] && !outside[i]) { outside[i] = 1; stack.push(i); } }
    for (x = xa; x <= xb; x++) { seed(ya * w + x); seed(yb * w + x); }
    for (y = ya; y <= yb; y++) { seed(y * w + xa); seed(y * w + xb); }
    while (stack.length) {
      var i = stack.pop(), px = i % w, py = (i - px) / w;
      if (px > xa) { seed(i - 1); }
      if (px < xb) { seed(i + 1); }
      if (py > ya) { seed(i - w); }
      if (py < yb) { seed(i + w); }
    }
    for (y = ya; y <= yb; y++) {
      for (x = xa; x <= xb; x++) { var k = y * w + x; out[k] = outside[k] ? 0 : 1; }
    }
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

  // data: RGBA pixels of a w x h picture. seed: [x, y] a point in or beside the building (where the
  // place is). opts: { reach: how far from the seed the building colour may be (pixels), open: the
  // radius (pixels) of what is cut off a building if it is thinner than that on both sides, minArea,
  // maxArea (pixels), tol, eps }. Returns { ring: [[x, y], ...], area, touchesEdge } or null.
  function trace(data, w, h, seed, opts) {
    opts = opts || {};
    var sx = Math.round(seed[0]), sy = Math.round(seed[1]);
    if (!(sx >= 0 && sx < w && sy >= 0 && sy < h)) { return null; }
    var mask = fillMask(data, w, h, opts.tol === undefined ? 9 : opts.tol);
    var core = erode(mask, w, h);
    var r = opts.open | 0;
    // The building joined to a spot: the colour joined to it, lettering filled in, and (opening) what
    // is thinner than 2r + 1 cut off: a covered walkway, a railing, a thin bridge to the next building.
    // Kept: the part nearest to the spot.
    var used = null;      // the core pixels of the buildings taken so far (what was cut off stays out)
    var merge0 = opts.merge || null, parts = opts.parts || (merge0 && merge0.parts) || null;
    var foreignPts = opts.foreign || (merge0 && merge0.foreign) || [];
    // Does the shape carry the writing of another building (its number, its name)?
    function labelledShape(shape) {
      for (var fl = 0; fl < foreignPts.length; fl++) {
        var fx = Math.round(foreignPts[fl][0]), fy = Math.round(foreignPts[fl][1]), dx, dy;
        for (dy = -6; dy <= 6; dy++) {
          for (dx = -6; dx <= 6; dx++) {
            var qx = fx + dx, qy = fy + dy;
            if (qx >= 0 && qx < w && qy >= 0 && qy < h && shape[qy * w + qx]) { return true; }
          }
        }
      }
      return false;
    }
    // A building with the narrow ways of its own. The buildings are the wide parts (what is left after
    // cutting away everything narrower than about 7 m). A narrow yellow way that ends at this building
    // (a covered link, a lift lobby, a side passage) is part of it; a narrow way that leads on to the
    // next building (a link between two blocks) is where one building stops and the next begins, so the
    // highlight is cut off there, and it is not taken. Nor is anything written with another name.
    // How likely a narrow part is a walkway (a long covered path that runs between blocks) and not a
    // piece of the building (a lift lobby, a side passage). Two things tell: how far it runs out from
    // the building, and how long it is for its width. A lobby is short and stubby; a walkway is a long
    // strip, often with a small shelter at its far end. Between 0 and 1; only given when the scale
    // (pixels in a metre) is known.
    var levels = null;
    function walkwayChance(list, touch, kind) {
      var metre = parts.metre || 0;
      if (!(metre > 0)) { return 0; }
      if (!levels) { levels = new Int16Array(w * h); }
      var front = [], next, a3, depth = 0;
      for (a3 = 0; a3 < list.length; a3++) { if (touch[list[a3]]) { levels[list[a3]] = 1; front.push(list[a3]); } }
      if (!front.length) { return 0; }
      depth = 1;
      while (front.length) {
        next = [];
        for (a3 = 0; a3 < front.length; a3++) {
          var i = front[a3], px = i % w, nb = [px > 0 ? i - 1 : -1, px < w - 1 ? i + 1 : -1, i >= w ? i - w : -1, i < w * (h - 1) ? i + w : -1];
          for (var n = 0; n < 4; n++) {
            var j = nb[n];
            if (j >= 0 && !levels[j] && kind[j]) { levels[j] = levels[i] + 1; if (levels[j] > depth) { depth = levels[j]; } next.push(j); }
          }
        }
        front = next;
      }
      var run = depth / metre, width = (list.length / depth) / metre;       // metres
      var far = Math.min(1, Math.max(0, (run - (parts.lobby || 6)) / 8));
      var long = Math.min(1, Math.max(0, (run / Math.max(width, 1) - 3) / 5));
      return 0.6 * far + 0.4 * long;
    }
    function withWays(M, x, y) {
      var r2 = Math.max(2, parts.radius | 0), q, sp = span(M, w, h);
      if (!sp) { return null; }
      var lo = sp[0], hi = sp[1];     // everything below lives in these rows: nothing is set elsewhere
      var wide = dilateBox(erodeBox(M, w, h, r2), w, h, r2);
      for (q = lo; q < hi; q++) { wide[q] = wide[q] & M[q]; }
      var inside = nearestSet(wide, w, h, x, y, opts.reach || 24);
      if (inside < 0) { return null; }
      var B = component(wide, w, h, inside), bArea = 0, other = new Uint8Array(M.length), thin = new Uint8Array(M.length);
      for (q = lo; q < hi; q++) { bArea += B[q]; other[q] = wide[q] & (B[q] ? 0 : 1); }
      for (q = lo; q < hi; q++) { thin[q] = (M[q] && !wide[q]) ? 1 : 0; }
      // What is not wide is of two kinds: the thin edge that cutting the corners of a curved or
      // irregular building leaves (it belongs to the building), and real narrow ways (about 2 m wide
      // or more). A second, smaller cut tells them apart.
      var rs = Math.max(1, parts.sliver | 0);
      var ways = dilateBox(erodeBox(thin, w, h, rs), w, h, rs);
      for (q = lo; q < hi; q++) { ways[q] = ways[q] & thin[q]; }
      ways = dilateWithin(ways, w, h, thin);
      var edge = new Uint8Array(M.length);
      for (q = lo; q < hi; q++) { edge[q] = (thin[q] && !ways[q]) ? 1 : 0; }
      var touch = dilateBox(B, w, h, 2), toOther = dilateBox(other, w, h, 3), out = new Uint8Array(B), seen = new Uint8Array(M.length);
      var cap = Math.min(parts.cap || 1e9, bArea * (parts.share || 1)), kinds = [edge, ways], kk;
      for (kk = 0; kk < kinds.length; kk++) {
        var kind = kinds[kk];
        for (q = lo; q < hi; q++) {
          if (!kind[q] || !touch[q] || seen[q]) { continue; }
          var list = flood(kind, w, h, q, seen), a2, leadsOn = false;
          if (list.length > cap) { continue; }
          if (kk === 1 && walkwayChance(list, touch, kind) >= (parts.walkway || 0.5)) { continue; }
          for (a2 = 0; a2 < list.length; a2++) { if (toOther[list[a2]]) { leadsOn = true; break; } }
          if (leadsOn) { continue; }
          var m = new Uint8Array(M.length);
          for (a2 = 0; a2 < list.length; a2++) { m[list[a2]] = 1; }
          if (labelledShape(m)) { continue; }
          for (a2 = 0; a2 < list.length; a2++) { out[list[a2]] = 1; }
        }
      }
      return fillHoles(out, w, h);
    }
    function cut(x, y) {
      var start = nearestSet(core, w, h, x, y, opts.reach || 24);
      if (start < 0) { return null; }
      var c = component(core, w, h, start);
      if (used) {
        var cs = span(c, w, h);
        if (cs) { for (var u = cs[0]; u < cs[1]; u++) { used[u] = used[u] | c[u]; } }
      }
      c = dilateWithin(c, w, h, mask);
      c = fillHoles(c, w, h);
      if (parts) {
        var ways = withWays(c, x, y);
        if (ways) { return ways; }
      }
      if (r > 0) {
        var opened = dilateBox(erodeBox(c, w, h, r), w, h, r);
        for (var q = 0; q < opened.length; q++) { opened[q] = opened[q] & c[q]; }
        var inside = nearestSet(opened, w, h, x, y, opts.reach || 24);
        if (inside >= 0) { c = component(opened, w, h, inside); }
      }
      return c;
    }
    // The narrow parts of a finished shape (what is left after cutting away everything wider than about
    // 7 m) that run a long way out for their width are walkways. A short, stubby one is a lift lobby or
    // a side passage, and stays. Same scoring as walkwayChance, measured by the length of the part.
    function dropWalkways(shape) {
      var r2 = Math.max(2, parts.radius | 0), q, sp = span(shape, w, h);
      if (!sp) { return shape; }
      var wideP = dilateBox(erodeBox(shape, w, h, r2), w, h, r2), thinP = new Uint8Array(shape.length), any = false;
      for (q = sp[0]; q < sp[1]; q++) { wideP[q] = wideP[q] & shape[q]; thinP[q] = (shape[q] && !wideP[q]) ? 1 : 0; if (thinP[q]) { any = true; } }
      if (!any) { return shape; }
      var rs = Math.max(1, parts.sliver | 0), ways = dilateBox(erodeBox(thinP, w, h, rs), w, h, rs);
      for (q = sp[0]; q < sp[1]; q++) { ways[q] = ways[q] & thinP[q]; }
      ways = dilateWithin(ways, w, h, thinP);
      var touchW = dilateBox(wideP, w, h, 2), seenW = new Uint8Array(shape.length), out = new Uint8Array(shape), removed = false, metre = parts.metre;
      for (q = sp[0]; q < sp[1]; q++) {
        if (!ways[q] || !touchW[q] || seenW[q]) { continue; }
        var list = flood(ways, w, h, q, seenW), minX = w, maxX = 0, minY = h, maxY = 0, t;
        for (t = 0; t < list.length; t++) {
          var lx = list[t] % w, ly = (list[t] - lx) / w;
          if (lx < minX) { minX = lx; } if (lx > maxX) { maxX = lx; }
          if (ly < minY) { minY = ly; } if (ly > maxY) { maxY = ly; }
        }
        var run = Math.hypot(maxX - minX + 1, maxY - minY + 1) / metre, width = list.length / (run * metre) / metre;
        var chance = 0.6 * Math.min(1, Math.max(0, (run - (parts.lobby || 6)) / 8)) + 0.4 * Math.min(1, Math.max(0, (run / Math.max(width, 1) - 3) / 5));
        if (chance < (parts.walkway || 0.5)) { continue; }
        for (t = 0; t < list.length; t++) { out[list[t]] = 0; }
        removed = true;
      }
      if (!removed) { return shape; }
      // What hung on to the walkway (its shelter) is no longer joined: only what is joined to the spot stays.
      var keep = nearestSet(out, w, h, sx, sy, opts.reach || 24);
      return keep >= 0 ? fillHoles(component(out, w, h, keep), w, h) : shape;
    }
    if (opts.merge) { used = new Uint8Array(w * h); }
    var comp = cut(sx, sy);
    if (!comp) { return null; }
    var baseArea = 0;
    for (var ba = 0; ba < comp.length; ba++) { baseArea += comp[ba]; }
    // Other spots that belong to the same building (the school's name written on a part of it that the
    // map draws as a separate shape, a hair-line away): their shapes join it, if they touch it.
    var also = opts.also || [], join = Math.max(1, opts.join | 0), a, k, x, y;
    if (also.length) {
      var near = dilateBox(comp, w, h, 2 * join), merged = false;   // the closing below bridges a gap of up to 2 x join
      for (a = 0; a < also.length; a++) {
        var ax = Math.round(also[a][0]), ay = Math.round(also[a][1]);
        if (!(ax >= 0 && ax < w && ay >= 0 && ay < h)) { continue; }
        var more = cut(ax, ay);
        if (!more) { continue; }
        var touching = false;
        for (k = 0; k < more.length; k++) { if (more[k] && near[k]) { touching = true; break; } }
        if (!touching) { continue; }
        for (k = 0; k < more.length; k++) { comp[k] = comp[k] | more[k]; }
        merged = true;
      }
      if (merged) {
        // The hair-line between the shapes closes.
        var closed = erodeBox(dilateBox(comp, w, h, join), w, h, join);
        for (k = 0; k < closed.length; k++) { comp[k] = comp[k] | closed[k]; }
        comp = fillHoles(comp, w, h);
      }
    }
    // The whole building: a building is often drawn as several shapes with a hair-line between them
    // (wings, a lecture theatre block, a part with its own roof). The shapes that touch it, and that
    // carry the name of another building ("Blk 71"), stay out; the rest are part of it.
    if (opts.merge) {
      var mg = opts.merge, jn = Math.max(1, mg.join | 0), grown = new Uint8Array(comp), total = baseArea, round;
      var limit = Math.min(opts.maxArea || 1e9, baseArea * (mg.growth || 2.2)), pieceLimit = baseArea * (mg.maxPiece || 1.3);
      var changed = false;
      for (round = 0; round < (mg.rounds || 1); round++) {
        var zone = dilateBox(grown, w, h, 2 * jn + 2), taken = 0, any = false, tries = 0;
        for (k = 0; k < core.length && tries < 16; k++) {
          if (!core[k] || used[k] || !zone[k]) { continue; }
          tries++;
          var piece = flood(core, w, h, k, used);
          if (piece.length < (mg.minPiece || 40)) { continue; }
          var pm = new Uint8Array(w * h);
          for (a = 0; a < piece.length; a++) { pm[piece[a]] = 1; }
          var shape = fillHoles(dilateWithin(pm, w, h, mask), w, h), sa = 0;
          for (a = 0; a < shape.length; a++) { sa += shape[a]; }
          // A part of the building, not a bigger building beside it.
          if (labelledShape(shape) || sa > pieceLimit || total + sa > limit) { continue; }
          for (a = 0; a < shape.length; a++) { grown[a] = grown[a] | shape[a]; }
          total += sa; any = true; changed = true;
          if (++taken >= (mg.pieces || 8)) { break; }
        }
        if (!any) { break; }
      }
      if (changed) {
        var closed2 = erodeBox(dilateBox(grown, w, h, jn), w, h, jn);
        for (k = 0; k < closed2.length; k++) { grown[k] = grown[k] | closed2[k]; }
        grown = fillHoles(grown, w, h);
        if (r > 0) {
          var op2 = dilateBox(erodeBox(grown, w, h, r), w, h, r);
          for (k = 0; k < op2.length; k++) { op2[k] = op2[k] & grown[k]; }
          var in2 = nearestSet(op2, w, h, sx, sy, opts.reach || 24);
          if (in2 >= 0) { grown = component(op2, w, h, in2); }
        }
        comp = grown;
      }
    }
    // Walkways that came in with a neighbouring shape (the map draws a covered walkway as part of the
    // shape beside it): the long narrow strips that hang off the building are taken out again, and
    // whatever they led to with them.
    if (parts && parts.metre > 0) { comp = dropWalkways(comp); }
    var area = 0, touches = false;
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

  // ---- The words the map writes on its buildings ("Blk 16") -----------------------------------------
  // The app reads the words off the tile pictures and hands them over as boxes {t, x, y, w, h} in
  // picture pixels. These find the building a label belongs to.

  function squash(text) { return String(text || '').toLowerCase().replace(/[^a-z0-9]/g, ''); }

  var BLK = /^(?:b[l1i|]k|block)\.?$/i, BLK_NUM = /^(?:b[l1i|]k|block)\.?\s*(\d{1,3}[a-z]?)$/i, NUM = /^\d{1,3}[a-z]?$/i;

  // The block labels: [{n: '16', x, y, w, h}] with the centre of each label. A label the reader
  // split in two ("Blk", "16") is put back together.
  function blockLabels(boxes) {
    var out = [], list = boxes || [], i, j;
    for (i = 0; i < list.length; i++) {
      var b = list[i], t = String(b.t || '').trim(), m = BLK_NUM.exec(t);
      if (m) { out.push({ n: m[1].toUpperCase(), x: b.x + b.w / 2, y: b.y + b.h / 2, w: b.w, h: b.h }); continue; }
      if (!BLK.test(t)) { continue; }
      for (j = 0; j < list.length; j++) {
        var c = list[j], ct = String(c.t || '').trim();
        if (j !== i && NUM.test(ct) && Math.abs(c.y + c.h / 2 - (b.y + b.h / 2)) < b.h * 0.7 &&
            c.x >= b.x + b.w * 0.5 && c.x - (b.x + b.w) < b.h * 2) {
          out.push({ n: ct.toUpperCase(), x: (b.x + c.x + c.w) / 2, y: b.y + b.h / 2, w: c.x + c.w - b.x, h: b.h });
          break;
        }
      }
    }
    return out;
  }

  // Where the label of a place is, nearest to (cx, cy): {x, y, w, h} (the centre), or null. A block
  // is found by its number, any other place by its name.
  function findLabel(boxes, place, cx, cy) {
    var best = null, bd = 1e18, d;
    if (place.kind === 'block' && place.mark) {
      var want = String(place.mark).toUpperCase();
      blockLabels(boxes).forEach(function (l) {
        if (l.n !== want) { return; }
        d = Math.hypot(l.x - cx, l.y - cy);
        if (d < bd) { bd = d; best = l; }
      });
      return best;
    }
    var nameKey = squash(place.name);
    if (nameKey.length < 4) { return null; }
    (boxes || []).forEach(function (b) {
      var t = squash(b.t);
      if (!t) { return; }
      var ok = t === nameKey || (t.length >= 5 && nameKey.indexOf(t) === 0) || (t.length >= 6 && t.indexOf(nameKey) >= 0);
      if (!ok) { return; }
      d = Math.hypot(b.x + b.w / 2 - cx, b.y + b.h / 2 - cy);
      if (d < bd) { bd = d; best = { x: b.x + b.w / 2, y: b.y + b.h / 2, w: b.w, h: b.h }; }
    });
    return best;
  }

  // Where a school writes its name on the map ("Sch of Business" / "& Accountancy"), within maxd of
  // (cx, cy): [{x, y, w, h}] (centres). The school's building can be drawn in more than one piece; the
  // name is on one of them and the block number on another.
  var GENERIC = /^(block|school|studies|technology|science|sciences)$/;
  function schoolLabels(boxes, place, cx, cy, maxd) {
    var words = String(place && place.detail || '').toLowerCase().split(/[^a-z]+/).filter(function (w) { return w.length >= 5 && !GENERIC.test(w); });
    var out = [];
    if (!words.length) { return out; }
    (boxes || []).forEach(function (b) {
      var t = squash(b.t);
      if (t.length < 5 || !words.some(function (w) { return t.indexOf(w) >= 0; })) { return; }
      var x = b.x + b.w / 2, y = b.y + b.h / 2;
      if (maxd && Math.hypot(x - cx, y - cy) > maxd) { return; }
      out.push({ x: x, y: y, w: b.w, h: b.h });
    });
    return out;
  }

  // Is the point inside the ring ([[x, y], ...])?
  function pointInRing(ring, x, y) {
    var inside = false, i, j = ring.length - 1;
    for (i = 0; i < ring.length; i++) {
      var xi = ring[i][0], yi = ring[i][1], xj = ring[j][0], yj = ring[j][1];
      if ((yi > y) !== (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi) { inside = !inside; }
      j = i;
    }
    return inside;
  }

  // A place named for several units at once ("LT 76-79", "Lecture Theatres 1 to 4"): the map draws it as
  // several shapes side by side, so every shape beside the first one is part of it, whatever its size.
  function isGroup(name) {
    return /\b\d{1,3}\s*(?:-|\u2013|to)\s*\d{1,3}\b/i.test(String(name || ''));
  }

  root.NPOutline = {
    trace: trace, fillMask: fillMask, contour: contour, FILL: FILL,
    squash: squash, blockLabels: blockLabels, findLabel: findLabel, schoolLabels: schoolLabels, pointInRing: pointInRing, isGroup: isGroup
  };
  if (typeof module !== 'undefined' && module.exports) { module.exports = root.NPOutline; }
})(typeof window !== 'undefined' ? window : (typeof globalThis !== 'undefined' ? globalThis : this));
