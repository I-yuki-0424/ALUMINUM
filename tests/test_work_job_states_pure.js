// The job state `incomplete` (TASK-20261216-101): a build that ended by itself with cells or containers wrong. Whoever waits for a job treats it as ended (common.js isTerminal), no test takes it
// for a pass, a restart of the JS service keeps it, the console says what is wrong, as text.
const assert = require('assert');
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const { isTerminal, ACTIVE } = require('../src/work/service/common');
const ROOT = path.join(__dirname, '..'), read = (f) => fs.readFileSync(path.join(ROOT, f), 'utf8');

function test(name, fn) { fn(); console.log(`  ok ${name}`); }

test('isTerminal: the three ended states, none of the active ones', () => {
    for (const s of ['finished', 'incomplete', 'cancelled']) assert.ok(isTerminal(s) && !ACTIVE.has(s), s);
    for (const s of [...ACTIVE, undefined, null, '', 'gone', 'timeout']) assert.strictEqual(isTerminal(s), false, String(s));
    assert.strictEqual(require('../scripts/t26/lib').isTerminal, isTerminal, 'the harness has the same one');
});

test('no harness or service file lists the ended states itself; every build test passes on `finished` only', () => {
    const files = ['scripts/t26', 'scripts/accept', 'src/work/service', 'src/work/hub'].flatMap((d) => fs.readdirSync(path.join(ROOT, d)).filter((f) => f.endsWith('.js')).map((f) => `${d}/${f}`));
    for (const f of files) if (f !== 'src/work/service/common.js') assert.ok(!/'finished'\s*(\|\||&&|,)[^;\n]{0,40}'cancelled'/.test(read(f)), `${f}: use isTerminal`);
    for (const f of ['place_b', 'place_c']) { const s = read(`scripts/t26/${f}.js`); assert.ok(/isTerminal\(/.test(s) && /&& state === 'finished' &&/.test(s), f); }
    // build_t passes on validity.js result's exit code 0, which only a `finished` build has
    const b = read('scripts/t26/build_t.js'), { result, PROGRESS } = require('../scripts/t26/validity'); assert.ok(/isTerminal\(/.test(b) && /const pass = FINAL\.code === 0;/.test(b), 'build_t');
    for (const state of Object.keys(PROGRESS)) assert.strictEqual(result({ valid: true, state, cells: { wrong: 0, unbuilt: 0, misplaced: 0, extra: 0, unread: 0 } }).code === 0, state === 'finished', state);
});

test('JS service: an incomplete job is started again by Retry and by Start', () => {
    const { JobsPart } = require('../src/work/service/jobs');
    for (const how of ['repairJob', 'startJob']) {
        const job = { id: 'j1', state: 'incomplete', result: { wrong: 2 }, bots: new Set(['Work1']), impl: { ledger: { requeueStuck: () => 0 } } }, began = [];
        const svc = Object.assign(Object.create(JobsPart.prototype), { _job: () => job, bots: new Map([['Work1', {}]]), _startWorker: (j) => began.push(j.id), note() {}, _dirty() {}, _jobView: (j) => j });
        svc[how]('j1');
        assert.deepStrictEqual([job.state, job.result, began.length], ['running', null, 1], how);
    }
});

test('Jobs page: an incomplete construct job shows its counts and reasons as text, in the warning colour, with Start again', () => {
    class Element {
        constructor(tag) { this.tag = tag; this.kids = []; this.attrs = {}; this.className = ''; this.nodeType = 1; this.style = {}; }
        get firstChild() { return this.kids[0]; }
        append(...k) { this.kids.push(...k); } prepend(...k) { this.kids.unshift(...k); } replaceChildren(...k) { this.kids = k; }
        setAttribute(k, v) { this.attrs[k] = v; } addEventListener() {} contains() { return false; }
        set textContent(v) { this.kids = [{ nodeType: 3, data: String(v) }]; }
        set innerHTML(v) { throw new Error(`innerHTML: ${v}`); }
        get text() { return this.kids.map((k) => (k.nodeType === 3 ? k.data : k.text)).join(' '); }
        all() { return [this, ...this.kids.filter((k) => k.all).flatMap((k) => k.all())]; }
    }
    const make = (t) => new Element(t);
    const ctx = { Element, console, setTimeout, clearTimeout, setInterval: () => 0, URL, window: {}, location: { hash: '' }, localStorage: { getItem: () => null, setItem() {} }, document: { querySelector: () => null, querySelectorAll: () => [], createElement: make, createElementNS: (_, t) => make(t), createTextNode: (d) => ({ nodeType: 3, data: d }), addEventListener() {}, activeElement: null, body: make('body') } };
    vm.createContext(ctx);
    for (const f of ['ui.js', 'widgets.js', 'chests.js', 'page_jobs.js']) vm.runInContext(read(`public/work/${f}`), ctx, { filename: f });
    const job = { id: 'j2', kind: 'construct', name: 'farm', state: 'incomplete', bots: ['Work1'], progress: { total: 10, done: 7, stuck: 1 }, result: { right: 7, wrong: 3, parked: 1, contents_wrong: 1, reasons: [['missing_item <img src=x onerror=alert(1)>', 2]] } };
    const draw = (j) => { ctx.__jobs = [j]; return vm.runInContext("var ACTIVE = ['running', 'paused', 'ready']; var currentPage = 'jobs'; var S = { jobs: __jobs, bots: [] }; (() => { const p = jobsPage(); p.update(); return p.el; })()", ctx); };
    const el = draw(job);
    assert.match(el.text, /3 cells wrong, 1 container wrong, 1 parked/); assert.match(el.text, /why: missing_item <img src=x onerror=alert\(1\)> \(2\)/); assert.match(el.text, /Start again/);
    assert.ok(!el.all().some((e) => e.tag === 'img'), 'the reason is text');
    assert.ok(el.all().some((e) => e.className === 'pill incomplete'));
    const bad = { at: { x: 1, y: 2, z: 3 }, state: 'unreachable', why: '<img src=x>', nearest: { x: 4, y: 2, z: 3 }, tries: 1, by: 'Work1' }, shown = draw({ ...job, state: 'running', chests_out: [bad] });
    assert.match(shown.text, /chest 1,2,3 unreachable: <img src=x>; nearest cell 4,2,3/); assert.ok(!shown.all().some((e) => e.tag === 'img'), 'a chest is text');
    const css = read('public/work/work.css'); assert.match(css, /\.pill\.incomplete[^{}]*\{ background:var\(--warn\)/); assert.match(css, /\.dot\.incomplete[^{}]*\{ background:var\(--warn\)/);
    assert.ok(!/Start again|cells wrong/.test(draw({ ...job, state: 'finished', result: { right: 10, wrong: 0, parked: 0, contents_wrong: 0, reasons: [] } }).text));
});
console.log('test_work_job_states_pure: ok');
