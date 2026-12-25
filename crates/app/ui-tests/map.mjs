// node ui-tests/map.mjs — places, distances and the fitting look of the map.
import fs from 'node:fs'; import assert from 'node:assert/strict';
const src = fs.readFileSync(new URL('../ui/map.js', import.meta.url), 'utf8').replace(/^import .*$/gm, '').replace(/^/, "const h = () => {}, t = (k, v) => v ? k + ' ' + v.x : k, local = () => 'en', line = h, invoke = h;\n");
const m = await import('data:text/javascript,' + encodeURIComponent(src));
for (const p of [[35, 25], [-33.9, 151.2], [0, 0], [70, -179.9]]) { const b = m.unproject(...m.project(...p, 12), 12); assert.ok(Math.abs(b[0] - p[0]) < 1e-6 && Math.abs(b[1] - p[1]) < 1e-6); }
assert.deepEqual(m.project(0, 0, 0), [128, 128]);
const pts = [[34, 24.8], [34.05, 25], [33.95, 24.9]], v = m.fitting(pts, 600, 400), c = m.project(...v.at, v.z);
for (const p of pts) { const q = m.project(...p, v.z); assert.ok(Math.abs(q[0] - c[0]) <= 300 && Math.abs(q[1] - c[1]) <= 200, 'every point is in sight'); }
assert.equal(m.fitting([[34, 25]], 600, 400).z, 14); assert.equal(m.fitting([], 600, 400), null); assert.equal(m.fitting(pts, 10, 10).z >= 2, true);
assert.equal(m.round(3), 5); assert.equal(m.round(1000), 1000); assert.equal(m.round(620), 1000); assert.equal(m.far(850), '850 m'); assert.equal(m.far(2100), '2.1 km');
assert.equal(m.apart(null, 0), ''); assert.equal(m.apart(4.9, 0), '4.9 km'); assert.equal(m.apart(4.9, 2918), 'some 4.9 km'); assert.equal(m.apart(.3, 5836), 'within 6.1 km');
assert.deepEqual(m.around({ lat: 34, lon: 25 }), [[34, 25]]); const [q, w] = m.around({ lat: 34, lon: 25, off: 2918 }); assert.ok(Math.abs((w[0] - q[0]) * 111.32 - 5.836) < .01 && w[1] - q[1] > w[0] - q[0]);
console.log('ok: map');
