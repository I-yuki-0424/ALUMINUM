#!/usr/bin/env python3
"""scripts/sim/sweep_wrong.py LOG: the server judge's wrong cells of a sweep run, split into cells of strokes and the rest (TASK-20261215-100).

LOG is the msbench-fixed.log of a run with BENCH_ENV="BUILD_SWEEP=1 BUILD_SWEEP_CELLS=1 JUDGE_ALL=1". The last line is
SWEEP-WRONG in_strokes=N wrong=W share=P% missing=M other_block=B rest=R rest_wrong=Q
"""
import collections
import re
import sys


def main():
    text = open(sys.argv[1], errors="replace").read()
    stroke = {}
    for m in re.finditer(r"sweep: cells (\d+) ([XZ]) (-?\d+) (-?\d+): ([-\d,]+)", text):
        i, axis, y, c = int(m[1]), m[2], int(m[3]), int(m[4])
        for a in map(int, m[5].split(",")):
            stroke[(a, y, c) if axis == "X" else (c, y, a)] = i
    judged = re.search(r"^\[judge\] all: (.*)$", text, re.M)
    if not stroke or not judged:
        sys.exit("no `sweep: cells` or no `[judge] all:` lines in the log")
    end = re.search(r"\[judge\] end: (\d+) right, (\d+) wrong of (\d+) non-air cells, (\d+) cells to stay empty", text)
    wrong = {tuple(map(int, w.rstrip("!").split(","))): w.endswith("!") for w in judged[1].split()}
    mine = {c: other for c, other in wrong.items() if c in stroke}
    by = collections.Counter(stroke[c] for c in mine)
    print("by stroke (id, cells):", by.most_common(20))
    lanes = collections.Counter((stroke[c], c[1], c[2]) for c in mine)
    print("by lane (stroke, y, z):", lanes.most_common(20))
    total, empty = int(end[3]), int(end[4])
    rest_wrong = int(end[2]) - len(mine)
    print(
        f"SWEEP-WRONG in_strokes={len(stroke)} wrong={len(mine)} share={100 * len(mine) / len(stroke):.2f}% "
        f"missing={sum(not v for v in mine.values())} other_block={sum(mine.values())} "
        f"rest={total - len(stroke)} rest_wrong={rest_wrong} must_be_empty={empty}"
    )


main()
