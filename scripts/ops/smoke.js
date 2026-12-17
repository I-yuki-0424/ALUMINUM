'use strict';
// The steps of scripts/ops/smoke.sh (docs/implemented/WORK-CONSOLE-v1.md "Smoke test"), run INSIDE its throwaway container (no network but loopback): the release's Rust server
// (`aipbot sim serve` at 20 ticks/s), its bot host (`aipbot serve`, connected over TCP as on a live world) and its world console, then the console's HTTP API as the page uses it.
// Positions are the SERVER's (`data get entity` over RCON), never the bot's own. Two set-ups, one after the other on the same server: `empty` (no bot, no job) and `job` (a saved construct job in
// state `running` whose crew is the bot that is added, as on the survival world of 2026-12-16). Prints one line per step; the last line is `SMOKE OK <sha> <seconds>` or `SMOKE FAIL <step>: <why>`.
const { spawn } = require('child_process');
const fs = require('fs'), http = require('http'), net = require('net'), path = require('path');
const APP = '/app', BOT = 'Smoke1', MATE = 'Smoke2', T0 = Date.now();
const { SHA = 'unknown', RCON_PASSWORD: PW, SMOKE_SETUPS = 'empty,job', SMOKE_KEEP_GOING = '' } = process.env;
const BIN = `${APP}/rust/aipbot/bin/aipbot`, GAME = 25565, RCON = 25575;
const meta = JSON.parse(fs.readFileSync('/world/meta.json', 'utf8')), spawnAt = meta.spawn;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const kids = [], tails = {};
class Cannot extends Error {}
let step = 'start', failed = null;

function run(name, bin, args, env) {
    const p = spawn(bin, args, { env: { PATH: process.env.PATH, ...env }, stdio: ['ignore', 'pipe', 'pipe'] }); p.label = name; kids.push(p); tails[name] = [];
    const log = fs.createWriteStream(`/tmp/${name}.log`, { flags: 'a' });
    for (const s of [p.stdout, p.stderr]) s.on('data', (d) => { log.write(d); tails[name].push(...String(d).split('\n').filter(Boolean)); tails[name].splice(0, tails[name].length - 400); });
    p.on('exit', (c, sig) => { p.gone = `${name} exited (${sig || c})`; });
    return p;
}
async function end(p) { if (p.gone) return; p.kill('SIGTERM'); for (let i = 0; i < 50 && !p.gone; i++) await sleep(100); if (!p.gone) p.kill('SIGKILL'); while (!p.gone) await sleep(50); }

function rcon(line) {
    const pk = (id, t, b) => { const q = Buffer.from(b), o = Buffer.alloc(14 + q.length); o.writeInt32LE(10 + q.length, 0); o.writeInt32LE(id, 4); o.writeInt32LE(t, 8); q.copy(o, 12); return o; };
    return new Promise((ok, no) => {
        let buf = Buffer.alloc(0), authed = false; const s = net.connect(RCON, '127.0.0.1', () => s.write(pk(1, 3, PW)));
        s.setTimeout(8000, () => { s.destroy(); no(new Error('the server does not answer RCON')); }); s.on('error', no);
        s.on('data', (d) => { buf = Buffer.concat([buf, d]); while (buf.length >= 4 && buf.length >= 4 + buf.readInt32LE(0)) { const n = buf.readInt32LE(0), id = buf.readInt32LE(4), body = buf.subarray(12, 2 + n).toString(); buf = buf.subarray(4 + n); if (!authed) { if (id === -1) { s.destroy(); return no(new Error('RCON refused')); } authed = true; s.write(pk(2, 2, line)); } else { s.end(); ok(body); } } });
    });
}
async function pos(n) { const m = /\[(-?[\d.]+)d, (-?[\d.]+)d, (-?[\d.]+)d\]/.exec(await rcon(`data get entity ${n} Pos`)); if (!m) throw new Error(`the server knows no position of ${n}`); return m.slice(1).map(Number); }

