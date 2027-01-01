import { look as newer } from './update.js';
import { h, sheet, choose } from './dom.js';
import { t, why, local } from './words.js';
import { line, tracker, board } from './icons.js';
import { $, invoke, listen, me, note, problem, look, lights, wins, seg } from './common.js';
import { World, far, forget, apart } from './map.js';
import { chart } from './chart.js';

const boot = await invoke('begin');
const S = { page: 'home', set: boot.settings, link: await invoke('card'), talk: await invoke('talk_all'), who: { channel: 0, node: 0 }, wish: {}, found: null, searching: false, drafts: new Map(), asks: [], places: { track: [], spots: [], range: null }, hours: 24, table: false, sigNode: 0, devices: [], ports: [], known: boot.settings.known, near: null, asking: false };
look(S.set, boot.windows_language); // the words are needed from here on
const EVERYONE = 0xFFFFFFFF;
const C = () => S.link.card?.complete ? S.link.card : null;
const save = () => invoke('save_settings', { settings: S.set }).catch(problem);
const keep_new = { get set() { return S.set; }, save, busy: () => false, close: () => new Promise(r => setTimeout(r, 900)).then(() => me.close()) };
const nowDev = () => S.devices.find(d => d.now);
const num = (n, d = 0) => n.toLocaleString(local(), { minimumFractionDigits: d, maximumFractionDigits: d });

// ---- words for things
function ago(s) {
  if (!s) return t('never');
  const n = Math.max(0, Date.now() / 1000 - s);
  return n < 60 ? t('just') : n < 3600 ? t('ago_m', { n: Math.floor(n / 60) }) : n < 86400 ? t('ago_h', { n: Math.floor(n / 3600) }) : t('ago_d', { n: Math.floor(n / 86400) });
}
const hops = n => n.mqtt ? t('via_net') : n.hops == null ? '' : n.hops === 0 ? t('hops0') : n.hops === 1 ? t('hops1') : t('hops', { n: n.hops });
const clock = s => { const d = new Date(s * 1000), same = d.toDateString() === new Date().toDateString(); return d.toLocaleString(local(), same ? { hour: '2-digit', minute: '2-digit' } : { day: 'numeric', month: 'numeric', hour: '2-digit', minute: '2-digit' }); };
const COLORS = ['#8453c9', '#22935a', '#c2571f', '#16858f', '#b83b7d', '#3f6fb8', '#8a6d1a', '#5c6b80'];
const color = n => COLORS[(n ^ n >>> 7 ^ n >>> 15) % COLORS.length & 7];
const nameOf = num => { const n = num === C()?.num ? C() : C()?.nodes.find(x => x.num === num); return n?.name || '!' + (num >>> 0).toString(16).padStart(8, '0'); };
const shortOf = n => n.short || n.id.slice(-4);
const face = n => h('div', { class: 'av', style: `background:${color(n.num)}` }, shortOf(n));
const dist = n => apart(n.km, (n.off || 0) + (C()?.off || 0));
const every = n => !n ? t('every_std') : n < 3600 ? t('every_m', { n: Math.round(n / 60) }) : n === 3600 ? t('every_h1') : t('every_h', { n: num(n / 3600, n % 3600 ? 1 : 0) });

// ---- calling and asking
const strength = d => d >= 0 ? 3 : d >= -10 ? 2 : 1;
const sigWord = d => t(['', 'sig_low', 'sig_mid', 'sig_good'][strength(d)]);
const sig = d => d == null ? null : h('span', { class: 'sig', title: `${num(d, 1)} dB` }, [1, 2, 3].map(i => h('i', { class: i <= strength(d) && 'on' })));
const lastPing = () => S.asks.findLast(a => a.kind === 'ping');
const sigText = d => `${sigWord(d)} (${num(d, 1)} dB)`;
function nearCard() {
  const a = lastPing(); if (!a) return null;
  const left = Math.max(0, Math.ceil(a.time + 30 - Date.now() / 1000)), n = a.answers.length;
  return h('div', { class: 'card near', 'aria-live': 'polite' }, h('div', { class: 'top' }, line('ping'), h('b', {}, a.error ? t(a.error) : !a.done ? t('calling', { n: left }) : n ? t('near_n', { n }) : t('near_0')), a.done && h('small', {}, ago(a.time))),
    n > 0 && h('div', { class: 'got' }, [...a.answers].sort((x, y) => (y.there ?? -99) - (x.there ?? -99)).map(x => { const k = C()?.nodes.find(y => y.num === x.num) || { num: x.num, id: '!' + x.num.toString(16) }; return h('div', { class: 'n' }, face(k), h('div', {}, h('b', {}, (k.name || k.id) + (k.km == null ? '' : ` · ${dist(k)}`)), h('small', {}, [x.there != null && t('hears_you', { x: sigText(x.there) }), x.back != null && t('you_hear', { x: sigText(x.back) })].filter(Boolean).join(' · ')))); })),
    a.done && !n && !a.error && h('p', {}, t('near_0x')));
}
async function ping() { if (!await choose(t('ping_t'), t('ping_x'), [['y', t('call')]])) return; try { await invoke('question', { kind: 'ping', who: 0 }); S.asks = await invoke('asks'); go('nodes'); } catch (e) { problem(e); } }
const chain = (word, l) => h('div', {}, h('div', { class: 'lab2' }, t(word)), h('div', { class: 'chainz' }, l.flatMap((x, i) => [i > 0 && h('span', { class: 'arr' }, '→', sig(x.snr), x.snr != null && num(x.snr, 1) + ' dB'), h('span', { class: 'hop' }, x.num == null ? t('someone') : nameOf(x.num))])));
let openWay = null;
function wayBody(num_) {
  const a = S.asks.findLast(a => a.kind === 'way' && a.to === num_), x = nameOf(num_);
  if (!a || (!a.done && !a.error)) return [h('p', {}, t('way_wait', { x })), h('div', { class: 'busybar' }, h('i'))];
  if (a.error) return [h('p', {}, t(a.error))];
  return a.answers[0] ? [chain('way_there', a.answers[0].there), chain('way_back', a.answers[0].back)] : [h('p', {}, t('way_none'))];
}
async function way(n) {
  try { await invoke('question', { kind: 'way', who: n.num }); S.asks = await invoke('asks'); } catch (e) { problem(e); return; }
  const body = h('div', { class: 'form' }); openWay = () => body.replaceChildren(...wayBody(n.num)); openWay();
  await sheet(close => [h('h2', {}, t('way_t', { x: n.name || n.id })), body, h('div', { class: 'end' }, h('button', { class: 'btn main', autofocus: true, onclick: () => close() }, t('close')))], true); openWay = null;
}
async function where(n) { const x = n.name || n.id; if (!await choose(t('place_t', { x }), t('place_x'), [['y', t('ask')]])) return; try { await invoke('question', { kind: 'place', who: n.num }); S.asks = await invoke('asks'); note('info', t('way_wait', { x })); } catch (e) { problem(e); } }
const told_ = new Set();
function drawAsks() {
  for (const a of S.asks) if (a.kind === 'place' && a.done && !told_.has(a.id)) { told_.add(a.id); const x = nameOf(a.to); if (a.answers.length) note('ok', t('place_ok', { x })); else note('info', t('place_none', { x }), a.error && t(a.error)); }
  openWay?.();
  if (S.page === 'nodes') { const o = document.querySelector('.near'), n = nearCard(); if (o && n) o.replaceWith(n); else if (n) $('page').prepend(n); }
}

