# Learned pairwise ranker for the build order: data, features, results, GPU training (unit order-ml, TASK-20261212-097)

A pairwise "A goes before B" model for hard neighbourhoods of a blueprint, trained on labels from the Rust server's dry build, and a measurement of whether it beats the hand rules.
Owner's design (2026-12-12): "detailed placement procedures decided by determinism and machine learning, every decision verified by the fastest local simulator".
The model proposes orders, the dry build (`dry::Dry`) judges them. Nothing here is wired into the planner.

**Result in one line: the model clearly beats random order, does NOT beat the hand rules as a first guess, and is useful as a proposal generator** (hand rule first, then model
proposals: 99.6 % of the solvable held-out neighbourhoods instead of 91.9 %).

## Files

| file | what |
|---|---|
| `rust/aipbot/src/build/sequence/mlrank.rs` | `Hood` + `pair_features` (95 features), `Problem` (hard edges of `edges::base`), replay on the dry build, generator `aipbot sequence mlrank-gen`, `Ranker` (loads the exported trees or MLP, `order`, `order_sample`), `mlrank-eval`, `mlrank-dump` |
| `tools/order-ml/` | `feat.py` (numpy port of the features), `prep.py`, `train.py`, `evaluate.py`, `final.sh` (prep, train, eval, metric), `gen_all.sh`, `gpu_bench.sh`, `gpu_scale.py`, `pc.sh` (run on the owner's PC), `README.md` |
| `tools/order-ml/model/order-rank.json` (194 KB), `agree.txt`, `public.json` | the model that lives in the repo: trained ONLY on the public CI-build fixture (`tests/fixtures/CI-build.litematic`, 695 neighbourhoods, 334 training rows); used by the Rust tests |
| `/mnt/data/forgeaip-play/order-ml/final-gpu/` (not in the repo) | the model trained on everything including the owner's private blueprints (`model.json`, `model-mlp.json`, the 5-fold `result.json`, `end-metric.json`, per-blueprint holdout and eval files, `all.pkl`) and `gpu-bench/` (the GPU evidence below) |

The repo model is only a format and cross-check fixture (its accuracy is not the numbers below). The numbers below are from the model on the private data, which stays outside the repo.

## Data

- Generator: for each blueprint it samples neighbourhoods (5x5x5 boxes) around hard cells, builds K random dependency-respecting orders of the cells inside (hard edges of `edges::base`; some with one
  temporary block), adjacent-swap neighbours of them, binary-search paths from a failing to a passing order, and the order the hand rules give (`h`). Each candidate is replayed on the dry
  build; `ok` = no fault. Pair labels: two neighbouring steps whose swap flips the verdict and nothing else differs = decisive pair (`g=1`, the good order is the label); swap without flip = tie (`g=2`, not used for training).
- Generated on the owner's PC with the Rust generator (8 threads earlier in the day, the generator was not run again today because the data is above the 300k threshold): 51 blueprints of the owner's collection,
  mainstorage, and the CI-build fixture. Patterns already seen in earlier files are skipped (`--skip`), so a pattern occurs once.
- Totals (`prep.log`): **47,438 neighbourhoods, 647,198 labelled candidates**, 25,126 solvable (some order passed), 6,601 contested (solvable and some random order failed), 22,105 decisive pairs, 22,795 tie pairs.
  Training rows are 2 per decisive pair (mirrored): 8-11 k rows per fold. The training set is small because labels come from decisive pairs, not from candidates.

## Features

95 integers per pair (A, B) in a neighbourhood: one-hot kind of A and of B (20 kinds: solid, rail variants, pistons, observer, hopper, repeater, comparator, wire, torch, fluid, partial, gravity, attached, ...), 35 relative / facing /
click-mask / distance-to-centre features, and the kind counts of the neighbourhood. One definition in `Hood::pair_features` (Rust), ported in `feat.py`; `mlrank_python_scores_agree` compares them (features exactly).

## Split and controls

- Holdout BY NEIGHBOURHOOD: 5 spatial folds (24-cube regions per blueprint, `common.split`); a test neighbourhood is dropped when its box overlaps a training one (centres within 4) or its canonical pattern occurs in
  training. Validation (early stopping) is another fold. Pooled over the 5 folds: 4,749 held-out decisive pairs.
- Negative control: the same xgboost on shuffled training and validation labels. Baselines: the hand rules' own order, and a lookup of the majority order per (kind A, kind B) pair from the training folds.

## Numbers (Wilson 95 %)

**Pair accuracy** (held-out decisive pairs, 5 folds, antisymmetric: p(a,b) against p(b,a), ties count half), `result.json`, trained on the GPU:

| model | accuracy |
|---|---|
| xgboost (exported) | 86.8 % [85.8, 87.8] |
| lightgbm | 87.5 % [86.5, 88.4] |
| MLP (3x128, torch, GPU) | 84.9 % [83.8, 85.9] |
| kind lookup | 77.5 % [76.3, 78.6] |
| hand rules (their order of the pair; n=4,585 where both cells are in the hand order) | 67.6 % [66.2, 68.9] |
| control, shuffled labels | 52.8 % [51.4, 54.2] (chance) |

(An earlier control gave 36 %: a tie `p(a,b) == p(b,a)` was counted as wrong; it counts half now.)

**End metric**, `mlrank-eval` on the held-out neighbourhoods of fold 0 (24 blueprints, n = 3,120 solvable, of which 799 contested): the success rate of the FIRST candidate = the order the model gives (greedy topological order
by the model's mean P(first)), a random dependency-respecting order, the hand rules' order. Replayed on the dry build. `end-metric.json`:

| set | model first | random first | hand rules first | model best of 8 samples | random best of 8 | hand, then model samples |
|---|---|---|---|---|---|---|
| solvable (3,120) | 90.3 % [89.2, 91.2] | 80.0 % [78.5, 81.3] | **91.9 % [90.9, 92.8]** | 90.6 % [89.5, 91.6] | 87.9 % [86.8, 89.0] | **99.6 % [99.2, 99.7]** |
| contested (799) | 62.0 % [58.5, 65.3] | 22.2 % [19.4, 25.2] | **89.5 % [87.2, 91.4]** | 63.3 % [59.9, 66.6] | 52.9 % [49.5, 56.4] | 98.2 % [97.1, 99.0] |

Paired (exact sign test of the discordant hoods): model vs random, solvable 336 vs 15 hoods, p < 0.001; model vs hand rules, solvable 223 model-only vs 275 hand-only, p = 0.022, contested 55 vs 275, p < 0.001.
Where the hand rules fail (252 hoods) the model's first order passes 223, and its best of 8 samples passes 238 (random best of 8: 218).

**Plainly: the model does not beat the hand rules as the first candidate** (90.3 % vs 91.9 %; on the contested neighbourhoods 62 % vs 89.5 %). It beats a random order by 10 points (40 on the contested set) and it
is better than the hand rules on isolated decisive pairs (86.8 % vs 67.6 %), yet a whole order needs every pair right at once and the greedy topological order loses that edge (the hood-level metric is the one that counts). Its value is
complementary: the two fail on nearly disjoint neighbourhoods, so "hand rules first, then the model's sampled proposals, each checked on the dry build" solves 99.6 %.
The first run of the same pipeline on CPU-trained models (all numbers within 0.5 points: first candidate 90.6 % vs hand 91.9 %, contested 63.3 % vs 89.5 %) gives the same verdict.

## Training on the GPU (owner's question 2026-12-12)

`train.py` trains xgboost with `device="cuda"`, `tree_method="hist"`, and the MLP on `torch` CUDA (`ORDERML_DEVICE=cpu` forces the CPU; lightgbm stays CPU, it is only a comparison). The PC's venv (`~/orderml/venv`) already had
CUDA builds (torch 2.15.0+cu132, xgboost 3.4.1; `torch.cuda.is_available()` True): nothing had to be installed. Machine: RTX 3060 Ti, 8 GB; the same GPU also drives the owner's desktop (2.6-3.0 GB and 15-35 % utilisation before any training).

1. The same `train.py` run (5 folds, all models, controls) on the real data, GPU then CPU (`gpu-bench/gpu-bench.txt`): wall 45.7 s vs 50.2 s. Fit seconds summed over folds: **MLP 7.5 s (GPU) vs 16.0 s (CPU)**, **xgboost 13.9 s (GPU) vs 7.4 s (CPU)**
   (the GPU xgboost is slower here: 10 k rows are too few to pay for the transfer and CUDA start-up). CPU time `user+sys`: 75 s (GPU run) vs 222 s (CPU run, 4-8 threads busy). Accuracies equal within 0.4 points (xgb 86.8 % on both).
   `nvidia-smi` sampled once a second during the GPU run (43 samples): utilisation mean 19.8 %, peak 51 %, memory 2.80-3.08 GB (2.6-3.0 GB are the desktop's before the run, so the training added at most a few hundred MB): the GPU is in use, lightly; WSL shows no per-process line (`[Not Found]`), so the evidence is the utilisation and the in-process `device cuda` of the log.
2. **The training set is the limit, not compute**: 10 k rows x 95 features. At that size a GPU does not make training faster in any way that matters (the whole 5-fold training is under a minute on either device), and the owner's remark
   "on the CPU it is extremely inefficient" does not apply to this data size. To show where the GPU pays, `gpu_scale.py` trains the same kind of models on the real rows and on 20x jittered copies (252,520 rows, timing only, `gpu-bench/gpu-scale.txt`):

   | | 12,626 rows GPU | CPU (4 threads) | 252,520 rows GPU | CPU |
   |---|---|---|---|---|
   | xgboost 800 trees depth 8 | 5.2 s | 3.3 s | **11.1 s** | 100.5 s |
   | MLP 512x2, 10 epochs | 1.5 s | 9.9 s | **9.8 s** | 44.8 s |

   During that run `nvidia-smi` showed peak utilisation 100 % for a few seconds (mean 27.8 % over 212 s) and peak memory 3.37 GB. The 35 % cap of the polite rl3 setting is not enforced by this script (runs are seconds long, run at `nice 10`).
   The exported model for the repo was also trained with `device=cuda` (`public.json`: 600 trees, 4.1 s).

If the training set grows (more decisive pairs, a bigger network, hood-level losses), the code is already on the GPU; today it makes no practical difference.

## Export and the Rust side

`train.py` exports the xgboost trees as JSON (`{"type":"gbt","nf":95,"base":logit(base_score),"trees":[{f,t,l,r,v}]}`) or the MLP (`{"type":"mlp", mean, std, layers}`); `Ranker::load` evaluates both without Python.
`agree.txt`: 100 (neighbourhood, a, b) samples of the CI-build with the 95 features and the framework's own margin. Tests (all `mlrank_*`):
`mlrank_python_scores_agree` (features exact, logit within 1e-3 of xgboost's margin on 100 samples), `mlrank_model_order_is_topological` (the model's order honours the hard edges, deterministic), plus the generator tests
(features, hard edges respected and judged by the dry build, path swaps, parseable lines).

The one call the planner's candidate search (`sequence/procs.rs`) would make instead of a blind enumeration of orders:

```rust
let ranker = mlrank::Ranker::load("tools/order-ml/model/order-rank.json")?;   // once
let (hood, bp) = mlrank::Hood::around(&model, hard_cell);                       // 5x5x5 box around the cell
let sm = Model::new(&bp);
let pr = mlrank::Problem::new(&sm);                                              // the hard edges of that box
let first = ranker.order(&hood, &pr);                                            // greedy: the model's best order
let mut rng = mlrank::Rng(seed);
let more: Vec<_> = (0..7).map(|_| ranker.order_sample(&hood, &pr, &mut rng, 0.3)).collect();   // proposals; temp 0.3 as measured
// then: hand-rule order first, `first`, `more` after it; each replayed with mlrank::replay(...) / the micro-simulator; the first that passes is registered
```

Not wired in: `procs.rs` still searches its own candidates; replacing that is a decision for the owner, with the numbers above (the model does not replace the hand rules, it widens the search).

## Limits

- The labels are the dry build's verdict (`dry::Dry`, a simulation of vanilla block updates in a box that holds only the neighbourhood), not the real server's. A neighbourhood is judged without the rest of the plan.
- "Solvable" is defined with the generation-time candidates (random, swap paths and the hand order), so a neighbourhood only solvable by an order nobody generated is missing; the hand rules, being one of those candidates, are slightly favoured in the
  solvable set. The hood-level numbers are for fold 0 only (one holdout: 3,120 neighbourhoods); the pair accuracy is over 5 folds.
- Many blueprints in the owner's collection are variants of each other (storage slices, iron farms); the holdout drops overlapping boxes and repeated canonical patterns, but a similar-but-not-identical pattern can still occur on both sides.
- Pairs further than Chebyshev 4 are not scored; the box is 5x5x5. Hard cells at the box border see a truncated context.
- Training rows: 8-11 k per fold. The repo model has 334 rows and only shows the format; do not judge the approach by it.
- GPU: the speed-up exists only on the synthetic 20x set. On the real data the GPU is neutral (MLP) or slower (xgboost).
- The private data and models are in `/mnt/data/forgeaip-play/order-ml/` and on the PC (`/root/aip/order-ml/data`), never in the repo.

## Reproduce (on the PC, `tools/order-ml/README.md`)

```bash
tools/order-ml/pc.sh sync && tools/order-ml/pc.sh devbuild
THREADS=4 bash src/tools/order-ml/final.sh ./bin/aipbot-gen4 data/final-gpu          # prep, GPU train, eval, end metric
bash src/tools/order-ml/gpu_bench.sh data/final-gpu/all.pkl data/gpu-bench             # the same training on cuda and cpu + nvidia-smi
python train.py --public data/ci-public/ci.pkl data/ci-public                          # the repo model (CI fixture only)
```
