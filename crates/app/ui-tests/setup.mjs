// node ui-tests/setup.mjs [folder for pictures] — installs, updates and removes release/MeshZ-Setup.exe for real, in a temporary folder and a registry part of its own.
import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import net from 'node:net'; import assert from 'node:assert/strict'; import { spawn, execFileSync } from 'node:child_process';
const setup = path.resolve(import.meta.dirname, '../../../../release/MeshZ-Setup.exe'), pics = process.argv[2], sleep = ms => new Promise(r => setTimeout(r, ms)), temp = () => fs.mkdtempSync(path.join(os.tmpdir(), 'meshz-test-'));
const data = temp(), dir = path.join(temp(), 'Φάκελος & άλλα', 'MeshZ'), exe = path.join(dir, 'MeshZ.exe'), UN = 'HKCU\\Software\\MeshZTest\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\MeshZ', kids = [];
const reg = v => { try { return execFileSync('reg', ['query', UN, '/v', v], { stdio: ['ignore', 'pipe', 'ignore'] }).toString(); } catch { return ''; } };
const clean = () => { try { execFileSync('reg', ['delete', 'HKCU\\Software\\MeshZTest', '/f'], { stdio: 'ignore' }); } catch { } };
const port = () => new Promise(r => { const s = net.createServer().listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => r(p)); }); });
async function open(file, args, sel) {
  const p = await port(), child = spawn(file, args, { stdio: 'ignore', env: { ...process.env, PATH: 'C:\\Windows\\System32;C:\\Windows', MESHZ_DATA: data, MESHZ_DEMO: '1', WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${p} --remote-allow-origins=*` } }); kids.push(child);
  let t; for (let i = 0; i < 200 && !t; i++) { await sleep(100); t = await fetch(`http://127.0.0.1:${p}/json`).then(r => r.json()).then(l => l.find(x => x.type === 'page')).catch(() => null); }
  assert.ok(t, 'a window'); const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r); let n = 0; const wait = new Map(); ws.onmessage = e => { const m = JSON.parse(e.data); wait.get(m.id)?.(m.result ?? m); }; ws.onclose = () => wait.forEach(f => f({}));
  const cdp = (method, params = {}) => new Promise(r => { wait.set(++n, r); ws.send(JSON.stringify({ id: n, method, params })); }), js = async s => { const r = await cdp('Runtime.evaluate', { expression: s, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description); return r.result?.value; };
  const until = async (s, what) => { for (let i = 0; i < 300; i++) { if (await js(s).catch(() => 0)) return; await sleep(100); } throw Error('waited for ' + what + ': ' + await js('document.body.innerText')); };
  await until(sel ?? `document.documentElement.dataset.ready`, 'ready');
  return { child, js, until, pic: async f => { if (pics) { await sleep(400); fs.mkdirSync(pics, { recursive: true }); fs.writeFileSync(path.join(pics, f + '.png'), Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64')); } }, press: s => js(`document.querySelector(${JSON.stringify(s)}).click()`), async shut() { js(`window.__TAURI__.window.getCurrentWindow().close()`).catch(() => { }); for (let i = 0; i < 150 && child.exitCode == null; i++) await sleep(100); assert.equal(child.exitCode, 0, 'ended'); } };
}
const all = d => fs.readdirSync(d, { recursive: true }).map(String).filter(f => fs.statSync(path.join(d, f)).isFile()).sort(), step = s => console.log('ok  ', s), limit = setTimeout(() => { console.log('FAIL too slow'); kids.forEach(k => k.kill()); process.exit(1); }, 85000);
clean();
try {
  let w = await open(setup, []); await w.pic('setup-1'); assert.ok(await w.js(`[...document.querySelectorAll('.check input')].every(x=>x.checked)`), 'both shortcuts by default');
  await w.js(`document.getElementById('folder').value=${JSON.stringify(os.tmpdir())}`); await w.press('.end .main'); await w.until(`document.querySelector('.end .main')&&!document.getElementById('folder')`, 'an answer'); assert.ok(!fs.existsSync(path.join(os.tmpdir(), 'MeshZ.exe')), 'never into a used folder'); await w.press('.end .main');
  await w.js(`document.getElementById('folder').value=${JSON.stringify(dir)}`); await w.press('.end .main'); await w.until(`document.querySelector('.note')`, 'installed'); await w.pic('setup-2'); await w.shut();
  assert.equal(all(dir).length, 4); assert.ok(!fs.existsSync(path.join(dir, 'portable'))); assert.ok(reg('UninstallString').includes('MeshZ\\MeshZ.exe" --uninstall')); for (const l of ['start.lnk', 'desktop.lnk']) assert.ok(fs.existsSync(path.join(data, l)), l); step('install');
  const run = await open(exe, [], `document.querySelector('.nav')`); step('the installed program runs');
  w = await open(setup, []); assert.equal(await w.js(`document.getElementById('folder').value`), dir); await w.press('.end .main'); await w.until(`document.querySelector('.end .main')&&!document.getElementById('folder')&&!document.querySelector('.busy')`, 'an answer'); assert.ok(!await w.js(`!!document.querySelector('.note')`), 'not while it runs'); await run.shut();
  await w.press('.end .main'); await w.press('.end .main'); await w.until(`document.querySelector('.note')`, 'updated'); await w.shut(); step('update, only after it was closed');
  fs.writeFileSync(path.join(data, 'settings.json'), '{}');
  w = await open(exe, ['--uninstall']); await w.pic('setup-3'); await w.press('.end .danger'); await w.until(`document.querySelectorAll('.end button').length===1`, 'removed'); await w.shut(); for (let i = 0; i < 150 && fs.existsSync(dir); i++) await sleep(100);
  assert.ok(!fs.existsSync(dir), 'the folder is gone'); assert.equal(reg('DisplayName'), ''); assert.ok(!fs.existsSync(path.join(data, 'desktop.lnk')) && fs.existsSync(path.join(data, 'settings.json'))); step('remove, settings kept');
} catch (e) { console.log('FAIL', e.message); process.exitCode = 1; kids.forEach(k => k.kill()); }
clearTimeout(limit); clean(); process.exit();
