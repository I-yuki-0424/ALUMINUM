"""Where the GPU pays: the same bigger models on the CPU and on the GPU (fold 0 of DATA.pkl). The real training set is ~10k rows, too small for
either device to matter; this shows the break-even. gpu_scale.py DATA.pkl"""
import os
import sys
import time
import pickle
import numpy as np
from common import split, pair_rows, fold

hoods = pickle.load(open(sys.argv[1], "rb"))
train, test, _ = split(hoods, 0)
X, y, _ = pair_rows(train)
print("real rows", X.shape)
rng = np.random.default_rng(0)
for mult in (1, 20):  # 20x: rows jittered copies, only for timing
    Xb = np.repeat(X, mult, 0) + (rng.normal(0, 0.01, (len(X) * mult, X.shape[1])) if mult > 1 else 0)
    yb = np.repeat(y, mult)
    import xgboost as xgb
    for dev in ("cuda", "cpu"):
        t = time.time()
        m = xgb.XGBClassifier(n_estimators=800, max_depth=8, learning_rate=0.05, tree_method="hist", device=dev, n_jobs=4)
        m.fit(Xb, yb, verbose=False)
        print(f"xgb 800 trees depth 8, {len(Xb)} rows, {dev}: {time.time() - t:.1f} s", flush=True)
    import torch
    for dev in ("cuda", "cpu"):
        torch.manual_seed(0)
        torch.set_num_threads(4)
        net = torch.nn.Sequential(torch.nn.Linear(X.shape[1], 512), torch.nn.ReLU(), torch.nn.Linear(512, 512), torch.nn.ReLU(), torch.nn.Linear(512, 1)).to(dev)
        opt = torch.optim.AdamW(net.parameters(), 1e-3)
        Xt = torch.tensor(Xb, dtype=torch.float32, device=dev)
        yt = torch.tensor(yb, dtype=torch.float32, device=dev)
        t = time.time()
        for ep in range(10):
            perm = torch.randperm(len(Xt), device=dev)
            for i in range(0, len(Xt), 512):
                idx = perm[i:i + 512]
                opt.zero_grad()
                torch.nn.functional.binary_cross_entropy_with_logits(net(Xt[idx]).squeeze(1), yt[idx]).backward()
                opt.step()
        if dev == "cuda":
            torch.cuda.synchronize()
        print(f"mlp 512x2, 10 epochs, {len(Xb)} rows, {dev}: {time.time() - t:.1f} s", flush=True)
