'use strict';
// Players and maps on BOT_RUNTIME=rust (host: players.rs, world_view.rs; docs/proposed/bot-rust/unit-console-where.md): the same shapes as the JS service's
// operator.js players()/surface() and world.js mapIndex/mapRegion/mapRefresh, so the routes (web/routes/state.js, inventory.js) stay as they are.

const members = {
    /** RCON `list` + positions on the host; the harness's bots (this.harnessBots()) are flagged here, as operator.js does. */
    async players() {
        const list = await this._call('players', {});
        const harness = new Map(this.harnessBots().map((b) => [b.name, b.run]));
        return list.map((p) => (harness.has(p.name) && !p.bot ? { ...p, bot: true, harness: harness.get(p.name) } : p));
    },
    surface(x, z, dim = 'overworld') { return this._call('surface', { x, z, dim }); },
    mapIndex(dim = 'overworld') { return this._call('map_index', { dim }); },
    /** idx and h come as base64 strings: Buffers again, as maps.js serves them. */
    async mapRegion(dim, rx, rz, top = null) {
        const r = await this._call('map_region', top === null || top === undefined ? { dim, rx, rz } : { dim, rx, rz, top });
        return { ...r, idx: r.idx == null ? null : Buffer.from(r.idx, 'base64'), h: r.h == null ? null : Buffer.from(r.h, 'base64') };
    },
    mapRefresh() { return this._call('map_refresh', {}); },
};

/** Puts the members on a class (remote.js: RemoteWorkService). */
function install(Cls) {
    for (const [k, v] of Object.entries(members)) Object.defineProperty(Cls.prototype, k, { value: v, writable: true, configurable: true });
}

module.exports = { install, members };
