// Run with: node ios/tests/landmarks.test.js
'use strict';
const assert = require('assert');
const L = require('../NPGo/CampusMap/landmarks.js');

let nid = 0;
function osm(name, x, y, extra) {
  const ll = L.toLL(x, y);
  return Object.assign({ id: 'w' + (++nid), name: name, alt: '', detail: 'Building', lat: ll.lat, lng: ll.lng }, extra || {});
}
function other(id) { return L.OTHERS.find(o => o.id === id); }
function metres(p, x, y) { const a = L.toXY(p.lat, p.lng); return Math.hypot(a.x - x, a.y - y); }
let seed = 7;
function rnd() { seed = (seed * 16807) % 2147483647; return (seed - 1) / 2147483646; }
function noise(m) { return (rnd() - 0.5) * 2 * m; }

// What OpenStreetMap has: the blocks of the official map (a few metres off), a school under its own
// name, flats across the road with the same block numbers, and some things that are not on campus.
function sampleRaw(shift) {
  const dx = shift ? shift[0] : 0, dy = shift ? shift[1] : 0, raw = [];
  Object.keys(L.BLOCKS).forEach(b => {
    const c = L.BLOCKS[b];
    raw.push(osm((+b % 2 ? 'Blk ' : 'Block ') + b, c[0] + dx + noise(3), c[1] + dy + noise(3)));
  });
  ['4', '7', '35', '52', '16', '72'].forEach((n, i) => raw.push(osm('Block ' + n, 380 + i * 30, -620 - i * 20)));
  raw.push(osm('School of Business & Accountancy', L.BLOCKS['72'][0] + dx + 4, L.BLOCKS['72'][1] + dy + 4, { detail: 'University' }));
  raw.push(osm('Ngee Ann Poly', other('lmbus').e + 1 + dx, other('lmbus').n + 1 + dy, { detail: 'Bus stop' }));
  raw.push(osm('Opp Ngee Ann Poly', other('lmbus').e + 14 + dx, other('lmbus').n - 50 + dy, { detail: 'Bus stop' }));
  raw.push(osm('King Albert Park', 600, 800, { detail: 'Bus stop' }));
  raw.push(osm('King Albert Park Residences', 650, 820, { detail: 'Residential' }));
  raw.push(osm('Bugis Junction', 5000, 0));
  raw.push(osm('Munch', other('lmmusicbox').e + dx, other('lmmusicbox').n + dy, { detail: 'Fast food' }));       // OpenStreetMap has it in the wrong building
  raw.push(osm('Alumni Clubhouse', L.BLOCKS['75'][0] - 28 + dx, L.BLOCKS['75'][1] + 22 + dy, { detail: 'Restaurant' }));   // in the building next door
  raw.push(osm('Blk 56 Teaching Hub', 330 + dx, 20 + dy));
  raw.push(osm('SIM HQ', 700, 700));
  return raw;
}

const raw = sampleRaw();
const out = L.build(raw);
const byName = {};
out.places.forEach(p => { (byName[p.name] = byName[p.name] || []).push(p); });
function one(n) { assert(byName[n] && byName[n].length === 1, n + ' x' + (byName[n] || []).length); return byName[n][0]; }

// --- Schools: their colour, and the number printed on the building -------------------------------
const b72 = one('Blk 72');
assert.strictEqual(b72.color, '#A4233B'); assert.strictEqual(b72.mark, '72'); assert.strictEqual(b72.kind, 'block');
assert.strictEqual(b72.block, '72'); assert.strictEqual(b72.detail, 'Business & Accountancy'); assert.strictEqual(b72.ink, '#ffffff');
assert(metres(b72, L.BLOCKS['72'][0], L.BLOCKS['72'][1]) < 1, 'kept where the tiles show it');
assert(!byName['School of Business & Accountancy'], 'school duplicate absorbed');
assert(!byName['Block 72'], 'raw block absorbed');
assert.strictEqual(L.SCHOOLS.length, 12);
L.SCHOOLS.forEach(s => {
  const p = one('Blk ' + s.block);
  assert.strictEqual(p.color, s.color); assert.strictEqual(p.mark, s.block);
  assert(metres(p, L.BLOCKS[s.block][0], L.BLOCKS[s.block][1]) < 1, s.block);
  assert.strictEqual(p.school, 1); assert.strictEqual(p.tiles, 1);
});
// The lime green school gets dark writing, the black ones white.
assert.strictEqual(one('Blk 34').ink, '#111111'); assert.strictEqual(one('Blk 1').ink, '#ffffff');
// The number is the block's own: never a legend number.
assert(out.places.every(p => p.kind !== 'block' || (p.mark && /^\d+$/.test(p.mark))), 'every block shows its block number');

