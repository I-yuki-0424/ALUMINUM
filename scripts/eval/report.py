#!/usr/bin/env python3
"""scripts/eval/report.py EVALDIR   the report of an evaluation (scripts/eval/run.sh; docs/implemented/EVALUATION-v1.md). Standard library only.

EVALDIR: plan.json (the conditions, as `parse_plan` gives them) and runs/<condition>/<seed>.<role>.<attempt>/ with meta.json (condition, seed, role sample|repro, attempt, tool,
commit, host, bots, mode, det, rc) and the run's own outputs: `stdout` (msbench: the MSBENCH and RESULT lines) or `result.json` + `world.log` (one world of a suite run).
A run without `rc` in meta.json has not ended and is not read. Prints the report, writes EVALDIR/report.md. Exit 0 = every conclusion is one with numbers, 3 = at least one is
INCONCLUSIVE, REFUSED or NOT REPRODUCIBLE, 2 = bad input. Every `CONCLUSION` line is made here from the runs, never by hand.

The rules, in this order (the first that applies is the conclusion): different commits in one condition = REFUSED; the two [det] hashes of the repeated simulated run differ =
NOT REPRODUCIBLE; fewer than 5 valid simulated seeds or 3 valid real worlds, or the repeated run is missing = INCONCLUSIVE; for two arms, a 95 % interval of the paired difference
that contains 0 = no difference shown.
A DECISION line follows the conclusions of a plan with a two-arm group (`DECISION default: <arm> (<reason>)`; the plan may name the incumbent with a line `incumbent ARM`, else it is the first arm):
the candidate lower on any condition = keep the incumbent; higher on one and lower on none = switch (INCONCLUSIVE, unmeasured and NOT REPRODUCIBLE conditions and a criterion both arms fail do not
block); else keep the incumbent. Rule of 2026-12-19, docs/implemented/EVALUATION-v1.md.
"""
import json
import os
import random
import re
import shlex
import statistics
import sys

MIN_N = {'msbench': 5, 'suite': 3}          # msbench = simulated seeds, suite = real worlds
UNIT = {'msbench': 'simulated seeds', 'suite': 'real worlds'}
RESAMPLES = 10000
RNG_SEED = 101                              # fixed: the same runs give the same report
METRIC = 'new right cells per crew game minute'
NAME = re.compile(r'^[A-Za-z0-9_-]{1,24}(/[A-Za-z0-9_-]{1,24})?$')


class Bad(Exception):
    pass


# ---- the plan ------------------------------------------------------------------------------------------------------------------------
def expand(s, env):
    def var(m):
        v = env.get(m.group(1))
        if not v:
            raise Bad(f'the plan uses ${{{m.group(1)}}}: set {m.group(1)}')
        return v
    return re.sub(r'\$\{([A-Z_][A-Z0-9_]*)\}', var, s)


def seed_file(path):
    """A file of world seeds (scripts/sim/natural-seeds.txt): the first field of every line that is not empty and not a # comment -> ([seed], {seed: 'NAME=value ...'}): the line's
    NAME=value fields are more BENCH_ENV for that seed's runs."""
    out, more = [], {}
    try:
        with open(path, encoding='utf-8') as f:
            for line in f:
                w = line.split('#', 1)[0].replace(',', ' ').split()
                if w and re.fullmatch(r'-?[0-9]{1,20}', w[0]):
                    out.append(w[0])
                    kv = re.findall(r'(?<!\S)[A-Z][A-Z0-9_]{0,40}=[A-Za-z0-9._/,:-]{1,100}(?!\S)', line.split('#', 1)[0])
                    if kv:
                        more[w[0]] = ' '.join(kv)
    except OSError as e:
        raise Bad(f'the seed file cannot be read: {e.strerror}')
    return out, more


