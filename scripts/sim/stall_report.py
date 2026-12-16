#!/usr/bin/env python3
"""Where a sweep build (BUILD_SWEEP=1) stood still, and what every bot did meanwhile.

  scripts/sim/stall_report.py LOG [--min-s 60] [--brief]

LOG: msbench-fixed.log, or the log of a run on a real server. A stretch is the time without a new cell from the first placement to the end of the
strokes (or of the log). The builder says its own stretches (`[no new cell]` lines, exact); in a log without them they come from the [progress]
lines, which are 15 to 60 game seconds apart: the script prints how far.
The job's lines carry no time. They get it from the [progress] lines around them (interpolated by line number) and, exactly, from the stroke lines.
A bot's time between two of its lines is charged to what the later one says. Last line: STALL longest_s= stretches= total_s= flat_s= resolution_s=.
"""
import argparse
import bisect
import collections
import re

ap = argparse.ArgumentParser()
ap.add_argument("log")
ap.add_argument("--min-s", type=float, default=60)
ap.add_argument("--flat", type=float, default=10, help="fewer new cells per game minute than this count as standing still, too (flat_s=)")
ap.add_argument("--brief", action="store_true", help="the totals only")
a = ap.parse_args()
lines = open(a.log, errors="replace").read().split("\n")
# the harness repeats the job's last lines when it ends
lines = [x for x in lines if not x.startswith("[log] ")]

# ---- the clock: (line, game s)
marks, placed, strokes = [], [], {}
for n, x in enumerate(lines):
    if x.startswith("[progress"):
        g = re.search(r" gameMs (\d+)", x)
        p = re.search(r'stats \{"placed":(\d+)', x)
        if g and p:
            t = int(g.group(1)) / 1000
            if not marks or t >= marks[-1][1]:
                marks.append((n, t))
                placed.append((t, int(p.group(1))))
ln = [m[0] for m in marks]


def at(n):
    i = bisect.bisect_left(ln, n)
    if not marks:
        return 0.0
    if i == 0:
        return marks[0][1]
    if i == len(marks):
        return marks[-1][1]
    (n0, t0), (n1, t1) = marks[i - 1], marks[i]
    return t0 + (t1 - t0) * (n - n0) / max(1, n1 - n0)


BOT = r"\b([A-Z][A-Za-z]*\d+[a-z]?)\b"
end = None
began = None
events = collections.defaultdict(list)  # bot -> (time, class)
exact = []
for n, x in enumerate(lines):
    if "sweep: the site is clear" in x:
        began = at(n)
    if "sweep: no stroke is left" in x or "sweep: the job is wrapping up" in x:
        end = at(n)
    m = re.search(r"\[no new cell\] (\d+) s, game (\d+) to (\d+) s", x)
    if m:
        exact.append((int(m.group(2)), int(m.group(3))))
    m = re.search(rf"sweep: {BOT} stroke (\d+) from -?\d+: (.*?) at -?\d+, (\d+) cells left; t (\d+) s: items ([\d.]+), way ([\d.]+), all ([\d.]+)", x)
    if m and began is not None:
        bot, sid, stop = m.group(1), m.group(2), m.group(3)
        t, items, way, run = float(m.group(5)), float(m.group(6)), float(m.group(7)), float(m.group(8))
        t0 = began + t
        e = events[bot]
        e.append((t0, "the rest, or waiting for a stroke"))
        e.append((t0 + items, "items for a stroke that then ran"))
        if stop.startswith("NoWay"):
            e.append((t0 + items + run, "no way to the lane"))
        elif stop == "Cancelled" and 19.5 < run - way < 20.6:
            e.append((t0 + items + run, "behind a body that does not run"))
        elif stop.startswith("Blocked"):
            e.append((t0 + items + run, "the lane is blocked or has no floor"))
        else:
            e.append((t0 + items + way, "way to the lane"))
            e.append((t0 + items + run, "running a stroke"))
        continue
    m = re.search(rf"sweep: {BOT} stroke \d+: (\d+) of (\d+) (\S+)", x)
    if m:
        kind = "shulker boxes never fit the pack" if m.group(4).endswith("shulker_box") else "items for a stroke: came back short"
        events[m.group(1)].append((at(n), kind))
        continue
    m = re.search(rf"job \S+: (?:\[kit\] |\[diag\] |sweep: )?{BOT}:? (.*)", x)
    if not m:
        continue
    w = m.group(2)
    for pat, kind in (
        (r"the pack is full", "leftovers of strokes put away in the middle of other work"),
        (r"supply trip for .*got \{\}", "a trip of the rest that brings nothing"),
        (r"supply trip for", "a trip of the rest"),
        (r"no way to", "no way to a cell of the rest"),
        (r"finds no way down|closed in|dug out of a closed", "closed in"),
        (r"(asks|<-) ", "hand-over between bots"),
        (r"not reached|not put away|no box at|no free cell", "kit: walk or box failed"),
    ):
        if re.search(pat, w):
            events[m.group(1)].append((at(n), kind))
            break

