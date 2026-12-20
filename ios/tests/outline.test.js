// Run with: node ios/tests/outline.test.js
'use strict';
const assert = require('assert');
const O = require('../NPGo/CampusMap/outline.js');

const W = 400, H = 500;
function blank() {
  const d = new Uint8ClampedArray(W * H * 4);
  for (let i = 0; i < W * H; i++) { d[i * 4] = 250; d[i * 4 + 1] = 248; d[i * 4 + 2] = 243; d[i * 4 + 3] = 255; }
  return d;
}
function paint(d, x0, y0, x1, y1, rgb) {
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) { const p = (y * W + x) * 4; d[p] = rgb[0]; d[p + 1] = rgb[1]; d[p + 2] = rgb[2]; }
}
const FILL = [252, 248, 190], STROKE = [214, 205, 160], TEXT = [90, 90, 110], ROAD = [255, 255, 255];
// A building: fill with a 2 px darker edge, like the tiles.
function building(d, x0, y0, x1, y1) { paint(d, x0, y0, x1, y1, STROKE); paint(d, x0 + 2, y0 + 2, x1 - 2, y1 - 2, FILL); }
function text(d, x0, y0, w, h) { for (let x = x0; x < x0 + w; x += 6) { paint(d, x, y0, x + 4, y0 + h, TEXT); } }
function bounds(ring) {
  const xs = ring.map(p => p[0]), ys = ring.map(p => p[1]);
  return { x0: Math.min(...xs), x1: Math.max(...xs), y0: Math.min(...ys), y1: Math.max(...ys) };
}

// Two buildings side by side (their edges 2 px apart), writing in each, a road below.
{
  const d = blank();
  building(d, 40, 60, 180, 200); building(d, 183, 60, 300, 200);
  text(d, 90, 120, 40, 8); text(d, 220, 120, 40, 8);
  paint(d, 0, 300, W, 330, ROAD);
  const a = O.trace(d, W, H, [110, 124], { reach: 24 });
  assert(a, 'found'); assert(!a.touchesEdge);
  const b = bounds(a.ring);
  assert(Math.abs(b.x0 - 40) <= 3 && Math.abs(b.x1 - 180) <= 3 && Math.abs(b.y0 - 60) <= 3 && Math.abs(b.y1 - 200) <= 3, JSON.stringify(b));
  assert(Math.abs(a.area - 136 * 136) < 136 * 136 * 0.03, 'area ' + a.area);
  assert(a.ring.length <= 8, 'simplified to a few corners: ' + a.ring.length);
  // The other one, from a seed on its writing (the writing is not the building colour: nearest building pixel).
  const c = O.trace(d, W, H, [240, 124], { reach: 24 });
  const cb = bounds(c.ring);
  assert(cb.x0 >= 180 && Math.abs(cb.x1 - 300) <= 3, JSON.stringify(cb));
  // A seed in the open, or on the road: nothing.
  assert.strictEqual(O.trace(d, W, H, [350, 420], { reach: 24 }), null);
  assert.strictEqual(O.trace(d, W, H, [100, 315], { reach: 24 }), null);
  // Out of the picture.
  assert.strictEqual(O.trace(d, W, H, [-5, 10], {}), null);
  assert.strictEqual(O.trace(d, W, H, [100, 9999], {}), null);
}

// An L-shaped building, and one cut by the edge of the picture.
{
  const d = blank();
  building(d, 60, 100, 200, 140); building(d, 60, 100, 100, 260);       // two overlapping strokes: draw the L as one fill
  paint(d, 62, 102, 198, 138, FILL); paint(d, 62, 102, 98, 258, FILL);
  const l = O.trace(d, W, H, [150, 120], { reach: 24 });
  assert(l, 'L found');
  assert(Math.abs(l.area - (136 * 36 + 36 * 156 - 36 * 36)) < 800, 'L area ' + l.area);
  assert(l.ring.length >= 6 && l.ring.length <= 12, 'L corners ' + l.ring.length);
  const e = blank(); paint(e, 330, 400, 332, 500, STROKE); paint(e, 330, 400, 400, 402, STROKE); paint(e, 332, 402, 400, 500, FILL);   // runs off the picture
  const cut = O.trace(e, W, H, [360, 450], { reach: 24 });
  assert(cut && cut.touchesEdge, 'cut off is said so');
}

