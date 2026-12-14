'use strict';
// Which player the "My position" buttons use (Tag page). Plain script (also loaded by Node for tests).
// The list of /api/players has every player of the world in `list` order (join order, bots included when the host does not know them as bots),
// each with the block position and the full dimension id. The first non-bot is NOT the operator who pressed when two humans are online
// or when the one at the top is in another dimension: its x z are then coordinates of another dimension.
(function (root) {
    const full = (d) => (d ? (String(d).includes(':') ? String(d) : `minecraft:${d}`) : null);
    const DIM = { overworld: 'minecraft:overworld', nether: 'minecraft:the_nether', end: 'minecraft:the_end' };
    /** @param list rows of /api/players; @param o { dim: 'overworld'|'nether'|'end' (the page's dimension), name: the operator's own player name when known }
     *  @returns { player } or { error } (a sentence for the toast) */
    function pickOperator(list, o = {}) {
        const humans = (list || []).filter((q) => q && !q.bot && q.pos);
        if (!humans.length) return { error: 'no operator online (needs RCON)' };
        const want = o.dim ? DIM[o.dim] || full(o.dim) : null;
        const named = o.name ? humans.filter((q) => q.name === o.name) : humans;
        if (!named.length) return { error: `${o.name} is not online` };
        const here = want ? named.filter((q) => full(q.dimension) === want) : named;
        if (!here.length) return { error: `${named.map((q) => `${q.name} is in ${q.dimension || 'an unknown dimension'}`).join(', ')}, not in ${want}: choose the page's dimension or move there` };
        const unknown = here.filter((q) => !q.dimension);
        const p = here.find((q) => q.dimension) || unknown[0];
        return { player: p, others: humans.filter((q) => q !== p).map((q) => q.name) };
    }
    const api = { pickOperator };
    if (typeof module !== 'undefined' && module.exports) module.exports = api; else root.OperatorPick = api;
})(typeof window !== 'undefined' ? window : globalThis);