let sess = null, port = 3020;
function raw(m, p, body, h = {}) {
    return new Promise((ok, no) => {
        const b = body === undefined ? null : Buffer.from(JSON.stringify(body));
        const r = http.request({ host: '127.0.0.1', port, method: m, path: p, headers: { ...(b ? { 'content-type': 'application/json', 'content-length': b.length } : {}), ...h }, timeout: 20000 }, (res) => { const c = []; res.on('data', (d) => c.push(d)); res.on('end', () => { let j; try { j = JSON.parse(Buffer.concat(c)); } catch (_) { j = null; } ok({ status: res.statusCode, j, cookie: (res.headers['set-cookie'] || [''])[0].split(';')[0] }); }); });
        r.on('timeout', () => r.destroy(new Error(`${m} ${p}: no answer in 20 s`))); r.on('error', no); r.end(b);
    });
}
async function api(m, p, body) { const r = await raw(m, p, body, { cookie: sess.cookie, 'x-csrf': sess.csrf }); if (r.status !== 200) throw new Error(`${m} ${p}: HTTP ${r.status} ${JSON.stringify(r.j).slice(0, 200)}`); return r.j; }
const view = async (n = BOT) => (await api('GET', '/api/state')).bots.find((b) => b.name === n);
/** What a command answered, as a person would read it. */
const command = async (c, args = {}, bots = [BOT]) => { const r = await api('POST', '/api/commands', { bots, command: c, args }); say(`    ${c} ${JSON.stringify(args)} -> ${JSON.stringify(r)}`); return r; };
const started = (r, c) => { if (!(r.started || []).includes(BOT)) throw new Error(`${c} refused: ${JSON.stringify(r.refused)}`); };
const say = (m) => console.log(m);
async function until(what, ms, f) { const t = Date.now(); let last; while (Date.now() - t < ms) { for (const k of kids) if (k.gone && !k.ours) throw new Error(k.gone); try { last = await f(); } catch (e) { if (e instanceof Cannot) throw e; last = null; } if (last) return last; await sleep(150); } throw new Error(`${what} not within ${ms / 1000} s`); }
const far = (a, b) => Math.hypot(a[0] - b[0], a[2] - b[2]);
const at = (p) => p.map((v) => v.toFixed(1)).join(' ');

/** Walks by the console's `go` and checks the server's position: within 2 blocks of the target. */
async function walk(to, ms) {
    const a = await pos(BOT), t = Date.now(); started(await command('go', to), 'go');
    const goal = [to.x + 0.5, to.y, to.z + 0.5];
    try { await until('arrived', ms, async () => far(await pos(BOT), goal) <= 2); } catch (e) { const v = await view(); throw new Error(`go: ${far(a, goal).toFixed(1)} blocks to walk, ${e.message}: server position ${far(await pos(BOT), goal).toFixed(1)} blocks off, command ${JSON.stringify(v && v.cmd)}`); }
    await until('the command ended', 8000, async () => { const v = await view(); return !v.cmd || v.cmd.status !== 'running'; });
    say(`    ${at(a)} -> ${at(await pos(BOT))} in ${((Date.now() - t) / 1000).toFixed(1)} s`);
}
async function stands(ms) { const a = await pos(BOT); await sleep(ms); const b = await pos(BOT); if (far(a, b) > 0.8) throw new Error(`after Stop the server saw the bot move ${far(a, b).toFixed(1)} blocks in ${ms / 1000} s`); }

