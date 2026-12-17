'use strict';
// The console's Update page (src/work/hub/update.js, public/work/page_update.js, docs/implemented/OPS-GATE-DEPLOY-v1.md section 6). Over HTTP against a real hub: a closed list of requests, one small file for the
// host, X-Work, Origin, Host and Access as everywhere; links, big, second and too quick requests refused. Then what the page shows in every state. The host's side (which checks every request again, and never
// installs an ungated commit) has its own offline tests, run here where bash, jq and git exist: update-request.sh --selftest, deploy.sh --selftest, gate.sh --selftest.
const assert = require('assert');
const fs = require('fs'), os = require('os'), path = require('path'), http = require('http');
const { spawnSync } = require('child_process');
const { createHub } = require('../src/work/hub/server');
const { updateView, updateReload } = require('../public/work/page_update.js');
const ROOT = path.join(__dirname, '..');
let passed = 0; const test = async (name, fn) => { await fn(); passed++; console.log(`  ok ${name}`); };
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'upd-')); process.on('exit', () => fs.rmSync(tmp, { recursive: true, force: true }));

(async () => {
    const requestsDir = path.join(tmp, 'requests'), opsDir = path.join(tmp, 'public'); fs.mkdirSync(requestsDir); fs.mkdirSync(opsDir);
    let clock = Date.now(); const log = console.log; const said = []; console.log = (...a) => { if (/^\[hub\]/.test(a[0])) said.push(a[0]); else log(...a); };
    const mk = async (o) => { const hub = createHub({ worlds: [{ id: 'creative', label: 'Creative', url: 'http://127.0.0.1:9' }], requestsDir, opsDir, now: () => clock, ...o }); await new Promise((r) => hub.server.listen(0, '127.0.0.1', r)); return hub.server; };
    const srv = await mk({}), W = { 'X-Work': '1' };
    const callTo = (s, method, p, { body, raw, headers = {}, type = 'application/json' } = {}) => new Promise((resolve, reject) => {
        const port = s.address().port, data = raw !== undefined ? raw : body !== undefined ? JSON.stringify(body) : null;
        const req = http.request({ host: '127.0.0.1', port, path: p, method, headers: { Host: `127.0.0.1:${port}`, ...(data !== null ? { 'Content-Type': type, 'Content-Length': Buffer.byteLength(data) } : {}), ...headers } },
            (res) => { const b = []; res.on('data', (c) => b.push(c)); res.on('end', () => resolve({ status: res.statusCode, json: JSON.parse(Buffer.concat(b).toString()) })); });
        req.on('error', reject); if (data !== null) req.write(data); req.end();
    });
    const call = (...a) => callTo(srv, ...a), run = (service, headers = W) => call('POST', '/api/update/run', { body: { service }, headers });
    const files = () => fs.readdirSync(requestsDir).sort(), empty = () => { for (const f of files()) fs.rmSync(path.join(requestsDir, f), { recursive: true, force: true }); clock += 31000; };
    const summary = (o) => fs.writeFileSync(path.join(opsDir, 'summary.json'), typeof o === 'string' ? o : JSON.stringify({ v: 1, at: Math.floor(clock / 1000), services: [], ...o }));

    await test('403 without X-Work, from another origin, and through a proxy without an Access assertion; nothing is written', async () => {
        assert.strictEqual((await run('hub', {})).status, 403); assert.strictEqual((await call('POST', '/api/update/check')).status, 403);
        assert.strictEqual((await run('hub', { ...W, Origin: 'http://evil.example' })).status, 403);
        for (const h of [{ 'X-Forwarded-For': '203.0.113.7' }, { 'Cf-Connecting-Ip': '203.0.113.7', 'Cf-Access-Jwt-Assertion': 'x.y.z' }]) { assert.strictEqual((await run('hub', { ...W, ...h })).status, 403); assert.strictEqual((await call('GET', '/api/update', { headers: h })).status, 403); }
        assert.strictEqual((await run('hub', { ...W, Host: 'evil.example' })).status, 421);
        assert.deepStrictEqual(files(), []);
    });
    await test('only the closed list of requests', async () => {
        for (const service of ['test1', 'Hub', '', null, 1, ['hub'], 'hub;id', '../hub']) assert.strictEqual((await run(service)).status, 400, JSON.stringify(service));
        assert.strictEqual((await call('POST', '/api/update/run', { body: { service: 'hub', sha: 'abc' }, headers: W })).status, 400, 'no commit can be named');
        assert.strictEqual((await call('POST', '/api/update/run', { headers: W })).status, 400); assert.strictEqual((await call('POST', '/api/update/check', { body: { service: 'hub' }, headers: W })).status, 400);
        assert.strictEqual((await call('POST', '/api/update/run', { raw: '{', headers: W })).status, 400); assert.strictEqual((await call('POST', '/api/update/run', { raw: 'service=hub', type: 'text/plain', headers: W })).status, 415);
        assert.strictEqual((await call('POST', '/api/update/run', { raw: JSON.stringify({ service: 'hub', pad: 'x'.repeat(2000) }), headers: W })).status, 413);
        for (const p of ['/api/update/rollback', '/api/update/', '/api/update/run/x']) assert.strictEqual((await call('POST', p, { headers: W })).status, 404, p);
        assert.strictEqual((await call('POST', '/api/update', { headers: W })).status, 405); assert.strictEqual((await call('DELETE', '/api/update/run', { headers: W })).status, 404);
        assert.deepStrictEqual(files(), []);
    });
    await test('a request is one small file; a second one, one within 30 s and one while the host works are refused', async () => {
        const r = await run('hub'); assert.strictEqual(r.status, 200, JSON.stringify(r.json)); assert.deepStrictEqual(files(), ['update.json']);
        const f = JSON.parse(fs.readFileSync(path.join(requestsDir, 'update.json'))); assert.deepStrictEqual(f, { v: 1, kind: 'update', service: 'hub', at: Math.floor(clock / 1000), id: r.json.id }); assert.match(f.id, /^[0-9a-f]{16}$/);
        assert.strictEqual(fs.statSync(path.join(requestsDir, 'update.json')).mode & 0o777, 0o600);
        const g = (await call('GET', '/api/update')).json; assert.strictEqual(g.request.service, 'hub'); assert.strictEqual(g.summary, null);
        clock += 40000; assert.strictEqual((await call('POST', '/api/update/check', { headers: W })).status, 409, 'the first still lies there');
        fs.rmSync(path.join(requestsDir, 'update.json')); assert.strictEqual((await run('creative')).status, 200); fs.rmSync(path.join(requestsDir, 'update.json'));
        assert.strictEqual((await run('creative')).status, 429); clock += 29000; assert.strictEqual((await run('creative')).status, 429); clock += 2000; assert.strictEqual((await run('creative')).status, 200); empty();
        summary({ request: { kind: 'update', service: 'all', state: 'running', picked: 1 } }); assert.strictEqual((await run('hub')).status, 409);
        summary({ request: { kind: 'update', service: 'all', state: 'done', picked: Math.floor(clock / 1000) - 5 } }); assert.strictEqual((await run('hub')).status, 429, 'also after the hub itself restarted: the host knows the last one');
        assert.ok(said.length === 3 && said.every((l) => /update page: update (hub|creative) by the network/.test(l)), said.join('\n')); fs.rmSync(path.join(opsDir, 'summary.json')); empty();
    });
    await test('a link in the request folder or as the summary is never followed; an old request makes way', async () => {
        const victim = path.join(tmp, 'victim'); fs.writeFileSync(victim, 'keep'); fs.symlinkSync(victim, path.join(requestsDir, 'update.json')); fs.symlinkSync(victim, path.join(requestsDir, '.update.tmp'));
        clock += 700000; assert.strictEqual((await run('hub')).status, 200); assert.strictEqual(fs.readFileSync(victim, 'utf8'), 'keep'); assert.ok(fs.lstatSync(path.join(requestsDir, 'update.json')).isFile()); assert.deepStrictEqual(files(), ['update.json']);
        clock += 601000; assert.strictEqual((await call('POST', '/api/update/check', { headers: W })).status, 200); assert.deepStrictEqual(files(), ['check.json'], 'the expired update is gone'); empty();
        fs.writeFileSync(victim, JSON.stringify({ v: 1, secret: 1 })); fs.symlinkSync(victim, path.join(opsDir, 'summary.json')); assert.strictEqual((await call('GET', '/api/update')).json.summary, null); fs.rmSync(path.join(opsDir, 'summary.json'));
        summary(JSON.stringify({ v: 1, pad: 'x'.repeat(600000) })); assert.strictEqual((await call('GET', '/api/update')).json.summary, null, 'too big'); summary('{torn'); assert.strictEqual((await call('GET', '/api/update')).json.summary, null); fs.rmSync(path.join(opsDir, 'summary.json'));
    });
    await test('through Cloudflare Access the request names the user; without the folder the page says so', async () => {
        const a = await mk({ access: { verify: async (t) => (t === 'good' ? { email: 'owner@example.com' } : null) }, publicHost: 'bots.example.com' }), H = { Host: 'bots.example.com', ...W };
        assert.strictEqual((await callTo(a, 'POST', '/api/update/check', { headers: H })).status, 403); assert.strictEqual((await callTo(a, 'POST', '/api/update/check', { headers: { ...H, 'Cf-Access-Jwt-Assertion': 'bad' } })).status, 403); assert.deepStrictEqual(files(), []);
        assert.strictEqual((await callTo(a, 'POST', '/api/update/check', { headers: { ...H, 'Cf-Access-Jwt-Assertion': 'good' } })).status, 200); assert.strictEqual(JSON.parse(fs.readFileSync(path.join(requestsDir, 'check.json'))).user, 'owner@example.com'); empty(); a.close();
        const b = await mk({ requestsDir: null, opsDir: null }); assert.strictEqual((await callTo(b, 'GET', '/api/update')).json.enabled, false); assert.strictEqual((await callTo(b, 'POST', '/api/update/check', { headers: W })).status, 503); b.close();
    });
    srv.close(); console.log = log;

    // ---- the page's states
    const C = (sha, title = `change ${sha}`) => ({ sha, date: '2026-12-16', title }), NOW = 1800000000;
    const S = (id, behind, o = {}) => ({ id, running: true, commit: C('aaaaaaaa'), behind, changes: Array.from({ length: behind || 0 }, (_, i) => C(`bbbbbbb${i}`)), pending_since: null, hold: null, failed: null, ...o });
    const D = (o = {}, d = {}) => ({ now: NOW, page: 'p1', enabled: true, request: null, ...d, summary: { v: 1, at: NOW - 5, services: [S('creative', 0), S('survival', 0), S('hub', 0)], target: { ...C('cccccccc'), gated: true, smoke: { result: 'ok' } }, main_unchecked: false,
        waiting: { state: 'none', count: 0, changes: [] }, deploy: null, updates: [], request: null, refused: null, ...o } });
    const behind = { services: [S('creative', 2), S('survival', 0), S('hub', 2)] };
    const all = []; const see = (d, o) => { const v = updateView(d, o); all.push(v); return v; };
    await test('page: up to date, behind, stopped', () => {
        let v = see(D()); assert.deepStrictEqual(v.services.map((x) => [x.status, x.button.on, x.button.why]), Array(3).fill(['up to date', false, 'up to date'])); assert.strictEqual(v.all.why, 'everything is up to date'); assert.strictEqual(v.waiting.text, 'No change is waiting.'); assert.ok(v.check.on); assert.strictEqual(v.line, null);
        v = see(D(behind)); assert.strictEqual(v.services[0].status, '2 changes behind'); assert.ok(v.services[0].button.on && !v.services[1].button.on && v.all.on); assert.strictEqual(v.next.changes.length, 2);
        v = see(D({ services: [S('creative', 1, { running: false }), S('survival', 1, { hold: 'j2 working', pending_since: NOW - 60 }), S('hub', null)] })); assert.match(v.services[0].button.why, /left alone/); assert.strictEqual(v.services[1].status, '1 change behind'); assert.match(v.services[1].notes[0], /working job \(j2 working\)/); assert.ok(v.services[1].button.on && v.services[2].button.on);
    });
    await test('page: an unchecked version and one that failed its smoke test cannot be installed; not tested is said', () => {
        let v = see(D({ ...behind, target: { ...C('cccccccc'), gated: false, smoke: null } })); assert.ok(!v.services[0].button.on && !v.all.on); assert.match(v.services[0].button.why, /no newer checked version/);
        v = see(D({ ...behind, target: { ...C('cccccccc'), gated: true, smoke: { result: 'failed', step: 'login', why: 'no bot' } } })); assert.match(v.all.why, /smoke test failed at login/); assert.match(v.next.smoke, /failed at login: no bot/);
        v = see(D({ ...behind, target: { ...C('cccccccc'), gated: true, smoke: { result: 'untested', why: 'this version has no smoke test' } } })); assert.match(v.next.smoke, /^not tested/); assert.ok(v.all.on);
        assert.match(see(D({ main_unchecked: true })).next.note, /did not pass the checks/); assert.ok(!see(D({ ...behind, target: null })).all.on);
    });
    await test('page: waiting, being checked, refused, cannot run', () => {
        const w = (o) => see(D({ waiting: { count: 3, sha: 'dddddddd', changes: [C('1'), C('2'), C('3')], ...o } }));
        let v = w({ state: 'waiting' }); assert.match(v.waiting.text, /^3 changes waiting/); assert.ok(v.check.on);
        v = w({ state: 'checking', step: 3, of: 5, name: 'bot host tests', started: NOW - 600 }); assert.match(v.waiting.text, /^Being checked: step 3 of 5 \(bot host tests\), since \d\d:\d\d\.$/); assert.ok(!v.check.on); assert.match(v.check.why, /already being checked since/);
        v = w({ state: 'refused', why: 'npm test failed (exit 1)', checks: [{ name: 'npm-test', result: 'fail' }] }); assert.strictEqual(v.waiting.text, 'Refused: npm test failed (exit 1)'); assert.strictEqual(v.waiting.checks.length, 1); assert.match(v.waiting.hint, /push a corrected one/);
        assert.strictEqual(w({ state: 'cannot', why: 'only 3 GB free' }).waiting.text, 'The check cannot run: only 3 GB free');
    });
    await test('page: sent, no answer, running, restarting, done, failed with rollback, refused', () => {
        const r = (o) => ({ ...behind, request: { id: '0', kind: 'update', service: 'hub', picked: NOW - 30, state: 'running', ...o } }), p = (age) => ({ request: { kind: 'update', service: 'hub', at: NOW - age } });
        let v = see(D(behind, p(10))); assert.match(v.line.text, /sent, waiting for the host/); assert.ok(!v.all.on && !v.check.on); assert.match(see(D(behind, p(61))).line.text, /no answer from the host/);
        v = see(D({ ...r({}), deploy: { service: 'hub', step: 'checking', by: 'request', started: NOW - 20 } })); assert.match(v.line.text, /Update of Console \(this page\): running since .* checking/); assert.ok(v.busy && !v.services[0].button.on && !v.check.on);
        assert.match(see(D(r({})), { down: true }).line.text, /restarting/); assert.match(see(D(behind), { down: true }).line.text, /does not answer/); assert.match(see(D(r({ service: 'creative' })), { down: true }).line.text, /does not answer/);
        v = see(D(r({ state: 'done', result: 'ok', why: 'hub on cccccccc', ended: NOW }))); assert.match(v.line.text, /: done\. hub on cccccccc/); assert.strictEqual(v.line.kind, 'ok'); assert.ok(!v.busy);
        v = see(D({ ...r({ state: 'done', result: 'rollback', why: 'hub went back', ended: NOW }), services: [S('creative', 0), S('survival', 0), S('hub', 2, { failed: 'a proxy header is not refused' })],
            updates: [{ service: 'hub', from: C('a'), to: C('c'), at: NOW, sec: 95, result: 'rollback', why: 'a proxy header is not refused', by: 'request' }] }));
        assert.match(v.line.text, /failed, went back to the version before/); assert.match(v.services[2].notes[0], /went back: a proxy header/); assert.strictEqual(v.services[2].button.label, 'Try again'); assert.ok(v.services[2].button.on);
        assert.deepStrictEqual([v.updates[0].result, v.updates[0].took, v.updates[0].why, v.updates[0].by], ['failed, went back to the version before', '2 min', 'a proxy header is not refused', 'this page']);
        v = see(D({ ...behind, deploy: { service: 'creative', step: 'restarting', by: 'timer', started: NOW } })); assert.match(v.line.text, /automatic update is running/); assert.match(v.all.why, /an update is running: Creative, restarting/); assert.ok(v.check.on);
        assert.match(see(D({ refused: { kind: 'update', why: 'repeated', at: NOW - 3 } })).line.text, /refused a request \(update\): repeated/);
        assert.strictEqual(see(D({ updates: Array(9).fill({ service: 'hub', from: null, to: null, at: 1, sec: 1, result: 'ok', by: 'timer' }) })).updates.length, 5);
    });
    await test('page: nothing reported, an old report, not set up; every greyed-out button says why', () => {
        see({ now: NOW, page: 'p', enabled: true, summary: null, request: null }); see({ now: NOW, page: 'p', enabled: false, summary: null, request: null }); see(null, { down: true });
        assert.match(see(D({ at: NOW - 1000 })).stale, /may be old/);
        for (const v of all) for (const b of [v.all, v.check, ...v.services.map((x) => x.button)]) assert.ok(b && (b.on ? b.why === '' : b.why.length > 5), JSON.stringify(b));
    });
    await test('page: reloads when its own files changed, not while something runs', () => {
        const d = D({}, { page: 'p2' }); assert.strictEqual(updateReload('p1', d, updateView(d)), true); assert.strictEqual(updateReload('p2', d, updateView(d)), false); assert.strictEqual(updateReload(null, d, updateView(d)), false);
        const b = D({ deploy: { service: 'hub', step: 'checking', by: 'timer', started: 1 } }, { page: 'p2' }); assert.strictEqual(updateReload('p1', b, updateView(b)), false);
        const src = fs.readFileSync(path.join(ROOT, 'public/work/page_update.js'), 'utf8'); assert.ok(!/innerHTML|insertAdjacentHTML|outerHTML/.test(src), 'commit titles are shown with textContent');
    });

    // ---- the host's side
    const has = (c) => spawnSync('sh', ['-c', `command -v ${c}`]).status === 0, need = ['bash', 'jq', 'git', 'flock'].filter((c) => !has(c));
    if (need.length) console.log(`test_work_update_pure: ${passed} ok; SKIPPED here (no ${need.join(', ')}): the host side's selftests, run them where the scripts run: scripts/ops/{update-request,deploy}.sh --selftest`);
    else {
        for (const s of ['update-request', 'deploy']) await test(`scripts/ops/${s}.sh --selftest`, () => { const r = spawnSync('bash', [path.join(ROOT, 'scripts/ops', `${s}.sh`), '--selftest'], { encoding: 'utf8' }); assert.strictEqual(r.status, 0, r.stdout + r.stderr); });
        console.log(`test_work_update_pure: ${passed} ok`);
    }
})().catch((e) => { console.error(e); process.exit(1); });
