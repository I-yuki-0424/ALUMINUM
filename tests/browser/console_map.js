'use strict';
// Browser test of the work console (TASK-20261216-101 t21): the map shows terrain, a bot and a player at the right pixels, says why when it cannot, and every position button takes
// the person chosen under "I am". Everything is real (hub, world console, RemoteWorkService, page, headless Chromium) except the Rust host, which is a fake on a unix socket with
// three made-up players; the terrain is made here (reading region files has its own tests). No network.
//   scripts/work/browser_test.sh            # this checkout
//   TREE=/other/checkout (the code under test), OUT=/dir (screenshots), ONLY=regex (cases)
const assert = require('assert');
const fs = require('fs'), os = require('os'), path = require('path'), net = require('net');
const { launch, findChrome, sleep } = require('./cdp');
const TREE = path.resolve(process.env.TREE || path.join(__dirname, '..', '..')), OUT = process.env.OUT || null, ONLY = process.env.ONLY ? new RegExp(process.env.ONLY) : null;
if (!findChrome()) { console.log('SKIP console_map: no Chromium here (scripts/work/browser_test.sh runs it in the Playwright image)'); process.exit(0); }
const { RemoteWorkService } = require(path.join(TREE, 'src/work/service/remote'));
const { createConsole } = require(path.join(TREE, 'src/work/web/server')), { createHub } = require(path.join(TREE, 'src/work/hub/server'));

// one saved region (0, 0) of the overworld: patches of 24 x 24 blocks of four kinds, level; seen from y -64 there is nothing
const NAMES = ['minecraft:grass_block', 'minecraft:sand', 'minecraft:water', 'minecraft:stone'], IDX = Buffer.alloc(512 * 512), HGT = Buffer.alloc(512 * 512, 70);
for (let z = 0; z < 512; z++) for (let x = 0; x < 512; x++) IDX[z * 512 + x] = 1 + (Math.floor(x / 24) + 2 * Math.floor(z / 24)) % 4;
const REGION = { rx: 0, rz: 0, mtime: 1765600000000, chunks: 1024 };
const ov = 'minecraft:overworld';
// the owner's player is the last of the list; the first one is in another dimension, the second somewhere else in the same one
const PLAYERS = [
    { name: 'Ann_1', bot: false, pos: { x: 12, y: 70, z: 33 }, dimension: 'minecraft:the_nether' },
    { name: 'Bob_2', bot: false, pos: { x: 300, y: 71, z: 310 }, dimension: ov },
    { name: 'Cy_3', bot: false, pos: { x: 120, y: 72, z: 90 }, dimension: ov },
];
const CMDS = [{ name: 'go', group: 'Movement', meta: true, doc: 'Go.', args: [{ name: 'x', type: 'int', optional: true }, { name: 'y', type: 'int', optional: true }, { name: 'z', type: 'int', optional: true }, { name: 'player', type: 'player', optional: true }, { name: 'dim', type: 'dim', optional: true }] },
    { name: 'mine', group: 'Blocks', doc: 'Mine.', args: [{ name: 'x', type: 'int' }, { name: 'y', type: 'int' }, { name: 'z', type: 'int' }] }];
const view = (name, pos, cmd = null) => ({ name, state: 'online', dim: 'overworld', job: null, working: false, retired: null, error: null, cmd, pos, health: 20, food: 20, pickaxes: 1, free: 30, tools: [], inPit: false });
const PIT = { id: 'j1', kind: 'pit', name: 'pit', state: 'paused', spec: { box: { x0: 64, z0: 64, x1: 95, z1: 95, top: 70, bottom: 60 } }, box: { x0: 64, z0: 64, x1: 95, z1: 95, y0: 60, y1: 70 }, bots: [], progress: { total: 10, done: 1, stuck: 0 } };
// a construct job as the Rust host sends it: no box
const CONSTRUCT = { id: 'j2', kind: 'construct', name: 'hall', state: 'running', spec: { file: 'a.litematic', origin: { x: 100, y: 64, z: 110 }, dim: 'overworld' }, summary: { size: [20, 10, 30], count: 5 }, bots: ['Bot_1'], progress: { total: 10, done: 1, stuck: 0 } };