# ---- the stretches
first = next((t for t, p in placed if p > 0), None)
res = max([b[0] - c[0] for c, b in zip(placed, placed[1:])] or [0])
stop_at = end if end is not None else (placed[-1][0] if placed else 0)
gaps = []
if first is not None:
    t0 = p0 = None
    for t, p in placed:
        if t < first or t > stop_at:
            continue
        if p0 is None or p > p0:
            if t0 is not None:
                gaps.append((t0, t))
            t0, p0 = t, p
    if t0 is not None:
        gaps.append((t0, min(stop_at, placed[-1][0])))
    if exact:
        # one stretch is said more than once while it lasts
        best = {}
        for b, e in exact:
            best[b] = max(e, best.get(b, 0))
        gaps = sorted(best.items())
        res = 1
gaps = [g for g in gaps if g[1] - g[0] > a.min_s]
# nearly nothing: a few cells of the rest end a stretch, the crew stands still all the same
flat = []
for (t0, p0), (t1, p1) in zip(placed, placed[1:]):
    if first is None or t0 < first or t1 > stop_at or t1 <= t0 or (p1 - p0) * 60 / (t1 - t0) >= a.flat:
        continue
    if flat and flat[-1][1] == t0:
        flat[-1] = (flat[-1][0], t1)
    else:
        flat.append((t0, t1))
flat = [g for g in flat if g[1] - g[0] > a.min_s]


def shares(b, e):
    out = collections.Counter()
    for ev in events.values():
        ev = sorted(ev, key=lambda v: v[0])
        last = 0.0
        for t, k in ev:
            d = min(t, e) - max(last, b)
            if d > 0:
                out[k] += d
            last = max(last, t)
        if e > max(last, b):
            out["nothing said until the end of the stretch"] += e - max(last, b)
    return out


def show(c):
    tot = sum(c.values()) or 1
    for k, v in c.most_common():
        print(f"    {100 * v / tot:5.1f} %  {v:7.0f} bot-s  {k}")


total = collections.Counter()
for b, e in gaps:
    c = shares(b, e)
    total += c
    if not a.brief:
        print(f"stretch game {b:.0f} to {e:.0f} s = {e - b:.0f} s")
        show(c)
        for bot, ev in sorted(events.items()):
            seen = [f"{t:.0f}:{k}" for t, k in sorted(ev) if b < t <= e]
            print(f"    {bot}: " + ("; ".join(seen[:8]) or "nothing said") + (f"; and {len(seen) - 8} more" if len(seen) > 8 else ""))
        for x in lines:
            m = re.search(r"\[no new cell\] \d+ s, game (\d+) to (\d+) s: (.*)", x)
            if m and int(m.group(1)) == int(b):
                print("    says: " + m.group(3)[:600])
print(f"all stretches over {a.min_s:.0f} s without a new cell together:")
show(total)
both = collections.Counter()
for b, e in flat:
    both += shares(b, e)
print(f"all stretches over {a.min_s:.0f} s with fewer than {a.flat:.0f} new cells a minute: " + ", ".join(f"{b:.0f}-{e:.0f}" for b, e in flat))
show(both)
longest = max([e - b for b, e in gaps] or [0])
print(f"STALL longest_s={longest:.0f} stretches={len(gaps)} total_s={sum(e - b for b, e in gaps):.0f} flat_s={sum(e - b for b, e in flat):.0f} resolution_s={res:.0f}")
