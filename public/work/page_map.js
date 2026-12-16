'use strict';
// Map page.
function mapPage() {
    const host = h('div', { class: 'map-host tall-map' }), side = h('div', { class: 'maplist' }), cursor = h('span', { class: 'mono muted', text: 'x, z' });
    const slice = sliceControl(() => mv);
    const dimSel = dimPicker((d) => { if (mv) { mv.setDim(d); Tiles.loadIndex(d).then(() => mv.fit()); } });
    const layers = { jobs: true, bots: true, players: true };
    const chk = (k, label) => { const c = h('input', { type: 'checkbox', checked: true, onchange: (e) => { layers[k] = e.target.checked; if (mv) mv.redraw(); } }); Keep.fields('map', { [k]: c }); layers[k] = c.checked; return h('label', { class: 'check' }, c, label); };
    let mv = null;
    // The map shows what the server has saved to disk; the save cadence and Refresh are the same tools as on every other map (widgets.js mapTools).
    const el = h('div', { class: 'grid-12' }, h('div', { class: 'span-12' }, h('div', { class: 'toolbar' }, h('span', { class: 'field-label', text: 'Dimension' }), dimSel.el, slice.el, h('button', { class: 'btn', onclick: () => mv.home() }, 'Fit'), h('button', { class: 'btn', title: 'your own player ("I am" at the top)', onclick: act(() => showMe(mv), null, () => {}) }, 'Show me'), ...mapTools(() => mv), chk('jobs', 'jobs'), chk('bots', 'bots'), chk('players', 'players'), h('span', { class: 'grow' }), cursor)),
        h('div', { class: 'span-9' }, panel('World', host)), h('div', { class: 'span-3' }, panel('Objects', side)));
    return {
        el,
        onShow() { if (!mv) { mv = makeMap(host, { keep: 'map', layers, onSlice: (y) => slice.set(y), onHover: (w) => { cursor.textContent = `x ${w[0]}  z ${w[1]}  · chunk ${Math.floor(w[0] / 16)}, ${Math.floor(w[1] / 16)}`; } }); showMap(mv, dimSel, slice); } else mv.fitSize(); },
        update(s) {
            const item = (label, p, kind, dim) => h('div', { class: 'maprow', onclick: () => p && mv && goTo(mv, p, dim || 'overworld') }, h('span', { class: `dot ${kind}` }), h('span', { text: label }), h('span', { class: 'mono muted small', text: p ? `${Math.round(p.x)}, ${Math.round(p.z)}${dim && dimShort(dim) !== 'overworld' ? ` ${dimShort(dim)}` : ''}` : 'place not known' }));
            side.replaceChildren(h('div', { class: 'inv-section', text: 'Players' }), ...players.filter((p) => !p.bot).map((p) => item(p.name, p.pos, 'online', p.dimension)), ...(players.length ? [] : [h('div', { class: 'muted small', text: s.rcon ? 'nobody online' : 'RCON off' })]),
                h('div', { class: 'inv-section', text: 'Bots' }), ...s.bots.map((b) => item(b.name, b.pos, b.state, b.dim)),
                h('div', { class: 'inv-section', text: 'Jobs' }), ...s.jobs.filter((j) => ACTIVE.includes(j.state)).map((j) => { const b = jobBox(j); return item(`${j.id} ${j.name}`, b && { x: (b.x0 + b.x1) / 2, z: (b.z0 + b.z1) / 2 }, j.kind === 'pit' ? 'paused' : 'ready', jobDim(j)); }));
        },
        players() { this.update(S); },
    };
}
