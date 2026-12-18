'use strict';
// T26 test BUILD T (owner 2026-11-21, TASK-20261121-073): a SURVIVAL crew (keep inventory on since 2026-12-15: validity.js) builds a Litematica blueprint on NATURAL terrain of a new random world, Peaceful. The only setup:
// the materials in shulker boxes inside a chest (double chests) on the ground beside the site: the blueprint's items by count (+5 %), temporary blocks (dirt) and tools; the bots put beside it. The job is created and run by the work console's own service
// (createConstruct: the same code as the Litematica page). Judged by the SERVER, cell by cell (`execute if block`): the block and the properties the builder decides must be the blueprint's
// (power, connections, lit, extended, occupied, flowing fluid levels are the world's and are reported apart); a trial passes when the job ends by itself and no cell is wrong. The untouched site
// must fail the same judge (the negative control). (Before 2026-11-21 20:00 a reference copy made by commands was compared: its own lava ran over the sky and made thousands of false differences.)
// The last line of every run is validity.js result (RESULT validity= progress= correct= wrong= ...), and the exit code agrees with it: 0 = valid, complete and correct | 3 = valid, not complete or
// not correct | 4 = stalled | 5 = invalid | 6 = crashed | 2 = a precondition did not hold (TASK-20261216-101). The RESULT line's `end=` is the run's end state, one of a closed set
// (validity.js endOf, TASK-20261218-102): finished | time_up | stalled | invalid | crashed | hung, with `end_why=` for stalled, crashed and hung; `[end]` before it says the same.
//   scripts/t26/run.sh N build_t.js LITEMATIC=/app/tests/fixtures/iron-farm-34.litematic [DIM=nether] [BOTS=8] [LIMIT_MIN=120] [SEED_SITE=n] [CONTROL=noop] [WAIT_FOR=Seia_Y]
//   SCAFFOLDS=n: n scaffolding more in the kit (the crew's own access columns, TASK-092); BUILD_ORDER=/out/<order.jsonl>: the builder follows a planned partial order
//   FLAT=1 [SITE_DY=0]: a superflat world (up.sh N --new --flat): no site draws; the box starts on a chunk corner two chunks from the spawn, its lowest layer SITE_DY above the first air cell
const fs = require('fs');
const T = require('./lib');
const SUP = require('../../src/build/supply');
// PROFILE_AT=minutes: two minutes of CPU profile from then on, written to /out/prof/<RUN>.cpuprofile while the run goes on (a run that never exits writes no --cpu-prof)
if (process.env.PROFILE_AT) {
    const insp = require('inspector'), fs = require('fs'), ses = new insp.Session(); ses.connect();
    setTimeout(() => ses.post('Profiler.enable', () => ses.post('Profiler.start', () => setTimeout(() => ses.post('Profiler.stop', (e, r) => {
        if (!e) { fs.mkdirSync('/out/prof', { recursive: true }); fs.writeFileSync(`/out/prof/${process.env.RUN || 'run'}.cpuprofile`, JSON.stringify(r.profile)); console.log('[build_t] cpu profile written'); }
    }), 120000))), Number(process.env.PROFILE_AT) * 60000).unref();
}
const lit = require('../../src/work/jobs/litematic');
const S = require('../../src/build/state');
const { Target } = require('../../src/build/target');
const V8 = require('./validity');
const RC = require('./reach');
const { judge: judge0, judgeContainers, containerCells } = require('./judge');
const PZ = require('../../src/build/pauses');

const FLAT = process.env.FLAT === '1', SITE_DY = Number(process.env.SITE_DY || 0);
// PROGRESS_MS: wall ms between [progress] lines (default 60000; a long recorded build samples them more often)
const PROGRESS_MS = Math.max(5000, Number(process.env.PROGRESS_MS || 60000));
// Checkpoints and early stop (scripts/sim/msbench.sh, docs/proposed/sim-real/unit-msbench.md "Early stop, checkpoint and resume"); all off unless set:
//   CKPT=<dir>: a checkpoint every CKPT_MIN game minutes (default 5) and when the time is up or the run stops early: the server's `save-all flush` (its SIM_SAVE folder), the host's
//     state.json copied to <dir>/state.json, and <dir>/harness.json (the box, the chest, the job, game ms, placed, right, stats) written last
//   RESUME_FROM=<dir>: a checkpoint to continue from (the world and the host's state are already that checkpoint's: msbench.sh): no stock, no inventories cleared, no site choice,
//     no control; the restored (paused) job is started again; game ms, placed and the time and stats counters go on from the checkpoint's
//   EARLY=1: the run ends with state `stalled` when `placed` has not changed for STALL_MIN game minutes (default 5) after the build's first placement (a resumed run: from its start), and with state `below` when,
//     after WARM_MIN game minutes (default 15), the blocks still to place (total - right of the last survey - placed since it) cannot be placed by GOAL_MIN (game minutes of the whole build; unset: no `below`) at the
//     steady rate so far (placed since the build's first placement per game minute) times MARGIN (default 1.5)
const CKPT = process.env.CKPT || '', CKPT_MIN = Math.max(1, Number(process.env.CKPT_MIN || 5));
const RES = process.env.RESUME_FROM ? JSON.parse(fs.readFileSync(`${process.env.RESUME_FROM}/harness.json`, 'utf8')) : null;
const EARLY = process.env.EARLY === '1', STALL_MIN = Number(process.env.STALL_MIN || 5), WARM_MIN = Number(process.env.WARM_MIN || 15), MARGIN = Number(process.env.MARGIN || 1.5), GOAL_MIN = Number(process.env.GOAL_MIN || 0);
/** `a` + `b` key by key where both are numbers (the counters of a resumed run on top of its checkpoint's); `b`'s other keys as they are. */
const addNum = (a, b) => { const o = { ...(b || {}) }; for (const [k, v] of Object.entries(a || {})) if (typeof v === 'number' && typeof o[k] === 'number') o[k] = v + o[k]; return o; };
const NETHER = (process.env.DIM || 'overworld') === 'nether', BOTS = Math.min(64, Math.max(1, Number(process.env.BOTS || 8))), LIMIT_MIN = Number(process.env.LIMIT_MIN || 120);
const FILE = process.env.LITEMATIC || '/app/tests/fixtures/iron-farm-34.litematic';
// CREW=k (0..3): several crews build at once on one world, each its own site far from the others (sample efficiency, owner 2026-11-23 list 4 problem 9)
const CREW = Math.max(0, Math.min(3, Number(process.env.CREW || 0)));
const names = Array.from({ length: BOTS }, (_, i) => `Bd${T.WORLD}${CREW ? 'mnpq'[CREW - 1] : ''}${i < 12 ? 'abcdefghijkl'[i] : `x${i}`}`);          // (the 13th bot on: x12 .. x63; the MS bench runs 50)
const sleep = T.sleep, strip = T.strip;
const rnd = T.rng(Number(process.env.SEED_SITE || Date.now() % 1e9));
const dimCmd = (c) => (NETHER ? (/^execute /.test(c) ? c.replace(/^execute /, 'execute in minecraft:the_nether ') : `execute in minecraft:the_nether run ${c}`) : c);
const judge = (srv, target) => judge0(srv, target, { sky: !NETHER, sleep, strip, ...(Number(process.env.JUDGE_MAX_CELLS) > 0 ? { maxCells: Number(process.env.JUDGE_MAX_CELLS) } : {}) });
// The throughput bench (scripts/sim/msbench.sh): MSBENCH=1; BENCH_MODE=place: materials are not what is measured (flat clear site, the host gets BUILD_KIT=given) | supply: the normal one
const BENCH = process.env.MSBENCH === '1', MODE = process.env.BENCH_MODE === 'place' ? 'place' : 'supply';
// the containers' judge takes at most this long (wall); above it a fixed choice of containers is judged and its share printed (RESULT containers_share=)
const CONTENTS_JUDGE_MS = 1000 * Number(process.env.CONTENTS_JUDGE_S || 60);
// the run's verdict once it is known (validity.js result): the last line of the output and the exit code
let FINAL = null;
const SK = require('../../src/work/operator/stock');          // the stock's packing, layout and commands (shared with the console's helper chests, service/helper.js)

