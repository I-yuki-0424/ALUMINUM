'use strict';
// Inventories on BOT_RUNTIME=rust (host: rust/aipbot/src/host/service/inventory.rs, docs/proposed/bot-rust/unit-console-inventory.md): the members of
// inventories.js (`inventory`, `moveStack`, `moveAllStacks`), ender.js (`enderStorage`) and operator.js (`kitBot`), answered by the host with the JS reply shapes.
// The host reads and moves through ITS RCON (closed command forms), so nothing here needs `svc.rcon`; the refusals keep the JS words and statuses
// (400 bad target, 409 an Ender Storage chest or the server's own refusal, 503 without RCON where one is needed).
// Not carried over: `kitBot`'s `quiet` (the host always notes what it gave) and the service option `kit` (the host uses DEFAULT_KIT of common.js).

const members = {
    /** inventories.js `inventory(target)`: target { type: 'entity', name } | { type: 'block', x, y, z } -> { kind, id?, size, slots: [{ slot, id, count, label, damage, max?, enchanted, nbt, name?, left? }], readOnly?, note? }. */
    inventory(target) { return this._call('inventory', { target }); },

    /** inventories.js `moveStack({ src, srcSlot, dst, dstSlot })` -> { moved: { id, count }, from, to }. `dstSlot` null = the first free slot. */
    moveStack({ src, srcSlot, dst, dstSlot = null } = {}) { return this._call('move_stack', { src, srcSlot, dst, dstSlot }); },

    /** inventories.js `moveAllStacks({ src, dst })` -> { moved: [{ id, count }], stopped: string | null }. */
    moveAllStacks({ src, dst } = {}) { return this._call('move_all_stacks', { src, dst }); },

    /** ender.js `enderStorage()` -> { colours, available, savedAt, frequencies }. */
    enderStorage() { return this._call('ender_storage', {}); },

    /** operator.js `kitBot(name)` -> { given: ['iron_pickaxe x3', ...] }. */
    kitBot(name) { return this._call('kit_bot', { name }); },
};

/** Puts the members on a class (remote.js: RemoteWorkService). */
function install(Cls) {
    for (const [k, v] of Object.entries(members)) Object.defineProperty(Cls.prototype, k, { value: v, writable: true, configurable: true });
}

module.exports = { install, members };
