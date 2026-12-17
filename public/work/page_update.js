'use strict';
// The Update page (docs/implemented/OPS-GATE-DEPLOY-v1.md section 6): which version each world and the console run, what waits and why, and two buttons that need nobody else: have the waiting changes checked
// now, install the newest checked version now. The data is the hub's /api/update: one summary the host writes, plus the request that still lies there for the host.
// updateView() turns an answer into what is shown (no DOM: tests/test_work_update_pure.js); updatePage() draws it with textContent only (commit titles are foreign text).
const UPD_NAMES = { creative: 'Creative', survival: 'Survival', hub: 'Console (this page)', all: 'Everything' };
const updName = (s) => UPD_NAMES[s] || String(s || '');
const updTime = (s) => { const d = new Date(s * 1000), z = (n) => String(n).padStart(2, '0'); return `${z(d.getHours())}:${z(d.getMinutes())}`; };
const updDur = (s) => (!(s >= 0) ? '' : s < 90 ? `${Math.round(s)} s` : `${Math.round(s / 60)} min`);
const updCount = (n) => `${n} change${n === 1 ? '' : 's'}`;
const UPD_RESULT = { ok: ['done', 'ok'], rollback: ['failed, went back to the version before', 'error'], 'smoke-failed': ['not installed: the smoke test failed', 'error'], 'release-failed': ['failed: could not be built', 'error'],
    busy: ['not done', 'warn'], already: ['already running', 'warn'], refused: ['refused', 'error'], nothing: ['nothing to do', 'muted'], failed: ['failed', 'error'] };
const updResult = (r) => UPD_RESULT[r] || [String(r), 'warn'];