// ---- track and range test
async function loadPlaces() { S.places = await invoke('places'); world.places(S.places.track, S.places.spots); if (S.page === 'map') drawBar(); }
async function toggleTrack() { S.set.keep_track = !S.set.keep_track; await save(); drawBar(); }
async function toggleRange() { const on = !S.places.range; if (on && !await choose(t('range_t'), t('range_x'), [['y', t('start')]])) return; try { await invoke('range', { on }); await loadPlaces(); } catch (e) { problem(e); } }

// ---- history
async function drawHistory(box) {
  const v = await invoke('history', { hours: S.hours }), to = Date.now() / 1000, from = to - S.hours * 3600, c = C(); if (!c) return;
  const take = (k, f = x => x) => v.points.filter(p => p[k] != null).map(p => [p.t, f(p[k])]);
  const heard = new Map(); for (const [, n] of v.signals) heard.set(n, (heard.get(n) || 0) + 1);
  const ids = [...heard.keys()].sort((a, b) => heard.get(b) - heard.get(a)); if (!heard.has(S.sigNode)) S.sigNode = ids[0] || 0;
  if (S.table) {
    const slot = S.hours <= 24 ? 1800 : S.hours <= 168 ? 10800 : 43200, by = new Map(); for (const p of v.points) { const k = Math.floor(p.t / slot) * slot; by.set(k, { ...by.get(k), ...Object.fromEntries(Object.entries(p).filter(([k]) => k !== 't')) }); }
    const f = (x, d, u) => x == null ? '' : num(x, d) + u;
    box.className = 'page'; box.replaceChildren(h('div', { class: 'card scroll' }, h('table', { class: 'tab' }, h('thead', {}, h('tr', {}, ['h_time', 'battery', 'h_volt', 'warm', 'light'].map(k => h('th', {}, t(k))))), h('tbody', {}, [...by].sort((a, b) => b[0] - a[0]).map(([k, p]) => h('tr', {}, h('td', {}, clock(k)), h('td', {}, p.b > 100 ? t('on_power') : f(p.b, 0, '%')), h('td', {}, f(p.v, 2, ' V')), h('td', {}, f(p.c, 1, '°')), h('td', {}, f(p.l, 0, '%')))))), !by.size && h('div', { class: 'none', style: 'padding:30px' }, t('h_none')))); return;
  }
  const pick = ids.length > 1 && h('select', { class: 'in', 'aria-label': t('h_signal0'), onchange: e => { S.sigNode = +e.target.value; drawHistory(box); } }, ids.slice(0, 30).map(n => h('option', { value: String(n), selected: n === S.sigNode }, nameOf(n))));
  box.className = 'page hists';
  box.replaceChildren(chart({ title: t('h_volt'), points: take('v'), say: x => num(x, 2) + ' V', least: .2, floor: 0, from, to }), chart({ title: t('warm'), points: take('c'), say: x => num(x, 1) + '°', least: 4, from, to }), chart({ title: t('light'), points: take('l'), say: x => num(x) + '%', least: 20, floor: 0, top: 100, from, to }),
    chart({ title: S.sigNode ? t('h_signal', { x: nameOf(S.sigNode) }) : t('h_signal0'), points: v.signals.filter(s => s[1] === S.sigNode).map(s => [s[0], s[2]]), say: x => num(x, 1) + ' dB', least: 8, from, to, extra: pick }));
}

// ---- messages
/** Messages whose channel is not on the card now; see book.rs. */
const GONE = 255;
const same = (n, w) => w.node ? n.to !== EVERYONE && (n.mine ? n.to : n.from) === w.node : n.to === EVERYONE && n.channel === w.channel;
const fresh = w => S.talk.filter(n => !n.seen && !n.mine && (!w || same(n, w))).length;
const draftKey = w => w.node ? 'n' + w.node : 'c' + w.channel;
const bubbles = list => list.map(n => h('div', { class: 'm' + (n.mine ? ' me' : '') + (n.state.startsWith('no_') && n.state !== 'no_one' ? ' bad' : '') }, !n.mine && h('small', {}, nameOf(n.from)), n.text, h('small', {}, clock(n.time) + (n.mine ? ' · ' + t('m_' + n.state) : ''))));
const conversation = most => { const l = S.talk.filter(n => same(n, S.who)); return h('div', { class: 'chat scroll' }, l.length ? bubbles(l.slice(-most)) : h('div', { class: 'none' }, t('no_msgs'))); };
function sayBox() {
  const c = C()?.channels.find(c => c.index === S.who.channel), w = { ...S.who };
  const input = h('input', { class: 'in', value: S.drafts.get(draftKey(w)) || '', disabled: !w.node && !c, placeholder: !w.node && !c ? t('c_old_x') : w.node ? t('write_to', { x: nameOf(w.node) }) : c?.lock === 'own' ? t('everyone') : t('everyone_pub'), 'aria-label': t('messages'), maxlength: 400 });
  const left = h('span', { class: 'left' }), b = h('button', { class: 'btn main', onclick: () => go() }, t('send'));
  const count = () => { const n = new TextEncoder().encode(input.value.trim()).length; left.textContent = n ? 200 - n : ''; left.classList.toggle('over', n > 200); b.disabled = !n || n > 200 || (!w.node && !c) || S.link.state !== 'live'; S.drafts.set(draftKey(w), input.value); };
  const go = async () => { if (b.disabled) return; const text = input.value; b.disabled = true; try { await invoke('say', { channel: w.node ? 0 : w.channel, who: w.node, text }); input.value = ''; } catch (e) { problem(e); } count(); };
  input.addEventListener('input', count); input.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.isComposing && !e.repeat) go(); });
  count();
  return h('div', { class: 'say' }, h('div', { class: 'box' }, input, left), b);
}
/** New messages come in without touching what is being written. */
function drawTalk() {
  const old = document.querySelector('.chat'); if (!old) return;
  const low = old.scrollHeight - old.scrollTop - old.clientHeight < 60, at = old.scrollTop, now = conversation(S.page === 'home' ? 30 : 500);
  old.replaceWith(now); now.scrollTop = low ? now.scrollHeight : at;
  const l = document.querySelector('.talks'); if (l) l.replaceWith(talks());
  const n = document.querySelector('.newn'); if (n) n.textContent = newWord();
  markSeen();
}
const newWord = () => { const n = fresh(S.who); return n ? t('new_n', { n }) : ''; };
function markSeen() { if (document.hasFocus() && S.page === 'messages' && fresh(S.who)) invoke('seen', { channel: S.who.channel, who: S.who.node }).catch(problem); }
function open(channel, node) { S.who = { channel, node }; go('messages'); document.querySelector('.say .in')?.focus(); }

