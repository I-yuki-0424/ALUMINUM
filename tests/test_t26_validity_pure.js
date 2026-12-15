'use strict';
// When a T26 measurement counts (TASK-20261215-100, CLAUDE.md "Measurement validity"): recorded logs and results through the verdict (scripts/t26/validity.js), the server's judge (judge.js),
// and the readers of scripts/sim/sweep.py, msbench.sh and msbench-set.sh --compare. The readers are Python: without python3 (node:20-slim) their cases are SKIPPED, and the last line says so.
// The logs are lines of real runs with names and positions replaced.
const assert = require('assert'), fs = require('fs'), os = require('os'), path = require('path'), { spawnSync, execFileSync } = require('child_process');
const V = require('../scripts/t26/validity');
const J = require('../scripts/t26/judge');
const ROOT = path.join(__dirname, '..');
const PY = spawnSync('python3', ['--version']).status === 0;
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), 'validity-'));
process.on('exit', () => fs.rmSync(TMP, { recursive: true, force: true }));
let ran = 0; const skipped = [];
const cases = []; const test = (name, f, py = false) => cases.push([name, f, py]);
const quiet = async (f) => { const l = console.log, out = []; console.log = (...a) => out.push(a.join(' ')); try { await f(); } finally { console.log = l; } return out; };

// ---- recorded server logs ----
const SIM = (msg) => `[sim] death t9120 day 15120 Pit2 ${msg} at 10,64,10; hits: none`;
const REAL = (msg) => `[12:03:11] [Server thread/INFO]: Pit2 ${msg}`;