def seeds_of(spec, n, env, new_seeds):
    """-> (kind, seeds, {seed: more BENCH_ENV}). `start:1-5` | `start:3,7` (flat site, msbench: MS_START_SEED) | `world:11,12` | `world:file:PATH` (the first n) | `world:new` (n random ones, kept by the runner)."""
    kind, _, rest = spec.partition(':')
    if kind not in ('start', 'world') or not rest:
        raise Bad(f'seeds must be start:... or world:..., not {spec}')
    if kind == 'world' and rest == 'new':
        return kind, new_seeds(n), {}
    more = {}
    if kind == 'world' and rest.startswith('file:'):
        seeds, more = seed_file(expand(rest[5:], env))
    else:
        seeds = []
        for part in rest.split(','):
            m = re.fullmatch(r'(\d{1,9})-(\d{1,9})', part)
            if m:
                seeds += [str(i) for i in range(int(m.group(1)), int(m.group(2)) + 1)]
            elif re.fullmatch(r'-?[0-9]{1,20}', part):
                seeds.append(part)
            else:
                raise Bad(f'bad seed {part}')
    if len(seeds) < n:
        raise Bad(f'{spec}: {len(seeds)} seeds, {n} wanted')
    if len(set(seeds[:n])) != n:
        raise Bad(f'{spec}: the same seed twice is not another sample')
    return kind, seeds[:n], {k: v for k, v in more.items() if k in seeds[:n]}


def parse_plan(text, env, new_seeds=None):
    """Lines `condition | tool | arguments | seeds or worlds | n` -> [{name, group, arm, tool, args: {NAME: value}, kind, seeds}]. A condition `group/arm` is one arm of a
    comparison: exactly two arms per group, the difference is the second minus the first, both on the same seeds."""
    new_seeds = new_seeds or (lambda n: [str(random.SystemRandom().randrange(-2**63, 2**63)) for _ in range(n)])
    out, incumbent = [], None
    for no, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if not line or line.startswith('#'):
            continue
        if line.startswith('incumbent ') and '|' not in line:
            incumbent = line.split(None, 1)[1].strip()
            if not re.fullmatch(r'[A-Za-z0-9_-]{1,24}', incumbent):
                raise Bad(f'plan line {no}: bad incumbent arm name')
            continue
        cols = [c.strip() for c in line.split('|')]
        if len(cols) != 5:
            raise Bad(f'plan line {no}: 5 columns (condition | tool | arguments | seeds | n), not {len(cols)}')
        name, tool, args, seeds, n = cols
        if not NAME.match(name) or tool not in MIN_N or not re.fullmatch(r'[1-9][0-9]?', n):
            raise Bad(f'plan line {no}: bad condition, tool (msbench, suite) or n')
        kv = {}
        for a in shlex.split(args):
            k, eq, v = a.partition('=')
            if not eq or not re.fullmatch(r'[A-Z][A-Z0-9_]{0,40}', k):
                raise Bad(f'plan line {no}: arguments are NAME=value, not {a}')
            kv[k] = expand(v, env)
        for k in ('MS_TAG', 'MS_SEED', 'MS_START_SEED', 'RUN', 'SEEDS', 'FIRST'):
            if k in kv:
                raise Bad(f'plan line {no}: {k} is the runner\'s own')
        if any(c['name'] == name for c in out):
            raise Bad(f'plan line {no}: condition {name} twice')
        kind, got, more = seeds_of(seeds, int(n), env, new_seeds)
        if tool == 'suite' and kind != 'world':
            raise Bad(f'plan line {no}: a suite run takes world seeds')
        if tool == 'suite' and more:
            raise Bad(f'plan line {no}: a suite run cannot give single seeds their own settings ({", ".join(more)})')
        group, _, arm = name.partition('/')
        out.append({'name': name, 'group': group, 'arm': arm, 'tool': tool, 'args': kv, 'kind': kind, 'seeds': got, 'seed_env': more})
    for g, cs in groups(out).items():
        if len(cs) > 2:
            raise Bad(f'group {g}: {len(cs)} arms, a comparison has two')
        if len(cs) == 2:
            a, b = cs
            if a['tool'] != b['tool'] or a['kind'] != b['kind'] or a['seeds'] != b['seeds']:
                raise Bad(f'group {g}: the two arms of a comparison use the same tool and the same seeds')
    if not out:
        raise Bad('the plan has no condition')
    if incumbent:
        if not any(c['arm'] == incumbent for c in out):
            raise Bad(f'incumbent {incumbent} is no arm of the plan')
        for c in out:
            c['incumbent'] = incumbent
    return out


