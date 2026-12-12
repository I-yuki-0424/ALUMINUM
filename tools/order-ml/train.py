"""Train the pairwise precedence ranker on the pair rows of prep.py; report holdout numbers; export the better model.
  train.py DATA.pkl OUTDIR          5 spatial folds, holdout numbers, controls, export of the better model
  train.py --public DATA.pkl OUTDIR  one model on all rows of a small public pickle (the repo model), no holdout
Models: xgboost trees (device cuda hist by default), lightgbm trees (CPU only, comparison), a small MLP (torch, GPU when there is one). Holdout by spatial region (common.split).
Negative control: the same training with the labels shuffled must give chance on the holdout."""
import os
import sys
import json
import pickle
import time
import numpy as np
from common import split, pair_rows, wilson, fmt
from feat import NF


def device():
    """GPU by default (owner 2026-12-12: training on the PC's RTX 3060 Ti, not the CPU); ORDERML_DEVICE=cpu forces the CPU for the comparison run."""
    d = os.environ.get("ORDERML_DEVICE", "")
    if d:
        return d
    try:
        import torch
        return "cuda" if torch.cuda.is_available() else "cpu"
    except ImportError:
        return "cpu"


def logit(p):
    p = min(max(p, 1e-6), 1 - 1e-6)
    return float(np.log(p / (1 - p)))


def acc(model_p, X, y, hi):
    """Holdout accuracy over decisive pairs: row i is the good order (y=1) -> predicted > 0.5; plus the antisymmetric version
    p(a,b) vs p(b,a) (rows come in mirrored couples)."""
    p = model_p(X)
    good = (y == 1)
    k1 = int(((p > 0.5) & good).sum()), int(good.sum())
    pa, pb = p[0::2], p[1::2]
    ya = y[0::2]
    # a tie p(a,b) == p(b,a) counts half (a constant model must score chance, not zero)
    ksym = float((((pa > pb) & (ya == 1)) | ((pa < pb) & (ya == 0))).sum() + 0.5 * (pa == pb).sum()), len(ya)
    return k1, ksym


FIT_SECONDS = {}


def timed(name, fn, *a):
    """Wall seconds of each model's fit, summed over the folds (printed at the end: the GPU / CPU comparison)."""
    t = time.time()
    r = fn(*a)
    if name == "mlp" and device() == "cuda":
        import torch
        torch.cuda.synchronize()
    FIT_SECONDS[name] = FIT_SECONDS.get(name, 0.0) + time.time() - t
    return r


def fit_xgb(X, y, Xv, yv, seed=0, n=600, depth=6, lr=0.05):
    import xgboost as xgb
    m = xgb.XGBClassifier(n_estimators=n, max_depth=depth, learning_rate=lr, subsample=0.8, colsample_bytree=0.8, tree_method="hist", device=device(),
                          n_jobs=4, random_state=seed, early_stopping_rounds=40, eval_metric="logloss", min_child_weight=2)
    m.fit(X, y, eval_set=[(Xv, yv)], verbose=False)
    return m


def fit_lgb(X, y, Xv, yv, seed=0):
    import lightgbm as lgb
    m = lgb.LGBMClassifier(n_estimators=600, learning_rate=0.05, num_leaves=48, subsample=0.8, subsample_freq=1, colsample_bytree=0.8,
                           n_jobs=4, random_state=seed, verbose=-1, min_child_samples=5)
    m.fit(X, y, eval_set=[(Xv, yv)], callbacks=[lgb.early_stopping(40, verbose=False)])
    return m


