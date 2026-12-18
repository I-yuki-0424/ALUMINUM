'use strict';
// When a measurement of a T26 test counts (owner 2026-12-15, CLAUDE.md "Measurement validity"; TASK-20261215-100). Test code; needs nothing but node, so tests/test_t26_validity_pure.js runs it.
// Owner: "Too many measurement results are overestimated or underestimated because of unrelated problems: for example, the result is low because a Pit was knocked down by a Mob and the tool was lost."
//   preconditions(S, names, {subject})  sets the world's preconditions and reads each one back; a PreconditionError = the run stops with exit 2 (lib.js open, start)
//   new Watch(...).start / end          lib.js and the tests: what happens between the first and the last moment of the measured run, as events
//   verdict(events, {test, subject})    the rules: VALID, or INVALID with the first unrelated disturbance; deaths by the thing under test are FAILs and stay in the rate
//   benchRate(...)                      the builder bench's numbers from cells the SERVER confirms (scripts/t26/judge.js), never from the builder's own clicks
//   result(...) / breakdown(...)        the RESULT line of every build_t and msbench run and the exit code that agrees with it (TASK-20261216-101)
// Subjects: 'work' (build_t, mine_a, mine_b, pit_f, place_a, place_b): nothing in the world may disturb the bots. 'survival' (move_a, move_b, move_n): Normal, a death IS the result.
const fs = require('fs');

