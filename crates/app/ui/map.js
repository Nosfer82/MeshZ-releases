// The map: real pictures when the person wants them, else rings of distance.
import { h } from './dom.js';
import { t, local } from './words.js';
import { line } from './icons.js';
import { invoke } from './common.js';

export const project = (lat, lon, z) => { const n = 256 * 2 ** z, s = Math.sin(Math.max(-85, Math.min(85, lat)) * Math.PI / 180); return [(lon + 180) / 360 * n, (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * n]; };
export const unproject = (x, y, z) => { const n = 256 * 2 ** z; return [Math.atan(Math.sinh(Math.PI * (1 - 2 * y / n))) * 180 / Math.PI, x / n * 360 - 180]; };
export const metres = (lat, z) => 40075016 * Math.cos(lat * Math.PI / 180) / (256 * 2 ** z);
/** The closest look that shows every point; whole steps, so that the pictures stay sharp. */
export function fitting(points, w, h_) {
  if (!points.length) return null;
  const la = points.map(p => p[0]), lo = points.map(p => p[1]);
  for (let z = 14; z >= 2; z--) { const a = project(Math.max(...la), Math.min(...lo), z), b = project(Math.min(...la), Math.max(...lo), z); if (z === 2 || (b[0] - a[0] <= Math.max(w - 110, 60) && b[1] - a[1] <= Math.max(h_ - 110, 60))) return { z, at: unproject((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, z) }; }
}
export const far = m => m >= 1000 ? (m / 1000).toLocaleString(local(), { maximumFractionDigits: m < 10000 ? 1 : 0 }) + ' km' : Math.round(m) + ' m';
/** A distance is only as good as the two places: near ones can only be told as "up to". */
export const apart = (km, off) => km == null ? '' : !off ? far(km * 1000) : km * 1000 < off ? t('within', { x: far(km * 1000 + off) }) : t('some', { x: far(km * 1000) });
/** The corners around a rough place, so that its circle is in sight too. */
export const around = p => { if (!p.off) return [[p.lat, p.lon]]; const a = p.off / 111320, b = a / Math.cos(p.lat * Math.PI / 180); return [[p.lat - a, p.lon - b], [p.lat + a, p.lon + b]]; };
export const round = m => { const p = 10 ** Math.floor(Math.log10(m)); return [1, 2, 5, 10].map(n => n * p).find(n => n >= m); };

const pictures = new Map();
const picture = (z, x, y) => { const k = `${z}/${x}/${y}`; if (!pictures.has(k)) { if (pictures.size > 400) { const [o, p] = pictures.entries().next().value; pictures.delete(o); p.then(u => u && URL.revokeObjectURL(u)); } pictures.set(k, invoke('tile', { z, x, y }).then(b => URL.createObjectURL(new Blob([b], { type: 'image/png' }))).catch(() => { setTimeout(() => pictures.delete(k), 20000); return null; })); } return pictures.get(k); };
export const forget = () => { for (const p of pictures.values()) p.then(u => u && URL.revokeObjectURL(u)); pictures.clear(); };

export class World {
  constructor({ pick, ask, online }) {
    this.pick = pick; this.online = online; this.points = []; this.view = null; this.moved = false;
    this.ground = h('div', { class: 'ground' }); this.marks = h('div', { class: 'marks' }); this.extra = h('div', { class: 'marks through' }); this.track = []; this.spots = []; this.cap = h('div', { class: 'cap' });
    this.askB = h('button', { class: 'cap ask', onclick: ask }, line('map'), t('map_ask'));
    this.credit = h('div', { class: 'credit' }, '© OpenStreetMap');
    this.el = h('div', { class: 'card world', tabindex: 0, 'aria-label': t('map') }, this.ground, this.extra, this.marks, h('div', { class: 'mapbar' }, [['add', 'bigger', () => this.zoom(1)], ['minus', 'smaller', () => this.zoom(-1)], ['me', 'fit', () => { this.moved = false; this.draw(); }]].map(([i, w, f]) => h('button', { title: t(w), 'aria-label': t(w), onclick: f }, line(i)))), this.caps = h('div', { class: 'caps' }, this.cap, this.askB), this.credit);
    this.el.addEventListener('wheel', e => { e.preventDefault(); const r = this.el.getBoundingClientRect(); this.zoom(e.deltaY < 0 ? 1 : -1, [e.clientX - r.left, e.clientY - r.top]); }, { passive: false });
    this.el.addEventListener('keydown', e => { const m = { ArrowLeft: [-80, 0], ArrowRight: [80, 0], ArrowUp: [0, -80], ArrowDown: [0, 80] }[e.key]; if (m) { e.preventDefault(); this.shift(...m); } else if (e.key === '+' || e.key === '=') this.zoom(1); else if (e.key === '-') this.zoom(-1); });
    this.el.addEventListener('pointerdown', e => { if (e.button || e.target.closest('button')) return; this.el.setPointerCapture(e.pointerId); let [x, y] = [e.clientX, e.clientY]; const go = e => { this.shift(x - e.clientX, y - e.clientY); [x, y] = [e.clientX, e.clientY]; }, end = () => { this.el.removeEventListener('pointermove', go); this.el.removeEventListener('pointerup', end); this.el.removeEventListener('pointercancel', end); }; this.el.addEventListener('pointermove', go); this.el.addEventListener('pointerup', end); this.el.addEventListener('pointercancel', end); });
    new ResizeObserver(() => this.draw()).observe(this.el);
  }
  set(points, text) { this.points = points; this.cap.textContent = text; this.cap.hidden = !text; this.draw(); }
  places(track, spots) { this.track = track; this.spots = spots; this.draw(); }
  shift(x, y) { if (!this.view) return; const { z, at } = this.view, p = project(...at, z); this.view.at = unproject(p[0] + x, p[1] + y, z); this.moved = true; this.draw(); }
  zoom(d, at) {
    if (!this.view) return;
    const { z } = this.view, n = Math.max(2, Math.min(17, z + d)); if (n === z) return;
    const w = this.el.clientWidth, g = this.el.clientHeight, [x, y] = at || [w / 2, g / 2], c = project(...this.view.at, z), under = unproject(c[0] + x - w / 2, c[1] + y - g / 2, z), q = project(...under, n);
    this.view = { z: n, at: unproject(q[0] - x + w / 2, q[1] - y + g / 2, n) }; this.moved = true; this.draw();
  }
  draw() {
    const w = this.el.clientWidth, g = this.el.clientHeight; if (!w || !g) return;
    const on = this.online(); this.askB.hidden = on || !this.points.length; this.credit.hidden = !on || !this.points.length;
    if (!this.moved || !this.view) {
      // The words at the bottom must not lie over a mark, so the points get the room above them.
      const low = this.caps.offsetHeight ? Math.min(this.caps.offsetHeight + 12, g / 2) : 0, room = g - low;
      this.view = fitting(this.points.filter(p => p.near).flatMap(p => p.own ? around(p) : [[p.lat, p.lon]]), w, room) || fitting(this.points.map(p => [p.lat, p.lon]), w, room);
      if (this.view) { const { z, at } = this.view, c = project(...at, z); this.view.at = unproject(c[0], c[1] + low / 2, z); }
    }
    if (!this.view) { this.ground.replaceChildren(h('div', { class: 'empty' }, t('no_place'))); this.marks.replaceChildren(); this.extra.replaceChildren(); return; }
    const { z, at } = this.view, c = project(...at, z), left = c[0] - w / 2, top = c[1] - g / 2, spot = p => { const q = project(p.lat, p.lon, z); return [q[0] - left, q[1] - top]; };
    const own = this.points.find(p => p.own);
    if (on) this.tiles(z, left, top, w, g); else this.rings(own ? spot(own) : [w / 2, g / 2], own ? own.lat : at[0], z, w, g);
    const at_ = (lat, lon) => { const q = project(lat, lon, z); return [q[0] - left, q[1] - top]; }, NS = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(NS, 'svg'); svg.setAttribute('class', 'trail');
    // A gap of more than three hours is not a walk.
    let part = []; const parts = [part]; this.track.forEach((p, i) => { if (i && p[0] - this.track[i - 1][0] > 10800) parts.push(part = []); part.push(at_(p[1], p[2]).map(n => n.toFixed(1)).join()); });
    for (const p of parts) if (p.length > 1) { const l = document.createElementNS(NS, 'polyline'); l.setAttribute('points', p.join(' ')); svg.append(l); }
    const ring = p => { const [x, y] = spot(p), r = p.off / metres(p.lat, z); return h('div', { class: 'off' + (p.own ? ' own' : ''), 'data-n': String(p.num), style: `left:${x - r}px;top:${y - r}px;width:${2 * r}px;height:${2 * r}px` }); };
    this.extra.replaceChildren(...this.points.filter(p => p.off).map(ring), svg, ...this.spots.map(s => { const [x, y] = at_(s.lat, s.lon); return x > -20 && y > -20 && x < w + 20 && y < g + 20 && h('i', { class: 'spot' + (s.n ? ' yes' : ''), style: `left:${x}px;top:${y}px`, title: t('spot_n', { n: s.n }) }, s.n ? String(s.n) : '×'); }).filter(Boolean));
    // The own one first, so that a node close by lies over it and can be clicked.
    this.marks.replaceChildren(...[...this.points].sort((a, b) => !!b.own - !!a.own).map(p => { const [x, y] = spot(p); return x > -40 && y > -40 && x < w + 40 && y < g + 40 && h('button', { class: 'mark' + (p.own ? ' own' : '') + (p.own && p.off ? ' rough' : ''), onpointerenter: () => this.extra.querySelector(`[data-n="${p.num}"]`)?.classList.add('seen'), onpointerleave: () => this.extra.querySelector(`[data-n="${p.num}"]`)?.classList.remove('seen'), style: `left:${x}px;top:${y}px;${p.own ? '' : `background:${p.color}`}`, title: p.name, 'aria-label': p.name, onclick: () => !p.own && this.pick(p.num) }, p.own ? '' : p.short); }).filter(Boolean));
  }
  tiles(z, left, top, w, g) {
    const n = 2 ** z, want = new Map();
    for (let y = Math.max(0, Math.floor(top / 256)); y <= Math.min(n - 1, Math.floor((top + g) / 256)); y++) for (let x = Math.floor(left / 256); x <= Math.floor((left + w) / 256); x++) want.set(`${z}/${x}/${y}`, [x, y]);
    for (const e of [...this.ground.children]) if (!want.has(e.dataset?.k)) e.remove();
    const here = new Map([...this.ground.children].map(e => [e.dataset.k, e]));
    for (const [k, [x, y]] of want) {
      let e = here.get(k);
      if (!e) { e = h('img', { alt: '', draggable: 'false', 'data-k': k }); this.ground.append(e); picture(z, ((x % n) + n) % n, y).then(u => u ? e.src = u : e.remove()); }
      e.style.transform = `translate(${Math.round(x * 256 - left)}px,${Math.round(y * 256 - top)}px)`;
    }
  }
  rings([x, y], lat, z, w, g) {
    const m = metres(lat, z), step = round(Math.min(w, g) * m / 5), r = step / m, far_ = Math.hypot(Math.max(x, w - x), Math.max(y, g - y));
    const out = []; for (let i = 1; i * r < far_ && i < 30; i++) out.push(h('div', { class: 'ring', style: `left:${x - i * r}px;top:${y - i * r}px;width:${2 * i * r}px;height:${2 * i * r}px` }, h('span', {}, far(i * step))));
    this.ground.replaceChildren(...out);
  }
}