// --- Other blocks: the same badge in grey ---------------------------------------------------------
const b4 = out.places.find(p => /^(Blk|Block) 4$/.test(p.name) && metres(p, L.BLOCKS['4'][0], L.BLOCKS['4'][1]) < 10);
assert(b4, 'Blk 4 stays'); assert.strictEqual(b4.kind, 'block'); assert.strictEqual(b4.mark, '4'); assert.strictEqual(b4.color, L.COLORS.block); assert(!b4.school);
// The flats across the road are off the campus.
assert(!out.places.some(p => metres(p, 380, -620) < 5), 'flats dropped');

// --- Gates, bus stop, car parks, food -------------------------------------------------------------
const bus = one('Bus Stop'); assert.strictEqual(bus.kind, 'bus'); assert.strictEqual(bus.color, L.COLORS.bus);
assert(!byName['Ngee Ann Poly'] && !byName['Opp Ngee Ann Poly'], 'bus stops of OpenStreetMap absorbed');
const gate = one('Gate 3'); assert.strictEqual(gate.kind, 'gate'); assert.strictEqual(gate.mark, ''); assert.strictEqual(gate.color, L.COLORS.gate);
assert.strictEqual(one('Main Entrance').kind, 'entrance');
const cars = out.places.filter(p => p.kind === 'car');
assert.strictEqual(cars.length, 16);
assert(!byName['Car Park I'] && !byName['Car Park Q']);
cars.forEach(c => assert.strictEqual(c.mark, c.name.slice(-1)));
const munch = one('Munch');
assert(metres(munch, other('lmmunch').e, other('lmmunch').n) < 1, 'Munch is where the tiles label it, not in the Music Box');
assert(metres(one('Music Box'), other('lmmusicbox').e, other('lmmusicbox').n) < 1);
assert(metres(munch, other('lmmusicbox').e, other('lmmusicbox').n) > 15, 'and not on Music Box');
assert.strictEqual(munch.kind, 'food'); assert.strictEqual(munch.color, L.COLORS.food);
const club = one('Alumni Clubhouse'); assert.strictEqual(club.kind, 'food'); assert.strictEqual(club.mark, '');
assert(metres(club, other('lmalumni').e, other('lmalumni').n) < 1, 'the Alumni Clubhouse is where the tiles label Blk 75, not in the building beside it');
assert(metres(club, L.BLOCKS['75'][0], L.BLOCKS['75'][1]) < 1.5 && club.block === '75' && club.tiles === 1, 'and its outline is traced from there');

// --- Things off campus are gone, things on campus stay ----------------------------------------
['King Albert Park', 'King Albert Park Residences', 'Bugis Junction', 'SIM HQ'].forEach(n => assert(!byName[n], n + ' dropped'));
assert(byName['Blk 56 Teaching Hub'], 'Blk 56 stays');
assert(out.places.every(p => { const xy = L.toXY(p.lat, p.lng); return Math.hypot(xy.x, xy.y) < 900; }));