/** The fake host: H.world = null answers as a host without a world folder; H.region(a) may throw; H.seen = every request. */
async function world({ players = PLAYERS, jobs = [PIT, CONSTRUCT], mounted = true } = {}) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'cm-')), sock = path.join(dir, 'h.sock');
    const H = { seen: [], players, mounted, failRegion: 0, failIndex: 0, cmdId: 0, finish: null };
    const bots = [view('Bot_1', { x: 200, y: 70, z: 150 }), view('Bot_2', { x: 210, y: 70, z: 170 })];
    let conn = null; const ev = (n, d) => conn && conn.write(`${JSON.stringify({ v: 1, ev: n, d })}\n`);
    H.push = () => ev('views', { bots: bots.map((v) => ({ view: v, raw: { pos: [v.pos.x, v.pos.y, v.pos.z], vel: [0, 0, 0], yaw: 0, pitch: 0, alive: true, dim: 'overworld', state: 'online' } })), jobs });
    const no = (status, msg) => Object.assign(new Error(msg), { status });
    const M = {
        hello: () => { setTimeout(H.push, 20); return { v: 1, runtime: 'rust', settings: {}, sites: [], bots: [], jobs }; },
        players: () => H.players, catalog: () => CMDS, metrics: () => ({}), temps: () => ({ list: [], size: 0, converted: 0 }), list_sites: () => ({ sites: [], purposes: { other: 'anything', portal: 'a gate' }, tags: {}, colours: ['white'] }),
        inventory: () => ({ kind: 'player', slots: [], size: 41 }), job_detail: (a) => jobs.find((j) => j.id === a.id), list_jobs: () => jobs, jobs: () => jobs, stop: () => ({ ok: true }),
        async map_index(a) { if (!H.mounted) throw no(503, 'no world folder is mounted (--world)'); if (H.failIndex-- > 0) throw no(503, 'index broke'); return { dim: a.dim, regions: a.dim === 'overworld' ? [{ rx: 0, rz: 0, bytes: 90112, mtime: REGION.mtime }] : [] }; },
        async map_region(a) { if (H.failRegion-- > 0) throw no(500, 'region broke'); return { ...REGION, names: a.top === undefined ? NAMES : [], idx: (a.top === undefined ? IDX : Buffer.alloc(512 * 512)).toString('base64'), h: HGT.toString('base64') }; },
        map_refresh: () => ({ ok: true }),
        run_command(a) {
            const names = a.bots === 'all' ? ['Bot_1', 'Bot_2'] : a.bots, started = names.filter((n) => n !== 'Bot_2'), refused = names.includes('Bot_2') ? [{ name: 'Bot_2', why: 'busy with gather (send Stop first)' }] : [];
            const c = { id: ++H.cmdId, name: a.command, status: 'running', since: Date.now(), result: null, progress: null };
            bots[0].cmd = c; H.push(); H.finish = (status, result) => { bots[0].cmd = { ...c, status, result }; H.push(); };
            return { started, refused, cmds: { Bot_1: c } };
        },
    };
    const host = net.createServer((c) => { conn = c; let buf = ''; c.on('error', () => {}); c.on('data', (d) => { buf += d; let k; while ((k = buf.indexOf('\n')) >= 0) { const q = JSON.parse(buf.slice(0, k)); buf = buf.slice(k + 1); H.seen.push(q);
        Promise.resolve().then(() => { if (!M[q.m]) throw no(400, `unknown method ${q.m}`); return M[q.m](q.a || {}); }).then((r) => c.write(`${JSON.stringify({ id: q.id, ok: true, r })}\n`), (e) => c.write(`${JSON.stringify({ id: q.id, ok: false, err: { code: 'x', msg: e.message, status: e.status || 500 } })}\n`)); } }); });
    await new Promise((r) => host.listen(sock, r));
    const svc = new RemoteWorkService({ dataDir: path.join(dir, 'data'), socket: sock, rcon: { host: 'x', port: 1, password: 'x' } }); await svc.ready;
    const con = createConsole({ service: svc }).server; await new Promise((r) => con.listen(0, '127.0.0.1', r));
    const hub = createHub({ worlds: [{ id: 'demo', label: 'Demo', url: `http://127.0.0.1:${con.address().port}` }] }).server; await new Promise((r) => hub.listen(0, '127.0.0.1', r));
    H.url = `http://127.0.0.1:${hub.address().port}`; H.last = (m) => H.seen.filter((q) => q.m === m).pop(); H.count = (m) => H.seen.filter((q) => q.m === m).length;
    H.close = async () => { for (const s of [hub, con]) { s.close(); s.closeAllConnections(); } host.close(); await Promise.race([svc.stop().catch(() => {}), sleep(1000)]); if (conn) conn.destroy(); fs.rmSync(dir, { recursive: true, force: true }); };
    return H;
}

