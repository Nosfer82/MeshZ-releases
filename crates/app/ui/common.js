// The window's own parts.
import { h } from './dom.js';
import { t, why, setLanguage } from './words.js';
import { line, win as winIcon } from './icons.js';
export const { invoke } = window.__TAURI__.core;
export const { listen } = window.__TAURI__.event;
export const me = window.__TAURI__.window.getCurrentWindow();
export const $ = id => document.getElementById(id);

/** A note at the corner. Good news goes away by itself. */
export function note(level, title, text) {
  const e = h('div', { class: 'job note', role: level === 'bad' ? 'alert' : 'status' }, h('span', { class: 'st ' + level }, line({ ok: 'ok', bad: 'warn' }[level] || 'info')), h('b', {}, title), text && h('span', {}, text), h('div', { class: 'end' }, h('button', { class: 'btn small', onclick: () => e.remove() }, t('close'))));
  $('jobs').append(e);
  while ($('jobs').children.length > 3) $('jobs').firstChild.remove();
  if (level === 'ok') setTimeout(() => e.remove(), 6000);
}
export const problem = e => { console.error(e); note('bad', t('sorry'), why(e)); };
export function look(s, windows) {
  const l = s.language || windows;
  setLanguage(l);
  document.documentElement.lang = l;
  const dark = s.theme === 'dark' || (!s.theme && matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.className = [dark && 'dark', s.glass].filter(Boolean).join(' ');
}
const press = k => k === 'close' ? me.close() : k === 'min' ? me.minimize() : me.toggleMaximize();
export const lights = s => s.window_buttons === 'mac' && h('div', { class: 'lights' }, ['close', 'min', 'max'].map((k, i) => h('button', { class: 'l' + (i + 1), 'aria-label': t(k), onclick: () => press(k) }, winIcon(k === 'max' ? 'zoom' : k))));
export const wins = s => s.window_buttons !== 'mac' && h('div', { class: 'wins' }, ['min', 'max', 'close'].map(k => h('button', { 'aria-label': t(k), onclick: () => press(k) }, winIcon(k))));
export const seg = (value, answers, change) => { const e = h('div', { class: 'seg' }, answers.map(([v, w]) => h('button', { type: 'button', 'aria-pressed': String(v === value), onclick: () => { for (const b of e.children) b.setAttribute('aria-pressed', 'false'); e.children[answers.findIndex(a => a[0] === v)].setAttribute('aria-pressed', 'true'); change(v); } }, w))); return e; };

/** The window is held by everything at its top and by the empty places of the left panel. */
addEventListener('mousedown', e => {
  const x = e.target;
  if (e.button !== 0 || !(x instanceof Element) || x.closest('button,input,textarea,select,a,label,dialog,#jobs,.world')) return;
  if (!(e.clientY < ($('bar')?.getBoundingClientRect().bottom ?? 0) || x.closest('#side'))) return;
  e.preventDefault(); document.activeElement?.blur?.();
  (e.detail === 2 ? me.toggleMaximize() : e.detail < 2 ? me.startDragging() : Promise.resolve()).catch(console.error);
});
