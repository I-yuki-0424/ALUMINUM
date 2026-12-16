"""scripts/ci/judge.py: the absolute verdict of one simulated-CI run (docs/implemented/OPS-GATE-DEPLOY-v1.md section 2, check e). Standard library only, python3 -I.

  judge RUN.json BASELINE.json [OLD_BASELINE.json]   prints {ok, score, fails, known, loosened, tests}; exit 0 = judged (read `ok`), 2 = bad input
  measure RUN.json BASELINE.json                     prints BASELINE with every test's `measured` (and `about_run`) taken from RUN; `require` and `known_failure` stay as they are

RUN.json = <ci home>/runs/<id>.json of scripts/ci/history.js, made with SEEDS=<n> RERUN=1 scripts/sim/ci.sh. BASELINE.json = scripts/ci/baseline.json of the judged commit:
  tests.<name>.seeds           the fixed seed of plan.txt, then the generated worlds' (kinds fixed, s1, s2 ...)
  tests.<name>.require         {pass, of}: at least `pass` of the `of` seeds pass (a seed passes when every trial of its run does)
  tests.<name>.known_failure   {reason, issue, max_wrong?, max_median_wrong?, max_containers_wrong?, min_pass?, max_no_result?}: the test misses `require` and that is accepted while it gets no
                               worse: no seed has more wrong cells or containers, the median seed no more wrong cells than max_median_wrong, at least min_pass seeds pass, at most max_no_result (0) seeds end without a counted result
The run FAILS for: a required test below `pass`; a known failure beyond a limit; a known failure that meets `require` (take it off the list); a test without an entry or an entry
without a run; a seed not run; a fixed seed whose two runs have different [det] hashes. `loosened`: what BASELINE accepts that OLD_BASELINE did not.
"""
import json, statistics, sys

LIMITS = ('max_wrong', 'max_median_wrong', 'max_containers_wrong', 'min_pass', 'max_no_result')


class Bad(Exception):
    pass


def whole(v, what):
    if not isinstance(v, int) or isinstance(v, bool) or v < 0:
        raise Bad(f'{what} is not a whole number >= 0')
    return v


def entries(base):
    """The baseline's tests, checked: a limit that cannot be read must never count as no limit."""
    T = base.get('tests') if isinstance(base, dict) else None
    if not isinstance(T, dict) or not T:
        raise Bad('baseline: no tests')
    for n, b in T.items():
        seeds, q, k = b.get('seeds'), b.get('require') or {}, b.get('known_failure')
        if not isinstance(seeds, list) or len(seeds) < 3 or len(set(seeds)) != len(seeds):
            raise Bad(f'baseline {n}: fewer than 3 different seeds')
        if whole(q.get('of'), f'baseline {n}: require.of') != len(seeds) or not 1 <= whole(q.get('pass'), f'baseline {n}: require.pass') <= len(seeds):
            raise Bad(f'baseline {n}: require does not fit its {len(seeds)} seeds')
        if k is None:
            continue
        if not str(k.get('reason') or '').strip() or not str(k.get('issue') or '').strip():
            raise Bad(f'baseline {n}: a known failure needs reason and issue')
        if not any(x in k for x in LIMITS[:4]):
            raise Bad(f'baseline {n}: a known failure needs a limit')
        for x in LIMITS:
            if x in k:
                whole(k[x], f'baseline {n}: {x}')
    return T


