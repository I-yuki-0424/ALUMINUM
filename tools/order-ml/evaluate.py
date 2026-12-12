"""End metric: success rate of the FIRST candidate on held-out neighbourhoods, ordered by the model / at random / by the hand rules.
  evaluate.py RESULT_DIR TAG [TAG...]     reads RESULT_DIR/holdout-TAG.jsonl (train.py) and RESULT_DIR/eval-TAG.jsonl (aipbot sequence mlrank-eval)
Sets: solvable = some order passed in generation; contested = solvable and some random order failed there."""
import sys
import json
from math import comb
from common import fmt


def sign_p(b, c):
    """Two-sided exact sign test of the discordant counts."""
    n = b + c
    if n == 0:
        return 1.0
    k = min(b, c)
    return min(1.0, 2 * sum(comb(n, i) for i in range(k + 1)) / 2 ** n)


def main():
    d = sys.argv[1]
    rows = []
    for tag in sys.argv[2:]:
        hold = [json.loads(l) for l in open(f"{d}/holdout-{tag}.jsonl")]
        res = [json.loads(l) for l in open(f"{d}/eval-{tag}.jsonl")]
        assert len(hold) == len(res), (len(hold), len(res))
        for h, r in zip(hold, res):
            assert h["c"] == r["c"]
            rows.append((tag, h["contested"], r))
    out = {}
    for name, sel in (("solvable", lambda r: True), ("contested", lambda r: r[1])):
        rs = [r[2] for r in rows if sel(r)]
        n = len(rs)
        m = sum(r["model"] for r in rs)
        h = sum(r["hand"] for r in rs)
        r1 = sum(r["rand"][0] for r in rs)
        rall = sum(sum(r["rand"]) for r in rs)
        nall = sum(len(r["rand"]) for r in rs)
        mh = sum(1 for r in rs if r["model"] and not r["hand"])
        hm = sum(1 for r in rs if r["hand"] and not r["model"])
        mr = sum(1 for r in rs if r["model"] and not r["rand"][0])
        rm = sum(1 for r in rs if r["rand"][0] and not r["model"])
        atk = lambda key, k: sum(any(r[key][:k]) for r in rs)
        ks = {f"model_sampled_best_of_{k}": fmt(atk("model_k", k), n) for k in (1, 4, 8)}
        ks.update({f"random_best_of_{k}": fmt(atk("rand", k), n) for k in (1, 4, 8)})
        hf = [r for r in rs if not r["hand"]]
        ks["hand_or_model_sampled_best_of_8"] = fmt(sum(1 for r in rs if r["hand"] or any(r["model_k"][:8])), n)
        ks["where_hand_fails"] = f"{len(hf)} hoods; model greedy passes {sum(r['model'] for r in hf)}, model best_of_8 passes {sum(any(r['model_k'][:8]) for r in hf)}, random best_of_8 passes {sum(any(r['rand'][:8]) for r in hf)}"
        out[name] = {**ks, "hoods": n, "model": fmt(m, n), "hand": fmt(h, n), "random_first": fmt(r1, n), "random_all": fmt(rall, nall),
                     "model_ok_hand_fail": mh, "hand_ok_model_fail": hm, "p_model_vs_hand": round(sign_p(mh, hm), 4),
                     "model_ok_rand_fail": mr, "rand_ok_model_fail": rm, "p_model_vs_random": round(sign_p(mr, rm), 4)}
    print(json.dumps(out, indent=1))
    json.dump(out, open(f"{d}/end-metric.json", "w"), indent=1)


if __name__ == "__main__":
    main()
