import math
import hashlib
import numpy as np
from feat import pair_features


def wilson(k, n, z=1.96):
    if n == 0:
        return (0.0, 0.0, 1.0)
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return (p, max(0.0, c - h), min(1.0, c + h))


def fmt(k, n):
    p, lo, hi = wilson(k, n)
    return f"{100 * p:.1f}% [{100 * lo:.1f}, {100 * hi:.1f}] (n={n})"


def region(h, size=24):
    size = 8 if h.tag == "ci" else size  # CI-build is 16 x 56 x 15
    x, y, z = h.c
    return (h.tag, x // size, y // size, z // size)


def fold(h, k=5):
    return int(hashlib.md5(repr(region(h)).encode()).hexdigest(), 16) % k


def split(hoods, test_fold=0, k=5):
    """Train / test hoods by spatial region (24-cube); test hoods whose box overlaps a train hood's (centres within 4) or whose pattern
    occurs in train are dropped: no leakage by overlap or duplication."""
    train = [h for h in hoods if fold(h, k) != test_fold]
    test = [h for h in hoods if fold(h, k) == test_fold]
    pats = {h.pat for h in train}
    cells = {}
    for h in train:
        cells.setdefault((h.tag, h.c[0] // 8, h.c[1] // 8, h.c[2] // 8), []).append(h.c)
    keep = []
    dropped = 0
    for h in test:
        bad = h.pat in pats
        if not bad:
            gx, gy, gz = (v // 8 for v in h.c)
            for dx in (-1, 0, 1):
                for dy in (-1, 0, 1):
                    for dz in (-1, 0, 1):
                        for c in cells.get((h.tag, gx + dx, gy + dy, gz + dz), ()):
                            if max(abs(c[0] - h.c[0]), abs(c[1] - h.c[1]), abs(c[2] - h.c[2])) <= 4:
                                bad = True
        if bad:
            dropped += 1
        else:
            keep.append(h)
    return train, keep, dropped


def pair_rows(hoods, ties=False):
    """X (rows: x-before-y and its mirror), y (1 = a before b is the good order), hood index, row kind (0 decisive)."""
    xs, ys, hi = [], [], []
    for i, h in enumerate(hoods):
        seen = set()
        for p in h.plines:
            if p["g"] != 1 and not ties:
                continue
            key = (p["x"], p["y"])
            if key in seen or (key[1], key[0]) in seen:
                continue
            seen.add(key)
            a = np.array([p["x"], p["y"]])
            b = np.array([p["y"], p["x"]])
            xs.append(pair_features(h, a, b))
            lab = 1.0 if p["g"] == 1 else 0.5
            ys.append(np.array([lab, 1.0 - lab if p["g"] == 1 else 0.5], dtype=np.float32))
            hi.append(np.array([i, i]))
    if not xs:
        return np.zeros((0, 0), np.float32), np.zeros(0, np.float32), np.zeros(0, np.int64)
    return np.concatenate(xs), np.concatenate(ys), np.concatenate(hi)