// Too small to be a building (a dot), and too big when a limit is given.
{
  const d = blank(); paint(d, 100, 100, 108, 108, FILL);
  assert.strictEqual(O.trace(d, W, H, [104, 104], { reach: 24 }), null);
  const e = blank(); building(e, 20, 20, 380, 480);
  assert.strictEqual(O.trace(e, W, H, [200, 250], { maxArea: 10000 }), null);
  assert(O.trace(e, W, H, [200, 250], {}));
}

// A courtyard hole, and a picture a little off in colour (scaled).
{
  const d = blank();
  building(d, 50, 50, 250, 250);
  paint(d, 120, 120, 180, 180, [250, 248, 243]);                       // a courtyard (a hole)
  for (let i = 0; i < W * H; i++) { if (d[i * 4] === 252 && d[i * 4 + 1] === 248) { d[i * 4] -= 2; d[i * 4 + 2] += 3; } }   // not quite the exact colour
  const r = O.trace(d, W, H, [70, 70], { reach: 24, tol: 9 });
  assert(r, 'found');
  // The hole is filled in.
  assert(Math.abs(r.area - 196 * 196) < 196 * 196 * 0.05, 'whole ' + r.area);
}

// The outline can be walked round when two parts touch at one corner.
{
  const m = new Uint8Array(10 * 10);
  for (let y = 1; y < 5; y++) for (let x = 1; x < 5; x++) m[y * 10 + x] = 1;
  for (let y = 5; y < 9; y++) for (let x = 5; x < 9; x++) m[y * 10 + x] = 1;
  const ring = O.contour(m, 10, 10);
  assert(ring && ring.length >= 8, 'contour of two diagonal squares');
}

// A covered walkway stuck to a building is cut off; a wide link to the next building stays with whichever
// building the place is in, and a thin one separates them.
{
  const d = blank();
  paint(d, 60, 100, 200, 220, FILL);                // the building
  paint(d, 200, 150, 330, 156, FILL);               // a 6 px walkway
  paint(d, 330, 120, 390, 220, FILL);               // something at the end of it
  const keep = O.trace(d, W, H, [120, 160], { reach: 24 });
  assert(keep.area > 140 * 120 + 700 + 6000 - 400, 'without cutting, the walkway and the far part come too: ' + keep.area);
  const cut = O.trace(d, W, H, [120, 160], { reach: 24, open: 5 });
  assert(Math.abs(cut.area - 140 * 120) < 140 * 120 * 0.03, 'with cutting only the building: ' + cut.area);
  const b = bounds(cut.ring);
  assert(b.x1 <= 202 && b.x0 >= 58, JSON.stringify(b));
  // The far part, from a seed in it, is its own building.
  const far = O.trace(d, W, H, [360, 170], { reach: 24, open: 5 });
  assert(far && bounds(far.ring).x0 >= 326, 'far part alone');
  // A building thinner than the cutting is not lost: it is kept as it is.
  const e = blank(); paint(e, 100, 100, 108, 300, FILL);
  const thin = O.trace(e, W, H, [104, 200], { reach: 24, open: 5, minArea: 100 });
  assert(thin && thin.area > 1400, 'thin building kept: ' + (thin && thin.area));
  // A seed beside a building (not on it) finds it within reach, and not beyond.
  const g = blank(); building(g, 200, 200, 300, 300);
  assert(O.trace(g, W, H, [185, 250], { reach: 20 }));
  assert.strictEqual(O.trace(g, W, H, [150, 250], { reach: 20 }), null);
}

