'use strict';
// The kits the tests give their bots (scripts/t26/lib.js `kit`), as data: tools, temporary blocks, food. Moved here from lib.js (TASK:20261212-097, console helper chests) so that the
// harness and the console's helper chests (service/helper.js) give the same thing. Closed list: the console takes a kit kind from KINDS and nothing else.

/** The temporary block of the test worlds (owner Small 4, 2026-11-25: every temporary block is a pumpkin, so a leftover is seen at once). run.sh sets TEMP_BLOCK; the bots' choice reads the same variable. */
const TEMP_BLOCK = (process.env.TEMP_BLOCK || 'pumpkin').split(',')[0].trim().replace(/^minecraft:/, '');

/** Tools: plain diamond (the owner's "full set of tools"); BEST=1 netherite, efficiency 255, unbreakable (strip-mining: "give the best possible tools"). `give` arguments: "minecraft:diamond_pickaxe 1". */
function toolItems(best) {
    const ench = best ? '[enchantments={efficiency:255},unbreakable={}]' : '';
    const m = best ? 'netherite' : 'diamond';
    return ['pickaxe', 'axe', 'shovel', 'sword', 'hoe'].map((k) => `minecraft:${m}_${k}${ench} 1`).concat([`minecraft:shears${best ? '[unbreakable={}]' : ''} 1`]);
}

/** The plain (no component) tools of the kit as [item, count]: what a chest can hold without commands that need item components. */
const plainTools = () => toolItems(false).map((s) => [s.replace(/^minecraft:/, '').replace(/ 1$/, ''), 1]);

const KINDS = Object.freeze(['mining', 'travel']);

/**
 * The stacks of a kit: [[item, count]], a stack is at most the item's stack size (the caller splits). `travel` = what the move tests give (T.kit: the tools, 64 temporary blocks, 32 cooked
 * beef; there is no boat in them). `mining` = what the mine tests give (the same tools, 128 temporary blocks as mine_b; the mine tests give no torches, water bucket or bed: the owner's
 * request of 2026-12-12 names them, so they are listed apart in MINING_EXTRAS and added here).
 */
const MINING_EXTRAS = Object.freeze([['torch', 64], ['water_bucket', 1], ['red_bed', 1]]);
function kitItems(kind, { tempBlock = TEMP_BLOCK } = {}) {
    if (kind === 'travel') return [...plainTools(), [tempBlock, 64], ['cooked_beef', 32]];
    if (kind === 'mining') return [...plainTools(), [tempBlock, 128], ['cooked_beef', 32], ...MINING_EXTRAS];
    throw new Error(`kit: ${KINDS.join(' or ')}`);
}

module.exports = { TEMP_BLOCK, toolItems, plainTools, KINDS, MINING_EXTRAS, kitItems };