// ---- pages
const stat = (icon, value, word) => h('div', { class: 'stat' }, line(icon), h('div', {}, h('b', { class: value == null && 'none' }, value ?? '–'), h('span', {}, word)));
function stats(c) {
  const sensor = v => v ?? null, lack = c.settings.sensors == null ? t('unknown') : c.settings.sensors ? t('soon') : t('off_card'), a = (v, w) => v == null ? `${t(w)}: ${lack}` : t(w) + (Date.now() / 1000 - c.air_time > 300 ? ` · ${ago(c.air_time)}` : '');
  return h('div', { class: 'stats' }, stat('bat', c.battery > 100 ? num(c.volt || 0, 2) + ' V' : c.battery == null ? null : c.battery + '%', c.battery > 100 ? t('on_power') : t('battery')), stat('heat', sensor(c.warm) == null ? null : num(c.warm, 1) + '°', a(c.warm, 'warm')), stat('sat', c.sats, c.sats == null ? `${t('sats0')}: ${t('unknown')}` : t('sats')), stat('sun', c.light == null ? null : num(c.light) + '%', a(c.light, 'light')));
}
const world = new World({ online: () => S.set.map_online, pick: n => open(0, n), ask: async () => { if (await choose(t('map_ask_t'), t('map_ask_x'), [['y', t('map_yes')]])) { S.set.map_online = true; await save(); world.draw(); } } });
function feedMap() {
  const c = C(); if (!c) return;
  const day = Date.now() / 1000 - 86400, pts = c.nodes.filter(n => n.lat != null).map(n => ({ num: n.num, lat: n.lat, lon: n.lon, off: n.off, name: `${n.name || n.id} · ${ago(n.heard)}${n.off ? ' · ' + t('approx_n', { x: far(n.off) }) : ''}`, short: shortOf(n), color: color(n.num), near: n.heard > day && !n.mqtt }));
  if (c.lat != null) pts.push({ own: true, near: true, num: c.num, lat: c.lat, lon: c.lon, off: c.off, name: (c.name || c.id) + (c.off ? ' · ' + t('approx_n', { x: far(c.off) }) : '') });
  world.set(pts, c.lat == null ? t('no_own') : c.off ? t('approx', { x: far(c.off) }) : t('hour_nodes', { n: c.nodes.filter(n => n.heard > Date.now() / 1000 - 3600).length }));
}
const warnings = c => [!c.legal && h('div', { class: 'warnline' }, t('region_bad')), c.newer && h('div', { class: 'warnline' }, t('newer'))];
const model = c => c.model || '';
const about = c => h('div', { class: 'card dev' }, c.tracker ? tracker() : board(), h('div', {}, h('b', {}, c.name || c.id), h('p', {}, model(c)), h('p', { style: 'margin-top:6px' }, `Meshtastic ${c.firmware} · ${c.region}`), h('div', { class: 'chips' }, h('span', { class: 'chip' }, h('i', { class: 'dot' + (S.link.state === 'live' ? '' : ' wait') }), t('by_' + (S.link.way?.by || 'usb'))), h('button', { class: 'chip', onclick: () => invoke('disconnect', { key: null }).catch(problem) }, t('disconnect')))));
const mainName = c => { const x = c.channels.find(x => x.index === S.who.channel); return S.who.node ? nameOf(S.who.node) : x ? '# ' + x.name : S.who.channel === GONE ? t('c_old') : ''; };
const PAGE = {
  home: c => ['home', about(c), h('div', { class: 'card' }, stats(c)), world.el, h('div', { class: 'card col' }, h('h3', {}, h('span', {}, mainName(c)), h('span', { class: 'newn' }, newWord())), conversation(30), sayBox())],
  map: () => ['', world.el],
  messages: () => ['talk', talks(), h('div', { class: 'card col' }, conversation(500), sayBox())],
  nodes: c => ['nodesp', nearCard(), h('div', { class: 'card listy' }, h('div', { class: 'head' }, ['n_name', 'n_heard', 'n_far', 'n_way', 'n_bat'].map(k => h('span', {}, t(k))), h('span')), h('div', { class: 'rows scroll' }, c.nodes.length ? c.nodes.map(n => h('div', { class: 'r' }, h('div', { class: 'n' }, face(n), h('div', {}, h('b', {}, n.name || n.id), h('small', {}, model(n) || t('unknown')))), h('span', { class: 'c' }, ago(n.heard)), h('span', { class: 'c' }, dist(n)), h('span', { class: 'c' }, hops(n)), h('span', { class: 'c' }, n.battery == null ? '' : n.battery > 100 ? t('on_power') : n.battery + '%'),
    h('span', { class: 'go2' }, n.lat != null && h('button', { title: t('to_map'), 'aria-label': t('to_map'), onclick: () => { go('map'); world.view = { z: 13, at: [n.lat, n.lon] }; world.moved = true; world.draw(); } }, line('map')), h('button', { title: t('way'), 'aria-label': t('way'), onclick: () => way(n) }, line('way')), h('button', { title: t('place'), 'aria-label': t('place'), onclick: () => where(n) }, line('sat')), h('button', { title: t('write'), 'aria-label': t('write'), onclick: () => open(0, n.num) }, line('msg'))))) : h('div', { class: 'none', style: 'padding:40px' }, t('no_nodes'))))],
  channels: c => ['stack', ...channelsPage(c)],
  history: () => { const box = h('div', { class: 'page hists' }); drawHistory(box).catch(problem); return ['', box]; },
  cardset: c => ['sets', settings(c), h('div', { class: 'card will' }, h('h3', {}, t('will')), h('p', {}, t('will1')), h('p', {}, t('will2')), h('p', {}, t('will3')), h('p', { class: 'soft' }, t('will4')))],
  copies: () => { const box = h('div', { class: 'page stack' }); drawCopies(box); return ['', box]; },
};
// ---- channels
const exactWord = x => x >= 32 ? t('e_exact') : x ? t('e_about', { x: far(23905787 / 2 ** x) }) : t('e0');
const EXACT = [0, 11, 13, 14, 15, 17, 32];
function channelsPage(c) {
  const has = n => c.channels.some(x => x.name === n && x.lock === 'public');
  return [...c.channels.map(x => { const list = [...new Set([...EXACT, x.exact])].sort((a, b) => a - b), pick = h('select', { class: 'in', title: t('c_where'), 'aria-label': t('c_where'), disabled: LOCKED() }, list.map(n => h('option', { value: String(n) }, exactWord(n)))); pick.value = String(x.exact); pick.addEventListener('change', async () => { if (!await changeChannels({ do: 'exact', index: x.index, exact: +pick.value })) pick.value = String(x.exact); });
    return h('div', { class: 'card chanl' }, h('div', { class: 'av', style: `background:${x.lock === 'own' ? '#22935a' : '#5c6b80'}` }, line(x.lock === 'own' ? 'lock' : 'chan')), h('div', {}, h('b', {}, x.name + (x.main ? ` · ${t('c_main')}` : '')), h('p', {}, t({ own: 'own', public: 'pub', open: 'open' }[x.lock])), h('p', {}, x.exact >= 32 ? t('c_exact') : x.exact ? t('c_about', { x: far(23905787 / 2 ** x.exact) }) : t('c_none'))),
      h('div', { class: 'acts' }, pick, h('button', { class: 'btn', onclick: () => open(x.index, 0) }, t('messages')), h('button', { class: 'btn', onclick: () => shareChannel(x) }, t('c_share')), !x.main && h('button', { class: 'btn', disabled: LOCKED(), title: t('d_remove'), 'aria-label': t('d_remove'), onclick: () => changeChannels({ do: 'remove', index: x.index }) }, line('bin')))); }),
  h('h3', { class: 'sub2' }, t('c_pub')), h('div', { class: 'two2' }, [['Test', 'c_test'], ['Bots', 'c_bots']].map(([n, w]) => h('div', { class: 'card chanl' }, h('div', { class: 'av', style: 'background:#5c6b80' }, line('chan')), h('div', {}, h('b', {}, n), h('p', {}, t(w))), has(n) ? h('span', { class: 'chip' }, line('ok'), t('c_have')) : h('button', { class: 'btn main', disabled: LOCKED(), onclick: () => changeChannels({ do: 'public', name: n }) }, t('c_add'))))), h('p', { class: 'none', style: 'padding:2px 8px' }, t('c_pub_x'))];
}
async function changeChannels(what) {
  try {
    const rows = await invoke('look_channels', { what });
    const ok = await sheet(close => [h('h2', {}, t('c_rev_t')), h('ul', { class: 'parts' }, rows.map(r => h('li', {}, `${t('d_' + r.what)}: ${r.what === 'exact' ? `${exactWord(r.before)} → ${exactWord(r.after)}` : r.after ?? r.before}`))), what.do === 'remove' && h('p', {}, t('c_rev_del')), h('p', {}, t('rev_x')), h('div', { class: 'end' }, h('button', { class: 'btn', autofocus: true, onclick: () => close() }, t('cancel')), h('button', { class: 'btn ' + (what.do === 'remove' ? 'danger' : 'main'), onclick: () => close(true) }, t(what.do === 'remove' ? 'del' : 'write_it')))]);
    if (!ok) return false;
    await invoke('make_channels', { what, rows: rows.length });
    S.who = { channel: 0, node: 0 }; return true;
  } catch (e) { problem(e); return false; }
}
const askText = (title, text, word, most) => { const input = h('input', { class: 'in', maxlength: most, autocomplete: 'off', 'aria-label': title }); return sheet(close => { const ok = () => input.value.trim() && close(input.value.trim()); input.addEventListener('keydown', e => { if (e.key === 'Enter') { e.preventDefault(); ok(); } }); queueMicrotask(() => input.focus()); return [h('h2', {}, title), h('p', {}, text), input, h('div', { class: 'end' }, h('button', { class: 'btn', onclick: () => close() }, t('cancel')), h('button', { class: 'btn main', onclick: ok }, word))]; }); };
async function newChannel() { const name = await askText(t('c_new'), `${t('c_new_x')} ${t('c_name')}.`, t('c_make'), 11); if (name) changeChannels({ do: 'add', name, own: true, exact: 0 }); }
async function joinLink() { const link = await askText(t('c_join'), t('c_join_x'), t('c_join_do'), 2100); if (link) changeChannels({ do: 'join', link }); }
async function shareChannel(x) {
  try {
    const q = await invoke('share', { index: x.index }), NS = 'http://www.w3.org/2000/svg', svg = document.createElementNS(NS, 'svg'), p = document.createElementNS(NS, 'path');
    let d = ''; for (let i = 0; i < q.dark.length; i++) if (q.dark[i] === '1') d += `M${i % q.size} ${Math.floor(i / q.size)}h1v1h-1z`;
    svg.setAttribute('viewBox', `0 0 ${q.size} ${q.size}`); svg.setAttribute('class', 'qr'); svg.setAttribute('shape-rendering', 'crispEdges'); p.setAttribute('d', d); p.setAttribute('fill', '#000'); svg.append(p);
    await sheet(close => [h('h2', {}, t('c_share_t', { x: x.name })), svg, h('p', {}, t('c_share_x')), h('div', { class: 'end' }, h('button', { class: 'btn', onclick: () => invoke('share_copy', { index: x.index }).then(() => note('ok', t('c_copied'))).catch(problem) }, t('c_copy')), h('button', { class: 'btn main', autofocus: true, onclick: () => close() }, t('close')))]);
  } catch (e) { problem(e); }
}

