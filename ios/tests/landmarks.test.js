// Run with: node ios/tests/landmarks.test.js
'use strict';
const assert = require('assert');
const L = require('../NPGo/CampusMap/landmarks.js');

// A made-up "real" campus: the official picture turned 94 degrees, 0.55 m a pixel.
const theta = (90 + 4) * Math.PI / 180, s = 0.55;
// The rule the code assumes (no mirror image): east = p*px + q*py, north = q*px - p*py.
function truth2(px, py) {
  const p = s * Math.cos(theta), q = s * Math.sin(theta);
  return { x: p * (px - 620) + q * (py - 800), y: q * (px - 620) - p * (py - 800) };
}
let seed = 7;
function rnd() { seed = (seed * 16807) % 2147483647; return (seed - 1) / 2147483646; }
function noise(m) { return (rnd() - 0.5) * 2 * m; }
let nid = 0;
function osm(name, x, y, extra) {
  const ll = L.toLL(x, y);
  return Object.assign({ id: 'w' + (++nid), name: name, alt: '', detail: 'Building', lat: ll.lat, lng: ll.lng }, extra || {});
}
function at(px, py, e) { const t = truth2(px, py); return { x: t.x + noise(e || 0), y: t.y + noise(e || 0) }; }

const raw = [];
L.SCHOOLS.forEach(s0 => { const t = at(s0.px, s0.py, 3); raw.push(osm('Block ' + s0.block, t.x, t.y)); });
L.ANCHORS.forEach(a => { const t = at(a.px, a.py, 3); raw.push(osm(a.block % 2 ? 'Blk ' + a.block + ' Something' : 'Block ' + a.block, t.x, t.y)); });
// Flats across the road with the same block numbers.
['4', '7', '35', '52', '16', '72'].forEach((n, i) => raw.push(osm('Block ' + n, 380 + i * 30, -420 - i * 20)));
// Duplicate named after the school, next to Blk 72.
{ const t = at(457.6, 801.9, 6); raw.push(osm('School of Business & Accountancy', t.x, t.y, { detail: 'University' })); }
// Bus stops: the campus one and the one on the other side of the road.
{ const t = at(569, 1078, 2); raw.push(osm('Ngee Ann Poly', t.x, t.y, { detail: 'Bus stop' })); const o = at(569, 1130, 0); raw.push(osm('Opp Ngee Ann Poly', o.x, o.y, { detail: 'Bus stop' })); }
raw.push(osm('King Albert Park', 600, 800, { detail: 'Bus stop' }));
raw.push(osm('King Albert Park Residences', 650, 820, { detail: 'Residential' }));
raw.push(osm('Bugis Junction', 5000, 0));
{ const t = at(440, 957, 3); raw.push(osm('Munch', t.x, t.y, { detail: 'Fast food' })); }
{ const t = at(495, 1084, 2); raw.push(osm('Gate 2', t.x, t.y)); }
{ const t = at(900, 700, 0); raw.push(osm('Blk 56 Teaching Hub', t.x, t.y)); }
{ const t = at(450, 1500, 0); raw.push(osm('SIM HQ', t.x + 160, t.y + 160)); }

const out = L.build(raw);
assert(out.fit, 'lined up');
console.log('fit', out.fit);
assert(out.fit.rms < 6, 'rms ' + out.fit.rms);
assert(out.fit.used >= 30, 'used ' + out.fit.used);

const byName = {};
out.places.forEach(p => { (byName[p.name] = byName[p.name] || []).push(p); });
function one(n) { assert(byName[n] && byName[n].length === 1, n + ' x' + (byName[n] || []).length); return byName[n][0]; }
function metres(p, px, py) { const a = L.toXY(p.lat, p.lng), t = truth2(px, py); return Math.hypot(a.x - t.x, a.y - t.y); }

const b72 = one('Blk 72');
assert.strictEqual(b72.color, '#A4233B'); assert.strictEqual(b72.num, 2); assert.strictEqual(b72.block, '72');
assert.strictEqual(b72.detail, 'Business & Accountancy'); assert.strictEqual(b72.osm, 1);
assert(metres(b72, 457.6, 801.9) < 12, 'blk 72 near its building ' + metres(b72, 457.6, 801.9));
assert(!byName['School of Business & Accountancy'], 'school duplicate absorbed');
assert(!byName['Block 72'], 'raw block absorbed');
L.SCHOOLS.forEach(s0 => { const p = one(s0.name); assert.strictEqual(p.color, s0.color); assert(metres(p, s0.px, s0.py) < 12, s0.name); });

