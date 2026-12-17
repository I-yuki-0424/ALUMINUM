'use strict';
// Command panel: pick bots (all / selected / one), pick a command from a grouped dropdown, fill a form that is generated from the
// server's catalog (/api/commands/catalog): coordinates with "operator / bot / map" helpers, nearby-entity and item dropdowns, direction
// and slope selects. Nobody has to remember a syntax. Used on the Bots page (batch) and in a bot's detail pane (one bot).
let CATALOG = null;
async function loadCatalog() { if (!CATALOG) CATALOG = await api('GET', '/api/commands/catalog'); return CATALOG; }

const DIRS = ['north', 'south', 'east', 'west'];
const DESTS = [['hand', 'main hand'], ['off_hand', 'off hand'], ['head', 'head'], ['chest', 'chest'], ['legs', 'legs'], ['feet', 'feet']];
const COMMON = ['cobblestone', 'dirt', 'oak_planks', 'stone', 'iron_pickaxe', 'diamond_pickaxe', 'bread', 'torch', 'crafting_table', 'furnace', 'chest', 'stick', 'coal', 'oak_log', 'iron_ingot', 'raw_iron'];

/** What a command's end means, in plain words (the closed list of reasons: src/skills/runner.js REASONS, and the host's own). */
const REASON_TEXT = {
    invalid_args: 'the values given do not fit the command', invalid_target: 'the target does not exist, or is not of the right kind', missing_item: 'the bot does not have the item it needs', missing_tool: 'the bot has no tool that can break this block',
    missing_materials: 'the bot lacks the ingredients or the fuel', no_station: 'no crafting table, furnace or container is close enough', unreachable: 'the bot found no way to get there', stuck: 'the bot stopped getting closer to its target',
    precondition_failed: 'something the command needs was not given (nothing was done)', protected: 'that block is protected: the bots never break placed chests and tagged blocks', not_visible: 'something blocks the bot\'s view of the target',
    not_confirmed: 'the bot tried, but the server did not accept it', target_lost: 'the target is gone', timeout: 'it took too long and was given up', died: 'the bot died', disconnected: 'the bot lost its connection', cancelled: 'it was stopped', refused: 'the server or the host refused it', internal: 'a program error in the bot (see the Log page)',
};
const REFUSED_TEXT = { offline: 'the bot is offline', connecting: 'the bot is still connecting', waiting: 'the bot is waiting to reconnect', 'no such bot': 'there is no bot of this name' };
const reasonText = (r) => REASON_TEXT[r] || String(r || 'no reason was given').replace(/_/g, ' ');
const refusedText = (why) => { const b = /^busy with (.*) \(send Stop first\)$/.exec(String(why)); return b ? `the bot is busy with ${b[1].replace(/_/g, ' ')}: press Stop first` : REFUSED_TEXT[why] || String(why || 'refused without a reason'); };
/** The sentence inside a result's detail (an object, or its JSON text, or plain text). */
function detailText(d) {
    if (typeof d === 'string') { try { d = JSON.parse(d); } catch (_) { return /^[[{]/.test(d) ? '' : d.slice(0, 200); } }          // (a cut JSON text says nothing to a reader)
    const w = d && typeof d === 'object' ? d.why || d.error || d.message : d;
    return typeof w === 'string' ? w.slice(0, 200) : '';
}
/** A command's state as a sentence: { done, ok, text }. */
function commandText(c) {
    const name = c.name.replace(/_/g, ' ');
    if (c.status === 'running') return { done: false, ok: true, text: `${name}: running${c.progress ? ` (${progText(c.progress)})` : '…'}` };
    if (c.status === 'ok') return { done: true, ok: true, text: `${name}: done` };
    const r = c.result || {}, why = detailText(r.detail);
    return { done: true, ok: false, text: `${name}: ${c.status === 'cancelled' && !r.reason ? 'stopped' : `failed, ${reasonText(r.reason || c.status)}`}${why ? ` (${why})` : ''}` };
}

/**
 * @param o { targets: () => [{ value, label, names }], S: () => state, players: () => [..], fixed: bool (no target dropdown) }
 */
function CommandPanel(o) {
    const targetSel = h('select', { class: 'sel', 'aria-label': 'Target bots' }), cmdSel = h('select', { class: 'sel wide', 'aria-label': 'Command' });
    const doc = h('div', { class: 'muted small cmd-doc' }), fields = h('div', { class: 'cmd-fields' }), result = h('div', { class: 'cmd-result' });
    const items = h('datalist', { id: `items-${Math.random().toString(36).slice(2, 7)}` });
    const dims = h('datalist', { id: 'cmd-dims' }, ['overworld', 'nether', 'end', 'twilightforest:twilight_forest'].map((d) => h('option', { value: d })));
    let spec = null, inputs = {}, entityRefresh = null;

    const names = () => { const t = o.targets().find((x) => x.value === targetSel.value) || o.targets()[0]; return t ? t.names : []; };
    const single = () => (names().length === 1 ? names()[0] : null);

    async function refreshItems() {
        items.replaceChildren(...COMMON.map((n) => h('option', { value: n })));
        const b = single(); if (!b) return;
        try { const inv = await api('POST', '/api/inventory', { target: { type: 'entity', name: b } }); items.replaceChildren(...[...new Set([...inv.slots.map((s) => s.id.replace(/^minecraft:/, '')), ...COMMON])].map((n) => h('option', { value: n }))); } catch (_) { /* keep the common list */ }
    }

    function posRow(argNames, optional) {
        const xs = Object.fromEntries(argNames.map((n) => [n, h('input', { type: 'number', class: 'num', placeholder: n, 'aria-label': n })]));
        Object.assign(inputs, xs);
        const set = (p) => { if (p) { xs.x.value = Math.floor(p.x); if (xs.y) xs.y.value = Math.floor(p.y); xs.z.value = Math.floor(p.z); } };
        const botPos = () => { const b = single(), bot = b && o.S().bots.find((x) => x.name === b); return bot && bot.pos; };
        const row = h('div', { class: 'row tight' }, argNames.map((n) => xs[n]),
            h('button', { class: 'btn small', type: 'button', title: 'the position of your own player ("I am" at the top)', onclick: act(async () => {
                const p = await OperatorPick.me(), mine = OperatorPick.full(p.dimension), takesDim = spec.args.some((a) => a.name === 'dim');
                if (!takesDim) { const away = o.S().bots.filter((b) => names().includes(b.name) && b.dim && OperatorPick.full(b.dim) !== mine); if (away.length) throw new Error(`${p.name} is in the ${OperatorPick.short(p.dimension)}, but ${away.map((b) => `${b.name} is in the ${OperatorPick.short(b.dim)}`).join(', ')}: these coordinates would be another place there`); }
                else inputs.dim.value = dimShort(p.dimension);
                set(p.pos); return p;
            }, (p) => `position of ${OperatorPick.text(p)}`, () => {}) }, 'my position'),
            h('button', { class: 'btn small', type: 'button', title: 'a tagged block (Tags page): a machine linked to a container is handled through its container', onclick: act(async () => {
                const l = (await api('GET', '/api/sites')).sites; if (!l.length) throw new Error('nothing is tagged yet (Tags page)');
                const pick = await choose('Tagged block', l.map((q) => ({ value: q.name, text: `${q.name}${q.label ? ` (${q.label})` : ''}${q.via ? ` → ${q.via}` : ''}  ${q.x} ${q.y} ${q.z}` })));
                const q = l.find((x) => x.name === pick); if (q) set(q);
            }, null, () => {}) }, 'tagged'),
            h('button', { class: 'btn small', type: 'button', title: 'position of the chosen bot', onclick: () => { const p = botPos(); if (p) set(p); else toast('choose one bot first', true); } }, 'bot'),
            h('button', { class: 'btn small', type: 'button', title: 'click a spot on the map', onclick: async () => { const p = await pickPoint('Pick a position', o.S, o.players); if (!p) return; xs.x.value = p.x; xs.z.value = p.z; if (xs.y) { try { const g = await api('GET', `/api/surface?x=${p.x}&z=${p.z}`); if (g.y !== null) xs.y.value = g.y + 1; } catch (_) { /* y by hand */ } } } }, 'map'));
        return row;
    }

    function buildFields() {
        fields.replaceChildren(); inputs = {}; entityRefresh = null;
        if (!spec) return;
        const args = spec.args, byName = Object.fromEntries(args.map((a) => [a.name, a]));
        const hasXYZ = ['x', 'y', 'z'].every((k) => byName[k]);
        if (hasXYZ) fields.append(field(spec.name === 'teleport' ? 'Coordinates (instead of a player)' : 'Position', posRow(['x', 'y', 'z']), spec.args.some((a) => a.name === 'x' && a.optional) ? 'optional' : 'feet level for y'));
        for (const a of args) {
            if (hasXYZ && ['x', 'y', 'z'].includes(a.name)) continue;
            let el;
            if (a.type === 'dir') el = h('select', { class: 'sel' }, DIRS.map((d) => h('option', { value: d, text: d })));
            else if (a.type === 'dy') el = h('select', { class: 'sel' }, [[0, 'level'], [-1, 'down (stair)'], [1, 'up (stair)']].map(([v, t]) => h('option', { value: v, text: t })));
            else if (a.type === 'dest') el = h('select', { class: 'sel' }, DESTS.map(([v, t]) => h('option', { value: v, text: t })));
            else if (a.type === 'dim') el = h('input', { type: 'text', class: 'wide', list: 'cmd-dims', maxlength: 70, placeholder: 'this dimension (or overworld, nether, end, twilightforest:twilight_forest)', autocomplete: 'off' });
            else if (a.type === 'bool') el = h('input', { type: 'checkbox' });
            else if (a.type === 'count') el = h('input', { type: 'number', class: 'num', min: 1, max: 2304, value: a.optional ? '' : 1, placeholder: a.optional ? 'all' : '1' });
            else if (a.type === 'int') el = h('input', { type: 'number', class: 'num' });
            else if (a.type === 'text') el = h('input', { type: 'text', class: 'wide', maxlength: 100, placeholder: 'text' });
            else if (a.type === 'player') { el = h('select', { class: 'sel' }, [h('option', { value: '', text: spec.name === 'go' || spec.name === 'come' ? '(me)' : a.optional ? '(none)' : '' }), ...(o.players() || []).filter((p) => !p.bot).map((p) => h('option', { value: p.name, text: p.name }))]); }
            else if (a.type === 'entity') {
                el = h('select', { class: 'sel wide' }, h('option', { value: '', text: 'load nearby…' }));
                entityRefresh = act(async () => { const b = single(); if (!b) throw new Error('choose one bot to list what is near it'); const list = await api('GET', `/api/bots/${b}/entities`); el.replaceChildren(h('option', { value: '', text: a.optional ? '(none)' : 'pick one' }), ...list.map((e) => h('option', { value: e.id, text: `#${e.id} ${e.username || e.item || e.type} · ${e.dist} m · ${e.pos.x} ${e.pos.y} ${e.pos.z}` }))); }, null, () => {});
            } else { el = h('input', { type: 'text', class: 'wide', list: items.id, placeholder: a.type === 'item' ? 'oak_planks or create:cogwheel' : 'item (bare name)', autocomplete: 'off' }); }
            inputs[a.name] = el;
            const extra = a.type === 'entity' ? h('button', { class: 'btn small', type: 'button', onclick: entityRefresh }, icon('refresh', 13)) : null;
            fields.append(field(`${a.hint || a.name}${a.optional ? '' : ' *'}`, h('span', { class: 'row tight' }, el, extra)));
        }
        if (spec.name === 'gather') {
            const out = h('div', { class: 'muted small' });
            items.append(...['iron_ore', 'coal_ore', 'copper_ore', 'gold_ore', 'diamond_ore', 'oak_log', 'birch_log', 'spruce_log', 'jungle_log', 'cobblestone', 'sand', 'gravel', 'clay', 'raw_iron', 'raw_copper', 'coal', 'diamond', 'sugar_cane', 'kelp'].map((n) => h('option', { value: n })));
            fields.append(h('div', { class: 'row' }, h('button', { class: 'btn small', type: 'button', title: 'what is around the chosen bot (needs exactly one bot as the target)', onclick: act(async () => {
                const b = single(); if (!b) throw new Error('choose one bot to look around it');
                const r = await api('GET', `/api/bots/${b}/find?target=${encodeURIComponent(inputs.target.value.trim())}&radius=${Number(inputs.radius.value) || 32}`);
                out.textContent = !r.ok ? r.why : `${r.total} found (${r.exposed} reachable, ${r.inReach} within reach of where ${b} stands) · blocks: ${r.blocks.join(', ')}${r.nearest.length ? ' · nearest: ' + r.nearest.slice(0, 4).map((c) => `${c.x} ${c.y} ${c.z} (${c.dist} m)`).join('; ') : ''}`;
            }, null, () => {}) }, icon('target', 13), ' Find around the bot'), out));
        }
        if (spec.oneOf) fields.append(h('p', { class: 'hint', text: `Give exactly one of: ${spec.oneOf.map((g) => g.join(' + ')).join(' or ')}.` }));
        if (spec.allOrNone) fields.append(h('p', { class: 'hint', text: `${spec.allOrNone.join(', ')}: all three or none.` }));
        if (spec.args.some((a) => a.type === 'entity') && single()) entityRefresh();
    }

    function readArgs() {
        const out = {};
        for (const a of spec.args) {
            const el = inputs[a.name]; if (!el) continue;
            let v;
            if (a.type === 'bool') v = el.checked || undefined;
            else { v = el.value; if (v === '' || v === undefined) continue; if (['int', 'count', 'dy', 'entity'].includes(a.type)) v = Number(v); }
            if (v !== undefined) out[a.name] = v;
        }
        return out;
    }

    // The commands sent last and what became of them: one line per bot, followed until each has ended.
    let sent = null;
    function renderSent() {
        if (!sent) return;
        const row = (name, r) => h('div', { class: r.ok ? (r.done ? 'ok-line' : 'muted') : 'err-line', text: `${name}: ${r.text}` });
        for (const [n, before] of sent.open) {
            const b = o.S() && o.S().bots.find((x) => x.name === n), c = b && b.cmd;
            if (!b) { sent.rows.set(n, { done: true, ok: false, text: 'the bot is gone' }); sent.open.delete(n); continue; }
            if (!c || c.id === before) continue;                                   // not in the state yet
            const mine = sent.ids.get(n);
            if (mine !== undefined && mine !== c.id) { sent.rows.set(n, { done: true, ok: false, text: `${sent.command.replace(/_/g, ' ')}: ended, another command followed (see History)` }); sent.open.delete(n); continue; }
            sent.ids.set(n, c.id); const r = commandText(c); sent.rows.set(n, r); if (r.done) sent.open.delete(n);
        }
        result.replaceChildren(...[...sent.rows].map(([n, r]) => row(n, r)), ...sent.notes.map((t) => h('div', { class: 'muted', text: t })));          // notes: what the command replaced
    }
    async function run(command, args) {
        const t = o.targets().find((x) => x.value === targetSel.value) || o.targets()[0];
        if (!t || !t.names.length) throw new Error('no bot to send to: choose one that is online');
        const ids = new Map(((await api('GET', '/api/state')).bots || []).map((b) => [b.name, b.cmd ? b.cmd.id : null]));          // the commands before this one
        let r;
        try { r = await api('POST', '/api/commands', { bots: t.value === 'all' ? 'all' : t.names, command, args }); }
        catch (e) { sent = null; result.replaceChildren(h('div', { class: 'err-line', text: `Not sent: ${e.message}` })); throw e; }
        sent = { command, open: new Map(), ids: new Map(), rows: new Map(), notes: r.notes || [] };
        for (const n of r.started) { if (command !== 'stop') sent.open.set(n, ids.get(n) ?? null); sent.rows.set(n, { ok: true, done: command === 'stop', text: command === 'stop' ? 'stop sent' : `${command.replace(/_/g, ' ')}: started` }); }
        for (const x of r.refused) sent.rows.set(x.name, { ok: false, done: true, text: `not started, ${refusedText(x.why)}` });
        renderSent();
        if (!r.started.length) toast(r.refused[0] ? `${r.refused[0].name}: ${refusedText(r.refused[0].why)}` : 'nothing started', true);
        return r;
    }
    /** `go` (the JS service: `come`) to the person at this page: always with the name, so that the host never has to choose. */
    const toMe = async () => { const p = await OperatorPick.me(); toast(`to ${OperatorPick.text(p)}`); return run((CATALOG || []).some((c) => c.name === 'go') ? 'go' : 'come', { player: p.name }); };
    const send = act(async () => {
        if (!spec) throw new Error('pick a command');
        const args = readArgs();
        return (spec.name === 'go' || spec.name === 'come') && !Object.keys(args).length ? toMe() : run(spec.name, args);
    });
    const comeToMe = act(toMe);

    function syncTargets(keep = true) {
        const prev = targetSel.value, opts = o.targets();
        targetSel.replaceChildren(...opts.map((t) => h('option', { value: t.value, text: t.label })));
        if (keep && opts.some((t) => t.value === prev)) targetSel.value = prev;
    }
    function setCommand(name) { spec = (CATALOG || []).find((c) => c.name === name) || null; cmdSel.value = name; doc.textContent = spec ? spec.doc : ''; if (o.keep && spec) Keep.set(`${o.keep}.command`, name); buildFields(); }

    const root = h('div', { class: 'cmdpanel' },
        h('div', { class: 'row' }, o.fixed ? null : field('Send to', targetSel), field('Command', cmdSel),
            h('span', { class: 'row tight cmd-quick' }, h('button', { class: 'btn', type: 'button', title: 'cancel what the bots are doing', onclick: () => { setCommand('stop'); send(); } }, 'Stop'), h('button', { class: 'btn', type: 'button', title: 'walk to your own player, "I am" at the top (from any distance; through a tagged gate into another dimension)', onclick: comeToMe }, 'Come to me'))),
        doc, fields, items, dims,
        h('div', { class: 'row' }, h('button', { class: 'btn primary', type: 'button', onclick: send }, icon('play', 13), ' Send'), h('span', { class: 'muted small', text: 'Bots working on a job refuse commands: pause the job or take them off it.' })), result);
    targetSel.addEventListener('change', () => { if (o.keep) Keep.set(`${o.keep}.target`, targetSel.value); refreshItems(); if (spec && spec.args.some((a) => a.type === 'entity') && single()) entityRefresh && entityRefresh(); });
    cmdSel.addEventListener('change', () => setCommand(cmdSel.value));

    loadCatalog().then((c) => {
        const groups = [...new Set(c.map((x) => x.group))];
        cmdSel.replaceChildren(...groups.map((g) => h('optgroup', { label: g }, c.filter((x) => x.group === g).map((x) => h('option', { value: x.name, text: x.label || x.name.replace(/_/g, ' ') })))));
        syncTargets(false);
        const kt = o.keep && Keep.get(`${o.keep}.target`), kc = o.keep && Keep.get(`${o.keep}.command`);          // the target and the command chosen last time
        if (kt && [...targetSel.options].some((x) => x.value === kt)) targetSel.value = kt;
        setCommand(kc && c.some((x) => x.name === kc) ? kc : c.some((x) => x.name === 'move_to') ? 'move_to' : 'go'); refreshItems();
    }).catch((e) => toast(e.message, true));
    return { el: root, syncTargets, setCommand, refreshItems, update: renderSent };
}