/** What the page shows for an answer `d` of /api/update ({now, page, enabled, summary, request}); down: the console did not answer just now. Every button is {label, on, why}: why is never empty when it is off. */
function updateView(d, { down = false } = {}) {
    const s = d && d.summary, now = d ? d.now : 0, req = s && s.request, pend = d && d.request, dep = s && s.deploy;
    const hubMoves = !!s && ((dep && dep.service === 'hub') || (req && req.state === 'running' && req.kind === 'update' && ['hub', 'all'].includes(req.service)));
    // ---- the line above everything: what is happening with a request
    let line = null;
    const what = (r) => (r.kind === 'check' ? 'Check' : `Update of ${updName(r.service)}`);
    if (down) line = hubMoves ? { text: 'The console is restarting; this page goes on by itself.', kind: 'warn', busy: true } : { text: 'The console does not answer; trying again.', kind: 'error', busy: true };
    else if (pend && now - pend.at > 60) line = { text: `${what(pend)}: no answer from the host. The request was not picked up in 60 s (is aip-update.path running there?). It expires 10 minutes after it was sent.`, kind: 'error' };
    else if (pend) line = { text: `${what(pend)}: sent, waiting for the host.`, kind: 'warn', busy: true };
    else if (req && req.state === 'running') line = { text: `${what(req)}: running since ${updTime(req.picked)}${dep ? `, now: ${updName(dep.service)}, ${dep.step}` : ''}.`, kind: 'warn', busy: true };
    else if (dep) line = { text: `The automatic update is running since ${updTime(dep.started)}: ${updName(dep.service)}, ${dep.step}.`, kind: 'warn', busy: true };
    else if (req) { const [t, k] = updResult(req.result); line = { text: `${what(req)}, ${updTime(req.ended || req.picked)}: ${t}${req.why ? `. ${req.why}` : ''}`, kind: k }; }
    if (s && s.refused && !pend && !down && (!req || s.refused.at > (req.ended || req.picked)) && now - s.refused.at < 600) line = { text: `The host refused a request (${s.refused.kind}): ${s.refused.why}.`, kind: 'error' };
    // ---- why no button works at all
    let off = null;
    if (!d || down) off = 'the console does not answer';
    else if (!d.enabled) off = 'updates from this page are not set up on the host';
    else if (!s) off = 'the host has not reported yet';
    else if (pend) off = `one request at a time: ${what(pend)} is waiting for the host`;
    else if (req && req.state === 'running') off = `one request at a time: ${what(req)} is running`;
    const btn = (label, why) => ({ label, on: !why, why: why || '' });
    const view = { line, stale: s && now - s.at > 900 ? `The host last reported at ${updTime(s.at)}: what is shown may be old.` : '', services: [], next: null, waiting: null, all: null, check: null, updates: [], busy: !!(line && line.busy) };
    if (!s) { view.check = btn('Check now', off); view.all = btn('Update everything now', off); return view; }
    // ---- the next version
    const t = s.target, smoke = t && t.smoke;
    let noTarget = null;
    if (!t) noTarget = 'no checked version is known yet';
    else if (!t.gated) noTarget = 'there is no newer checked version';
    else if (smoke && smoke.result === 'failed') noTarget = `version ${t.sha} is not installed: the smoke test failed at ${smoke.step}`;
    const moving = dep ? `an update is running: ${updName(dep.service)}, ${dep.step}` : null;
    for (const x of s.services || []) {
        const upToDate = x.behind === 0;
        const status = !x.running ? ['not running', 'muted'] : upToDate ? ['up to date', 'ok'] : x.behind > 0 ? [`${updCount(x.behind)} behind`, 'warn'] : ['cannot compare with the checked version', 'warn'];
        const why = off || moving || (!x.running ? 'it is not running (stopped by hand): it is left alone' : upToDate ? 'up to date' : noTarget);
        const notes = [];
        if (x.failed) notes.push(`Version ${t ? t.sha : ''} was tried and went back: ${x.failed}. It is not tried again by itself.`);
        if (x.hold && x.behind > 0) notes.push(`Waiting for a working job (${x.hold}); moved at the latest 1 h after it fell behind${x.pending_since ? ` (${updTime(x.pending_since)})` : ''}.`);
        view.services.push({ id: x.id, name: updName(x.id), version: x.commit, status: status[0], kind: status[1], notes, changes: x.changes || [], behind: x.behind, button: btn(x.failed ? 'Try again' : 'Update now', why) });
    }
    const can = view.services.filter((x) => x.button.on);
    view.all = btn('Update everything now', off || moving || (can.length ? null : (s.services || []).some((x) => x.running && x.behind !== 0) ? noTarget || 'nothing can be updated' : 'everything is up to date'));
    if (t) {
        const longest = [...view.services].sort((a, b) => b.changes.length - a.changes.length)[0];
        view.next = { version: t, changes: longest ? longest.changes : [], more: longest && longest.behind > longest.changes.length ? longest.behind - longest.changes.length : 0,
            smoke: !smoke ? 'smoke test: not run yet (it runs before the first world moves)' : smoke.result === 'ok' ? 'smoke test passed' : smoke.result === 'failed' ? `smoke test failed at ${smoke.step}: ${smoke.why}` : `not tested: ${smoke.why || 'the smoke test could not run'}`,
            smokeKind: !smoke ? 'muted' : smoke.result === 'ok' ? 'ok' : smoke.result === 'failed' ? 'error' : 'warn',
            note: !t.gated ? 'This version was installed before the rule "checked versions only"; nothing newer has passed the checks.' : s.main_unchecked ? 'main has newer commits that did not pass the checks: they are not offered.' : '' };
    }
    // ---- the waiting changes
    const w = s.waiting || { state: 'none', count: 0, changes: [] };
    const W = { none: ['No change is waiting.', 'ok'], waiting: [`${updCount(w.count)} waiting for the check${w.why ? ` (${w.why})` : ''}. The host looks every 5 minutes.`, 'warn'],
        checking: [`Being checked: step ${w.step} of ${w.of} (${w.name}), since ${updTime(w.started || 0)}.`, 'warn'], refused: [`Refused: ${w.why}`, 'error'], cannot: [`The check cannot run: ${w.why}`, 'error'] }[w.state] || [String(w.state), 'warn'];
    view.waiting = { state: w.state, text: W[0], kind: W[1], sha: w.sha, changes: w.changes || [], more: Math.max(0, (w.count || 0) - (w.changes || []).length), checks: w.checks || [],
        hint: w.state === 'refused' ? 'The same commit is not checked again: push a corrected one to main-stage.' : '' };
    view.check = btn('Check now', off || (w.state === 'checking' ? `already being checked since ${updTime(w.started || 0)}: step ${w.step} of ${w.of} (${w.name})` : null));
    view.updates = (s.updates || []).slice(0, 5).map((u) => { const [r, k] = updResult(u.result); return { when: u.at, service: updName(u.service), from: u.from, to: u.to, result: r, kind: k, took: updDur(u.sec), why: u.why || '', by: u.by === 'request' ? 'this page' : 'automatic' }; });
    return view;
}
/** Reload when the console serves other page files than this page came with, once nothing is running any more. */
const updateReload = (first, d, v) => !!first && !!d && d.page !== first && !v.busy;

