'use strict';
// Tag page "My position": the operator is chosen by the page's dimension (and name), not as the first non-bot of /api/players.
const assert = require('assert');
const { pickOperator } = require('../public/work/operator_pick.js');

// the list order of RCON `list` = join order: a human in the nether first, the operator second, a bot the host had dropped from its map third
const list = [
    { name: 'Guest', bot: false, pos: { x: 12, y: 70, z: -3 }, dimension: 'minecraft:the_nether' },
    { name: 'Seia_Y', bot: false, pos: { x: -420, y: 64, z: 903 }, dimension: 'minecraft:overworld' },
    { name: 'Pit1', bot: true, pos: { x: 1, y: 2, z: 3 }, dimension: 'minecraft:overworld' },
];
// the old page: find(q => !q.bot && q.pos) = Guest, whose nether coordinates went into an overworld tag
assert.strictEqual(list.find((q) => !q.bot && q.pos).name, 'Guest');
assert.strictEqual(pickOperator(list, { dim: 'overworld' }).player.name, 'Seia_Y');
assert.strictEqual(pickOperator(list, { dim: 'nether' }).player.name, 'Guest');
assert.deepStrictEqual(pickOperator(list, { dim: 'overworld' }).others, ['Guest']);
assert.strictEqual(pickOperator(list, { dim: 'overworld', name: 'Seia_Y' }).player.name, 'Seia_Y');
assert.match(pickOperator(list, { dim: 'end' }).error, /Guest is in minecraft:the_nether.*not in minecraft:the_end/);
assert.match(pickOperator(list, { name: 'Nobody' }).error, /Nobody is not online/);
assert.match(pickOperator([list[2]], {}).error, /no operator online/);
assert.match(pickOperator(null, {}).error, /no operator online/);
// no dimension known (a failed Dimension read): still usable when nothing else fits
assert.strictEqual(pickOperator([{ name: 'A', bot: false, pos: { x: 1, y: 2, z: 3 }, dimension: null }], { dim: 'overworld' }).error !== undefined, true);
assert.strictEqual(pickOperator([{ name: 'A', bot: false, pos: { x: 1, y: 2, z: 3 }, dimension: null }], {}).player.name, 'A');
console.log('operator pick: ok');