def groups(conds):
    g = {}
    for c in conds:
        if c['arm']:
            g.setdefault(c['group'], []).append(c)
    return g


# ---- one run -------------------------------------------------------------------------------------------------------------------------
def fields(line):
    """The key=value words of a result line; unknown ones are kept, not judged."""
    return dict(w.split('=', 1) for w in line.split() if '=' in w)


def number(v):
    try:
        x = float(v)
    except (TypeError, ValueError):
        return None
    return x if x == x and abs(x) != float('inf') else None


def last(pattern, text):
    found = re.findall(pattern, text, re.M)
    return found[-1] if found else None


def read_text(path):
    try:
        with open(path, encoding='utf-8', errors='replace') as f:
            return f.read()
    except OSError:
        return ''


def classes(v):
    """`containers=not_placed:3,empty:0,...` of the RESULT line -> {class: n}; {} when the line has none."""
    return {k: n for k, _, x in (w.partition(':') for w in (v or '').split(',')) if k and (n := number(x)) is not None}


def classify(run_dir, meta):
    """meta + the run's outputs -> meta with valid, why, rate (crew cells per game minute) and the numbers of the report (None = the line has none)."""
    f, bench, server, why, rc = {}, {}, {}, None, meta.get('rc')
    if meta['tool'] == 'msbench':
        text = read_text(os.path.join(run_dir, 'stdout'))
        ms, res = last(r'^MSBENCH (.*)$', text), last(r'^RESULT (.*)$', text)
        if ms is None or res is None:
            why = f'no_result_line (exit {rc})'
        else:
            m = fields(ms)
            f = {**m, **fields(res)}
            if m.get('valid') != 'yes':
                why = m.get('why') or 'msbench_says_not_valid'
    else:
        text = read_text(os.path.join(run_dir, 'world.log'))
        res = last(r'^RESULT (.*)$', text)
        raw = last(r'^\[bench\] (\{.*\})$', text)
        try:
            bench = json.loads(raw) if raw else {}
            result = json.loads(read_text(os.path.join(run_dir, 'result.json')) or '{}')
        except ValueError:
            bench, result = {}, {}
        if res is None or not result:
            why = f'no_result (exit {rc})'
        else:
            f = fields(res)
            if result.get('valid') is False:
                why = str(result.get('invalid_why') or 'invalid_world')
            elif not bench.get('valid'):
                why = str(bench.get('why') or 'no_bench_line')
        # the sweep builder's counters stand in the last [progress] line only; a sweep run without `sweepGivenUp` gave none up
        prog = last(r'^\[progress .*$', text) or ''
        if '"sweepCells":' in prog:
            stall, given = last(r'"longestStallS":([\d.]+)', prog), last(r'"sweepGivenUp":\{([^}]*)\}', prog)
            bench = {'longest_stall_s': stall, 'sweepGivenUp': sum(int(x) for x in re.findall(r':(\d+)', given or '')), **bench}
        # what was sampled beside the run (optional server.json: tick times, position corrections); `invalid` = the server itself was too slow
        try:
            server = json.loads(read_text(os.path.join(run_dir, 'server.json')) or '{}')
        except ValueError:
            server = {'invalid': 'unreadable_server_json'}
        why = why or server.get('invalid')
    verdict = f.get('validity', '')
    if why is None and verdict != 'VALID':
        why = verdict.partition(':')[2] or 'no_validity_verdict'
    bots = number(f.get('bots')) or number(meta.get('bots'))
    per_bot = number(bench.get('rate') if meta['tool'] == 'suite' else f.get('rate'))
    if why is None and (per_bot is None or not bots):
        why = 'no_rate'
    extra = {**{k: v for k, v in bench.items() if k in ('longest_stall_s', 'sweepGivenUp')}, **f}
    wrong_of = f.get('containers_wrong', '').split('/')[0]
    return {**meta, 'server': server, 'valid': why is None, 'why': why, 'rate': per_bot * bots if why is None else None,
            'wrong': number(f.get('wrong')), 'unbuilt': number(f.get('unbuilt')), 'misplaced': number(f.get('misplaced')), 'extra': number(f.get('extra')),
            'containers_wrong': number(wrong_of), 'containers': f.get('containers_wrong'), 'classes': classes(f.get('containers')), 'longest_stall_s': number(extra.get('longest_stall_s')),
            'sweepGivenUp': number(extra.get('sweepGivenUp', extra.get('given_up'))), 'state': f.get('state') or f.get('progress'), 'correct': f.get('correct'), 'mode': f.get('mode') or meta.get('mode') or 'supply',
            'container_fields': {k: v for k, v in f.items() if k.startswith('containers_') and k not in ('containers_wrong', 'containers_share')}}