async function main() {
    const rep = T.reporter(process.env.REPORT || `${FLAT ? 'build_ci' : NETHER ? 'build_t_nether' : 'build_t'}${CREW ? `-c${CREW}` : ''}`);          // the plan line's name (history.js finds the result by it)
    rep.onInvalid = (why) => console.log(V8.result({ valid: false, why, state: 'crashed' }).line);          // (a precondition that did not hold: lib.js ends the run, exit 2)
    const { S: S0, svc, seed, watch: V } = await T.open(names, { teleport: 'off', autoKit: false }, 'peaceful', { subject: 'work', test: 'build_t', weather: process.env.WEATHER !== '1' });
    // no weather for the build (owner's target note 2026-11-29: the test site must not collect snow while the crew works): b081af6 (1.21.1, seed -8020336877539039455) ended with
    // 2 091 snow layers in cells to stay empty and 1 840 clear tasks from them; WEATHER=1 keeps the world's weather
    if (process.env.WEATHER !== '1') { await S0.cmd('weather clear'); await S0.cmd('gamerule do_weather_cycle false'); console.log('[build_t] weather: clear, no weather cycle'); }
    const srv = { cmd: (c) => S0.cmd(dimCmd(c)), must: (c) => S0.must(dimCmd(c)) };
    const bot0 = () => svc.bots.get(names[0]).bot;
    // the bot whose chunks the scans and the judge's readout use: one in the build's dimension, the nearest to the site (b081x5: bot0 had respawned in the Overworld, the
    // temporary-block scan read 44 800 cells as not loaded and the readout named Overworld blocks)
    const viewer = () => { const inDim = (b) => b && b.entity && /nether/.test(String(b.game && b.game.dimension)) === NETHER; const all = names.map((n) => svc.bots.get(n) && svc.bots.get(n).bot).filter(inDim);
        if (!all.length || !M0) return bot0(); const d = (b) => Math.hypot(b.entity.position.x - M0.x, b.entity.position.z - M0.z); return all.sort((a, b) => d(a) - d(b))[0]; };
    let M0 = null;
    for (const n of names) { await S0.must(`gamemode survival ${n}`); if (!RES) await S0.cmd(`clear ${n}`); }          // (a resumed run keeps the inventories of its checkpoint)
    // REGION=x0,y0,z0,x1,y1,z1 (blueprint cells, inclusive): only that box of the blueprint is built (scripts/sim/msb_crop.js; the MS bench's short runs)
    const file = process.env.REGION ? require('../sim/msb_crop').crop(fs.readFileSync(FILE), process.env.REGION) : fs.readFileSync(FILE), parsed = lit.parse(file);
    const placed0 = lit.place(parsed, { pos: { x: 0, y: 0, z: 0 }, rotation: 'NONE', mirror: 'NONE' }, { keepAir: true });
    const [sx, sy, sz] = placed0.bp.size;
    // ---- the site: natural terrain near the spawn (Nether: near the spawn's Nether coordinates), a random direction and distance ----
    const sp = T.spawnPoint(svc, names[0]) || bot0().entity.position;
    // The site choice reads the world through the work service (await, scripts/t26/reads.js: whole columns of the scout's own chunks, read again after every wait that lets chunks load: rd.fresh()),
    // never through the bot object: a Rust bot has no world to read (docs/proposed/bot-rust/test-reads.md). Choosing only: the judge below asks the server.
    const rd = T.reader(svc, { bot: names[0] });
    if (!RES) await S0.must(`gamemode spectator ${names[0]}`);          // (a resumed run: every bot stays where its playerdata put it)                                                 // the site is looked at from above (setup only: no fall)
    const at = (x, y, z) => rd.at(x, y, z);
    // a site on land (Overworld: a farm is not built in the sea; at most a tenth of the footprint's surface water), up to twelve draws
    let cx, cz, dry = false, nY = null, y0;
    const netherY = async () => {
        // somewhere inside the Nether's rock, above the lava sea, under the roof; not a box hanging in the open over the lava sea (nothing to stand on or pillar from, nothing
        // to build down from: a crew placed nothing in 165 min, owner's visual check V8, ha11 w1): the lower third of the box at least 40 % rock
        for (let t = 0; t < 8; t++) {
            y0 = 40 + Math.floor(rnd() * 40);
            let rock = 0, n = 0, fort = 0;
            for (let x = cx - Math.floor(sx / 2); x < cx + sx / 2; x += 3) for (let z = cz - Math.floor(sz / 2); z < cz + sz / 2; z += 3) for (let y = y0; y < y0 + sy / 3; y += 3) { const b = await at(x, y, z); n++; if (b && !/^(air|cave_air|void_air|lava|fire)$/.test(b)) rock++; }
            // not in a fortress (its pillars stood in the box and the chest in its hall, owner's visual check V14)
            for (let x = cx - Math.floor(sx / 2); x < cx + sx / 2; x += 2) for (let z = cz - Math.floor(sz / 2); z < cz + sz / 2; z += 2) for (let y = y0; y < y0 + sy; y += 2) if (/nether_brick/.test((await at(x, y, z)) || '')) fort++;
            console.log(`[build_t] nether height ${y0}: ${rock}/${n} of the lower third is rock, ${fort} fortress blocks around the box`);
            if (fort > 3) continue;          // (inside the box only; another height first)
            if (rock >= 0.4 * n) return y0;
        }
            return null;
    };

    const groundYAt = async (x, z) => { for (let y = 200; y > -65; y--) { const b = await at(x, y, z); if (b && !/^(air|cave_air|void_air|.*_leaves|.*_log|vine|short_grass|tall_grass|snow)$/.test(b)) return y; } return null; };
    // SITE_BIOME=<biome id> (TASK-075, a site with a given kind of trees: old_growth_spruce_taiga, snowy_taiga, dark_forest, jungle, birch_forest ...): the server's `locate biome` from the
    // spawn gives the first draws' centre (each later draw a little farther from it), else the random draw
    let around = null; const SITE_DRAWS = Math.max(1, Math.min(6, Number(process.env.SITE_DRAWS || 1))), dryDraws = [];
    if (process.env.SITE_BIOME && !NETHER) {
        const out = T.strip(await srv.cmd(`execute positioned ${Math.floor(sp.x)} 100 ${Math.floor(sp.z)} run locate biome minecraft:${process.env.SITE_BIOME.replace(/[^a-z_]/g, '')}`)), mm = /\[(-?\d+), [~\-\d]+, (-?\d+)\]/.exec(out);
        console.log(`[build_t] locate biome ${process.env.SITE_BIOME}: ${out.slice(0, 160)}`);
        if (mm) around = { x: Number(mm[1]), z: Number(mm[2]) };
    }
    // SITE_BOX=x,y,z: the box's corner given (the same situation again: a run's world seed with `up.sh N --new --seed S` and its box from the log's 'box' line); no draws
    const FIXED = RES ? [RES.box.x, RES.box.y, RES.box.z] : /^-?\d+,-?\d+,-?\d+$/.test(process.env.SITE_BOX || '') ? process.env.SITE_BOX.split(',').map(Number) : null;          // (a resumed run: its checkpoint's box)
    if (FIXED) { cx = FIXED[0] + Math.floor(sx / 2); cz = FIXED[2] + Math.floor(sz / 2); if (!RES) { await srv.must(`tp ${names[0]} ${cx + 0.5} 250 ${cz + 0.5}`); await sleep(9000); } rd.fresh(); dry = true; console.log(`[build_t] site given: box corner ${FIXED.join(' ')}`); }
    else if (FLAT) {
        if (NETHER) throw new Error('FLAT=1 is for the Overworld');
        cx = ((Math.floor(sp.x) >> 4) + 2) * 16 + Math.floor(sx / 2); cz = (Math.floor(sp.z) >> 4) * 16 + Math.floor(sz / 2);
        await srv.must(`tp ${names[0]} ${cx + 0.5} 0 ${cz + 0.5}`); await sleep(9000); rd.fresh(); dry = true;
    }
    for (let draw = 0; !FIXED && !FLAT && draw < 30; draw++) {
        const ang = CREW * 2.4 + rnd() * 1.2, dist = around ? draw * 24 : 40 + rnd() * 60 + draw * 60 + CREW * 160, base = around || { x: NETHER ? sp.x / 8 : sp.x, z: NETHER ? sp.z / 8 : sp.z };
        cx = Math.floor(base.x + Math.cos(ang) * dist); cz = Math.floor(base.z + Math.sin(ang) * dist);
        await srv.must(`tp ${names[0]} ${cx + 0.5} ${NETHER ? 100 : 250} ${cz + 0.5}`);
        await sleep(NETHER ? 6000 : 9000); rd.fresh();
        // the Nether: a height inside rock at this position, or the next position (the height alone was drawn again and again over one lava cavern, ha25)
        if (NETHER) { nY = await netherY(); if (nY !== null) break; continue; }
        // counted when the site's chunks are in: a draw judged on a third of its surface had no ground at its middle (live 2026-11-22 sK2 w3)
        // powder snow anywhere in the top three blocks of the surface: the draw is refused (bots sank into a snowfield and stood stuck, owner 2026-11-23 problem 6); the margin of 8
        // around the footprint counts too (the crew walks there)
        let wet = 0, n = 0, want = 0, snowy = 0;
        for (let tries = 0; tries < 4; tries++) {
            rd.fresh(); wet = 0; n = 0; want = 0; snowy = 0;
            for (let x = cx - Math.floor(sx / 2) - 8; x < cx + sx / 2 + 8; x += 4) for (let z = cz - Math.floor(sz / 2) - 8; z < cz + sz / 2 + 8; z += 4) {
                const foot = x >= cx - Math.floor(sx / 2) && x < cx + sx / 2 && z >= cz - Math.floor(sz / 2) && z < cz + sz / 2;
                if (foot) want++;
                for (let y = 200; y > -60; y--) { const b = await at(x, y, z); if (b && b !== 'air' && !/leaves|log/.test(b)) { if (foot) { n++; if (/water|ice|kelp|seagrass/.test(b)) wet++; } let ps = false; for (const d of [0, 1, 2]) if ((await at(x, y - d, z)) === 'powder_snow') { ps = true; break; } if (ps) snowy++; break; } }
            }
            console.log(`[build_t] site draw ${draw}: ${cx} ${cz}, ${wet}/${n} of the surface is water, ${snowy} columns of powder snow`);
            if (n >= 0.9 * want && (await groundYAt(cx, cz)) !== null) break;
            await sleep(4000);
        }
        if (n && n >= 0.9 * want && wet / n <= 0.1 && !snowy && (await groundYAt(cx, cz)) !== null) {
            // SITE_DRAWS=k (Overworld): of the first k dry draws the one with the least to clear (tree and terrain cells over the centre's ground, sampled every 4 columns)
            if (SITE_DRAWS > 1 && !NETHER) {
                const g0 = await groundYAt(cx, cz); let cost = 0;
                for (let x = cx - Math.floor(sx / 2); x < cx + sx / 2; x += 4) for (let z = cz - Math.floor(sz / 2); z < cz + sz / 2; z += 4) { let top = null; for (let y = 200; y > -60; y--) { const b = await at(x, y, z); if (b && !/^(air|cave_air|void_air)$/.test(b)) { top = y; break; } } if (top !== null) cost += Math.max(0, top - g0); }
                dryDraws.push({ cx, cz, cost }); console.log(`[build_t] dry draw ${dryDraws.length}/${SITE_DRAWS} at ${cx} ${cz}: ${cost} cells over the centre's ground (sampled)`);
                if (dryDraws.length < SITE_DRAWS) continue;
                const best = dryDraws.sort((a, b) => a.cost - b.cost)[0]; cx = best.cx; cz = best.cz;
                await srv.must(`tp ${names[0]} ${cx + 0.5} 250 ${cz + 0.5}`); await sleep(9000); rd.fresh();
                console.log(`[build_t] site: the dry draw with the least to clear, ${cx} ${cz} (${best.cost})`);
            }
            dry = true; break;
        }
    }
    if (!dry && dryDraws.length) { const best = dryDraws.sort((a, b) => a.cost - b.cost)[0]; cx = best.cx; cz = best.cz; await srv.must(`tp ${names[0]} ${cx + 0.5} 250 ${cz + 0.5}`); await sleep(9000); rd.fresh(); dry = true; }
    // no draw was dry land: the run does not start in the sea (two crews got ocean sites with 55 000 cells of water to fill and drowned, live 2026-11-23 ha8); multi.sh draws again
    if (!NETHER && !dry) throw new Error('no dry site in 30 draws');
    const GROUNDLESS = /^(air|cave_air|void_air|chest|white_shulker_box|.*_leaves|.*_log|.*_wood|vine|short_grass|tall_grass|fern|large_fern|.*_flower|dandelion|poppy|snow|water|lava|bamboo|sugar_cane)$/;
    const groundY = async (x, z, top) => { for (let y = top; y > (NETHER ? 32 : -65); y--) { const n = await at(x, y, z); if (n && !GROUNDLESS.test(n)) return y; } return null; };
    if (NETHER) { if (nY === null) throw new Error('no dry site in 30 draws (nether: open air over the lava sea or a fortress)'); y0 = nY; }
    else if (FIXED) y0 = FIXED[1];
    else if (FLAT) { const g = await groundY(cx, cz, 200); if (g === null) throw new Error('no ground under the flat site'); y0 = g + 1 + SITE_DY; }
    else { const g = await groundY(cx, cz, 200); if (g === null) throw new Error('no ground under the site'); y0 = g + Math.floor(rnd() * 4) - 2; }
    const M = { x: cx - Math.floor(sx / 2), y: y0, z: cz - Math.floor(sz / 2) }; M0 = { x: M.x + sx / 2, z: M.z + sz / 2 };
    const pos = { x: M.x - placed0.origin.x, y: M.y - placed0.origin.y, z: M.z - placed0.origin.z };
    // READS_CROSSCHECK=1 (JS runtime): every cell the site and chest choices read (the footprint and the ring round it, y -60..200) from the bot's own chunks and from the service, at this quiet moment
    if (process.env.READS_CROSSCHECK === '1' && !T.isRust(svc)) await T.crossCheckBox(svc, names[0], { x0: M.x - 26, x1: M.x + sx + 25, y0: NETHER ? 0 : -60, y1: NETHER ? 200 : 200, z0: M.z - 26, z1: M.z + sz + 25 }, 'the site columns');
    const placedBp = lit.place(parsed, { pos, rotation: 'NONE', mirror: 'NONE' }, { keepAir: true }).bp, target = new Target(placedBp, M);
    console.log(`[build_t] seed ${seed} ${NETHER ? 'nether' : 'overworld'} box ${M.x} ${M.y} ${M.z} size ${sx}x${sy}x${sz}; ${[...target.items.values()].reduce((a, b) => a + b, 0)} items, ${target.portals.length} portals`);
    // JUDGE_ONLY=1 with SITE_BOX: the server's judge of what stands there now (a finished run's world, again), nothing built
    if (process.env.JUDGE_ONLY === '1' && FIXED) {
        const J = await judge(srv, target), by = {};
        for (const w of J.wrong) { const k = `${w.want.split('[')[0].replace('minecraft:', '')}${w.phase ? ' (phase)' : ''}`; by[k] = (by[k] || 0) + 1; }
        console.log(`[build_t] judge only: ${J.checked} cells, WRONG ${J.wrong.length} ${JSON.stringify(by)}, dynamic ${J.dynamic.length}, phase ${J.phase.length}`);
        for (const w of J.wrong.slice(0, 80)) console.log(`  wrong ${w.at.map((v, i) => v + [M.x, M.y, M.z][i]).join(' ')} want ${w.want}${w.phase ? ' (phase)' : ''}`);
        // a readout of what stands, no measured run: the line says so and the exit code with it
        const reg = J.counts.wrong ? await T.region(svc, { x0: M.x, x1: M.x + sx - 1, y0: M.y, y1: M.y + sy - 1, z0: M.z, z1: M.z + sz - 1 }, { bot: names[0] }) : null;
        const has = (i) => { const c = target.cell(i), b = reg.at(c.x, c.y, c.z); return b ? b.name : null; };
        FINAL = V8.result({ valid: false, why: 'judge_only', state: J.counts.wrong ? 'control' : 'finished', cells: V8.breakdown(J.bad, has), cellsShare: J.sampled, hasContainers: containerCells(placedBp).length > 0 });
        await svc.stop(); console.log(FINAL.line); process.exit(FINAL.code);
    }
    // materials: the blueprint's items plus the lighter and the buckets, in shulker boxes of 27 stacks, the boxes in a double chest (54 slots, a second double chest if needed)
    const items = new Map([...target.items].map(([k, n]) => [k, Math.ceil(n * 1.05)]));
    // container stacks whose only components are a zero damage (Litematica's unused tools, `tag: {Damage: 0}`): the Rust target makes them goals
    // (rust/aipbot/src/build/contents.rs plain_extra), the frozen JS Target skips them, so they are added to the stock here (bp-survey contents_wrong)
    for (const [k, n] of plainTagged(placedBp)) items.set(k, (items.get(k) || 0) + Math.ceil(n * 1.05));
    if (target.portals.length) items.set('flint_and_steel', Math.max(items.get('flint_and_steel') || 0, 2 + Math.ceil(target.portals.length / 20)));
    // temporary blocks (pillars, bridges, supports, fluid fills): the first scaffold block the blueprint does not use (a blueprint with dirt in it left the crew without any)
    // (the test worlds: pumpkins, owner list 5 Small 4)
    { const tmp = process.env.TEMP_BLOCK ? T.TEMP_BLOCK : SUP.TEMPS.find((n) => !items.has(n)); const rest = [...items].filter(([k]) => k !== tmp); items.clear(); items.set(tmp, Number(process.env.TEMPS || 64 * 96)); for (const [k, v] of rest) items.set(k, v); }          // (first: the first chest holds them, the bots take them before anything else)          // (48 stacks ran out after 16 min, ha19: bridge blocks broken behind fall to the ground and are lost)          // (24 stacks ran out: the crew stood at the chest with 1-4 blocks each, ha11 w3)
    const TEMP_NAME = [...items.keys()][0];
    // SCAFFOLDS=<n>: scaffolding for the crew's own access columns (TASK-092: climbed instead of pillared, dropped by breaking the foot), on top
    // of what the blueprint uses; both arms of an A/B run with the same kit
    if (Number(process.env.SCAFFOLDS || 0) > 0) items.set('scaffolding', (items.get('scaffolding') || 0) + Number(process.env.SCAFFOLDS));
    // tools by the work, not only by the crew: a diamond pickaxe lasts 1 561 blocks; a two-bot Nether crew had 6 for about 25 000 cells of netherrack and dug with bare hands
    // (owner 2026-11-23 V5). The box's volume bounds what is dug.
    // TOOL_VOL=n: the volume the tool counts are drawn from (default the box's; a mostly-air box on flat ground, e.g. the owner's 369 x 57 x 369 main storage, asked for 5 000 pickaxes)
    const vol = Number(process.env.TOOL_VOL || 0) > 0 ? Number(process.env.TOOL_VOL) : sx * sy * sz;
    for (const [tool, n] of [['diamond_pickaxe', BOTS * 3 + Math.ceil(vol / 1500)], ['diamond_shovel', BOTS * 2 + Math.ceil(vol / 8000)], ['diamond_axe', BOTS * 3]]) items.set(tool, n);
    // the Nether: a respawn anchor and glowstone (a bot that dies there respawns at the anchor, not in the Overworld: the crew of a Nether run was left behind there, owner 2026-11-23)
    if (NETHER) { items.set('respawn_anchor', 2); items.set('glowstone', 48); }
    else items.set('red_bed', 4);          // the crew's respawn point beside the chest (a bot that died woke at the world's spawn, hundreds of blocks away)
    // ---- the stock (TASK-20261212-097, design supply.md U0 + U2): one item kind per shulker box, the boxes of a kind side by side, chest 0 = the temporary blocks, tools and beds
    // (what every trip needs), free slots left in every chest (the bots put things back); the chests in one compact block of aisles beside the site, so that many bots stand at
    // different chests at once. BOXES_PER_CHEST=n: slots used per double chest (default 45 of 54; BOXES_PER_CHEST=2 spreads a small blueprint over many chests: scripts/ci/plan-supply.txt).
    // A double chest facing north is LEFT at x and RIGHT at x + 1 (ChestBlock.getConnectedDirection: left = clockwise of facing = east); the old harness had them the other way round,
    // so no pair formed: a bot opened the 27 slots of the left half and never saw the right half's. That is the whole of the missing stacks of the full main-storage run (C2): offline,
    // the old packing's stacks in slots 27..53 of each chest equal need x 1.05 less `supplied` of the [materials] line for every item (observer 12 288, repeater 1 216, white_concrete 21 591 ...).
    const BPC = Math.max(1, Math.min(54, Number(process.env.BOXES_PER_CHEST || 45)));
    const PRIO = [TEMP_NAME, 'diamond_pickaxe', 'diamond_shovel', 'diamond_axe', 'red_bed', 'respawn_anchor', 'flint_and_steel'];
    const { kinds, chestSlots, boxes, stacks, cap0 } = SK.pack(items, { prio: PRIO, perChest: BPC });
    // ---- the chest: on solid ground beside the box, its own cell and two cells over it free (a bot stands on it: a two-high gap wedged the crew's heads in the rock, live 2026-11-22 sF2 w5) ----
    let C = RES ? RES.chest : null;          // (a resumed run: its checkpoint's chest, the stock stands)
    const noLava = async (x, y, z) => { for (let dx = -2; dx <= 3; dx++) for (let dy = -2; dy <= 3; dy++) for (let dz = -2; dz <= 2; dz++) if (/lava/.test((await at(x + dx, y + dy, z + dz)) || '')) return false; return true; };
    const spot = async (x, y, z) => { const n = await at(x, y, z), n2 = await at(x + 1, y, z); if (!(n && n2 && !GROUNDLESS.test(n) && !GROUNDLESS.test(n2))) return false; for (const q of [[0, 1, 0], [0, 2, 0], [0, 3, 0], [1, 1, 0], [1, 2, 0], [1, 3, 0]]) if (!/^(cave_)?air$|^chest$/.test((await at(x + q[0], y + q[1], z + q[2])) || '')) return false; return noLava(x, y, z); };      // the chest not beside lava (bots stand there)
    // the place is judged before anything is set: with the stock standing there, the crew walks from chest 0 to every chest and from each to the site (reach.js), else another place
    const nCh = chestSlots.length, siteBox = { x: M.x, z: M.z, sx, sz }, refused = [];
    const ways = async (c, planned) => {
        const { chests, rect } = SK.layout(nCh, c, SK.sideOf(c, M, sx, sz)), bounds = RC.boundsOf({ rect, y: c.y, box: siteBox }), reg = await T.region(svc, bounds, { bot: names[0] });
        const real = (x, y, z) => RC.solidBlock(reg.at(x, y, z));
        return RC.check(planned ? RC.withStock(real, { rect, y: c.y, chests }) : real, { start: { x: c.x, y: c.y + 1, z: c.z }, chests: chests.map((q) => ({ ...q, double: true })), box: siteBox, bounds });
    };
    const walkable = async (c) => {
        if (refused.length >= 40 || refused.some((q) => Math.abs(q.x - c.x) + Math.abs(q.z - c.z) <= 3)) return false;
        const r = await ways(c, true); if (!r.bad.length) return true;
        if (r.unknown) { console.log(`[build_t] chest place ${c.x} ${c.y} ${c.z}: the ways lead through cells not loaded; judged again before the start`); return true; }
        refused.push(c); console.log(`[build_t] chest place ${c.x} ${c.y} ${c.z} refused: chest ${r.bad[0].x},${r.bad[0].y},${r.bad[0].z}: ${r.bad[0].why} (${r.bad.length} of ${nCh})`); return false;
    };
    for (let wait = 0; wait < 4 && !C; wait++) {
        if (wait) await sleep(5000);
        rd.fresh();
        for (let r = 3; r <= 24 && !C; r++) {
            const ring = []; for (let x = M.x - r; x <= M.x + sx - 1 + r; x++) { ring.push([x, M.z - r]); ring.push([x, M.z + sz - 1 + r]); } for (let z = M.z - r; z <= M.z + sz - 1 + r; z++) { ring.push([M.x - r, z]); ring.push([M.x + sx - 1 + r, z]); }
            for (const [x, z] of ring) {
                if (x + 1 >= M.x && x <= M.x + sx - 1 && z >= M.z && z <= M.z + sz - 1) continue;
                for (let y = M.y + sy; y >= M.y - 8 && !C; y--) if ((await spot(x, y, z)) && (await walkable({ x, y: y + 1, z }))) C = { x, y: y + 1, z };
                if (C) break;
            }
        }
    }
    if (!C) { if (refused.length) throw new V8.PreconditionError(`bad_placement: chest ${refused[0].x},${refused[0].y},${refused[0].z} (and ${refused.length - 1} other places)`); throw new Error('no place for the chest'); }
    // the block: `cols` chests across (3 cells apart: two for the chest, one aisle), rows of at most 50 along the site's side (2 apart: one aisle cell), chest 0 at C and the
    // columns going away from the site, so that the block never reaches into the box
    const side = SK.sideOf(C, M, sx, sz);
    const { cols, alongX, chests, rect } = SK.layout(nCh, C, side);
    // (a box over 256 chunks with its margin is refused by the server: the caller force-loads it in parts first, e.g. /mnt/data/forgeaip-play/msbuild/start.sh)
    { const o = strip(await srv.cmd(`forceload add ${M.x - 16} ${M.z - 16} ${M.x + sx + 16} ${M.z + sz + 16}`)); if (/too many/i.test(o)) console.log(`[build_t] forceload: ${o.slice(0, 120)}`); }
    await srv.cmd(`forceload add ${rect.x0 - 2} ${rect.z0 - 2} ${rect.x1 + 2} ${rect.z1 + 2}`); await T.clock.sleep(3000);
    // (a restart on the same world: the old stock is cleared, never built on: the site choice above treats chests as air; a row of the earlier harness, 2 cells wide along z, goes too,
    // chests only, and only where it cannot run through the box)
    if (!RES) {          // (a resumed run: the stock of its checkpoint stands, as the crew left it)
    if (!alongX) await srv.cmd(`fill ${C.x} ${C.y} ${C.z} ${C.x + 1} ${C.y + 2} ${C.z + 260} minecraft:air replace minecraft:chest`);
    // (a fill that changes nothing is an error answer on the real server: never `must`; an unloaded position is reported)
    const fillAll = async (x0, y0, z0, x1, y1, z1, what) => { const per = Math.max(1, Math.floor(30000 / ((x1 - x0 + 1) * (y1 - y0 + 1)))); for (let z = z0; z <= z1; z += per) { const o = strip(await srv.cmd(`fill ${x0} ${y0} ${z} ${x1} ${y1} ${Math.min(z1, z + per - 1)} ${what}`)); if (/not loaded|Unknown|Incorrect|Expected|Invalid/i.test(o)) console.log(`[build_t] fill ${what}: ${o.slice(0, 100)}`); } };
    await fillAll(rect.x0 - 1, C.y, rect.z0 - 1, rect.x1 + 1, C.y + 4, rect.z1 + 1, 'minecraft:air');               // the block's room: aisles and head room
    await fillAll(rect.x0 - 1, C.y - 1, rect.z0 - 1, rect.x1 + 1, C.y - 1, rect.z1 + 1, 'minecraft:stone keep');   // a floor where the ground has holes
    for (const c of SK.chestCommands(chests)) await srv.must(c);
    const tmp = { x: C.x, y: C.y + 3, z: C.z };
    for (const c of SK.slotCommands(chests, chestSlots, tmp)) await srv.must(c);
    }
    console.log(`[build_t] stock: ${nCh} chests in ${cols} columns x ${Math.ceil(nCh / cols)} rows (${side} side, ${BPC} of 54 slots used per chest, chest 0: ${cap0}), ${chestSlots.reduce((a, c) => a + c.length, 0)} slots, ${boxes.length} boxes of one kind each, block ${rect.x0},${rect.z0} .. ${rect.x1},${rect.z1}`);
    if (process.env.STOCK_LOG === '1') { console.log(`[stock] expected ${JSON.stringify(Object.fromEntries(items))}`); for (const [ci, ch] of chests.entries()) console.log(`[stock] chest ${ci} at ${ch.x} ${ch.y} ${ch.z}: ${chestSlots[ci].length} slots, ${[...new Set(chestSlots[ci].map((sl) => sl.it))].join(',')}`); }
    console.log(`[build_t] chest at ${C.x} ${C.y} ${C.z}: ${boxes.length} shulker boxes, ${stacks} stacks, ${items.size} item types`);
    // ---- the Nether's way back (round 4 of TASK-081): a lit portal pair set up by commands as part of the site, tagged as twins for the console's routes. A bot that respawns in
    // the Overworld (the respawn anchor out of charges: b081x5, one bot left the crew for good, 'no tagged portal leads from overworld to nether') walks to the Overworld gate
    // and through it, survival moves only; vanilla links the gate at 8x to the one beside the chest ----
    let gates = null; if (NETHER && !RES) { try { gates = await gatePair(srv, S0, names[0], at, groundYAt, rd, C, M, [sx, sy, sz], chests); } catch (e) { console.log(`[build_t] portal pair failed: ${e.message}`); } }
    if (gates) console.log(`[build_t] portal pair: nether ${gates.n.x} ${gates.n.y} ${gates.n.z}, overworld ${gates.o.x} ${gates.o.y} ${gates.o.z}`);
    else if (NETHER) console.log('[build_t] portal pair: no place for the Nether gate beside the chest (a bot that respawns in the Overworld stays there)');
    // ---- the crew: beside the chest, survival; the materials chest tagged for the console ----
    let crew = names; const startAt = Object.fromEntries(names.map((n, i) => [n, { x: C.x + 0.3 + (i % 2) * 0.9, y: C.y + 1, z: C.z + 0.5 }]));
    // START_SEED=n (msbench.sh MS_START_SEED, flat site): another sample of the same build. The server's Level.random is moved on (n mod 500 + 1 dropped items draw from it),
    // and the crew starts on other free cells of the stock's block, in another order. Unset: nothing of this runs
    if (!RES && FLAT && /^\d+$/.test(process.env.START_SEED || '')) {
        const seeded = T.rng(Number(process.env.START_SEED)), shuffle = (a) => { for (let i = a.length - 1; i > 0; i--) { const j = Math.floor(seeded() * (i + 1)); [a[i], a[j]] = [a[j], a[i]]; } return a; };
        for (let i = 0; i <= Number(process.env.START_SEED) % 500; i++) { await srv.must(`setblock ${C.x} ${C.y + 4} ${C.z} minecraft:dirt`); await srv.must(`setblock ${C.x} ${C.y + 4} ${C.z} minecraft:air destroy`); }
        const dropped = strip(await srv.cmd('kill @e[type=item]')), cells = [];
        for (let x = rect.x0 - 1; x <= rect.x1 + 1; x++) for (let z = rect.z0 - 1; z <= rect.z1 + 1; z++) if (!chests.some((c) => c.z === z && (x === c.x || x === c.x + 1)) && !(x >= M.x && x < M.x + sx && z >= M.z && z < M.z + sz)) cells.push({ x: x + 0.5, y: C.y, z: z + 0.5 });
        shuffle(cells); crew = shuffle([...names]);
        for (const [i, n] of crew.entries()) startAt[n] = cells[i % cells.length];
        console.log(`[build_t] start seed ${process.env.START_SEED}: ${dropped.slice(0, 60)}; crew ${crew.join(',')} at ${crew.map((n) => `${startAt[n].x},${startAt[n].z}`).join(' ')}`);
    }
    if (!RES) for (const n of crew) await srv.must(`tp ${n} ${startAt[n].x} ${startAt[n].y} ${startAt[n].z}`);
    await S0.must(`gamemode survival ${names[0]}`);          // on top of the chest (two cells of air were checked there); players do not collide
    await T.clock.sleep(5000);
    if (!RES) for (const [i, ch] of chests.entries()) svc.addSite({ name: `mats${i}`, x: ch.x, y: ch.y, z: ch.z, purpose: 'materials', ...(NETHER ? { dim: 'nether' } : {}) });
    if (gates) { svc.addSite({ name: 'gate_n', ...gates.n, purpose: 'portal', dim: 'nether', leads: 'overworld', twin: 'gate_ow' }); svc.addSite({ name: 'gate_ow', ...gates.o, purpose: 'portal', dim: 'overworld', leads: 'nether', twin: 'gate_n' }); }
    // JUDGE=cells: the cells only, not the containers' contents (the bench). JUDGE=0: a smoke run (the temporary-block scan only): no cell-by-cell judge before or after (each takes minutes on a 48 x 60 x 48 box); such a trial never passes
    const NOJUDGE = process.env.JUDGE === '0', skip = { wrong: [], dynamic: [], phase: [], checked: 0 };
    const control = NOJUDGE || RES ? { wrong: [{}], counts: { wrong: 1 } } : await judge(srv, target), controlFails = control.wrong.length > 0;
    // what was right before the first block (the bench takes it off): a resumed run has its checkpoint's
    if (RES && fs.existsSync(`${process.env.RESUME_FROM}/start.bin.gz`)) { control.map = require('zlib').gunzipSync(fs.readFileSync(`${process.env.RESUME_FROM}/start.bin.gz`)); control.airWrong = RES.startAirWrong || 0; }
    if (control.solid) console.log(`[judge] start: ${control.solid.right}/${control.solid.total} of the blueprint's non-air cells right, ${control.airWrong} cells to stay empty hold something`);
    console.log(RES ? `[build_t] negative control: not judged (resumed from ${process.env.RESUME_FROM})` : `[build_t] negative control: the untouched site has ${control.counts.wrong} wrong cells`);
    await T.say(S0, `build_t: ${BOTS} bots build ${parsed.meta.name} at ${M.x} ${M.y} ${M.z}${NETHER ? ' (nether)' : ''}`);
    // WAIT_FOR=<player>: everything is set up (site, chest, bots); the build starts when that player is on the server, so it can be watched from its first block
    if (process.env.WAIT_FOR) {
        const who = process.env.WAIT_FOR;
        console.log(`[build_t] waiting for ${who} to join (site ${M.x} ${M.y} ${M.z}${NETHER ? ' in the nether' : ''}, chest ${C.x} ${C.y} ${C.z})`);
        for (;;) { const l = String(await S0.cmd('list')); if (new RegExp(`\\b${who}\\b`).test(l)) break; await sleep(3000); }
        console.log(`[build_t] ${who} is on the server: the build starts`);
        await T.say(S0, `build_t: the build starts now (site ${M.x} ${M.y} ${M.z}${NETHER ? ' in the nether' : ''}, chest ${C.x} ${C.y} ${C.z})`);
    }
    // the event loop's delay (a blocked loop delays every bot's keep-alive: the ping the owner sees, problem 5)
    const lag = require('perf_hooks').monitorEventLoopDelay({ resolution: 20 }); lag.enable();
    // temporary blocks around the site before the build (TASK-20261125-075): the end scan counts only cells that hold one now and did not before (natural dirt, pumpkins stay out)
    const scan0 = await scanTemps(svc, names[0], target, M, [sx, sy, sz], tempNames(target, null));
    if (process.env.READS_CROSSCHECK === '1' && !T.isRust(svc)) await T.crossCheckBox(svc, names[0], { x0: M.x - 24, x1: M.x + sx + 23, y0: M.y - 16, y1: M.y + sy + 15, z0: M.z - 24, z1: M.z + sz + 23 }, 'the temp scan area before');
    console.log(`[build_t] temp scan before: ${scan0.cells.length} cells of ${[...scan0.names].join(',')} around the site (${scan0.unloaded} not loaded)`);
    // what the box holds before the first block (RESULT: unbuilt = still that); a resumed run has its first segment's from the checkpoint
    const before = RES && RES.beforeNames ? { names: RES.beforeNames, at: new Uint16Array(new Uint8Array(require('zlib').gunzipSync(fs.readFileSync(`${process.env.RESUME_FROM}/before.bin.gz`))).buffer) } : boxBefore(scan0.reg, target);
    scan0.reg = null;
    // the run counts from here (validity.js): every bot online, alive, beside the chest, every chest with what was put in; a resumed run goes on as its checkpoint left it
    const perChest = (c) => { const m = {}; for (const sl of c) for (const st of sl.loose ? [sl.loose] : sl.box) m[st.it] = (m[st.it] || 0) + st.n; return m; };
    // what the blueprint needs is in the stock (V.start reads every chest back against what was put in): an item missing here is the harness's fault, no measurement of the builder
    if (!RES) {
        const has = new Map(), need = new Map(target.items);
        for (const [k, n] of plainTagged(placedBp)) need.set(k, (need.get(k) || 0) + n);
        for (const sl of chestSlots) for (const [k, n] of Object.entries(perChest(sl))) has.set(k, (has.get(k) || 0) + n);
        const lacks = V8.stockLacks(need, has);
        if (lacks.length) throw new V8.PreconditionError(`the stock lacks ${lacks.map(([k, h, n]) => `${k} (${h} of ${n})`).join(', ')}`);
    }
    await V.start(RES ? {} : { bots: Object.fromEntries(names.map((n) => [n, { at: process.env.START_SEED && FLAT ? startAt[n] : { x: C.x + 0.5, y: C.y + 1, z: C.z + 0.5 } }])), chests: chests.map((c, i) => ({ ...c, double: true, pre: NETHER ? 'execute in minecraft:the_nether run ' : '', items: perChest(chestSlots[i]) })),
        // the real world now: what cannot be read is said, not judged
        walk: async () => { let r; for (let i = 0; i < 4; i++) { r = await ways(C, false); if (!r.unknown) return r.bad; await T.clock.sleep(3000); } console.log(`[build_t] the ways to the chests could not be judged: cells not loaded (chest ${r.bad[0].x},${r.bad[0].y},${r.bad[0].z})`); return []; } });
    let bench = null;
    const t0 = Date.now(); let state = 'control', job = null, err = null, endWhy = null;          // endWhy: the cause of an end other than finished or time up (validity.js endOf)
    // the job is read through the work service (jobDetail, BOT-RUST-v1 section 8), never through the in-process object: the same reads on both runtimes. `B(o)` is the build's detail
    // (src/work/service/construct.js buildDetail), `jobState()` the job's state.
    const B = async (o = {}) => (await svc.jobDetail(job.id, { build: true, ...o })).build;
    const jobState = async () => (await svc.jobDetail(job.id)).state;
    if (!T.CONTROL) {
        try {
            if (RES) { job = { id: RES.job }; await svc.startJob(RES.job); console.log(`[resume] job ${RES.job} started again from ${process.env.RESUME_FROM}: at the stop game min ${(RES.gameMs / 60000).toFixed(1)} placed ${RES.placed} right ${RES.right}/${RES.total}; game_ms=${RES.gameMs} first_ms=${RES.first ? RES.first.gameMs : -1} first_placed=${RES.first ? RES.first.placed : 0}`); }
            else job = await svc.createConstruct({ file, placement: { pos, rotation: 'NONE', mirror: 'NONE' }, name: parsed.meta.name, bots: crew, start: true, dim: NETHER ? 'nether' : 'overworld' });
            let last = 0, lastCk = Date.now(); const limit = T.budget(bot0, LIMIT_MIN);                  // game minutes (lib.js budget: the same game time at every tick rate)
            // game ms of the whole build (a resumed run goes on from its checkpoint's), the build's first placement, this run's last change of `placed`
            const G0 = RES ? RES.gameMs : 0; let first = RES ? RES.first || null : null, smp = null, seen = null;
            // (a resumed run: its stall clock starts at the resume plus the build's own start-up, the game ms to its first placement: the survey and the first supply trip come again)
            let moved = RES ? { gameMs: G0 + (first ? first.gameMs : 0), placed: RES.placed, real: true } : null;
            const progress = async () => { const b = await B({ reset: true, sinceMs: 60000 }), s0 = b.status, gNow = G0 + Date.now() - t0;
                const s = { ...s0, stats: addNum(RES && RES.stats, s0.stats), time: addNum(RES && RES.time, s0.time) }, placed = Number(s.stats.placed || 0);
                if (!first && placed > 0) first = { gameMs: gNow, placed };
                // (a site cleared in parts, build/job/ground.rs: units the pit digs while nothing is placed are progress too)
                const dug = b.pit ? b.pit.round * 1e6 + b.pit.done : 0;
                if (moved && dug !== moved.dug && placed === moved.placed) { moved.gameMs = gNow; moved.dug = dug; }
                if (!moved || placed !== moved.placed) moved = { gameMs: gNow, placed, dug, real: placed > 0 };          // (a resumed build has had its first placement: its stall clock runs from the resume)
                // the blocks still to place: `right` is the last survey's count (the job surveys at its start), so what was placed since that survey comes off it
                if (!seen || s.right !== seen.right) seen = { right: s.right, placed };
                // (R6, TASK-20261218-102: a job that has not surveyed reports right 0 of the whole box, air included (369 x 57 x 369 = 7,761,177 for the main storage, every whole-blueprint
                // sweep run): then the judge's own start count of the blueprint's non-air cells stands in, what was not right at the start minus what was placed since. A job that has
                // surveyed keeps the survey's count of the box (its wrong cells, air included): the placed count goes past the need when cells are placed twice, which would project 0 left)
                const own = control.solid && s.right === 0;
                const rate = first && gNow > first.gameMs ? (placed - first.placed) / ((gNow - first.gameMs) / 60000) : 0, todo = own ? Math.max(0, control.solid.total - control.solid.right - placed) : Math.max(0, s.total - s.right - (placed - seen.placed));
                const projected = rate > 0 ? gNow / 60000 + todo / rate : null;
                smp = { gameMs: gNow, placed, right: s.right, total: s.total, stats: s.stats, time: s.time, rate, todo, projected }; const lagMs = (lag.max / 1e6).toFixed(0), lagP = (lag.percentile(99) / 1e6).toFixed(0); lag.reset(); console.log(`[progress ${Math.round((Date.now() - t0) / 60000)} min] lag max ${lagMs} ms p99 ${lagP} ms stage ${s.stage} right ${s.right}/${s.total} work ${JSON.stringify(s.work)} claimed ${s.claimed} parked ${s.parked} frontier ${s.frontier} time ${JSON.stringify(s.time)} stats ${JSON.stringify(s.stats)} temps ${tempsLine(b.temps)}${b.pit ? ` pit ${JSON.stringify(b.pit)}` : ''} survey ${surveyLine(b.history)} gameMs ${gNow}${projected !== null ? ` projected ${projected.toFixed(1)}` : ''}`); console.log(`[pauses ${Math.round((Date.now() - t0) / 60000)} min] ${JSON.stringify(b.pauses)}`); return smp; };
            // the checkpoint (CKPT): the world saved by the server, the host's state.json kept beside it, harness.json last (msbench.sh reads it on RESUME)
            const ckpt = async (why) => {
                if (!CKPT || !smp) return;
                try {
                    const o = strip(await S0.cmd('save-all flush')); await svc.save();
                    if (fs.existsSync(`${CKPT}/data/state.json`)) fs.copyFileSync(`${CKPT}/data/state.json`, `${CKPT}/state.json`);
                    const h = { v: 1, why, run: require('path').basename(CKPT), from: RES ? RES.run : null, job: job.id, box: M, chest: C, size: [sx, sy, sz], bots: names, region: process.env.REGION || '', seed, first, startAirWrong: control.airWrong || 0, beforeNames: before.names, ...smp };
                    if (control.map && !fs.existsSync(`${CKPT}/start.bin.gz`)) fs.writeFileSync(`${CKPT}/start.bin.gz`, require('zlib').gzipSync(control.map));
                    if (!fs.existsSync(`${CKPT}/before.bin.gz`)) fs.writeFileSync(`${CKPT}/before.bin.gz`, require('zlib').gzipSync(Buffer.from(before.at.buffer)));
                    fs.writeFileSync(`${CKPT}/harness.json.tmp`, JSON.stringify(h)); fs.renameSync(`${CKPT}/harness.json.tmp`, `${CKPT}/harness.json`);
                    console.log(`[ckpt] ${why}: game min ${(smp.gameMs / 60000).toFixed(1)} placed ${smp.placed} right ${smp.right}/${smp.total} -> ${CKPT} (${o.replace(/\s+/g, ' ').slice(0, 80)})`);
                } catch (e) { console.log(`[ckpt] ${why}: failed: ${e.message}`); }
            };
            // EARLY=1: stalled (no change of `placed` for STALL_MIN after this run's first placement) or below (the rest cannot be placed by GOAL_MIN at the steady rate x MARGIN)
            const early = () => {
                if (!EARLY || !smp) return null;
                if (moved && moved.real && smp.gameMs - moved.gameMs >= STALL_MIN * 60000) return { state: 'stalled', why: `placed ${smp.placed} unchanged for ${((smp.gameMs - moved.gameMs) / 60000).toFixed(1)} game min` };
                const left = GOAL_MIN - smp.gameMs / 60000;
                if (GOAL_MIN > 0 && smp.gameMs >= WARM_MIN * 60000 && first && smp.rate * MARGIN * left < smp.todo) return { state: 'below', why: `${smp.todo} blocks to place in ${left.toFixed(1)} game min at ${smp.rate.toFixed(1)}/min x ${MARGIN}` };
                return null;
            };          // gameMs (game milliseconds since the job started) is the exact minute count scripts/sim/msbench.sh divides by
            while (!limit.over()) {
                const js = await jobState();
                if (T.isTerminal(js)) { state = js; break; }
                if (Date.now() - last > PROGRESS_MS) {
                    last = Date.now(); await progress();
                    const e = early(); if (e) { state = e.state; endWhy = `${e.state}: ${e.why}`; console.log(`[early] state=${e.state} game_min=${(smp.gameMs / 60000).toFixed(1)} placed=${smp.placed} right=${smp.right}/${smp.total} rate=${smp.rate.toFixed(2)} projected_min=${smp.projected === null ? 'none' : smp.projected.toFixed(1)}: ${e.why}`); break; }
                    if (CKPT && Date.now() - lastCk >= CKPT_MIN * 60000) { lastCk = Date.now(); await ckpt('periodic'); }
                }
                await T.clock.sleep(2000);
            }
            // the bench: the crew stops before the numbers are read, else it goes on placing while the server's judge reads (the minutes end here)
            if (BENCH && !T.isTerminal(state)) { try { await svc.pauseJob(job.id); } catch (e) { console.log(`[build_t] pause: ${e.message}`); } }
            if (BENCH || CKPT) await progress();          // the last [progress] line carries the final numbers (scripts/sim/msbench.sh)
            if (smp) bench = { gameMs: smp.gameMs, placed: smp.placed, first };
            // the last checkpoint at the numbers of that line, then no more saves (the crew works on while the judge reads: the checkpoint stays as it was)
            if (CKPT) { await ckpt(state === 'control' ? 'limit' : state); await S0.cmd('save-off').catch(() => {}); }
            if (state === 'control') state = 'timeout';
            // the time is over before the build: the crew takes its temporary blocks away first (WRAP_MIN, default 10; owner list 5 Large 1: a clean site at the end of every run)
            if (state === 'timeout' && Number(process.env.WRAP_MIN ?? 10) > 0) {
                const tw = Date.now(), wrapLim = T.clock.limit(Number(process.env.WRAP_MIN ?? 10) * 60000); await svc.wrapJob(job.id);   // WRAP_MIN: game minutes (T.clock.limit, wall as the guard)
                // (until the ledger has stayed empty for 10 s: a bot that pillared toward a last block after the count first touched 0 left that pillar, bt075c w2; then the crew is
                // paused, so that nobody lays a block while the judge and the scan run)
                let quiet = 0;
                while (!wrapLim.over() && !T.isTerminal(await jobState()) && quiet < 5) {
                    const say = (Date.now() - tw) % 60000 < 2100, b = await B({ reset: say });
                    quiet = b.open ? 0 : quiet + 1;
                    if (say) console.log(`[wrap ${Math.round((Date.now() - tw) / 60000)} min] temps ${tempsLine(b.temps)} work ${JSON.stringify(b.status.work)}`);
                    await T.clock.sleep(2000);
                }
                if ((await jobState()) === 'running' && svc.pauseJob) { try { await svc.pauseJob(job.id); await T.clock.sleep(3000); } catch (_) { /* informational */ } }
                // (each bot takes its own blocks away as it leaves the crew, drive.js LEAVE_MS: until the ledger has not changed for 6 s, at most 40 s)
                { const tp = T.clock.limit(40000); let n0 = -1, same = 0; while (!tp.over() && same < 3) { const n1 = (await B()).open; same = n1 === n0 ? same + 1 : 0; n0 = n1; await T.clock.sleep(2000); } }
                console.log(`[wrap] ${Math.round((Date.now() - tw) / 1000)} s: ${(await B()).open} temporary blocks left in the ledger, job ${await jobState()}`);
            }
        } catch (e) { err = e.message; state = 'error'; endWhy = `error ${String(e.message).slice(0, 60)}`; console.error(e); }
    }
    // the run is over (validity.js): what the stock never had, a tool kind the crew has none left of; nothing after this line is measured
    const evs = [];
    if (job && !err) {
        const wanted = new Set([...target.items.keys(), ...target.palette.map((q) => q && S.bare(q.name)).filter(Boolean)]); if (wanted.has('water')) wanted.add('water_bucket'); if (wanted.has('lava')) wanted.add('lava_bucket');
        try { evs.push(...V8.neverStocked((await B({ leftover: true })).leftover.byWhy, new Set(items.keys()), wanted)); } catch (e) { console.log(`[validity] stock: ${e.message}`); }
        for (const t of ['diamond_pickaxe', 'diamond_shovel', 'diamond_axe']) {
            let n = 0; for (const b of names) { n += await V8.holds(S0, b, t); if (n) break; }
            if (!n) for (const c of chests) { n += (await V8.chestItems(S0, { ...c, double: true, pre: NETHER ? 'execute in minecraft:the_nether run ' : '' })).get(t) || 0; if (n) break; }
            if (!n) evs.push({ kind: 'lost_tool', what: `${t} (none left in the crew's packs and chests)` });
        }
    }
    const verdict = await V.end(evs);
    for (const l of svc.log.filter((e) => /job j/.test(e.msg || e.message || '')).slice(-40)) console.log(`[log] ${l.msg || l.message}`);
    await T.clock.sleep(8000);                                                                                     // the circuit and the fluids settle
    // ---- the judge: every cell of the box, asked of the server ----
    const tj = T.clock.wall(), J = NOJUDGE ? skip : await judge(srv, target), wrong = J.wrong, dynamic = J.dynamic, strict = J.wrong.length === 0 && J.dynamic.length === 0;
    if (J.solid) console.log(`[judge] end: ${J.solid.right} right, ${J.solid.wrong} wrong of ${J.solid.total} non-air cells, ${J.airWrong} cells to stay empty hold something, columns judged ${(100 * J.sampled).toFixed(1)} %, ${Math.round((T.clock.wall() - tj) / 1000)} s wall`);
    // the bench's line of numbers (msbench.sh prints it): from the cells the server confirms
    if (BENCH) console.log(`[bench] ${JSON.stringify(V8.benchRate({ start: control, end: J, bots: BOTS, gameMs: bench && bench.gameMs, first: bench && bench.first, mode: MODE, verdict }))}`);
    const wrongBy = {}; for (const w of wrong) { const k = w.want.replace(/\[.*$/, ''); wrongBy[k] = (wrongBy[k] || 0) + 1; }
    const dynBy = {}; for (const w of dynamic) { const k = w.want.replace(/\[.*$/, ''); dynBy[k] = (dynBy[k] || 0) + 1; }
    const b0 = job ? await B() : null, res = b0 ? b0.result : null, st = b0 ? b0.status : null;
    // every temporary block left standing, found by the scan (the server's chunk data as a client holds it) and each given its cause by the job's ledger (a/b/c/d)
    const VB = viewer(); console.log(`[build_t] scans and readout from ${VB.username} (${VB.game && VB.game.dimension})`);
    const temps = await tempReport(svc, VB.username, target, M, [sx, sy, sz], job ? B : null, scan0);
    console.log(`[temps] ${JSON.stringify(temps.summary)}`);
    console.log(`[pauses] ${JSON.stringify(job ? (await B()).pauses : PZ.table())}`);
    if (job) { const lo = (await B({ leftover: VB.username })).leftover; console.log(`[left] ${lo.n} tasks: ${JSON.stringify(lo.byWhy)}`); for (const c of lo.cells.slice(0, 60)) console.log(`  left ${c.k} ${c.kind || ''} ${c.block || ''}: ${c.why}${c.fails ? ` x${c.fails}` : ''}`); }
    for (const c of temps.cells.slice(0, 20)) console.log(`  temp ${c.x},${c.y},${c.z} ${c.name} ${c.cause}: ${c.why}`);
    console.log(`[judge] ${J.checked} cells checked; WRONG ${J.counts ? J.counts.wrong : 0} ${JSON.stringify(wrongBy)}; right in what the builder decides but not in what the world decides (power, connections, flows): ${dynamic.length} ${JSON.stringify(dynBy)}; cells in front of pistons in the other phase: ${J.phase.length}`);
    // what each wrong cell holds (a bot's chunks): a temporary block, natural ground, a fluid (hc1 could not tell its 3 000-7 000 wrong air cells apart)
    const wReg = wrong.length ? await T.region(svc, { x0: M.x, x1: M.x + sx - 1, y0: M.y, y1: M.y + sy - 1, z0: M.z, z1: M.z + sz - 1 }, { bot: VB.username }) : null;
    const wrongHas = {}; for (const w0 of wrong) { const b = wReg.at(M.x + w0.at[0], M.y + w0.at[1], M.z + w0.at[2]); w0.has = b ? b.name : null; const k = `${w0.want.replace(/\[.*$/, '').replace('minecraft:', '')} <- ${w0.has}`; wrongHas[k] = (wrongHas[k] || 0) + 1; }
    console.log(`[judge] wrong cells by what they hold: ${JSON.stringify(Object.entries(wrongHas).sort((a, b) => b[1] - a[1]).slice(0, 30))}`);
    { // three cells of every kind of mistake, then the first 40
        const n = {}, ex = wrong.filter((w) => { const k = `${w.want}|${w.has}`; n[k] = (n[k] || 0) + 1; return n[k] <= 3; });
        console.log(`[judge] examples: ${ex.slice(0, 120).map((w) => `${w.at.join(',')} ${w.want} <- ${w.has}`).join('; ').replace(/minecraft:/g, '')}`);
    }
    if (process.env.JUDGE_ALL === '1') console.log(`[judge] all: ${wrong.map((w) => `${w.at.join(',')}${/(^|:)air/.test(w.has) ? '' : '!'}`).join(' ')}`);   // every wrong cell (! = another block stands there)
    if (process.env.JUDGE_ALL === '1') console.log(`[judge] other state: ${dynamic.map((w) => `${w.at.join(',')} ${w.want}`).join('; ').replace(/minecraft:/g, '')}`);   // every cell right but for what the world decides
    for (const w of wrong.slice(0, 40)) console.log(`  wrong ${w.at.join(',')} want ${w.want} has ${w.has}`);
    // the containers' contents (the blueprint's block-entity Items, owner addendum 3): every stack of every container the blueprint fills, renamed ones included, and nothing
    // beside them: slot, item, count and custom name from the server (judge.js judgeContainers); JUDGE=cells: not asked, RESULT says judged=cells
    const inBp = containerCells(placedBp).length, tc = T.clock.wall();
    const CJ = NOJUDGE || process.env.JUDGE === 'cells' ? null : await judgeContainers(srv, placedBp, M, { budgetMs: CONTENTS_JUDGE_MS, wall: () => T.clock.wall(), strip });
    if (CJ && CJ.total) {
        console.log(`[judge] contents: ${CJ.checked} containers checked; WRONG ${CJ.wrong.length}; of ${CJ.total} in the blueprint (${(100 * CJ.checked / CJ.total).toFixed(1)} %), ${Math.round((T.clock.wall() - tc) / 1000)} s wall; ${Object.entries(CJ.kinds).map(([k, n]) => `${k}=${n}`).join(' ')}`);
        for (const w of CJ.wrong.slice(0, process.env.JUDGE_ALL === '1' ? undefined : 20)) console.log(`  contents ${w.at} ${w.kind}${w.named ? ' (renamed items only)' : ''} want ${w.want} has ${w.has}`);
        const SJ = CJ.stacks; console.log(`[judge] stacks: right ${SJ.right}/${SJ.total} renamed ${SJ.renamedRight}/${SJ.renamed} containers ${CJ.checked}`); for (const w of SJ.wrong.slice(0, 20)) console.log(`  stack ${w.at} slot ${w.slot} want ${w.want} has ${w.has}`);
    }
    // ---- the verdict: valid? how far? correct? (validity.js result; its line is the run's last, its code the exit code) ----
    const hasNow = (i) => { const c = target.cell(i), b = wReg.at(c.x, c.y, c.z); return b ? b.name : null; };
    const cells = NOJUDGE ? null : V8.breakdown(J.bad, hasNow, (i) => before.names[before.at[i]]);
    // an untouched site that passes the judge measures nothing
    const valid = verdict.valid && controlFails;
    FINAL = V8.result({ valid, ...(verdict.valid ? { why: valid ? null : 'negative_control_passed' } : { why: verdict.why, bot: verdict.bot, at: verdict.at }), state, endWhy, cells, cellsShare: NOJUDGE ? 1 : J.sampled,
        containers: CJ ? { wrong: CJ.wrong.length, checked: CJ.checked, total: CJ.total, kinds: CJ.kinds } : null, hasContainers: inBp > 0, ownDeaths: verdict.own.length });
    const pass = FINAL.code === 0;
    const bEnd = job ? await B({ leftover: true }) : null;
    rep.trial(`${parsed.meta.name}${NETHER ? '@nether' : ''}`, pass, { state, end: FINAL.end, endWhy: FINAL.endWhy, err, minutes: Math.round((Date.now() - t0) / 6000) / 10, strict, wrong: wrong.length, wrongBy, wrongHas, wrongCells: wrong.slice(0, Number(process.env.WRONG_LIST || 80)), dynamic: dynamic.length, dynamicBy: dynBy, dynamicCells: dynamic.slice(0, 40), phaseCells: J.phase.length, contents: CJ ? { checked: CJ.checked, total: CJ.total, kinds: CJ.kinds, wrong: CJ.wrong.length, cells: CJ.wrong.slice(0, 40) } : null, stacks: CJ ? { total: CJ.stacks.total, right: CJ.stacks.right, renamed: CJ.stacks.renamed, renamedRight: CJ.stacks.renamedRight, cells: CJ.checked } : null, verdict: FINAL.line, controlFails, box: M, size: [sx, sy, sz], chest: C, boxes: boxes.length, result: res, status: st, history: bEnd ? bEnd.history : null, temps: { ...temps.summary, cells: temps.cells.slice(0, 200) }, pauses: bEnd ? bEnd.pauses : PZ.table(), leftover: bEnd ? bEnd.leftover : null, seed });
    rep.write({ seed, file: FILE, required: '100 %', ...(verdict.valid && !valid ? { valid: false, invalid_why: 'negative_control_passed' } : {}) });
    await srv.cmd(`forceload remove ${M.x - 16} ${M.z - 16} ${M.x + sx + 16} ${M.z + sz + 16}`);
    await svc.stop(); console.log(`[end] ${FINAL.end}${FINAL.endWhy ? ` ${FINAL.endWhy}` : ''}`); console.log(FINAL.line); process.exit(FINAL.code);
}

/** The names a temporary block can have on this site: the crew's choices that the blueprint does not use, the operator's TEMP_BLOCK (pumpkins on the test worlds), and every item the ledger saw
 *  (`items`: the ledger's items as the work service reports them, or null). */
function tempNames(target, items) {
    // the test worlds: the operator's block is the only temporary block (pumpkins); natural names would count grass turned to dirt as a leftover
    const only = require('../../src/work/bot/tempblocks').only(); if (only.length) return new Set(only);
    const out = new Set([...SUP.TEMPS.filter((n) => !target.items.has(n)), ...String(process.env.TEMP_BLOCK || '').split(',').map((x) => x.trim().replace(/^minecraft:/, '')).filter(Boolean)]);
    if (items) for (const it of items) out.add(it);
    out.delete('unknown');
    return out;
}

/** Cells around the box (24 across, 16 up and down) holding one of the temporary-block names, read from one bot's chunks through the work service (T.region); a box cell whose blueprint has that very block does not count. */
async function scanTemps(svc, botName, target, M, size, names) {
    const cells = [], R = 24, H = 16; let unloaded = 0;
    const box = { x0: M.x - R, x1: M.x + size[0] + R - 1, y0: M.y - H, y1: M.y + size[1] + H - 1, z0: M.z - R, z1: M.z + size[2] + R - 1 }, reg = await T.region(svc, box, { bot: botName });
    for (let x = box.x0; x <= box.x1; x++) for (let z = box.z0; z <= box.z1; z++) for (let y = box.y0; y <= box.y1; y++) {
        const b = reg.at(x, y, z);
        if (!b) { unloaded++; continue; }
        if (!names.has(b.name)) continue;
        if (target.inside(x, y, z) && S.bare(target.stateOf(target.idx(x, y, z)).name) === b.name) continue;
        cells.push({ x, y, z, name: b.name });
    }
    return { cells, unloaded, names, reg };
}

/**
 * The end scan against the one before the build, each cell found classified by the job's ledger; the ledger's own counts and the most blocks a bot held at once. `read(o)` is the
 * build's detail through the work service (build_t's B: jobDetail with o), null without a job.
 */
async function tempReport(svc, botName, target, M, size, read, scan0) {
    const before = new Set(scan0.cells.map((c) => `${c.x},${c.y},${c.z}`));
    const only = require('../../src/work/bot/tempblocks').only().length > 0;
    const sc = await scanTemps(svc, botName, target, M, size, tempNames(target, read && !only ? (await read({ items: true })).items : null)), found = sc.cells.filter((c) => !before.has(`${c.x},${c.y},${c.z}`));
    const d = read ? await read({ cells: found.map((c) => [c.x, c.y, c.z]) }) : null;
    const cells = found.map((c, i) => ({ ...c, ...(d ? d.classified[i] : { cause: '?', why: 'no ledger' }) }));
    const table = d ? T.tempTable(d.classified) : null, L = d ? d.temps : null;
    const inBox = cells.filter((c) => target.inside(c.x, c.y, c.z)).length;
    return { cells, summary: { left: cells.length, inBox, outside: cells.length - inBox, unloaded: sc.unloaded, names: [...sc.names], table, ledger: L, peakByBot: d ? d.peakByBot : null, looseByBot: d ? d.looseByBot : null } };
}

/** The last survey of the build's history for the progress line: how many surveys, when (ms of the job), right, dynamic, unknown, parked. */
function surveyLine(h) {
    if (!Array.isArray(h) || !h.length) return 'null';
    const l = h[h.length - 1];
    return JSON.stringify({ n: h.length, t: l.t, why: l.why, right: l.right, dynamic: l.dynamic, unknown: l.unknown, parked: l.parked });
}

/** The ledger's minute for the progress line: blocks standing, due, the most one bot held at once in the last minute (and ever), placements and removals so far. `s`: the ledger's
 *  status as the build's detail gives it (read with reset: the peaks start a new period). */
function tempsLine(s) {
    if (!s) return '{}';
    return JSON.stringify({ inPlace: s.inPlace, pending: s.pending, due: s.due, kept: s.kept, loose: s.loose, looseEver: s.looseEver, looseOver2s: s.looseOver2s, looseHow: s.looseHow, peak: s.peak, peakEver: s.peakEver, over2: s.over2, placed: s.n.placed, removed: s.n.removed, never: s.n.never, orphaned: s.n.orphaned, shapes: s.n.shapes || {}, shapesLate: s.n.shapesLate || {}, failed: s.n.failed, byHow: s.byHow });
}

/**
 * The Nether's portal pair (test setup by commands): a 4 x 5 obsidian frame lit with nether_portal[axis=x] in a pocket cleared beside the chest (stone floor, a corridor of
 * two cells to the chest), outside the box and three cells round it, no lava within two; its Overworld twin at 8 x its coordinates on the ground there (the scout reads the
 * ground and comes back). Returns { n, o } (the lower portal cell of each) or null.
 */
async function gatePair(srv, S0, scout, at, groundYAt, rd, C, M, [sx, sy, sz], chests) {
    const near = (x, y, z) => x >= M.x - 3 && x <= M.x + sx + 2 && z >= M.z - 3 && z <= M.z + sz + 2 && y >= M.y - 3 && y <= M.y + sy + 2;
    let G = null;
    const byChest = (x, y, z) => chests.some((ch) => x >= ch.x - 1 && x <= ch.x + 2 && z >= ch.z - 1 && z <= ch.z + 1 && y >= ch.y - 1 && y <= ch.y + 3);
    for (const [dx, dz] of [[0, -5], [-6, 0], [6, 0], [-6, -5], [6, -5], [0, -8], [-6, 5], [0, 7 + 2 * chests.length]]) {
        const g = { x: C.x + dx, y: C.y, z: C.z + dz }; let ok = true;
        for (let x = g.x - 3; x <= g.x + 6 && ok; x++) for (let y = g.y - 3; y <= g.y + 7 && ok; y++) for (let z = g.z - 4; z <= g.z + 4 && ok; z++) {
            if (near(x, y, z) || (Math.abs(z - g.z) <= 1 && x >= g.x - 1 && x <= g.x + 4 && byChest(x, y, z))) ok = false; else if (/lava/.test((await at(x, y, z)) || '')) ok = false;
        }
        if (ok) { G = g; break; }
    }
    if (!G) return null;
    const N = (c) => srv.must(c);
    await N(`fill ${G.x - 1} ${G.y} ${G.z - 1} ${G.x + 4} ${G.y + 4} ${G.z + 1} minecraft:air`);
    await N(`fill ${G.x - 1} ${G.y - 1} ${G.z - 1} ${G.x + 4} ${G.y - 1} ${G.z + 1} minecraft:stone`);
    // the corridor to the chest: two cells high over a stone floor, first along x, then along z
    // (never through a chest: both legs run in the column west of it)
    const cx0 = Math.min(G.x, C.x - 1), cx1 = Math.max(G.x, C.x - 1), zEnd = C.z, cz0 = Math.min(G.z + 1, zEnd), cz1 = Math.max(G.z + 1, zEnd);
    await N(`fill ${cx0} ${G.y} ${G.z + 1} ${cx1} ${G.y + 1} ${G.z + 1} minecraft:air`); await N(`fill ${cx0} ${G.y - 1} ${G.z + 1} ${cx1} ${G.y - 1} ${G.z + 1} minecraft:stone keep`);
    await N(`fill ${C.x - 1} ${C.y} ${cz0} ${C.x - 1} ${C.y + 1} ${cz1} minecraft:air`); await N(`fill ${C.x - 1} ${C.y - 1} ${cz0} ${C.x - 1} ${C.y - 1} ${cz1} minecraft:stone keep`);
    const frame = async (run, x, y, z) => {
        await run(`fill ${x} ${y} ${z} ${x + 3} ${y + 4} ${z} minecraft:obsidian`);
        await run(`fill ${x + 1} ${y + 1} ${z} ${x + 2} ${y + 3} ${z} minecraft:nether_portal[axis=x]`);
    };
    await frame(N, G.x, G.y - 1, G.z);
    // the Overworld twin: the scout looks at the ground at 8 x the gate's cell and the frame stands on it, the cells round it cleared
    const OW = (c) => S0.must(/^execute /.test(c) ? c.replace(/^execute /, 'execute in minecraft:overworld ') : `execute in minecraft:overworld run ${c}`);
    const ox = G.x * 8, oz = G.z * 8;
    await OW(`tp ${scout} ${ox + 0.5} 250 ${oz + 0.5}`); await new Promise((r) => setTimeout(r, 9000)); rd.fresh();
    let gy = null; for (let i = 0; i < 4 && gy === null; i++) { gy = await groundYAt(ox, oz); if (gy === null) await new Promise((r) => setTimeout(r, 4000)); rd.fresh(); }
    if (gy === null) gy = 70;
    await OW(`fill ${ox - 2} ${gy + 1} ${oz - 2} ${ox + 5} ${gy + 6} ${oz + 2} minecraft:air`);
    await OW(`fill ${ox - 2} ${gy} ${oz - 2} ${ox + 5} ${gy} ${oz + 2} minecraft:stone`);
    await frame(OW, ox, gy, oz);
    return { n: { x: G.x + 1, y: G.y, z: G.z }, o: { x: ox + 1, y: gy + 1, z: oz } };
}

/** What the box held before the first block, per cell of `target` (RESULT's unbuilt / misplaced): names[at[i]], 0 = air or not read. `reg`: a Region over the box. */
function boxBefore(reg, target) {
    const names = [null], ids = new Map(), at = new Uint16Array(target.n);
    for (let i = 0; i < target.n; i++) {
        const c = target.cell(i), b = reg.at(c.x, c.y, c.z);
        if (!b || S.AIR.has(b.name)) continue;
        let k = ids.get(b.name); if (k === undefined) { k = names.push(b.name) - 1; ids.set(b.name, k); }
        at[i] = k;
    }
    return { names, at };
}
/** Per world cell `x,y,z` (box corner M), the container stacks of `bp` whose components or tag hold only a zero damage or repair cost: [{ slot, item, count }]. */
function plainTaggedAt(bp, M) {
    const out = new Map(), ZERO = new Set(['Damage', 'RepairCost', 'minecraft:damage', 'minecraft:repair_cost']);
    for (const b of bp.blocks || []) {
        if (!b.nbt) continue;
        const be = b.nbt.type ? require('prismarine-nbt').simplify(b.nbt) : b.nbt, items = Array.isArray(be.Items) ? be.Items : [];
        for (const it of items) {
            if (!it || !it.id) continue;
            const ex = it.components || it.tag, ks = ex && typeof ex === 'object' ? Object.keys(ex) : [];
            if (!ks.length || !ks.every((k) => ZERO.has(k) && Number(ex[k]) === 0)) continue;
            const n = Number(it.count ?? it.Count ?? 1), k = `${M.x + b.x},${M.y + b.y},${M.z + b.z}`;
            if (n > 0) { if (!out.has(k)) out.set(k, []); out.get(k).push({ slot: Number(it.Slot), item: String(it.id).replace(/^minecraft:/, ''), count: n }); }
        }
    }
    return out;
}
/** The container stacks of `bp` whose components or tag hold only a zero damage or repair cost, by item (rust/aipbot/src/build/contents.rs plain_extra). */
function plainTagged(bp) {
    const out = new Map();
    for (const l of plainTaggedAt(bp, { x: 0, y: 0, z: 0 }).values()) for (const c of l) out.set(c.item, (out.get(c.item) || 0) + c.count);
    return out;
}
main().catch((e) => {
    console.error(e);
    if (FINAL) { console.log(FINAL.line); process.exit(FINAL.code); }          // (the verdict stood before what failed)
    const R = V8.result({ valid: false, why: `crash ${String(e && e.message).slice(0, 60)}`, state: 'crashed', endWhy: `harness ${String(e && e.message).slice(0, 60)}` }); console.log(R.line); process.exit(R.code);
});