// Block 7 is the one on campus, not the flats.
assert(metres(one('Blk 7'), 879.9, 924.6) < 12);

// Gates, bus stop, car parks, entrance are placed without any OpenStreetMap help.
const g3 = one('Gate 3'); assert.strictEqual(g3.osm, 0); assert(metres(g3, 293, 806) < 8, 'gate 3 ' + metres(g3, 293, 806));
const g4 = one('Gate 4'); assert(metres(g4, 1139, 850) < 8, 'gate 4');
const g2 = one('Gate 2'); assert.strictEqual(g2.osm, 1); assert(metres(g2, 495, 1084) < 8);
const bus = one('Bus Stop'); assert.strictEqual(bus.osm, 1); assert(metres(bus, 569, 1078) < 8);
assert(!byName['Ngee Ann Poly'] && !byName['Opp Ngee Ann Poly'], 'bus stops of OSM');
assert.strictEqual(one('Main Entrance').kind, 'entrance');
assert.strictEqual(one('Car Park A').mark, 'A');
assert.strictEqual(out.places.filter(p => p.kind === 'car').length, 16);
assert(!byName['Car Park I'] && !byName['Car Park Q']);
const munch = one('Munch'); assert.strictEqual(munch.osm, 1);

// Things off campus are gone, things on campus stay.
['King Albert Park', 'King Albert Park Residences', 'Bugis Junction', 'SIM HQ'].forEach(n => assert(!byName[n], n + ' dropped'));
assert(byName['Blk 56 Teaching Hub'], 'Blk 56 stays');
['Block 4', 'Block 35', 'Block 16'].forEach(n => { /* the flats are far outside */ assert(!(byName[n] || []).some(p => Math.hypot(L.toXY(p.lat, p.lng).x - 380, 1) < 1), n); });
assert(out.places.every(p => { const xy = L.toXY(p.lat, p.lng); return Math.hypot(xy.x, xy.y) < 800; }), 'everything within reach of the campus');

// Ids are plain letters and digits (the app builds a script from them).
assert(out.places.every(p => /^[A-Za-z0-9]+$/.test(p.id)), 'ids');
assert.strictEqual(new Set(out.places.map(p => p.id)).size, out.places.length, 'unique ids');

// Without enough to line up, nothing is invented and only the close-by places stay.
const few = L.build([osm('Block 72', 10, 10), osm('Far away mall', 3000, 3000), osm('Canteen X', 100, 100)]);
assert.strictEqual(few.fit, null);
assert(!few.places.some(p => p.name === 'Gate 2'));
assert(few.places.some(p => p.name === 'Blk 72') || few.places.some(p => p.name === 'Block 72'));
assert(!few.places.some(p => p.name === 'Far away mall'));
assert.deepStrictEqual(L.build([]).places, []);

// Wrong pairs: a third of the pairs are wrong, and the lining up still holds.
const raw2 = raw.map(p => Object.assign({}, p));
raw2.forEach((p, i) => { if (/^(Block|Blk) /.test(p.name) && i % 3 === 0 && i > 5) { p.lat += 0.004; } });
const out2 = L.build(raw2);
assert(out2.fit && out2.fit.rms < 6, 'robust');
assert(metres(out2.places.find(p => p.name === 'Gate 3'), 293, 806) < 8, 'robust gate');
console.log('landmarks ok,', out.places.length, 'places');

// A picture that is a little stretched (8%) and noisier (8 m): still lined up, and the gates close.
{
  seed = 99;
  const stretch = (px, py) => { const t = truth2(px, py); return { x: t.x * 1.0, y: t.y * 1.08 }; };
  const rawS = [];
  L.SCHOOLS.concat(L.ANCHORS).forEach(a => { const t = stretch(a.px, a.py); rawS.push(osm('Block ' + a.block, t.x + noise(8), t.y + noise(8))); });
  const outS = L.build(rawS);
  assert(outS.fit && outS.fit.rms < 12, 'stretched ' + JSON.stringify(outS.fit));
  const g = outS.places.find(p => p.name === 'Gate 3'); const t = stretch(293, 806); const a = L.toXY(g.lat, g.lng);
  assert(Math.hypot(a.x - t.x, a.y - t.y) < 14, 'stretched gate ' + Math.hypot(a.x - t.x, a.y - t.y));
  console.log('stretched', outS.fit);
}