// ---- The words on the buildings ----
{
  const bx = (t, x, y, w, h) => ({ t, x, y, w: w || 40, h: h || 12 });
  const boxes = [bx('Blk 16', 100, 200), bx('BIk 15', 300, 210), bx('Blk', 500, 300, 20), bx('7', 524, 301, 10), bx('Block 4', 10, 10),
    bx('535', 110, 205, 20, 10), bx('Munch', 10, 400), bx('MusicBox', 60, 460, 50), bx('Blk 3', 700, 700), bx('18', 900, 900, 14)];
  const labels = O.blockLabels(boxes);
  const byN = n => labels.find(l => l.n === n);
  assert(byN('16') && byN('16').x === 120 && byN('16').y === 206, 'Blk 16 centre');
  assert(byN('15'), 'a capital I read for the l still counts');
  assert(byN('7') && byN('7').x > 500 && byN('7').x < 540, 'a label read in two pieces is put together: ' + JSON.stringify(byN('7')));
  assert(byN('4') && byN('3'), 'Block 4, Blk 3');
  assert(!byN('18') && !byN('535') && !byN('1'), 'a number alone is not a block label');
  assert.strictEqual(labels.length, 5);
  // the label of a place: nearest of equal ones, by number, never a longer number
  const two = [bx('Blk 37', 100, 200), bx('Blk 37', 600, 600), bx('Blk 3', 0, 0)];
  assert.strictEqual(O.findLabel(two, { kind: 'block', mark: '37', name: 'Blk 37' }, 590, 590).x, 620);
  assert.strictEqual(O.findLabel(two, { kind: 'block', mark: '37', name: 'Blk 37' }, 90, 190).x, 120);
  assert.strictEqual(O.findLabel(two, { kind: 'block', mark: '3', name: 'Blk 3' }, 500, 500).x, 20);
  assert.strictEqual(O.findLabel(two, { kind: 'block', mark: '8', name: 'Blk 8' }, 0, 0), null);
  assert.strictEqual(O.findLabel(boxes, { kind: 'food', mark: '', name: 'Munch' }, 0, 0).x, 30);
  assert.strictEqual(O.findLabel(boxes, { kind: 'facility', mark: '', name: 'Music Box' }, 0, 0).x, 85);
  assert.strictEqual(O.findLabel(boxes, { kind: 'facility', mark: '', name: 'Training Field' }, 0, 0), null);
  assert.strictEqual(O.findLabel([], { kind: 'block', mark: '37', name: 'Blk 37' }, 0, 0), null);
  // inside a ring
  const sq = [[0, 0], [10, 0], [10, 10], [0, 10]], el = [[0, 0], [10, 0], [10, 4], [4, 4], [4, 10], [0, 10]];
  assert(O.pointInRing(sq, 5, 5) && !O.pointInRing(sq, 11, 5) && !O.pointInRing(sq, 5, -1));
  assert(O.pointInRing(el, 2, 8) && !O.pointInRing(el, 8, 8), 'concave');
}

// ---- A building the map draws in two pieces (Blk 72: the number on one, the school's name on the other) ----
{
  const d = blank();
  // Two shapes with a 2 px edge between them, then a separate building beside, with a road gap.
  building(d, 60, 200, 300, 280);                      // the rectangle ("Blk 72")
  building(d, 80, 100, 280, 200);                      // the triangle's stand-in ("Sch of Business"), edge shared with the rectangle
  building(d, 320, 100, 390, 280);                     // another building: no name of this school on it
  text(d, 120, 240, 40, 8); text(d, 150, 140, 60, 8);
  const alone = O.trace(d, W, H, [140, 244], { reach: 24, open: 3 });
  assert(alone, 'the rectangle alone');
  const ab = bounds(alone.ring);
  assert(ab.y0 >= 198 && ab.y1 <= 282, 'without the name: only the rectangle ' + JSON.stringify(ab));
  const whole = O.trace(d, W, H, [140, 244], { reach: 24, open: 3, also: [[180, 144]], join: 3 });
  const wb = bounds(whole.ring);
  assert(wb.y0 <= 102 && wb.y1 >= 278 && wb.x0 <= 62 && wb.x1 >= 298, 'with the name: both pieces ' + JSON.stringify(wb));
  assert(wb.x1 < 310, 'not the building beside it');
  assert(whole.area > alone.area * 1.5, 'one shape, no hair-line cut: ' + whole.area);
  // A name seed on a building that does not touch it adds nothing.
  const far = O.trace(d, W, H, [140, 244], { reach: 24, open: 3, also: [[355, 190]], join: 3 });
  assert.strictEqual(far.area, alone.area, 'a building that does not touch is not joined');
  // A seed that is not on any building adds nothing either.
  const none = O.trace(d, W, H, [140, 244], { reach: 24, open: 3, also: [[200, 400]], join: 3 });
  assert.strictEqual(none.area, alone.area);

  // The words: a school's name lines, near the block, and not other writing.
  const boxes = [
    { t: 'Sch of Business', x: 150, y: 140, w: 60, h: 8 }, { t: '& Accountancy', x: 152, y: 152, w: 56, h: 8 },
    { t: 'Blk 72', x: 120, y: 240, w: 40, h: 8 }, { t: 'Sch of Engineering', x: 150, y: 400, w: 60, h: 8 },
    { t: 'Sch of Business', x: 1500, y: 140, w: 60, h: 8 }
  ];
  const ba = { kind: 'block', mark: '72', detail: 'Business & Accountancy', school: 1 };
  const names = O.schoolLabels(boxes, ba, 140, 244, 200);
  assert.strictEqual(names.length, 2, 'both lines of the name, near, and no other school: ' + names.length);
  assert.strictEqual(O.schoolLabels(boxes, { detail: 'Admin Block' }, 140, 244, 400).length, 0, 'a generic word is no name');
  assert.strictEqual(O.schoolLabels(boxes, { detail: '' }, 140, 244, 400).length, 0);
}

