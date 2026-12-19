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

// Finding the label among the words the phone read.
{
  const boxes = [
    { t: 'Blk 37', x: 100, y: 200, w: 40, h: 12 }, { t: 'Blk 37', x: 300, y: 600, w: 40, h: 12 },
    { t: 'Blk 38', x: 130, y: 210, w: 40, h: 12 }, { t: '535', x: 110, y: 205, w: 20, h: 10 }, { t: 'Munch', x: 10, y: 10, w: 40, h: 12 },
    { t: 'MusicBox', x: 60, y: 60, w: 50, h: 12 }
  ];
  const near = O.findLabel(boxes, { kind: 'block', mark: '37', name: 'Blk 37' }, 110, 205);
  assert.strictEqual(near.x, 100);
  assert.strictEqual(O.findLabel(boxes, { kind: 'block', mark: '37', name: 'Blk 37' }, 300, 600).y, 600, 'the nearer of two');
  assert.strictEqual(O.findLabel(boxes, { kind: 'block', mark: '3', name: 'Blk 3' }, 0, 0), null, 'Blk 3 is not Blk 37');
  assert.strictEqual(O.findLabel(boxes, { kind: 'food', mark: '', name: 'Munch' }, 0, 0).t, 'Munch');
  assert.strictEqual(O.findLabel(boxes, { kind: 'facility', mark: '', name: 'Music Box' }, 0, 0).t, 'MusicBox');
  assert.strictEqual(O.findLabel(boxes, { kind: 'facility', mark: '', name: 'Training Field' }, 0, 0), null);
  assert.strictEqual(O.findLabel([], { kind: 'block', mark: '37', name: 'Blk 37' }, 0, 0), null);
}
console.log('outline ok');
