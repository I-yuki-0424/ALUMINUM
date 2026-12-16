#!/usr/bin/env python3
"""scripts/sim/bp_verdict.py RUNDIR   the verdict and failure class of one blueprint of the survey (scripts/sim/bpsurvey.sh; TASK-20261214-098,
docs/proposed/build-order/unit-bp-survey.md): ONE TSV line
  file blocks box bots state judged wrong contents game_min bpm dry_faults class evidence on log
from what the run left in RUNDIR: meta.json (file, blocks, box, bots, static exit, dry faults, on, log, msbench exit), static.txt (the Rust reader / static order),
line.txt (the MSBENCH line), err.txt, build.log (build_t.js's log: the server's judge of every cell, `[judge] stacks: right R/T`, `[left]` = the job's tasks left by why).
The verdict is the server's judge (cells and container stacks), never the builder's own `placed`.
Classes (first that holds):
  load_error      the Rust reader refused the file (static exit != 0 with a reader message)
  plan_fault      the static order or its dry build failed to run (static exit != 0 otherwise; a verify error or timeout with no build)
  unknown_item    the 1.21.1 server does not know an item of the blueprint (a newer version's block: the stock cannot be made), no judge line
  harness_error   no judge line (the run did not start, crashed, or the harness failed)
  timeout         the wall cap killed the run before the judge (msbench state capped, no judge line)
  built           the job finished, every cell right, every container stack right (slot, item, count, custom name)
  contents_wrong  the job ended by itself (finished or incomplete), every cell right, some container stacks wrong or missing
  then, from the dominant reason among the job's tasks left (`[left]`):
  out_of_stock    "missing_item" (the supply had none: the stock or the kit lacks it)
  unreachable     "no stance" (no place to stand within reach of the cell)
  pit_left        "left by the pit": clear / fill / seal cells of the site the pit stage gave up (rust/aipbot/src/build/job/stage.rs)
  unplaceable_state  "got <other block>", "refused", "orient", "no click": the block was tried and the world holds another state
  stall           tasks never tried ("place X: ?"): the job's order waited (state stalled)
  timeout         tasks never tried and the game time ran out (state time_up / below)
  and with no task left:
  circuit_fired   the job ended by itself, the wrong cells hold the wanted block in another state or a moving circuit's block (piston head, moving piston, air for a pushed block)
  wrong_cells     anything else wrong
"""
import json
import os
import re
import sys

R = sys.argv[1]


def rd(p):
    try:
        return open(os.path.join(R, p), errors='replace').read()
    except OSError:
        return ''


meta = json.loads(rd('meta.json') or '{}')
static, log, err = rd('static.txt'), rd('build.log'), rd('err.txt')
rline = next((l for l in rd('line.txt').splitlines() if l.startswith('MSBENCH ')), '')
kv = dict(x.split('=', 1) for x in rline.split()[1:] if '=' in x)
state = judged = wrong = contents = '-'
gmin, bpm = kv.get('game_min', '-'), kv.get('rate', '-')
cls, ev = None, ''
src = str(meta.get('static_rc', '0'))
dry = str(meta.get('dry', '-'))


def first(pat, s, g=1):
    m = re.search(pat, s, re.M)
    return m.group(g) if m else None


ENDED = ('finished', 'incomplete')     # the job ended by itself; incomplete = with cells parked or wrong, or containers wrong (never `built`)


def bucket(why):
    w = why.lower()
    if 'missing_item' in w or 'stock' in w: return 'out_of_stock'
    if 'left by the pit' in w: return 'pit_left'
    if 'no stance' in w or 'unreach' in w or 'no way' in w: return 'unreachable'
    if re.search(r'got minecraft:|refused|orient|no click|wrong state|unplace', w): return 'unplaceable_state'
    if re.search(r': \?( \(claimed\))?$', w): return 'untried'
    return 'other'


if src != '0':
    cls = 'load_error' if re.search(r'bad size|not a litematic|region |NBT|enclosing box|BlockStat|palette', static) else 'plan_fault'
    ev = (static.strip().splitlines() or ['static: exit ' + src])[-1]
elif dry in ('verify_error', 'verify_timeout') and not log:
    cls, ev = 'plan_fault', (rd('dry.txt').strip().splitlines() or ['verify failed'])[-1]
elif os.environ.get('NO_BUILD') == '1' and not log:
    cls, ev = 'dry_only', 'NO_BUILD=1'
