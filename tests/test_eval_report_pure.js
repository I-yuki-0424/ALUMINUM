'use strict';
// The evaluation runner and its report (scripts/eval/, docs/implemented/EVALUATION-v1.md): report.py's conclusion line for each rule, and run.sh with a stub bench (the repeats of an
// INVALID run, going on after a stop). Both are Python: without python3 (node:20-slim) the cases are SKIPPED and the last line says so. The lines are the formats of msbench.sh and suite.sh.
const assert = require('assert'), fs = require('fs'), os = require('os'), path = require('path'), { spawnSync } = require('child_process');
const ROOT = path.join(__dirname, '..');
const PY = spawnSync('python3', ['--version']).status === 0;
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), 'eval-'));
process.on('exit', () => fs.rmSync(TMP, { recursive: true, force: true }));
const cases = []; const test = (name, f) => cases.push([name, f]);
let dirs = 0;
const tmp = () => { const d = path.join(TMP, `d${dirs++}`); fs.mkdirSync(d, { recursive: true }); return d; };
const write = (f, s) => { fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, s); };

// ---- fixtures ----
const cond = (name, tool = 'msbench', seeds = ['1', '2', '3', '4', '5']) => { const [group, arm = ''] = name.split('/'); return { name, group, arm, tool, args: { BOTS: '4' }, kind: tool === 'suite' ? 'world' : 'start', seeds }; };
const MS = (rate, extra = '') => `MSBENCH bots=4 game_min=30.0 placed=900 right=900 rate=${rate} steady=${rate} wall_s=600 state=time_up right_server=1400 wrong_server=10 right_start=200 valid=yes mode=supply${extra}\n`
    + 'RESULT validity=VALID progress=timeout correct=no wrong=120 unbuilt=100 misplaced=15 extra=5 containers_wrong=3/4 judged=cells+contents\n';
const BAD = 'MSBENCH bots=4 game_min=9.0 placed=10 right=10 rate=none steady=none state=capped valid=no why=wall_cap mode=supply\nRESULT validity=INVALID:wall_cap progress=crashed correct=unjudged wrong=- unbuilt=- misplaced=- extra=- containers_wrong=-/- judged=none\n';
/** One run of condition `c` in the eval folder `ev`: out = the bench's stdout (msbench) or {rate, seedValid} (a suite world). */
function run(ev, c, seed, { role = 'sample', attempt = 1, commit = 'aaaa1111', det = `det${seed}`, out = MS(10), rc = 3, host = 'vps', world = null } = {}) {
    const d = path.join(ev, 'runs', c.name.replace('/', '-'), `${seed}.${role}.${attempt}`);
    write(path.join(d, 'meta.json'), JSON.stringify({ condition: c.name, seed, role, attempt, tool: c.tool, commit, host, bots: '4', mode: 'supply', det: c.tool === 'msbench' ? det : null, rc }));
    if (c.tool === 'msbench') { write(path.join(d, 'stdout'), out); return; }
    write(path.join(d, 'result.json'), JSON.stringify({ test: 'build_t', seed, valid: world.valid, invalid_why: world.valid ? null : 'host_stall@3.0min', trials: [] }));
    write(path.join(d, 'world.log'), `[bench] ${JSON.stringify({ valid: world.valid, why: world.valid ? null : 'host_stall', rate: world.valid ? world.rate : null, mode: 'supply' })}\n`
        + `RESULT validity=${world.valid ? 'VALID' : 'INVALID:host_stall'} progress=timeout correct=no wrong=50 unbuilt=40 misplaced=8 extra=2 containers_wrong=0/0 judged=cells\n`);
}
/** An arm with one run per seed at `rates` and the repeated run of its first seed. */
function arm(ev, c, rates, o = {}) {
    rates.forEach((r, i) => run(ev, c, c.seeds[i], { out: MS(r), ...o }));
    run(ev, c, c.seeds[0], { role: 'repro', out: MS(rates[0]), ...o, det: o.reproDet || `det${c.seeds[0]}` });
}
function report(plan, fill) {
    const ev = tmp(); write(path.join(ev, 'plan.json'), JSON.stringify(plan)); fill(ev);
    const r = spawnSync('python3', ['-I', '-B', path.join(ROOT, 'scripts/eval/report.py'), ev], { encoding: 'utf8' });
    assert.ok(r.status === 0 || r.status === 3, `report.py failed: ${r.stderr}`);
    assert.strictEqual(fs.readFileSync(path.join(ev, 'report.md'), 'utf8'), r.stdout);
    const conclusions = Object.fromEntries(r.stdout.split('\n').filter((l) => l.startsWith('CONCLUSION ')).map((l) => { const i = l.indexOf(': '); return [l.slice(11, i), l.slice(i + 2)]; }));
    return { status: r.status, text: r.stdout, conclusions };
}
const A = cond('a/old'), B = cond('a/sweep'), PAIR = 'a (sweep - old)', M = 'new right cells per crew game minute';