// ---- The whole building: pieces drawn with a hair-line between them join; another building does not ----
{
  const d = blank();
  building(d, 100, 200, 260, 280);          // the building (its writing is here)
  building(d, 20, 200, 98, 280);            // a wing on the left, 2 px away: no writing
  building(d, 262, 200, 330, 280);          // a wing on the right: no writing
  building(d, 100, 100, 260, 198);          // another building above, with its own number written on it
  building(d, 20, 400, 80, 470);            // an unlabelled shape far away
  text(d, 150, 240, 40, 8); text(d, 150, 140, 40, 8);
  const opts = { reach: 24, open: 3 };
  const one = O.trace(d, W, H, [160, 244], opts);
  const ob = bounds(one.ring);
  assert(ob.x0 >= 98 && ob.x1 <= 262, 'alone: just the one shape ' + JSON.stringify(ob));
  const all = O.trace(d, W, H, [160, 244], Object.assign({}, opts, { merge: { join: 3, foreign: [[170, 144]] } }));
  const ab = bounds(all.ring);
  assert(ab.x0 <= 22 && ab.x1 >= 328, 'both wings join: ' + JSON.stringify(ab));
  assert(ab.y0 >= 198, 'not the building above, which has its own number: ' + JSON.stringify(ab));
  assert(ab.y1 <= 282, 'not the shape far away');
  assert(all.ring.length <= 12, 'one clean shape: ' + all.ring.length);
  // Without anything marked as another building's, the one above joins too.
  const open = O.trace(d, W, H, [160, 244], Object.assign({}, opts, { merge: { join: 3, foreign: [], growth: 5, maxPiece: 2 } }));
  assert(bounds(open.ring).y0 <= 102, 'unmarked neighbours join');
  // Growth is limited: a neighbour that would more than double the area stays out.
  const capped = O.trace(d, W, H, [160, 244], Object.assign({}, opts, { merge: { join: 3, foreign: [[170, 144]], growth: 1.2 } }));
  assert.strictEqual(capped.area, one.area, 'growth capped');
}

// ---- Not a bigger building, not a chain: the Convention Centre must not take Blk 58 ----
{
  const d = blank();
  building(d, 150, 200, 230, 260);          // the building (small)
  building(d, 232, 200, 250, 260);          // a short connector, no writing
  building(d, 252, 60, 390, 262);           // a much bigger building beyond the connector (its number is not read)
  building(d, 150, 140, 230, 198);          // a part of similar size above, no writing
  text(d, 170, 230, 30, 8);
  const merge = { join: 3, foreign: [], growth: 2.2, maxPiece: 1.3 };
  const r = O.trace(d, W, H, [180, 234], { reach: 24, open: 2, merge: merge });
  const b = bounds(r.ring);
  assert(b.x1 <= 252, 'the big building beyond the connector stays out: ' + JSON.stringify(b));
  assert(b.y0 <= 142, 'the part of its own size joins: ' + JSON.stringify(b));
  // The connector next to it is part of the walk, and nothing is chained past it (one round).
  const small = O.trace(d, W, H, [180, 234], { reach: 24, open: 2, merge: Object.assign({}, merge, { maxPiece: 99, growth: 99, rounds: 3 }) });
  assert(bounds(small.ring).x1 >= 388, 'without the limits it does chain (what the limits are for)');
}

