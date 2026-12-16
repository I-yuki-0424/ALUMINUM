'use strict';
// Players and maps on BOT_RUNTIME=rust (host: players.rs, world_view.rs; docs/proposed/bot-rust/unit-console-where.md): the same shapes as the JS service's
// operator.js players()/surface() and world.js mapIndex/mapRegion/mapRefresh, so the routes (web/routes/state.js, inventory.js) stay as they are.

const { Problem } = require('./common');

/** The map's saves while somebody looks at a map: at most one `save-all` in this time (ms); the setting mapSave (seconds) makes it longer. */
const WATCH_MS = 30000;
/** How old the answer "is the world folder readable" of status() may be before the host is asked again (ms). */
const PROBE_MS = 15000;

const members = {
    /** RCON `list` + positions on the host; the harness's bots (this.harnessBots()) are flagged here, as operator.js does. */
    async players() {
        const list = await this._call('players', {});
        const harness = new Map(this.harnessBots().map((b) => [b.name, b.run]));
        return list.map((p) => (harness.has(p.name) && !p.bot ? { ...p, bot: true, harness: harness.get(p.name) } : p));
    },
    surface(x, z, dim = 'overworld') { return this._call('surface', { x, z, dim }); },
    async mapIndex(dim = 'overworld') {
        try { const r = await this._call('map_index', { dim }); this._map = { ok: true, why: null, at: Date.now() }; return r; }
        catch (e) { if (e.status !== 400) this._map = { ok: false, why: e.message, at: Date.now() }; throw e; }
    },
    /** For status(): {map: true | false | null (not known yet), mapWhy}. The host is asked in the background, at most every PROBE_MS. */
    mapState() {
        const m = this._map, now = Date.now();
        if ((!m || now - m.at > PROBE_MS) && !this._mapProbe) this._mapProbe = this.mapIndex().catch(() => {}).finally(() => { this._mapProbe = null; });
        return { map: m ? m.ok : null, mapWhy: m ? m.why : null };
    },
    /** idx and h come as base64 strings: Buffers again, as maps.js serves them. */
    /** Asked one after another, as maps.js queued its decodes (the host decodes under one lock and refuses more than a few slow reads at once). */
    mapRegion(dim, rx, rz, top = null) {
        // a top that is no number (the route's Number('abc') = NaN) would go as null = "no top": refused here as maps.js refuses it
        if (top !== null && top !== undefined && !Number.isInteger(top)) return Promise.reject(new Problem('top must be a whole number from -64 to 320', 400));
        const run = async () => {
            const r = await this._call('map_region', top === null || top === undefined ? { dim, rx, rz } : { dim, rx, rz, top });
            return { ...r, idx: r.idx == null ? null : Buffer.from(r.idx, 'base64'), h: r.h == null ? null : Buffer.from(r.h, 'base64') };
        };
        const p = (this._mapTail || Promise.resolve()).then(run);
        this._mapTail = p.catch(() => {});
        return p;
    },
    mapRefresh() { return this._call('map_refresh', {}); },
    /**
     * A page says that a map is on its screen: the server is asked to save (without waiting for the disk), at most once in WATCH_MS for all viewers together, so that the region
     * files follow the bots and players. Nobody looks = nobody calls = nothing is saved. {saved, why?, nextMs: when asking again can save again}.
     */
    async mapWatch() {
        const now = Date.now(), every = Math.max(WATCH_MS, (Number(this._settings.mapSave) || 0) * 1000), left = (this._mapSaved || 0) + every - now;
        if (left > 0) return { saved: false, ...(this._mapSaveWhy ? { why: this._mapSaveWhy } : {}), nextMs: left };
        this._mapSaved = now; this._mapSaveWhy = null;                          // taken before the call: two viewers at once make one save; a refused one waits too
        try { await this._call('map_refresh', { flush: false }); return { saved: true, nextMs: every }; }
        catch (e) { this._mapSaveWhy = e.message; return { saved: false, why: e.message, nextMs: every }; }
    },
};

/** Puts the members on a class (remote.js: RemoteWorkService). */
function install(Cls) {
    for (const [k, v] of Object.entries(members)) Object.defineProperty(Cls.prototype, k, { value: v, writable: true, configurable: true });
}

module.exports = { install, members };
