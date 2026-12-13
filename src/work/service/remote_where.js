'use strict';
// Players and maps (host: world_view.rs, players.rs) on BOT_RUNTIME=rust: stubs answering 501 until the console-port task fills them in (docs/proposed/bot-rust/service.md section 6).
const { notPorted } = require('./common');

const DOC = 'docs/proposed/bot-rust/service.md section 6';

const members = {
    players() { throw notPorted('players', DOC); },
    surface() { throw notPorted('surface', DOC); },
    mapIndex() { throw notPorted('mapIndex', DOC); },
    mapRegion() { throw notPorted('mapRegion', DOC); },
    mapRefresh() { throw notPorted('mapRefresh', DOC); },
};

/** Puts the members on a class (remote.js: RemoteWorkService). */
function install(Cls) {
    for (const [k, v] of Object.entries(members)) Object.defineProperty(Cls.prototype, k, { value: v, writable: true, configurable: true });
}

module.exports = { install, members };