test('enough and consistent runs: numbers', () => {
    const r = report([A, B], (ev) => { arm(ev, A, [10, 11, 12, 13, 14]); arm(ev, B, [30, 32, 34, 36, 38]); });
    assert.strictEqual(r.status, 0, r.text);
    assert.strictEqual(r.conclusions['a/old'], `median 48.0 ${M}, 95 % interval 40.0 to 56.0 (n=5 simulated seeds)`);          // 4 bots x the per-bot rate
    assert.strictEqual(r.conclusions[PAIR], `sweep is higher: paired difference median +88.0 ${M}, 95 % interval +80.0 to +96.0 (n=5 pairs)`);
    assert.strictEqual(r.conclusions.overall, '3 of 3 conclusions stand');
    assert.ok(r.text.includes('| a/old | msbench | 5 / 5 | aaaa1111 | vps | 40.0 | 48.0 | 56.0 | 40.0 to 56.0 |'), r.text);
    assert.ok(r.text.includes('| a/old | 120 (120..120) | 100 (100..100) | 15 (15..15) | 5 (5..5) | 3 (3..3) | n/a | n/a |'), r.text);
});

test('n too small: inconclusive', () => {
    const r = report([A, B], (ev) => { arm(ev, A, [10, 11, 12, 13]); arm(ev, B, [30, 32, 34, 36]); });
    assert.strictEqual(r.status, 3);
    assert.strictEqual(r.conclusions['a/old'], 'INCONCLUSIVE: 4 valid simulated seeds of 5 planned; at least 5 needed');
    assert.strictEqual(r.conclusions[PAIR], 'INCONCLUSIVE: 4 paired simulated seeds; at least 5 needed');
    assert.strictEqual(r.conclusions.overall, 'INCONCLUSIVE: 3 of 3 conclusions have no number');
});

test('an INVALID run is left out and listed; a seed without a valid run makes it inconclusive', () => {
    let r = report([A], (ev) => { arm(ev, A, [10, 11, 12, 13, 14]); run(ev, A, '3', { out: BAD, attempt: 2, rc: 5 }); run(ev, A, '3', { rc: null, attempt: 3, out: MS(99) }); });
    assert.ok(r.conclusions['a/old'].startsWith('median 48.0 '), r.text);          // the unfinished run (no rc) is not read
    assert.ok(r.text.includes('## INVALID runs (1)') && r.text.includes('- a/old seed 3 sample attempt 2: wall_cap'), r.text);
    assert.ok(r.text.includes('| a/old | msbench | 5 / 6 |'), r.text);
    r = report([A], (ev) => { arm(ev, A, [10, 11, 12, 13]); for (const attempt of [1, 2, 3]) run(ev, A, '5', { out: BAD, attempt, rc: 5 }); });
    assert.strictEqual(r.conclusions['a/old'], 'INCONCLUSIVE: 4 valid simulated seeds of 5 planned; at least 5 needed');
    assert.ok(r.text.includes('## INVALID runs (3)'));
});

test('a [det] mismatch of the repeated run: not reproducible', () => {
    const r = report([A, B], (ev) => { arm(ev, A, [10, 11, 12, 13, 14]); arm(ev, B, [30, 32, 34, 36, 38], { reproDet: 'other' }); });
    assert.strictEqual(r.conclusions['a/sweep'], 'NOT REPRODUCIBLE: the [det] hashes of two equal runs differ (seed 1: det1 and other)');
    assert.strictEqual(r.conclusions[PAIR], 'NOT REPRODUCIBLE: see a/sweep');
    assert.ok(r.conclusions['a/old'].startsWith('median '));
});

