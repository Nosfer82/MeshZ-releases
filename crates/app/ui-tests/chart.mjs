// node ui-tests/chart.mjs — scales, steps and gaps of the charts.
import fs from 'node:fs'; import assert from 'node:assert/strict';
const src = fs.readFileSync(new URL('../ui/chart.js', import.meta.url), 'utf8').replace(/^import .*$/gm, '').replace(/^/, "const h = () => {}, t = k => k, local = () => 'en';\n");
const m = await import('data:text/javascript,' + encodeURIComponent(src));
assert.deepEqual(m.steps(0, 100), [0, 25, 50, 75, 100]); assert.ok(m.steps(3.9, 4.2).length >= 2 && m.steps(3.9, 4.2).length <= 5); assert.ok(m.steps(-12.3, 8).every(v => v >= -12.3 && v <= 8));
for (const [v, least, a, b] of [[[4.2], .2, 0, 9], [[0, 0], 20, 0, 100], [[100], 20, 0, 100], [[-5, 7], 8], [[27.4, 27.5], 4]]) { const [x, y] = m.scale(v, least, a, b); assert.ok(y - x >= least - 1e-9 && x <= Math.min(...v) && y >= Math.max(...v) && x >= (a ?? -Infinity) && y <= (b ?? Infinity), `${v} -> ${x}..${y}`); }
assert.deepEqual(m.runs([[0, 1], [5, 1], [100, 1]], 10).map(r => r.length), [2, 1]); assert.deepEqual(m.runs([], 1), []);
console.log('ok: chart');
