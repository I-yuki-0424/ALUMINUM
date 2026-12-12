'use strict';
// Helper page (owner 2026-12-12): chests for capturing build and mining footage. Needs this world's "Debug cheats" box AND the helper switch (both off by default); then three actions place
// a tagged, labelled chest: a blueprint's materials (shulker boxes, one item kind per box), a mining kit, a travel kit. The server validates and refuses while either box is off.
// Everything is built with the DOM helpers of ui.js (textContent only).
function helperPage() {
    let st = { cheats: false, enabled: false, active: false, busy: false, last: null }, plc = [], wasBusy = false;
    const cheats = h('input', { type: 'checkbox', 'aria-label': 'debug cheats' }), enabled = h('input', { type: 'checkbox', 'aria-label': 'helper chests' });
    const bot = h('select', { class: 'sel', 'aria-label': 'bot' }), xyz = ['x', 'y', 'z'].map((k) => h('input', { type: 'number', class: 'num', placeholder: k === 'y' ? 'y (optional)' : k, 'aria-label': k }));
    const crew = h('input', { type: 'number', class: 'num', min: 1, max: 64, placeholder: 'bots', 'aria-label': 'crew size' });
    const bp = h('select', { class: 'sel', 'aria-label': 'blueprint' }), state = h('div'), last = h('div'), btn = {};
    Keep.fields('helper', { x: xyz[0], y: xyz[1], z: xyz[2], crew });

    cheats.onchange = async () => { await act(() => api('POST', '/api/helper/config', { cheats: cheats.checked }), () => `debug cheats: ${cheats.checked ? 'on' : 'off'}`, load)(); };
    enabled.onchange = async () => { await act(() => api('POST', '/api/helper/config', { enabled: enabled.checked }), () => `helper chests: ${enabled.checked ? 'on' : 'off'}`, load)(); };

    function position() {
        const v = xyz.map((i) => num(i.value)), body = {};
        if (bot.value) body.bot = bot.value;
        if (!Number.isNaN(v[0]) || !Number.isNaN(v[2])) { if (Number.isNaN(v[0]) || Number.isNaN(v[2])) throw new Error('give x and z (y is optional), or leave all three empty'); body.x = v[0]; body.z = v[2]; if (!Number.isNaN(v[1])) body.y = v[1]; }
        return body;
    }
    const place = (kind) => act(async () => {
        const body = { kind, ...position() };
        if (kind === 'materials' || kind === 'clear') { if (!bp.value) throw new Error('choose a blueprint (the shared placements of the Litematica page)'); body.placement = bp.value; if (!Number.isNaN(num(crew.value))) body.bots = num(crew.value); }
        return api('POST', '/api/helper/place', body);
    }, (r) => (r.kind === 'clear' ? 'clearing the blueprint\'s box: progress below and in the Log' : `placing ${r.chests} chest${r.chests > 1 ? 's' : ''} (${r.stacks} stacks): progress below and in the Log`), load);

    async function loadPlacements() {
        try { plc = await api('GET', '/api/litematic/placements'); } catch (_) { plc = []; }
        const keep = bp.value || Keep.get('helper.placement');
        bp.replaceChildren(h('option', { value: '', text: plc.length ? 'choose a blueprint …' : 'no shared placement (Litematica page)' }), ...plc.map((p) => h('option', { value: p.id, text: p.name || p.fileName })));
        if (plc.some((p) => p.id === keep)) bp.value = keep;
    }
    bp.onchange = () => Keep.set('helper.placement', bp.value);
    function render() {
        cheats.checked = st.cheats; enabled.checked = st.enabled; enabled.disabled = !st.cheats;
        const on = st.active && !st.busy;
        for (const k of Object.keys(btn)) btn[k].disabled = !on;
        state.replaceChildren(h('span', { class: `pill ${st.active ? 'ok' : 'warn'}`, text: st.active ? 'helper on' : st.cheats ? 'helper switched off' : 'debug cheats off' }),
            h('span', { class: 'muted small', text: st.active ? (st.busy ? ' placing …' : ' ready') : ' the buttons need both boxes ticked' }));
        const l = st.last;
        last.replaceChildren(l ? h('div', { class: 'stack' }, h('div', { class: 'row' }, h('span', { class: `pill ${l.state === 'done' ? 'ok' : l.state === 'failed' ? 'error' : 'warn'}`, text: l.state }),
            h('strong', { text: l.label || l.kind }), h('span', { class: 'muted small', text: new Date(l.at).toLocaleTimeString() })),
            l.state === 'done' ? h('div', { class: 'small', text: `${l.chests} chest${l.chests > 1 ? 's' : ''} at ${l.pos.x} ${l.pos.y} ${l.pos.z}, tagged ${l.sites.join(', ')}${l.untagged ? ` (${l.untagged} not tagged: ${l.why || 'see the Tags page'})` : ''}${l.skipped && l.skipped.length ? `; left out (not in the item registry): ${l.skipped.join(', ')}` : ''}` }) : null,
            l.state === 'failed' ? h('div', { class: 'warn small', text: l.error }) : null) : h('span', { class: 'muted small', text: 'nothing placed yet' }));
    }
    async function load() {
        try { st = await api('GET', '/api/helper'); } catch (e) { state.replaceChildren(h('span', { class: 'warn', text: e.message })); return; }
        render();
    }
    const el = h('div', { class: 'grid-12' },
        h('div', { class: 'span-12' }, panel('Helper chests', h('div', { class: 'stack' },
            h('div', { class: 'row' }, h('label', { class: 'row tight' }, cheats, h('span', { text: ' Debug cheats (this world)' })), h('label', { class: 'row tight' }, enabled, h('span', { text: ' Helper chests' })), state),
            h('p', { class: 'muted small', text: 'For capturing build and mining footage. Both boxes are off for every world until you tick them (a survival world stays a survival world unless you decide otherwise); the server refuses every action below while either is off, and each one is written to the Log.' })))),
        h('div', { class: 'span-12' }, panel('Where', h('div', { class: 'stack' },
            h('div', { class: 'row' }, field('Next to bot', bot), field('or x  y  z (Overworld)', h('span', { class: 'row tight' }, xyz))),
            h('p', { class: 'muted small', text: 'Empty = next to the first bot that is online (a blueprint: beside the placement). The chests go on free, flat ground within 32 blocks, never inside the blueprint\'s box and never over an existing structure; the chunks are loaded for the time of the work.' })))),
        h('div', { class: 'span-12' }, panel('Blueprint materials', h('div', { class: 'stack' },
            h('div', { class: 'row' }, field('Blueprint', bp), field('Crew size (tools)', crew), h('button', { class: 'btn small', onclick: act(loadPlacements, null, () => {}) }, 'Refresh list'), (btn.materials = h('button', { class: 'btn primary', onclick: place('materials') }, 'Place materials chests')), (btn.clear = h('button', { class: 'btn small', title: 'every block inside the blueprint\'s box becomes air (terrain, trees, water): cannot be undone', onclick: place('clear') }, 'Clear the blueprint\'s site'))),
            h('p', { class: 'muted small', text: 'Double chests holding every material of the blueprint (+5 %) in shulker boxes, one item kind per box, plus the temporary block, tools and beds the builder takes. Tagged materials, labelled "Materials: <name> (1/3)".' })))),
        h('div', { class: 'span-6' }, panel('Mining kit', h('div', { class: 'stack' }, h('div', { class: 'row' }, (btn.mining = h('button', { class: 'btn primary', onclick: place('mining') }, 'Place mining kit'))),
            h('p', { class: 'muted small', text: 'One chest: the mine tests\' tools, temporary blocks and food, plus torches, a water bucket and a bed. Tagged free, labelled "Mining kit".' })))),
        h('div', { class: 'span-6' }, panel('Travel kit', h('div', { class: 'stack' }, h('div', { class: 'row' }, (btn.travel = h('button', { class: 'btn primary', onclick: place('travel') }, 'Place travel kit'))),
            h('p', { class: 'muted small', text: 'One chest: what the move tests give a bot (tools, temporary blocks, cooked beef; no boat). Tagged free, labelled "Travel kit".' })))),
        h('div', { class: 'span-12' }, panel('Last action', last)));
    return {
        el,
        async onShow() { await Promise.all([load(), loadPlacements()]); },
        update(S) {                                                                                 // every 2 s while the page is shown: the bots for the pulldown, the progress of a running action
            const names = (S.bots || []).filter((b) => b.state === 'online').map((b) => b.name), keep = bot.value;
            if (names.join() !== [...bot.options].slice(1).map((o) => o.value).join()) { bot.replaceChildren(h('option', { value: '', text: 'first bot online' }), ...names.map((n) => h('option', { value: n, text: n }))); bot.value = names.includes(keep) ? keep : ''; }
            if (st.busy || wasBusy) { wasBusy = st.busy; load(); }
        },
    };
}
