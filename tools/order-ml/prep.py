"""Pair labels and hood statistics from the generator's lines (see mlrank.rs `make_hood` for how they are made):
a decisive pair (g=1) is two neighbouring steps whose swap flips the dry build's verdict and nothing else differs; g=2 = swap, no flip.
A hood is solvable when some order passed (faults = 0), contested when also some random order failed.
usage: prep.py OUT.pkl IN.jsonl [IN2.jsonl ...]"""
import sys
import pickle
from feat import read_jsonl


def annotate(h):
    rs = [c for c in h.cands if c["k"] in ("r", "s", "h")]
    h.solvable = any(c["ok"] for c in rs)
    r = [c for c in h.cands if c["k"] == "r"]
    h.contested = h.solvable and any(not c["ok"] for c in r)
    return h


def main():
    out = sys.argv[1]
    hoods = []
    for p in sys.argv[2:]:
        hoods += [annotate(h) for h in read_jsonl(p)]
    st = {"hoods": len(hoods), "solvable": sum(h.solvable for h in hoods), "contested": sum(h.contested for h in hoods),
          "cands": sum(len(h.cands) for h in hoods),
          "pairs_decisive": sum(1 for h in hoods for p in h.plines if p["g"] == 1),
          "pairs_tie": sum(1 for h in hoods for p in h.plines if p["g"] == 2)}
    print(st)
    with open(out, "wb") as fh:
        pickle.dump(hoods, fh, protocol=4)


if __name__ == "__main__":
    main()
