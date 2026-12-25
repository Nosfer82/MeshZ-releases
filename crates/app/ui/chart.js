// One line, one scale, one chart for each thing measured; a pointer reads it anywhere.
import { h } from './dom.js';
import { t, local } from './words.js';

const NS = 'http://www.w3.org/2000/svg';
const s = (tag, at, ...kids) => { const e = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(at)) e.setAttribute(k, v); e.append(...kids); return e; };
/** Round steps, at most `most` lines. */
export function steps(low, high, most = 4) {
  const raw = (high - low) / most, p = 10 ** Math.floor(Math.log10(raw)), step = [1, 2, 2.5, 5, 10].map(n => n * p).find(n => n >= raw - 1e-9), out = [];
  for (let v = Math.ceil(low / step - 1e-9) * step; v <= high + step * 1e-6; v += step) out.push(+v.toFixed(6));
  return out;
}
/** The scale: never flatter than `least`, inside the limits that make sense. */
export function scale(values, least, floor = -Infinity, top = Infinity) {
  let a = Math.min(...values), b = Math.max(...values); const pad = Math.max((b - a) * 0.12, (least - (b - a)) / 2, 0);
  a = Math.max(floor, a - pad); b = Math.min(top, b + pad);
  if (b - a < least) { if (a <= floor) b = Math.min(top, a + least); else a = Math.max(floor, b - least); }
  return [a, b];
}
/** Splits where nothing was measured for long. */
export const runs = (points, gap) => { const out = []; let r; for (const p of points) { if (!r || p[0] - r[r.length - 1][0] > gap) out.push(r = []); r.push(p); } return out; };
const when = (x, long) => new Date(x * 1000).toLocaleString(local(), long ? { day: 'numeric', month: 'numeric', hour: '2-digit', minute: '2-digit' } : { hour: '2-digit', minute: '2-digit' });

export function chart({ title, points, say, least, floor, top, from, to, extra }) {
  points = [...points].sort((a, b) => a[0] - b[0]);
  const last = points.at(-1), low = points.length && Math.min(...points.map(p => p[1])), high = points.length && Math.max(...points.map(p => p[1]));
  const box = h('div', { class: 'plot' }), tip = h('div', { class: 'tip', hidden: true });
  const card = h('div', { class: 'card chart' }, h('div', { class: 'ctop' }, h('div', {}, h('h3', {}, title), h('b', {}, last ? say(last[1]) : '–')), extra || (last && h('span', {}, t('h_range', { a: say(low), b: say(high) })))), box);
  if (!last) { box.append(h('div', { class: 'none' }, t('h_none'))); return card; }
  const draw = () => {
    const w = box.clientWidth, g = box.clientHeight; if (w < 60 || g < 40) return;
    const L = 46, R = 10, T = 8, B = 20, [a, b] = scale(points.map(p => p[1]), least, floor, top), x = v => L + (v - from) / (to - from) * (w - L - R), y = v => T + (b - v) / (b - a) * (g - T - B), days = to - from > 90000;
    const root = s('svg', { width: w, height: g, role: 'img', 'aria-label': `${title}: ${say(last[1])}, ${t('h_range', { a: say(low), b: say(high) })}` });
    for (const v of steps(a, b, g > 130 ? 4 : 2)) root.append(s('line', { x1: L, x2: w - R, y1: y(v), y2: y(v), class: 'grid1' }), s('text', { x: L - 7, y: y(v) + 4, class: 'tick', 'text-anchor': 'end' }, say(v)));
    const n = Math.max(2, Math.min(6, Math.floor((w - L) / 90)));
    for (let i = 0; i <= n; i++) { const v = from + (to - from) * i / n; root.append(s('text', { x: x(v), y: g - 4, class: 'tick', 'text-anchor': i === 0 ? 'start' : i === n ? 'end' : 'middle' }, days ? new Date(v * 1000).toLocaleDateString(local(), { day: 'numeric', month: 'numeric' }) : when(v))); }
    for (const r of runs(points, (to - from) / 24)) r.length > 1 ? root.append(s('polyline', { class: 'line1', points: r.map(p => `${x(p[0]).toFixed(1)},${y(p[1]).toFixed(1)}`).join(' ') })) : root.append(s('circle', { class: 'dot1', cx: x(r[0][0]), cy: y(r[0][1]), r: 3 }));
    const cross = s('line', { class: 'cross', y1: T, y2: g - B, visibility: 'hidden' }), dot = s('circle', { class: 'dot1 ring1', r: 5, visibility: 'hidden' }); root.append(cross, dot);
    const show = i => { const p = points[i], px = x(p[0]); cross.setAttribute('x1', px); cross.setAttribute('x2', px); dot.setAttribute('cx', px); dot.setAttribute('cy', y(p[1])); cross.setAttribute('visibility', 'visible'); dot.setAttribute('visibility', 'visible'); tip.replaceChildren(h('b', {}, say(p[1])), h('span', {}, when(p[0], true))); tip.hidden = false; tip.style.left = Math.min(Math.max(px, 60), w - 60) + 'px'; at = i; };
    let at = points.length - 1; const hide = () => { tip.hidden = true; cross.setAttribute('visibility', 'hidden'); dot.setAttribute('visibility', 'hidden'); };
    root.addEventListener('pointermove', e => { const m = e.clientX - root.getBoundingClientRect().left; let best = 0; points.forEach((p, i) => { if (Math.abs(x(p[0]) - m) < Math.abs(x(points[best][0]) - m)) best = i; }); show(best); });
    root.addEventListener('pointerleave', hide); box.onfocus = () => show(at); box.onblur = hide; box.onkeydown = e => { const d = { ArrowLeft: -1, ArrowRight: 1 }[e.key]; if (d) { e.preventDefault(); show(Math.max(0, Math.min(points.length - 1, at + d))); } };
    box.replaceChildren(root, tip); tip.hidden = true;
  };
  box.tabIndex = 0; new ResizeObserver(draw).observe(box);
  return card;
}