def judge(run, base, old=None):
    T, fails, known, rows = entries(base), [], [], []
    by = {}
    for t in run.get('tests') or []:
        by.setdefault(t['name'], {})[t['kind']] = t
    for n in by:
        if n not in T:
            fails.append(f'{n}: no entry in baseline.json')
    good = 0
    for n, b in T.items():
        K, q, kf, bad = by.get(n, {}), b['require'], b.get('known_failure'), []
        kinds = ['fixed'] + [f's{i}' for i in range(1, len(b['seeds']))]
        runs = [K.get(k) for k in kinds]
        for k, t, seed in zip(kinds, runs, b['seeds']):
            if t is None:
                bad.append(f'{k} not run')
            elif str(t.get('seed')) != str(seed):
                bad.append(f'{k} ran seed {t.get("seed")}, not {seed}')
        R = [t for t in runs if t is not None]
        passed = sum(t['verdict'] == 'pass' for t in R)
        nores = [t['kind'] for t in R if t['verdict'] not in ('pass', 'fail')]
        wrong = [t['wrong'] for t in R if t.get('wrong') is not None]
        cwrong = [t['cwrong'] for t in R if t.get('cwrong') is not None]
        a, z = (K.get('fixed') or {}).get('det'), (K.get('rerun') or {}).get('det')
        if not a or not z:
            bad.append('no [det] hash pair')
        elif a != z:
            bad.append(f'[det] differs on one seed ({a[:8]} {z[:8]})')
        met = passed >= q['pass']
        if kf is None:
            if not met:
                bad.append(f'{passed}/{q["of"]} pass, needs {q["pass"]}')
        elif met and not bad:
            bad.append(f'known failure passes now ({passed}/{q["of"]}): take it off baseline.json')
        else:
            if len(nores) > kf.get('max_no_result', 0):
                bad.append(f'no result: {" ".join(nores)}')
            for key, have, what in (('max_wrong', wrong, 'wrong'), ('max_containers_wrong', cwrong, 'containers wrong')):
                if key in kf and have and max(have) > kf[key]:
                    bad.append(f'{what} {max(have)} > {kf[key]}')
                if key in kf and len(have) < len(R) - len(nores):
                    bad.append(f'{what}: not judged on every seed')
            if 'max_median_wrong' in kf and (len(wrong) < len(R) - len(nores) or wrong and statistics.median(wrong) > kf['max_median_wrong']):
                bad.append(f'median wrong {statistics.median(wrong) if wrong else "unknown"} > {kf["max_median_wrong"]}')
            if passed < kf.get('min_pass', 0):
                bad.append(f'{passed}/{q["of"]} pass, known {kf["min_pass"]}')
        ok = not bad
        good += ok and kf is None
        if kf is not None:
            known.append({'test': n, 'within': ok, 'pass': passed, 'of': q['of'], 'wrong': wrong, 'containers_wrong': cwrong, 'limits': {x: kf[x] for x in LIMITS if x in kf}, 'reason': kf['reason'], 'issue': kf['issue']})
        if bad:
            fails.append(f'{n}: ' + ', '.join(bad))
        rows.append({'test': n, 'ok': ok, 'known_failure': kf is not None, 'pass': passed, 'of': q['of'], 'need': q['pass'], 'verdicts': {k: (t or {}).get('verdict', 'not run') for k, t in zip(kinds, runs)},
                     'wrong': wrong, 'containers_wrong': cwrong, 'det': [a, z], 'why': bad})
    within = sum(k['within'] for k in known)
    score = f'{good}/{len(T)} pass' + (f', {within} known failure{"" if within == 1 else "s"} within limits' if known else '')
    return {'ok': not fails, 'score': score, 'fails': fails, 'known': known, 'loosened': loosened(T, old) if old is not None else [], 'tests': rows}


def loosened(T, old):
    """What the judged commit's baseline accepts that the old one (main's) did not."""
    out = []
    for n, o in (old.get('tests') or {}).items():
        b = T.get(n)
        if b is None:
            out.append(f'{n} removed')
            continue
        ok, bk = o.get('known_failure'), b.get('known_failure')
        oq = o.get('require') or {}
        if oq and (oq.get('pass', 0) / max(1, oq.get('of', 1))) > b['require']['pass'] / b['require']['of']:
            out.append(f'{n} require')
        if list(o.get('seeds') or []) != list(b['seeds']):
            out.append(f'{n} seeds')
        if bk and not ok and oq:
            out.append(f'{n} known failure added')
        for x in LIMITS if bk and ok else ():
            lo, hi = (bk, ok) if x == 'min_pass' else (ok, bk)
            inf = 0 if x in ('min_pass', 'max_no_result') else float('inf')
            if hi.get(x, inf) > lo.get(x, inf):
                out.append(f'{n} {x}')
    return out


def stats(v):
    return {'n': len(v), 'min': min(v), 'median': statistics.median(v), 'max': max(v)} if v else None


def measure(run, base):
    for n, b in base['tests'].items():
        R = sorted((t for t in run['tests'] if t['name'] == n and t['kind'] != 'rerun'), key=lambda t: t['kind'])
        got = {t['kind']: t['verdict'] for t in R}
        if len(R) != len(b['seeds']) or any(str(t['seed']) not in [str(s) for s in b['seeds']] for t in R):
            raise Bad(f'{n}: the run has not the seeds of the baseline')
        m = {'commit': run['sha'], 'run': run['id'], 'n': len(R), 'pass': sum(v == 'pass' for v in got.values()), 'verdicts': got,
             'trials_passed': stats([t['k'] / t['n'] for t in R if t.get('n')]), 'game_sec': stats([t['sec'] for t in R if t.get('sec') is not None]),
             'wrong': stats([t['wrong'] for t in R if t.get('wrong') is not None]), 'containers_wrong': stats([t['cwrong'] for t in R if t.get('cwrong') is not None])}
        b['measured'] = {k: v for k, v in m.items() if v is not None}
    return base


def main(a):
    def load(f):
        with open(f) as h:
            return json.load(h)
    try:
        if a[:1] == ['judge'] and len(a) in (3, 4):
            old = None
            if len(a) == 4:
                try:
                    old = load(a[3])
                except (OSError, ValueError):
                    old = {}                                    # main has none yet: nothing to compare with
            out = judge(load(a[1]), load(a[2]), old)
        elif a[:1] == ['measure'] and len(a) == 3:
            out = measure(load(a[1]), load(a[2]))
        else:
            raise SystemExit(__doc__)
    except (Bad, OSError, ValueError, KeyError, TypeError, AttributeError) as e:
        print(f'judge: {type(e).__name__}: {e}', file=sys.stderr)
        return 2
    print(json.dumps(out, indent=1))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