function talks() {
  const c = C(), one = (w, av, name, small) => h('button', { class: 'n' + (S.who.node === w.node && (w.node || S.who.channel === w.channel) ? ' on' : ''), onclick: () => open(w.channel, w.node) }, av, h('div', {}, h('b', {}, name), h('small', {}, small)), fresh(w) > 0 && h('span', { class: 'badge' }, fresh(w)));
  const spoke = new Set(S.talk.filter(n => n.to !== EVERYONE).map(n => n.mine ? n.to : n.from)); if (S.who.node) spoke.add(S.who.node);
  const old = S.talk.some(n => n.to === EVERYONE && n.channel === GONE), people = [...c.nodes].sort((a, b) => spoke.has(b.num) - spoke.has(a.num)); // the rest stays in the order they were heard
  return h('div', { class: 'card scroll talks' }, h('h3', {}, t('channels')), c.channels.map(x => one({ channel: x.index, node: 0 }, h('div', { class: 'av', style: `background:${x.lock === 'own' ? '#22935a' : '#5c6b80'}` }, '#'), x.name, t({ own: 'own', public: 'pub', open: 'open' }[x.lock]))), old && one({ channel: GONE, node: 0 }, h('div', { class: 'av', style: 'background:#5c6b80' }, '#'), t('c_old'), t('c_old_x')), h('h3', {}, t('people')), people.map(n => one({ channel: 0, node: n.num }, face(n), n.name || n.id, [hops(n), ago(n.heard)].filter(Boolean).join(' · '))));
}