// --- Every place has a look, and the ids are safe -----------------------------------------------
out.places.forEach(p => {
  assert(/^#[0-9a-f]{6}$/i.test(p.color), p.name + ' colour');
  assert(p.ink === '#ffffff' || p.ink === '#111111', p.name + ' ink');
  assert(['block', 'gate', 'bus', 'entrance', 'car', 'food', 'facility', 'other'].indexOf(p.kind) >= 0, p.name + ' kind');
  assert.strictEqual(typeof p.mark, 'string');
});
assert(out.places.every(p => /^[A-Za-z0-9]+$/.test(p.id)), 'ids');
assert.strictEqual(new Set(out.places.map(p => p.id)).size, out.places.length, 'unique ids');

// --- The look of a plain OpenStreetMap place ------------------------------------------------------
assert.deepStrictEqual(['kind', 'mark'].map(k => L.lookOf('Block 12', 'Building')[k]), ['block', '12']);
assert.strictEqual(L.lookOf('Starbucks', 'Cafe').kind, 'food');
assert.strictEqual(L.lookOf('Surface Parking', 'Parking').kind, 'car');
assert.strictEqual(L.lookOf('Car Park 3', 'Parking').mark, 'P');
assert.strictEqual(L.lookOf('Library', 'Library').kind, 'other');
assert.strictEqual(L.lookOf('Some Hall', 'Building').kind, 'facility');
assert.strictEqual(L.inkFor('#B2CF53'), '#111111'); assert.strictEqual(L.inkFor('#000000'), '#ffffff'); assert.strictEqual(L.inkFor('#469CBE'), '#ffffff');

// --- Nothing from OpenStreetMap: the places of the official map are still there ------------------
{
  const bare = L.build([]);
  assert.strictEqual(bare.places.length, L.SCHOOLS.length + L.OTHERS.length);
  assert(bare.places.some(p => p.name === 'Gate 2'));
  assert.strictEqual(bare.calib.applied, false);
}

// --- Car parks and gates: OpenStreetMap's areas pull them onto the real position -------------------
{
  const carF = L.OTHERS.find(o => o.id === 'lmcarf'), carG = L.OTHERS.find(o => o.id === 'lmcarg');
  const sn = (x, y, kind) => osm('', x, y, { snap: kind, detail: kind === 'parking' ? 'Parking' : 'Gate' });
  const r = sampleRaw();
  r.push(sn(carF.e + 12, carF.n - 9, 'parking'));                       // F: 15 m off
  r.push(sn(carG.e + 15, carG.n + 5, 'parking'));                        // G: 16 m off
  r.push(sn(carF.e + 200, carF.n + 200, 'parking'));                     // some other car park, far from anything
  r.push(osm('Car Park B', other('lmcarb').e + 5, other('lmcarb').n - 5, { detail: 'Parking', snap: 'parking' })); // OpenStreetMap names it
  r.push(sn(L.OTHERS.find(o => o.id === 'lmgate4').e + 10, L.OTHERS.find(o => o.id === 'lmgate4').n + 5, 'gate'));
  r.push(sn(L.OTHERS.find(o => o.id === 'lmgate3').e + 60, L.OTHERS.find(o => o.id === 'lmgate3').n, 'gate')); // too far
  const o2 = L.build(r), by = {};
  o2.places.forEach(p => { by[p.name] = p; });
  assert(metres(by['Car Park F'], carF.e + 12, carF.n - 9) < 0.5 && by['Car Park F'].osm === 1, 'F snapped');
  assert(metres(by['Car Park G'], carG.e + 15, carG.n + 5) < 0.5, 'G snapped');
  assert(metres(by['Car Park B'], other('lmcarb').e + 5, other('lmcarb').n - 5) < 0.5, 'B by name');
  assert(!by['Car Park H'].osm, 'H not moved');
  assert(by['Gate 4'].osm === 1, 'gate 4 snapped');
  assert(!by['Gate 3'].osm && metres(by['Gate 3'], L.OTHERS.find(o => o.id === 'lmgate3').e, L.OTHERS.find(o => o.id === 'lmgate3').n) < 0.5, 'gate 3 too far to snap');
  assert(!o2.places.some(p => p.name === ''), 'unnamed areas are not listed');
  assert.strictEqual(o2.places.filter(p => p.kind === 'car').length, 16);
}

// --- Calibration: nothing moves when the maps agree, everything moves when they are all off ----
{
  assert.strictEqual(out.calib.applied, false);
  assert(out.calib.n >= 30, 'blocks matched ' + out.calib.n);
  const moved = L.build(sampleRaw([40, -30]));
  assert.strictEqual(moved.calib.applied, true);
  assert(Math.abs(moved.calib.x - 40) < 4 && Math.abs(moved.calib.y + 30) < 4, JSON.stringify(moved.calib));
  const g = moved.places.find(p => p.name === 'Gate 3'), o = L.OTHERS.find(x => x.id === 'lmgate3');
  assert(metres(g, o.e + 40, o.n - 30) < 5, 'gate moved with the rest');
  // A few blocks wrong (OpenStreetMap has them elsewhere) do not move it.
  const odd = sampleRaw();
  odd.slice(0, 6).forEach(p => { p.lat += 0.0008; });
  assert.strictEqual(L.build(odd).calib.applied, false);
  // Too few blocks to judge: left alone.
  assert.strictEqual(L.build([osm('Block 72', 200, 200), osm('Block 4', 210, 210)]).calib.applied, false);
}

// The campus list is built again at every start from the raw one: the raw list is not changed.
{
  const before = JSON.stringify(raw);
  L.build(raw);
  assert.strictEqual(JSON.stringify(raw), before);
}
// Car parks: the lettered ones of the official map only, not OpenStreetMap's numbered bays.
{
  const bays = ['CP-1', 'CP-34', 'Surface Parking'].map((n, i) => osm(n, 100 + i * 20, 100, { detail: 'Parking' }));
  const r = L.build(raw.concat(bays));
  assert(!r.places.some(p => /^CP-\d|Surface Parking/.test(p.name)), 'no numbered bays in the list');
  assert(r.places.filter(p => p.kind === 'car').length >= 15 && r.places.every(p => p.kind !== 'car' || /^Car Park [A-Z]$/.test(p.name)), 'the lettered car parks stay');
}
console.log('landmarks ok,', out.places.length, 'places');

// Shops and nicknames (4.5.0): what the search box matches is the name, other names and detail.
(function () {
  const searchKey = p => L.norm([p.name, p.alt, p.detail].join(' '));
  const finds = (q, id) => {
    const p = out.places.find(x => x.id === id);
    assert(p, id + ' is on the map');
    return L.norm(q).split(/\s+/).every(t => searchKey(p).split(/[^a-z0-9]+/).some(w => w.indexOf(t) === 0));
  };
  assert.strictEqual(out.places.find(p => p.id === 'lmconvention').name, 'Ngee Ann Convention Centre');
  ['npcc', 'convention', 'ngee ann convention centre', 'convention ctr', 'lt 68a'].forEach(q => assert(finds(q, 'lmconvention'), q + ' finds the Convention Centre'));
  assert(finds('luckin', 'lmluckin') && finds('luckin coffee', 'lmluckin') && finds('coffee blk 1', 'lmluckin'));
  assert(finds('smooy', 'lmsmooy') && finds('smoomy', 'lmsmooy') && finds('ice cream', 'lmsmooy'));
  {
    const cheers = out.places.find(p => p.id === 'lmcheers');
    assert(cheers.glyph === 'store' && cheers.kind === 'food', 'Cheers has a store sign and stays under Food');
    assert(cheers.detail.startsWith('Automated Convenience Store'), 'Cheers says what it is, capitalised');
    assert(!out.places.some(p => p.id !== 'lmcheers' && p.glyph), 'only Cheers has a sign of its own');
    assert(finds('convenience store', 'lmcheers') && finds('automated', 'lmcheers'));
    const html = require('fs').readFileSync(__dirname + '/../NPGo/CampusMap/campusmap.html', 'utf8');
    assert(/store: '<path/.test(html) && html.includes('GLYPHS[p.glyph]'), 'the page draws the store sign');
  }
  assert(finds('smashing patties', 'lmsmashing') && finds('burger', 'lmsmashing'));
  assert(finds('fc', 'lmfoodclub') && !finds('fc', 'lmsmashing'), 'fc means Food Club');
  assert(['lmluckin', 'lmcheers', 'lmteawiches', 'lmsmooy', 'lmsmashing', 'lmcoffeeconnect'].every(id => out.places.find(p => p.id === id).kind === 'food'), 'the shops are under the Food filter');
  assert(finds('cheers', 'lmcheers') && finds('coffee connect', 'lmcoffeeconnect'));
  assert(finds('teawiches', 'lmteawiches') && finds('tea wiches', 'lmteawiches') && finds('sandwiches', 'lmteawiches'));
  assert(!out.places.some(p => p.id === 'lmsimplypie' || p.id === 'lmngeeannshop'), 'closed shop and merch shop are not on the map');
  assert(finds('gymwerkz', 'lmsports') && finds('student plaza', 'lmmain') && finds('blk 22', 'lmfoodclub'));
  // Shops sit near their buildings and are food/facility marks.
  const near = (id, bx, by) => { const p = out.places.find(x => x.id === id); return metres(p, bx, by) < 30; };
  assert(near('lmluckin', L.BLOCKS['1'][0], L.BLOCKS['1'][1]) && near('lmcheers', L.BLOCKS['1'][0], L.BLOCKS['1'][1]));
  assert(near('lmsmooy', other('lmfoodclub').e, other('lmfoodclub').n) && near('lmsmashing', other('lmfoodclub').e, other('lmfoodclub').n));
  assert(near('lmcoffeeconnect', L.BLOCKS['58'][0], L.BLOCKS['58'][1]) && near('lmteawiches', L.BLOCKS['1'][0], L.BLOCKS['1'][1]));
  assert.strictEqual(out.places.find(p => p.id === 'lmluckin').kind, 'food');
  console.log('shops and nicknames ok');
})();