/** A 4 x 3 x 4 stone box as a .litematic (nothing of it is in the bot's pack, so the job can only survey and wait). */
function litematic() {
    const nbt = require(`${APP}/node_modules/prismarine-nbt`), n = 48, longs = new BigUint64Array(2);
    for (let i = 0; i < n; i++) longs[Math.floor(i / 32)] |= 1n << BigInt((i % 32) * 2);
    const i3 = (x, y, z) => nbt.comp({ x: nbt.int(x), y: nbt.int(y), z: nbt.int(z) });
    const root = nbt.comp({ Version: nbt.int(7), MinecraftDataVersion: nbt.int(3955), Metadata: nbt.comp({ Name: nbt.string('smoke'), Author: nbt.string('smoke'), TotalBlocks: nbt.int(n), TotalVolume: nbt.int(n), EnclosingSize: i3(4, 3, 4) }),
        Regions: nbt.comp({ r: nbt.comp({ Position: i3(0, 0, 0), Size: i3(4, 3, 4), BlockStatePalette: nbt.list(nbt.comp([{ Name: nbt.string('minecraft:air') }, { Name: nbt.string('minecraft:stone_bricks') }])),
            BlockStates: { type: 'longArray', value: [...longs].map((v) => [Number(BigInt.asIntN(32, v >> 32n)), Number(BigInt.asIntN(32, v))]) }, TileEntities: nbt.list(nbt.comp([])), Entities: nbt.list(nbt.comp([])) }) }) });
    return require('zlib').gzipSync(nbt.writeUncompressed(root, 'big'));
}

