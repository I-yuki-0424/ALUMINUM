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
 *   map: per cell of target 0 not judged | 1 right | 2 wrong for the blueprint's non-air cells, solid: {total, right, wrong}, airWrong (cells to stay empty that hold something), sampled (share of columns),
 *   bad: per cell of target 0 not wrong | 1 wrong where the cell should be empty | 2 wrong where a block belongs (every wrong cell: `wrong` keeps at most KEEP of them) }.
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
    const map = new Uint8Array(target.n), bad = new Uint8Array(target.n), solid = { total: 0, right: 0, wrong: 0 }; let airWrong = 0, checked = 0;
    const keep = (list, k, e) => { nWrong[k]++; if (list.length < KEEP) list.push(e); };
    const note = (i, ok, exact) => {
        const bp = target.stateOf(i), want = over.has(i) ? over.get(i) : bp, x = i % b.sx, z = Math.floor(i / b.sx) % b.sz, y = Math.floor(i / (b.sx * b.sz)); checked++;
        if (S.AIR.has(bp.name)) { if (!ok) airWrong++; } else { map[i] = ok ? 1 : 2; solid[ok ? 'right' : 'wrong']++; }
        if (!ok) bad[i] = S.AIR.has(want.name) ? 1 : 2;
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
    return { wrong, dynamic, phase, counts: nWrong, checked, phasedPistons: over.size, map, bad, solid, airWrong, sampled };
}

// ---- the containers ------------------------------------------------------------------------------------------------------------------
/** The text of a custom name as a blueprint or the server stores it: a JSON text component (string, {text, extra}) or a bare string. */
function nameText(v) {
    if (v === undefined || v === null) return '';
    if (typeof v === 'object') return (v.text !== undefined ? String(v.text) : '') + (Array.isArray(v.extra) ? v.extra.map(nameText).join('') : '');
    const t = String(v); try { return nameText(JSON.parse(t)); } catch { return t; }
}
/** The top-level compounds of an SNBT list `[{..}, {..}]` (nested braces and quoted strings kept whole). */
function snbtItems(o) {
    const out = []; let depth = 0, q = null, start = -1;
    for (let i = o.indexOf('['); i >= 0 && i < o.length; i++) {
        const ch = o[i];
        if (q) { if (ch === '\\') i++; else if (ch === q) q = null; continue; }
        if (ch === '"' || ch === "'") q = ch;
        else if (ch === '{') { if (depth++ === 0) start = i; }
        else if (ch === '}') { if (--depth === 0) out.push(o.slice(start, i + 1)); }
        else if (ch === ']' && depth === 0) break;
    }
    return out;
}
/** One server item compound: slot, item, count (top level, outside its components) and the custom name's text. */
function snbtStack(c) {
    let top = '', d = 0; for (const ch of c) { if (ch === '{') d++; if (d <= 1) top += ch; if (ch === '}') d--; }
    const slot = /Slot: ?(-?\d+)b/.exec(top), id = /id: ?"(?:minecraft:)?([^"]+)"/.exec(top), n = /count: ?(\d+)/.exec(top);
    const nm = /"minecraft:custom_name": ?(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")/.exec(c);
    const raw = nm ? (nm[1] !== undefined ? nm[1] : nm[2]).replace(/\\(.)/g, '$1') : null;
    return slot && id ? { slot: Number(slot[1]), item: id[1], count: n ? Number(n[1]) : 1, name: raw === null ? '' : nameText(raw) } : null;
}
/** The placed blueprint's containers that hold something: [{ x, y, z (in the box), block (its name), items: [{ slot, item, count, name }] }]. */
function containerCells(bp) {
    const out = [];
    for (const b of bp.blocks || []) {
        if (!b.nbt) continue;
        const be = b.nbt.type ? require('prismarine-nbt').simplify(b.nbt) : b.nbt, items = [];
        for (const it of Array.isArray(be.Items) ? be.Items : []) {
            if (!it || !it.id) continue;
            const comp = it.components || {}, tag = it.tag || {};
            items.push({ slot: Number(it.Slot), item: String(it.id).replace(/^minecraft:/, ''), count: Number(it.count ?? it.Count ?? 1), name: nameText(comp['minecraft:custom_name'] ?? (tag.display ? tag.display.Name : undefined)) });
        }
        const p = bp.palette && bp.palette[b.s];
        if (items.length) out.push({ x: b.x, y: b.y, z: b.z, block: p ? String(p.name).replace(/^minecraft:/, '') : null, items });
    }
    return out;
}
/**
 * The contents verdict: each container the placed blueprint fills, against the server's `data get block` (box corner M). A container is wrong when a stack differs (slot, item, count, custom
 * name; renamed items included) or a slot the blueprint leaves empty holds something. `budgetMs` (wall): above it only the containers asked by then count, taken in an order fixed by their
 * place (the same ones every time, spread over the box); `checked` of `total` says the share.
 * A wrong container is of one `kind` of CONTENT_KINDS: not_placed (the cell holds air), wrong_block, empty, wrong_items; `named` = wrong only in renamed stacks (the supply holds none), which
 * `kinds.named` counts beside the kinds. A wrong_items container is also of one `class` of ITEM_CLASSES (item counts summed over its slots, goal against server; TASK-20261218-102):
 * foreign (an item type the goal does not have is in it: put in or moved in), short (only goal types, some fewer than the goal, none more: a failed or partial fill), surplus (only goal
 * types, some more, none fewer), mixed (only goal types, some fewer and some more), slots (every count right: other slots or names only); `kinds` counts them beside wrong_items.
 * `diff` (empty and wrong_items): [[item, want, has]] for every item whose count differs. `diffFile` (or env CONTENTS_DIFF): every wrong container's entry written there as JSON.
 * Returns { total, checked, kinds: {not_placed, wrong_block, empty, wrong_items, short, foreign, surplus, mixed, slots, named}, wrong: [{at, kind, class, named, want, has, diff}],
 *           stacks: {total, right, renamed, renamedRight, wrong: [{at, slot, want, has}]} }.
 */
