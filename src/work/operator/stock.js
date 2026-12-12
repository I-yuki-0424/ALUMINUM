'use strict';
// A materials stock in the world: one item kind per shulker box, the boxes in double chests laid out as one compact block of aisles. Pure: items in, positions and the ordered
// server commands out; the caller sends them (the T26 harness scripts/t26/build_t.js with its own server handle, the console's helper chests service/helper.js over RCON).
// Moved here from build_t.js (TASK:20261212-097, console helper) so that both place a stock the same way; the harness's command stream is unchanged.
// A double chest facing north is LEFT at x and RIGHT at x + 1 (ChestBlock.getConnectedDirection: left = clockwise of facing = east); the old harness had them the other way round,
// so no pair formed: a bot opened the 27 slots of the left half and never saw the right half's (design supply.md U0 + U2).
const { SHULKER } = require('../../build/supply');

/** Stack size by name (the harness's rule): 1 for tools, beds, buckets and boxes, 16 for signs and throwables, else 64. */
const STACK = (it) => (/(_bed|_bucket|flint_and_steel|shulker_box|_sword|_pickaxe|_shovel|_axe)$/.test(it) ? 1 : /(_sign|snowball|egg|ender_pearl)$/.test(it) ? 16 : 64);

/** [{ it, n }] stacks of `n` items of kind `it`. `stack`: item -> stack size (default STACK). */
const stackList = (it, n, stack = STACK) => { const st = stack(it), out = []; for (let r = Math.max(1, n); r > 0; r -= st) out.push({ it, n: Math.min(st, r) }); return out; };

/**
 * Pack `items` (Map item -> count) into chests. Chest 0 holds the `prio` kinds (temporary blocks, tools, beds: what every trip needs) whatever the cap; a kind that fits one chest
 * does not straddle two. `perChest`: slots used per double chest (of 54). Returns { kinds, chestSlots: [[{ it, box } | { it, loose }]], boxes, stacks }.
 */
function pack(items, { prio = [], perChest = 45, stack = STACK } = {}) {
    const BPC = Math.max(1, Math.min(54, perChest));
    const kinds = [...prio.filter((k) => items.has(k)), ...[...items.keys()].filter((k) => !prio.includes(k))];
    const boxes = [], kindSlots = []; let stacks = 0;
    for (const it of kinds) {
        const sts = stackList(it, items.get(it), stack), list = []; stacks += sts.length;
        // shulker boxes the blueprint uses go loose into the chest (vanilla keeps a shulker box out of another one)
        if (SHULKER.test(it)) for (const st of sts) list.push({ it, loose: st });
        else for (let i = 0; i < sts.length; i += 27) { const b = sts.slice(i, i + 27); boxes.push(b); list.push({ it, box: b }); }
        kindSlots.push(list);
    }
    // chest 0 holds the temporary blocks, tools and beds whatever the cap (the bots take them first; the first site is also the crew's bed and respawn place)
    const prioSlots = kinds.reduce((a, k, i) => a + (prio.includes(k) ? kindSlots[i].length : 0), 0), capOf = (ci) => Math.min(54, ci === 0 ? Math.max(BPC, prioSlots) : BPC);
    let cur = []; const chestSlots = [cur];
    for (const list of kindSlots) {
        if (list.length <= capOf(chestSlots.length - 1) && cur.length + list.length > capOf(chestSlots.length - 1)) { cur = []; chestSlots.push(cur); }
        for (const sl of list) { if (cur.length >= capOf(chestSlots.length - 1)) { cur = []; chestSlots.push(cur); } cur.push(sl); }
    }
    return { kinds, chestSlots, boxes, stacks, cap0: capOf(0), perChest: BPC };
}

/** Which side of the box (M, size sx x sz) the chest cell C is on: 'w', 'e', 'n' or 's'. */
const sideOf = (C, M, sx, sz) => (C.x + 1 < M.x ? 'w' : C.x > M.x + sx - 1 ? 'e' : C.z < M.z ? 'n' : 's');

/**
 * The block: `cols` chests across (3 cells apart: two for the chest, one aisle), rows of at most 50 along the site's side (2 apart: one aisle cell), chest 0 at C and the columns
 * going away from the site (`side`), so that the block never reaches into the box. Returns { cols, rows, alongX, chests: [{x, y, z}], rect }.
 */
function layout(nCh, C, side) {
    const cols = Math.max(Math.ceil(nCh / 50), Math.round(Math.sqrt(nCh / 3))), alongX = side === 'n' || side === 's', away = { w: -1, e: 1, n: -1, s: 1 }[side];
    const chests = Array.from({ length: nCh }, (_, i) => { const col = i % cols, row = Math.floor(i / cols); return alongX ? { x: C.x + 3 * row, y: C.y, z: C.z + away * 2 * col } : { x: C.x + away * 3 * col, y: C.y, z: C.z + 2 * row }; });
    const rect = { x0: Math.min(...chests.map((c) => c.x)), x1: Math.max(...chests.map((c) => c.x)) + 1, z0: Math.min(...chests.map((c) => c.z)), z1: Math.max(...chests.map((c) => c.z)) };
    return { cols, rows: Math.ceil(nCh / cols), alongX, chests, rect };
}

/** The commands that set the double chests (left half at x, right half at x + 1). */
function chestCommands(chests) {
    const out = [];
    for (const ch of chests) {
        out.push(`setblock ${ch.x} ${ch.y} ${ch.z} minecraft:chest[facing=north,type=left] replace`);
        out.push(`setblock ${ch.x + 1} ${ch.y} ${ch.z} minecraft:chest[facing=north,type=right] replace`);
    }
    return out;
}

/**
 * The commands that fill the chests: a loose stack straight into its slot, a box through the temporary shulker box at `tmp` (set, filled, mined with an iron pickaxe into the chest slot,
 * removed). Slots 0..26 are the left half's, 27..53 the right half's.
 */
function slotCommands(chests, chestSlots, tmp) {
    const out = [];
    for (const [ci, ch] of chests.entries()) for (const [si, sl] of chestSlots[ci].entries()) {
        const x = ch.x + (si < 27 ? 0 : 1), slot = si % 27;
        if (sl.loose) { out.push(`item replace block ${x} ${ch.y} ${ch.z} container.${slot} with minecraft:${sl.loose.it} ${sl.loose.n}`); continue; }
        out.push(`setblock ${tmp.x} ${tmp.y} ${tmp.z} minecraft:white_shulker_box replace`);
        for (const [j, st] of sl.box.entries()) out.push(`item replace block ${tmp.x} ${tmp.y} ${tmp.z} container.${j} with minecraft:${st.it} ${st.n}`);
        out.push(`loot replace block ${x} ${ch.y} ${ch.z} container.${slot} mine ${tmp.x} ${tmp.y} ${tmp.z} minecraft:iron_pickaxe`);
        out.push(`setblock ${tmp.x} ${tmp.y} ${tmp.z} minecraft:air replace`);
    }
    return out;
}

module.exports = { STACK, stackList, pack, sideOf, layout, chestCommands, slotCommands };