// ---- settings of the card
const LOCKED = () => S.link.state !== 'live' || C()?.newer;
function settings(c) {
  const s = c.settings, get = k => k in S.wish ? S.wish[k] : s[k];
  const wish = (k, v, box) => { if (v === s[k] || (k === 'pin' && !v)) delete S.wish[k]; else S.wish[k] = v; box?.classList.toggle('changed', k in S.wish); drawBar(); };
  const row = (k, control, x) => h('div', { class: 'set' }, h('div', {}, t('s_' + k), h('small', {}, x || t(`s_${k}_x`))), control);
  const text = (k, most) => { const e = h('input', { class: 'in' + (k in S.wish ? ' changed' : ''), value: get(k) || '', maxlength: most, 'aria-label': t('s_' + k), disabled: LOCKED() }); e.addEventListener('input', () => wish(k, e.value.trim(), e)); return e; };
  const yes = k => { const e = h('div', { class: k in S.wish && 'changed' }); e.append(seg(get(k), [[true, t('yes')], [false, t('no')]], v => wish(k, v, e))); if (LOCKED() || s[k] == null) for (const b of e.querySelectorAll('button')) b.disabled = true; return e; };
  const times = [...new Set([s.every, 900, 1800, 3600, 10800, 21600, 43200, 86400])].sort((a, b) => a - b);
  const time = h('select', { class: 'in' + ('every' in S.wish ? ' changed' : ''), 'aria-label': t('s_every'), disabled: LOCKED() || s.every == null }, times.map(n => h('option', { value: String(n) }, every(n)))); time.value = String(get('every')); time.addEventListener('change', () => wish('every', +time.value, time));
  const pin = h('input', { class: 'in' + ('pin' in S.wish ? ' changed' : ''), type: 'password', inputmode: 'numeric', maxlength: 6, placeholder: t('pin_new'), value: S.wish.pin || '', autocomplete: 'off', 'aria-label': t('s_pin'), disabled: LOCKED() || s.pin == null }); pin.addEventListener('input', () => wish('pin', pin.value, pin));
  return h('div', { class: 'card scroll' }, row('long', text('long', 39)), row('short', text('short', 4)), row('sound', yes('sound')), row('every', time), row('sensors', yes('sensors')), row('pin', pin, s.pin == null ? t('unknown') : t('p_' + s.pin)), h('div', { class: 'set' }, h('div', {}, t('s_region'), h('small', {}, c.legal ? t('s_region_x') : t('region_bad'))), h('div', { class: 'lock' }, line('lock'), c.region)));
}
const show = (k, v) => k === 'pin' ? t({ factory: 'p_factory', own: 'hidden', none: 'p_none', random: 'p_random' }[v]) : typeof v === 'boolean' ? t(v ? 'yes' : 'no') : k === 'every' ? every(v) : v ?? '–';
async function review() {
  const wish = { ...S.wish };
  try {
    const rows = await invoke('look_change', { wish });
    if (!rows.length) { S.wish = {}; draw(); note('info', why('nothing')); return; }
    const ok = await sheet(close => [h('h2', {}, t('rev_t')), h('div', { class: 'diff' }, rows.flatMap(r => [h('span', {}, t('s_' + r.what)), h('span', { class: 'was' }, r.what === 'pin' ? t('was_' + r.before) : show(r.what, r.before)), h('span', {}, '→'), h('span', { class: 'will2' }, show(r.what, r.after))])), h('p', {}, t('rev_x')), rows.some(r => r.what === 'pin') && h('p', {}, t('rev_pin')), h('div', { class: 'end' }, h('button', { class: 'btn', autofocus: true, onclick: () => close() }, t('cancel')), h('button', { class: 'btn main', onclick: () => close(true) }, t('write_it')))], true);
    if (!ok) return;
    await invoke('make_change', { wish, rows: rows.length });
    S.wish = {}; draw();
  } catch (e) { problem(e); }
}

// ---- copies
async function drawCopies(box) {
  const l = await invoke('backups').catch(e => { problem(e); return []; });
  box.replaceChildren(h('div', { class: 'none', style: 'padding:4px 8px' }, l.length ? t('b_note') : [h('b', {}, t('b_none')), h('p', {}, t('b_none_x'))]), ...l.map(b => h('div', { class: 'card chanl' }, h('div', { class: 'av', style: 'background:#3f6fb8' }, line('save')), h('div', {}, h('b', {}, b.time ? new Date(b.time * 1000).toLocaleString(local(), { dateStyle: 'medium', timeStyle: 'short' }) : b.file), h('p', {}, b.bad ? t('b_bad') : `${b.name} · ${t('b_' + b.why)}`)),
    !b.bad && b.card === C()?.num && h('button', { class: 'btn', disabled: LOCKED(), onclick: () => restore(b.file) }, t('restore')), h('button', { class: 'btn', onclick: async () => { if (await choose(t('b_del_t'), t('b_del_x'), [['y', t('del')]], true)) { await invoke('backup_forget', { file: b.file }).catch(problem); drawCopies(box); } } }, t('del')))));
}
async function restore(file) {
  try {
    const rows = await invoke('look_back', { file });
    if (!rows.length) { note('ok', t('b_same')); return; }
    const ok = await sheet(close => [h('h2', {}, t('b_back_t')), h('ul', { class: 'parts' }, rows.map(r => h('li', {}, t('r_' + r.what)))), h('p', {}, t('rev_x')), h('div', { class: 'end' }, h('button', { class: 'btn', autofocus: true, onclick: () => close() }, t('cancel')), h('button', { class: 'btn main', onclick: () => close(true) }, t('write_it')))]);
    if (ok) await invoke('make_back', { file, rows: rows.length });
  } catch (e) { problem(e); }
}