const CONTENT_KINDS = ['not_placed', 'wrong_block', 'empty', 'wrong_items'];
const ITEM_CLASSES = ['short', 'foreign', 'surplus', 'mixed', 'slots'];
/** Goal stacks against the server's stacks, by item: { class (ITEM_CLASSES), diff: [[item, want, has]] for every item whose total differs, sorted by item }. */
function itemDiff(want, has) {
    const sum = (l) => { const m = new Map(); for (const s of l) m.set(s.item, (m.get(s.item) || 0) + s.count); return m; };
    const w = sum(want), h = sum(has), diff = [];
    for (const it of new Set([...w.keys(), ...h.keys()])) if ((w.get(it) || 0) !== (h.get(it) || 0)) diff.push([it, w.get(it) || 0, h.get(it) || 0]);
    diff.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
    const under = diff.some(([, a, b]) => b < a), over = diff.some(([it, a, b]) => b > a && w.has(it));
    const cls = [...h.keys()].some((it) => !w.has(it)) ? 'foreign' : under && over ? 'mixed' : under ? 'short' : over ? 'surplus' : 'slots';
    return { class: cls, diff };
}
async function judgeContainers(srv, bp, M, { budgetMs = 60000, wall = Date.now, strip = String, diffFile = process.env.CONTENTS_DIFF || null } = {}) {
    const all = containerCells(bp), stacks = { total: 0, right: 0, renamed: 0, renamedRight: 0, wrong: [] }, wrong = [];
    const kinds = { not_placed: 0, wrong_block: 0, empty: 0, wrong_items: 0, short: 0, foreign: 0, surplus: 0, mixed: 0, slots: 0, named: 0 };
    const order = all.map((c) => ({ c, k: colHash(c.x * 397 + c.y, c.z) })).sort((a, b) => a.k - b.k).map((o) => o.c);
    const fmt = (s) => `${s.item}x${s.count}${s.name ? ` "${s.name}"` : ''}`, list = (l) => [...l].sort((a, b) => a.slot - b.slot).map((s) => `${s.slot}:${fmt(s)}`).join(' ') || '-';
    let checked = 0;
    const one = async (cell) => {
        const x = M.x + cell.x, y = M.y + cell.y, z = M.z + cell.z, at = `${x},${y},${z}`;
        const has = new Map(), yes = async (b) => /^Test passed/.test(strip(await srv.cmd(`execute if block ${x} ${y} ${z} minecraft:${b}`)));
        for (const c of snbtItems(strip(await srv.cmd(`data get block ${x} ${y} ${z} Items`)))) { const s = snbtStack(c); if (s) has.set(s.slot, s); }
        let ok = [...has.keys()].every((slot) => cell.items.some((s) => s.slot === slot)), named = ok;
        for (const want of cell.items) {
            const h = has.get(want.slot), same = !!h && h.item === want.item && h.count === want.count && h.name === want.name;
            stacks.total++; if (want.name) stacks.renamed++;
            if (same) { stacks.right++; if (want.name) stacks.renamedRight++; } else { ok = false; if (!want.name) named = false; if (stacks.wrong.length < KEEP) stacks.wrong.push({ at, slot: want.slot, want: fmt(want), has: h ? fmt(h) : '-' }); }
        }
        checked++; if (ok) return;
        const kind = cell.block && !(await yes(cell.block)) ? ((await yes('air')) ? 'not_placed' : 'wrong_block') : has.size ? 'wrong_items' : 'empty';
        named = named && (kind === 'empty' || kind === 'wrong_items'); kinds[kind]++; if (named) kinds.named++;
        const d = kind === 'empty' || kind === 'wrong_items' ? itemDiff(cell.items, [...has.values()]) : null;
        if (kind === 'wrong_items') kinds[d.class]++;
        if (wrong.length < KEEP) wrong.push({ at, kind, ...(kind === 'wrong_items' ? { class: d.class } : {}), named, want: list(cell.items), has: list(has.values()), ...(d ? { diff: d.diff } : {}) });
    };
    const t0 = wall();
    for (let k = 0; k < order.length && (k === 0 || wall() - t0 < budgetMs); k += 64) await Promise.all(order.slice(k, k + 64).map(one));
    if (diffFile) { const fs = require('fs'), path = require('path'); fs.mkdirSync(path.dirname(diffFile), { recursive: true }); fs.writeFileSync(diffFile, JSON.stringify({ total: all.length, checked, kinds, wrong }, null, 1)); }
    return { total: all.length, checked, kinds, wrong, stacks };
}

module.exports = { judge, judgeLoaded, judgeContainers, containerCells, itemDiff, CONTENT_KINDS, ITEM_CLASSES, MAX_CELLS };
