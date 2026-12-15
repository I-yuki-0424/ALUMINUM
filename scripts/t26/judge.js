'use strict';
// The server's judge of a build, cell by cell (moved out of build_t.js, TASK-20261215-100, so that tests/test_t26_validity_pure.js runs it). Test code.
// wrong = the block or a property the builder decides differs (a fluid where air belongs, a flow outside its place, a block left behind); dynamic = right in what the builder decides,
// different in what the world decides (power, connections, an extended piston and its head, a flow's level).
const S = require('../../src/build/state');
const P = require('../../src/build/pistons');

/** `maxCells`: the most cells asked one by one; above it whole sample columns are judged (a fixed choice per column: the same columns at the start and at the end). */
const MAX_CELLS = 900000;
/** Wrong cells kept as objects (the counts are always whole). */
const KEEP = 100000;
const colHash = (x, z) => { let h = Math.imul(x + 1, 0x9E3779B1) ^ Math.imul(z + 1, 0x85EBCA77); h = Math.imul(h ^ (h >>> 15), 0x2C1B3C6D); h ^= h >>> 13; return (h >>> 0) / 4294967296; };
/** Run `f` over `list`, 64 at a time. */
async function each(list, f) { for (let k = 0; k < list.length; k += 64) await Promise.all(list.slice(k, k + 64).map(f)); }

/**
 * Judge `target` (src/build/target.js) through `srv.cmd`. o: { sky: the world is 320 high and empty near its top (the Overworld): boxes the server finds all air are judged in one command
 * each (`execute if blocks <box> <as much sky> masked`: passes only when no cell of the box holds a block), maxCells, sleep, strip }.
 * Returns { wrong: [{at, want, phase?}], dynamic, phase, checked, phasedPistons,
 *   map: per cell of target 0 not judged | 1 right | 2 wrong for the blueprint's non-air cells, solid: {total, right, wrong}, airWrong (cells to stay empty that hold something), sampled (share of columns) }.
 */
async function judge(srv, target, o = {}) {
    // the box's chunks loaded for the whole judge: after a finished build the crew walks off, and cells of unloaded chunks failed every test ('That position is not loaded') while
    // the readout from a bot's cache said air: b081ai1-3 (1.21.1), 20-43 'want air, has air' cells in rows at the box's edge, every one air when loaded again
    const b = target.box, fl = `${b.x} ${b.z} ${b.x + b.sx - 1} ${b.z + b.sz - 1}`;
    await srv.cmd(`forceload add ${fl}`); await (o.sleep || ((ms) => new Promise((r) => setTimeout(r, ms))))(8000);
    try { return await judgeLoaded(srv, target, o); } finally { await srv.cmd(`forceload remove ${fl}`).catch(() => {}); }
}

