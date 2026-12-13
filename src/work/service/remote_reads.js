'use strict';
// Reads (host: reads.rs) on BOT_RUNTIME=rust: stubs answering 501 until the console-port task fills them in (docs/proposed/bot-rust/service.md section 6).
const { notPorted } = require('./common');

const DOC = 'docs/proposed/bot-rust/service.md section 6';

const members = {
    nearbyEntities() { throw notPorted('nearbyEntities', DOC); },
    containersNear() { throw notPorted('containersNear', DOC); },
    survey() { throw notPorted('survey', DOC); },
    checkRange() { throw notPorted('checkRange', DOC); },
    dimensionsList() { throw notPorted('dimensionsList', DOC); },
    botsInRange() { throw notPorted('botsInRange', DOC); },
    leavePit() { throw notPorted('leavePit', DOC); },
    rcon() { throw notPorted('rcon', DOC); },
};

/** Puts the members on a class (remote.js: RemoteWorkService). */
function install(Cls) {
    for (const [k, v] of Object.entries(members)) Object.defineProperty(Cls.prototype, k, { value: v, writable: true, configurable: true });
}

module.exports = { install, members };