test('no repeated run: inconclusive', () => {
    const r = report([A], (ev) => A.seeds.forEach((s) => run(ev, A, s)));
    assert.strictEqual(r.conclusions['a/old'], 'INCONCLUSIVE: reproducibility not checked (no valid repeated run with a [det] hash)');
});

test('mixed commits in one condition: refused', () => {
    const r = report([A, B], (ev) => { arm(ev, A, [10, 11, 12, 13]); run(ev, A, '5', { commit: 'bbbb2222' }); arm(ev, B, [30, 32, 34, 36, 38]); });
    assert.strictEqual(r.conclusions['a/old'], 'REFUSED: 2 different commits in one condition (aaaa1111, bbbb2222)');
    assert.strictEqual(r.conclusions[PAIR], 'REFUSED: see a/old');
});

test('an interval over 0: no difference shown', () => {
    const r = report([A, B], (ev) => { arm(ev, A, [10, 11, 12, 13, 14]); arm(ev, B, [11, 10, 13, 12, 14.5]); });
    assert.strictEqual(r.status, 0, r.text);
    assert.strictEqual(r.conclusions[PAIR], `no difference shown: paired difference median +2.0 ${M}, 95 % interval -4.0 to +4.0 (n=5 pairs)`);
});

test('real worlds: 3 are enough, 2 are not', () => {
    const c = cond('c', 'suite', ['7', '8', '9']), w = (ev, seed, rate, valid = true) => run(ev, c, seed, { world: { rate, valid }, host: 'vps real world 1' });
    let r = report([c], (ev) => { w(ev, '7', 90); w(ev, '8', 100); w(ev, '9', 95); });
    assert.strictEqual(r.conclusions.c, `median 380.0 ${M}, 95 % interval 360.0 to 400.0 (n=3 real worlds)`);
    r = report([c], (ev) => { w(ev, '7', 90); w(ev, '8', 100); w(ev, '9', 95, false); });
    assert.strictEqual(r.conclusions.c, 'INCONCLUSIVE: 2 valid real worlds of 3 planned; at least 3 needed');
    assert.ok(r.text.includes('- c seed 9 sample attempt 1: host_stall@3.0min'), r.text);
});

test('real worlds: a slow server (server.json) makes a run INVALID; its ticks and the sweep counters are shown', () => {
    const c = cond('c', 'suite', ['7', '8', '9']), dir = (ev, s) => path.join(ev, 'runs', 'c', `${s}.sample.1`);
    const r = report([c], (ev) => ['7', '8', '9'].forEach((s) => { run(ev, c, s, { world: { rate: 90, valid: true } });
        fs.appendFileSync(path.join(dir(ev, s), 'world.log'), '[progress 30 min] stats {"sweepCells":9,"longestStallS":42,"sweepGivenUp":{"noWay":2,"fell":1}}\n');
        write(path.join(dir(ev, s), 'server.json'), JSON.stringify({ tps_mean: 20, tps_low: 19.9, corrections: 5, invalid: s === '9' ? 'server_below_19_ticks_per_s:12.0@3.0min' : null })); }));
    assert.strictEqual(r.conclusions.c, 'INCONCLUSIVE: 2 valid real worlds of 3 planned; at least 3 needed');
    assert.ok(r.text.includes('- c seed 9 sample attempt 1: server_below_19'), r.text);
    assert.ok(r.text.includes('| c | 7 | 1 | 20 | 19.9 | n/a | n/a | n/a | 5 | n/a | 42 | 3 |'), r.text);
});

test('fields other tasks add are read, unknown ones do not fail, missing ones are n/a', () => {
    const r = report([A], (ev) => { A.seeds.forEach((s, i) => run(ev, A, s, { out: MS(10, ` longest_stall_s=${40 + i} sweepGivenUp=${i} brand_new=1 containers_empty=2`).replace('judged=', `containers=not_placed:${i},empty:0 judged=`) })); run(ev, A, '1', { role: 'repro', out: MS(10) }); });
    assert.ok(r.text.includes('| 3 (3..3) | 44 | 2 (0..4) |'), r.text);
    assert.ok(r.text.includes('3/4 containers_empty=2'), r.text);
    assert.ok(r.text.includes('| condition | empty | not_placed |') && r.text.includes('| a/old | 0 (0..0) | 2 (0..4) |'), r.text);
});

