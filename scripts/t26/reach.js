'use strict';
// Can the crew walk to its chests and from them to the site? (TASK-20261216-101, t11.) Test code, pure: the world comes in as `solid(x, y, z)` -> true | false | null (not loaded).
// A plain flood fill with the moves of a player on foot: a step to the four sides, a jump of one, a fall of at most three. Not the bot's path search, on purpose: the harness judges the place it chose
// by something that does not share the search's faults. rust/aipbot/tests/build_chests_sim.rs has the same moves in its own flood. No swimming, no digging, no blocks set.
const FALL = 3, MAX_CELLS = 400000;
const key = (c) => `${c.x},${c.y},${c.z}`;

/**
 * The cells reached on foot from the feet cells `starts`: Map key -> cell. `stop(c)`: ends the flood at the first cell it is true for. `o.bounds` {x0,x1,y0,y1,z0,z1}: nothing outside counts.
 * Returns { seen, hit, unknown: a cell that is not loaded stood in the way }.
 */
function flood(solid, starts, { bounds = null, stop = () => false } = {}) {
    const seen = new Map(), q = []; let unknown = false;
    const is = (x, y, z) => { if (bounds && (x < bounds.x0 || x > bounds.x1 || y < bounds.y0 || y > bounds.y1 || z < bounds.z0 || z > bounds.z1)) return true; const s = solid(x, y, z); if (s === null) { unknown = true; return true; } return s; };
    const fits = (x, y, z) => !is(x, y, z) && !is(x, y + 1, z);
    const add = (c) => { const k = key(c); if (!seen.has(k)) { seen.set(k, c); q.push(c); } };
    for (const s of starts) add(s);
    for (let i = 0; i < q.length && seen.size < MAX_CELLS; i++) {
        const c = q[i];
        if (stop(c)) return { seen, hit: c, unknown };
        for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
            const x = c.x + dx, z = c.z + dz;
            if (fits(x, c.y, z)) { for (let d = 0; d <= FALL; d++) { if (!is(x, c.y - d - 1, z)) continue; add({ x, y: c.y - d, z }); break; } }
            else if (!is(c.x, c.y + 2, c.z) && fits(x, c.y + 1, z) && is(x, c.y, z)) add({ x, y: c.y + 1, z });
        }
    }
    return { seen, hit: null, unknown };
}

/** The feet cells a chest is opened from: beside it (corners too), level or one up or down. `double`: its right half at x + 1. */
function beside(ch) {
    const out = [], xs = ch.double ? [ch.x, ch.x + 1] : [ch.x];
    for (let x = ch.x - 1; x <= xs[xs.length - 1] + 1; x++) for (let z = ch.z - 1; z <= ch.z + 1; z++) { if (z === ch.z && xs.includes(x)) continue; for (const y of [ch.y, ch.y - 1, ch.y + 1]) out.push({ x, y, z }); }
    return out;
}

/**
 * The crew's ways: from `start` (a feet cell) to every chest, and from every chest to the site (`box` {x, z, sx, sz}: a cell at most two from its footprint, at any height).
 * Returns { bad: [{ x, y, z, why }], unknown: some way ended at cells that are not loaded }: no chest in `bad` = the place is good.
 */
function check(solid, { start, chests, box, bounds = null }) {
    const bad = [], from = flood(solid, [start], { bounds }); let unknown = from.unknown;
    const atSite = (c) => c.x >= box.x - 2 && c.x <= box.x + box.sx + 1 && c.z >= box.z - 2 && c.z <= box.z + box.sz + 1;
    const good = new Set();
    for (const ch of chests) {
        const there = beside(ch).filter((c) => from.seen.has(key(c)));
        if (!there.length) { bad.push({ x: ch.x, y: ch.y, z: ch.z, why: 'no way from the start' }); continue; }
        const f = flood(solid, there, { bounds, stop: (c) => atSite(c) || good.has(key(c)) });
        if (!f.hit) { unknown = unknown || f.unknown; bad.push({ x: ch.x, y: ch.y, z: ch.z, why: 'no way to the site' }); } else for (const c of there) good.add(key(c));
    }
    return { bad, unknown: bad.length > 0 && unknown };
}

/** What a player cannot walk through, by the block a service read gives (null: not loaded). Lava and fire count as walls, water too (nobody swims here). */
const solidBlock = (b) => (!b ? null : /^(lava|fire|soul_fire|water|bubble_column|powder_snow|sweet_berry_bush|magma_block)$/.test(b.name) ? true : b.boundingBox === 'block');

/** The box of the world the ways are looked for in: the stock's block, the site's near edge, 16 cells round them. */
function boundsOf({ rect, y, box, pad = 16 }) {
    const near = (a0, a1, b0, b1) => (a1 < b0 ? b0 : a0 > b1 ? b1 : Math.max(a0, b0)), x = near(rect.x0, rect.x1, box.x, box.x + box.sx - 1), z = near(rect.z0, rect.z1, box.z, box.z + box.sz - 1);
    return { x0: Math.min(rect.x0, x) - pad, x1: Math.max(rect.x1, x) + pad, y0: y - 12, y1: y + 16, z0: Math.min(rect.z0, z) - pad, z1: Math.max(rect.z1, z) + pad };
}

/** The world as it will be when the stock stands (build_t.js): its block cleared four high over a floor, the double chests in it. */
function withStock(solid, { rect, y, chests }) {
    const ch = new Set(chests.flatMap((c) => [`${c.x},${c.y},${c.z}`, `${c.x + 1},${c.y},${c.z}`]));
    return (x, y1, z) => {
        if (ch.has(`${x},${y1},${z}`)) return true;
        if (x >= rect.x0 - 1 && x <= rect.x1 + 1 && z >= rect.z0 - 1 && z <= rect.z1 + 1) { if (y1 >= y && y1 <= y + 4) return false; if (y1 === y - 1) return true; }
        return solid(x, y1, z);
    };
}

module.exports = { flood, beside, check, solidBlock, boundsOf, withStock };
