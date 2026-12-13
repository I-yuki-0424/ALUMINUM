'use strict';
// Reads (host: reads.rs) on BOT_RUNTIME=rust: the entity and container lists, the find preview, the dimension list, the range check, the bots of a number range,
// the Leave button and the Brain page's tick line, as the JS service answers them (commands.js nearbyEntities / containersNear / survey / leavePit,
// jobs.js botsInRange / checkRange / dimensionsList; docs/proposed/bot-rust/unit-console-reads.md).
const { Problem, need, BOT_NAME, ITEM_ID } = require('./common');

/** How long the Leave button waits for the bot to come out of its pit (a pillar of forty levels takes minutes). */
const LEAVE_MAX_MS = 20 * 60000;

const name = (n) => { need(typeof n === 'string' && BOT_NAME.test(n), 'bot name: 3-16 letters, digits or _'); return n; };
const members = {
    /** Entities near a bot, nearest first (attack / pickup / look_at): the host's list, `[{id, type, kind, username, item, dist, pos}]`. */
    async nearbyEntities(n, radius = 32) { return this._call('nearby_entities', { name: name(n), radius }); },
    /** Container blocks in the chunks a bot has loaded within `radius` of it: `[{x, y, z, block, site}]`. */
    async containersNear(n, radius = 24) { return this._call('containers_near', { name: name(n), radius }); },
    /** What `gather` would find for a target around a bot (the page's Find button). */
    async survey(n, target, radius = 32) {
        need(typeof target === 'string' && ITEM_ID.test(target), 'target: a block or item name');
        need(Number.isInteger(radius) && radius >= 4 && radius <= 64, 'radius: 4..64');
        return this._call('survey', { name: name(n), target, radius });
    },
    /** Check a designated range without making anything (POST /api/range/check): the host's answer (range, limits, centre, twin). */
    async checkRange(spec) {
        need(spec && typeof spec === 'object' && !Array.isArray(spec), 'range missing');
        return this._call('check_range', { range: spec });
    },
    /** The dimensions the console knows of: the three vanilla ones, those a bot is in, those a tagged site stands in. */
    async dimensionsList() { return this._call('dimensions_list', {}); },
    /**
     * The bots numbered `from` to `to` (Work3 is number 3), SYNCHRONOUS (routes/jobs.js and jobs.js `_withRange` call it without awaiting): the pure rule of jobs.js
     * over the mirror's roster. `botsInRangeHost` asks the host the same question (the two must agree; the host's roster is the truth).
     */
    botsInRange(from, to) {
        need(Number.isInteger(from) && Number.isInteger(to), 'from and to must be whole numbers (Work3 is number 3)', 400);
        const lo = Math.min(from, to), hi = Math.max(from, to);
        const names = [...this.bots.values()].filter((r) => !r.removed).map((r) => ({ name: r.name, n: /(\d+)$/.exec(r.name) })).filter((x) => x.n && +x.n[1] >= lo && +x.n[1] <= hi)
            .sort((a, b) => +a.n[1] - +b.n[1] || a.name.localeCompare(b.name)).map((x) => x.name);
        need(names.length, `no bot is numbered ${lo}..${hi}`, 404);
        return names;
    },
    async botsInRangeHost(from, to) { return this._call('bots_in_range', { from, to }); },
    /**
     * Bring a bot out of its pit by the pillar method (idle bots only: pause the job first). The host runs it as the bot's command `leave_pit` (Stop cancels it);
     * this waits for its end in the mirror and answers as commands.js did: `{ok, how, levels?, dug?}` or `{ok: false, reason, detail?}`.
     */
    async leavePit(n) {
        name(n);
        await this.ready;
        const r = await this._call('leave_pit', { name: n });
        const rec = this._rec(n);
        let c = rec.cmd && rec.cmd.id === r.id ? rec.cmd : null;
        if (!c) { this._cmd(rec, { ...r.cmd, args: {} }); c = rec.cmd; }
        const limit = this._leaveMaxMs || LEAVE_MAX_MS, t0 = Date.now();
        while (c.status === 'running') {
            if (rec.removed || this._closed) return { ok: false, reason: 'disconnected' };
            // a view built before the host recorded the command clears rec.cmd, the next one makes a new object of the same id: follow the mirror's
            if (rec.cmd && rec.cmd.id === r.id) c = rec.cmd;
            else if (rec.cmd) return { ok: false, reason: 'replaced' };
            if (c.status !== 'running') break;
            if (Date.now() - t0 > limit) { c.cancel.cancelled = true; return { ok: false, reason: 'timeout' }; }
            await new Promise((res) => setTimeout(res, this._leavePollMs || 250));
        }
        const res = c.result || {};
        let detail = res.detail;
        if (typeof detail === 'string') { try { detail = JSON.parse(detail); } catch (_) { /* a cut text stays text */ } }
        if (c.status === 'ok' || res.ok) return { ok: true, ...(detail && typeof detail === 'object' ? detail : {}) };
        return { ok: false, reason: res.reason || c.status, ...(detail !== undefined && detail !== null ? { detail } : {}) };
    },
    /** The server's RCON, the one command the console reads: `tick query` (routes/brain.js). Anything else is refused. */
    async rcon(cmd) {
        if (cmd !== 'tick query') throw new Problem('rcon: only "tick query" is served by the Rust host', 400);
        const r = await this._call('tick_query', {});
        return r.text;
    },
};

/** Puts the members on a class (remote.js: RemoteWorkService). */
function install(Cls) {
    for (const [k, v] of Object.entries(members)) Object.defineProperty(Cls.prototype, k, { value: v, writable: true, configurable: true });
}

module.exports = { install, members, LEAVE_MAX_MS };
