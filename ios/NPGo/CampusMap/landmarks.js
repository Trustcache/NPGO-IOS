// The places of Ngee Ann's own campus map (the one with the coloured schools, the gates, the bus
// stop, the car parks A-R and the food places), put on the places the app downloads from
// OpenStreetMap, and a look (colour, sign) for every place so the map pins, the search list and
// the chosen pin all show the same thing.
//
// Where the places are: the official map has no coordinates, so they were read off the map the app
// itself shows (the labels of its tiles: "Blk 72", "Munch", ...) and are kept here in metres east
// and north of the map's centre. The places the tiles do not label (car parks, gates, ...) were
// carried over from the official picture with a smooth warp that was fitted on the places both
// maps have. A place OpenStreetMap also knows well (a car park area, a gate, the bus stop) pulls
// it onto OpenStreetMap's position. Only places inside the campus are kept; the rest of the list
// (shops across the road, King Albert Park, ...) is dropped.
(function (root) {
  'use strict';

  var CENTER_LAT = 1.33312541737433, CENTER_LNG = 103.772690459158;
  var M_LAT = 110574;
  var M_LNG = 111320 * Math.cos(CENTER_LAT * Math.PI / 180);

  // Metres east (x) and north (y) of the centre of the map.
  function toXY(lat, lng) { return { x: (lng - CENTER_LNG) * M_LNG, y: (lat - CENTER_LAT) * M_LAT }; }
  function toLL(x, y) { return { lat: CENTER_LAT + y / M_LAT, lng: CENTER_LNG + x / M_LNG }; }

  // The same spelling the app searches with (lower case, no accents, "Blk" and "Block" alike).
  function norm(text) {
    var key = String(text || '').toLowerCase();
    try { key = key.normalize('NFD').replace(/[\u0300-\u036f]/g, ''); } catch (e) {}
    key = key.replace(/(^|[^a-z])(?:blk|block)s?\.?(?![a-z])\s*/g, '$1block ');
    return key.split(/\s+/).filter(Boolean).join(' ');
  }

  // ---- The look of a place --------------------------------------------------------------------

  var COLORS = {
    block: '#8e8e93', gate: '#1c1c1e', entrance: '#1c1c1e', bus: '#0071a4', car: '#2f6fd6',
    food: '#ff9500', facility: '#5b7083', other: '#8e8e93'
  };

  // White writing on a dark colour, black on a light one.
  function inkFor(hex) {
    var m = /^#?([0-9a-f]{6})$/i.exec(hex || '');
    if (!m) { return '#ffffff'; }
    var v = parseInt(m[1], 16);
    var lum = (0.299 * ((v >> 16) & 255) + 0.587 * ((v >> 8) & 255) + 0.114 * (v & 255)) / 255;
    return lum > 0.65 ? '#111111' : '#ffffff';
  }

  var FOOD = /\b(restaurant|cafe|coffee|fast food|food court|canteen|bakery|ice cream|bar|pub|kiosk|hawker|food)\b/i;

  // What a place from OpenStreetMap is, from its name and what it is called there.
  function lookOf(name, detail) {
    var key = norm(name), kind = 'other', mark = '';
    var m = /^block (\d+)(?![0-9a-z])/.exec(key);
    if (m) { kind = 'block'; mark = m[1]; }
    else if (/(^|\s)gate \d/.test(key)) { kind = 'gate'; }
    else if (/^bus stop/i.test(detail || '') || /^bus stop\b/.test(key)) { kind = 'bus'; }
    else if (/^car ?park ([a-z])$/.test(key)) { kind = 'car'; mark = /^car ?park ([a-z])$/.exec(key)[1].toUpperCase(); }
    else if (/^parking/i.test(detail || '') || /\bcar ?park\b/.test(key)) { kind = 'car'; mark = 'P'; }
    else if (FOOD.test(detail || '') || FOOD.test(key)) { kind = 'food'; }
    else if (/^building$/i.test(detail || '')) { kind = 'facility'; }
    return { kind: kind, mark: mark, color: COLORS[kind], ink: inkFor(COLORS[kind]) };
  }

  // ---- What is on the official map ------------------------------------------------------------
  // Metres east and north of the map's centre, as the labels of the tiles put them.

  var BLOCKS = {
    '1': [177.1, 76.8], '4': [113.0, 99.1], '5': [173.5, 128.2], '6': [127.4, 130.5], '7': [179.1, 165.2],
    '8': [126.6, 167.2], '16': [167.2, 259.1], '18': [108.7, 212.9], '20': [71.6, 181.5], '23': [59.7, 108.7],
    '27': [58.5, 72.0], '31': [5.2, 86.8], '34': [-56.1, 80.4], '35': [-81.6, 58.5], '37': [-106.7, 10.7],
    '39': [-158.4, 43.4], '40': [-195.4, 14.7], '43': [-245.2, 14.7], '44': [-227.3, -19.5], '46': [-139.3, -51.3],
    '47': [-146.1, -14.7], '50': [-65.3, -68.1], '51': [-17.9, -34.2], '52': [41.0, -62.9], '53': [23.1, -80.4],
    '54': [-4.0, -102.3], '56': [94.3, 52.1], '58': [1.6, 40.6], '71': [98.3, -105.1], '72': [93.1, -62.5],
    '73': [132.1, -23.1], '75': [77.6, -112.2], '80': [-27.9, -154.0], '81': [-32.6, -181.1], '82': [20.7, -175.1],
    '83': [24.7, -148.5]
  };

  // The twelve coloured buildings of its legend. alt: what a student types ("BA", "ICT", ...).
  var SCHOOLS = [
    { block: '1',  detail: 'Admin Block',                            alt: 'Admin Atrium Library',                                       color: '#000000' },
    { block: '72', detail: 'Business & Accountancy',                 alt: 'BA SBA School of Business and Accountancy',                  color: '#A4233B', test: /business\s*(&|and)\s*accountancy/ },
    { block: '34', detail: 'Design & Environment',                   alt: 'DE SDE School of Design and Environment',                    color: '#B2CF53', test: /design\s*(&|and)\s*environment/ },
    { block: '5',  detail: 'Dialogue in the Dark',                   alt: 'DID',                                                        color: '#000000', test: /dialogue in the dark/ },
    { block: '7',  detail: 'Engineering (East)',                     alt: 'ENG SEG School of Engineering East',                         color: '#469CBE' },
    { block: '37', detail: 'Engineering (West)',                     alt: 'ENG SEG School of Engineering West',                         color: '#469CBE' },
    { block: '58', detail: 'Humanities & Interdisciplinary Studies', alt: 'HIS SHIS Humanities and Interdisciplinary Studies',          color: '#53B6B4', test: /interdisciplinary studies/ },
    { block: '81', detail: 'Health Sciences',                        alt: 'HS SHS School of Health Sciences',                           color: '#398346', test: /health sciences/ },
    { block: '52', detail: 'Film & Media Studies',                   alt: 'FMS SFMS School of Film and Media Studies',                  color: '#9F2E8A', test: /film\s*(&|and)\s*media/ },
    { block: '31', detail: 'InfoComm Technology',                    alt: 'ICT IIT SIT School of InfoComm Technology',                  color: '#652D88', test: /infocomm/ },
    { block: '83', detail: 'Life Sciences & Chemical Technology',    alt: 'LS LSCT CT School of Life Sciences and Chemical Technology', color: '#E16E40', test: /life sciences/ },
    { block: '50', detail: 'CET Academy',                            alt: 'CET',                                                        color: '#2C6053', test: /cet academy/ }
  ];

  function carPark(letter, e, n) {
    return { id: 'lmcar' + letter.toLowerCase(), kind: 'car', name: 'Car Park ' + letter, detail: 'Car park', mark: letter,
             alt: 'carpark parking ' + letter, e: e, n: n, test: new RegExp('^car ?park ' + letter.toLowerCase() + '$'), r: 150, snap: 'parking', snapR: 40 };
  }

  // real: read straight off the tiles (kept where the tiles show it). The others were carried over
  // from the official picture; if OpenStreetMap names the same place nearby, its position is used.
  var OTHERS = [
    { id: 'lmgate2', kind: 'gate', name: 'Gate 2', detail: 'Gate', alt: 'entrance exit', e: 221.4, n: -45.4, test: /(^|\s)gate 2\b/, r: 60, snap: 'gate', snapR: 25 },
    { id: 'lmgate3', kind: 'gate', name: 'Gate 3', detail: 'Gate', alt: 'entrance exit', e: 66.4, n: -139.5, test: /(^|\s)gate 3\b/, r: 60, snap: 'gate', snapR: 25 },
    { id: 'lmgate4', kind: 'gate', name: 'Gate 4', detail: 'Gate', alt: 'entrance exit', e: 156.0, n: 304.2, test: /(^|\s)gate 4\b/, r: 60, snap: 'gate', snapR: 25 },
    { id: 'lmmain', kind: 'entrance', name: 'Main Entrance', detail: 'Clementi Road', alt: 'entrance', e: 235.8, n: 32.7 },
    { id: 'lmbus', kind: 'bus', name: 'Bus Stop', detail: 'Outside the Main Entrance', alt: 'Ngee Ann Poly bus stop Clementi Road',
      e: 234.8, n: -9.6, real: true, test: /^ngee ann poly/, not: /^opp\b/, r: 60 },
    carPark('A', 234.2, 104.8), carPark('B', 223.9, 186.1), carPark('C', 137.5, 180.4), carPark('D', 20.3, 150.5),
    carPark('E', -223.9, 35.3), carPark('F', -191.5, -69.3), carPark('G', -101.8, -63.2), carPark('H', -115.1, -188.7),
    carPark('J', -35.3, -109.2), carPark('K', -13.9, -233.0), carPark('L', 23.6, -121.2), carPark('M', -49.0, -54.5),
    carPark('N', 4.9, 5.3), carPark('O', 153.3, -112.1), carPark('P', 113.2, 14.6), carPark('R', 108.5, -82.2),
    { id: 'lmmakan', kind: 'food', name: 'Makan Place', detail: 'Food', alt: 'canteen food court', e: -30.5, n: -68.4, test: /makan place/, r: 80 },
    { id: 'lmfoodclub', kind: 'food', name: 'Food Club', detail: 'Food', alt: 'canteen food court', e: 81.4, n: 147.0, test: /food club/, r: 80 },
    { id: 'lmmunch', kind: 'food', name: 'Munch', detail: 'Food', alt: 'canteen', e: 141.3, n: -49.8, real: true, test: /^munch\b/, r: 60 },
    { id: 'lmmusicbox', kind: 'facility', name: 'Music Box', detail: 'Building', alt: 'musicbox', e: 155.2, n: -69.3, real: true, test: /music\s*box/, r: 60 },
    { id: 'lmconvention', kind: 'facility', name: 'Convention Centre', detail: 'Blk 68 \u00b7 LT 68A\u2013E', alt: 'Blk 68 LT 68A LT 68B LT 68C LT 68D LT 68E convention ctr',
      e: 56.1, n: -6.0, real: true, test: /convention/, block: '68', r: 60 },
    { id: 'lmsports', kind: 'facility', name: 'Sports Complex', detail: 'Sports', alt: 'gym', e: 197.7, n: 263.6, test: /sports complex/, r: 100 },
    { id: 'lmmainfield', kind: 'facility', name: 'Main Field', detail: 'Sports', alt: 'field track', e: 226.9, n: 253.9, real: true, test: /main field/, r: 80, flat: true },
    { id: 'lmpool', kind: 'facility', name: 'Swimming Pool', detail: 'Sports', alt: '', e: 156.2, n: 225.9, test: /swimming pool/, r: 80 },
    { id: 'lmadminfield', kind: 'facility', name: 'Admin Field', detail: 'Field', alt: '', e: 181.1, n: -14.7, real: true, test: /admin field/, r: 60, flat: true },
    { id: 'lmtraining', kind: 'facility', name: 'Training Field', detail: 'Field', alt: '', e: -85.6, n: -140.1, real: true, test: /training field/, r: 80, flat: true },
    { id: 'lmsolar', kind: 'facility', name: 'Solar Tech Centre', detail: 'Building', alt: '', e: -131.6, n: 60.3, test: /solar tech/, r: 80 },
    { id: 'lmaerospace', kind: 'facility', name: 'Aerospace Hub', detail: 'Building', alt: '', e: -109.3, n: -27.9, test: /aerospace hub/, r: 100 },
    { id: 'lmhouse', kind: 'facility', name: 'The House', detail: 'Building', alt: 'LT 71A LT 71B LT 71C LT 71D', e: 67.1, n: -109.7, test: /^the house$/, r: 80 }
  ];

  // Not Ngee Ann, but close enough to the campus to turn up in the same box.
  var NOT_NP = /\b(sim hq|suss|university of social sciences|far east flora|maju camp|children'?s aid|melrose|king albert|kap)\b|^opp\b/;

  var FALLBACK_RADIUS = 450;    // metres from the centre, when there is nothing to measure against
  var HULL_MARGIN = 35;         // metres around the outermost places of the official map
  var MAX_FROM_CENTRE = 650;

  // ---- Helpers ----------------------------------------------------------------------------------

  function dist(a, b) { return Math.hypot(a.x - b.x, a.y - b.y); }

  function blockNumber(item) {
    var m = /^block (\d+)(?![0-9a-z])/.exec(item.key);
    if (m) { return m[1]; }
    if (/^\d+$/.test(item.p.alt || '') && /building/i.test(item.p.detail || '')) { return item.p.alt; }
    return '';
  }

  function median(list) {
    var s = list.slice().sort(function (a, b) { return a - b; }), n = s.length;
    return n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2;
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

  // The blocks OpenStreetMap has too say whether the whole map sits where it was read. Normally the
  // two agree to a few metres and nothing moves; if the places are all off the same way, by more
  // than the maps differ among themselves, everything is moved by that much.
  function calibrate(items) {
    var dx = [], dy = [];
    Object.keys(BLOCKS).forEach(function (b) {
      var at = { x: BLOCKS[b][0], y: BLOCKS[b][1] }, best = null, bd = 1e9;
      items.forEach(function (it) {
        if (blockNumber(it) !== b) { return; }
        var d = dist(it, at);
        if (d < bd) { bd = d; best = it; }
      });
      if (best && bd <= 120) { dx.push(best.x - at.x); dy.push(best.y - at.y); }
    });
    var res = { n: dx.length, x: 0, y: 0, applied: false };
    if (dx.length < 8) { return res; }
    var mx = median(dx), my = median(dy);
    var spread = median(dx.map(function (v, i) { return Math.hypot(v - mx, dy[i] - my); }));
    res.x = mx; res.y = my; res.spread = spread;
    if (Math.hypot(mx, my) > 15 && Math.hypot(mx, my) <= 150 && spread <= 12) {
      res.applied = true;
    } else {
      res.x = 0; res.y = 0;
    }
    return res;
  }

  // Pairs (place, candidate) taken nearest first, each candidate used once.
  function assign(specs, cands, radiusOf) {
    var pairs = [];
    specs.forEach(function (s) {
      cands.forEach(function (c) {
        var d = dist(s.at, c);
        if (d <= radiusOf(s)) { pairs.push({ s: s, c: c, d: d }); }
      });
    });
    pairs.sort(function (a, b) { return a.d - b.d; });
    var usedS = {}, usedC = {}, out = [];
    pairs.forEach(function (pr) {
      if (usedS[pr.s.id] || usedC[pr.c.i]) { return; }
      usedS[pr.s.id] = true; usedC[pr.c.i] = true;
      out.push(pr);
    });
    return out;
  }

  // raw: the places read from OpenStreetMap ({id, name, alt, detail, lat, lng}; "snap" ones are
  // car park areas, gates and bus stops, which only position things).
  // Returns { places, calib }: the places the app searches and shows.
  function build(raw) {
    var items = [], snaps = [];
    (raw || []).forEach(function (p) {
      if (!p || typeof p.lat !== 'number' || typeof p.lng !== 'number') { return; }
      var xy = toXY(p.lat, p.lng);
      if (p.snap) { snaps.push({ i: snaps.length, kind: p.snap, x: xy.x, y: xy.y }); }
      if (p.name) { items.push({ p: p, key: norm(p.name), x: xy.x, y: xy.y }); }
    });

    var calib = calibrate(items);
    function at(e, n) { return { x: e + calib.x, y: n + calib.y }; }

    var out = [], taken = {};

    function place(spec, pos, extra) {
      var look = lookOf(spec.name, spec.detail);
      var kind = spec.kind || look.kind;
      var color = spec.color || COLORS[kind] || COLORS.other;
      var ll = toLL(pos.x, pos.y);
      var p = {
        id: spec.id, name: spec.name, alt: spec.alt || '', detail: spec.detail || '',
        lat: ll.lat, lng: ll.lng, kind: kind, color: color, ink: inkFor(color),
        mark: spec.mark || '', lm: 1
      };
      if (spec.block) { p.block = spec.block; }
      if (spec.school) { p.school = 1; }
      if (spec.flat) { p.flat = 1; }
      if (spec.tiles) { p.tiles = 1; }
      if (extra) { Object.keys(extra).forEach(function (k) { p[k] = extra[k]; }); }
      return p;
    }

    // The OpenStreetMap entry of the same thing: by block number, or by name, near where it is.
    function claim(spec, expected, radius) {
      var found = [];
      items.forEach(function (it) {
        if (taken[it.p.id]) { return; }
        var byBlock = !!(spec.block && blockNumber(it) === spec.block);
        var hit = byBlock || !!(spec.test && spec.test.test(it.key) && !(spec.not && spec.not.test(it.key)));
        if (!hit) { return; }
        var d = dist(it, expected);
        if (d > radius) { return; }
        found.push({ it: it, d: d, byBlock: byBlock });
      });
      found.sort(function (a, b) {
        if (a.byBlock !== b.byBlock) { return a.byBlock ? -1 : 1; }
        return a.d - b.d;
      });
      found.forEach(function (f) { taken[f.it.p.id] = true; });
      return found.length ? found[0].it : null;
    }

    var corners = [];

    // The schools and the other numbered blocks of the official map.
    SCHOOLS.forEach(function (s) {
      var base = BLOCKS[s.block];
      var pos = at(base[0], base[1]);
      var spec = { id: 'lmblk' + s.block, name: 'Blk ' + s.block, alt: s.alt, detail: s.detail, kind: 'block', color: s.color,
                   mark: s.block, block: s.block, test: s.test, school: true, tiles: true };
      corners.push(pos);
      var found = claim(spec, pos, 120);
      // The place read off the tiles stands, unless OpenStreetMap has the block clearly elsewhere
      // (which would mean the reading is wrong, not the map).
      if (found && dist(found, pos) > 40 && dist(found, pos) <= 120 && /^block \d+$/.test(found.key)) {
        pos = { x: found.x, y: found.y };
      }
      out.push(place(spec, pos));
    });
    Object.keys(BLOCKS).forEach(function (b) { corners.push(at(BLOCKS[b][0], BLOCKS[b][1])); });

    var carSpecs = [], gateSpecs = [];
    var made = {};
    OTHERS.forEach(function (o) {
      var pos = at(o.e, o.n);
      corners.push(pos);
      var spec = { id: o.id, name: o.name, alt: o.alt, detail: o.detail, kind: o.kind, mark: o.mark, block: o.block || null,
                   test: o.test, not: o.not, flat: o.flat, tiles: !!(o.real && !o.flat) };
      var found = (o.test || o.block) ? claim(spec, pos, o.r || 90) : null;
      var p;
      if (found && !o.real) {
        p = place(spec, { x: found.x, y: found.y }, { osm: 1 });
      } else {
        p = place(spec, pos);
        if (o.snap) { (o.snap === 'parking' ? carSpecs : gateSpecs).push({ id: o.id, at: pos, r: o.snapR, p: p }); }
      }
      made[o.id] = p;
      out.push(p);
    });

    // Car park areas and gates OpenStreetMap has, but does not name: the nearest one (nearest pair
    // first) to a car park or gate of the official map is taken as it.
    [[carSpecs, 'parking'], [gateSpecs, 'gate']].forEach(function (group) {
      var cands = snaps.filter(function (c) { return c.kind === group[1]; });
      assign(group[0], cands, function (s) { return s.r; }).forEach(function (pr) {
        var ll = toLL(pr.c.x, pr.c.y);
        pr.s.p.lat = ll.lat; pr.s.p.lng = ll.lng; pr.s.p.osm = 1;
      });
    });

    // What is left of OpenStreetMap's list: only what is on the campus.
    var poly = hull(corners);
    var lmKeys = {};
    out.forEach(function (l) { lmKeys[norm(l.name)] = true; });
    var rest = [];
    items.forEach(function (it) {
      if (taken[it.p.id]) { return; }
      if (NOT_NP.test(it.key)) { return; }
      var here = { x: it.x, y: it.y };
      if (!nearHull(poly, here, HULL_MARGIN) || dist(here, { x: 0, y: 0 }) > MAX_FROM_CENTRE) { return; }
      if (lmKeys[it.key]) {
        var twin = out.some(function (l) {
          return norm(l.name) === it.key && dist(toXY(l.lat, l.lng), here) < 150;
        });
        if (twin) { return; }
      }
      var look = lookOf(it.p.name, it.p.detail);
      var copy = {
        id: it.p.id, name: it.p.name, alt: it.p.alt || '', detail: it.p.detail || '',
        lat: it.p.lat, lng: it.p.lng, kind: look.kind, color: look.color, ink: look.ink, mark: look.mark
      };
      if (look.kind === 'block') { copy.block = look.mark; }
      rest.push(copy);
    });

    var places = out.concat(rest);
    places.sort(function (a, b) { return a.name.localeCompare(b.name); });
    return { places: places, calib: { n: calib.n, x: calib.x, y: calib.y, applied: calib.applied } };
  }

  root.NPLandmarks = {
    build: build, norm: norm, toXY: toXY, toLL: toLL, hull: hull, nearHull: nearHull, lookOf: lookOf, inkFor: inkFor,
    calibrate: calibrate, COLORS: COLORS, BLOCKS: BLOCKS, SCHOOLS: SCHOOLS, OTHERS: OTHERS
  };
  if (typeof module !== 'undefined' && module.exports) { module.exports = root.NPLandmarks; }
})(typeof window !== 'undefined' ? window : (typeof globalThis !== 'undefined' ? globalThis : this));