def load_runs(evaldir):
    out, root = [], os.path.join(evaldir, 'runs')
    for d, _, files in sorted(os.walk(root)):
        if 'meta.json' not in files:
            continue
        try:
            meta = json.loads(read_text(os.path.join(d, 'meta.json')))
        except ValueError:
            continue
        if meta.get('rc') is None:
            continue
        out.append(classify(d, meta))
    return sorted(out, key=lambda r: (r['condition'], r['role'], str(r['seed']), r['attempt']))


# ---- the numbers ---------------------------------------------------------------------------------------------------------------------
def interval(values):
    """The 95 % percentile bootstrap interval of the median."""
    rnd, n = random.Random(RNG_SEED), len(values)
    meds = sorted(statistics.median(rnd.choices(values, k=n)) for _ in range(RESAMPLES))
    return meds[int(0.025 * RESAMPLES)], meds[int(0.975 * RESAMPLES) - 1]


def condition(c, runs):
    mine = [r for r in runs if r['condition'] == c['name']]
    samples = [r for r in mine if r['role'] == 'sample']
    by_seed = {}
    for r in samples:
        if r['valid'] and str(r['seed']) in c['seeds']:
            by_seed.setdefault(str(r['seed']), r)
    good = [by_seed[s] for s in c['seeds'] if s in by_seed]
    commits = sorted({str(r.get('commit') or 'unknown') for r in mine})
    repro, mismatch = None, False
    if c['tool'] == 'msbench':
        for r in mine:
            first = by_seed.get(str(r['seed']))
            if r['role'] != 'repro' or not r['valid'] or first is None:
                continue
            a, b = first.get('det'), r.get('det')
            if a in (None, '', '-') or b in (None, '', '-'):
                repro = repro or f'seed {r["seed"]}: no [det] hash'
            else:
                repro = f'seed {r["seed"]}: {a} and {b}'
                mismatch = a != b
                break
    checked = c['tool'] != 'msbench' or (repro is not None and ' and ' in repro)
    out = {'cond': c, 'runs': mine, 'good': good, 'by_seed': by_seed, 'started': len(samples), 'commits': commits, 'repro': repro, 'mismatch': mismatch, 'checked': checked}
    values = [r['rate'] for r in good]
    if values:
        out.update(min=min(values), median=statistics.median(values), max=max(values), ci=interval(values))
    need = MIN_N[c['tool']]
    if len(commits) > 1:
        out['status'], out['say'] = 'REFUSED', f'REFUSED: {len(commits)} different commits in one condition ({", ".join(commits)})'
    elif mismatch:
        out['status'], out['say'] = 'NOT REPRODUCIBLE', f'NOT REPRODUCIBLE: the [det] hashes of two equal runs differ ({repro})'
    elif len(good) < need:
        out['status'], out['say'] = 'INCONCLUSIVE', f'INCONCLUSIVE: {len(good)} valid {UNIT[c["tool"]]} of {len(c["seeds"])} planned; at least {need} needed'
    elif not checked:
        out['status'], out['say'] = 'INCONCLUSIVE', 'INCONCLUSIVE: reproducibility not checked (no valid repeated run with a [det] hash)'
    else:
        lo, hi = out['ci']
        out['status'] = 'OK'
        out['say'] = f'median {out["median"]:.1f} {METRIC}, 95 % interval {lo:.1f} to {hi:.1f} (n={len(good)} {UNIT[c["tool"]]})'
    return out


