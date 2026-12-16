'use strict';
// Whose position the console's buttons use: the player chosen under "I am", or the only human online; never just the first of /api/players.
// (Every button pressed in a real browser: tests/browser/console_map.js.)
const assert = require('assert');
const fs = require('fs'), path = require('path');
const { pickOperator, currentName } = require('../public/work/operator_pick.js');

// the list order of RCON `list` = join order: three humans, the operator last, and a bot
const list = [
    { name: 'Ann_1', bot: false, pos: { x: 12, y: 70, z: -3 }, dimension: 'minecraft:the_nether' },
    { name: 'Bob_2', bot: false, pos: { x: 50, y: 65, z: 60 }, dimension: 'minecraft:overworld' },
    { name: 'Pit1', bot: true, pos: { x: 1, y: 2, z: 3 }, dimension: 'minecraft:overworld' },
    { name: 'Cy_3', bot: false, pos: { x: -420, y: 64, z: 903 }, dimension: 'minecraft:overworld' },
];
assert.deepStrictEqual(pickOperator(list, { name: 'Cy_3' }).player.pos, { x: -420, y: 64, z: 903 });
assert.strictEqual(pickOperator(list, { dim: 'overworld', name: 'Cy_3' }).player.name, 'Cy_3');
// several online and none chosen: the page asks, also when only one of them is in the page's dimension
assert.deepStrictEqual(pickOperator(list, {}).ask, ['Ann_1', 'Bob_2', 'Cy_3']);
assert.deepStrictEqual(pickOperator(list, { dim: 'nether' }).ask, ['Ann_1', 'Bob_2', 'Cy_3']);
assert.strictEqual(pickOperator(list, {}).player, undefined);
// exactly one human: that one
assert.strictEqual(pickOperator([list[2], list[3]], { dim: 'overworld' }).player.name, 'Cy_3');
assert.strictEqual(currentName([list[2], list[3]], null), 'Cy_3'); assert.strictEqual(currentName(list, null), null); assert.strictEqual(currentName([list[0]], 'Cy_3'), 'Cy_3');
// the chosen one offline, in another dimension, without a position: said, nobody else is taken
assert.match(pickOperator(list.slice(0, 3), { name: 'Cy_3' }).error, /Cy_3 is not online \(online: Ann_1, Bob_2/);
assert.match(pickOperator(list, { dim: 'end', name: 'Cy_3' }).error, /Cy_3 is in the overworld, not in the end/);
assert.match(pickOperator([{ ...list[3], pos: null }], {}).error, /did not give a position for Cy_3/);
assert.match(pickOperator([list[2]], {}).error, /no player is online/);
assert.match(pickOperator(null, {}).error, /no player is online/);
// an unknown dimension (a failed read) fits only a button that does not ask for one
assert.ok(pickOperator([{ ...list[3], dimension: null }], { dim: 'overworld' }).error); assert.strictEqual(pickOperator([{ ...list[3], dimension: null }], {}).player.name, 'Cy_3');

// no page picks the first human of the list by itself, and only operator_pick.js (the buttons) and work.js (the poll) read the list
const dir = path.join(__dirname, '..', 'public', 'work');
for (const f of fs.readdirSync(dir).filter((n) => n.endsWith('.js'))) {
    const t = fs.readFileSync(path.join(dir, f), 'utf8');
    assert.ok(!/\.find\(\((\w+)\) => !\1\.bot/.test(t), `${f} takes the first human of the player list: use OperatorPick.me()`);
    if (!['operator_pick.js', 'work.js'].includes(f)) assert.ok(!t.includes("'/api/players'"), `${f} reads the player list itself: use OperatorPick.me()`);
}
console.log('operator pick: ok');