const strip = (s) => String(s).replace(/\x1b\[[0-9;]*m/g, '').replace(/§./g, '').trim();
const realSleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Everything hostile in 1.21.1 (and what kills on sight): a closed list, so that no animal, item or player is ever removed. */
const HOSTILE = ['zombie', 'husk', 'drowned', 'zombie_villager', 'zombified_piglin', 'skeleton', 'stray', 'bogged', 'wither_skeleton', 'creeper', 'spider', 'cave_spider', 'enderman', 'endermite', 'silverfish', 'witch',
    'slime', 'magma_cube', 'phantom', 'guardian', 'elder_guardian', 'pillager', 'vindicator', 'evoker', 'vex', 'ravager', 'illusioner', 'blaze', 'ghast', 'hoglin', 'zoglin', 'piglin', 'piglin_brute', 'shulker', 'breeze', 'warden', 'wither'];
const DAYTIME = 6000;

// ---- deaths ------------------------------------------------------------------------------------------------------------------------
/** The server's death messages (en_us) by cause; a message that names an attacker is a mob's (or a player's) whatever the last blow was. */
const CAUSES = [
    ['mob', /\b(was slain by|was shot by|was blown up by|was killed by|was fireballed by|was pummeled by|was impaled by|was stung to death|was obliterated by|was skewered by|was poked to death by|died \([a-z_]+\) by)\b/i],
    ['mob', /\b(whilst (trying to escape|fighting)|while (trying to escape|fighting)|doomed to fall by)\b/i],
    ['mob', /\bdied \(mob_attack/i],
    ['killed', /\bwas killed\b|\bdied \(generic_kill\)/i],
    ['void', /\bfell out of the world\b/i],
    ['lightning', /\bwas struck by lightning\b/i],
    ['fall', /\b(hit the ground too hard|fell from a high place|fell off|fell while climbing|experienced kinetic energy|was doomed to fall)\b/i],
    ['lava', /\btried to swim in lava\b/i],
    ['fire', /\b(burned to death|went up in flames|discovered the floor was lava|walked into fire)\b/i],
    ['drown', /\bdrowned\b/i],
    ['suffocate', /\b(suffocated in a wall|was squashed by a falling|was squished too much)\b/i],
    ['starve', /\bstarved to death\b/i],
];
/** The server's death message -> the cause ('unknown' when there is none or it is not in the table). */
function deathCause(msg) { if (!msg) return 'unknown'; for (const [c, re] of CAUSES) if (re.test(msg)) return c; return 'unknown'; }

/**
 * ONE TABLE PER TEST: the causes of death that are the work's own doing (a fall into the bot's own pit, its own lava or water let in, its own wall). Such a death is a FAIL of the
 * test and stays in the rate. Every other cause (a mob, lightning, the void, `kill`, unknown) is no property of the thing under test: the run is INVALID.
 */
const OWN_CAUSES = {
    mine_a: ['fall', 'lava', 'fire', 'drown', 'suffocate'],            // digs and walks to its ores by itself
    mine_b: ['fall', 'lava', 'fire', 'drown', 'suffocate'],            // its own pit, the lava and water it opens
    pit_f: ['fall', 'lava', 'fire', 'drown', 'suffocate'],
    build_t: ['fall', 'lava', 'fire', 'drown', 'suffocate'],           // its scaffolds, the fluids it places
    place_a: ['fall', 'drown', 'suffocate'],                           // off its own bridge (40 blocks, water below included)
    place_b: ['fall', 'drown', 'suffocate'],
};

/**
 * Death messages of `names` in a server log (a real server's `[..] [Server thread/INFO]: Pit3 was shot by Skeleton`, the simulated server's
 * `[sim] death t123 day 456 Pit3 was slain by Zombie at 1,2,3; hits ...`): [{bot, msg, tick}] in order.
 */
function deathsInLog(text, names = null) {
    const out = [];
    for (const l of String(text).split('\n')) {
        const s = /\[sim\] death t(\d+) day -?\d+ (\S+) (.+?) at -?\d+,-?\d+,-?\d+;/.exec(l);
        if (s) { if (!names || names.includes(s[2])) out.push({ bot: s[2], msg: `${s[2]} ${s[3]}`, tick: Number(s[1]) }); continue; }
        const r = /\[Server thread\/INFO\](?: \[[^\]]*\])?: (\w{3,16}) (.+)$/.exec(strip(l));
        if (r && (!names || names.includes(r[1])) && deathCause(`${r[1]} ${r[2]}`) !== 'unknown') out.push({ bot: r[1], msg: `${r[1]} ${r[2]}`, tick: null });
    }
    return out;
}

// ---- the verdict -------------------------------------------------------------------------------------------------------------------
/**
 * The rules. `events`: [{kind, at (game minutes since the start), bot?, msg?, cause?, what?}], kinds: death, lost_tool, disconnect, no_stock, world_edit, host_crash, host_stall,
 * wall_cap, out_of_memory, precondition. Returns { valid, why, bot, at, own: [the deaths that are FAILs], all: [every reason] }; `why` is the earliest disturbance.
 */
function verdict(events, { test, subject = 'work', allowKill = false } = {}) {
    const own = [], bad = [];
    for (const e of events) {
        if (e.kind === 'death') {
            const cause = e.cause || deathCause(e.msg);
            if (subject === 'survival') { own.push({ ...e, cause }); continue; }                 // there a death is the result
            if ((OWN_CAUSES[test] || []).includes(cause) || (allowKill && cause === 'killed')) { own.push({ ...e, cause }); continue; }
            bad.push({ ...e, why: `death_${cause}${e.msg ? ` (${e.msg})` : ''}` });
        } else if (subject === 'survival' && e.kind === 'lost_tool') continue;
        else bad.push({ ...e, why: `${e.kind}${e.what ? ` ${e.what}` : ''}` });
    }
    const t = (e) => (Number.isFinite(e.at) ? e.at : Infinity);
    bad.sort((a, b) => (t(a) < t(b) ? -1 : t(a) > t(b) ? 1 : 0));
    const b = bad[0];
    return { valid: !b, why: b ? b.why : null, bot: b ? b.bot || null : null, at: b && Number.isFinite(b.at) ? b.at : null, own, all: bad.map((x) => ({ why: x.why, bot: x.bot || null, at: Number.isFinite(x.at) ? x.at : null })) };
}
/** The one output line of a verdict. */
function line(v) { return v.valid ? '[validity] VALID' : `[validity] INVALID ${String(v.why).replace(/\s+/g, ' ')} bot=${v.bot || '-'} at=${v.at === null || v.at === undefined ? '-' : v.at.toFixed(1)}`; }
/** What goes into the result JSON. */
const fields = (v) => ({ valid: v.valid, invalid_why: v.valid ? null : `${v.why}${v.bot ? ` bot=${v.bot}` : ''}${v.at === null || v.at === undefined ? '' : ` at=${v.at.toFixed(1)}`}`, ownDeaths: v.own.map((e) => ({ bot: e.bot, cause: e.cause, msg: e.msg || null, at: e.at })) });

/** The result files' numbers: trials of invalid files are not counted. [{valid, trials}] -> {k, n, invalid, rate (null: none)}. */
function rateOf(results) {
    let k = 0, n = 0, invalid = 0;
    for (const r of results) { if (!r || r.valid === false) { invalid++; continue; } const t = r.trials || []; n += t.length; k += t.filter((x) => x.ok).length; }
    return { k, n, invalid, rate: n ? k / n : null };
}

/**
 * Material the stock never had: `byWhy` = the job's tasks left by reason (`parked: missing_item rail`, `parked: out of stock: glow_lichen`), `stocked` / `wanted`: Sets of item names put into
 * the chests / asked for by the blueprint. An item the blueprint does not ask for is the builder's own fault and no event (it stays in the rate), one that ran out either.
 */
function neverStocked(byWhy, stocked, wanted) {
    const out = new Set();
    for (const k of Object.keys(byWhy || {})) { const m = /(?:missing_item|out of stock:?) (?:minecraft:)?([a-z0-9_]+)/.exec(k); if (m && !stocked.has(m[1]) && wanted.has(m[1])) out.add(m[1]); }
    return [...out].map((what) => ({ kind: 'no_stock', what }));
}

/** What the stock lacks for the blueprint at the start: [[item, has, need]]. `need`, `has`: Map or object item -> count (has: over all chests, boxes' contents included). */
function stockLacks(need, has) {
    const of = (m, k) => (m instanceof Map ? m.get(k) : m[k]) || 0;
    return (need instanceof Map ? [...need] : Object.entries(need)).filter(([k, n]) => of(has, k) < n).map(([k, n]) => [k, of(has, k), n]);
}

// ---- the result line ----------------------------------------------------------------------------------------------------------------
// Three things that were mixed (TASK-20261216-101): was the measurement valid, how far did the build get, is what stands there correct. One line, and an exit code that agrees with it:
//   RESULT validity=VALID|INVALID:<reason> progress=complete|incomplete|timeout|stalled|below|crashed correct=yes|no|unjudged wrong=<n> unbuilt=<n> misplaced=<n> extra=<n>
//          containers_wrong=<a>/<b> judged=cells+contents|cells|none end=finished|time_up|stalled|invalid|crashed|hung [end_why=<cause>]      (`-`: not judged; appended only when they apply: judged_share= containers=not_placed:<n>,wrong_block:<n>,empty:<n>,wrong_items:<n>,short:<n>,foreign:<n>,surplus:<n>,mixed:<n>,slots:<n>,named:<n> containers_share= unread= own_deaths=)
//          (wrong_items split by judge.js ITEM_CLASSES)
// 0 = VALID, complete and correct | 3 = VALID, finished or time up, the build is not complete or not (known to be) correct | 4 stalled | 5 = INVALID | 6 crashed | 7 hung (END_CODE below).
// (1, 2, 75: a failed, broken or busy run, as before.)
/** A job state or a run's end (build_t.js, msbench.sh) -> progress. A state that is not in the table is no completion. */
const PROGRESS = { finished: 'complete', incomplete: 'incomplete', cancelled: 'incomplete', control: 'incomplete', timeout: 'timeout', stalled: 'stalled', below: 'below', error: 'crashed', crashed: 'crashed', hung: 'crashed', capped: 'crashed' };
// ---- the run's end state (TASK-20261218-102, docs/proposed/sim-real/unit-102-limits.md) ----------------------------------------------
// A CLOSED set: every run ends in exactly one of them, and only `finished` (the job ended by itself) and `time_up` (the limit was reached) are ends a measurement may have.
// Every other end has its own exit code, so that a run which ends early without saying why can never pass as a measurement:
//   finished 0|3 (0 = complete and correct) | time_up 3 | stalled 4 (no progress, or the job gave up: incomplete, cancelled, below) | invalid 5 (validity.js verdict) |
//   crashed 6 (the harness, the host or the server broke, out of memory, or the run ended before its limit with no reason) | hung 7 (the wall cap: the run stopped moving)
// Precedence when two hold: hung > crashed > invalid > stalled > finished, time_up. A state not in the table is `crashed` (unknown_state_<s>), never finished or time_up.
const END = ['finished', 'time_up', 'stalled', 'invalid', 'crashed', 'hung'];
const END_OF = { finished: 'finished', timeout: 'time_up', time_up: 'time_up', control: 'time_up', stalled: 'stalled', below: 'stalled', incomplete: 'stalled', cancelled: 'stalled', error: 'crashed', crashed: 'crashed', ended: 'crashed', capped: 'hung', hung: 'hung' };
const END_CODE = { stalled: 4, invalid: 5, crashed: 6, hung: 7 };
/** A run's state (job state, early stop, harness) + its validity -> { end (one of END), why (a word; null for finished, time_up and invalid: the validity field names that cause) }. */
function endOf(state, valid = true, why = null) {
    let end = Object.prototype.hasOwnProperty.call(END_OF, state) ? END_OF[state] : null;
    if (!end) return { end: 'crashed', why: reasonWord(`unknown_state_${state}`) };
    if (!valid && (end === 'finished' || end === 'time_up' || end === 'stalled')) end = 'invalid';
    if (end === 'finished' || end === 'time_up' || end === 'invalid') return { end, why: null };
    return { end, why: reasonWord(why || (state === 'stalled' ? 'no_progress' : state === 'capped' ? 'wall_cap' : state === 'error' ? 'error' : `job_${state}`)) };
}
/** A reason as one word of the line: "lost_tool diamond_pickaxe", bot Pit1, 6.0 -> lost_tool_diamond_pickaxe:Pit1@6.0min */
function reasonWord(why, bot = null, at = null) {
    const w = String(why || 'unknown').trim().replace(/\s+/g, '_').replace(/[^\w.,:/()+-]/g, '').slice(0, 100);
    return `${w}${bot && bot !== '-' ? `:${bot}` : ''}${at === null || at === undefined || at === '-' ? '' : `@${Number(at).toFixed(1)}min`}`;
}
/**
 * The wrong cells by what happened to them, over EVERY wrong cell (judge.js `bad`: 1 = should be empty and is not, 2 = a block belongs there; the judge's list of cells is capped):
 * unbuilt = the cell holds what was there before (or nothing), misplaced = another block or state, extra = should be empty and is not. unbuilt + misplaced + extra = wrong.
 * `has(i)` / `before(i)`: the block name at cell i now / before the build (null = not read; a cell not read now counts as misplaced and in `unread`).
 */
function breakdown(bad, has, before = () => null) {
    const out = { wrong: 0, unbuilt: 0, misplaced: 0, extra: 0, unread: 0 }, AIR = /^(minecraft:)?(cave_|void_)?air$/;
    for (let i = 0; i < bad.length; i++) {
        if (!bad[i]) continue;
        out.wrong++;
        if (bad[i] === 1) { out.extra++; continue; }
        const h = has(i);
        if (h === null || h === undefined) { out.unread++; out.misplaced++; } else if (AIR.test(h) || h === before(i)) out.unbuilt++; else out.misplaced++;
    }
    return out;
}
/**
 * The line and the exit code. o: { valid, why, bot, at (the verdict's), state, cells: breakdown() | null (not judged), cellsShare (of the columns judged),
 * containers: {wrong, checked, total, kinds} | null (contents not judged), hasContainers (the blueprint fills a container), ownDeaths }.
 * correct=yes only when every cell and every container was judged and none is wrong: a sample, or containers that were not asked, say `unjudged` (a wrong one says `no`).
 */
function result({ valid, why = null, bot = null, at = null, state, endWhy = null, cells = null, cellsShare = 1, containers = null, hasContainers = false, ownDeaths = 0 }) {
    const E = endOf(state, valid, endWhy);
    const progress = PROGRESS[state] || 'incomplete', judged = !cells ? 'none' : containers ? 'cells+contents' : 'cells';
    const some = !!containers && containers.checked < containers.total;
    const correct = (cells && cells.wrong > 0) || (containers && containers.wrong > 0) ? 'no' : !cells || cellsShare < 1 || some || (!containers && hasContainers) ? 'unjudged' : 'yes';
    const n = (k) => (cells ? cells[k] : '-'), extra = [];
    if (cells && cellsShare < 1) extra.push(`judged_share=${cellsShare.toFixed(3)}`);
    if (containers && containers.wrong && containers.kinds) extra.push(`containers=${Object.entries(containers.kinds).map(([k, n]) => `${k}:${n}`).join(',')}`);
    if (some) extra.push(`containers_share=${(containers.checked / containers.total).toFixed(3)}`);
    if (cells && cells.unread) extra.push(`unread=${cells.unread}`);
    if (ownDeaths) extra.push(`own_deaths=${ownDeaths}`);
    const validity = valid ? 'VALID' : `INVALID:${reasonWord(why, bot, at)}`;
    const line = [`RESULT validity=${validity} progress=${progress} correct=${correct} wrong=${n('wrong')} unbuilt=${n('unbuilt')} misplaced=${n('misplaced')} extra=${n('extra')}`,
        `containers_wrong=${containers ? `${containers.wrong}/${containers.checked}` : '-/-'} judged=${judged} end=${E.end}${E.why ? ` end_why=${E.why}` : ''}`, ...extra].join(' ');
    return { line, validity, progress, correct, judged, end: E.end, endWhy: E.why, code: END_CODE[E.end] || (progress === 'complete' && correct === 'yes' && !ownDeaths ? 0 : 3) };
}

// ---- the world's preconditions -------------------------------------------------------------------------------------------------------
class PreconditionError extends Error { constructor(m) { super(`precondition: ${m}`); this.name = 'PreconditionError'; this.code = 2; } }

/** How many of `item` the server counts in a player's pack (`clear <name> <item> 0` takes nothing). */
async function holds(S, name, item) { const m = /Found (\d+) matching/.exec(strip(await S.cmd(`clear ${name} ${item.startsWith('#') ? item : 'minecraft:' + item} 0`))); return m ? Number(m[1]) : 0; }
const posOf = async (S, n) => { const m = /\[(-?[\d.]+)d, (-?[\d.]+)d, (-?[\d.]+)d\]/.exec(strip(await S.cmd(`data get entity ${n} Pos`))); return m ? { x: Number(m[1]), y: Number(m[2]), z: Number(m[3]) } : null; };

/** Every item in an SNBT answer (`data get block x y z Items`), what is inside shulker boxes included: Map item -> count. */
function countItems(snbt) {
    const out = new Map(), top = []; let q = null; const s = String(snbt);
    for (let i = 0; i < s.length; i++) {
        const ch = s[i];
        if (q) { if (ch === '\\') i++; else if (ch === q) q = null; if (top.length) top[top.length - 1] += ch; continue; }
        if (ch === '"' || ch === "'") q = ch;
        if (ch === '{') { top.push(''); continue; }
        if (ch === '}') {
            const t = top.pop() || '', id = /(?:^|[\s,])id: ?"(?:minecraft:)?([a-z0-9_]+)"/.exec(t), c = /(?:^|[\s,])count: ?(\d+)/.exec(t);
            if (id) out.set(id[1], (out.get(id[1]) || 0) + (c ? Number(c[1]) : 1));
            continue;
        }
        if (top.length) top[top.length - 1] += ch;
    }
    return out;
}
/** The items of a chest; a double chest given by its left half and `double: true` is both halves. */
async function chestItems(S, c) {
    const out = new Map();
    for (const x of c.double ? [c.x, c.x + 1] : [c.x]) for (const [k, n] of countItems(strip(await S.cmd(`${c.pre || ''}data get block ${x} ${c.y} ${c.z} Items`)))) out.set(k, (out.get(k) || 0) + n);
    return out;
}

/**
 * The world's preconditions, set and read back from the server. subject 'work': peaceful, no mob spawning, the hostile mobs there are removed, a fixed day, no weather, keep inventory on.
 * subject 'survival': nothing is changed, the difficulty must not be peaceful. Throws a PreconditionError naming the setting that did not take. Returns what was read.
 * `weather: false`: the test keeps the world's weather (build_t WEATHER=1). `sleep`: the harness's clock.
 */
async function preconditions(S, names, { subject = 'work', weather = true, sleep = realSleep } = {}) {
    const got = {}, ask = async (c) => strip(await S.cmd(c));
    const diff = async () => (/difficulty is (\w+)/i.exec(await ask('difficulty')) || [, '?'])[1].toLowerCase();
    if (subject === 'survival') {
        got.difficulty = await diff();
        if (got.difficulty === 'peaceful' || got.difficulty === '?') throw new PreconditionError(`a survival test needs mobs: difficulty is ${got.difficulty}`);
        return got;
    }
    if (subject !== 'work') throw new PreconditionError(`unknown subject ${subject}`);
    await ask('difficulty peaceful'); got.difficulty = await diff();
    if (got.difficulty !== 'peaceful') throw new PreconditionError(`difficulty is ${got.difficulty}, not peaceful`);
    const rules = { do_mob_spawning: false, do_daylight_cycle: false, keep_inventory: true, ...(weather ? { do_weather_cycle: false } : {}) };
    for (const [r, v] of Object.entries(rules)) {
        await ask(`gamerule ${r} ${v}`); const o = await ask(`gamerule ${r}`), m = /set to: (\w+)/.exec(o); got[r] = m ? m[1] : o.slice(0, 60);
        if (got[r] !== String(v)) throw new PreconditionError(`game rule ${r} is ${got[r]}, not ${v}`);
    }
    await ask(`time set ${DAYTIME}`); got.daytime = Number((/time is (\d+)/.exec(await ask('time query daytime')) || [, NaN])[1]);
    if (got.daytime !== DAYTIME) throw new PreconditionError(`the time of day is ${got.daytime}, not ${DAYTIME}`);
    if (weather) {
        // read back with the weather_check predicate (the rain fades out over 5 s); the simulated server does not know it (neither raining nor not): there the command's own answer counts
        const said = await ask('weather clear'), is = async (r) => /^Test passed/.test(await ask(`execute if predicate {condition:"minecraft:weather_check",raining:${r}}`));
        if (!/clear/i.test(said)) throw new PreconditionError(`weather clear: ${said.slice(0, 60)}`);
        got.weather = 'clear';
        if (!(await is(false))) {
            if (!(await is(true))) got.weather = 'clear (by the command\'s answer: no weather_check here)';
            else { let dry = false; for (let i = 0; i < 12 && !dry; i++) { await sleep(1000); dry = await is(false); } if (!dry) throw new PreconditionError('it is still raining 12 s after weather clear'); }
        }
    }
    got.removed = 0;
    for (const t of HOSTILE) {
        const there = async () => /^Test passed/.test(await ask(`execute if entity @e[type=minecraft:${t}]`));
        if (!(await there())) continue;
        got.removed++; await ask(`kill @e[type=minecraft:${t}]`);
        for (let i = 0; i < 5 && (await there()); i++) await sleep(500);
        if (await there()) throw new PreconditionError(`there is still a ${t} in the world`);
    }
    return got;
}

/**
 * The bots' and chests' preconditions, read from the server: every bot online (the service's state), alive, at its start, with every item of its kit; every tagged chest holds what was
 * put in; `walk`: () -> the chests the crew cannot walk to, or not from there to the site ([{x, y, z, why}], reach.js): a place the harness chose badly. `bots`: {name: {at?: {x, y?, z}, tol? (blocks, default 4), kit?: [[item, count]]}}, `chests`: [{x, y, z, double?, pre?, items: Map|object}], `online`: (name) -> boolean.
 */
async function checkStart(S, { bots = {}, chests = [], online = () => true, walk = null } = {}) {
    for (const [n, b] of Object.entries(bots)) {
        if (!online(n)) throw new PreconditionError(`${n} is not online`);
        const hp = Number((/data: (-?[\d.]+)/.exec(strip(await S.cmd(`data get entity ${n} Health`))) || [, 0])[1]);
        if (!(hp > 0)) throw new PreconditionError(`${n} is not alive`);
        if (b.at) {
            const p = await posOf(S, n), tol = b.tol || 4;
            if (!p || Math.abs(p.x - b.at.x) > tol || Math.abs(p.z - b.at.z) > tol || (Number.isFinite(b.at.y) && Math.abs(p.y - b.at.y) > tol)) throw new PreconditionError(`${n} is not at its start (${p ? [p.x, p.y, p.z].map(Math.round).join(' ') : 'no position'})`);
        }
        for (const [it, want] of b.kit || []) { const has = await holds(S, n, it); if (has < want) throw new PreconditionError(`${n} has ${has} of ${want} ${it}`); }
    }
    for (const [i, c] of chests.entries()) {
        const has = await chestItems(S, c);
        for (const [it, want] of c.items instanceof Map ? c.items : Object.entries(c.items || {})) if ((has.get(it) || 0) < want) throw new PreconditionError(`chest ${i} holds ${has.get(it) || 0} of ${want} ${it}`);
    }
    if (walk) for (const c of await walk()) throw new PreconditionError(`bad_placement: chest ${c.x},${c.y},${c.z}${c.why ? ` (${c.why})` : ''}`);
}
/** `give` arguments ("minecraft:diamond_pickaxe[...] 1") -> [[item, count]], equal items added up. */
function kitList(args) { const m = new Map(); for (const a of args) { const x = /^(?:minecraft:)?([a-z0-9_]+)(?:\[.*\])?(?: (\d+))?$/.exec(a); if (x) m.set(x[1], (m.get(x[1]) || 0) + Number(x[2] || 1)); } return [...m]; }

// ---- during the run ----------------------------------------------------------------------------------------------------------------
/** The tools the work is done with (a sword, a hoe or shears that a bot stores or throws away does not change a rate). */
const WORK_TOOL = /_(pickaxe|axe|shovel)$/;
/** A command that changes the world or a player (the harness must not send one between the start and the end); reads (`clear <n> <item> 0`, `execute if`, `data get`) are none. */
function isEdit(c) {
    const s = String(c).trim().replace(/^\//, '');
    if (/^execute\b/.test(s)) { const i = s.indexOf(' run '); return i >= 0 && isEdit(s.slice(i + 5)); }
    if (/^clear\b/.test(s)) return !/^clear \S+ \S+ 0$/.test(s);
    if (/^effect give @e\[type=minecraft:\w+\] minecraft:luck 1$/.test(s)) return false;          // scripts/sim/seed_probe.js counts mobs with it
    return /^(setblock|fill|clone|give|item|loot|tp|teleport|summon|kill|spreadplayers|effect|gamemode|place|damage|experience|xp|simstate|weather|time (set|add)|tick (freeze|rate|sprint|step)|gamerule \S+ \S+|difficulty \S+|data (merge|modify|remove))\b/.test(s);
}

/**
 * The watch over one run. o: { S, svc, names, test, subject, clock (T.clock), sim (the simulated server: bots and server in lockstep, a pause of the host costs no game time and is
 * no stall), deathLog (a file with the server's death messages: run.sh, sim_run.sh), capped: () -> was the run cut by the wall guard }.
 */
class Watch {
    constructor(o) { this.o = o; this.events = []; this.running = false; this.t0 = null; this.v = null; this.pre = null; this.seen = {}; this.lost = new Map(); this.tools = {}; this.toolChests = []; this.allow = []; }
    at() { return this.t0 === null ? null : (this.o.clock.now() - this.t0) / 60000; }
    add(kind, e = {}) { if (!this.running) return; const x = { kind, at: this.at(), ...e }; this.events.push(x); console.log(`[validity] event ${kind} ${JSON.stringify({ ...x, at: Math.round(x.at * 10) / 10, kind: undefined }).slice(0, 300)}`); }
    log() { try { return this.o.deathLog ? deathsInLog(fs.readFileSync(this.o.deathLog, 'utf8'), this.o.names) : []; } catch (_) { return []; } }

    /**
     * The measured run begins: checkStart's preconditions, then the watch. x: {bots, chests, toolChests: [{x,y,z}] (a tool stored there is not lost), allow: [RegExp] harness edits that are
     * the test (KILL_AT_END)}. Throws a PreconditionError.
     */
    async start(x = {}) {
        const { S, svc, names } = this.o;
        const online = (n) => { const b = svc.status().bots.find((r) => r.name === n); return !!b && b.state === 'online'; };
        const bots = Object.fromEntries(names.map((n) => [n, (x.bots || {})[n] || {}]));
        await checkStart(S, { bots, chests: x.chests || [], online, walk: x.walk || null });
        this.allow = x.allow || []; this.toolChests = x.toolChests || [];
        for (const n of names) this.tools[n] = (bots[n].kit || []).map(([it]) => it).filter((it) => WORK_TOOL.test(it));
        await S.cmd('scoreboard objectives add t26valid deathCount').catch(() => {});
        for (const n of names) { await S.cmd(`scoreboard players set ${n} t26valid 0`); this.seen[n] = 0; }
        this.logged = this.log().length;
        this.t0 = this.o.clock.now(); this.running = true; this.lastNews = this.o.clock.wall ? this.o.clock.wall() : Date.now();
        // the harness's own commands (the instance's cmd: `must` goes through it; the service has its own connection object)
        const cmd0 = S.cmd; this.restore = () => { S.cmd = cmd0; };
        S.cmd = (c) => { if (this.running && isEdit(c) && !this.allow.some((re) => re.test(c))) this.add('world_edit', { what: String(c).slice(0, 80) }); return cmd0.call(S, c); };
        this.onEvent = (e) => {
            const m = String((e && e.msg) || '');
            let k; if ((k = /^bot (\S+) (?:disconnected|lost|kicked)/.exec(m)) && names.includes(k[1])) this.add('disconnect', { bot: k[1] });
            else if (/bot host (exited|connection closed)/.test(m)) this.add('host_crash', { what: m.slice(0, 80) });
        };
        if (svc.on) svc.on('event', this.onEvent);
        if (!this.o.sim && svc.on) {          // a real server: the host's views come several times a second; none for 10 s = its loop stood still
            const wall = () => (this.o.clock.wall ? this.o.clock.wall() : Date.now()); let last = wall(), tick = wall();
            this.onChange = () => { const g = wall() - last; last = wall(); if (g > 10000 && !this.busy) this.add('host_stall', { what: `${Math.round(g / 1000)}s` }); this.busy = false; };
            svc.on('change', this.onChange);
            this.beat = setInterval(() => { const g = wall() - tick; tick = wall(); if (g > 5000) this.busy = true; }, 1000); this.beat.unref();          // (the harness itself was busy: not the host's silence)
        }
        this.polls = 0; this.timer = setInterval(() => { if (this.polling || !this.running) return; this.polling = this.poll().catch(() => {}).finally(() => { this.polling = null; }); }, 20000); if (this.timer.unref) this.timer.unref();
        console.log(`[validity] start: ${names.length} bots checked${(x.chests || []).length ? `, ${x.chests.length} chests` : ''}, subject ${this.o.subject}`);
    }

    /** One look at the server: deaths (a score per bot) every time, the working tools every third. */
    async poll(all = false) {
        const { S, names } = this.o;
        for (const n of names) {
            const m = /has (\d+) \[/.exec(strip(await S.cmd(`scoreboard players get ${n} t26valid`))), k = m ? Number(m[1]) : 0;
            for (; this.seen[n] < k; this.seen[n]++) this.add('death', { bot: n });
        }
        if (all || this.polls++ % 3 === 0) for (const n of names) for (const t of this.tools[n] || []) {
            const key = `${n} ${t}`; let has = (await holds(S, n, t)) > 0 || (await holds(S, n, `#minecraft:${t.replace(/^.*_/, '')}s`)) > 0;
            if (!has) for (const c of this.toolChests) if ([...(await chestItems(S, c)).keys()].some((i) => i.endsWith(t.slice(t.lastIndexOf('_'))))) { has = true; break; }
            if (has) this.lost.delete(key); else if (!this.lost.has(key)) this.lost.set(key, { bot: n, what: t, at: this.at() });
            const l = this.lost.get(key); if (l && !l.told && (all || this.at() - l.at >= 5)) { l.told = true; this.add('lost_tool', { bot: n, what: t, at: l.at }); }          // (a new one within 5 game minutes is a replacement)
        }
    }

    /** The measured run is over (call it before the harness edits anything, judges or stops the service): the last look, then the verdict, printed and kept for the report. `events`: more of them. */
    async end(events = []) {
        if (this.v) return this.v;
        if (this.t0 !== null) {
            if (this.polling) await this.polling;
            await this.poll(true).catch((e) => this.add('host_crash', { what: `no last look: ${e.message}`.slice(0, 80) }));
            for (const e of events) this.add(e.kind, e);
            if (this.o.capped && this.o.capped()) this.add('wall_cap');
            // the causes: the server's messages since the start, per bot in order (the log may be a moment behind)
            const deaths = this.events.filter((e) => e.kind === 'death');
            for (let i = 0; i < 5 && deaths.length; i++) {
                const l = this.log().slice(this.logged); for (const n of new Set(deaths.map((d) => d.bot))) { const ms = l.filter((x) => x.bot === n); deaths.filter((d) => d.bot === n).forEach((d, j) => { if (ms[j]) d.msg = ms[j].msg; }); }
                if (deaths.every((d) => d.msg)) break; await this.o.clock.sleep(500);
            }
        } else { this.running = true; this.t0 = this.o.clock.now(); this.add('precondition', { what: 'the run was never started (no start check)' }); }
        this.stop();
        this.v = verdict(this.events, { test: this.o.test, subject: this.o.subject, allowKill: this.allow.some((re) => re.test('kill x')) });
        console.log(line(this.v));
        return this.v;
    }
    stop() { this.running = false; clearInterval(this.timer); clearInterval(this.beat); if (this.restore) this.restore(); const { svc } = this.o; if (svc && svc.off) { if (this.onEvent) svc.off('event', this.onEvent); if (this.onChange) svc.off('change', this.onChange); } }
    /** Did this bot (any bot: no name) die of its own work? Then its trial is a FAIL. */
    ownDeath(n = null) { return !!this.v && this.o.subject !== 'survival' && this.v.own.some((e) => n === null || e.bot === n); }
}

// ---- the builder bench ---------------------------------------------------------------------------------------------------------------
/**
 * The bench's numbers from the server's judge (judge.js `solids`): the blueprint's non-air cells right at the end minus those right at the start, over the columns judged both times.
 * o: { start, end: judge results, bots, gameMs, first: {gameMs, placed} | null (the first sample with a block placed), mode, verdict }.
 * rate = cells per bot-minute over the whole run; steady = after the first placement (the cells of that first sample, the builder's own count, taken off). valid=false: no rate.
 */
function benchRate({ start, end, bots, gameMs, first = null, mode = 'supply', verdict: v = null }) {
    const out = { mode, valid: false, why: null, right_server: null, wrong_server: null, right_start: null, judged_share: 0, rate: null, steady: null };
    const no = (why) => { out.why = String(why).trim().replace(/\s+/g, '_').replace(/[^\w.:/()+-]/g, ''); return out; };
    if (end && end.solid) { out.right_server = end.solid.right; out.wrong_server = end.solid.wrong; out.judged_share = end.solid.total ? (end.solid.right + end.solid.wrong) / end.solid.total : 0; }
    if (!v) return no('no_verdict');
    if (!v.valid) return no(v.why);
    if (!end || !end.solid) return no('not_judged');
    if (!start || !start.map) return no('no_start_count');
    let a = 0, b = 0, n = 0;
    for (let i = 0; i < end.map.length; i++) if (end.map[i] && start.map[i]) { n++; if (start.map[i] === 1) a++; if (end.map[i] === 1) b++; }
    if (!n) return no('nothing_judged');
    if (mode === 'place' && start.airWrong) return no('site_not_clear');
    if (!(gameMs > 0)) return no('no_game_time');
    const share = n / end.solid.total, got = (b - a) / share, min = gameMs / 60000;
    out.right_start = a; out.judged_share = share; out.valid = true;
    out.rate = got / (bots * min);
    out.steady = first && gameMs > first.gameMs ? Math.max(0, got - first.placed) / (bots * (gameMs - first.gameMs) / 60000) : 0;
    return out;
}

module.exports = { HOSTILE, DAYTIME, OWN_CAUSES, deathCause, deathsInLog, verdict, line, fields, rateOf, neverStocked, stockLacks, PreconditionError, holds, countItems, chestItems, preconditions, checkStart, kitList, isEdit, Watch, benchRate, PROGRESS, END, END_OF, END_CODE, endOf, reasonWord, breakdown, result };