// ---- connecting
const BY = { usb: 'usb', ble: 'bt', net: 'wifi', demo: 'nodes' };
const word = d => d.name || d.at || '';
const adding = () => S.page === 'add' || !S.devices.length || (!C() && S.link.state === 'off');
function connectPage() {
  const s = S.link.state, d = nowDev();
  if (!adding()) return ['ways1', h('div', { class: 'card way' }, d?.tracker === false ? board() : tracker(), h('h2', {}, d ? word(d) : ''), h('p', {}, t(s === 'waiting' ? 'e_no_cable' : s)), s !== 'waiting' && h('div', { class: 'busybar' }, h('i')), S.link.why && h('p', {}, why(S.link.why)), s !== 'writing' && h('button', { class: 'btn', onclick: () => invoke('disconnect', { key: null }) }, t('cancel')))];
  const has = k => S.devices.some(d => d.key === k && d.state !== 'off'), chip = () => h('span', { class: 'badge soft' }, t('connected'));
  const item = (icon, name, small, on, right) => h('button', { class: 'n found', disabled: !on, onclick: on }, h('div', { class: 'av', style: 'background:#0b6cf0' }, line(icon)), h('div', {}, h('b', {}, name), h('small', {}, small)), right);
  const usb = S.ports.map(p => { const k = 'usb:' + p.id, on = has(k); return item('usb', p.name && !/^USB|serial/i.test(p.name) ? p.name : p.port, p.kind === 'update' ? `${p.port} · ${t('in_update')}` : p.kind === 'maybe' ? `${p.port} · ${t('maybe')}` : p.port, p.kind !== 'update' && !on && (() => joinUsb(p)), on && chip()); });
  const old = S.known.filter(k => !k.key.startsWith('usb:') && !has(k.key));
  const input = h('input', { class: 'in', placeholder: t('wifi_addr'), 'aria-label': t('wifi_addr'), maxlength: 100, value: S.host || '' }), goNet = () => { S.host = input.value.trim(); if (S.host) join({ by: 'net', host: S.host }); };
  input.addEventListener('input', () => S.host = input.value); input.addEventListener('keydown', e => { if (e.key === 'Enter') goNet(); });
  const wait = (on, w, f) => on ? h('span', { class: 'chip' }, h('i', { class: 'dot wait' }), t(w)) : h('button', { class: 'btn main', onclick: f }, t('search'));
  return ['ways', S.link.why && h('div', { class: 'warnline' }, why(S.link.why)),
    h('div', { class: 'card way' }, line('usb'), h('h2', {}, t('usb')), h('p', {}, t('usb_how')), usb.length ? usb : h('span', { class: 'chip' }, h('i', { class: 'dot wait' }), t('no_ports'))),
    h('div', { class: 'card way' }, line('bt'), h('h2', {}, 'Bluetooth'), h('p', {}, t('ble_how')), S.found?.map(f => item('bt', f.name || f.address, `${f.strength} dBm`, !has('ble:' + f.address) && (() => joinBle(f)), has('ble:' + f.address) && chip())), S.found && !S.found.length && !S.searching && h('p', {}, t('none_found')), wait(S.searching, 'searching', find)),
    h('div', { class: 'card way' }, line('wifi'), h('h2', {}, t('wifi')), h('p', {}, t('wifi_how')), S.near?.map(f => item('wifi', f.name || f.host, f.host, !has('net:' + f.host) && (() => join({ by: 'net', host: f.host })), has('net:' + f.host) && chip())), S.near && !S.near.length && !S.asking && h('p', {}, t('net_none')), h('div', { class: 'with found' }, input, h('button', { class: 'btn', onclick: goNet }, t('connect_do'))), wait(S.asking, 'net_wait', findNet)),
    old.length > 0 && h('div', { class: 'card wide3' }, h('h3', {}, t('known')), h('div', { class: 'oldies' }, old.slice(0, 8).map(k => h('div', { class: 'n' }, h('div', { class: 'av', style: 'background:#5c6b80' }, line(k.key.startsWith('ble:') ? 'bt' : 'wifi')), h('div', {}, h('b', {}, k.name || k.key.slice(4)), h('small', {}, k.key.startsWith('ble:') ? 'Bluetooth' : k.key.slice(4))), h('button', { class: 'btn small', onclick: () => join(k.key.startsWith('ble:') ? { by: 'ble', address: k.key.slice(4), name: k.name } : { by: 'net', host: k.key.slice(4) }) }, t('connect_do')), h('button', { class: 'btn small', title: t('forget'), 'aria-label': t('forget'), onclick: async () => { await invoke('forget_known', { key: k.key }).catch(problem); await loadKnown(); draw(); } }, line('bin')))))),
    h('div', { class: 'card wideline' }, t('one_only'))];
}
const loadKnown = async () => { S.known = (await invoke('begin')).settings.known; };
const join = async (way, pin = null) => { try { await invoke('connect', { way, pin }); S.found = null; S.near = null; S.page = 'home'; draw(); } catch (e) { problem(e); } };
async function joinUsb(p) { const x = `${p.name || ''} (${p.port})`.trim(); if (p.kind === 'maybe' && !S.known.some(k => k.key === 'usb:' + p.id) && !await choose(t('maybe_t'), t('maybe_x', { x }), [['y', t('connect_do')]])) return; join({ by: 'usb', port: p.port, id: p.id }); }
async function find() { S.searching = true; S.found = null; draw(); try { S.found = await invoke('search'); } catch (e) { problem(e); } S.searching = false; if (adding()) draw(); }
async function findNet() { S.asking = true; S.near = null; draw(); try { S.near = await invoke('search_net'); } catch (e) { problem(e); } S.asking = false; if (adding()) draw(); }
async function joinBle(f) {
  let pin = null;
  if (!f.paired) { const input = h('input', { class: 'in', type: 'password', inputmode: 'numeric', maxlength: 6, autocomplete: 'off', 'aria-label': t('pin') }); pin = await sheet(close => { const ok = () => input.value.length === 6 && close(input.value); input.addEventListener('keydown', e => { if (e.key === 'Enter') { e.preventDefault(); ok(); } }); return [h('h2', {}, t('pin')), h('p', {}, t('pin_ask')), input, h('div', { class: 'end' }, h('button', { class: 'btn', onclick: () => close() }, t('cancel')), h('button', { class: 'btn', onclick: () => close('none') }, t('no_pin')), h('button', { class: 'btn main', onclick: ok }, t('connect_do')))]; }); if (!pin) return; }
  join({ by: 'ble', address: f.address, name: f.name }, pin);
}
/** Another device is in the window now. */
async function picked() {
  S.wish = {}; S.who = { channel: 0, node: 0 }; S.sigNode = 0; S.drafts.clear(); told++;
  const at = told, [l, m, a] = [await invoke('card'), await invoke('talk_all'), await invoke('asks')];
  if (at === told) S.link = l; S.talk = m; S.asks = a; S.devices = await invoke('devices'); S.was = S.link.state;
  world.view = null; world.moved = false; await loadPlaces(); if (S.page === 'add' && S.devices.length) S.page = 'home'; draw();
}

