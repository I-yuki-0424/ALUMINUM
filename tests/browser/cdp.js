'use strict';
// A small driver of headless Chromium over the DevTools protocol (no npm package, no network): used by tests/browser/*.js inside the Playwright image, which brings the
// browsers but not the `playwright` package. Needs a WebSocket (Node 22+ has one; on Node 20 the `ws` package of node_modules).
const { spawn } = require('child_process');
const fs = require('fs'), os = require('os'), path = require('path');
const WS = globalThis.WebSocket || require('ws');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** The browser binary: CHROME, else the headless shell or Chromium of the Playwright image; null when there is none. */
function findChrome() {
    if (process.env.CHROME) return process.env.CHROME;
    const root = process.env.PLAYWRIGHT_BROWSERS_PATH || '/ms-playwright';
    let dirs; try { dirs = fs.readdirSync(root); } catch (_) { return null; }
    for (const [d, names] of [['chromium_headless_shell-', ['chrome-headless-shell', 'headless_shell']], ['chromium-', ['chrome']]]) for (const x of dirs.filter((n) => n.startsWith(d))) {
        for (const sub of fs.readdirSync(path.join(root, x))) for (const n of names) { const f = path.join(root, x, sub, n); if (fs.existsSync(f)) return f; }
    }
    return null;
}

/** Starts a browser: { page(), close() }. A page: { goto, eval, until, click, shot, errors, size }. */
async function launch(chrome = findChrome()) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'cdp-'));
    const child = spawn(chrome, ['--headless', '--no-sandbox', '--disable-gpu', '--disable-dev-shm-usage', '--hide-scrollbars', '--remote-debugging-port=0', `--user-data-dir=${dir}`, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
    const url = await new Promise((ok, no) => { let t = ''; child.stderr.on('data', (d) => { t += d; const m = /listening on (ws:\S+)/.exec(t); if (m) ok(m[1]); }); child.on('exit', () => no(new Error(`browser ended: ${t.slice(-400)}`))); child.on('error', no); });
    const ws = new WS(url); await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = () => no(new Error('no DevTools connection')); });
    let seq = 0; const wait = new Map(), on = new Map();
    ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id) { const w = wait.get(m.id); wait.delete(m.id); if (m.error) w.no(new Error(m.error.message)); else w.ok(m.result); } else { const f = on.get(m.sessionId); if (f) f(m.method, m.params); } };
    const call = (method, params = {}, sessionId) => new Promise((ok, no) => { const id = ++seq; wait.set(id, { ok, no }); ws.send(JSON.stringify({ id, method, params, sessionId })); });
    async function page({ width = 1440, height = 960 } = {}) {
        const { browserContextId } = await call('Target.createBrowserContext');                    // its own storage: nothing is kept between pages
        const { targetId } = await call('Target.createTarget', { url: 'about:blank', browserContextId }), { sessionId } = await call('Target.attachToTarget', { targetId, flatten: true });
        const c = (m, p) => call(m, p, sessionId), errors = [];
        on.set(sessionId, (m, p) => { if (m === 'Runtime.exceptionThrown') errors.push((p.exceptionDetails.exception || {}).description || p.exceptionDetails.text); });
        await c('Page.enable'); await c('Runtime.enable'); await c('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
        const P = {
            errors,
            async eval(f, ...a) { const r = await c('Runtime.evaluate', { expression: typeof f === 'string' ? f : `(${f})(${a.map((x) => JSON.stringify(x)).join(',')})`, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error((r.exceptionDetails.exception || {}).description || r.exceptionDetails.text); return r.result.value; },
            async goto(u) { await c('Page.navigate', { url: 'about:blank' }); await c('Page.navigate', { url: u }); await P.until(() => document.readyState === 'complete'); },
            /** Waits until `f` gives something true in the page and returns it; null after `ms`. */
            async until(f, ms = 10000, ...a) { const t = Date.now(); for (;;) { let v = null; try { v = await P.eval(f, ...a); } catch (_) { /* the page is loading */ } if (v) return v; if (Date.now() - t > ms) return null; await sleep(100); } },
            async click(x, y) { for (const type of ['mousePressed', 'mouseReleased']) await c('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 }); },
            async shot(file) { const r = await c('Page.captureScreenshot', { format: 'png' }); fs.writeFileSync(file, Buffer.from(r.data, 'base64')); },
        };
        return P;
    }
    return { page, async close() { try { ws.close(); } catch (_) { /* closed */ } const gone = new Promise((r) => child.on('exit', r)); child.kill('SIGKILL'); await gone; fs.rmSync(dir, { recursive: true, force: true }); } };
}
module.exports = { launch, findChrome, sleep };