class MLP:
    def __init__(self, seed=0, hidden=128, layers=3, epochs=120, lr=2e-3, wd=1e-4):
        import torch
        self.torch = torch
        torch.manual_seed(seed)
        self.dev = device()
        self.h, self.L, self.epochs, self.lr, self.wd = hidden, layers, epochs, lr, wd

    def net(self):
        t = self.torch.nn
        mods, d = [], NF
        for _ in range(self.L):
            mods += [t.Linear(d, self.h), t.ReLU()]
            d = self.h
        mods.append(t.Linear(d, 1))
        return t.Sequential(*mods)

    def fit(self, X, y, Xv, yv):
        torch = self.torch
        self.mean = X.mean(0)
        self.std = X.std(0) + 1e-6
        f = lambda a: torch.tensor((a - self.mean) / self.std, dtype=torch.float32, device=self.dev)
        Xt, yt, Xvt, yvt = f(X), torch.tensor(y, dtype=torch.float32, device=self.dev), f(Xv), torch.tensor(yv, dtype=torch.float32, device=self.dev)
        self.m = self.net().to(self.dev)
        opt = torch.optim.AdamW(self.m.parameters(), lr=self.lr, weight_decay=self.wd)
        loss = torch.nn.BCEWithLogitsLoss()
        best, bs, bad = 1e9, None, 0
        n = len(Xt)
        for ep in range(self.epochs):
            perm = torch.randperm(n, device=self.dev)
            self.m.train()
            for i in range(0, n, 512):
                idx = perm[i:i + 512]
                opt.zero_grad()
                l = loss(self.m(Xt[idx]).squeeze(1), yt[idx])
                l.backward()
                opt.step()
            self.m.eval()
            with torch.no_grad():
                vl = float(loss(self.m(Xvt).squeeze(1), yvt))
            if vl < best - 1e-4:
                best, bad = vl, 0
                bs = {k: v.clone() for k, v in self.m.state_dict().items()}
            else:
                bad += 1
                if bad >= 12:
                    break
        self.m.load_state_dict(bs)
        return self

    def logit(self, X):
        torch = self.torch
        with torch.no_grad():
            self.m.eval()
            x = torch.tensor((X - self.mean) / self.std, dtype=torch.float32, device=self.dev)
            return self.m(x).squeeze(1).cpu().numpy()

    def predict(self, X):
        return 1 / (1 + np.exp(-self.logit(X)))


def export_xgb(m, path, Xcheck):
    bst = m.get_booster()
    cfg = json.loads(bst.save_config())
    bs = cfg["learner"]["learner_model_param"]["base_score"]
    bs = float(str(bs).strip("[]"))
    base = logit(bs)
    trees = []
    for t in bst.get_dump(dump_format="json"):
        root = json.loads(t)
        f, th, l, r, v = [], [], [], [], []

        def walk(n):
            i = len(f)
            f.append(-1); th.append(0.0); l.append(0); r.append(0); v.append(0.0)
            if "leaf" in n:
                v[i] = n["leaf"]
            else:
                f[i] = int(n["split"][1:])
                th[i] = n["split_condition"]
                ch = {c["nodeid"]: c for c in n["children"]}
                l[i] = walk(ch[n["yes"]])
                r[i] = walk(ch[n["no"]])
            return i
        walk(root)
        trees.append({"f": f, "t": th, "l": l, "r": r, "v": v})
    out = {"type": "gbt", "nf": NF, "base": base, "trees": trees}
    json.dump(out, open(path, "w"))
    # check: sum of leaves + base = margin
    marg = bst.inplace_predict(Xcheck, predict_type="margin") if hasattr(bst, "inplace_predict") else None
    return out, marg


def export_mlp(mlp, path):
    layers = []
    lin = [m for m in mlp.m if hasattr(m, "weight")]
    for m in lin:
        layers.append({"w": m.weight.detach().cpu().numpy().tolist(), "b": m.bias.detach().cpu().numpy().tolist()})
    out = {"type": "mlp", "nf": NF, "mean": mlp.mean.tolist(), "std": mlp.std.tolist(), "layers": layers}
    json.dump(out, open(path, "w"))
    return out


def decisive(hs):
    """(hood, x, y): x before y is the good order, once per pair."""
    for h in hs:
        seen = set()
        for p in h.plines:
            if p["g"] == 1 and (p["x"], p["y"]) not in seen and (p["y"], p["x"]) not in seen:
                seen.add((p["x"], p["y"]))
                yield h, p["x"], p["y"]


