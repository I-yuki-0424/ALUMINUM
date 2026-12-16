'use strict';
// The harness's own judge of a chest place (scripts/t26/reach.js, TASK-20261216-101): the flood fill on small worlds, the world with the stock in it, the precondition `bad_placement`, and
// the Jobs page's lines of the chests a job cannot use.
const assert = require('assert');
const R = require('../scripts/t26/reach'), V = require('../scripts/t26/validity'), SK = require('../src/work/operator/stock');
const { chestLines } = require('../public/work/chests.js');

/** A floor at y -1 and boxes of stone; `holes`: cells taken out. */
const world = (boxes = [], holes = []) => (x, y, z) => !holes.some((h) => h[0] === x && h[1] === y && h[2] === z) && (y <= -1 || boxes.some(([a, b, c, d, e, f]) => x >= a && x <= d && y >= b && y <= e && z >= c && z <= f));
const bounds = { x0: -12, x1: 30, y0: -8, y1: 12, z0: -12, z1: 12 }, start = { x: 0, y: 0, z: 0 }, box = { x: 20, z: -2, sx: 5, sz: 5 };
const chest = (x, y = 0) => ({ x, y, z: 0 });
const at = (boxes, ch, holes) => R.check(world([...boxes, [ch.x, ch.y, ch.z, ch.x, ch.y, ch.z]], holes), { start, chests: [ch], box, bounds });
const ok = (n) => console.log(`  ok ${n}`);

async function main() {
    assert.deepStrictEqual(at([], chest(8)).bad, []);
    assert.deepStrictEqual(at([[6, 0, -5, 6, 1, 5]], chest(8)).bad, [], 'a wall two high with a way round');
    assert.strictEqual(at([[6, 2, -12, 10, 2, 12], [6, 0, -12, 10, 1, 12]], chest(8, 3)).bad[0].why, 'no way from the start', 'a ledge three high');
    assert.strictEqual(at([[7, 0, -1, 9, 2, 1]], { x: 8, y: 0, z: 0 }).bad.length, 1, 'walled in');
    assert.deepStrictEqual(at([[5, 0, -2, 11, 0, 2]], chest(8, 1)).bad, [], 'one step up is a jump');
    ok('walls, ledges, steps');
    // a pit four deep between the chest and the site, over the whole width; three deep can be fallen into but not climbed out of
    const pit = (d) => (x, y, z) => (x >= 12 && x <= 14 ? y <= -1 - d : y <= -1) || (x === 8 && y === 0 && z === 0);
    for (const d of [4, 3]) assert.strictEqual(R.check(pit(d), { start, chests: [chest(8)], box, bounds }).bad[0].why, 'no way to the site', `pit ${d}`);
    assert.deepStrictEqual(R.check(pit(1), { start, chests: [chest(8)], box, bounds }).bad, []);
    ok('from the chest to the site');
    const un = R.check((x, y) => (x > 4 ? null : y <= -1), { start, chests: [chest(8)], box, bounds });
    assert.ok(un.unknown && un.bad.length === 1, 'not loaded is said, not taken for a wall');
    ok('cells that are not loaded');

    // the harness's own layout: every chest of it can be walked to from the top of chest 0, on broken ground too (the stock's block is cleared and floored)
    for (const side of ['w', 'n']) {
        const C = { x: 0, y: 0, z: 0 }, { chests, rect } = SK.layout(12, C, side), b2 = side === 'w' ? { x: 5, z: 0, sx: 9, sz: 9 } : { x: 0, z: 4, sx: 9, sz: 9 };
        const rough = (x, y, z) => y <= -1 - ((x * 7 + z * 3) % 2 === 0 ? 1 : 0), solid = R.withStock(rough, { rect, y: 0, chests });
        const o = { start: { x: 0, y: 1, z: 0 }, chests: chests.map((c) => ({ ...c, double: true })), box: b2, bounds: R.boundsOf({ rect, y: 0, box: b2 }) };
        assert.deepStrictEqual(R.check(solid, o).bad, [], side);
        const last = chests[chests.length - 1], shut = (x, y, z) => solid(x, y, z) || (y >= 0 && y <= 3 && Math.max(Math.abs(x - last.x), Math.abs(z - last.z)) === 2);
        assert.ok(R.check(shut, o).bad.some((c) => c.x === last.x && c.z === last.z), 'the one shut in is named');
    }
    ok('the stock layout');
    assert.deepStrictEqual([null, { name: 'stone', boundingBox: 'block' }, { name: 'short_grass', boundingBox: 'empty' }, { name: 'lava', boundingBox: 'empty' }].map(R.solidBlock), [null, true, false, true]);

    await assert.rejects(V.checkStart({ cmd: async () => '' }, { walk: async () => [{ x: 1, y: -2, z: 3, why: 'no way from the start' }] }), (e) => e instanceof V.PreconditionError && /bad_placement: chest 1,-2,3/.test(e.message));
    await V.checkStart({ cmd: async () => '' }, { walk: async () => [] });
    assert.match(V.result({ valid: false, why: 'bad_placement: chest 1,-2,3', state: 'crashed' }).line, /validity=INVALID:bad_placement:_chest_1,-2,3 /);
    ok('bad_placement makes the run INVALID');

    assert.deepStrictEqual(chestLines([{ at: { x: 1, y: 2, z: 3 }, state: 'read' }, { at: { x: 4, y: 5, z: 6 }, state: 'unreachable', why: 'no way to it (no more cells)', nearest: { x: 7, y: 5, z: 6 }, tries: 2, by: 'Work1' }, { at: [9, 9, 9], state: 'blocked', why: 'stone on its lid', tries: 1, by: 'Work2' }]),
        ['chest 4,5,6 unreachable: no way to it (no more cells); nearest cell 7,5,6 (tried 2 times, last by Work1)', 'chest 9,9,9 blocked: stone on its lid (tried 1 time, last by Work2)']);
    assert.deepStrictEqual(chestLines(undefined), []);
    ok('the lines of the Jobs page');
    console.log('test_t26_reach_pure: ok');
}
main().catch((e) => { console.error(e); process.exit(1); });