// ---- frame
const NAV = [[null, [['home', 'home', 'overview'], ['map', 'map', 'map'], ['messages', 'msg', 'messages'], ['nodes', 'nodes', 'nodes'], ['history', 'chart', 'history']]], ['my_card', [['channels', 'chan', 'channels'], ['cardset', 'gear', 'cardset'], ['copies', 'save', 'copies']]]];
function drawSide() {
    $('side').replaceChildren(...[lights(S.set), h('div', { class: 'scroll' }, NAV.flatMap(([w, l]) => [h('h2', {}, w ? t(w) : 'MeshZ'), l.map(([p, i, word]) => h('button', { class: 'nav' + (S.page === p ? ' on' : ''), 'aria-current': S.page === p && 'page', onclick: () => go(p) }, line(i), h('span', {}, t(word)), p === 'messages' && fresh() > 0 && h('em', {}, fresh())))]).flat(2)),
    S.devices.length > 0 && h('div', { class: 'devs scroll' }, h('h2', {}, t('devices')), S.devices.map(d => h('button', { class: 'n dev1' + (d.now && !adding() ? ' sel' : ''), title: d.why ? why(d.why) : d.model || '', 'aria-current': d.now && 'true', onclick: () => { if (S.page === 'add') S.page = 'home'; if (d.now) draw(); else invoke('pick', { key: d.key }).catch(problem); } }, h('i', { class: 'dot' + (d.state === 'live' ? '' : d.state === 'off' ? ' off' : ' wait') }), h('div', {}, h('b', {}, word(d)), h('small', {}, [{ usb: 'USB', ble: 'Bluetooth', net: 'Wi-Fi', demo: 'Demo' }[d.by], d.battery == null ? '' : d.battery > 100 ? t('on_power') : d.battery + '%'].filter(Boolean).join(' · '))), d.unread > 0 && !d.now && h('span', { class: 'badge' }, d.unread)))),
    h('button', { class: 'nav' + (S.page === 'add' ? ' on' : ''), onclick: () => go('add') }, line('add'), h('span', {}, t('add_dev'))),
    h('button', { class: 'nav', onclick: program }, line('gear'), h('span', {}, t('settings')))].filter(Boolean));
}
const heading = c => S.page === 'home' ? t('overview') : S.page === 'messages' ? mainName(c) : t(S.page);
function sub(c) {
  if (S.link.state !== 'live') return t(S.link.state === 'writing' ? 'writing' : 'reading');
  const day = Date.now() / 1000 - 86400;
  return { nodes: () => t('n_sum', { n: c.nodes.length, m: c.nodes.filter(n => n.heard > day).length }), cardset: () => t('s_sub'), copies: () => t('b_sub'), history: () => t('h_sub'), map: () => S.places.range ? t(S.places.range.why || 'range_runs') : t('live', { x: ago(c.heard) }) }[S.page]?.() ?? t('live', { x: ago(c.heard) });
}

function drawBar() {
  const c = C(), n = Object.keys(S.wish).length;
  const add = adding(), title = add || !c ? [t(add ? 'connect' : 'overview'), add ? t('choose_way') : ''] : [heading(c), sub(c)];
  const right = add || !c ? [] : S.page === 'cardset' ? [h('button', { class: 'btn2', disabled: LOCKED(), onclick: keepNow }, line('save'), t('keep_now')), h('button', { class: 'go', disabled: !n || LOCKED(), onclick: review }, n ? t('review_n', { n }) : t('review'))] : S.page === 'copies' ? [h('button', { class: 'go', disabled: LOCKED(), onclick: keepNow }, line('save'), t('keep_now'))] : S.page === 'messages' ? [S.who.node && c.nodes.find(x => x.num === S.who.node)?.lat != null && h('button', { class: 'btn2', onclick: () => { const x = c.nodes.find(x => x.num === S.who.node); go('map'); world.view = { z: 13, at: [x.lat, x.lon] }; world.moved = true; world.draw(); } }, line('map'), t('to_map'))] : S.page === 'nodes' ? [h('button', { class: 'go', disabled: S.link.state !== 'live' || (lastPing() && !lastPing().done), onclick: ping }, line('ping'), t('who_near'))]
    : S.page === 'map' ? [h('button', { class: 'btn2', 'aria-pressed': String(S.set.keep_track), title: t(S.set.keep_track ? 'track_on' : 'track'), onclick: toggleTrack }, line('track'), h('span', { class: 'word' }, t(S.set.keep_track ? 'track_on' : 'track'))), h('button', { class: 'btn2', 'aria-pressed': String(!!S.places.range), title: t(S.places.range ? 'range_on' : 'range'), onclick: toggleRange }, line('walk'), h('span', { class: 'word' }, t(S.places.range ? 'range_on' : 'range'))), h('button', { class: 'go', disabled: S.link.state !== 'live' || !!S.places.range, onclick: ping }, line('ping'), t('who_near'))]
    : S.page === 'history' ? [seg(S.hours, [[24, t('h_1')], [168, t('h_7')], [720, t('h_30')]], v => { S.hours = v; draw(); }), h('button', { class: 'btn2', onclick: () => { S.table = !S.table; draw(); } }, line(S.table ? 'chart' : 'nodes'), h('span', { class: 'word' }, t(S.table ? 'h_charts' : 'h_table')))]
    : S.page === 'channels' ? [h('button', { class: 'btn2', disabled: LOCKED(), onclick: joinLink }, line('add'), h('span', { class: 'word' }, t('c_join'))), h('button', { class: 'go', disabled: LOCKED(), onclick: newChannel }, line('lock'), t('c_new'))]
    : [h('button', { class: 'go', onclick: () => open(S.who.channel, S.who.node) }, line('msg'), t('new_msg'))];
  $('bar').replaceChildren(...[h('div', { class: 'title' }, h('h1', {}, title[0]), h('p', {}, title[1])), ...right, wins(S.set)].filter(Boolean));
}
async function keepNow() { try { await invoke('backup_now'); note('ok', t('b_done')); if (S.page === 'copies') draw(); } catch (e) { problem(e); } }
function draw() {
  drawSide(); drawBar();
  const c = C(), [kind, ...kids] = c && !adding() ? PAGE[S.page](c) : connectPage();
  const old = document.querySelector('.rows,.talks,.card.scroll')?.scrollTop || 0;
  $('page').className = 'page ' + kind;
  $('page').replaceChildren(...[...(c && !adding() && !['copies', 'home'].includes(S.page) ? warnings(c) : []), ...kids].flat().filter(Boolean));
  if (c && S.page === 'home' && (!c.legal || c.newer)) note('info', c.legal ? t('newer') : t('region_bad'));
  if (c) feedMap();
  const chat = document.querySelector('.chat'); if (chat) chat.scrollTop = chat.scrollHeight;
  const list = document.querySelector('.rows,.talks,.card.scroll'); if (list && S.last === S.page) list.scrollTop = old;
  S.last = S.page; markSeen();
}
function go(p) { S.page = p; draw(); }
/** News from the card: only what shows them is drawn again, never a field that is being filled in. */
function refresh(was) {
  const c = C();
  if (S.page === 'add') { S.was = S.link.state; drawSide(); return; }
  if (!c || !was || S.link.state !== S.was) { S.was = S.link.state; draw(); if (c) loadPlaces().catch(problem); return; }
  drawSide(); drawBar(); feedMap();
  if (S.page === 'home') { document.querySelector('.home>.dev')?.replaceWith(about(c)); document.querySelector('.stats')?.replaceWith(stats(c)); }
  else if (S.page === 'nodes') draw();
  else if (S.page === 'channels' && !document.activeElement?.closest?.('.chanl')) draw();
}
async function program() {
  await sheet(close => {
    const again = () => { look(S.set, boot.windows_language); invoke('set_look', { theme: S.set.theme, glass: S.set.glass }).catch(problem); save(); world.askB.replaceChildren(line('map'), t('map_ask')); draw(); };
    const f = (word, k, answers, after = again) => h('div', { class: 'f' }, h('span', { class: 'lab' }, t(word)), seg(S.set[k], answers, v => { S.set[k] = v; after(); if (k === 'language') { close(); program(); } }));
    return [h('h2', {}, t('settings')), h('div', { class: 'form' }, f('g_lang', 'language', [['', t('g_win')], ['el', 'Ελληνικά'], ['en', 'English']]), f('g_theme', 'theme', [['', t('g_win')], ['light', t('g_light')], ['dark', t('g_dark')]]), f('g_glass', 'glass', [['tinted', t('g_tinted')], ['clear', t('g_clear')], ['solid', t('g_solid')]]), f('g_buttons', 'window_buttons', [['win', t('g_win')], ['mac', t('g_mac')]]),
      f('g_notify', 'notify', [[true, t('yes')], [false, t('no')]], save), h('p', {}, t('g_notify_x')), f('g_agents', 'agents', [[true, t('yes')], [false, t('no')]], save), h('p', {}, t('g_agents_x')), f('g_auto', 'auto', [[true, t('yes')], [false, t('no')]], save), f('g_map', 'map_online', [[true, t('yes')], [false, t('no')]], async () => { await save(); world.draw(); }), h('p', {}, t('map_ask_x')), h('div', {}, h('button', { class: 'btn', onclick: () => invoke('map_forget').then(() => { forget(); note('ok', t('map_deled')); }).catch(problem) }, t('map_del')), ' ', h('button', { class: 'btn', onclick: async () => { if (await choose(t('places_del_t'), '', [['y', t('del')]], true)) invoke('places_forget').then(loadPlaces).catch(problem); } }, t('places_del'))), h('label', { class: 'check' }, h('input', { type: 'checkbox', checked: S.set.updates, onchange: e => { S.set.updates = e.target.checked; save(); } }), t('u_ask')), h('p', {}, t('about', { x: boot.version }))), h('div', { class: 'end' }, h('button', { class: 'btn', onclick: () => { close(); newer(keep_new, true); } }, t('u_look')), h('button', { class: 'btn main', autofocus: true, onclick: () => close() }, t('close')))];
  }, true);
}