// ---- A building and its narrow ways (Blk 68 and Blk 58 are joined by a narrow link) ----
{
  const d = blank();
  building(d, 40, 150, 160, 270);               // the building (120 x 120)
  building(d, 220, 120, 390, 300);              // the next building, with its number written on it
  paint(d, 156, 198, 224, 222, FILL);           // a narrow link between them (24 px wide, joined to both)
  paint(d, 60, 266, 84, 296, FILL);             // a narrow side passage that goes nowhere else (24 px wide, 30 long)
  text(d, 80, 200, 40, 8); text(d, 300, 200, 40, 8);
  const foreign = [[320, 204]];
  const oldWay = O.trace(d, W, H, [100, 204], { reach: 24, open: 3 });
  assert(bounds(oldWay.ring).x1 >= 388, 'before: the link is wide enough that both buildings are one shape');
  const parts = { radius: 12, cap: 6000, sliver: 3 };
  const mine = O.trace(d, W, H, [100, 204], { reach: 24, open: 3, parts: parts, foreign: foreign });
  const mb = bounds(mine.ring);
  assert(mb.x0 <= 42 && mb.x1 <= 164, 'cut off where the link begins: ' + JSON.stringify(mb));
  assert(mb.y1 >= 294, 'its own side passage is part of it: ' + JSON.stringify(mb));
  const theirs = O.trace(d, W, H, [300, 230], { reach: 24, open: 3, parts: parts, foreign: [[100, 204]] });
  const tb = bounds(theirs.ring);
  assert(tb.x1 >= 388 && tb.x0 >= 214 && tb.x0 <= 224, 'the next building is cut off at the link from its side: ' + JSON.stringify(tb));
  // a passage that is too big to be one is not taken
  const small = O.trace(d, W, H, [100, 204], { reach: 24, open: 3, parts: { radius: 12, cap: 500, sliver: 3 }, foreign: foreign });
  assert(bounds(small.ring).y1 <= 272, 'a passage over the cap stays out: ' + JSON.stringify(bounds(small.ring)));
  // a building too narrow to have a wide part keeps the old way of cutting
  const thinD = blank();
  building(thinD, 100, 200, 300, 222);
  text(thinD, 180, 208, 20, 6);
  const t = O.trace(thinD, W, H, [200, 211], { reach: 24, open: 2, parts: { radius: 12, cap: 6000, sliver: 3 } });
  assert(t && bounds(t.ring).x1 >= 298, 'a thin building is still a building');
}

// ---- A round building (the Convention Centre) keeps its whole shape when it is cut off at a narrow link ----
{
  const d = blank();
  const cx = 130, cy = 300, R = 100;
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
    const dd = Math.hypot(x - cx, y - cy);
    const p = (y * W + x) * 4;
    if (dd <= R) { d[p] = STROKE[0]; d[p + 1] = STROKE[1]; d[p + 2] = STROKE[2]; }
    if (dd <= R - 2) { d[p] = FILL[0]; d[p + 1] = FILL[1]; d[p + 2] = FILL[2]; }
  }
  building(d, 20, 20, 390, 100);                        // the next building, wide, with its number
  paint(d, 200, 90, 228, 232, FILL);                    // a narrow link up to it (28 px wide)
  text(d, 110, 300, 40, 8); text(d, 250, 55, 40, 8);
  const r = O.trace(d, W, H, [130, 300], { reach: 24, open: 3, parts: { radius: 12, cap: 6000, sliver: 3 }, foreign: [[270, 59]] });
  const b = bounds(r.ring);
  const disc = Math.PI * (R - 2) * (R - 2);
  assert(r.area > disc * 0.97 && r.area < disc * 1.06, 'the whole disc, rim included: ' + r.area + ' of ' + Math.round(disc));
  assert(b.y0 >= 198 && b.y0 <= 204, 'cut off at the link, not into it: ' + JSON.stringify(b));
  assert(b.y1 >= 396, 'the bottom of the disc is there: ' + JSON.stringify(b));
}

