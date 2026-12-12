# order-ml: a learned pairwise precedence ranker for the build order (TASK-20261212-097)

The ML side of the owner's design "detailed placement procedures per area, decided by determinism and machine learning; every decision verified
by the fastest local simulator". Page with the numbers and the limits: `docs/proposed/build-order/unit-order-ml.md`.

| file | what |
|---|---|
| `rust/aipbot/src/build/sequence/mlrank.rs` | `Hood` (5x5x5 neighbourhood, pair features), `Problem` (hard edges of `edges::base`), the replay on the dry build, the generator `aipbot sequence mlrank-gen`, the model evaluator `Ranker`, `aipbot sequence mlrank-eval|mlrank-dump` |
| `feat.py` | numpy port of the pair features (checked against Rust by `mlrank_python_scores_agree`) |
| `prep.py` | generator lines -> labelled hoods (pickle) |
| `train.py` | xgboost / lightgbm / MLP, 5 spatial folds, negative control, export of the better model, agreement vectors |
| `evaluate.py` | the end metric from `mlrank-eval` output, Wilson 95 % intervals, sign tests |
| `model/order-rank.json` | the exported model (xgboost trees, Rust evaluates it without Python), `model/agree.txt` the 100 cross-check samples |
| `pc.sh`, `gen_all.sh` | sync / build / run on the owner's PC (WSL Ubuntu-24.04, `~/orderml/venv` holds numpy, xgboost, lightgbm, torch) |

Run (all CPU-heavy steps on the PC, nice 10, 8 threads; data in `/root/aip/order-ml/data`, results pulled to `/mnt/data/forgeaip-play/order-ml/`):

```bash
tools/order-ml/pc.sh sync && tools/order-ml/pc.sh devbuild                    # no-LTO build in target-dev (3 min); `build` = the release build
tools/order-ml/pc.sh push BLUEPRINT.litematic /root/aip/order-ml/bp/x.litematic   # blueprints: the owner's own machine only, never the repo
aipbot sequence mlrank-gen x.litematic --out data/x.jsonl --tag x --hoods 8000 --threads 8 [--skip earlier.jsonl,...]
python prep.py all.pkl data/*.jsonl && python train.py all.pkl out/              # model.json, holdout-<tag>.jsonl, agree.txt, result.json
aipbot sequence mlrank-eval x.litematic --hoods out/holdout-x.jsonl --model out/model.json --out out/eval-x.jsonl --random 8 --temp 0.3
python evaluate.py out x
```

GPU training (owner 2026-12-12): `train.py` uses `device="cuda"` for xgboost and torch CUDA for the MLP by default (`ORDERML_DEVICE=cpu` forces the CPU); `gpu_bench.sh` runs the same training on both with `nvidia-smi` samples,
`gpu_scale.py` shows the break-even size. `train.py --public DATA.pkl OUT` trains the repo model (the public CI-build fixture only; models trained on the owner's blueprints stay in `/mnt/data/forgeaip-play/order-ml/`).
