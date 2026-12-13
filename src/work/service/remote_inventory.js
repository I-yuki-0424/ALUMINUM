'use strict';
// Inventories (host: inventory.rs) on BOT_RUNTIME=rust: stubs answering 501 until the console-port task fills them in (docs/proposed/bot-rust/service.md section 6).
const { notPorted } = require('./common');

const DOC = 'docs/proposed/bot-rust/service.md section 6';

const members = {
    inventory() { throw notPorted('inventory', DOC); },
    moveStack() { throw notPorted('moveStack', DOC); },
    moveAllStacks() { throw notPorted('moveAllStacks', DOC); },
    enderStorage() { throw notPorted('enderStorage', DOC); },
    kitBot() { throw notPorted('kitBot', DOC); },
};

/** Puts the members on a class (remote.js: RemoteWorkService). */
function install(Cls) {
    for (const [k, v] of Object.entries(members)) Object.defineProperty(Cls.prototype, k, { value: v, writable: true, configurable: true });
}

module.exports = { install, members };