else:
    trial = {}
    tl = first(r'^\[build_(?:t|ci)[^\]]*\] (?:PASS|FAIL) (.*)$', log)
    if tl and ' {"state"' in tl:
        try:
            trial = json.JSONDecoder().raw_decode(tl[tl.index(' {"state"') + 1:])[0]
        except ValueError:
            trial = {}
    early = first(r'^\[early\] state=(\w+)', log)
    state = early or trial.get('state') or kv.get('state', '-')
    if state == 'error' or not state: state = kv.get('state', state or '-')
    jm = re.search(r'^\[judge\] (\d+) cells checked; WRONG (\d+) (\{[^}]*\})', log, re.M)
    sm = re.search(r'^\[judge\] stacks: right (\d+)/(\d+) renamed (\d+)/(\d+)', log, re.M)
    if jm: judged, wrong = jm.group(1), jm.group(2)
    contents = f'{sm.group(1)}/{sm.group(2)}' if sm else ('0/0' if jm else '-')
    crash = first(r'^(\[work\] error.*|.*panicked at.*|.*bot host exited.*)$', log)
    if re.search(r'OOMErrorHandler|heap out of memory', log): crash = 'node out of memory in build_t.js (the harness: Target / judge of the whole box)'
    leftj = first(r'^\[left\] \d+ tasks: (\{.*\})$', log)
    try:
        left = json.loads(leftj) if leftj else {}
    except ValueError:
        left = {}
    unknown = first(r"(Unknown item '[^']*')", log + err)
    if not jm and unknown:
        cls, ev = 'unknown_item', unknown + ' (the stock setup: rcon item replace)'
    elif not jm:
        cls = 'timeout' if kv.get('state') == 'capped' and not crash else 'harness_error'
        ev = crash or (err.strip().splitlines() or ['no judge line'])[-1]
        if cls == 'timeout': ev = f'wall cap {meta.get("cap", "?")} min hit at game_min {gmin}; ' + ev
    else:
        c_ok = not sm or sm.group(1) == sm.group(2)
        if state == 'finished' and wrong == '0' and c_ok:
            cls, ev = 'built', f'judge: {judged} cells right, stacks {contents}'
        elif state in ENDED and wrong == '0' and not c_ok:
            cls = 'contents_wrong'
            ev = f'stacks {contents} (renamed {sm.group(3)}/{sm.group(4)}); e.g. ' + (first(r'^  stack (.*)$', log) or '')
        else:
            by = {}
            for why, n in left.items():
                b = bucket(why); by[b] = by.get(b, 0) + int(n)
            wby = jm.group(3)
            wh = trial.get('wrongHas')
            if wh is None:      # the trial line is long (history): its wrongHas alone
                try: wh = json.loads(first(r'"wrongHas":(\{[^{}]*\})', log) or '{}')
                except ValueError: wh = {}
            top = sorted(by.items(), key=lambda kv_: -kv_[1])
            dom = next((b for b, _ in top if b in ('out_of_stock', 'unreachable', 'unplaceable_state', 'pit_left')), None)
            if dom and by[dom] * 4 >= sum(by.values()):     # a real refusal of at least a quarter of what is left wins over "never tried"
                cls = dom
            elif by.get('untried') or by.get('other'):
                cls = 'timeout' if state in ('time_up', 'done', 'below', 'capped') else 'stall'
            elif state in ENDED:
                # moved by the circuit: the wanted block in another state, a piston's moving part, or blocks shifted (a wanted block found in another wrong cell)
                pairs = [(k.split(' <- ')[0].replace('minecraft:', ''), (k.split(' <- ') + [''])[1].replace('minecraft:', ''), n) for k, n in wh.items()]
                wants, hass = {w for w, _, _ in pairs}, {h for _, h, _ in pairs}
                moved = sum(n for w, h, n in pairs if h == w or h in ('piston_head', 'moving_piston') or (h != 'air' and h in wants) or (h == 'air' and w in hass))
                cls = 'circuit_fired' if wh and moved * 2 >= sum(wh.values()) else 'wrong_cells'
            else:
                cls = 'timeout' if state in ('time_up', 'done', 'below', 'capped') else 'stall'
            topw = ', '.join(f'{k} {v}' for k, v in sorted(wh.items(), key=lambda x: -x[1])[:3]) or wby[:80]
            topl = ', '.join(f'{k} {v}' for k, v in sorted(left.items(), key=lambda x: -x[1])[:2])
            ev = f'state={state} wrong={wrong} [{topw}] left [{topl}]'
ev = re.sub(r'\s+', ' ', ev).replace('\t', ' ')[:300]
print('\t'.join(str(x) for x in [meta.get('file', '?'), meta.get('blocks', '-'), meta.get('box', '-') or '-', meta.get('bots', '-'), state, judged, wrong, contents,
                                 gmin, bpm, dry, cls, ev, meta.get('on', '-'), meta.get('log', '') or '-']))