function updatePage() {
    const line = h('div', {}), worlds = h('div', {}), next = h('div', {}), waiting = h('div', {}), history = h('div', {});
    const el = h('div', {}, line, worlds, next, waiting, history);
    let data = null, first = null, down = false, flying = false, drawn = '';
    const open = new Set();                                            // change lists the viewer opened: a redraw keeps them
    const commit = (c) => (c ? h('span', {}, h('span', { class: 'mono', text: c.sha }), h('span', { class: 'muted', text: c.date ? ` ${c.date} ` : ' ' }), h('span', { text: c.title || '(title not known here)' })) : h('span', { class: 'muted', text: 'unknown' }));
    const button = (b, primary, onclick) => h('div', { class: 'upd-button' }, h('button', { class: `btn${primary ? ' primary' : ''}`, disabled: !b.on, title: b.why, onclick }, b.label), b.on ? null : h('span', { class: 'hint', text: b.why }));
    const changes = (key, list, more) => (list.length ? h('details', { open: open.has(key), ontoggle: (e) => { if (e.target.open) open.add(key); else open.delete(key); } }, h('summary', { text: updCount(list.length + more) }),
        h('ul', { class: 'upd-changes' }, list.map((c) => h('li', {}, commit(c))), more ? h('li', { class: 'muted', text: `and ${more} more` }) : null)) : null);

    async function send(url, body) {
        try { await api('POST', url, body); } catch (e) { toast(e.message, true); }
        await load();
    }
    /** What an update interrupts: the bots online and the jobs running in each world it restarts. */
    async function confirmUpdate(service, name) {
        const ids = (service === 'all' ? updateView(data).services.filter((x) => x.button.on).map((x) => x.id) : [service]), body = h('div', { class: 'stack' });
        for (const id of ids) {
            if (id === 'hub') { body.append(h('p', { text: 'The console restarts: this page is away for about a minute and comes back by itself. Bots and jobs are not touched.' })); continue; }
            let st = null; try { st = await api('GET', `/w/${id}/api/state`); } catch (_) { /* said below */ }
            const bots = st ? st.bots.filter((b) => b.state === 'online').map((b) => b.name) : [], jobs = st ? st.jobs.filter((j) => j.state === 'running').map((j) => j.name || j.id) : [];
            body.append(h('p', { text: `${updName(id)} restarts.` }), st ? h('ul', {}, h('li', { text: bots.length ? `Bots online (${bots.length}): ${bots.join(', ')}` : 'No bot is online.' }), h('li', { text: jobs.length ? `Jobs running (${jobs.length}): ${jobs.join(', ')}` : 'No job is running.' }))
                : h('p', { class: 'warn', text: 'Its bots and jobs could not be read.' }), bots.length || jobs.length || !st ? h('p', { text: 'The bots log in again and the jobs go on after the restart.' }) : null);
        }
        body.append(h('p', { class: 'muted', text: 'When a check fails after the restart, the version before comes back by itself.' }));
        return new Promise((resolve) => {
            let done = false; const finish = (v) => { if (done) return; done = true; m.close(); resolve(v); };
            body.append(h('div', { class: 'row' }, h('button', { class: 'btn primary', onclick: () => finish(true) }, 'Update now'), h('button', { class: 'btn', onclick: () => finish(false) }, 'Cancel')));
            const m = modal(`Update: ${name}`, body, { onClose: () => finish(false) });
        });
    }
    const update = async (service) => { if (await confirmUpdate(service, updName(service))) await send('/api/update/run', { service }); };

    function render() {
        const v = updateView(data, { down }), key = JSON.stringify(v); if (key === drawn) return; drawn = key;       // (redrawn only on a change: a click is never lost to the polling)
        line.replaceChildren(v.line ? h('p', { class: `upd-line ${v.line.kind}`, role: 'status', text: v.line.text }) : null, v.stale ? h('p', { class: 'upd-line warn', text: v.stale }) : null);
        worlds.replaceChildren(panel('What runs', h('div', { class: 'stack' }, v.services.length ? h('div', { class: 'scroll-x' }, h('table', { class: 'tbl' }, h('thead', {}, h('tr', {}, ['', 'running version', 'state', ''].map((x) => h('th', { text: x })))),
            h('tbody', {}, v.services.map((x) => h('tr', {}, h('td', {}, h('strong', { text: x.name })), h('td', {}, commit(x.version), x.notes.map((n) => h('div', { class: 'small warn', text: n }))), h('td', { class: 'upd-state' }, pill(x.status, x.kind)),
                h('td', {}, button(x.button, false, () => update(x.id)))))))) : h('p', { class: 'muted', text: 'Nothing reported by the host yet.' }), button(v.all, true, () => update('all')))));
        next.replaceChildren(v.next ? panel('Next version', h('div', { class: 'stack' }, h('div', {}, commit(v.next.version)), v.next.note ? h('div', { class: 'small warn', text: v.next.note }) : null, h('div', { class: `small ${v.next.smokeKind}`, text: v.next.smoke }),
            changes('next', v.next.changes, v.next.more) || h('div', { class: 'small muted', text: 'Nothing new in it for any service.' }))) : null);
        const w = v.waiting;
        waiting.replaceChildren(panel('Waiting changes', h('div', { class: 'stack' }, w ? [h('div', { class: w.kind, text: w.text }), w.hint ? h('div', { class: 'small muted', text: w.hint }) : null,
            w.checks.length ? h('div', { class: 'row tight' }, w.checks.map((c) => pill(`${c.name}: ${c.result}`, c.result === 'ok' ? 'ok' : 'error'))) : null, changes('waiting', w.changes, w.more)] : null, button(v.check, false, () => send('/api/update/check')))));
        history.replaceChildren(panel('Last updates', v.updates.length ? h('div', { class: 'scroll-x' }, h('table', { class: 'tbl' }, h('thead', {}, h('tr', {}, ['when', 'what', 'to', 'result', 'took', 'started by'].map((x) => h('th', { text: x })))),
            h('tbody', {}, v.updates.map((u) => h('tr', {}, h('td', { class: 'small', text: new Date(u.when * 1000).toLocaleString() }), h('td', { text: u.service }), h('td', {}, commit(u.to)), h('td', {}, pill(u.result, u.kind), u.why ? h('div', { class: 'small', text: u.why }) : null), h('td', { text: u.took }), h('td', { class: 'small', text: u.by })))))) : h('p', { class: 'muted', text: 'None recorded yet.' })));
    }
    async function load() {
        if (flying) return; flying = true;
        try { data = await Promise.race([api('GET', '/api/update'), new Promise((_, no) => setTimeout(() => no(new Error('timeout')), 8000))]); down = false; first = first || data.page; } catch (_) { down = true; }
        flying = false; render();
        if (!down && updateReload(first, data, updateView(data))) location.reload();
    }
    setInterval(() => { if (session.ready && currentPage === 'update') load(); }, 2000);
    return { el, onShow: load };
}
if (typeof module !== 'undefined') module.exports = { updateView, updateReload };
