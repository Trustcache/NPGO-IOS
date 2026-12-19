// The places on Ngee Ann's own campus map (the one with the numbered, coloured pins), put on the
// OpenStreetMap places the app downloads.
//
// The official map has no coordinates, so its pixels are laid over the real map: many of its
// buildings (Blk 4, Blk 52, ...) are also in OpenStreetMap, and from those pairs the best turn,
// scale and shift is worked out (wrong pairs, like another "Block 4" across the road, are thrown
// out). The same shift then gives a place on the real map to everything else on the official map:
// gates, the bus stop, car parks. A place OpenStreetMap also knows keeps OpenStreetMap's position.
// Only places inside the campus are kept; the rest of the list (shops across the road, King
// Albert Park, ...) is dropped.
(function (root) {
  'use strict';

  var LAT0 = 1.3331, LNG0 = 103.7727;
  var M_LAT = 110574;
  var M_LNG = 111320 * Math.cos(LAT0 * Math.PI / 180);

  function toXY(lat, lng) { return { x: (lng - LNG0) * M_LNG, y: (lat - LAT0) * M_LAT }; }
  function toLL(x, y) { return { lat: LAT0 + y / M_LAT, lng: LNG0 + x / M_LNG }; }

  // The same spelling the app searches with (lower case, no accents, "Blk" and "Block" alike).
  function norm(text) {
    var key = String(text || '').toLowerCase();
    try { key = key.normalize('NFD').replace(/[\u0300-\u036f]/g, ''); } catch (e) {}
    key = key.replace(/(^|[^a-z])(?:blk|block)s?\.?(?![a-z])\s*/g, '$1block ');
    return key.split(/\s+/).filter(Boolean).join(' ');
  }

  // ---- What is on the official map. px, py are pixels of the official picture (y down). --------

  // The twelve numbered, coloured buildings of its legend.
  var SCHOOLS = [
    { num: 1,  block: '1',  name: 'Blk 1',  detail: 'Admin Block',                               alt: 'Admin Atrium Library',                                  color: '#000000', px: 727.0, py: 938.0 },
    { num: 2,  block: '72', name: 'Blk 72', detail: 'Business & Accountancy',                    alt: 'BA SBA School of Business and Accountancy',             color: '#A4233B', px: 457.6, py: 801.9, test: /business\s*(&|and)\s*accountancy/ },
    { num: 3,  block: '34', name: 'Blk 34', detail: 'Design & Environment',                      alt: 'DE SDE School of Design and Environment',               color: '#B2CF53', px: 674.8, py: 502.0, test: /design\s*(&|and)\s*environment/ },
    { num: 4,  block: '5',  name: 'Blk 5',  detail: 'Dialogue in the Dark',                      alt: 'DID',                                                   color: '#000000', px: 817.0, py: 925.0, test: /dialogue in the dark/ },
    { num: 5,  block: '7',  name: 'Blk 7',  detail: 'Engineering (East)',                        alt: 'ENG SEG School of Engineering East',                    color: '#469CBE', px: 879.9, py: 924.6 },
    { num: 6,  block: '37', name: 'Blk 37', detail: 'Engineering (West)',                        alt: 'ENG SEG School of Engineering West',                    color: '#469CBE', px: 540.3, py: 385.5 },
    { num: 7,  block: '58', name: 'Blk 58', detail: 'Humanities & Interdisciplinary Studies',    alt: 'HIS SHIS Humanities and Interdisciplinary Studies',     color: '#53B6B4', px: 630.5, py: 641.1, test: /interdisciplinary studies/ },
    { num: 8,  block: '81', name: 'Blk 81', detail: 'Health Sciences',                           alt: 'HS SHS School of Health Sciences',                      color: '#398346', px: 211.0, py: 637.3, test: /health sciences/ },
    { num: 9,  block: '52', name: 'Blk 52', detail: 'Film & Media Studies',                      alt: 'FMS SFMS School of Film and Media Studies',             color: '#9F2E8A', px: 445.2, py: 707.8, test: /film\s*(&|and)\s*media/ },
    { num: 10, block: '31', name: 'Blk 31', detail: 'InfoComm Technology',                       alt: 'ICT IIT SIT School of InfoComm Technology',             color: '#652D88', px: 697.8, py: 608.3, test: /infocomm/ },
    { num: 11, block: '83', name: 'Blk 83', detail: 'Life Sciences & Chemical Technology',       alt: 'LS LSCT CT School of Life Sciences and Chemical Technology', color: '#E16E40', px: 278.0, py: 710.4, test: /life sciences/ },
    { num: 12, block: '50', name: 'Blk 50', detail: 'CET Academy',                               alt: 'CET',                                                   color: '#2C6053', px: 402.7, py: 519.8, test: /cet academy/ }
  ];

  // Other numbered blocks of the official map: only used to line the two maps up.
  var ANCHORS = [
    { block: '4', px: 752, py: 815 }, { block: '6', px: 808, py: 815 }, { block: '8', px: 872, py: 815 },
    { block: '16', px: 1053, py: 890 }, { block: '18', px: 952, py: 757 }, { block: '20', px: 886, py: 716 },
    { block: '22', px: 829, py: 660 }, { block: '23', px: 753, py: 705 }, { block: '25', px: 750, py: 632 },
    { block: '27', px: 689, py: 710 }, { block: '30', px: 770, py: 568 }, { block: '35', px: 614, py: 475 },
    { block: '39', px: 571, py: 275 }, { block: '40', px: 510, py: 225 }, { block: '43', px: 490, py: 140 },
    { block: '44', px: 441, py: 175 }, { block: '46', px: 425, py: 367 }, { block: '47', px: 475, py: 325 },
    { block: '51', px: 510, py: 580 }, { block: '53', px: 407, py: 680 }, { block: '54', px: 361, py: 654 },
    { block: '56', px: 631, py: 805 }, { block: '71', px: 364, py: 860 }, { block: '73', px: 510, py: 885 },
    { block: '75', px: 333, py: 830 }, { block: '80', px: 254, py: 630 }, { block: '82', px: 235, py: 712 }
  ];

  function carPark(letter, hx, hy) {
    return { id: 'lmcar' + letter.toLowerCase(), kind: 'car', name: 'Car Park ' + letter, detail: 'Car park',
             alt: 'carpark parking ' + letter, px: hx, py: hy + 27, mark: letter };
  }

  var OTHERS = [
    { id: 'lmgate2', kind: 'gate', name: 'Gate 2', detail: 'Gate', alt: 'entrance exit', px: 495, py: 1084, test: /(^|\s)gate 2\b/, r: 60 },
    { id: 'lmgate3', kind: 'gate', name: 'Gate 3', detail: 'Gate', alt: 'entrance exit', px: 293, py: 806, test: /(^|\s)gate 3\b/, r: 60 },
    { id: 'lmgate4', kind: 'gate', name: 'Gate 4', detail: 'Gate', alt: 'entrance exit', px: 1139, py: 850, test: /(^|\s)gate 4\b/, r: 60 },
    { id: 'lmmain', kind: 'entrance', name: 'Main Entrance', detail: 'Clementi Road', alt: 'entrance', px: 657, py: 1075 },
    { id: 'lmbus', kind: 'bus', name: 'Bus Stop', detail: 'Outside the Main Entrance', alt: 'Ngee Ann Poly bus stop Clementi Road',
      px: 569, py: 1078, r: 120, test: /ngee ann/, not: /^opp\b/ },
    carPark('A', 793, 1023), carPark('B', 942, 985), carPark('C', 900, 807), carPark('D', 816, 594),
    carPark('E', 535, 138), carPark('F', 365, 238), carPark('G', 408, 413), carPark('H', 166, 440),
    carPark('J', 340, 562), carPark('K', 110, 661), carPark('L', 329, 678), carPark('M', 443, 513),
    carPark('N', 567, 605), carPark('O', 346, 958), carPark('P', 588, 810), carPark('R', 408, 836),
    { id: 'lmmakan', kind: 'food', name: 'Makan Place', detail: 'Food', alt: 'canteen food court', px: 422, py: 580, test: /makan place/, r: 80 },
    { id: 'lmfoodclub', kind: 'food', name: 'Food Club', detail: 'Food', alt: 'canteen food court', px: 826, py: 735, test: /food club/, r: 80 },
    { id: 'lmmunch', kind: 'food', name: 'Munch', detail: 'Food', alt: 'canteen', px: 440, py: 957, test: /^munch\b/, r: 80 },
    { id: 'lmconvention', kind: 'facility', name: 'Convention Centre', detail: 'Blk 68 · LT 68A–E', alt: 'Blk 68 LT 68A LT 68B LT 68C LT 68D LT 68E convention ctr',
      px: 553, py: 725, test: /convention/, block: '68', r: 90 },
    { id: 'lmsports', kind: 'facility', name: 'Sports Complex', detail: 'Sports', alt: 'gym', px: 1080, py: 945, test: /sports complex/, r: 100 },
    { id: 'lmmainfield', kind: 'facility', name: 'Main Field', detail: 'Sports', alt: 'field track', px: 1081, py: 1005, test: /main field/, r: 100 },
    { id: 'lmpool', kind: 'facility', name: 'Swimming Pool', detail: 'Sports', alt: '', px: 990, py: 865, test: /swimming pool/, r: 80 },
    { id: 'lmadminfield', kind: 'facility', name: 'Admin Field', detail: 'Field', alt: '', px: 567, py: 1000, test: /admin field/, r: 100 },
    { id: 'lmtraining', kind: 'facility', name: 'Training Field', detail: 'Field', alt: '', px: 260, py: 498, test: /training field/, r: 100 },
    { id: 'lmsolar', kind: 'facility', name: 'Solar Tech Centre', detail: 'Building', alt: '', px: 611, py: 336, test: /solar tech/, r: 80 },
    { id: 'lmaerospace', kind: 'facility', name: 'Aerospace Hub', detail: 'Building', alt: '', px: 470, py: 410, test: /aerospace hub/, r: 100 },
    { id: 'lmhouse', kind: 'facility', name: 'The House', detail: 'Building', alt: 'LT 71A LT 71B LT 71C LT 71D', px: 352, py: 790, test: /^the house$/, r: 80 },
    { id: 'lmmusicbox', kind: 'facility', name: 'Music Box', detail: 'Building', alt: 'musicbox', px: 475, py: 915, test: /music\s*box/, r: 80 }
  ];

  // Not Ngee Ann, but close enough to the campus to turn up in the same box.
  var NOT_NP = /\b(sim hq|suss|university of social sciences|far east flora|maju camp|children'?s aid|melrose|king albert|kap)\b|^opp\b/;

  var CENTRE = toXY(1.33312541737433, 103.772690459158);
  var FALLBACK_RADIUS = 450;    // metres, when the two maps could not be lined up
  var HULL_MARGIN = 25;         // metres around the outermost places of the official map
  var MAX_FROM_CENTRE = 700;

  // ---- Lining the two maps up -----------------------------------------------------------------

  function blockNumber(item) {
    var m = /^block (\d+)(?![0-9a-z])/.exec(item.key);
    if (m) { return m[1]; }
    if (/^\d+$/.test(item.p.alt || '') && /building/i.test(item.p.detail || '')) { return item.p.alt; }
    return '';
  }

  // z = px - i*py ; w = east + i*north ; w = c*z + t   (turn and scale c, shift t)
  function similarity(z1, w1, z2, w2) {
    var dzx = z1.x - z2.x, dzy = z1.y - z2.y;
    var den = dzx * dzx + dzy * dzy;
    if (den < 1e-9) { return null; }
    var dwx = w1.x - w2.x, dwy = w1.y - w2.y;
    var c = { x: (dwx * dzx + dwy * dzy) / den, y: (dwy * dzx - dwx * dzy) / den };
    var t = { x: w1.x - (c.x * z1.x - c.y * z1.y), y: w1.y - (c.x * z1.y + c.y * z1.x) };
    return { c: c, t: t };
  }

  function applySim(m, z) {
    return { x: m.c.x * z.x - m.c.y * z.y + m.t.x, y: m.c.x * z.y + m.c.y * z.x + m.t.y };
  }

  function fitSimilarity(pairs) {
    var n = pairs.length, zx = 0, zy = 0, wx = 0, wy = 0, i;
    for (i = 0; i < n; i++) { zx += pairs[i].z.x; zy += pairs[i].z.y; wx += pairs[i].w.x; wy += pairs[i].w.y; }
    zx /= n; zy /= n; wx /= n; wy /= n;
    var num = { x: 0, y: 0 }, den = 0;
    for (i = 0; i < n; i++) {
      var a = { x: pairs[i].z.x - zx, y: pairs[i].z.y - zy };
      var b = { x: pairs[i].w.x - wx, y: pairs[i].w.y - wy };
      num.x += a.x * b.x + a.y * b.y;          // conj(a) * b
      num.y += a.x * b.y - a.y * b.x;
      den += a.x * a.x + a.y * a.y;
    }
    if (den < 1e-9) { return null; }
    var c = { x: num.x / den, y: num.y / den };
    return { c: c, t: { x: wx - (c.x * zx - c.y * zy), y: wy - (c.x * zy + c.y * zx) } };
  }

  // Full affine (the official map may be a little stretched): e = a*px + b*py + tx, n = c*px + d*py + ty.
  function solve(A, b) {
    var n = b.length, i, j, k;
    var M = [];
    for (i = 0; i < n; i++) { M.push(A[i].slice().concat([b[i]])); }
    for (i = 0; i < n; i++) {
      var piv = i;
      for (j = i + 1; j < n; j++) { if (Math.abs(M[j][i]) > Math.abs(M[piv][i])) { piv = j; } }
      if (Math.abs(M[piv][i]) < 1e-9) { return null; }
      var tmp = M[i]; M[i] = M[piv]; M[piv] = tmp;
      for (j = i + 1; j < n; j++) {
        var f = M[j][i] / M[i][i];
        for (k = i; k <= n; k++) { M[j][k] -= f * M[i][k]; }
      }
    }
    var x = new Array(n);
    for (i = n - 1; i >= 0; i--) {
      var s = M[i][n];
      for (j = i + 1; j < n; j++) { s -= M[i][j] * x[j]; }
      x[i] = s / M[i][i];
    }
    return x;
  }

  function fitAffine(pairs) {
    var A = [[0, 0, 0], [0, 0, 0], [0, 0, 0]], be = [0, 0, 0], bn = [0, 0, 0], i, r, c;
    for (i = 0; i < pairs.length; i++) {
      var row = [pairs[i].p.x, pairs[i].p.y, 1];
      for (r = 0; r < 3; r++) {
        for (c = 0; c < 3; c++) { A[r][c] += row[r] * row[c]; }
        be[r] += row[r] * pairs[i].w.x;
        bn[r] += row[r] * pairs[i].w.y;
      }
    }
    var e = solve(A, be), n = solve(A, bn);
    if (!e || !n) { return null; }
    return { e: e, n: n };
  }

  function applyAffine(m, p) {
    return { x: m.e[0] * p.x + m.e[1] * p.y + m.e[2], y: m.n[0] * p.x + m.n[1] * p.y + m.n[2] };
  }

  function dist(a, b) { return Math.hypot(a.x - b.x, a.y - b.y); }

  // anchors: [{ p: {x: px, y: py}, cands: [{x, y} metres] }]. Returns { map(px, py) -> {x, y}, rms, used } or null.
  function lineUp(anchors) {
    var list = anchors.filter(function (a) { return a.cands.length > 0; });
    if (list.length < 5) { return null; }
    var i, j, k, l;
    function zOf(a) { return { x: a.p.x, y: -a.p.y }; }
    var best = null;
    for (i = 0; i < list.length; i++) {
      for (j = i + 1; j < list.length; j++) {
        var za = zOf(list[i]), zb = zOf(list[j]);
        if (dist(za, zb) < 150) { continue; }
        for (k = 0; k < list[i].cands.length; k++) {
          for (l = 0; l < list[j].cands.length; l++) {
            var m = similarity(za, list[i].cands[k], zb, list[j].cands[l]);
            if (!m) { continue; }
            var s = Math.hypot(m.c.x, m.c.y);
            if (s < 0.25 || s > 1.2) { continue; }
            var count = 0, sum = 0;
            for (var q = 0; q < list.length; q++) {
              var at = applySim(m, zOf(list[q])), near = 1e9;
              for (var r = 0; r < list[q].cands.length; r++) { near = Math.min(near, dist(at, list[q].cands[r])); }
              if (near <= 25) { count++; sum += near * near; }
            }
            if (!best || count > best.count || (count === best.count && sum < best.sum)) {
              best = { m: m, count: count, sum: sum };
            }
          }
        }
      }
    }
    if (!best || best.count < 5) { return null; }

    function pairsFor(apply, limit) {
      var out = [];
      list.forEach(function (a) {
        var at = apply(a), near = null, nd = 1e9;
        a.cands.forEach(function (c) { var d = dist(at, c); if (d < nd) { nd = d; near = c; } });
        if (near && nd <= limit) { out.push({ a: a, z: zOf(a), p: a.p, w: near }); }
      });
      return out;
    }

    var model = best.m, pairs = [], round;
    for (round = 0; round < 4; round++) {
      pairs = pairsFor(function (a) { return applySim(model, zOf(a)); }, round === 0 ? 25 : 18);
      if (pairs.length < 5) { return null; }
      var refit = fitSimilarity(pairs);
      if (!refit) { return null; }
      model = refit;
    }
    function rmsOf(apply) {
      var s = 0;
      pairs.forEach(function (pr) { s += Math.pow(dist(apply(pr), pr.w), 2); });
      return Math.sqrt(s / pairs.length);
    }
    var simMap = function (p) { return applySim(model, { x: p.x, y: -p.y }); };
    var rms = rmsOf(function (pr) { return simMap(pr.p); });
    var chosen = simMap, kind = 'similarity';
    if (pairs.length >= 12) {
      var aff = fitAffine(pairs);
      if (aff) {
        var affMap = function (p) { return applyAffine(aff, p); };
        var det = aff.e[0] * aff.n[1] - aff.e[1] * aff.n[0];
        var sx = Math.hypot(aff.e[0], aff.n[0]), sy = Math.hypot(aff.e[1], aff.n[1]);
        var affRms = rmsOf(function (pr) { return affMap(pr.p); });
        // Only worth it when it is clearly closer and has not turned the map over or squashed it.
        if (affRms < rms * 0.8 && sy / sx > 0.8 && sy / sx < 1.25 && Math.abs(det) > 0.01) {
          chosen = affMap; rms = affRms; kind = 'affine';
        }
      }
    }
    if (rms > 20) { return null; }
    return { map: function (px, py) { return chosen({ x: px, y: py }); }, rms: rms, used: pairs.length, kind: kind };
  }

  // ---- Inside the campus ----------------------------------------------------------------------

  function hull(points) {
    var pts = points.slice().sort(function (a, b) { return a.x - b.x || a.y - b.y; });
    function cross(o, a, b) { return (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x); }
    var lower = [], upper = [], i;
    for (i = 0; i < pts.length; i++) {
      while (lower.length >= 2 && cross(lower[lower.length - 2], lower[lower.length - 1], pts[i]) <= 0) { lower.pop(); }
      lower.push(pts[i]);
    }
    for (i = pts.length - 1; i >= 0; i--) {
      while (upper.length >= 2 && cross(upper[upper.length - 2], upper[upper.length - 1], pts[i]) <= 0) { upper.pop(); }
      upper.push(pts[i]);
    }
    upper.pop(); lower.pop();
    return lower.concat(upper);       // counter-clockwise
  }

  function segDist(p, a, b) {
    var dx = b.x - a.x, dy = b.y - a.y, len2 = dx * dx + dy * dy;
    var t = len2 === 0 ? 0 : Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2));
    return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
  }

  function nearHull(poly, p, margin) {
    if (poly.length < 3) { return false; }
    var inside = true, i;
    for (i = 0; i < poly.length; i++) {
      var a = poly[i], b = poly[(i + 1) % poly.length];
      if ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) < 0) { inside = false; break; }
    }
    if (inside) { return true; }
    for (i = 0; i < poly.length; i++) {
      if (segDist(p, poly[i], poly[(i + 1) % poly.length]) <= margin) { return true; }
    }
    return false;
  }

  // ---- Put it together ------------------------------------------------------------------------

  // raw: the places read from OpenStreetMap ({id, name, alt, detail, lat, lng}).
  // Returns { places, fit } - places is what the app searches, fit says how the maps were lined up.
  function build(raw) {
    var items = [];
    (raw || []).forEach(function (p) {
      if (!p || typeof p.lat !== 'number' || typeof p.lng !== 'number') { return; }
      var xy = toXY(p.lat, p.lng);
      items.push({ p: p, key: norm(p.name), x: xy.x, y: xy.y });
    });

    // Anchors: the blocks both maps have.
    var anchors = [];
    function addAnchor(block, px, py, test) {
      var cands = [];
      items.forEach(function (it) {
        if (blockNumber(it) === block || (test && test.test(it.key))) { cands.push({ x: it.x, y: it.y }); }
      });
      anchors.push({ p: { x: px, y: py }, cands: cands });
    }
    SCHOOLS.forEach(function (s) { addAnchor(s.block, s.px, s.py, s.test); });
    ANCHORS.forEach(function (a) { addAnchor(a.block, a.px, a.py, null); });
    var fit = lineUp(anchors);

    var out = [], taken = {};

    function place(spec, at, fromOsm) {
      var p = {
        id: spec.id, name: spec.name, alt: spec.alt || '', detail: spec.detail || '',
        lat: at.lat, lng: at.lng, kind: spec.kind, lm: 1, osm: fromOsm ? 1 : 0
      };
      if (spec.color) { p.color = spec.color; p.num = spec.num; }
      if (spec.block) { p.block = spec.block; }
      if (spec.mark) { p.mark = spec.mark; }
      return p;
    }

    function claim(spec, expected, radius) {
      var found = [];
      items.forEach(function (it) {
        if (taken[it.p.id]) { return; }
        var hit = false;
        if (spec.block && blockNumber(it) === spec.block) { hit = true; }
        if (!hit && spec.test && spec.test.test(it.key) && !(spec.not && spec.not.test(it.key))) { hit = true; }
        if (!hit) { return; }
        var d = expected ? dist(it, expected) : dist(it, CENTRE);
        if (d > (expected ? radius : FALLBACK_RADIUS)) { return; }
        found.push({ it: it, d: d, byBlock: !!(spec.block && blockNumber(it) === spec.block) });
      });
      found.sort(function (a, b) {
        if (a.byBlock !== b.byBlock) { return a.byBlock ? -1 : 1; }
        return a.d - b.d;
      });
      found.forEach(function (f) { taken[f.it.p.id] = true; });
      return found.length ? found[0].it : null;
    }

    var corners = [];
    function expectedAt(px, py) { return fit ? fit.map(px, py) : null; }

    SCHOOLS.forEach(function (s) {
      var exp = expectedAt(s.px, s.py);
      if (exp) { corners.push(exp); }
      var spec = { id: '', name: s.name, alt: s.alt, detail: s.detail, kind: 'block', color: s.color, num: s.num, block: s.block, test: s.test };
      var found = claim(spec, exp, 90);
      if (found) {
        spec.id = found.p.id;
        out.push(place(spec, { lat: found.p.lat, lng: found.p.lng }, true));
      } else if (exp) {
        spec.id = 'lmblk' + s.block;
        out.push(place(spec, toLL(exp.x, exp.y), false));
      }
    });
    ANCHORS.forEach(function (a) {
      var exp = expectedAt(a.px, a.py);
      if (exp) { corners.push(exp); }
    });
    OTHERS.forEach(function (o) {
      var exp = expectedAt(o.px, o.py);
      if (exp) { corners.push(exp); }
      var spec = { id: o.id, name: o.name, alt: o.alt, detail: o.detail, kind: o.kind, mark: o.mark, block: null, test: o.test, not: o.not };
      var found = (o.test || o.block) ? claim({ block: o.block, test: o.test, not: o.not }, exp, o.r || 90) : null;
      if (found) {
        out.push(place(spec, { lat: found.p.lat, lng: found.p.lng }, true));
      } else if (exp) {
        out.push(place(spec, toLL(exp.x, exp.y), false));
      }
    });

    // What is left of OpenStreetMap's list: only what is on the campus.
    var poly = fit ? hull(corners) : null;
    var lmKeys = {};
    out.forEach(function (l) { lmKeys[norm(l.name)] = true; });
    var rest = [];
    items.forEach(function (it) {
      if (taken[it.p.id]) { return; }
      if (NOT_NP.test(it.key)) { return; }
      var here = { x: it.x, y: it.y };
      if (poly) {
        if (!nearHull(poly, here, HULL_MARGIN) || dist(here, CENTRE) > MAX_FROM_CENTRE) { return; }
      } else if (dist(here, CENTRE) > FALLBACK_RADIUS) {
        return;
      }
      if (lmKeys[it.key]) {
        var twin = out.some(function (l) {
          var xy = toXY(l.lat, l.lng);
          return norm(l.name) === it.key && dist(xy, here) < 150;
        });
        if (twin) { return; }
      }
      rest.push(it.p);
    });

    var places = out.concat(rest);
    places.sort(function (a, b) { return a.name.localeCompare(b.name); });
    return {
      places: places,
      fit: fit ? { rms: fit.rms, used: fit.used, kind: fit.kind } : null
    };
  }

  root.NPLandmarks = {
    build: build, norm: norm, toXY: toXY, toLL: toLL, lineUp: lineUp, hull: hull, nearHull: nearHull,
    SCHOOLS: SCHOOLS, ANCHORS: ANCHORS, OTHERS: OTHERS
  };
  if (typeof module !== 'undefined' && module.exports) { module.exports = root.NPLandmarks; }
})(typeof window !== 'undefined' ? window : (typeof globalThis !== 'undefined' ? globalThis : this));