// ---- in the page
/** The map on the screen: its canvas pixel at a block, and how many terrain colours (the fixture's own pixel colours) it shows. */
const probe = (points) => {
    const mv = [...MAPS].find((m) => m.cv.offsetParent), c = mv.cv, d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    const at = ([x, z]) => { const sx = Math.round(c.width / 2 + (x - mv.view.cx) * mv.view.scale), sy = Math.round(c.height / 2 + (z - mv.view.cz) * mv.view.scale), i = (sy * c.width + sx) * 4; return sx >= 0 && sx < c.width && sy >= 0 && sy < c.height ? [d[i], d[i + 1], d[i + 2]] : null; };
    const note = document.querySelector('.page:not(.hidden) .map-note:not(.hidden) span');
    return { px: points.map(at), view: { ...mv.view }, dim: mv.dim, w: c.width, note: note && note.textContent };
};
const BLUE = [[0x8a, 0xb8, 0xff], [0x57, 0x94, 0xf2]], GREEN = [[0x73, 0xbf, 0x69]];
const is = (px, cols) => !!px && cols.some((c) => c.every((v, i) => Math.abs(v - px[i]) <= 6));

/** Cells with their colour as the page paints them: the middle of each patch, away from the dots and the job boxes. */
function truth() {
    const { blockColor } = require(path.join(TREE, 'public/work/blockcolor')), out = [];
    for (let z = 11; z < 500; z += 24) for (let x = 11; x < 500; x += 24) {
        const inBox = [PIT.box, { x0: 100, x1: 119, z0: 110, z1: 139 }].some((b) => x > b.x0 - 4 && x < b.x1 + 4 && z > b.z0 - 4 && z < b.z1 + 4);
        if (!inBox) out.push({ at: [x, z], rgb: blockColor(NAMES[IDX[z * 512 + x] - 1]) });
    }
    return out;
}
async function checkMap(P, T, label, { player = [120, 90] } = {}) {
    const pts = [[200, 150], player, ...T.map((t) => [t.at[0] + 0.5, t.at[1] + 0.5])];
    let r = null, hits = 0, colours = new Set();
    const good = () => is(r.px[0], BLUE) && is(r.px[1], GREEN) && colours.size > 1 && hits > 20;
    for (let i = 0; i < 60; i++) {
        r = await P.eval(probe, pts); hits = 0; colours = new Set();
        T.forEach((t, k) => { const p = r.px[k + 2]; if (p && t.rgb.every((v, j) => Math.abs(v - p[j]) <= 3)) { hits++; colours.add(t.rgb.join()); } });
        if (good()) break;
        await sleep(250);
    }
    assert.ok(good(), `${label}: bot ${r.px[0]}, player ${r.px[1]}, ${hits} terrain cells right in ${colours.size} colours, view ${JSON.stringify(r.view)}, note ${r.note}, page errors ${P.errors.slice(0, 2)}`);
    assert.strictEqual(r.note, null, `${label}: no message over a map that shows terrain`);
}