def run_fold(hoods, f, keep_models=False):
    """Train on the folds but f (and its validation fold), test on fold f. Returns counts per model (k, n) and the models of fold 0."""
    from common import fold
    train, test, dropped = split(hoods, f)
    vf = (f + 1) % 5
    vh = [h for h in train if fold(h, 5) == vf]
    th = [h for h in train if fold(h, 5) != vf]
    X, y, _ = pair_rows(th)
    Xv, yv, _ = pair_rows(vh)
    Xt, yt, hit = pair_rows(test)
    info = {"fold": f, "train_hoods": len(th), "valid_hoods": len(vh), "test_hoods": len(test), "dropped": dropped, "train_rows": len(X), "test_pairs": len(Xt) // 2}
    if len(X) < 50 or len(Xv) < 10 or len(Xt) < 2:
        return info, {}, None
    models = {"xgb": timed("xgb", fit_xgb, X, y, Xv, yv), "lgb": timed("lgb", fit_lgb, X, y, Xv, yv)}
    mlp = timed("mlp", lambda *a: MLP().fit(*a), X, y, Xv, yv)
    pred = {"xgb": lambda a: models["xgb"].predict_proba(a)[:, 1], "lgb": lambda a: models["lgb"].predict_proba(a)[:, 1], "mlp": mlp.predict}
    cnt = {}
    for name, p in pred.items():
        k1, ks = acc(p, Xt, yt, hit)
        cnt[name] = ks  # antisymmetric: p(a,b) against p(b,a)
    k = n = 0
    for h, x, yy in decisive(test):
        hc = next((c for c in h.cands if c["k"] == "h"), None)
        pos = {v: i for i, v in enumerate(hc["o"]) if isinstance(v, int) and v < 1000} if hc else {}
        if x in pos and yy in pos:
            n += 1
            k += pos[x] < pos[yy]
    cnt["hand_rules"] = (k, n)
    tab = {}
    for h, x, yy in decisive(th):
        key = (int(h.kind[x]), int(h.kind[yy]))
        tab[key] = tab.get(key, 0) + 1
    k = n = 0
    for h, x, yy in decisive(test):
        a, b = tab.get((int(h.kind[x]), int(h.kind[yy])), 0), tab.get((int(h.kind[yy]), int(h.kind[x])), 0)
        n += 1
        k += 1.0 if a > b else (0.5 if a == b else 0.0)
    cnt["kind_lookup"] = (k, n)
    # negative control: labels of the training pairs shuffled (couples keep their antisymmetry)
    rng = np.random.default_rng(f)
    flip = rng.random(len(X) // 2) < 0.5
    ys = y.copy()
    for i in np.nonzero(flip)[0]:
        ys[2 * i], ys[2 * i + 1] = ys[2 * i + 1], ys[2 * i]
    flipv = rng.random(len(Xv) // 2) < 0.5  # the validation labels too: early stopping must not see the truth
    yvs = yv.copy()
    for i in np.nonzero(flipv)[0]:
        yvs[2 * i], yvs[2 * i + 1] = yvs[2 * i + 1], yvs[2 * i]
    ctrl = fit_xgb(X, ys, Xv, yvs)
    cnt["control_shuffled_xgb"] = acc(lambda a: ctrl.predict_proba(a)[:, 1], Xt, yt, hit)[1]
    keep = {"models": models, "mlp": mlp, "test": test, "Xt": Xt} if keep_models else None
    return info, cnt, keep


def write_agree(path, hoods, predict_logit):
    """100 (hood, a, b) samples of the CI-build neighbourhoods: features and the framework's own logit (mlrank_python_scores_agree)."""
    from feat import pair_features
    ci = [h for h in hoods if h.tag == "ci" and h.n >= 2]
    rs = np.random.default_rng(5)
    with open(path, "w") as fh:
        for _ in range(100):
            h = ci[rs.integers(len(ci))]
            a = int(rs.integers(h.n))
            b = int((a + 1 + rs.integers(h.n - 1)) % h.n)
            fv = pair_features(h, [a], [b])
            fh.write(json.dumps({"c": list(h.c), "a": a, "b": b, "f": fv[0].tolist(), "logit": float(predict_logit(fv)[0])}) + "\n")


def public_main(data, outdir):
    """The model that may live in the repo: trained on ALL pairs of the pickle (the public CI-build fixture + its synthetic proposals; the
    validation hoods for early stopping are one spatial fold), no holdout (too little data for one: the accuracy numbers come from the
    5-fold run on the full data, see unit-order-ml.md). Writes model.json (xgboost trees), agree.txt, public.json."""
    import xgboost as xgb
    from common import fold
    hoods = pickle.load(open(data, "rb"))
    os.makedirs(outdir, exist_ok=True)
    vh = [h for h in hoods if fold(h, 5) == 0]
    th = [h for h in hoods if fold(h, 5) != 0]
    X, y, _ = pair_rows(th)
    Xv, yv, _ = pair_rows(vh)
    t = time.time()
    m = fit_xgb(X, y, Xv, yv)
    sec = time.time() - t
    export_xgb(m, f"{outdir}/model.json", X[:100])
    write_agree(f"{outdir}/agree.txt", hoods, lambda fv: m.get_booster().predict(xgb.DMatrix(fv), output_margin=True))
    res = {"tags": sorted({h.tag for h in hoods}), "hoods": len(hoods), "train_rows": len(X), "valid_rows": len(Xv), "trees": m.get_booster().num_boosted_rounds(),
           "device": device(), "fit_seconds": round(sec, 1), "valid_acc": fmt(*acc(lambda a: m.predict_proba(a)[:, 1], Xv, yv, None)[1])}
    json.dump(res, open(f"{outdir}/public.json", "w"), indent=1)
    print(json.dumps(res))


def main():
    if sys.argv[1] == "--public":
        return public_main(sys.argv[2], sys.argv[3])
    data, outdir = sys.argv[1], sys.argv[2]
    hoods = pickle.load(open(data, "rb"))
    os.makedirs(outdir, exist_ok=True)
    res = {"hoods": len(hoods), "folds": [], "pooled": {}}
    pooled = {}
    keep0 = None
    for f in range(5):
        t = time.time()
        info, cnt, keep = run_fold(hoods, f, keep_models=(f == 0))
        print(f"fold {f} ({time.time() - t:.0f} s):", info, {k: (round(v[0], 1), v[1]) for k, v in cnt.items()})
        res["folds"].append(info)
        for k, v in cnt.items():
            a = pooled.get(k, (0, 0))
            pooled[k] = (a[0] + v[0], a[1] + v[1])
        if f == 0:
            keep0 = keep
    res["pooled"] = {k: fmt(*v) for k, v in pooled.items()}
    res["device"] = device()
    res["fit_seconds"] = {k: round(v, 1) for k, v in FIT_SECONDS.items()}
    print("device", device(), "fit seconds summed over the folds:", res["fit_seconds"])
    print("POOLED holdout accuracy over the decisive pairs of 5 spatial folds:")
    for k, v in res["pooled"].items():
        print("  ", k, v)
    if keep0 is None:
        print("fold 0 had too little data to export")
        json.dump(res, open(f"{outdir}/result.json", "w"), indent=1)
        return
    models, mlp, test, Xt = keep0["models"], keep0["mlp"], keep0["test"], keep0["Xt"]
    # which to export: the better pooled accuracy (mlp / xgb; lightgbm only compared)
    cand = {k: pooled[k][0] / max(1, pooled[k][1]) for k in ("xgb", "mlp")}
    best = max(cand, key=cand.get)
    res["exported"] = best
    if best == "mlp":
        export_mlp(mlp, f"{outdir}/model.json")
    else:
        export_xgb(models["xgb"], f"{outdir}/model.json", Xt[:100])
    export_mlp(mlp, f"{outdir}/model-mlp.json")
    export_xgb(models["xgb"], f"{outdir}/model-xgb.json", Xt[:100])
    # the cross-check vectors for rust/aipbot (`mlrank_python_scores_agree`): 100 pairs of CI-build hoods, features and the framework's
    # own logit of the exported model
    import xgboost as xgb
    write_agree(f"{outdir}/agree.txt", hoods, (lambda fv: mlp.logit(fv)) if best == "mlp" else (lambda fv: models["xgb"].get_booster().predict(xgb.DMatrix(fv), output_margin=True)))
    json.dump(res, open(f"{outdir}/result.json", "w"), indent=1)
    # holdout hoods (fold 0) for mlrank-eval, per blueprint
    for tag in sorted({h.tag for h in test}):
        with open(f"{outdir}/holdout-{tag}.jsonl", "w") as fh:
            for h in test:
                if h.tag == tag and h.solvable:
                    fh.write(json.dumps({"c": list(h.c), "contested": bool(h.contested)}) + "\n")
    print(json.dumps(res, indent=1))


if __name__ == "__main__":
    main()