/** A simulated world behind rcon: enough of the commands validity.js and judge.js send. `refuse`: a setting that does not take. */
function world({ refuse = null, mobs = [], packs = {}, cells = new Map(), chest = {} } = {}) {
    const w = { diff: 'normal', rules: {}, time: 18000, mobs: new Set(mobs), packs, cells, deaths: {}, sent: 0 };
    w.cmd = async (c) => {
        w.sent++; let m;
        if ((m = /^difficulty (\w+)$/.exec(c))) { if (refuse !== 'difficulty') w.diff = m[1]; return 'ok'; }
        if (c === 'difficulty') return `The difficulty is ${w.diff[0].toUpperCase()}${w.diff.slice(1)}`;
        if ((m = /^gamerule (\w+) (\w+)$/.exec(c))) { if (refuse !== m[1]) w.rules[m[1]] = m[2]; return 'ok'; }
        if ((m = /^gamerule (\w+)$/.exec(c))) return `Gamerule ${m[1]} is currently set to: ${w.rules[m[1]] || String(m[1] !== 'keep_inventory')}`;
        if ((m = /^time set (\d+)$/.exec(c))) { w.time = Number(m[1]); return 'ok'; }
        if (c === 'time query daytime') return `The time is ${w.time}`;
        if (c === 'weather clear') return 'Set the weather to clear';
        if (/^execute if predicate/.test(c)) return /raining:false/.test(c) ? 'Test passed' : 'Test failed';
        if ((m = /^execute if entity @e\[type=minecraft:(\w+)\]$/.exec(c))) return w.mobs.has(m[1]) ? 'Test passed, count: 1' : 'Test failed';
        if ((m = /^kill @e\[type=minecraft:(\w+)\]$/.exec(c))) { if (refuse !== 'kill') w.mobs.delete(m[1]); return 'Killed'; }
        if ((m = /^clear (\S+) (\S+) 0$/.exec(c))) { const p = w.packs[m[1]] || {}, k = m[2].replace(/^#?minecraft:/, ''); const n = m[2][0] === '#' ? Object.keys(p).filter((x) => `${x.replace(/^.*_/, '')}s` === k).reduce((a, x) => a + p[x], 0) : p[k] || 0; return n ? `Found ${n} matching item(s) on player ${m[1]}` : 'No items were found'; }
        if ((m = /^data get entity (\S+) Health$/.exec(c))) return `${m[1]} has the following entity data: 20.0f`;
        if ((m = /^data get entity (\S+) Pos$/.exec(c))) return `${m[1]} has the following entity data: [10.5d, 64.0d, 10.5d]`;
        if (/^data get block/.test(c)) return `the block data: [${Object.entries(chest).map(([i, n], s) => `{count: ${n}, Slot: ${s}b, id: "minecraft:${i}"}`).join(', ')}]`;
        if ((m = /^scoreboard players get (\S+) /.exec(c))) return `${m[1]} has ${w.deaths[m[1]] || 0} [t26valid]`;
        if ((m = /^execute if blocks (-?\d+) (-?\d+) (-?\d+) (-?\d+) (-?\d+) (-?\d+) .* masked$/.exec(c))) {
            const [x, y, z, X, Y, Z] = m.slice(1).map(Number);
            for (let a = x; a <= X; a++) for (let b = y; b <= Y; b++) for (let d = z; d <= Z; d++) if (w.cells.has(`${a} ${b} ${d}`)) return 'Test failed';
            return 'Test passed, count: 1';
        }
        if ((m = /^execute if block (-?\d+ -?\d+ -?\d+) minecraft:(\w+)/.exec(c))) return (w.cells.get(m[1]) || 'air') === m[2] ? 'Test passed' : 'Test failed';
        return '';
    };
    return w;
}
/** One watched run: `during(w, svc, S, clock)` is what happens in it. Returns the watch. */
async function run({ test: t = 'pit_f', subject = 'work', kit = [['diamond_pickaxe', 1]], during, log = null, deathLog = null }) {
    const w = world({ packs: { Pit1: { diamond_pickaxe: 1 }, Pit2: { diamond_pickaxe: 1 } } }), S = { cmd: w.cmd }, clock = { t: 0, now: () => clock.t, sleep: async (ms) => { clock.t += ms; } };
    const on = {}, svc = { status: () => ({ bots: ['Pit1', 'Pit2'].map((name) => ({ name, state: 'online' })) }), on: (k, f) => { on[k] = f; }, off: (k) => { delete on[k]; }, emit: (k, e) => on[k] && on[k](e) };
    const f = path.join(TMP, `deaths-${Math.random()}`); fs.writeFileSync(f, '');
    const W = new V.Watch({ S, svc, names: ['Pit1', 'Pit2'], test: t, subject, clock, sim: true, deathLog: deathLog === false ? null : f });
    W.lines = await quiet(async () => {
        await W.start({ bots: Object.fromEntries(['Pit1', 'Pit2'].map((n) => [n, { at: { x: 10, y: 64, z: 10 }, kit }])) });
        clock.t += 6 * 60000; if (during) await during(w, svc, S, clock, W); if (log) { fs.writeFileSync(f, log + '\n'); w.deaths.Pit2 = 1; }
        await W.end();
        for (const n of ['Pit1', 'Pit2']) svc.emit('event', { msg: `bot ${n} disconnected` });          // the teardown of every run: no disturbance
    });
    return W;
}

// ---- the verdict ----
test('a mob kill is INVALID and gives no rate', async () => {
    for (const log of [SIM('was slain by Zombie'), REAL('was shot by Skeleton'), REAL('hit the ground too hard whilst trying to escape Skeleton')]) {
        const W = await run({ log });
        assert.strictEqual(W.v.valid, false); assert.match(W.v.why, /^death_mob/);
        assert.match(W.lines.at(-1), /^\[validity\] INVALID death_mob .* bot=Pit2 at=6\.0$/);
        const r = { ...V.fields(W.v), trials: [{ ok: true }, { ok: false }] };
        assert.strictEqual(V.rateOf([r]).rate, null);
        assert.deepStrictEqual(V.rateOf([r, { valid: true, trials: [{ ok: true }] }]), { k: 1, n: 1, invalid: 1, rate: 1 });
        assert.strictEqual(V.benchRate({ ...JUDGED, verdict: W.v }).rate, null);
    }
});
test('a lost tool is INVALID, a replaced one is not', async () => {
    const W = await run({ during: async (w) => { delete w.packs.Pit1.diamond_pickaxe; } });
    assert.strictEqual(W.v.valid, false); assert.strictEqual(W.v.why, 'lost_tool diamond_pickaxe'); assert.strictEqual(W.v.bot, 'Pit1');
    const R = await run({ during: async (w) => { w.packs.Pit1 = { iron_pickaxe: 1 }; } });
    assert.strictEqual(R.v.valid, true);
});
test('a clean run is VALID, with the rate from server cells', async () => {
    const W = await run({});
    assert.strictEqual(W.v.valid, true); assert.strictEqual(W.lines.at(-1), '[validity] VALID');
    const b = V.benchRate({ ...JUDGED, verdict: W.v });
    assert.strictEqual(b.valid, true); assert.strictEqual(b.right_server, 5); assert.strictEqual(b.wrong_server, 1); assert.strictEqual(b.right_start, 1);
    assert.strictEqual(b.rate, (5 - 1) / (2 * 2)); assert.strictEqual(b.steady, (4 - 1) / (2 * 1));          // not the builder's 900 clicks
});
test('a fall into the own pit is a FAIL, not INVALID', async () => {
    for (const log of [SIM('hit the ground too hard'), REAL('fell from a high place'), REAL('tried to swim in lava')]) {
        const W = await run({ log });
        assert.strictEqual(W.v.valid, true); assert.strictEqual(W.ownDeath('Pit2'), true); assert.strictEqual(W.ownDeath('Pit1'), false);
    }
    assert.strictEqual(V.verdict([{ kind: 'death', at: 1, msg: 'P tried to swim in lava' }], { test: 'place_a' }).valid, false);          // a bridge has no lava of its own
});
test('other disturbances; what is no disturbance', async () => {
    assert.match((await run({ during: async (w, svc) => svc.emit('event', { msg: 'bot Pit1 disconnected' }) })).v.why, /^disconnect/);
    assert.match((await run({ during: async (w, svc) => svc.emit('event', { msg: 'bot host exited 101' }) })).v.why, /^host_crash/);
    assert.match((await run({ during: async (w, svc, S) => S.cmd('fill 0 0 0 1 1 1 air') })).v.why, /^world_edit fill/);
    assert.strictEqual((await run({ during: async (w, svc, S) => { await S.cmd('clear Pit1 minecraft:dirt 0'); await S.cmd('effect give @e[type=minecraft:zombie] minecraft:luck 1'); } })).v.valid, true);
    assert.match((await run({ during: async (w) => { w.deaths.Pit1 = 1; }, deathLog: false })).v.why, /^death_unknown/);          // no message: not taken for its own work
    for (const kind of ['wall_cap', 'out_of_memory', 'host_stall', 'no_stock', 'precondition']) assert.strictEqual(V.verdict([{ kind, at: 1 }], { test: 'build_t' }).valid, false, kind);
    assert.strictEqual(V.verdict([{ kind: 'death', at: 1, msg: 'M was slain by Zombie' }], { test: 'move_a', subject: 'survival' }).valid, true);
    assert.deepStrictEqual(V.neverStocked({ 'parked: missing_item rail': 3, 'parked: missing_item stone': 1 }, new Set(['stone']), new Set(['rail', 'stone'])), [{ kind: 'no_stock', what: 'rail' }]);
});
test('preconditions are set and read back; one that did not take stops the test', async () => {
    const sleep = async () => {}, w = world({ mobs: ['skeleton'] }), got = await V.preconditions({ cmd: w.cmd }, [], { sleep });
    assert.strictEqual(got.difficulty, 'peaceful'); assert.strictEqual(got.removed, 1); assert.strictEqual(w.time, V.DAYTIME); assert.strictEqual(got.keep_inventory, 'true');
    for (const refuse of ['difficulty', 'do_mob_spawning', 'keep_inventory', 'do_weather_cycle', 'kill']) await assert.rejects(V.preconditions({ cmd: world({ refuse, mobs: ['skeleton'] }).cmd }, [], { sleep }), (e) => e.code === 2, refuse);
    const s = world(); await V.preconditions({ cmd: s.cmd }, [], { subject: 'survival' }); assert.strictEqual(s.diff, 'normal');
    const S = { cmd: world({ packs: { B: { diamond_pickaxe: 1 } }, chest: { stone: 64 } }).cmd }, at = { x: 10, y: 64, z: 10 };
    await V.checkStart(S, { bots: { B: { at, kit: [['diamond_pickaxe', 1]] } }, chests: [{ x: 0, y: 0, z: 0, items: { stone: 64 } }] });
    await assert.rejects(V.checkStart(S, { bots: { B: { kit: [['diamond_pickaxe', 2]] } } }), /has 1 of 2/);
    await assert.rejects(V.checkStart(S, { bots: { B: { at: { x: 90, z: 10 } } } }), /not at its start/);
    await assert.rejects(V.checkStart(S, { bots: { B: {} }, online: () => false }), /not online/);
    await assert.rejects(V.checkStart(S, { chests: [{ x: 0, y: 0, z: 0, items: { stone: 65 } }] }), /holds 64 of 65/);
});

// ---- the server's judge ----
const judged = (right, n = 6) => { const map = new Uint8Array(n + 2); for (let i = 0; i < n; i++) map[i] = i < right ? 1 : 2; return { map, solid: { total: n, right, wrong: n - right }, airWrong: 0 }; };
const JUDGED = { start: judged(1), end: judged(5), bots: 2, gameMs: 120000, first: { gameMs: 60000, placed: 1 } };
test('the bench gives no rate without a verdict, a judge or (mode place) a clear site', () => {
    const v = { valid: true };
    assert.strictEqual(V.benchRate(JUDGED).why, 'no_verdict');
    assert.strictEqual(V.benchRate({ ...JUDGED, verdict: v, end: null }).why, 'not_judged');
    assert.strictEqual(V.benchRate({ ...JUDGED, verdict: v, start: null }).why, 'no_start_count');
    assert.strictEqual(V.benchRate({ ...JUDGED, verdict: v, mode: 'place', start: { ...JUDGED.start, airWrong: 1 } }).why, 'site_not_clear');
});
test('the judge counts the cells the server holds; empty boxes in one command; a sample above the limit', async () => {
    const sx = 40, sy = 20, sz = 40, n = sx * sy * sz, box = { x: 100, y: 0, z: -50, sx, sy, sz }, AIR = { name: 'air', props: {} }, STONE = { name: 'stone', props: {} };
    const solid = (i) => i < sx * sz;          // the lowest layer
    const target = { box, n, pistons: [], stateOf: (i) => (solid(i) ? STONE : AIR), idx: (x, y, z) => (y * sz + z) * sx + x, inside: () => true, cell: (i) => ({ x: box.x + (i % sx), y: box.y + Math.floor(i / (sx * sz)), z: box.z + (Math.floor(i / sx) % sz) }) };
    const cells = new Map(); for (let i = 0; i < 800; i++) { const c = target.cell(i); cells.set(`${c.x} ${c.y} ${c.z}`, 'stone'); }
    cells.set('105 9 -45', 'dirt');          // a block left behind
    const a = world({ cells }), b = world({ cells });
    const plain = await J.judgeLoaded(a, target), sky = await J.judgeLoaded(b, target, { sky: true });
    for (const r of [plain, sky]) { assert.deepStrictEqual(r.solid, { total: 1600, right: 800, wrong: 800 }); assert.strictEqual(r.airWrong, 1); assert.strictEqual(r.checked, n); }
    assert.deepStrictEqual(plain.map, sky.map); assert.ok(b.sent < a.sent / 5, `${b.sent} of ${a.sent} commands`);
    const s = await J.judgeLoaded(world({ cells }), target, { maxCells: n / 4 });
    const share = (s.solid.right + s.solid.wrong) / s.solid.total; assert.ok(share > 0.15 && share < 0.35, `share ${share}`); assert.strictEqual(s.solid.total, 1600);
});

// ---- the readers (Python) ----
const write = (f, s) => { fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, s); };
test('sweep.py: invalid lines are in no rate and make the sweep incomplete', async () => {
    const mob = V.fields((await run({ log: SIM('was slain by Zombie') })).v), tool = V.fields((await run({ during: async (w) => { delete w.packs.Pit1.diamond_pickaxe; } })).v), ok = V.fields((await run({})).v);
    const own = V.fields((await run({ log: SIM('hit the ground too hard') })).v);
    const sweep = (name, rs) => {
        const d = path.join(TMP, name); write(path.join(d, 'lines.txt'), rs.map((_, i) => `p${i} pit_f.js ${i} 0,0 30 any`).join('\n') + '\n'); write(path.join(d, 'pc.state'), 'ok');
        rs.forEach((r, i) => { const l = path.join(d, 'lines', `p${i}`); write(path.join(l, 'status'), 'rc=0 wall_s=60 cap_s=1800'); write(path.join(l, 'host'), 'vps'); write(path.join(l, 'log'), ''); if (r) write(path.join(l, 'out/sweep/r.json'), JSON.stringify({ test: 'pit_f', ...r })); });
        return execFileSync('python3', ['-I', path.join(ROOT, 'scripts/sim/sweep.py'), 'report', d], { encoding: 'utf8' });
    };
    const P = [{ bot: 'Pit1', ok: true }, { bot: 'Pit2', ok: true }], F = [{ bot: 'Pit1', ok: true }, { bot: 'Pit2', ok: false, detail: { deaths: 1 } }];
    const t = sweep('mixed', [{ ...ok, trials: P }, { ...own, trials: F }, { ...mob, trials: F }, { ...tool, trials: F }, null]);
    assert.match(t, /== pit_f: 3\/4 trials passed \(75 %.*5 lines, 2 valid, 3 INVALID \(1 without result\)/);
    assert.match(t, /INVALID +1 +death_mob \(Pit2 was slain by Zombie\) +\[p2\]/); assert.match(t, /INVALID +1 +lost_tool diamond_pickaxe +\[p3\]/);
    assert.match(t, /\nSWEEP-INCOMPLETE results=4 valid=2 invalid=3 /);
    assert.match(sweep('mobs', [{ ...mob, trials: F }]), /== pit_f: no rate \(no valid line\)/);
    assert.match(sweep('clean', [{ ...ok, trials: P }, { ...own, trials: F }]), /== pit_f: 3\/4[^]*\nSWEEP-OK results=2 valid=2 invalid=0 /);
}, true);

const SH = fs.readFileSync(path.join(ROOT, 'scripts/sim/msbench.sh'), 'utf8'), BLOCK = /<<'PY'\n([^]*?)\nPY\n/.exec(SH)[1];
const PROGRESS = (ms, placed) => `[progress 0] right ${placed}/6 x gameMs ${ms} stats {"placed":${placed}} time {"walk":10,"place":5} temps {"placed":2} projected 99`;
/** msbench.sh's own reader on a log: {code, out}. */
function msbench(lines, { rc = 0, mode = 'supply' } = {}) {
    const f = path.join(TMP, 'bench.log'); fs.writeFileSync(f, lines.join('\n') + '\n');
    const r = spawnSync('python3', ['-I', '-', f, '2', '2', '120', String(rc), 'rid', mode], { input: BLOCK, encoding: 'utf8' });
    return { code: r.status, out: r.stdout.trim(), err: r.stderr };
}
const benchLog = (W, b) => [PROGRESS(60000, 1), PROGRESS(120000, 900), V.line(W.v), `[bench] ${JSON.stringify(b)}`, 'bot Pit1 disconnected'];
test('msbench: the rate is the server\'s, an invalid run has none', async () => {
    const good = await run({ test: 'build_t' }), c = msbench(benchLog(good, V.benchRate({ ...JUDGED, verdict: good.v })));
    assert.strictEqual(c.code, 0, c.err); assert.match(c.out, /^MSBENCH bots=2 game_min=2\.0 placed=900 .* rate=1\.00 .* steady=1\.50 .* right_server=5 wrong_server=1 right_start=1 judged_share=1\.000 valid=yes mode=supply/);
    const mob = await run({ test: 'build_t', log: SIM('was slain by Zombie') }), m = msbench(benchLog(mob, V.benchRate({ ...JUDGED, verdict: mob.v })));
    assert.strictEqual(m.code, 5); assert.match(m.out, / rate=none .* steady=none .* valid=no why=death_mob\S* mode=supply/);
    const tool = await run({ test: 'build_t', during: async (w) => { delete w.packs.Pit1.diamond_pickaxe; } }), t = msbench(benchLog(tool, V.benchRate({ ...JUDGED, verdict: tool.v })));
    assert.strictEqual(t.code, 5); assert.match(t.out, / rate=none .* valid=no why=lost_tool_diamond_pickaxe:Pit1@6\.0min /);
    const j = msbench(benchLog(good, V.benchRate({ ...JUDGED, end: null, verdict: good.v }))); assert.strictEqual(j.code, 5); assert.match(j.out, / rate=none .* why=not_judged /);          // JUDGE=0
    const old = msbench([PROGRESS(120000, 900)]); assert.strictEqual(old.code, 5); assert.match(old.out, / rate=none .* why=no_verdict /);
    assert.match(msbench([PROGRESS(60000, 1)], { rc: 124 }).out, / state=capped .* why=wall_cap /); assert.match(msbench(['FATAL ERROR: heap out of memory'], { rc: 134 }).out, / rate=none .* why=out_of_memory /);
}, true);
test('msbench-set --compare refuses invalid lines, lines without a verdict and two modes', () => {
    const HEAD = /^TSVHEAD=\$'(.*)'$/m.exec(fs.readFileSync(path.join(ROOT, 'scripts/sim/msbench-set.sh'), 'utf8'))[1].split('\\t');
    const set = (l, o) => { const row = { region: 'R1', bots: 4, rate: '2.00', steady: '2.50', startup_s: 60, state: 'done', exit: 0, valid: 'yes', why: '', mode: 'supply', ...o }; write(path.join(TMP, 't26/out/msbench-set', l, 'summary.tsv'), `${HEAD.join('\t')}\n${HEAD.map((h) => row[h] ?? '').join('\t')}\n`); };
    set('a', {}); set('b', { rate: '3.00' }); set('bad', { rate: 'none', valid: 'no', why: 'death_mob' }); set('old', { valid: '', mode: '' }); set('place', { mode: 'place' });
    const cmp = (x, y) => spawnSync('bash', [path.join(ROOT, 'scripts/sim/msbench-set.sh'), '--compare', x, y], { env: { ...process.env, AIP_DATA: TMP }, encoding: 'utf8' });
    const ok = cmp('a', 'b'); assert.strictEqual(ok.status, 0, ok.stderr); assert.match(ok.stdout, /R1 +4 .*1\.50x/);
    for (const [x, y, re] of [['a', 'bad', /bad R1 x 4: INVALID death_mob/], ['bad', 'b', /refused/], ['a', 'old', /builder's own count/], ['a', 'place', /modes differ/]]) { const r = cmp(x, y); assert.strictEqual(r.status, 3, `${x} ${y}`); assert.match(r.stderr, re); assert.strictEqual(r.stdout, ''); }
}, true);

(async () => {
    for (const [name, f, py] of cases) { if (py && !PY) { skipped.push(name); console.log(`SKIP ${name} (no python3 here)`); continue; } await f(); ran++; console.log(`ok   ${name}`); }
    console.log(`test_t26_validity_pure: ${ran} of ${cases.length} cases passed${skipped.length ? `, ${skipped.length} SKIPPED: no python3 (run them where it is: the VPS's playwright image, GitHub CI)` : ''}`);
})().catch((e) => { console.error(e); process.exit(1); });