const cases = {
    async 'map and overview: terrain, bot and player, with an open construct job'(b, T) {
        const H = await world();
        for (const pg of ['map', 'overview']) { const P = await b.page(); await P.goto(`${H.url}/#goto=${pg}`); await P.until(() => players.length === 3, 15000); try { await checkMap(P, T, pg); assert.deepStrictEqual(P.errors, []); } finally { if (OUT) await P.shot(path.join(OUT, `${pg}.png`)); } }
        const P = await b.page(); await P.goto(`${H.url}/#goto=overview`); assert.ok(await P.until(() => /map: world files/.test(document.body.textContent), 8000), 'the Overview tile says that the world files are read');
        assert.ok(await P.until(() => S.jobs.every((j) => j.box), 3000)); assert.deepStrictEqual(await P.eval(() => S.jobs.find((j) => j.id === 'j2').box), { x0: 100, x1: 119, z0: 110, z1: 139, y0: 64, y1: 73 });
        return H;
    },
    async 'map: old saved views come back to terrain'(b, T) {
        const H = await world({ jobs: [PIT] });
        for (const [name, v] of Object.entries({ far: { dim: 'overworld', top: null, cx: 90000, cz: -70000, scale: 2 }, dimension: { dim: 'end', top: null, cx: 0, cz: 0, scale: 2 }, layer: { dim: 'overworld', top: -64, cx: 200, cz: 150, scale: 2 } })) {
            const P = await b.page(); await P.goto(`${H.url}/work.css`);
            await P.eval((x) => { for (const k of ['map.map', 'map.demo.map']) localStorage.setItem(`wc_keep_${k}`, JSON.stringify(x)); }, v);
            await P.goto(`${H.url}/#goto=map`); await P.until(() => players.length === 3, 15000); if (OUT) await P.shot(path.join(OUT, `view-${name}.png`)); await checkMap(P, T, `saved view: ${name}`);
        }
        return H;
    },
    async 'map: a failed request is named and tried again; a view without terrain has ways back'(b, T) {
        const H = await world({ jobs: [PIT] }); H.failRegion = 2;
        const P = await b.page(); await P.goto(`${H.url}/#goto=map`);
        assert.ok(await P.until(() => /region broke/.test((document.querySelector('.page:not(.hidden) .map-note:not(.hidden)') || {}).textContent || ''), 8000), 'the reason is on the map');
        await sleep(2500); assert.ok(H.count('map_region') <= 4, `no request loop: ${H.count('map_region')} requests`);
        await P.until(() => players.length === 3, 15000); await checkMap(P, T, 'after the retry');
        await P.eval(() => localStorage.setItem('wc_keep_iam.demo', '"Cy_3"'));
        for (const label of ['Fit', 'Show me']) {
            await P.eval(() => { const mv = [...MAPS].find((m) => m.cv.offsetParent); mv.centerOn(50000, 50000, 2); });
            assert.ok(await P.until(() => /No saved terrain/.test((document.querySelector('.page:not(.hidden) .map-note:not(.hidden)') || {}).textContent || ''), 4000));
            if (OUT) await P.shot(path.join(OUT, 'nothing-here.png'));
            await P.eval((t) => [...document.querySelectorAll('.page:not(.hidden) .map-note button')].find((x) => x.textContent === t).click(), label);
            assert.ok(await P.until(() => !document.querySelector('.page:not(.hidden) .map-note:not(.hidden)'), 5000), `${label} leads back to terrain`);
        }
        const v = await P.eval(probe, [[120, 90]]); assert.ok(Math.abs(v.view.cx - 120) < 1 && Math.abs(v.view.cz - 90) < 1, 'Show me centres on the chosen player');
        return H;
    },
    async 'map: a world folder that is not mounted is said'(b) {
        const H = await world({ mounted: false }), P = await b.page(); await P.goto(`${H.url}/#goto=map`);
        assert.ok(await P.until(() => /cannot be read: no world folder is mounted/.test((document.querySelector('.page:not(.hidden) .map-note:not(.hidden)') || {}).textContent || ''), 12000));
        if (OUT) await P.shot(path.join(OUT, 'not-mounted.png'));
        await P.eval(() => show('overview')); assert.ok(await P.until(() => /no map data: no world folder is mounted/.test(document.body.textContent), 4000)); return H;
    },
    async 'map: the server is asked to save only while a map is on the screen, at most every 30 s'(b) {
        const H = await world({ jobs: [PIT] }), P = await b.page(), Q = await b.page(); await P.goto(`${H.url}/#goto=log`); await sleep(4000);
        assert.strictEqual(H.count('map_refresh'), 0, 'nobody looks at a map');
        await P.eval(() => show('map')); await Q.goto(`${H.url}/#goto=overview`); await sleep(6000);
        assert.strictEqual(H.count('map_refresh'), 1, 'two viewers, one save'); assert.deepStrictEqual(H.last('map_refresh').a, { flush: false });
        for (let i = 0; i < 300 && H.count('map_refresh') < 2; i++) await sleep(100);
        const t = H.count('map_refresh'); assert.strictEqual(t, 2, 'the next save comes after 30 s');
        await P.eval(() => show('log')); await Q.eval(() => show('log')); await sleep(33000); assert.strictEqual(H.count('map_refresh'), 2, 'and none when both left'); return H;
    },
    async 'position: three players, the chosen one last, every button'(b) {
        const H = await world(), P = await b.page(); await P.goto(`${H.url}/#goto=tags`); await P.until(() => players.length === 3, 15000);
        const press = (t) => P.eval((x) => { const l = [...document.querySelectorAll('.page:not(.hidden) button')].filter((e) => e.offsetParent && x.includes(e.textContent.trim())); if (!l.length) throw new Error(`no button ${x}`); l[0].click(); }, t);
        const toastText = () => P.eval(() => document.querySelector('#toast').textContent);
        const vals = () => P.eval(() => ['x', 'y', 'z'].map((k) => ([...document.querySelectorAll(`.page:not(.hidden) input[aria-label="${k}"]`)].find((e) => e.offsetParent) || {}).value));
        // none chosen: the page asks, and remembers
        await press(['My position']);
        if (await P.until(() => document.querySelector('.modal'), 3000)) {
            assert.deepStrictEqual(await P.eval(() => [...document.querySelectorAll('.modal-body button')].map((e) => e.textContent)), ['Ann_1', 'Bob_2', 'Cy_3']);
            await P.eval(() => [...document.querySelectorAll('.modal-body button')].pop().click()); await sleep(500);
        }
        assert.deepStrictEqual(await vals(), ['120', '72', '90'], 'Tags: My position'); assert.match(await toastText(), /Cy_3 in the overworld at 120 72 90/);
        assert.strictEqual(await P.eval(() => document.querySelector('#iam').value), 'Cy_3', 'the header shows the choice');
        await P.goto(`${H.url}/#goto=pits`); await P.until(() => players.length === 3, 15000); await press(['My chunk', 'Operator chunk']); await sleep(700);
        assert.deepStrictEqual(await P.eval(() => ['x0', 'x1', 'z0', 'z1', 'top'].map((k) => [...document.querySelectorAll(`input[aria-label="${k}"]`)].find((e) => e.offsetParent).value)), ['112', '127', '80', '95', '71'], 'Pits: My chunk');
        await P.eval(() => show('structures')); await sleep(500);
        const st = await P.eval(async () => { const e = [...document.querySelectorAll('button')].find((x) => /^= (my position|operator)$/.test(x.textContent.trim())); e.click(); await new Promise((r) => setTimeout(r, 700)); return [...e.closest('.row').querySelectorAll('input[type=number]')].map((i) => i.value); });
        assert.deepStrictEqual(st, ['120', '72', '90'], 'Structures: = my position');
        // the command panel
        await P.eval(() => show('bots')); assert.ok(await P.until(() => document.querySelector('.cmdpanel select option[value="mine"]') && S.bots.length === 2, 5000));
        const cmdVals = () => P.eval(() => ['x', 'y', 'z'].map((k) => document.querySelector(`.cmdpanel input[aria-label="${k}"]`).value));
        const pick = (c) => P.eval((v) => { const s = document.querySelector('.cmdpanel select[aria-label="Command"]'); s.value = v; s.dispatchEvent(new Event('change')); }, c);
        await pick('mine'); await press(['my position', 'operator']); await sleep(700); assert.deepStrictEqual(await cmdVals(), ['120', '72', '90'], 'Commands: my position');
        await press(['Come to me']); await P.until(() => /started|Started|running/.test((document.querySelector('.cmd-result') || {}).textContent || ''), 4000);
        assert.deepStrictEqual(H.last('run_command').a, { bots: 'all', command: 'go', args: { player: 'Cy_3' } }, 'Come to me names the player');
        await pick('go'); await press(['Send']); await sleep(1200); assert.strictEqual(H.count('run_command'), 2); assert.deepStrictEqual(H.last('run_command').a.args, { player: 'Cy_3' }, 'go without a target too');
        // the inventory panes
        await P.eval(() => show('inventory')); await sleep(1200);
        assert.deepStrictEqual(await P.eval(() => [...document.querySelectorAll('.page:not(.hidden) .invpane')].map((e) => [...e.querySelectorAll('select')].map((s) => s.value))[1]), ['operator', 'Cy_3'], 'Inventory: the person pane');
        // another dimension, offline: said, not guessed
        await P.eval(() => show('tags')); H.players = [PLAYERS[0], PLAYERS[1], { ...PLAYERS[2], dimension: 'minecraft:the_nether' }]; await press(['My position']); await sleep(600); assert.match(await toastText(), /Cy_3 is in the nether, not in the overworld/);
        H.players = PLAYERS.slice(0, 2); await press(['My position']); await sleep(600); assert.match(await toastText(), /Cy_3 is not online/);
        // one human online and none chosen: preselected
        H.players = [PLAYERS[1]]; const Q = await b.page(); await Q.goto(`${H.url}/#goto=map`); assert.ok(await Q.until(() => (document.querySelector('#iam') || {}).value === 'Bob_2', 12000), 'the only human is preselected'); return H;
    },
    async 'commands: refusals and the final result in plain words'(b) {
        const H = await world({ players: [PLAYERS[2]] }), P = await b.page(); await P.goto(`${H.url}/#goto=bots`); await P.until(() => document.querySelector('.cmdpanel select option[value="mine"]') && S.bots.length === 2, 15000);
        await P.eval(() => [...document.querySelectorAll('.cmdpanel button')].find((e) => e.textContent.trim() === 'Come to me').click());
        const text = () => P.eval(() => [...document.querySelectorAll('.cmd-result > div')].map((e) => e.textContent));
        assert.ok(await P.until(() => /Bot_2: not started, the bot is busy with gather: press Stop first/.test(document.querySelector('.cmd-result').textContent), 5000), `refused: ${await text()}`);
        assert.ok(await P.until(() => /Bot_1: go: running/.test(document.querySelector('.cmd-result').textContent), 5000), `running: ${await text()}`);
        H.finish('failed', { reason: 'unreachable', detail: JSON.stringify({ why: 'a wall is in the way' }) });
        assert.ok(await P.until(() => /Bot_1: go: failed, the bot found no way to get there \(a wall is in the way\)/.test(document.querySelector('.cmd-result').textContent), 6000), `final: ${await text()}`);
        if (OUT) await P.shot(path.join(OUT, 'commands.png')); return H;
    },
};

(async () => {
    const b = await launch(), T = truth(), bad = []; assert.ok(new Set(T.map((t) => t.rgb.join())).size > 1, 'the terrain has more than one colour');
    const log = console.log; console.log = (...a) => { if (!/^\[work\]/.test(String(a[0]))) log(...a); };
    for (const [name, f] of Object.entries(cases)) { if (ONLY && !ONLY.test(name)) continue; try { const H = await f(b, T); await H.close(); log(`ok   ${name}`); } catch (e) { bad.push(name); log(`FAIL ${name}\n     ${String(e && e.message).split('\n').slice(0, 14).join('\n     ')}`); } }
    await b.close(); log(bad.length ? `console_map: ${bad.length} FAILED` : 'console_map: all ok'); process.exit(bad.length ? 1 : 0);
})();
