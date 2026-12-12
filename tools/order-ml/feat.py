"""Pair features of the order ranker: the numpy port of `Hood::pair_features` in rust/aipbot/src/build/sequence/mlrank.rs.
Every feature is an integer; the Rust unit test `mlrank_python_scores_agree` compares the two on samples (features exactly, logits to 1e-3)."""
import json
import numpy as np

NK = 20
NF = 2 * NK + 35 + NK
NEAR = 4
KIND_NAMES = ["solid", "rail", "powered_rail", "det_rail", "piston", "sticky_piston", "observer", "hopper", "repeater", "comparator",
              "wire", "torch", "dropper", "lever_button", "redstone_block", "fluid", "partial", "gravity", "attached", "special"]
FV = np.array([[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0], [0, 0, 0]], dtype=np.int32)


class Hood:
    """One neighbourhood as the generator writes it: cells [x,y,z,kind,fac,sub,flags,nb,name], centre index, hard edges (a before b)."""

    def __init__(self, line):
        self.id = line["id"]
        self.tag = line["tag"]
        self.c = tuple(line["c"])
        self.pat = line["pat"]
        self.center = line["cen"]
        cells = line["cells"]
        self.n = len(cells)
        self.P = np.array([c[0:3] for c in cells], dtype=np.int32).reshape(-1, 3)
        self.kind = np.array([c[3] for c in cells], dtype=np.int32)
        self.fac = np.array([c[4] for c in cells], dtype=np.int32)
        self.sub = np.array([c[5] for c in cells], dtype=np.int32)
        self.flags = np.array([c[6] for c in cells], dtype=np.int32)
        self.nb = np.array([c[7] for c in cells], dtype=np.int32)
        self.names = [c[8] for c in cells]
        self.hard = [tuple(e) for e in line["hard"]]
        self.counts = np.bincount(self.kind, minlength=NK).astype(np.float32)
        self.cands = []  # candidate lines (k, b, sw, ok, f, w, o), in emission order
        self.plines = []  # pair lines (x, y, g, via): g 1 = x before y is the good order, 2 = no difference

    def cheb_matrix(self):
        return np.abs(self.P[:, None, :] - self.P[None, :, :]).max(-1)


def pair_features(h, ia, ib):
    """Features of "cell ia goes before cell ib", arrays ia, ib of cell indices -> (m, NF) float32."""
    ia = np.asarray(ia, dtype=np.int64)
    ib = np.asarray(ib, dtype=np.int64)
    m = len(ia)
    f = np.zeros((m, NF), dtype=np.float32)
    r = np.arange(m)
    f[r, h.kind[ia]] = 1
    f[r, NK + h.kind[ib]] = 1
    o = 2 * NK
    d = h.P[ib] - h.P[ia]
    f[:, o:o + 3] = d
    f[:, o + 3] = np.abs(d).max(1)
    f[:, o + 4] = np.abs(d).sum(1)
    va, vb = FV[h.fac[ia]], FV[h.fac[ib]]
    e = -d
    f[:, o + 5] = np.sign((va * d).sum(1))
    f[:, o + 6] = np.sign((vb * e).sum(1))
    fa, fb = h.fac[ia], h.fac[ib]
    f[:, o + 7] = (fa < 6) & (fa == fb)
    f[:, o + 8] = (fa < 6) & (fb < 6) & ((va * vb).sum(1) == -1)
    f[:, o + 9] = fa
    f[:, o + 10] = fb
    f[:, o + 11] = h.sub[ia]
    f[:, o + 12] = h.sub[ib]
    f[:, o + 13] = h.flags[ia]
    f[:, o + 14] = h.flags[ib]
    for k in range(6):
        f[:, o + 15 + k] = (h.nb[ia] >> k) & 1
        f[:, o + 21 + k] = (h.nb[ib] >> k) & 1
    cen = h.P[h.center]
    f[:, o + 27] = ia == h.center
    f[:, o + 28] = ib == h.center
    f[:, o + 29] = np.abs(h.P[ia] - cen).max(1)
    f[:, o + 30] = np.abs(h.P[ib] - cen).max(1)
    f[:, o + 31] = h.n
    f[:, o + 32] = (fa < 6) & (va == d).all(1)
    f[:, o + 33] = (fb < 6) & (vb == e).all(1)
    f[:, o + 34] = (d[:, 0] == 0) & (d[:, 2] == 0) & (d[:, 1] != 0)
    f[:, o + 35:o + 35 + NK] = h.counts[None, :]
    return f


def read_jsonl(path, want_cands=True):
    """Hoods with their candidate lines attached; a truncated last line is skipped."""
    hoods = []
    cur = None
    with open(path) as fh:
        for line in fh:
            try:
                d = json.loads(line)
            except ValueError:
                continue
            if d["t"] == "h":
                cur = Hood(d)
                hoods.append(cur)
            elif want_cands and cur is not None and d["h"] == cur.id:
                (cur.plines if d["t"] == "p" else cur.cands).append(d)
    return hoods


def order_pair_features(h, order):
    """Candidate-order features: for every adjacent pair of cells in a candidate order (steps are ints, < 1000 = place a cell), the pair
    features of (earlier, later): kind before kind, relative position, facings, neighbour masks ... -> (m, NF)."""
    cells = [s for s in order if isinstance(s, int) and s < 1000]
    if len(cells) < 2:
        return np.zeros((0, NF), dtype=np.float32)
    return pair_features(h, cells[:-1], cells[1:])
