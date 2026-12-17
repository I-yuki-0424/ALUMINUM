'use strict';
// The flow diagrams (docs/flows/README.md): scripts/flows/check.py passes (every item of the inventory has a row, every diagram names real files and functions), no row is
// pending, and the check does fail on what it is there for: a row taken out, a row without an item, a function that is gone, a missing diagram, an exclusion without a reason.
// Every .svg carries the hash of its source (scripts/flows/render.sh --check). No network, no docker. check.py is Python: without python3 (node:20-slim) its cases are SKIPPED, and the last line says so.
const assert = require('assert'), fs = require('fs'), os = require('os'), path = require('path'), { spawnSync } = require('child_process');
const ROOT = path.join(__dirname, '..'), COV = path.join(ROOT, 'docs/flows/coverage.tsv');
const PY = spawnSync('python3', ['--version']).status === 0;
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'flows-'));
process.on('exit', () => fs.rmSync(tmp, { recursive: true, force: true }));
const run = (cmd, args) => { const r = spawnSync(cmd, args, { cwd: ROOT, encoding: 'utf8' }); return { rc: r.status, out: r.stdout + r.stderr }; };
const check = (...a) => run('python3', ['-I', path.join(ROOT, 'scripts/flows/check.py'), ...a]);
const rows = fs.readFileSync(COV, 'utf8').split('\n');
/** check.py on a changed copy of coverage.tsv. */
const changed = (f, ...a) => { const p = path.join(tmp, 'coverage.tsv'); fs.writeFileSync(p, f(rows).join('\n')); return check('--coverage', p, ...a); };
const fails = (r, re) => { assert.strictEqual(r.rc, 1, r.out); assert.match(r.out, re); };
const swap = (item, row) => (l) => { const i = l.findIndex((x) => x.startsWith(`${item}\t`)); assert.ok(i >= 0, item); return [...l.slice(0, i), ...(row ? [row] : []), ...l.slice(i + 1)]; };

const cases = [
    ['every .svg matches its .mmd', false, () => { const r = run('bash', ['scripts/flows/render.sh', '--check']); assert.strictEqual(r.rc, 0, r.out); }],
    ['the inventory, the rows and the diagrams agree, and nothing is pending', true, () => { const r = check('--strict'); assert.strictEqual(r.rc, 0, r.out); }],
    ['TEST-COVERAGE.md has a row for every line of scripts/ci/plan.txt and every gate check', false, () => {
        const doc = fs.readFileSync(path.join(ROOT, 'docs/flows/TEST-COVERAGE.md'), 'utf8'), has = (n) => doc.includes(`\n| \`${n}\` |`);
        const plan = fs.readFileSync(path.join(ROOT, 'scripts/ci/plan.txt'), 'utf8').split('\n').filter((l) => l.trim() && !l.startsWith('#')).map((l) => l.trim().split(/\s+/)[0]);
        const gate = [...fs.readFileSync(path.join(ROOT, 'scripts/ops/gate.sh'), 'utf8').matchAll(/\bcheck_done ([a-z]+(?:-[a-z]+)*) /g)].map((m) => m[1]);
        assert.ok(plan.length >= 11 && gate.length >= 7, `${plan.length} plan lines, ${gate.length} gate checks`);
        assert.deepStrictEqual([...new Set([...plan, ...gate])].filter((n) => !has(n)), []);
    }],
    ['a row taken out fails', true, () => fails(changed(swap('tools/sim/src/level.rs', null)), /no coverage row for tools\/sim\/src\/level\.rs/)],
    ['a row without an item fails', true, () => fails(changed((l) => ['tools/sim/src/gone.rs\tpending', ...l]), /without an item in the tree: tools\/sim\/src\/gone\.rs/)],
    ['a diagram that does not exist fails', true, () => fails(changed(swap('tools/sim/src/level.rs', 'tools/sim/src/level.rs\tsim/none.mmd')), /no diagram sim\/none\.mmd/)],
    ['a diagram that does not show the item fails', true, () => fails(changed(swap('tools/sim/src/level.rs', 'tools/sim/src/level.rs\tsim/aipserver.mmd')), /does not name it/)],
    ['an exclusion without a reason fails', true, () => fails(changed(swap('tools/sim/src/level.rs', 'tools/sim/src/level.rs\texcluded\tnot needed')), /excluded needs/)],
    ['--strict refuses a pending row', true, () => fails(changed(swap('tools/sim/src/level.rs', 'tools/sim/src/level.rs\tpending'), '--strict', 'tools/sim/src/'), /^pending: tools\/sim\/src\/level\.rs/m)],
    ['a function or file that is gone, a line number and a diagram without names fail', true, () => {
        const py = `import sys; sys.path.insert(0, 'scripts/flows'); import check
check.read = (lambda old: lambda rel: ${JSON.stringify('%% root: tools/sim/src\nflowchart TB\nA["level.rs begin(), no_such_fn()"] --> B["nofile.rs x()"]\nB --> C["level.rs:12"]\nC --> D["tick()"]\n')} if rel.endswith('x.mmd') else old(rel))(check.read)
e = []; check.check_diagram('x.mmd', e.append); print('\\n'.join(e)); n = len(e)
assert n == 4, e`;
        const r = run('python3', ['-c', py]); assert.strictEqual(r.rc, 0, r.out);
        for (const re of [/has no function no_such_fn/, /no file nofile\.rs/, /line number goes stale/, /tick\(\) without a file/]) assert.match(r.out, re);
    }],
];
let ran = 0, skipped = 0;
for (const [name, py, f] of cases) { if (py && !PY) { skipped++; console.log(`SKIP ${name} (no python3 here)`); continue; } f(); ran++; console.log(`ok   ${name}`); }
console.log(`test_flows_pure: ${ran} of ${cases.length} cases passed${skipped ? `, ${skipped} SKIPPED: no python3 (run them where it is: GitHub CI, the VPS)` : ''}`);
