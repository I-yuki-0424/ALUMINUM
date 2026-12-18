#!/usr/bin/env python3
"""Counts the mover's failed searches of one run by cause (TASK-20261218-102, docs/proposed/sim-real/unit-102-paths.md).

The bot host writes one `[path] <bot> cause=<a-f> purpose=<p> why=<w> nodes=<n> from=x,y,z to=x,y,z temps=<t> ...` line per failed search
(rust/aipbot/src/build/mover/moves.rs `path_line`). Causes: a = a cell in a chunk the bot has not loaded, b = node or time limit, c = shut in
without temporary blocks, d = walled in by cells it may not break or build through, e = the goal cannot be met, f = the view disagrees with
the body. With PATH_PROBE=1 a line also says which lifted limit finds a way (`probe=`).

Usage: path_report.py [--fail-on-unexplained] [--legacy] RUN...
  RUN  a log file, or a run folder: every *.log, stdout and err under it is read, and a `msbench-pc: result in DIR` /
       `msbench: log FILE` line in them is followed.
  --legacy  also classify `no plan (...)` messages of runs without `[path]` lines from their text alone (b, c; `d|a` cannot be told apart).
  --fail-on-unexplained  exit 1 when no log of the bot host is found, when the log has `no plan (` messages but no `[path]` line, or when a `[path]` line
       has no cause or one outside a-f.
"""
import collections
import os
import re
import sys

CAUSES = {
    'a': 'chunk not loaded',
    'b': 'node/time limit',
    'c': 'shut in, no temporary blocks',
    'd': 'walled in (may not break or build)',
    'e': 'goal impossible',
    'f': 'view disagrees with body',
}
PATH = re.compile(r'\[path\] (\S+) (.*)')
KV = re.compile(r'(\w+)=(\S*)')
MSG = re.compile(r'no plan \((nodes|no more cells|time), (\d+) cells from (-?\d+,-?\d+,-?\d+)[^;]*; (\d+(?:\.\d+)?) (\S+);')


def logs_of(arg, seen):
    out = []
    if os.path.isfile(arg):
        cands = [arg]
    elif os.path.isdir(arg):
        cands = []
        for d, _, fs in os.walk(arg):
            for f in fs:
                if f.endswith('.log') or f in ('stdout', 'err', 'out'):
                    cands.append(os.path.join(d, f))
    else:
        return out
    for p in sorted(cands):
        rp = os.path.realpath(p)
        if rp in seen:
            continue
        seen.add(rp)
        out.append(p)
        try:
            with open(p, errors='replace') as fh:
                head = fh.read(1 << 16)
                fh.seek(max(0, os.path.getsize(p) - (1 << 16)))
                tail = fh.read()
        except OSError:
            continue
        for m in re.finditer(r'^msbench-pc: result in (\S+)|^msbench: log (\S+)', head + '\n' + tail, re.M):
            out += logs_of(m.group(1) or m.group(2), seen)
    return out


def main(argv):
    fail = '--fail-on-unexplained' in argv
    legacy = '--legacy' in argv
    runs = [a for a in argv if not a.startswith('--')]
    if not runs:
        print(__doc__)
        return 2
    bad = 0
    for run in runs:
        files = logs_of(run, set())
        causes = collections.Counter()
        by_purpose = collections.Counter()
        pockets = collections.Counter()
        probes = collections.Counter()
        unexplained = []
        msgs = 0
        legacy_c = collections.Counter()
        npath = 0
        host = 0
        reserve = collections.Counter()
        for p in files:
            with open(p, errors='replace') as fh:
                for line in fh:
                    if '[aipbot]' in line:
                        host += 1
                    m = PATH.search(line)
                    if m:
                        npath += 1
                        kv = dict(KV.findall(m.group(2)))
                        c = kv.get('cause', '')
                        if c not in CAUSES:
                            unexplained.append(line.strip()[:300])
                            c = '?'
                        causes[c] += 1
                        by_purpose[(c, kv.get('purpose', '?'))] += 1
                        try:
                            if float(kv.get('carried', '0')) > float(kv.get('temps', '0')):
                                reserve[c] += 1
                        except ValueError:
                            pass
                        pockets[(c, m.group(1), kv.get('from', '?'))] += 1
                        if 'probe' in kv and kv['probe'] != 'seen':
                            probes[(c, re.sub(r':\d+$', '', kv['probe']).split(':none')[0] + (':none' if ':none' in kv['probe'] else ''))] += 1
                        continue
                    if 'no plan (' in line:
                        msgs += 1
                        if legacy:
                            mm = MSG.search(line)
                            if mm:
                                why, temps = mm.group(1), float(mm.group(4))
                                lc = 'b' if why in ('nodes', 'time') else ('c' if temps <= 0 else 'd|a')
                                legacy_c[lc] += 1
        print(f'== {run}')
        print(f'logs: {len(files)}; [path] lines: {npath}; "no plan (" messages of callers: {msgs}')
        if npath:
            print('| cause | meaning | searches | distinct bot+start |')
            print('| :-- | :-- | --: | --: |')
            for c in sorted(causes):
                d = sum(1 for k in pockets if k[0] == c)
                print(f'| {c} | {CAUSES.get(c, "unexplained")} | {causes[c]} | {d} |')
            print('purpose per cause: ' + ', '.join(f'{c}/{p} {n}' for (c, p), n in sorted(by_purpose.items())))
            if reserve:
                print('of them with blocks kept back for the way down (carried > temps): ' + ', '.join(f'{c} {n}' for c, n in sorted(reserve.items())))
            top = pockets.most_common(5)
            print('largest bot+start: ' + '; '.join(f'{c} {b} {f} x{n}' for (c, b, f), n in top))
            if probes:
                print('probes (first lifted limit that finds a way): ' + ', '.join(f'{c}:{p} {n}' for (c, p), n in sorted(probes.items())))
        if legacy and legacy_c:
            print('legacy, from the messages (repeats included): ' + ', '.join(f'{c} {n}' for c, n in sorted(legacy_c.items())))
        if fail:
            if not files or not host:
                print('UNEXPLAINED: no log of the bot host found')
                bad += 1
            elif msgs and not npath:
                print('UNEXPLAINED: "no plan (" messages and no [path] line (a run without the trace)')
                bad += 1
            elif unexplained:
                print(f'UNEXPLAINED: {len(unexplained)} [path] lines without a cause, first: {unexplained[0]}')
                bad += 1
            else:
                print('every failed search has a cause')
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