def compare(group, a, b):
    """The second arm minus the first, seed by seed."""
    need = MIN_N[a['cond']['tool']]
    pairs = [(s, b['by_seed'][s]['rate'] - a['by_seed'][s]['rate']) for s in a['cond']['seeds'] if s in a['by_seed'] and s in b['by_seed']]
    head = f'{group} ({b["cond"]["arm"]} - {a["cond"]["arm"]})'
    modes = sorted({r['mode'] for x in (a, b) for r in x['good']})
    for status in ('REFUSED', 'NOT REPRODUCIBLE'):
        arm = [x['cond']['name'] for x in (a, b) if x['status'] == status]
        if arm:
            return head, f'{status}: see {", ".join(arm)}', status, pairs
    if len(modes) > 1:
        return head, f'REFUSED: modes {" and ".join(modes)} are not the same measurement', 'REFUSED', pairs
    if len(pairs) < need:
        return head, f'INCONCLUSIVE: {len(pairs)} paired {UNIT[a["cond"]["tool"]]}; at least {need} needed', 'INCONCLUSIVE', pairs
    unchecked = [x['cond']['name'] for x in (a, b) if x['status'] != 'OK']
    if unchecked:
        return head, f'INCONCLUSIVE: see {", ".join(unchecked)}', 'INCONCLUSIVE', pairs
    d = [v for _, v in pairs]
    lo, hi = interval(d)
    text = f'paired difference median {statistics.median(d):+.1f} {METRIC}, 95 % interval {lo:+.1f} to {hi:+.1f} (n={len(d)} pairs)'
    if lo <= 0 <= hi:
        return head, f'no difference shown: {text}', 'OK', pairs
    return head, f'{b["cond"]["arm"]} is {"higher" if lo > 0 else "lower"}: {text}', 'OK', pairs


def decide(plan, res, runs):
    """-> the `DECISION default: ...` line, or None when no group has two arms. Which arm is the default builder, from the paired comparisons (the rule of 2026-12-19, EVALUATION-v1.md):
    (a) the candidate is lower where a difference is shown: keep the incumbent; (b) higher on at least one condition and lower on none: switch, whatever INCONCLUSIVE, unmeasured or NOT
    REPRODUCIBLE conditions say, and whatever a pass/fail criterion says that both arms fail (only one the incumbent meets and the candidate does not blocks); (c) else keep the incumbent.
    The incumbent is the plan's `incumbent ARM` line, else the first arm of the group."""
    higher, lower, none, open_, blocked, both_fail = [], [], [], [], [], []
    inc = cand = None
    for g, cs in groups(plan).items():
        if len(cs) != 2:
            continue
        named = [c for c in cs if c.get('incumbent') == c['arm']]
        i, k = (named[0], [c for c in cs if c is not named[0]][0]) if named else (cs[0], cs[1])
        inc, cand = inc or i['arm'], cand or k['arm']
        _, say, status, _ = compare(g, res[cs[0]['name']], res[cs[1]['name']])
        if status != 'OK':
            open_.append(g)
        elif ' is higher:' in say or ' is lower:' in say:
            up = ' is higher:' in say
            (higher if up == (k is cs[1]) else lower).append(g)
        else:
            none.append(g)
        fin = {}
        for x in (i, k):
            gd = res[x['name']]['good']
            fin[x['arm']] = bool(gd) and all(r['correct'] == 'yes' for r in gd)
        if fin[i['arm']] and not fin[k['arm']]:
            blocked.append(g)
        elif not fin[i['arm']] and not fin[k['arm']] and res[i['name']]['good'] and res[k['name']]['good']:
            both_fail.append(g)
    if inc is None:
        return None
    lst = lambda v: ', '.join(v)
    undec = f'; conditions without a number ({lst(open_)}) do not block' if open_ else ''
    fail = f'; the criterion "finished" is failed by both arms on {lst(both_fail)} and does not block' if both_fail else ''
    if lower:
        return f'DECISION default: {inc} ({cand} is lower on {lst(lower)}{"; higher on " + lst(higher) if higher else ""}; reversed when a rerun of {lst(lower)} shows no difference or {cand} higher)'
    if higher and blocked:
        return f'DECISION default: {inc} ({cand} is higher on {lst(higher)}, but {inc} finishes and {cand} does not on {lst(blocked)}; reversed when {cand} finishes there)'
    if higher:
        return (f'DECISION default: {cand} ({cand} is higher on {lst(higher)}, lower on none{"; no difference shown on " + lst(none) if none else ""}{undec}{fail}; '
                f'reversed when a valid run shows {cand} lower than {inc} on any condition or {inc} finishes where {cand} does not)')
    deciding = lst(open_) if open_ else 'more seeds on ' + lst(none)
    return (f'DECISION default: {inc} (no difference shown anywhere{"; no number on " + lst(open_) if open_ else ""}; '
            f'decided by valid runs of {deciding}: {cand} higher switches, {cand} lower keeps {inc})')