/** What the card tells is drawn when no button is held down: a part that is drawn anew under it would swallow the press. */
let held = false; const later = new Map();
const calm = (k, f) => { if (!held) f(); else if (!later.has(k)) later.set(k, f); };
const freed = () => setTimeout(() => { held = false; const l = [...later.values()]; later.clear(); for (const f of l) f(); });
addEventListener('pointerdown', () => { held = true; }, true); for (const e of ['pointerup', 'pointercancel', 'blur']) addEventListener(e, freed, true);
let told = 0; // counts what the card told, so that an older answer never covers it
await listen('card', ({ payload }) => { told++; const was = S.link.card?.complete; S.link = payload; if (!payload.card) { S.wish = {}; S.who = { channel: 0, node: 0 }; } calm('card', () => refresh(was)); });
await listen('devices', ({ payload }) => { const n = S.devices.length; S.devices = payload; calm('devices', () => { if (n !== S.devices.length && adding()) draw(); else drawSide(); }); });
await listen('ports', async ({ payload }) => { S.ports = payload; calm('ports', async () => { if (adding() && !document.querySelector('dialog') && document.activeElement?.tagName !== 'INPUT') { await loadKnown(); draw(); } }); });
await listen('picked', () => picked().catch(problem));
await listen('talk', ({ payload }) => { S.talk = payload; calm('talk', () => { drawSide(); if (C()) drawTalk(); }); });
await listen('asks', ({ payload }) => { S.asks = payload; calm('asks', () => { if (C()) { drawBar(); drawAsks(); } }); });
await listen('places', () => loadPlaces().catch(problem)); await listen('range', () => loadPlaces().catch(problem));
await listen('fresh', () => { if (!document.hasFocus()) me.requestUserAttention(2).catch(() => {}); });
await listen('written', ({ payload: p }) => { if (p.ok) note('ok', t('written'), t('written_x')); else note('bad', t('not_written'), why(p.why)); draw(); });
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => look(S.set, boot.windows_language));
addEventListener('focus', markSeen);
addEventListener('contextmenu', e => { if (!e.target.closest('input')) e.preventDefault(); });
setInterval(() => { if (C()) { calm('bar', drawBar); if (S.set.keep_track || S.places.range) loadPlaces().catch(console.error); if (S.page === 'history' && !document.querySelector('.tip:not([hidden])') && document.activeElement?.tagName !== 'SELECT') { const b = document.querySelector('.hists,#page>.page'); if (b) drawHistory(b).catch(console.error); } } }, 20000);
setInterval(() => { const a = lastPing(); if (a && !a.done && S.page === 'nodes') calm('asks', drawAsks); }, 1000);
await invoke('set_look', { theme: S.set.theme, glass: S.set.glass }).catch(console.error);
// Nothing that came while the window was made ready is missed.
for (let n = -1; n !== told;) { n = told; const l = await invoke('card'), m = await invoke('talk_all'); if (n === told) { S.link = l; S.talk = m; } }
S.devices = await invoke('devices'); S.ports = await invoke('ports');
S.was = S.link.state; S.asks = await invoke('asks'); await loadPlaces();
draw();
await me.show();
setTimeout(() => newer(keep_new), 6000);