async function setup(kind, n) {
    const data = `/tmp/data-${kind}`; fs.mkdirSync(`${data}/jobs`, { recursive: true }); port = 3020 + n;
    const do_ = async (name, f) => { step = `${kind}/${name}`; const t = Date.now(); try { await f(); say(`ok   ${step} ${((Date.now() - t) / 1000).toFixed(1)} s`); } catch (e) { if (e instanceof Cannot || !SMOKE_KEEP_GOING) throw e; failed = failed || `${step}: ${e.message}`; say(`FAIL ${step}: ${e.message}`); } };
    const job = kind === 'job';
    if (job) {
        fs.writeFileSync(`${data}/jobs/smoke.litematic`, litematic());
        const p = { x: spawnAt[0] + 14, y: spawnAt[1] + 1, z: spawnAt[2] + 14 };
        fs.writeFileSync(`${data}/state.json`, JSON.stringify({ settings: {}, seq: 1, sites: [], placed: [], temps: [], bots: [], jobs: [{ id: 'j1', kind: 'construct', name: 'smoke', spec: { file: 'smoke.litematic', placement: { pos: p, rotation: 'NONE', mirror: 'NONE' }, dim: 'overworld', origin: p }, state: 'running', bots: [BOT], created: Date.now() }] }));
    }
    const sock = `${data}/aipbot.sock`;
    const host = run(`host-${kind}`, BIN, ['serve', '--socket', sock, '--data', data, '--server', `127.0.0.1:${GAME}`, '--rcon', `127.0.0.1:${RCON}`, '--max-bots', '4', '--world', '/world'], { AIPBOT_MODELS: `${APP}/models/experts`, AIPBOT_RCON_PASSWORD: PW, ...(process.env.SMOKE_EXTRA ? { NIGHT_TRACE: 1 } : {}) });
    let con;
    await do_('console', async () => {
        await until('the bot host serves', 30000, () => fs.existsSync(sock));
        con = run(`console-${kind}`, process.execPath, ['src/work/console.js'], { PWD: APP, MC_HOST: '127.0.0.1', MC_PORT: GAME, MC_VERSION: '1.21.1', BOT_REGISTRY: 'vanilla', BOT_MOD_TABLE: '/tmp/none.json', RCON_HOST: '127.0.0.1', RCON_PORT: RCON, RCON_PASSWORD: PW, WORK_DATA: data, WORK_BIND: '127.0.0.1', WORK_PORT: port, WORK_MAX_BOTS: 4, WORK_WORLD: '/world', WORK_MC_VERSION: '1.21.1', BOT_RUNTIME: 'rust', AIPBOT_SOCKET: sock, AIPBOT_SHARED: 1 });
        await until('the console answers', 30000, async () => { const r = await raw('GET', '/api/session'); if (r.status !== 200) return false; sess = { cookie: r.cookie, csrf: r.j.csrf }; await api('GET', '/api/state'); return true; });
    });
    if (job) await do_('job-listed', () => until('the saved job on the page', 5000, async () => (await api('GET', '/api/state')).jobs.some((j) => j.id === 'j1' && j.state === 'running')));
    if (process.env.SMOKE_EXTRA) return require('/smoke/extra.js')({ do_, rcon, raw, api, command, started, view, pos, until, walk, sleep, say, far, BOT, MATE, tails, kind, stands, data });
    let home, goal;
    await do_('add', async () => {
        const r = await api('POST', '/api/bots', { name: BOT }); say(`    ${JSON.stringify({ job: r.added[0].job, claimed: r.added[0].claimed, note: r.note })}`);
        await until(`${BOT} online`, 25000, async () => (await view()).state === 'online');
        // a start near the world's spawn on open ground and a goal ten blocks from it, at most one block higher or lower (the surface as the console reads it)
        const ground = async (x, z) => { const s = await api('GET', `/api/surface?x=${x}&z=${z}`); return s.y === null || /water|lava|ice|magma/.test(s.block) ? null : s.y + 1; };
        await rcon(`tp ${BOT} ${spawnAt[0]}.5 ${spawnAt[1] + 1} ${spawnAt[2]}.5`); await sleep(1500);
        for (let r = 0; r <= 40 && !goal; r += 10) for (const [a, b] of [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1], [1, 1], [-1, -1], [1, -1], [-1, 1]]) {
            const x = spawnAt[0] + a * r, z = spawnAt[2] + b * r, y = await ground(x, z); if (y === null) continue;
            for (const [dx, dz] of [[1, 0], [0, 1], [-1, 0], [0, -1]]) { let g = y, flat = true; for (let i = 2; i <= 10 && flat; i += 2) { const v = await ground(x + dx * i, z + dz * i); flat = v !== null && Math.abs(v - g) <= 1; g = v; } if (flat) { home = [x, y, z]; goal = { x: x + dx * 10, y: g, z: z + dz * 10 }; break; } }
            if (goal) break;
        }
        if (!goal) throw new Cannot('no even ground near the spawn');
        await rcon(`tp ${BOT} ${home[0]}.5 ${home[1]} ${home[2]}.5`); await until('the bot stands at the start', 8000, async () => { const p = await pos(BOT); return far(p, [home[0] + 0.5, 0, home[2] + 0.5]) < 1 && Math.abs(p[1] - home[1]) < 1; });
        if (job) await until(`${BOT} works on the saved job`, 15000, async () => (await view()).job === 'j1');
        if (job) await sleep(3000);
    });
    const back = () => ({ x: home[0], y: home[1], z: home[2] });
    if (process.env.SMOKE_BREAK) for (const [x, z] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) for (const y of [0, 1]) await rcon(`setblock ${home[0] + x} ${home[1] + y} ${home[2] + z} bedrock`);      // the negative control: a cage
    if (process.env.SMOKE_BREAK) await rcon(`setblock ${home[0]} ${home[1] + 2} ${home[2]} bedrock`), await rcon(`setblock ${home[0]} ${home[1] - 1} ${home[2]} bedrock`);
    await do_('walk', () => walk(goal, 25000));
    await do_('walk-back', () => walk(back(), 25000));
    await do_('command-in-walk', async () => {
        started(await command('go', goal), 'go'); await sleep(900);
        started(await command('go', back()), 'a second go during the walk');
        await until('the bot back at the start', 20000, async () => { const v = await view(); return v.cmd && v.cmd.status !== 'running' && far(await pos(BOT), [home[0] + 0.5, 0, home[2] + 0.5]) <= 2; });
    });
    await do_('stop', async () => {
        started(await command('go', goal), 'go'); await sleep(1200); started(await command('stop'), 'stop');
        await until('the command ended', 3000, async () => (await view()).cmd.status !== 'running'); await sleep(400); await stands(2500);
    });
    if (job) await do_('resume', async () => {
        const back2 = () => tails[`host-${kind}`].filter((x) => /j1: Smoke1 back to work/.test(x)).length, n = back2();
        await sleep(1500); if (back2() !== n) throw new Error('the job took the stopped bot back by itself');
        await api('POST', `/api/bots/${BOT}/resume`, {}); await until('the bot on its job again after Resume', 5000, () => back2() > n); const m = back2();
        await walk(goal, 25000); await until('the bot on its job again after the command', 8000, () => back2() > m);
    });
    await do_('log', async () => { const l = tails[`host-${kind}`].filter((x) => /\bcmd\b/.test(x)); if (!l.some((x) => /Smoke1.*\bgo\b/.test(x))) throw new Error('the bot host logged no line for the commands'); say(l.slice(-3).map((x) => `    ${x}`).join('\n')); });
    await do_('map', async () => {
        const r = await api('GET', `/api/map/region?dim=overworld&rx=${spawnAt[0] >> 9}&rz=${spawnAt[2] >> 9}`), c = new Set(Buffer.from(r.idx, 'base64')); if (c.size < 2) throw new Error(`the map region has ${c.size} colour(s)`);
        say(`    ${r.chunks} chunks, ${c.size} colours`);
        const w = await api('POST', '/api/map/watch', {}); if (!w.saved) throw new Error(`the server was not asked to save for the open map: ${w.why || 'no reason'}`);       // what a page with a map on the screen sends
    });
    await do_('players', async () => { const r = await api('GET', '/api/players'); if (!JSON.stringify(r).includes(`"${BOT}"`)) throw new Error(`the player list lacks ${BOT}: ${JSON.stringify(r).slice(0, 200)}`); });
    await do_('remove', async () => { await api('DELETE', `/api/bots/${BOT}`); await until(`${BOT} off the roster and the server`, 10000, async () => !(await view()) && !(await rcon('list')).includes(BOT)); });
    for (const p of [con, host]) if (p) { p.ours = true; await end(p); }
}