def shown(values, fmt='{:.0f}'):
    """median (min..max) over the runs that report the field, `n/a` when none does."""
    v = [x for x in values if x is not None]
    if not v:
        return 'n/a'
    return f'{fmt.format(statistics.median(v))} ({fmt.format(min(v))}..{fmt.format(max(v))})' + (f' [{len(v)}/{len(values)} runs]' if len(v) < len(values) else '')


def build(plan, runs):
    """-> (the report's text, the conclusions as [(name, status, line)])."""
    res = {c['name']: condition(c, runs) for c in plan}
    out, done = ['# Evaluation report', '', f'Metric: {METRIC} (the server judge\'s count, valid runs only). Intervals: 95 % bootstrap of the median, {RESAMPLES} resamples.',
                 'With 5 runs or fewer such an interval is close to the smallest and the largest value: with 3, "higher" means no more than that all 3 pairs had the same sign.', ''], []
    out += ['## Conditions', '', '| condition | tool | valid / started | commit | hosts | min | median | max | 95 % interval |', '|---|---|---|---|---|---|---|---|---|']
    for c in plan:
        r = res[c['name']]
        nums = [f'{r[k]:.1f}' for k in ('min', 'median', 'max')] + [f'{r["ci"][0]:.1f} to {r["ci"][1]:.1f}'] if r['good'] else ['n/a'] * 4
        hosts = ', '.join(sorted({str(x.get('host') or '?') for x in r['runs']})) or '-'
        out.append(f'| {c["name"]} | {c["tool"]} | {len(r["good"])} / {r["started"]} | {", ".join(r["commits"]) or "-"} | {hosts} | ' + ' | '.join(nums) + ' |')
    out += ['', '## What stands there (median (min..max) over the valid runs)', '',
            '| condition | wrong | unbuilt | misplaced | extra | containers wrong | longest stall s | strokes given up |', '|---|---|---|---|---|---|---|---|']
    for c in plan:
        g = res[c['name']]['good']
        stall = [r['longest_stall_s'] for r in g if r['longest_stall_s'] is not None]
        out.append(f'| {c["name"]} | ' + ' | '.join(shown([r[k] for r in g]) for k in ('wrong', 'unbuilt', 'misplaced', 'extra', 'containers_wrong'))
                   + f' | {f"{max(stall):.0f}" if stall else "n/a"} | {shown([r["sweepGivenUp"] for r in g])} |')
    kinds = sorted({k for r in res.values() for x in r['good'] for k in x['classes']})
    if kinds:
        out += ['', '## Wrong containers by class (median (min..max))', '', '| condition | ' + ' | '.join(kinds) + ' |', '|---' * (len(kinds) + 1) + '|']
        out += [f'| {c["name"]} | ' + ' | '.join(shown([r['classes'].get(k) for r in res[c['name']]['good']]) for k in kinds) + ' |' for c in plan]
    srv = [r for r in runs if r['server']]
    if srv:
        keys = (('tps_mean', 'ticks/s mean'), ('tps_low', 'lowest over 10 s'), ('mspt_median', 'ms per tick median'), ('mspt_max', 'ms per tick highest'), ('p99_max', 'p99 ms highest'),
                ('corrections', 'position corrections'), ('correction_bursts', 'bursts'))
        out += ['', '## The real servers during the runs', '', '| condition | seed | attempt | ' + ' | '.join(t for _, t in keys) + ' | longest stall s | strokes given up |', '|---' * (len(keys) + 5) + '|']
        out += [f'| {r["condition"]} | {r["seed"]} | {r["attempt"]} | ' + ' | '.join(str(r['server'].get(k, 'n/a')) for k, _ in keys)
                + ''.join(f' | {"n/a" if r[k] is None else format(r[k], ".0f")}' for k in ('longest_stall_s', 'sweepGivenUp')) + ' |' for r in srv]
    out += ['', '## Runs', '', '| condition | seed | role | attempt | valid | value | state | containers | [det] |', '|---|---|---|---|---|---|---|---|---|']
    for r in runs:
        more = ''.join(f' {k}={v}' for k, v in sorted(r['container_fields'].items()))
        out.append(f'| {r["condition"]} | {r["seed"]} | {r["role"]} | {r["attempt"]} | {"yes" if r["valid"] else "no"} | {f"{r_:.1f}" if (r_ := r["rate"]) is not None else "n/a"} | '
                   f'{r["state"] or "n/a"} | {(r["containers"] or "n/a") + more} | {r.get("det") or "-"} |')
    bad = [r for r in runs if not r['valid']]
    out += ['', f'## INVALID runs ({len(bad)})', ''] + ([f'- {r["condition"]} seed {r["seed"]} {r["role"]} attempt {r["attempt"]}: {r["why"]}' for r in bad] or ['none'])
    out += ['', '## Reproducibility (one simulated run per condition, twice)', '']
    out += [f'- {c["name"]}: {res[c["name"]]["repro"] or "not checked"}' + (' MISMATCH' if res[c['name']]['mismatch'] else '') for c in plan if c['tool'] == 'msbench'] or ['no simulated condition']
    out += ['', '## Conclusions', '']
    for c in plan:
        done.append((c['name'], res[c['name']]['status'], res[c['name']]['say']))
    for g, cs in groups(plan).items():
        if len(cs) == 2:
            head, say, status, pairs = compare(g, res[cs[0]['name']], res[cs[1]['name']])
            done.append((head, status, say))
    out += [f'CONCLUSION {n}: {say}' for n, _, say in done]
    bad_n = sum(1 for _, status, _ in done if status != 'OK')
    decision = decide(plan, res, runs)
    out.append(f'CONCLUSION overall: INCONCLUSIVE: {bad_n} of {len(done)} conclusions have no number' if bad_n else f'CONCLUSION overall: {len(done)} of {len(done)} conclusions stand')
    if decision:
        out.append(decision)
    return '\n'.join(out) + '\n', done


def report(evaldir):
    try:
        with open(os.path.join(evaldir, 'plan.json'), encoding='utf-8') as f:
            plan = json.load(f)
    except (OSError, ValueError) as e:
        raise Bad(f'no readable plan.json in {evaldir}: {e}')
    text, done = build(plan, load_runs(evaldir))
    with open(os.path.join(evaldir, 'report.md'), 'w', encoding='utf-8') as f:
        f.write(text)
    sys.stdout.write(text)
    return 0 if all(status == 'OK' for _, status, _ in done) else 3


if __name__ == '__main__':
    if len(sys.argv) != 2:
        print(__doc__.split('\n')[0], file=sys.stderr)
        sys.exit(2)
    try:
        sys.exit(report(sys.argv[1]))
    except Bad as e:
        print(f'report: {e}', file=sys.stderr)
        sys.exit(2)
