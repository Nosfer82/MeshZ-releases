// node ui-tests/words.mjs — every sentence exists, in both languages, with the same places for numbers and names.
import fs from 'node:fs';
const at = new URL('../', import.meta.url), read = f => fs.readFileSync(new URL(f, at), 'utf8');
const { all } = await import('data:text/javascript,' + encodeURIComponent(read('ui/words.js')));
const bad = [], places = s => [...new Set(s.match(/\{\w\}/g) || [])].sort().join();
for (const [k, v] of Object.entries(all)) if (v.length !== 2 || v.some(x => typeof x !== 'string' || !x) || places(v[0]) !== places(v[1])) bad.push(`languages differ: ${k}`);
let ui = ''; for (const f of fs.readdirSync(new URL('ui/', at)).filter(f => f.endsWith('.js') && f !== 'words.js')) { const s = read('ui/' + f); ui += s; for (const m of s.matchAll(/\bt\('(\w+)'/g)) if (!all[m[1]] && !/_$/.test(m[1])) bad.push(`${f}: no words for ${m[1]}`); }
const codes = new Set();
for (const f of fs.readdirSync(new URL('src/', at)).filter(f => f.endsWith('.rs') && !['update.rs', 'newer.rs'].includes(f) && !['demo.rs', 'mcp.rs', 'pipe.rs', 'agent.rs'].includes(f))) { const s = read('src/' + f).split('#[cfg(test)]\nmod tests')[0]; for (const m of s.matchAll(/(?:Err\(|ok_or\(|map_err\(\|_[^|]*\| |"why": |\} else \{ )"([a-z][a-z_]+)"/g)) codes.add(m[1]); }
for (const c of codes) if (!['again', 'off', 'opening', 'waiting', 'en', 'sent', 'broken', 'net', 'usb', 'ble', 'demo', 'card', 'talk'].includes(c) && !all['e_' + c]) bad.push(`no sentence for the problem ${c}`);
for (const s of read('src/book.rs').matchAll(/"((?:no_\w+)|got|heard|sent)"/g)) if (s[1] !== 'no_write' && !all['m_' + s[1]]) bad.push(`no words for the message state ${s[1]}`);
for (const f of ['card.rs', 'link.rs']) for (const m of read('src/' + f).split('#[cfg(test)]\nmod tests')[0].matchAll(/"(a_no_\w+|a_refused|no_new_place)"/g)) if (!all[m[1]]) bad.push(`no words for ${m[1]}`);
console.log(bad.length ? bad.join('\n') : `ok: ${Object.keys(all).length} sentences, ${codes.size} problems`); process.exit(bad.length ? 1 : 0);
