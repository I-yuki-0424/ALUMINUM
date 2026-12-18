'use strict';
// When a T26 measurement counts (TASK-20261215-100, CLAUDE.md "Measurement validity"): recorded logs and results through the verdict (scripts/t26/validity.js), the server's judge (judge.js),
// the RESULT line and exit code of a run (validity.js result; fixtures: tests/fixtures/verdict/), and the readers of scripts/sim/sweep.py, msbench.sh and msbench-set.sh --compare. The readers are Python: without python3 (node:20-slim) their cases are SKIPPED, and the last line says so.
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
        if ((m = /^execute if block (-?\d+ -?\d+ -?\d+) minecraft:(\w+)(\[.*\])?$/.exec(c))) { const held = w.cells.get(m[1]) || 'air'; return held.split('[')[0] === m[2] && (!m[3] || held === m[2] + m[3]) ? 'Test passed' : 'Test failed'; }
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
    assert.deepStrictEqual(V.stockLacks(new Map([['stone', 5], ['rail', 2], ['lever', 1]]), new Map([['stone', 6], ['rail', 1]])), [['rail', 1, 2], ['lever', 0, 1]]);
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

// ---- the RESULT line and the exit code (TASK-20261216-101) ----
/** A row of cells on a flat site through the real judge: [[want ('name' or 'name[facing=south]'), what the world holds, how many]]. */
async function judgedRow(rows, { before = () => null } = {}) {
    const state = (s) => { const m = /^(\w+)(?:\[(\w+)=(\w+)\])?$/.exec(s); return { name: m[1], props: m[2] ? { [m[2]]: m[3] } : {} }; };
    const want = [], cells = new Map(); for (const [w, h, n] of rows) for (let i = 0; i < n; i++) { if (h !== 'air') cells.set(`${want.length} 0 0`, h); want.push(state(w)); }
    const box = { x: 0, y: 0, z: 0, sx: want.length, sy: 1, sz: 1 }, target = { box, n: want.length, pistons: [], stateOf: (i) => want[i], idx: (x) => x, inside: () => true, cell: (i) => ({ x: i, y: 0, z: 0 }) };
    const r = await J.judgeLoaded(world({ cells }), target);
    return { r, cells: V.breakdown(r.bad, (i) => (cells.get(`${i} 0 0`) || 'air').split('[')[0], before) };
}
/** The containers of a fake blueprint against a fake server: `wrong` of `n` hold nothing. */
async function judgedContainers(n, wrong, o = {}) {
    const bp = { blocks: Array.from({ length: n }, (_, i) => ({ x: i, y: 0, z: 0, nbt: { Items: [{ Slot: 0, id: 'minecraft:white_shulker_box', count: 1 }] } })) };
    const S = { cmd: async (c) => { const x = Number(/^data get block (-?\d+)/.exec(c)[1]); return x < wrong ? 'the block data: []' : 'the block data: [{Slot: 0b, count: 1, id: "minecraft:white_shulker_box"}]'; } };
    return J.judgeContainers(S, bp, { x: 0, y: 0, z: 0 }, o);
}
const containers = (c) => ({ wrong: c.wrong.length, checked: c.checked, total: c.total });
const FIXTURE = (f) => fs.readFileSync(path.join(__dirname, 'fixtures/verdict', f), 'utf8').trim().split('\n');
/** A fixture run's wrong cells rebuilt from its own judge lines, then judged again: every wrong cell as recorded, the rest right. */
async function fromFixture(f) {
    const L = FIXTURE(f), find = (re) => L.map((l) => re.exec(l)).find(Boolean);
    const checked = Number(find(/^\[judge\] (\d+) cells checked/)[1]), has = JSON.parse(find(/^\[judge\] wrong cells by what they hold: (.*)$/)[1]), c = find(/^\[judge\] contents: (\d+) containers checked; WRONG (\d+)/);
    const rows = has.map(([k, n]) => { const [w, h] = k.split(' <- '); return w === h ? [`${w}[facing=south]`, `${h}[facing=north]`, n] : [w, h, n]; });
    rows.push(['stone', 'stone', checked - has.reduce((a, [, n]) => a + n, 0)]);
    const j = await judgedRow(rows), cj = await judgedContainers(Number(c[1]), Number(c[2]));
    assert.strictEqual(j.r.counts.wrong, Number(find(/cells checked; WRONG (\d+)/)[1]));
    return { lines: L, cells: j.cells, containers: containers(cj) };
}
// end: the end state as the line has it (TASK-20261218-102); by default the one the validity and the progress give
const ENDS = { complete: 'finished', timeout: 'time_up', stalled: 'stalled end_why=no_progress', crashed: 'crashed end_why=error' };
const RESULT = (validity, progress, correct, counts, containersWrong, judged, more = '', end = validity.startsWith('INVALID') ? 'invalid' : ENDS[progress]) => `RESULT validity=${validity} progress=${progress} correct=${correct} wrong=${counts[0]} unbuilt=${counts[1]} misplaced=${counts[2]} extra=${counts[3]} containers_wrong=${containersWrong} judged=${judged} end=${end}${more}`;
const verdictOf = (o) => { const r = V.result(o); return [r.line, r.code]; };
test('result: complete and correct is exit 0', async () => {
    const { cells } = await judgedRow([['stone', 'stone', 5], ['air', 'air', 3], ['chest[facing=south]', 'chest[facing=south]', 2]]);
    assert.deepStrictEqual(verdictOf({ valid: true, state: 'finished', cells, containers: containers(await judgedContainers(2, 0)), hasContainers: true }),
        [RESULT('VALID', 'complete', 'yes', [0, 0, 0, 0], '0/2', 'cells+contents'), 0]);
});
test('result: the two runs with 126 wrong cells are exit 3, the wrong cells by kind', async () => {
    const a = await fromFixture('bench-a.txt'), b = await fromFixture('bench-b.txt');
    assert.deepStrictEqual(verdictOf({ valid: true, state: 'timeout', cells: a.cells, containers: a.containers, hasContainers: true }),
        [RESULT('VALID', 'timeout', 'no', [126, 116, 2, 8], '4/8', 'cells+contents'), 3]);
    assert.deepStrictEqual(verdictOf({ valid: true, state: 'stalled', cells: b.cells, containers: b.containers, hasContainers: true }),
        [RESULT('VALID', 'stalled', 'no', [126, 100, 3, 23], '26/26', 'cells+contents'), 4]);
    assert.deepStrictEqual(verdictOf({ valid: true, state: 'finished', cells: a.cells, containers: a.containers, hasContainers: true }),          // a job that ends by itself is not thereby correct
        [RESULT('VALID', 'complete', 'no', [126, 116, 2, 8], '4/8', 'cells+contents'), 3]);
});
test('result: unbuilt is what was there before, on natural terrain too', async () => {
    const before = (i) => (i < 2 ? 'dirt' : null);
    const { cells } = await judgedRow([['stone', 'dirt', 2], ['stone', 'dirt', 1], ['stone', 'air', 1], ['air', 'dirt', 1]], { before });
    assert.deepStrictEqual(cells, { wrong: 5, unbuilt: 3, misplaced: 1, extra: 1, unread: 0 });
    assert.deepStrictEqual(V.breakdown(Uint8Array.from([2]), () => null), { wrong: 1, unbuilt: 0, misplaced: 1, extra: 0, unread: 1 });
});
test('result: time up is not complete, whatever stands there', async () => {
    const { cells } = await judgedRow([['stone', 'stone', 5]]);
    assert.deepStrictEqual(verdictOf({ valid: true, state: 'timeout', cells }), [RESULT('VALID', 'timeout', 'yes', [0, 0, 0, 0], '-/-', 'cells'), 3]);
    for (const [state, progress] of [['below', 'below'], ['incomplete', 'incomplete'], ['cancelled', 'incomplete'], ['error', 'crashed']]) assert.strictEqual(V.result({ valid: true, state, cells }).progress, progress);
});
test('end state: a closed set, every state of a run mapped, unknown ones never pass (TASK-20261218-102)', async () => {
    assert.deepStrictEqual(V.END, ['finished', 'time_up', 'stalled', 'invalid', 'crashed', 'hung']);
    for (const [state, end] of [['finished', 'finished'], ['timeout', 'time_up'], ['time_up', 'time_up'], ['control', 'time_up'], ['stalled', 'stalled'], ['below', 'stalled'], ['incomplete', 'stalled'],
        ['cancelled', 'stalled'], ['error', 'crashed'], ['crashed', 'crashed'], ['ended', 'crashed'], ['capped', 'hung'], ['hung', 'hung'], ['none', 'crashed'], ['running', 'crashed'], ['', 'crashed']]) {
        assert.strictEqual(V.endOf(state).end, end, state); assert.ok(V.END.includes(V.endOf(state, false).end));
    }
    assert.strictEqual(V.endOf('running').why, 'unknown_state_running');
    // precedence: an invalid measurement is `invalid`, but a crash or a hang stays what it is
    assert.deepStrictEqual([V.endOf('finished', false).end, V.endOf('timeout', false).end, V.endOf('stalled', false).end, V.endOf('error', false).end, V.endOf('capped', false).end], ['invalid', 'invalid', 'invalid', 'crashed', 'hung']);
});
test('end state: each end has its line and its exit code; only finished and time_up are 0 or 3', async () => {
    const { cells } = await judgedRow([['stone', 'stone', 5]]), r = (o) => V.result({ valid: true, cells, ...o });
    const rows = [[{ state: 'finished' }, 'finished', null, 0], [{ state: 'timeout' }, 'time_up', null, 3],
        [{ state: 'stalled', endWhy: 'stalled: placed 900 unchanged for 5.0 game min' }, 'stalled', 'stalled:_placed_900_unchanged_for_5.0_game_min', 4],
        [{ state: 'incomplete' }, 'stalled', 'job_incomplete', 4], [{ state: 'below' }, 'stalled', 'job_below', 4],
        [{ state: 'finished', valid: false, why: 'death_mob' }, 'invalid', null, 5],
        [{ state: 'error', endWhy: 'error host gone' }, 'crashed', 'error_host_gone', 6], [{ state: 'crashed', valid: false, why: 'crash x', endWhy: 'harness x' }, 'crashed', 'harness_x', 6],
        [{ state: 'hung' }, 'hung', 'job_hung', 7], [{ state: 'nonsense' }, 'crashed', 'unknown_state_nonsense', 6]];
    for (const [o, end, why, code] of rows) {
        const x = r(o);
        assert.deepStrictEqual([x.end, x.endWhy, x.code], [end, why, code], JSON.stringify(o));
        assert.match(x.line, new RegExp(` judged=cells end=${end}${why ? ` end_why=${why.replace(/[.()+]/g, '\\$&')}` : ''}( |$)`));
        if (end !== 'finished' && end !== 'time_up') assert.ok(x.code !== 0 && x.code !== 3, end);
    }
    // the build_t.js exit code is FINAL.code: a silent early end (no state, a job that gave up) cannot pass as a measurement
    assert.notStrictEqual(r({ state: undefined }).code, 3);
});
test('result: an invalid run is exit 5', async () => {
    const W = await run({ test: 'build_t', log: SIM('was slain by Zombie') }), { cells } = await judgedRow([['stone', 'stone', 5]]);
    assert.deepStrictEqual(verdictOf({ valid: false, why: W.v.why, bot: W.v.bot, at: W.v.at, state: 'finished', cells }),
        [RESULT('INVALID:death_mob_(Pit2_was_slain_by_Zombie):Pit2@6.0min', 'complete', 'yes', [0, 0, 0, 0], '-/-', 'cells'), 5]);
});
test('result: what was not judged is unjudged, never correct', async () => {
    const { cells } = await judgedRow([['stone', 'stone', 5]]);
    assert.deepStrictEqual(verdictOf({ valid: true, state: 'finished' }), [RESULT('VALID', 'complete', 'unjudged', ['-', '-', '-', '-'], '-/-', 'none'), 3]);
    assert.deepStrictEqual(verdictOf({ valid: true, state: 'finished', cells, hasContainers: true }), [RESULT('VALID', 'complete', 'unjudged', [0, 0, 0, 0], '-/-', 'cells'), 3]);
    // containers asked for longer than the budget: a share of them, printed
    let ms = 0; const some = await judgedContainers(200, 0, { budgetMs: 1000, wall: () => (ms += 600) });
    assert.deepStrictEqual([some.total, some.checked, some.wrong.length], [200, 128, 0]);
    assert.deepStrictEqual(verdictOf({ valid: true, state: 'finished', cells, containers: containers(some), hasContainers: true }), [RESULT('VALID', 'complete', 'unjudged', [0, 0, 0, 0], '0/128', 'cells+contents', ' containers_share=0.640'), 3]);
    assert.deepStrictEqual(verdictOf({ valid: true, state: 'finished', cells, ownDeaths: 1 }), [RESULT('VALID', 'complete', 'yes', [0, 0, 0, 0], '-/-', 'cells', ' own_deaths=1'), 3]);
});
test('a container with a stack it should not have, or a renamed one missing its name, is wrong', async () => {
    const bp = { blocks: [{ x: 0, y: 0, z: 0, nbt: { Items: [{ Slot: 0, id: 'minecraft:stone', count: 2 }] } }, { x: 1, y: 0, z: 0, nbt: { Items: [{ Slot: 0, id: 'minecraft:stone', count: 1, components: { 'minecraft:custom_name': '"f"' } }] } }] };
    const S = { cmd: async (c) => (/block 0 /.test(c) ? '[{Slot: 0b, count: 2, id: "minecraft:stone"}, {Slot: 3b, count: 1, id: "minecraft:dirt"}]' : '[{Slot: 0b, count: 1, id: "minecraft:stone"}]') };
    const r = await J.judgeContainers(S, bp, { x: 0, y: 0, z: 0 });
    assert.strictEqual(r.wrong.length, 2); assert.deepStrictEqual([r.stacks.right, r.stacks.total, r.stacks.renamed, r.stacks.renamedRight], [1, 2, 1, 0]);
});
test('a wrong container is not placed, another block, empty or wrongly filled; renamed stacks apart', async () => {
    const it = (id, name) => ({ Slot: 0, id: `minecraft:${id}`, count: 1, ...(name ? { components: { 'minecraft:custom_name': `"${name}"` } } : {}) });
    const bp = { palette: [{ name: 'minecraft:hopper' }], blocks: [it('stone'), it('stone'), it('stone'), it('stone'), it('stone', 'f'), it('stone')].map((i, x) => ({ x, y: 0, z: 0, s: 0, nbt: { Items: [i] } })) };
    const holds = ['air', 'dirt', 'hopper', 'hopper', 'hopper', 'hopper'], none = 'The target block is not a block entity';
    const items = [none, none, '[]', '[{Slot: 0b, count: 2, id: "minecraft:stone"}]', '[]', '[{Slot: 0b, count: 1, id: "minecraft:stone"}]'];
    const S = { cmd: async (c) => { const x = Number(/block (\d+)/.exec(c)[1]); return /^data/.test(c) ? items[x] : c.endsWith(`minecraft:${holds[x]}`) ? 'Test passed' : 'Test failed'; } };
    const r = await J.judgeContainers(S, bp, { x: 0, y: 0, z: 0 });
    assert.deepStrictEqual(r.kinds, { not_placed: 1, wrong_block: 1, empty: 2, wrong_items: 1, short: 0, foreign: 0, surplus: 1, mixed: 0, slots: 0, named: 1 });
    const c = { wrong: r.wrong.length, checked: r.checked, total: r.total, kinds: r.kinds }, { cells } = await judgedRow([['stone', 'stone', 5]]);
    assert.ok(V.result({ valid: true, state: 'finished', cells, containers: c, hasContainers: true }).line.endsWith(' containers=not_placed:1,wrong_block:1,empty:2,wrong_items:1,short:0,foreign:0,surplus:1,mixed:0,slots:0,named:1'));
});
test('wrongly filled containers: short, foreign, surplus, mixed or slots only, each with its item diff', async () => {
    const st = (slot, id, count, name) => ({ Slot: slot, id: `minecraft:${id}`, count, ...(name ? { components: { 'minecraft:custom_name': `"${name}"` } } : {}) });
    const srvSt = (slot, id, count, name) => `{Slot: ${slot}b, count: ${count}, id: "minecraft:${id}"${name ? `, components: {"minecraft:custom_name": '"${name}"'}` : ''}}`;
    // goal of every hopper: 64 glass in slot 0, one shears in slots 1 and 2 (the lower hopper of CI-build's filters)
    const goal = [st(0, 'white_stained_glass', 64), st(1, 'shears', 1), st(2, 'shears', 1)];
    const cases = [
        ['short', [srvSt(0, 'white_stained_glass', 1)]],                                                                                       // a partial fill
        ['foreign', [srvSt(0, 'barrier', 5)]],                                                                                                // barriers pushed down by the filter above
        ['foreign', [srvSt(0, 'white_stained_glass', 64), srvSt(1, 'shears', 1), srvSt(2, 'shears', 1), srvSt(3, 'dirt', 3)]],               // all of the goal and something else
        ['surplus', [srvSt(0, 'white_stained_glass', 64), srvSt(1, 'shears', 1), srvSt(2, 'shears', 1), srvSt(3, 'shears', 1)]],
        ['mixed', [srvSt(0, 'white_stained_glass', 10), srvSt(1, 'shears', 1), srvSt(2, 'shears', 1), srvSt(3, 'shears', 1)]],
        ['slots', [srvSt(0, 'shears', 1), srvSt(1, 'white_stained_glass', 64), srvSt(2, 'shears', 1)]],
    ];
    const bp = { palette: [{ name: 'minecraft:hopper' }], blocks: cases.map((_, x) => ({ x, y: 0, z: 0, s: 0, nbt: { Items: goal } })) };
    const S = { cmd: async (c) => { const x = Number(/block (\d+)/.exec(c)[1]); return /^data/.test(c) ? `[${cases[x][1].join(', ')}]` : 'Test passed'; } };
    const r = await J.judgeContainers(S, bp, { x: 0, y: 0, z: 0 });
    assert.deepStrictEqual(r.kinds, { not_placed: 0, wrong_block: 0, empty: 0, wrong_items: 6, short: 1, foreign: 2, surplus: 1, mixed: 1, slots: 1, named: 0 });
    const by = Object.fromEntries(r.wrong.map((w) => [w.at, w]));
    assert.deepStrictEqual(cases.map((_, x) => by[`${x},0,0`].class), cases.map((c) => c[0]));
    assert.deepStrictEqual(by['0,0,0'].diff, [['shears', 2, 0], ['white_stained_glass', 64, 1]]);
    assert.deepStrictEqual(by['1,0,0'].diff, [['barrier', 0, 5], ['shears', 2, 0], ['white_stained_glass', 64, 0]]);
    assert.deepStrictEqual(by['2,0,0'].diff, [['dirt', 0, 3]]);
    assert.deepStrictEqual(by['3,0,0'].diff, [['shears', 2, 3]]);
    assert.deepStrictEqual(by['4,0,0'].diff, [['shears', 2, 3], ['white_stained_glass', 64, 10]]);
    assert.deepStrictEqual(by['5,0,0'].diff, []);
    // a renamed stack without its name: every count right, so `slots`, and `named` beside it
    const nb = { palette: [{ name: 'minecraft:hopper' }], blocks: [{ x: 0, y: 0, z: 0, s: 0, nbt: { Items: [st(0, 'sea_pickle', 2, 'D'), st(1, 'stone', 1)] } }] };
    const N = { cmd: async (c) => (/^data/.test(c) ? `[${srvSt(0, 'sea_pickle', 2)}, ${srvSt(1, 'stone', 1)}]` : 'Test passed') };
    const n = await J.judgeContainers(N, nb, { x: 0, y: 0, z: 0 });
    assert.deepStrictEqual([n.kinds.wrong_items, n.kinds.slots, n.kinds.named, n.wrong[0].class, n.wrong[0].named], [1, 1, 1, 'slots', true]);
    // the line: the classes beside wrong_items
    const c = { wrong: r.wrong.length, checked: r.checked, total: r.total, kinds: r.kinds }, { cells } = await judgedRow([['stone', 'stone', 5]]);
    assert.ok(V.result({ valid: true, state: 'finished', cells, containers: c, hasContainers: true }).line.endsWith(' containers=not_placed:0,wrong_block:0,empty:0,wrong_items:6,short:1,foreign:2,surplus:1,mixed:1,slots:1,named:0'));
    // the whole diff as a file when asked
    const f = path.join(TMP, 'contents-diff.json'), w = await J.judgeContainers(S, bp, { x: 0, y: 0, z: 0 }, { diffFile: f });
    assert.deepStrictEqual(JSON.parse(fs.readFileSync(f, 'utf8')).wrong.map((e) => e.class).sort(), w.wrong.map((e) => e.class).sort());
});
test('suite.js exits 0 only for a passed suite, 5 when a world is no measurement', async () => {
    const dir = path.join(TMP, 'suite'), put = (w, o) => write(path.join(dir, `build_t-w${w}.json`), JSON.stringify({ world: w, seed: 's', passed: 0, trials: [{ bot: 'x', ok: true }], ...o }));
    const code = () => spawnSync(process.execPath, [path.join(ROOT, 'scripts/t26/suite.js'), dir, 'build_t'], { encoding: 'utf8' }).status;
    for (const w of [1, 2, 3]) put(w, {}); assert.strictEqual(code(), 0);
    put(3, { trials: [{ bot: 'x', ok: false }] }); assert.strictEqual(code(), 1);
    put(3, { valid: false, invalid_why: 'wall_cap' }); assert.strictEqual(code(), 5);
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
/** msbench.sh's own reader on a log: {code, out (the MSBENCH line), last (the output's last line)}. */
function msbench(lines, { rc = 0, mode = 'supply', gameMin = 2 } = {}) {
    const f = path.join(TMP, 'bench.log'); fs.writeFileSync(f, lines.join('\n') + '\n');
    const r = spawnSync('python3', ['-I', '-', f, '2', String(gameMin), '120', String(rc), 'rid', mode], { input: BLOCK, encoding: 'utf8' });
    const out = r.stdout.trim().split('\n');
    return { code: r.status, out: out[0], last: out.at(-1), n: out.length, err: r.stderr };
}
/** What build_t.js prints for a verdict and a judge: the validity line, the bench's numbers, its RESULT line. */
const resultOf = (W, o) => V.result({ valid: W.v.valid, why: W.v.why, bot: W.v.bot, at: W.v.at, state: 'timeout', cells: { wrong: 1, unbuilt: 1, misplaced: 0, extra: 0 }, ...o }).line;
const benchLog = (W, b, o = {}) => [PROGRESS(60000, 1), PROGRESS(120000, 900), V.line(W.v), `[bench] ${JSON.stringify(b)}`, resultOf(W, o), 'bot Pit1 disconnected'];
test('msbench: the rate is the server\'s, an invalid run has none', async () => {
    const good = await run({ test: 'build_t' }), c = msbench(benchLog(good, V.benchRate({ ...JUDGED, verdict: good.v })));
    // a valid speed measurement over its game minutes: the build is not complete: exit 3, the RESULT line last
    assert.strictEqual(c.code, 3, c.err); assert.match(c.out, /^MSBENCH bots=2 game_min=2\.0 placed=900 .* rate=1\.00 .* state=time_up steady=1\.50 .* right_server=5 wrong_server=1 right_start=1 judged_share=1\.000 valid=yes mode=supply/);
    assert.strictEqual(c.n, 2); assert.strictEqual(c.last, RESULT('VALID', 'timeout', 'no', [1, 1, 0, 0], '-/-', 'cells'));
    const mob = await run({ test: 'build_t', log: SIM('was slain by Zombie') }), m = msbench(benchLog(mob, V.benchRate({ ...JUDGED, verdict: mob.v })));
    assert.strictEqual(m.code, 5); assert.match(m.out, / rate=none .* steady=none .* valid=no why=death_mob\S* mode=supply/);
    const tool = await run({ test: 'build_t', during: async (w) => { delete w.packs.Pit1.diamond_pickaxe; } }), t = msbench(benchLog(tool, V.benchRate({ ...JUDGED, verdict: tool.v })));
    assert.strictEqual(t.code, 5); assert.match(t.out, / rate=none .* valid=no why=lost_tool_diamond_pickaxe:Pit1@6\.0min /);
    const j = msbench(benchLog(good, V.benchRate({ ...JUDGED, end: null, verdict: good.v }))); assert.strictEqual(j.code, 5); assert.match(j.out, / rate=none .* why=not_judged /);          // JUDGE=0
    const old = msbench([PROGRESS(120000, 900)]); assert.strictEqual(old.code, 6); assert.match(old.out, / rate=none .* why=no_verdict mode=supply end=crashed end_why=no_verdict$/);
    const cap = msbench([PROGRESS(60000, 1)], { rc: 124 }); assert.match(cap.out, / state=capped .* why=wall_cap mode=supply end=hung end_why=wall_cap/);
    assert.deepStrictEqual([cap.code, cap.last], [7, RESULT('INVALID:wall_cap', 'crashed', 'unjudged', ['-', '-', '-', '-'], '-/-', 'none', '', 'hung end_why=wall_cap')]);
    const oom = msbench(['FATAL ERROR: heap out of memory'], { rc: 134 }); assert.match(oom.out, / rate=none .* why=out_of_memory mode=supply end=crashed end_why=out_of_memory$/); assert.deepStrictEqual([oom.code, oom.last.split(' ')[1]], [6, 'validity=INVALID:out_of_memory']);
    // the reason here is the reason in both lines
    assert.strictEqual(m.last.split(' ')[1], `validity=INVALID:${/ why=(\S+)/.exec(m.out)[1]}`);
    const none = msbench(benchLog(good, V.benchRate({ ...JUDGED, verdict: good.v })).filter((l) => !l.startsWith('RESULT ')));
    assert.strictEqual(none.code, 6); assert.match(none.out, / rate=none .* why=no_result_line mode=supply end=crashed end_why=no_result_line/);
}, true);
test('msbench: complete and correct is exit 0, 126 wrong and unjudged are not', async () => {
    const good = await run({ test: 'build_t' }), bench = V.benchRate({ ...JUDGED, verdict: good.v });
    const done = msbench([...benchLog(good, bench, { state: 'finished', cells: { wrong: 0, unbuilt: 0, misplaced: 0, extra: 0 }, containers: { wrong: 0, checked: 2, total: 2 } }), '[build_ci w0] PASS farm {"state":"finished"}']);
    assert.deepStrictEqual([done.code, done.last], [0, RESULT('VALID', 'complete', 'yes', [0, 0, 0, 0], '0/2', 'cells+contents')], done.err);
    for (const [f, gameMin, state, progress, counts, cw, code] of [['bench-a.txt', 60, 'time_up', 'timeout', [126, 116, 2, 8], '4/8', 3], ['bench-b.txt', 103, 'stalled', 'stalled', [126, 100, 3, 23], '26/26', 4]]) {
        const x = await fromFixture(f), r = msbench([...x.lines, V.line(good.v), `[bench] ${JSON.stringify(bench)}`, resultOf(good, { state: progress, cells: x.cells, containers: x.containers })], { gameMin });
        assert.match(r.out, new RegExp(` state=${state} .* valid=yes `), r.err);
        assert.deepStrictEqual([r.code, r.last], [code, RESULT('VALID', progress, 'no', counts, cw, 'cells+contents')]);
    }
    // JUDGE=cells with containers in the blueprint: a valid rate, correct unknown
    const cells = msbench(benchLog(good, bench, { state: 'finished', cells: { wrong: 0, unbuilt: 0, misplaced: 0, extra: 0 }, hasContainers: true }));
    assert.deepStrictEqual([cells.code, cells.last], [3, RESULT('VALID', 'complete', 'unjudged', [0, 0, 0, 0], '-/-', 'cells')]);
    // JUDGE=0: no judge, no rate
    const zero = msbench(benchLog(good, V.benchRate({ ...JUDGED, end: null, verdict: good.v }), { cells: null }));
    assert.deepStrictEqual([zero.code, zero.last], [5, RESULT('INVALID:not_judged', 'timeout', 'unjudged', ['-', '-', '-', '-'], '-/-', 'none')]);
}, true);
test('msbench-set --compare refuses invalid lines, lines without a verdict and two modes', () => {
    const HEAD = /^TSVHEAD=\$'(.*)'$/m.exec(fs.readFileSync(path.join(ROOT, 'scripts/sim/msbench-set.sh'), 'utf8'))[1].split('\\t');
    const set = (l, o) => { const row = { region: 'R1', bots: 4, rate: '2.00', steady: '2.50', startup_s: 60, state: 'time_up', exit: 0, valid: 'yes', why: '', mode: 'supply', ...o }; write(path.join(TMP, 't26/out/msbench-set', l, 'summary.tsv'), `${HEAD.join('\t')}\n${HEAD.map((h) => row[h] ?? '').join('\t')}\n`); };
    set('a', {}); set('b', { rate: '3.00' }); set('bad', { rate: 'none', valid: 'no', why: 'death_mob' }); set('old', { valid: '', mode: '' }); set('place', { mode: 'place' });
    const cmp = (x, y) => spawnSync('bash', [path.join(ROOT, 'scripts/sim/msbench-set.sh'), '--compare', x, y], { env: { ...process.env, AIP_DATA: TMP }, encoding: 'utf8' });
    const ok = cmp('a', 'b'); assert.strictEqual(ok.status, 0, ok.stderr); assert.match(ok.stdout, /R1 +4 .*1\.50x/);
    for (const [x, y, re] of [['a', 'bad', /bad R1 x 4: INVALID death_mob/], ['bad', 'b', /refused/], ['a', 'old', /builder's own count/], ['a', 'place', /modes differ/]]) { const r = cmp(x, y); assert.strictEqual(r.status, 3, `${x} ${y}`); assert.match(r.stderr, re); assert.strictEqual(r.stdout, ''); }
}, true);

(async () => {
    for (const [name, f, py] of cases) { if (py && !PY) { skipped.push(name); console.log(`SKIP ${name} (no python3 here)`); continue; } await f(); ran++; console.log(`ok   ${name}`); }
    console.log(`test_t26_validity_pure: ${ran} of ${cases.length} cases passed${skipped.length ? `, ${skipped.length} SKIPPED: no python3 (run them where it is: the VPS's playwright image, GitHub CI)` : ''}`);
})().catch((e) => { console.error(e); process.exit(1); });
