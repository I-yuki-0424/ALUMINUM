'use strict';
// Who the person at this page is in the game: the setting "I am" in the header, kept in this browser per world, and the one function behind every button that uses the operator's
// position (Tags, Pits, Structures, the command panel, the inventory panes, "Come to me"). The upper part is plain logic (also loaded by Node for tests).
// /api/players lists every player of the world in join order with the block position and the full dimension id. The first human of that list is NOT the person who pressed: with
// three people online the buttons gave somebody else's coordinates. So: the name that was chosen, or the only human online; with several and none chosen the page asks.
(function (root) {
    const DIM = { overworld: 'minecraft:overworld', nether: 'minecraft:the_nether', end: 'minecraft:the_end' };
    const full = (d) => (d ? DIM[d] || (String(d).includes(':') ? String(d) : `minecraft:${d}`) : null);
    const short = (d) => String(d || 'unknown dimension').replace(/^minecraft:(the_)?/, '').replace(/_/g, ' ');
    const humansOf = (list) => (list || []).filter((q) => q && !q.bot);
    /** The name that counts as "me": the chosen one, else the only human online, else null. */
    function currentName(list, chosen) { const l = humansOf(list); return chosen || (l.length === 1 ? l[0].name : null); }
    /** @param list rows of /api/players; @param o { dim: the page's dimension (overworld, nether, end or an id; absent = any), name: who was chosen in "I am" }
     *  @returns { player } or { error } (a sentence for the toast), with ask: [names] when the person has to say who they are */
    function pickOperator(list, o = {}) {
        const humans = humansOf(list), name = currentName(list, o.name);
        if (!name) return humans.length ? { error: `several players are online (${humans.map((q) => q.name).join(', ')}): choose yourself under "I am" at the top`, ask: humans.map((q) => q.name) } : { error: 'no player is online (or the server does not answer over RCON)' };
        const p = humans.find((q) => q.name === name);
        if (!p) return { error: `${name} is not online${humans.length ? ` (online: ${humans.map((q) => q.name).join(', ')}; "I am" at the top changes who you are)` : ''}` };
        if (!p.pos) return { error: `the server did not give a position for ${name}: try again` };
        const want = full(o.dim);
        if (want && full(p.dimension) !== want) return { error: `${name} is in the ${short(p.dimension)}, not in the ${short(want)}: choose that dimension here, or move there` };
        return { player: p };
    }
    const logic = { pickOperator, currentName, full, short };
    if (typeof module !== 'undefined' && module.exports) { module.exports = logic; return; }

    // ---- the page's side (ui.js: api, h, $, choose, Keep, WORLD)
    const key = () => `iam.${WORLD}`, chosen = () => Keep.get(key()), listeners = new Set();
    let sel = null, shown = '';
    function choosePlayer(name) { Keep.set(key(), name || null); shown = ''; sync(getPlayers()); for (const f of listeners) f(); }
    /** The header's list: the humans online, and the chosen one even while offline. Built on the first call, rebuilt only when it changed (an open list must stay open). */
    function sync(list) {
        if (!sel) {
            sel = h('select', { id: 'iam', class: 'sel', 'aria-label': 'I am', onchange: () => choosePlayer(sel.value) });
            $('#chips').before(h('label', { class: 'world-pick', title: 'your own player in this world: every button that uses your position takes this one (kept in this browser, per world)' }, h('span', { class: 'muted small', text: 'I am' }), sel));
        }
        const mine = chosen(), names = humansOf(list).map((q) => q.name), now = JSON.stringify([mine, names]);
        if (now === shown || document.activeElement === sel) return;
        shown = now;
        sel.replaceChildren(h('option', { value: '', text: names.length ? 'choose your player' : 'nobody online' }), ...names.map((n) => h('option', { value: n, text: n })), mine && !names.includes(mine) ? h('option', { value: mine, text: `${mine} (offline)` }) : null);
        sel.value = currentName(list, mine) || '';
    }
    /** The operator's own player, read from the server now: { name, pos, dimension }. Asks once when several are online and none is chosen; throws the reason otherwise. */
    async function me(o = {}) {
        const list = await api('GET', '/api/players');
        let r = pickOperator(list, { ...o, name: chosen() });
        if (r.ask) {
            const n = await choose('Which player are you?', r.ask.map((x) => ({ value: x, text: x })));
            if (!n) throw new Error('cancelled');
            choosePlayer(n); r = pickOperator(list, { ...o, name: n });
        }
        if (r.error) throw new Error(r.error);
        return r.player;
    }
    const text = (p) => `${p.name} in the ${short(p.dimension)} at ${Math.floor(p.pos.x)} ${Math.floor(p.pos.y)} ${Math.floor(p.pos.z)}`;
    root.OperatorPick = { ...logic, sync, me, text, myName: () => currentName(getPlayers(), chosen()), onChange: (f) => listeners.add(f) };
})(typeof window !== 'undefined' ? window : globalThis);
