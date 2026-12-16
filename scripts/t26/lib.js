'use strict';
// Shared code of the T26 tests (docs/implemented/TEST-WORLDS-T26.md). Test code. Every result is graded from the SERVER (RCON), never from what the bot says.
// The owner's standard (2026-11-14): three or more worlds in parallel, a new random seed every run, only the prerequisite kit given; a rate of 80 % or below is a failure,
// 90 % is WIP, 100 % is a success (each test names its own required rate). One trial = one bot doing its task once.
const fs = require('fs');
const L = require('../real/lib');

const V8 = require('./validity');
const sleep = L.sleep;
// the harness's game clock (scripts/t26/clock.js, docs/proposed/bot-rust/harness-clock.md): `clock.sleep(ms)` for the waits that mean game time (the world and the bots go on),
// `sleep` (wall) for the ones that protect against a hung process or wait for real-time work (a login, chunks sent after a teleport)
const clock = require('./clock').makeClock();
const strip = (s) => String(s).replace(/\x1b\[[0-9;]*m/g, '').replace(/§./g, '');
let CURRENT_DIFFICULTY = null;
let WATCH = null, REPORTER = null, WALL_CAPPED = false;   // this run's validity watch (validity.js) and reporter; a trial cut by the wall guard before its game time
let LAST_REPORT = null;                                    // the last reporter write of this run: the verdict its server replay is kept or deleted by (scripts/t26/replay.js)
const PROFILE = process.env.TW_PROFILE || null;            // the test-world profile (docker/tw/<name>.json): the game version every result is stated with
const WORLD = Number(process.env.T26_WORLD || 0), RUN = process.env.RUN || `r${Date.now().toString(36)}`, CONTROL = process.env.CONTROL || '';

/** Tools (plain diamond; BEST=1 netherite, efficiency 255, unbreakable) and the temporary block of the test worlds (TEMP_BLOCK, pumpkins): src/work/operator/kits.js, shared with the console's helper chests. */
const { toolItems, TEMP_BLOCK } = require('../../src/work/operator/kits');

/** Give the kit: the pack is emptied first, then tools, `blocks` temporary blocks (TEMP_BLOCK: pumpkins), food. */
async function kit(S, name, { blocks = 64, block = TEMP_BLOCK, best = false, food = 32 } = {}) {
    await S.cmd(`clear ${name}`);
    for (const it of toolItems(best)) await S.must(`give ${name} ${it}`);
    for (let n = blocks; n > 0; n -= 64) await S.must(`give ${name} minecraft:${block} ${Math.min(64, n)}`);
    if (food) await S.must(`give ${name} minecraft:cooked_beef ${food}`);
    await S.cmd(`effect clear ${name}`);
}

/** The same kit as [[item, count]] for the start check (validity.js): what `kit` gave must be in the pack. */
const kitOf = ({ blocks = 64, block = TEMP_BLOCK, best = false, food = 32 } = {}) => V8.kitList([...toolItems(best), ...(blocks ? [`minecraft:${block} ${blocks}`] : []), ...(food ? [`minecraft:cooked_beef ${food}`] : [])]);

/** How many of an item a player holds, read by the server (`clear <name> <item> 0` counts without taking). Item tags (#minecraft:logs) work too. */
async function holds(S, name, item) {
    const o = strip(await S.cmd(`clear ${name} ${item.startsWith('#') ? item : 'minecraft:' + item} 0`));
    const m = /Found (\d+) matching/.exec(o);
    return m ? Number(m[1]) : 0;
}

/** Can the cell (x, y, z) see the sky (the server's own test)? The chunk must be loaded (a bot nearby or forceloaded). */
async function seesSky(S, x, y, z) {
    return /^Test passed/.test(strip(await S.cmd(`execute positioned ${x} ${y} ${z} if predicate {condition:"minecraft:location_check",predicate:{can_see_sky:true}}`)));
}

/** Put a player on the surface near (x, z): the server's own spreadplayers (never on a liquid). Returns the position the server reports. */
async function onSurface(S, name, x, z) {
    await S.cmd(`forceload add ${x} ${z}`);
    const o = strip(await S.cmd(`spreadplayers ${x} ${z} 0 3 false ${name}`));
    await S.cmd(`forceload remove ${x} ${z}`);
    await clock.sleep(1500);
    const p = await L.posOf(S, name);
    return { said: o.slice(0, 120), at: p };
}

/**
 * Deaths per bot, counted by the SERVER (a deathCount scoreboard objective, created at the start). The bot's own death event was not enough: after a death the service may connect a new bot
 * object and the listener was gone (pb-b, 2026-11-15: two deaths in the server log, 0 in the report). The returned object is filled in by `await deaths.read()`; until then it holds the
 * event count as a lower bound.
 */
function countDeaths(svc, names, S = null) {
    const d = Object.fromEntries(names.map((n) => [n, 0]));
    for (const n of names) { const r = svc.bots.get(n); if (r && r.bot) r.bot.on('death', () => { d[n]++; }); }
    if (S) {
        S.cmd('scoreboard objectives add t26deaths deathCount').catch(() => {});
        for (const n of names) S.cmd(`scoreboard players set ${n} t26deaths 0`).catch(() => {});
        Object.defineProperty(d, 'read', { enumerable: false, value: async () => { for (const n of names) { const m = /has (\d+) \[/.exec(strip(await S.cmd(`scoreboard players get ${n} t26deaths`))); if (m) d[n] = Math.max(d[n], Number(m[1])); } return d; } });
    }
    return d;
}

/** Count every server move (a test that the bot did it on its own: teleport stays off, a server move fails the trial). */
function countMoves(svc) {
    const m = {}; const om = svc._moved.bind(svc);
    svc._moved = (n, x) => { m[n] = (m[n] || 0) + 1; return om(n, x); };
    return m;
}

/**
 * A test's time limit counted in GAME minutes (TASK-20261125-079, docs/implemented/SPEED-v1.md): on a world ticking k times as fast the limit comes k times sooner in wall time, so a
 * test gives the bots the same game time at every speed. Game time is the server's world age as the bot receives it (update_time, every 20 ticks), so a server that cannot keep its
 * rate does not cut the bots short; `limitMin` wall minutes stay the outer bound (never longer than the standard at 1x). `bot` is a getter (a dead bot is replaced by a new object).
 */
// BUDGET_WALL_X=k (default 1): the wall guard is k times the limit; scripts/sim/msbench.sh sets it so that a bench of GAME_MIN game minutes is not cut short by a simulated server slower than real time
const WALL_X = Math.max(1, Number(process.env.BUDGET_WALL_X || 1));
function budget(bot, limitMin) {
    const age = () => { const b = bot(); const a = b && b.time ? Number(b.time.age) : NaN; return Number.isFinite(a) && a > 0 ? a : null; };
    // the wall guard is the process's real clock (T.clock.wall: on the simulator Date.now is game time already; unit clock, TASK-20261208-094)
    // and the harness's game clock bounds it too (on the simulator: the host's game time, as Date.now was there before)
    const w0 = clock.wall(), g0 = clock.now(), a0 = age();
    return {
        over: () => {
            const a = age(), wallOver = clock.wall() - w0 >= limitMin * 60000 * WALL_X || clock.now() - g0 >= limitMin * 60000, game = a0 !== null && a !== null ? a - a0 : null;
            // cut by the wall with less than 95 % of its game time: the server was slower than the test allows for, no measurement (validity.js wall_cap)
            if (wallOver && game !== null && game < limitMin * 1200 * 0.95) WALL_CAPPED = true;
            return wallOver || (game !== null && game >= limitMin * 1200);
        },
        ticks: () => { const a = age(); return a0 !== null && a !== null ? a - a0 : null; },
    };
}

/**
 * Early stop (unit es-harness, docs/proposed/sim-real/unit-earlystop.md), on unless EARLY=0: a trial ends as soon as its verdict is decided instead of running to
 * LIMIT_MIN. (a) A death that the test grades as a failure ends that trial at once (the caller passes its `countDeaths` object; mine_a and mine_b do not grade deaths).
 * (b) A stall: the test's own progress measure unchanged for STALL_MIN game minutes ends it with state `stalled`, graded like a timeout (the server grades the world as
 * it is). Game time only: `clock.now()` is the game clock on the simulator (the host's, follow mode) and on a real server; nothing here reads wall time. Every measure
 * is read from what the harness already holds (the work service's mirror: job views, command state, bot positions) unless a test says otherwise.
 */
const EARLY = process.env.EARLY !== '0';
/** STALL_MIN for a test: the env (0 = no stall rule) or the test's calibrated default (command tests 30, mine_b 45: the unit page's replay over recorded sweeps). */
const stallMin = (dflt) => { const v = Number(process.env.STALL_MIN ?? dflt); return Number.isFinite(v) && v > 0 ? v : 0; };
/**
 * A stall watch over one trial: `min(key, v)` / `max(key, v)` count a new best of a number as progress, `same(key, v)` any change of a value, `moved(key, p)` a move of
 * more than `tol` blocks away from where the last move ended. `stalled()` = EARLY and `limitMin` game minutes since the last progress.
 */
function stallWatch(limitMin, { tol = 1 } = {}) {
    const best = new Map(); let last = clock.now();
    const hit = () => { last = clock.now(); };
    return {
        min(k, v) { if (v === null || v === undefined || !Number.isFinite(v)) return; const b = best.get(k); if (b === undefined || v < b) { best.set(k, v); hit(); } },
        max(k, v) { if (v === null || v === undefined || !Number.isFinite(v)) return; const b = best.get(k); if (b === undefined || v > b) { best.set(k, v); hit(); } },
        same(k, v) { const s = JSON.stringify(v === undefined ? null : v); if (best.has(k) && best.get(k) === s) return; best.set(k, s); hit(); },
        moved(k, p) {
            if (!p || !Number.isFinite(p.x)) return; const a = best.get(k);
            if (!a || Math.max(Math.abs(p.x - a.x), Math.abs(p.y - a.y), Math.abs(p.z - a.z)) > tol) { best.set(k, { x: p.x, y: p.y, z: p.z }); hit(); }
        },
        idleMin: () => (clock.now() - last) / 60000,
        stalled: () => EARLY && limitMin > 0 && clock.now() - last >= limitMin * 60000,
    };
}

/**
 * Run a console command on one bot and wait for it (or `limitMin` game minutes, `budget`); returns {result, sec, ticks, timeout, early}. CONTROL=noop sends nothing (the negative control).
 * Early stop (above): `o.deaths` = the test's countDeaths object when a death fails the trial (the command is cancelled at the first death: early 'death'); the stall rule
 * (`o.stall`: opt-in per caller; STALL_MIN, default 30 game minutes) watches the command's own progress and the bot's position (more than one block): neither changed -> cancelled, early 'stalled'.
 */
async function command(svc, name, cmd, args, limitMin, o = {}) {
    const t0 = Date.now(), rec = svc.bots.get(name), b = budget(() => (svc.bots.get(name) || {}).bot, limitMin);
    if (CONTROL === 'noop') { await clock.sleep(5000); return { result: null, sec: 5, control: true }; }
    const r = await svc.runCommand({ bots: [name], command: cmd, args });
    if (!r.started || !r.started.length) return { result: { ok: false, refused: r }, sec: 0 };
    const w = stallWatch(o.stall ? o.stallMin ?? stallMin(30) : 0);   // opt-in per caller (o.stall): the T26 tests of the unit page, no other script
    let early = null;
    while (!b.over() && rec.cmd && rec.cmd.status === 'running') {
        if (EARLY && o.deaths && o.deaths[name] > 0) { early = 'death'; break; }
        const bot = (svc.bots.get(name) || {}).bot;
        w.moved('pos', bot && bot.entity && bot.entity.position); w.same('progress', rec.cmd.progress);
        if (w.stalled()) { early = 'stalled'; break; }
        await clock.sleep(1000);
    }
    const running = !!(rec.cmd && rec.cmd.status === 'running'), timeout = running && !early;
    if (early) console.log(`[early] ${name} ${cmd}: ${early === 'death' ? 'died' : `no progress for ${Math.round(w.idleMin())} game min (STALL_MIN)`}: ended`);
    if (running) { rec.cmd.cancel.cancelled = true; await clock.sleep(3000); }
    return { result: rec.cmd && rec.cmd.result, sec: Math.round((Date.now() - t0) / 1000), ticks: b.ticks(), timeout, ...(early ? { early, stalled: early === 'stalled' } : {}) };
}

/** The test's report: trials [{bot, ok, detail}], written to /out/<RUN>/<test>-w<WORLD>.json; the suite (suite.js) adds the worlds up. */
function reporter(test) {
    const trials = [], t0 = Date.now(), val = () => (WATCH && WATCH.v ? V8.fields(WATCH.v) : WATCH ? { valid: false, invalid_why: 'the run ended without a verdict' } : {}), meta = { test, world: WORLD, run: RUN, control: CONTROL || null, profile: PROFILE, version: process.env.MC_VERSION || null };
    return (REPORTER = {
        meta,
        trial(bot, ok, detail) { trials.push({ bot, ok: !!ok, detail }); console.log(`[${test} w${WORLD}] ${ok ? 'PASS' : 'FAIL'} ${bot} ${JSON.stringify(detail).slice(0, 700)}`); },
        write(extra = {}) {
            const dir = `${process.env.T26_OUT || '/out'}/${RUN}`; fs.mkdirSync(dir, { recursive: true });
            const k = trials.filter((t) => t.ok).length, file = `${dir}/${test}-w${WORLD}${CONTROL ? '-' + CONTROL : ''}.json`;
            const out = { ...meta, difficulty: CURRENT_DIFFICULTY, speed: require('../../src/transport/time_scale').scale, ...extra, sec: Math.round((Date.now() - t0) / 1000), ...val(), passed: k, trials };
            if (extra.valid === false) { out.valid = false; out.invalid_why = extra.invalid_why; }
            fs.writeFileSync(file, JSON.stringify(out, null, 1));
            LAST_REPORT = { ...out, json: file };
            console.log(out.valid === false ? `[${test} w${WORLD}] INVALID, no rate: ${out.invalid_why} (${trials.length} trials not counted)` : `[${test} w${WORLD}] ${k}/${trials.length} trials passed${CONTROL ? ' (CONTROL ' + CONTROL + ')' : ''}`);
            return k;
        },
    });
}

/**
 * Game rule names differ between versions: snake_case on 26.x (keep_inventory), camelCase up to 1.21.x (keepInventory). Every `gamerule` command of the harness goes through here:
 * one the server rejects is sent once more in the other spelling, and the spelling that worked is used from then on. Test code may write either.
 */
function ruleSpellings(shared) {
    if (shared.__rules) return; shared.__rules = new Map();
    const send = shared.command.bind(shared);
    const other = (n) => (n.includes('_') ? n.replace(/_([a-z])/g, (_, c) => c.toUpperCase()) : n.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`));
    const rejected = (o) => /^(Unknown|Incorrect|Expected)|<--\[HERE\]/i.test(strip(o).trim());
    shared.command = async (c) => {
        const m = /^gamerule ([A-Za-z_]+)(.*)$/s.exec(c);
        if (!m) return send(c);
        const known = shared.__rules.get(m[1]);
        if (known) return send(`gamerule ${known}${m[2]}`);
        const out = await send(c);
        if (!rejected(out)) { shared.__rules.set(m[1], m[1]); return out; }
        const out2 = await send(`gamerule ${other(m[1])}${m[2]}`);
        if (!rejected(out2)) shared.__rules.set(m[1], other(m[1]));
        return rejected(out2) ? out : out2;
    };
}

/** Say something in the game (the owner watching sees what the test does). */
async function say(S, text) { try { await S.cmd(`tellraw @a ${JSON.stringify({ text: `[test] ${text}`, color: 'aqua' })}`); } catch (_) { /* chat is a courtesy */ } }

/**
 * Difficulty (owner 2026-11-16): the movement tests (move_a, move_b) run on Normal, with the night's mobs; every other test runs PEACEFUL, so that a failure cannot be a hostile mob
 * (which the system cannot tell apart from a system fault). `open(names, settings, 'normal')` is how a movement test says so; DIFFICULTY=normal|easy|hard|peaceful overrides for one run.
 */
/**
 * Wait until the SERVER has every bot (its Pos answers) while the client calls each one online, the same for SETTLE_MS on end. A bot online on the client is not proof:
 * on a new world the first login times out about 37 s in and the bot reconnects, so the test read null positions ('reading x of null') or drove bots the server had
 * dropped (stuck at start: place_a 2026-12-01). A drop or reconnect inside the window starts it again. Throws after 240 s, naming the bots missing.
 */
async function serverHas(S, svc, names, { settleMs = Number(process.env.SETTLE_MS || 6000), limitMs = 240000, pollMs = 1000 } = {}) {
    const t0 = Date.now(); let since = null, missing = names;
    for (;;) {
        const online = new Set(svc.status().bots.filter((b) => b.state === 'online').map((b) => b.name));
        missing = [];
        for (const n of names) if (!online.has(n) || !(await L.posOf(S, n))) missing.push(n);
        if (missing.length) since = null; else if (since === null) since = Date.now(); else if (Date.now() - since >= settleMs) return;
        if (Date.now() - t0 > limitMs) throw new Error(`the server does not have ${missing.join(', ')} after ${Math.round(limitMs / 1000)} s`);
        await sleep(pollMs);
    }
}

/**
 * Wait for the first `replay start` of the replay `rec` (replay.js start) to answer, then until the server has every bot again (serverHas). Returns whether it waited.
 * Why (B4, TASK-20261208-094, docs/proposed/sim-real/B4-RESULT.md): on a NEW world ServerReplay's first `replay start` records from the server's view distance (10, the
 * bots ask 4) and held the server thread 30-40 s and more (B1 2026-12-07: an RCON timeout after 60 s); nothing reached the bots for longer than the client's 30 s read
 * timeout (rust/aipbot net `read_timeout`), so they dropped and reconnected. open() returned at once (the start was not awaited) and the test's first RCON read
 * (`posOf`) queued behind the start on the one RCON link, ran after the drop and read null: tags, place_b and container_b crashed 'reading x of null' in the live CI
 * of 2026-12-09, and every other test began with its bots dropping under it. Now the stall and the reconnect happen before the test starts.
 */
async function replaySettled(S, svc, names, rec, has = serverHas) {
    if (!rec || !rec.ready) return false;
    await rec.ready;
    await has(S, svc, names);
    return true;
}

/** A precondition did not hold: the result file says so (valid: false, no trial) and the run stops with exit 2. */
function notValid(e) {
    console.log(`[validity] INVALID ${e.message} bot=- at=0.0`);
    try { if (REPORTER) REPORTER.write({ valid: false, invalid_why: e.message }); } catch (x) { console.error(x.message); }
    if (REPORTER && REPORTER.onInvalid) REPORTER.onInvalid(e.message);          // (build_t: its RESULT line is the run's last)
    process.exit(2);
}

/**
 * `o.subject` (validity.js, owner 2026-12-15): 'work' = the world's preconditions are set and read back here (exit 2 when one did not take), 'survival' = the world stays as it is; the
 * answer's `watch` is then started by the test once its bots stand ready (`await watch.start({bots, chests})`) and ended before it grades (`await watch.end()`). `o.test`: the test's name
 * in validity.js OWN_CAUSES; `o.weather` false: the world's weather stays. Without a subject: as before, no verdict.
 */
async function open(names, settings = {}, difficulty = 'peaceful', o = {}) {
    const { shared, S } = await L.connectRcon();
    ruleSpellings(shared);
    const seed = strip(await S.cmd('seed'));
    const diff = process.env.DIFFICULTY || difficulty;
    if (!['peaceful', 'easy', 'normal', 'hard'].includes(diff)) throw new Error(`bad difficulty ${diff}`);
    await S.cmd('gamerule keep_inventory false'); await S.cmd(`difficulty ${diff}`);
    for (const g of ['send_command_feedback', 'log_admin_commands']) await S.cmd(`gamerule ${g} false`).catch(() => {});      // no "[Rcon: ...]" echo of the display's and the harness's commands
    CURRENT_DIFFICULTY = diff; console.log(`[t26] difficulty ${diff}, profile ${PROFILE}, temporary block ${TEMP_BLOCK}`);
    // FALL_GUARD=0: the work service's fall guard off for one run (an A/B of the guard; never evidence of a pass)
    const svc = await L.openService(shared, names, { teleport: 'off', tempBlock: TEMP_BLOCK, ...(process.env.FALL_GUARD === '0' ? { fallGuard: false } : process.env.FALL_GUARD === '1' ? { fallGuard: true } : {}), ...settings });
    clock.attach(svc);
    await serverHas(S, svc, names);
    // the console of this test world lists these bots as harness bots and shows their brain events (src/debug/harness_feed.js): a roster and an events file under /out/brain/w<N>/,
    // which scripts/t26/console.sh test N mounts read-only. BRAIN_OUT=<dir> writes elsewhere, BRAIN_OUT=0 not at all; without /out (not run by run.sh) nothing is written.
    const feedBase = process.env.BRAIN_OUT === '0' ? null : process.env.BRAIN_OUT || (WORLD && fs.existsSync('/out') ? `/out/brain/w${WORLD}` : null);
    if (feedBase) {
        try {
            const feed = require('../../src/debug/harness_feed').startFeed(svc, { base: feedBase, run: RUN, script: require('path').basename(process.argv[1] || 'harness'), world: WORLD });
            const stopF = svc.stop.bind(svc); svc.stop = async (...a) => { feed.stop(); return stopF(...a); };
            process.once('exit', () => { try { feed.stop(); } catch (_) { /* exiting */ } });
        } catch (e) { console.log(`[t26] no brain feed: ${e.message}`); }
    }
    // a server-side replay of every bot (ServerReplay on the test worlds, scripts/t26/replay.js; REPLAY=0: none): started now, stopped and saved before the bots leave, then named and kept
    // or deleted by this run's verdict (the reporter's last write) when the service stops
    let rec = null;
    try {
        rec = require('./replay').start(S, names, { world: WORLD, run: RUN, script: process.argv[1] });
        if (rec) {
            const stopR = svc.stop.bind(svc);
            svc.stop = async (...a) => {
                await rec.end().catch((e) => console.log(`[replay] stop: ${e.message}`));          // while the bots are still on the server
                const r = await stopR(...a);
                await rec.finish(LAST_REPORT).catch((e) => console.log(`[replay] not kept: ${e.message}`));
                return r;
            };
        }
    } catch (e) { console.log(`[replay] off: ${e.message}`); }
    await replaySettled(S, svc, names, rec);
    let watch = null;
    if (o.subject) {
        // a survival test with DIFFICULTY=peaceful, or a work test with another one, is no measurement: preconditions() says so
        const subject = o.subject;
        if (subject === 'work' && diff !== 'peaceful') notValid(new Error(`precondition: DIFFICULTY=${diff}: this test measures work, not survival`));
        try { const got = await V8.preconditions(S, names, { subject, weather: o.weather !== false, sleep: clock.sleep }); console.log(`[validity] preconditions (${subject}) read back: ${JSON.stringify(got)}`); } catch (e) { notValid(e); }
        const w = new V8.Watch({ S, svc, names, test: o.test, subject, clock, sim: clock.kind !== 'server', deathLog: process.env.DEATH_LOG || null, capped: () => WALL_CAPPED });
        watch = WATCH = w;
        const start0 = w.start.bind(w); w.start = async (x) => { try { await start0(x); } catch (e) { if (!(e instanceof V8.PreconditionError)) throw e; notValid(e); } };
    }
    // the two-per-bot measure of the work registry, once a second of wall time (TASK-20261125-075; Temps.sample), printed when the service stops
    if (svc.temps && typeof svc.temps.sample === 'function') {
        const iv = setInterval(() => { try { svc.temps.sample(1); } catch (_) { /* a measure only */ } }, 1000); iv.unref();
        const stop0 = svc.stop.bind(svc);
        svc.stop = async (...a) => { clearInterval(iv); const o = svc.temps.over || { seconds: 0, samples: 0, by: {}, how: {}, cellBound: 0 }; console.log(`[temps] over two: ${o.seconds} bot-seconds of ${o.samples} s sampled; by bot ${JSON.stringify(o.by)}; by what was held ${JSON.stringify(o.how)}; cell-bound peak ${o.cellBound}`); return stop0(...a); };
    }
    return { shared, S, svc, seed, difficulty: diff, watch };
}

/**
 * The cause table of src/build/temps.js `table(cells)` over cells already classified ({cause, why} each, the ledger's `classify` answers as the work service's
 * jobDetail gives them): { total, a, b, c, d, why: {'c: unreachable': n ...} }. Kept equal to temps.js by tests/test_t26_build_reads_pure.js.
 */
function tempTable(rs) {
    const t = { total: 0, a: 0, b: 0, c: 0, d: 0, why: {} };
    for (const r of rs) { t.total++; t[r.cause]++; const w = `${r.cause}: ${r.why.replace(/-?\d+/g, '#').replace(/step \S+/, 'step').slice(0, 70)}`; t.why[w] = (t.why[w] || 0) + 1; }
    return t;
}

module.exports = { ...L, isTerminal: require('../../src/work/service/common').isTerminal, ...require('./reads'), validity: V8, serverHas, replaySettled, sleep, clock, strip, WORLD, RUN, CONTROL, PROFILE, TEMP_BLOCK, ruleSpellings, kit, kitOf, holds, seesSky, onSurface, countDeaths, countMoves, budget, command, EARLY, stallMin, stallWatch, reporter, say, open, toolItems, tempTable };
