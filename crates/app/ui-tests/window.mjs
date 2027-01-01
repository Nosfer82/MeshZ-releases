// Drives the real window with the pretend card. node ui-tests/window.mjs <exe> [folder for pictures]
import { spawn } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import net from 'node:net'; import assert from 'node:assert/strict';
const exe = path.resolve(process.argv[2]), pics = process.argv[3], sleep = ms => new Promise(r => setTimeout(r, ms)), temp = () => fs.mkdtempSync(path.join(os.tmpdir(), 'meshz-test-')), kids = [];
const port = () => new Promise(r => { const s = net.createServer().listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => r(p)); }); });
const start = (data, p, args = []) => { const c = spawn(exe, args, { stdio: args.length ? ['pipe', 'pipe', 'ignore'] : 'ignore', env: { ...process.env, MESHZ_DEMO: '1', MESHZ_DATA: data, WEBVIEW2_USER_DATA_FOLDER: path.join(data, 'web'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${p} --remote-allow-origins=*` } }); kids.push(c); return c; };
async function open(settings = {}, data = temp()) {
  const p = await port(); fs.writeFileSync(path.join(data, 'settings.json'), JSON.stringify({ language: 'en', theme: 'light', updates: false, ...settings })); const child = start(data, p);
  let t; for (let i = 0; i < 200 && !t; i++) { await sleep(100); t = await fetch(`http://127.0.0.1:${p}/json`).then(r => r.json()).then(l => l.find(x => x.type === 'page')).catch(() => null); } assert.ok(t, 'a window');
  const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r); let n = 0; const wait = new Map(); ws.onmessage = e => { const m = JSON.parse(e.data); wait.get(m.id)?.(m.result ?? m); };
  const cdp = (method, params = {}) => new Promise(r => { wait.set(++n, r); ws.send(JSON.stringify({ id: n, method, params })); }), js = async s => { const r = await cdp('Runtime.evaluate', { expression: s, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description); return r.result?.value; };
  const until = async (s, what) => { for (let i = 0; i < 200; i++) { if (await js(s).catch(() => 0)) return; await sleep(100); } throw Error('waited for ' + what + ': ' + await js('document.body.innerText')); };
  await cdp('Emulation.setFocusEmulationEnabled', { enabled: true }); await until(`document.querySelector('.home .stats')&&document.querySelectorAll('.side .nav').length>7`, 'the card');
  const at = s => js(`(()=>{const b=(${s}).getBoundingClientRect();return [b.x+b.width/2,b.y+b.height/2]})()`), mouse = (type, [x, y]) => cdp('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 });
  return { child, data, cdp, js, until, at, mouse, click: async s => { const a = await at(s); await mouse('mousePressed', a); await mouse('mouseReleased', a); }, size: (width, height, deviceScaleFactor = 1) => cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor, mobile: false }), pic: async f => { if (pics) { fs.mkdirSync(pics, { recursive: true }); fs.writeFileSync(path.join(pics, f + '.png'), Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64')); } } };
}
// Controls that a click does not reach: something lies over them, or they are outside the window.
const COVERED = `(()=>{const out=[],top=document.querySelector('dialog')??null;for(const e of document.querySelectorAll('button,input,select,textarea,[role=button],[tabindex]')){if(e.disabled||e.matches('.mark.own')||e.closest('dialog')!==top||e.id==='find'&&!e.closest('.open'))continue;const b=e.getBoundingClientRect();if(b.width<2||b.height<2||getComputedStyle(e).visibility==='hidden')continue;for(const [x,y] of [[.5,.5],[.08,.5],[.92,.5],[.5,.15],[.5,.85]]){const X=b.x+b.width*x,Y=b.y+b.height*y;let c=e,cut=X<0||Y<0||X>=innerWidth||Y>=innerHeight;while(!cut&&(c=c.parentElement))if(getComputedStyle(c).overflow!=='visible'){const r=c.getBoundingClientRect();cut=X<r.left||X>=r.right||Y<r.top||Y>=r.bottom}if(cut)continue;const t=document.elementFromPoint(X,Y);if(!t||!e.contains(t)&&e.closest('label')!==t.closest('label')||!t.closest('label')&&!e.contains(t)){out.push((e.textContent.trim()||e.placeholder||e.title||e.type).slice(0,40)+' under '+(t?t.tagName+'.'+t.className+'#'+t.id:'nothing'));break}}}return out})()`;
const OUTSIDE = `[...document.querySelectorAll('#bar button,#side button')].filter(e=>e.offsetWidth>1&&!e.closest('.scroll')&&(e.getBoundingClientRect().right>innerWidth+1||e.getBoundingClientRect().left<0||e.getBoundingClientRect().bottom>innerHeight+1)).map(e=>e.ariaLabel||e.textContent)`;
const nav = i => `document.querySelectorAll('.side .scroll .nav')[${i}]`;
const tests = {
  async 'every button can be clicked in every width'() {
    const bad = [];
    await Promise.all(['el', 'en'].map(async language => {
      const w = await open({ language });
      for (let page = 0; page < 8; page++) {
        await w.click(nav(page)); await sleep(250); await w.js(`document.getElementById('jobs')?.style.setProperty('display','none')`);
        for (const [width, height, scale] of [[900, 580, 1], [900, 580, 1.25], [900, 580, 1.5], [940, 600, 1], [1000, 640, 1], [1080, 700, 1.25], [1160, 720, 1], [1280, 760, 1.5]]) {
          await w.size(width, height, scale); await sleep(160); const x = [...await w.js(COVERED), ...await w.js(OUTSIDE)]; if (x.length) bad.push([language, page, width, scale, x.slice(0, 4).join('; ')].join(' '));
          if (width === 900 && scale === 1) await w.pic(`small-${language}-${page}`);
        }
      }
      await w.size(900, 580); await w.click(`[...document.querySelectorAll('.wins button')].at(-1)`); for (let i = 0; i < 50 && w.child.exitCode == null; i++) await sleep(100); if (w.child.exitCode == null) bad.push('Close does not close');
    })); assert.deepEqual(bad, []);
  },
  async 'news from the card do not swallow a press'() {
    const w = await open(); const a = await w.at(nav(3)); await w.mouse('mousePressed', a);
    await w.js(`(async()=>{const {emit}=window.__TAURI__.event,i=window.__TAURI__.core.invoke;await emit('card',await i('card'));await emit('devices',await i('devices'));await emit('talk',await i('talk_all'))})()`); await sleep(300); await w.mouse('mouseReleased', a);
    await w.until(`${nav(3)}.classList.contains('on')&&document.querySelector('.listy')`, 'the page that was pressed');
    await w.js(`window.mark=${nav(3)};window.__TAURI__.core.invoke('devices').then(d=>window.__TAURI__.event.emit('devices',d))`); await w.until(`!document.contains(window.mark)`, 'news are drawn again afterwards'); w.child.kill();
  },
  async 'the words on the map cover no mark'() {
    const w = await open({ language: 'el' }); const bad = [];
    for (const page of [0, 1]) { await w.click(nav(page)); for (const [x, y] of [[900, 580], [1000, 640], [1280, 760]]) { await w.size(x, y); await sleep(400); await w.pic(`map-${page}-${x}`); const c = await w.js(`(()=>{const c=[...document.querySelectorAll('.caps>*')].filter(e=>e.offsetWidth).map(e=>e.getBoundingClientRect());return [...document.querySelectorAll('.mark')].filter(m=>{const b=m.getBoundingClientRect();return c.some(r=>b.right>r.left&&b.left<r.right&&b.bottom>r.top&&b.top<r.bottom)}).map(m=>m.title)})()`); if (c.length) bad.push([page, x, ...c].join(' ')); } }
    assert.deepEqual(bad, []); w.child.kill();
  },
  async 'messages of a channel that is gone are shown, and nothing is sent there'() {
    const w = await open(); await w.click(nav(2)); await w.js(`window.__TAURI__.event.emit('talk',[{id:1,from:5,to:4294967295,channel:255,of:'x',text:'from before',time:1700000000,mine:false,seen:true,state:''}])`);
    await w.until(`document.querySelector('.talks')?.innerText.includes('Old channels')`, 'the old channels'); await w.click(`[...document.querySelectorAll('.talks .n')].find(b=>b.innerText.includes('Old channels'))`); await w.until(`document.querySelector('.chat').innerText.includes('from before')`, 'the message'); await w.pic('old-channels');
    assert.deepEqual(await w.js(`[document.querySelector('.say .in').disabled,document.querySelector('.say .btn').disabled]`), [true, true]); w.child.kill();
  },
  async 'a second start brings the first one forward, for the same data only'() {
    const w = await open(); await w.js(`window.__TAURI__.window.getCurrentWindow().minimize()`); await w.until(`window.__TAURI__.window.getCurrentWindow().isMinimized()`, 'minimised');
    const ended = c => new Promise(r => { c.on('exit', r); setTimeout(() => r('runs'), 9000); });
    assert.equal(await ended(start(w.data, await port())), 0); await w.until(`window.__TAURI__.window.getCurrentWindow().isMinimized().then(m=>!m)`, 'the first window is back'); assert.equal(w.child.exitCode, null);
    const before = fs.readFileSync(path.join(w.data, 'settings.json'), 'utf8'), agent = start(w.data, await port(), ['--mcp']); let said = ''; agent.stdout.on('data', d => said += d);
    for (const m of [{ id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '1' } } }, { method: 'notifications/initialized' }, { id: 2, method: 'tools/list' }]) agent.stdin.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
    for (let i = 0; i < 50 && !said.includes('"id":2'); i++) await sleep(100); assert.ok(said.includes('tools'), 'agents work beside the window'); agent.stdin.end(); assert.equal(fs.readFileSync(path.join(w.data, 'settings.json'), 'utf8'), before);
    const other = await open(); assert.equal(other.child.exitCode, null); other.child.kill(); w.child.kill();
  },
};
const only = process.env.ONLY; let failed = 0; setTimeout(() => { console.log('FAIL  too slow'); kids.forEach(k => k.kill()); process.exit(1); }, 100000);
await Promise.all(Object.entries(tests).filter(([n]) => !only || n.includes(only)).map(async ([n, f]) => { try { await f(); console.log('ok   ', n); } catch (e) { failed++; console.log('FAIL ', n, '\n', e.message); } }));
kids.forEach(k => k.kill()); process.exit(failed ? 1 : 0);