async function judgeLoaded(srv, target, { sky = false, maxCells = MAX_CELLS, strip = String } = {}) {
    const b = target.box, wrong = [], dynamic = [], phase = [], nWrong = { wrong: 0, dynamic: 0, phase: 0 };
    const pass = async (c) => /^Test passed/.test(strip(await srv.cmd(c)));
    const is = (c, st) => pass(`execute if block ${c.x} ${c.y} ${c.z} ${st}`);
    // 1. the boxes that hold nothing at all, by the server
    const empty = new Uint8Array(target.n);
    if (sky && b.y + b.sy <= 280) {
        let todo = [];
        for (let x = 0; x < b.sx; x += 32) for (let y = 0; y < b.sy; y += 32) for (let z = 0; z < b.sz; z += 32) todo.push([x, y, z, Math.min(32, b.sx - x), Math.min(32, b.sy - y), Math.min(32, b.sz - z)]);
        while (todo.length) {
            const next = [];
            await each(todo, async (q) => {
                const [x, y, z, w, h, d] = q, X = b.x + x, Y = b.y + y, Z = b.z + z;
                if (await pass(`execute if blocks ${X} ${Y} ${Z} ${X + w - 1} ${Y + h - 1} ${Z + d - 1} ${X} ${320 - h} ${Z} masked`)) {
                    for (let j = y; j < y + h; j++) for (let k = z; k < z + d; k++) { const i = (j * b.sz + k) * b.sx + x; empty.fill(1, i, i + w); }
                } else if (w * h * d > 8) {
                    if (w >= h && w >= d) { const m = w >> 1; next.push([x, y, z, m, h, d], [x + m, y, z, w - m, h, d]); } else if (d >= h) { const m = d >> 1; next.push([x, y, z, w, h, m], [x, y, z + m, w, h, d - m]); } else { const m = h >> 1; next.push([x, y, z, w, m, d], [x, y + m, z, w, h - m, d]); }
                }
            });
            todo = next;
        }
    }
    // 2. pistons the world holds in the other phase than the blueprint's: the cells in front are judged as that phase leaves them (src/build/pistons.js), and counted apart
    const over = new Map();
    for (const p of target.pistons) {
        if (empty[p.i]) continue;
        const st = target.stateOf(p.i);
        if (!(await is(p.at, `minecraft:${st.name}[facing=${st.props.facing},extended=${!p.extended}]`))) continue;
        const cells = P.otherPhase(target, p); if (!cells) continue;
        // the other phase's cells only when the world holds them so, all of them (pistons.inOtherPhase); else the blueprint's own: a piston built retracted under a block its
        // snapshot shows pushed out, never yet powered, rests with the block where the blueprint has it and its head's cell empty (b081ae5: 10 smooth stones over sticky pistons
        // and a redstone block judged wrong against a pull that had never happened). Per piston, never per cell: a block in both cells must not pass both ways
        let held = true;
        for (const c of cells) {
            if (!target.inside(c.x, c.y, c.z)) continue;
            const n = c.state ? S.bare(c.state.name) : 'air';
            const ok = n === 'air' ? (await is(c, 'minecraft:air')) || (await is(c, 'minecraft:moving_piston')) : n === 'piston_head' ? (await is(c, 'minecraft:piston_head')) || (await is(c, 'minecraft:moving_piston')) : await is(c, S.str(n, S.decidedProps(n, c.state.props)));
            if (!ok) { held = false; break; }
        }
        if (!held) continue;
        for (const c of cells) if (target.inside(c.x, c.y, c.z)) over.set(target.idx(c.x, c.y, c.z), c.state || { name: 'air', props: {} });
    }
    // 3. the cells left, one by one; too many: whole sample columns
    let left = 0; for (let i = 0; i < target.n; i++) if (!empty[i]) left++;
    const sampled = left > maxCells ? maxCells / left : 1, inCol = (i) => sampled === 1 || colHash(i % b.sx, Math.floor(i / b.sx) % b.sz) < sampled;
    const map = new Uint8Array(target.n), solid = { total: 0, right: 0, wrong: 0 }; let airWrong = 0, checked = 0;
    const keep = (list, k, e) => { nWrong[k]++; if (list.length < KEEP) list.push(e); };
    const note = (i, ok, exact) => {
        const bp = target.stateOf(i), want = over.has(i) ? over.get(i) : bp, x = i % b.sx, z = Math.floor(i / b.sx) % b.sz, y = Math.floor(i / (b.sx * b.sz)); checked++;
        if (S.AIR.has(bp.name)) { if (!ok) airWrong++; } else { map[i] = ok ? 1 : 2; solid[ok ? 'right' : 'wrong']++; }
        if (ok && exact && !over.has(i)) return;
        const e = { at: [x, y, z], want: S.str(want.name, want.props) };
        if (!ok) keep(wrong, 'wrong', over.has(i) ? { ...e, phase: true } : e); else keep(over.has(i) ? phase : dynamic, over.has(i) ? 'phase' : 'dynamic', e);
    };
    const one = async (i) => {
        const c = target.cell(i), want = over.has(i) ? over.get(i) : target.stateOf(i), wn = want.name; let ok, exact = true;
        if (S.AIR.has(wn)) { ok = (await is(c, 'minecraft:air')) || (await is(c, 'minecraft:cave_air')) || (await is(c, 'minecraft:void_air')); if (!ok && ((await is(c, 'minecraft:piston_head')) || (await is(c, 'minecraft:moving_piston')))) { ok = true; exact = false; } }
        else if (S.FLUIDS.has(wn)) {
            if (Number(want.props.level || 0) > 0) { ok = (await is(c, `minecraft:${wn}`)) || (await is(c, 'minecraft:air')); exact = ok && (await is(c, S.str(wn, want.props))); }
            else ok = await is(c, `minecraft:${wn}[level=0]`);
        } else if (wn === 'piston_head') { ok = (await is(c, 'minecraft:piston_head')) || (await is(c, 'minecraft:air')) || (await is(c, 'minecraft:moving_piston')); exact = ok && (await is(c, S.str(wn, want.props))); }
        else { ok = await is(c, S.str(wn, S.decidedProps(wn, want.props))); if (ok && Object.keys(want.props).length) exact = await is(c, S.str(wn, want.props)); }
        note(i, ok, exact);
    };
    let batch = [];
    for (let i = 0; i < target.n; i++) {
        if (!S.AIR.has(target.stateOf(i).name)) solid.total++;
        if (!inCol(i)) continue;
        if (empty[i]) {          // the same answers as `one` gives for a cell of air
            const w = over.has(i) ? over.get(i) : target.stateOf(i), air = S.AIR.has(w.name), mayBeAir = (S.FLUIDS.has(w.name) && Number(w.props.level || 0) > 0) || w.name === 'piston_head';
            note(i, air || mayBeAir, air); continue;
        }
        batch.push(i); if (batch.length === 64) { await Promise.all(batch.map(one)); batch = []; }
    }
    await Promise.all(batch.map(one));
    return { wrong, dynamic, phase, counts: nWrong, checked, phasedPistons: over.size, map, solid, airWrong, sampled };
}

module.exports = { judge, judgeLoaded, MAX_CELLS };