test('msbench\'s given_up= (R6, TASK-20261218-102) is the strokes given up, not n/a', () => {
    const r = report([A], (ev) => { A.seeds.forEach((s, i) => run(ev, A, s, { out: MS(10, ` longest_stall_s=${40 + i} given_up=${2 * i} given_up_by=noItem:${2 * i}`) })); run(ev, A, '1', { role: 'repro', out: MS(10) }); });
    assert.ok(r.text.includes('| 44 | 4 (0..8) |'), r.text);
});

const DONE = (rate) => MS(rate).replace('correct=no', 'correct=yes');
const decision = (r) => r.text.split('\n').filter((l) => l.startsWith('DECISION '));
const C = cond('c/old'), D = cond('c/sweep');

test('DECISION (a): the candidate lower where a difference is shown: keep the incumbent', () => {
    const r = report([A, B, C, D], (ev) => { arm(ev, A, [30, 32, 34, 36, 38]); arm(ev, B, [10, 11, 12, 13, 14]); arm(ev, C, [10, 11, 12, 13, 14]); arm(ev, D, [30, 32, 34, 36, 38]); });
    assert.strictEqual(decision(r).length, 1, r.text);
    assert.match(decision(r)[0], /^DECISION default: old \(sweep is lower on a; higher on c; reversed when /);
});

test('DECISION (b): higher on one condition, another INCONCLUSIVE, none lower: switch', () => {
    const r = report([A, B, C, D], (ev) => { arm(ev, A, [10, 11, 12, 13, 14]); arm(ev, B, [30, 32, 34, 36, 38]); arm(ev, C, [10, 11, 12, 13]); arm(ev, D, [30, 32, 34, 36]); });
    assert.strictEqual(r.conclusions['c (sweep - old)'].slice(0, 12), 'INCONCLUSIVE');
    assert.match(decision(r)[0], /^DECISION default: sweep \(sweep is higher on a, lower on none; conditions without a number \(c\) do not block; .*reversed when /);
});

test('DECISION (b): both arms unfinished does not block; one the incumbent meets and the candidate does not blocks', () => {
    let r = report([A, B], (ev) => { arm(ev, A, [10, 11, 12, 13, 14]); arm(ev, B, [30, 32, 34, 36, 38]); });
    assert.match(decision(r)[0], /^DECISION default: sweep .*"finished" is failed by both arms on a and does not block/);
    r = report([A, B], (ev) => { arm(ev, A, [10, 11, 12, 13, 14], { out: DONE(10) }); arm(ev, B, [30, 32, 34, 36, 38]); });
    assert.match(decision(r)[0], /^DECISION default: old \(sweep is higher on a, but old finishes and sweep does not on a;/);
});

test('DECISION (c): no difference shown anywhere: keep the incumbent and say what decides; `incumbent` names it', () => {
    const E = cond('a/old'), F = cond('a/sweep');
    let r = report([E, F], (ev) => { arm(ev, E, [10, 11, 12, 13, 14]); arm(ev, F, [10, 11, 12, 13, 14]); });
    assert.match(decision(r)[0], /^DECISION default: old \(no difference shown anywhere; decided by valid runs of more seeds on a: sweep higher switches, sweep lower keeps old\)$/);
    r = report([E, F].map((c) => ({ ...c, incumbent: 'sweep' })), (ev) => { arm(ev, E, [30, 32, 34, 36, 38]); arm(ev, F, [10, 11, 12, 13, 14]); });
    assert.match(decision(r)[0], /^DECISION default: old \(old is higher on a/);       // incumbent sweep, candidate old
});

test('the plan: arms need the same seeds, real runs need world seeds, variables must be set', () => {
    const py = (plan, env = {}) => spawnSync('python3', ['-I', '-B', '-c', 'import json,os,sys; sys.path.insert(0, sys.argv[1]); import report as R\ntry:\n print(json.dumps(R.parse_plan(sys.argv[2], dict(os.environ))))\nexcept R.Bad as e:\n print("BAD", e)', path.join(ROOT, 'scripts/eval'), plan],
        { encoding: 'utf8', env: { PATH: process.env.PATH, ...env } }).stdout.trim();
    assert.match(py('x/a | msbench | BOTS=1 | start:1-5 | 5\nx/b | msbench | BOTS=1 | start:2-6 | 5'), /^BAD .*same seeds/);
    assert.match(py('incumbent nope\nx/a | msbench | BOTS=1 | start:1-5 | 5\nx/b | msbench | BOTS=1 | start:1-5 | 5'), /^BAD .*incumbent/);
    assert.strictEqual(JSON.parse(py('incumbent b\nx/a | msbench | BOTS=1 | start:1-5 | 5\nx/b | msbench | BOTS=1 | start:1-5 | 5'))[0].incumbent, 'b');
    assert.match(py('c | suite | BOTS=1 | start:1-3 | 3'), /^BAD .*world seeds/);
    assert.match(py('c | msbench | MS_LITEMATIC=${NOPE} | start:1-5 | 5'), /^BAD .*set NOPE/);
    assert.match(py('c | msbench | MS_TAG=x | start:1-5 | 5'), /^BAD .*runner/);
    const seeds = path.join(tmp(), 'natural-seeds.txt'); write(seeds, '# comment\n\n11 near a village\n-12\n13,desert\n14\n15\n16\n');
    assert.deepStrictEqual(JSON.parse(py('c | msbench | MS_LITEMATIC=${BP} | world:file:${SEEDS} | 5', { BP: '/b', SEEDS: seeds }))[0].seeds, ['11', '-12', '13', '14', '15']);
    for (const name of ['final-sim', 'final-real']) {
        const plan = JSON.parse(py(fs.readFileSync(path.join(ROOT, `scripts/eval/plans/${name}.txt`), 'utf8'), { EVAL_MAIN_STORAGE: '/a', EVAL_IRONFARM: '/b', EVAL_NATURAL_SEEDS: seeds, REPO: ROOT }));
        assert.strictEqual(plan.length, name === 'final-sim' ? 8 : 3);
        assert.ok(plan.every((c) => c.seeds.length === (name === 'final-sim' ? 5 : 3)));
    }
});

test('the runner: an INVALID run is repeated at most twice, a second start repeats nothing', () => {
    const d = tmp(), stub = path.join(d, 'stub.sh'), calls = path.join(d, 'calls');
    // seed 2 is INVALID once in each arm; seed 5 of the sweep arm always
    write(stub, `#!/usr/bin/env bash
arm=\${BUILD_SWEEP:-0}; case " $BENCH_ENV " in *" MS_OWN_SRC=1 "*) ;; *) exit 2 ;; esac; echo "$arm $MS_START_SEED $MS_TAG" >> ${calls}
l=$(mktemp -d ${d}/log-XXXXXX); echo "ran msbench fixed 88088 10 3 20 hash-$arm-$MS_START_SEED" > $l/tests.txt; echo "msbench: log $l/msbench-fixed.log (wall 10 s, test exit 0)" >&2
if { [ $MS_START_SEED = 2 ] && [ $(grep -c "^$arm 2 " ${calls}) = 1 ]; } || { [ $arm = 1 ] && [ $MS_START_SEED = 5 ]; }; then printf '%s' '${BAD}'; exit 5; fi
printf '%s' '${MS(10)}'; exit 3
`);
    write(path.join(d, 'bp.litematic'), 'x');
    write(path.join(d, 'plan.txt'), ['old', 'sweep'].map((a, i) => `a/${a} | msbench | MS_LITEMATIC=\${BP} BOTS=4 BUILD_SWEEP=${i} | start:1-5 | 5`).join('\n'));
    const go = () => spawnSync('bash', [path.join(ROOT, 'scripts/eval/run.sh'), path.join(d, 'plan.txt'), '--label', 'stub'], { encoding: 'utf8', timeout: 120000,
        env: { ...process.env, AIP_DATA: path.join(d, 'data'), EVAL_HOME: path.join(d, 'eval'), EVAL_HOST: 'none', EVAL_MSBENCH: stub, EVAL_TICK: '0.05', BP: path.join(d, 'bp.litematic') } });
    let r = go();
    assert.strictEqual(r.status, 3, r.stdout + r.stderr);
    const lines = fs.readFileSync(calls, 'utf8').trim().split('\n'), count = (p) => lines.filter((l) => l.startsWith(p)).length;
    assert.strictEqual(count('0 2 '), 2); assert.strictEqual(count('1 2 '), 2); assert.strictEqual(count('1 5 '), 3);
    assert.strictEqual(count('0 1 '), 2); assert.strictEqual(count('1 1 '), 2);          // the repeated run of the first seed
    assert.strictEqual(lines.length, 16, lines.join('\n'));          // old 5 + 1 again + 1 repeated, sweep 4 + 1 again + 3 + 1
    assert.strictEqual(new Set(lines.map((l) => l.split(' ')[2])).size, 16, 'every run has its own MS_TAG');
    assert.ok(r.stdout.includes('CONCLUSION a/old: median 40.0 ') && r.stdout.includes('(n=5 simulated seeds)'), r.stdout);
    assert.ok(r.stdout.includes('CONCLUSION a/sweep: INCONCLUSIVE: 4 valid simulated seeds of 5 planned; at least 5 needed'), r.stdout);
    assert.ok(r.stdout.includes('- a/old: seed 1: hash-0-1 and hash-0-1'), r.stdout);
    // stopped in the middle: a run without an end is started again, the ones with a result are not
    const meta = path.join(d, 'eval/stub/runs/a-old/4.sample.1/meta.json'), m = JSON.parse(fs.readFileSync(meta, 'utf8')); m.rc = null; fs.writeFileSync(meta, JSON.stringify(m));
    r = go();
    assert.strictEqual(r.status, 3, r.stdout + r.stderr);
    assert.deepStrictEqual(fs.readFileSync(calls, 'utf8').trim().split('\n').slice(16).map((l) => l.slice(0, 4)), ['0 4 ']);
});

test('natural-seeds.txt: the five seeds, each with its own settings, reach the bench; its world is made', () => {
    const d = tmp(), calls = path.join(d, 'calls'), stub = path.join(d, 'stub.sh');
    const file = path.join(ROOT, 'scripts/sim/natural-seeds.txt');
    write(stub, `#!/usr/bin/env bash\necho "$MS_SEED $BENCH_ENV" >> ${calls}\nprintf '%s' '${MS(10)}'; exit 3\n`);
    write(path.join(d, 'bp.litematic'), 'x');
    write(path.join(d, 'plan.txt'), 'c | msbench | MS_LITEMATIC=${BP} BOTS=4 BENCH_ENV=A=1 | world:file:${SEEDS} | 5\n');
    const r = spawnSync('bash', [path.join(ROOT, 'scripts/eval/run.sh'), path.join(d, 'plan.txt'), '--label', 'nat'], { encoding: 'utf8', timeout: 120000,
        env: { ...process.env, AIP_DATA: path.join(d, 'data'), EVAL_HOME: path.join(d, 'eval'), EVAL_HOST: 'none', EVAL_MSBENCH: stub, EVAL_TICK: '0.05', BP: path.join(d, 'bp.litematic'), SEEDS: file } });
    assert.strictEqual(r.status, 3, r.stdout + r.stderr);
    const lines = new Set(fs.readFileSync(calls, 'utf8').trim().split('\n'));
    assert.ok(lines.has('1391 A=1 SITE_BOX=-110,63,-27 MS_OWN_SRC=1') && lines.has('1138 A=1 MS_OWN_SRC=1'), [...lines].join('\n'));
    assert.strictEqual(lines.size, 5);
    for (const l of lines) {
        const w = path.join(d, 'data/sim/worlds', l.split(' ')[0]);
        assert.ok(fs.existsSync(path.join(w, 'level.dat')));
        assert.deepStrictEqual(JSON.parse(fs.readFileSync(path.join(w, 'meta.json'), 'utf8')).spawn, ['auto']);
    }
});

(async () => {
    let ran = 0;
    for (const [name, f] of cases) { if (!PY) { console.log(`SKIP ${name} (no python3 here)`); continue; } await f(); ran++; console.log(`ok   ${name}`); }
    console.log(`test_eval_report_pure: ${ran} of ${cases.length} cases passed${PY ? '' : `, ${cases.length} SKIPPED: no python3 (run it where it is: the VPS host, GitHub CI)`}`);
})().catch((e) => { console.error(e); process.exit(1); });