(async () => {
    let rc = 0;
    try {
        const srv = run('server', BIN, ['sim', 'serve', '--socket', '/tmp/sim.sock', '--data', '/tmp/sim', '--rcon', `127.0.0.1:${RCON}`, '--max-bots', '4', '--speed', '1', '--pace', 'speed'],
            { RCON_PASSWORD: PW, AIPBOT_MODELS: `${APP}/models/experts`, SIM_HUMAN: 1, SIM_GAME_PORT: `127.0.0.1:${GAME}`, SIM_VIEW: 8, SIM_SEED: meta.seed === undefined ? 0 : process.env.SEED, SIM_SPAWN: spawnAt.join(','), SIM_R: meta.r || 16, REGIONS: '/world/region', CAPTURE: '/capture.jsonl' });
        step = 'server';
        try {
            await until('the server answers', 60000, async () => (await rcon('list')).includes('players online'));
            for (const c of ['gamerule doMobSpawning false', 'gamerule doDaylightCycle false', 'gamerule doWeatherCycle false', 'difficulty peaceful', 'time set 6000']) await rcon(c);
        } catch (e) { throw new Cannot(`${e.message}${srv.gone ? ` (${srv.gone})` : ''}`); }
        let n = 0; for (const k of SMOKE_SETUPS.split(',')) await setup(k, n++);
        if (failed) throw new Error(failed);
        say(`SMOKE OK ${SHA} ${Math.round((Date.now() - T0) / 1000)}`);
    } catch (e) {
        rc = e instanceof Cannot ? 2 : 1;
        for (const k of Object.keys(tails)) say(`--- last lines of ${k}\n${tails[k].slice(-12).map((l) => l.slice(0, 300)).join('\n')}`);
        say(rc === 2 ? `SMOKE CANNOT RUN ${step}: ${e.message}` : `SMOKE FAIL ${failed || `${step}: ${e.message}`}`.replace(/\n/g, ' '));
    }
    for (const p of kids) { p.ours = true; try { p.kill('SIGKILL'); } catch (_) { /* gone */ } }
    process.exitCode = rc; setTimeout(() => process.exit(rc), 300);
})();