// ---- A covered walkway is not part of the building it touches (Blk 1, 4, 5, 6, 7) ----
{
  const d = blank();
  building(d, 100, 40, 260, 160);               // the building: 160 x 120 px; at 4 px to the metre, 40 x 30 m
  paint(d, 150, 158, 170, 190, FILL);           // a short lift lobby: 20 x 32 px = 5 x 8 m: part of it
  paint(d, 200, 158, 220, 380, FILL);           // a long walkway: 5 m wide, 55 m long
  paint(d, 190, 376, 240, 400, FILL);           // with a small shelter at its far end
  text(d, 170, 90, 40, 8);
  const parts = { radius: 12, cap: 60000, sliver: 3, share: 1, metre: 4, lobby: 6, walkway: 0.5 };
  const r = O.trace(d, W, H, [180, 100], { reach: 24, open: 3, parts: parts });
  const b = bounds(r.ring);
  assert(b.y1 >= 188 && b.y1 <= 194, 'the lobby is part of the building, the walkway is not: ' + JSON.stringify(b));
  // without the scale (the old rules) the walkway is taken, which is what this stops
  const old = O.trace(d, W, H, [180, 100], { reach: 24, open: 3, parts: { radius: 12, cap: 60000, sliver: 3, share: 1 } });
  assert(bounds(old.ring).y1 >= 398, 'without the walkway rule it is taken: ' + JSON.stringify(bounds(old.ring)));
}

// ---- A walkway that comes in with a neighbouring shape (the strips on Blk 1, 4, 5, 6, 7) ----
{
  const d = blank();
  building(d, 100, 40, 260, 160);               // the building
  building(d, 262, 40, 330, 160);               // a shape a hair-line away (an annex, no writing)
  paint(d, 290, 158, 310, 380, FILL);           // a long walkway hanging off the annex: 5 m wide, 55 m long
  paint(d, 270, 376, 340, 430, FILL);           // ending in a wide shelter
  text(d, 170, 90, 40, 8);
  const parts = { radius: 12, cap: 60000, sliver: 3, share: 1, metre: 4, lobby: 6, walkway: 0.5 };
  const merge = { join: 3, foreign: [], rounds: 1, growth: 5, maxPiece: 2, minPiece: 50, parts: parts };
  const r = O.trace(d, W, H, [180, 100], { reach: 24, open: 3, merge: merge });
  const b = bounds(r.ring);
  assert(b.x1 >= 326, 'the annex still joins: ' + JSON.stringify(b));
  assert(b.y1 <= 166, 'the walkway and its shelter are not part of it: ' + JSON.stringify(b));
  const without = O.trace(d, W, H, [180, 100], { reach: 24, open: 3, merge: Object.assign({}, merge, { parts: { radius: 12, cap: 60000, sliver: 3, share: 1 } }) });
  assert(bounds(without.ring).y1 >= 428, 'without the walkway rule they come with it: ' + JSON.stringify(bounds(without.ring)));
}

// ---- A place named for several units ("LT 76-79") takes all its shapes, big or small ----
{
  assert(O.isGroup('LT 76-79') && O.isGroup('Lecture Theatres 1 to 4') && O.isGroup('LT 76\u201379'), 'range names are groups');
  assert(!O.isGroup('Blk 7') && !O.isGroup('Block 58') && !O.isGroup('Food Club') && !O.isGroup('Blk 7A'), 'single places are not');
  const d = blank();
  building(d, 300, 100, 350, 300);              // the small strip the place sits on (50 x 200)
  building(d, 150, 110, 298, 300);              // a bigger shape beside it, a hair-line away (148 x 190: about three times)
  text(d, 200, 200, 30, 8);
  const normal = { join: 3, foreign: [], rounds: 1, growth: 2.2, maxPiece: 1.3, minPiece: 40 };
  const group = { join: 3, foreign: [], rounds: 2, growth: 8, maxPiece: 8, minPiece: 40 };
  const one = O.trace(d, W, H, [325, 200], { reach: 24, open: 3, merge: normal });
  assert(bounds(one.ring).x0 >= 298, 'the usual limits leave the big shape out: ' + JSON.stringify(bounds(one.ring)));
  const all = O.trace(d, W, H, [325, 200], { reach: 24, open: 3, merge: group });
  assert(bounds(all.ring).x0 <= 152 && bounds(all.ring).x1 >= 348, 'a group takes both shapes: ' + JSON.stringify(bounds(all.ring)));
  // another building's label still keeps its shape out
  const marked = O.trace(d, W, H, [325, 200], { reach: 24, open: 3, merge: Object.assign({}, group, { foreign: [[200, 204]] }) });
  assert(bounds(marked.ring).x0 >= 298, 'a shape with another building\'s name stays out: ' + JSON.stringify(bounds(marked.ring)));
}

console.log('outline ok');
