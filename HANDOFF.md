# HANDOFF: current session state (TASK-20261218-102, updated 2026-12-19)

## 2026-12-19: plan 103 rules (TASK-20261219-103, binding; CLAUDE.md "Shortfalls, decisions, blockers")

- Resource shortfalls are solved, not handed over: free rebuildable files or move the job to the PC, then continue (the gate does it for itself, plan 103 t1).
- A decision task decides: compare with the incumbent, pick on the evidence, say what would reverse it (`DECISION` line of `scripts/eval/report.py`, t2).
- A blocker of the end condition is fixed in the task; "open" only with the fix attempted, its result and file:line.
- PRs: plan 103 t1 (gate disk handling), t2 (decision rule), t3 (these policies), all to `main-stage`.

## 2026-12-19: START HERE (TASK-20261218-102, plan 102, PRs 154-162 and this one)

**Read [docs/results/REPORT-102.md](docs/results/REPORT-102.md)**: for each request of plan 102 (longer limits, game-tick retries, containers, "no movement path", natural, many bots and real runs, the default builder,
branch routing) it gives the cause, the fix, the evidence and what is open. The real-server runs are in [docs/results/eval-102-real.md](docs/results/eval-102-real.md).

- **State at 14:40:**
  - `main` = creative = survival = hub = `a1e78b6f` (gate PASS 2026-12-18).
  - `main-stage` = `849db269` (every plan-102 fix), **not judged**: the gate refuses to start, `CANNOT RUN: only 51 GB free on the disk, needs 60`.
  - So no plan-102 fix was in `main` or on the live worlds then. The gate now frees rebuildable disk itself (plan 103 t1; rule of 2026-12-19 above).
- **Real servers** (old builder, 3 new worlds each, 6 of 6 valid, commit `f892af41` = `849db269` + plan file):
  - `CONCLUSION c/old: median 9.8 new right cells per crew game minute, 95 % interval 9.8 to 9.9 (n=3 real worlds)` (iron farm, natural, 4 bots, 120 min). What stands at the end agrees with the simulator.
  - `CONCLUSION r/old: median 97.7 new right cells per crew game minute, 95 % interval 84.2 to 98.1 (n=3 real worlds)` (main-storage region, flat, 12 bots, 90 min). No simulated twin.
- **Default builder:** still the old one. eval-102-sim: "sweep is higher" on a and d, but the whole blueprint and natural ground are INCONCLUSIVE, and no build finishes.
- **Does not work:** no build finished, simulated or real (every run `time_up`). Late faults L1 to L3 (no stance, temporaries left, built cells dug again) hold the end.
- **Next:** REMAINING-WORK section 3a, the second table.
  - R13 is new: a bot on a hopper cannot start a move (26 to 37 game minutes on the real region; not checked in a 12-bot simulated run).
  - Then R2, the measurements of R10 still missing (simulated 12 bots on the region, the whole blueprint), and R1 (no backup of the live worlds).
- **Hazards:**
  - Six real worlds at once kept 20 ticks/s, but memory in use rose from 19 to about 45 GB of 62 (`free -g`), with swap in use: no build or bench beside such a batch.
  - A detached checkout for `scripts/eval/run.sh` suite runs needs an empty `node_modules` directory, or every world fails in setup.

## 2026-12-18: plan 101 (TASK-20261216-101, jobd plan p1216-1450, PRs 130-151)

**Read [docs/results/REPORT-101.md](docs/results/REPORT-101.md)**: answers to the owner's six questions and to the report about the live worlds, all baseline figures, which earlier figures are withdrawn, what was not done.

- **State then (2026-12-18 03:40):** `main` = creative = survival = hub = `9cfc8da1` (gate PASS 00:59, 9/11, two known failures). `main-stage` = `03ca477a` (the real-server results), being judged by the gate since 03:41. Both evaluations measured `bc1a8377`.
- **How work reaches main:** only through `main-stage` and the gate. GitHub refuses everything else, `--admin` included.
  - **Plans must have `main-stage` as their target.** A PR aimed at `main` can never merge (PRs 140 and 146 stood still for that reason).
  - **jobd's wrap-up docs PR aims at `main` and is refused.** Send its branch to `main-stage`: `gh pr edit N --base main-stage`.
- **Works:** 9 of 11 tests of the simulated CI; bots obey on both live worlds; map, "I am", Update page.
- **Does not work:** no large build was finished, simulated or real. `place_c` and `build_ci` fail on every seed. Containers are nearly all wrong.
- **Builder** (new right cells per crew game minute, 12 bots, whole blueprint, 30 min, 5 seeds): sweep median 817.0, old 146.5; 1,002 not reached. Default stays the old builder: **not decided**, because one repeat of the old builder's CI-build run was not reproducible.
- **Conclusions:** only from `scripts/eval/run.sh` (at least 5 seeds, 3 real worlds); quote its `CONCLUSION` lines.
- **Next:** REMAINING-WORK section 3a. First R1 (the live worlds have **no backup**), then R2 (shut-in bot, strokes given up), R4 (the `[det]` mismatch), R5 (observers on real servers), R6 (`projected_min` is wrong in the sweep runs).
- **Hazards:**
  - Disk: the gate's bot tests take about 44 GB. A shortfall is solved by freeing rebuildable files or moving the job to the PC (rule of 2026-12-19, plan 103 t1), not by waiting.
  - msbench beside other msbench runs: set `BENCH_ENV=MS_OWN_SRC=1`, or a run may execute another tree. The evaluation runner does it.
  - A new file under `scripts/`, `tests/`, `rust/` or `tools/sim` needs a row in `docs/flows/coverage.tsv`: `python3 scripts/flows/check.py --strict`.
  - `aipsim-human` (the owner's play server) keeps its world in memory only: never restart it.

# Earlier sessions (shortened 2026-12-18; speeds in them are single runs, most the builder's own count: REPORT-101 section 6)

## 2026-12-16: sweep builder (TASK-20261215-100, PRs 116-128; `docs/proposed/build-order/unit-sweep.md`)
- `BUILD_SWEEP=1` turns a blueprint into strokes run by the whole crew. Most of the crew's time goes into trips to the chests (62 %, one run at 12 bots).
- Tried once and taken out: boxes at the site's edge; one shelf in the middle of the site.
- Its speeds and projected hours are replaced or withdrawn. These PRs went to `main` without the gate.

## 2026-12-15: survival build, pit, Tag page (TASK-20261214-099, PRs 101-114; `docs/proposed/sim-real/unit-099-result.md`)
- The real pit and build runs are INVALID; the builder rates are the builder's own count.
- Holds: one job after a restart. Pit: canopy is no station or unit cell; `keepMin` is saved, its effect was not observed.
- Switches: `BUILD_ONWAY=0`, `BUILD_SMOOTH=0` turn placement on the way and look-ahead off; `BUILD_SUPPLY_SPREAD` and `AIPBOT_WORKERS=1` are off.
- `scripts/t26/limits.sh BOTS` sizes the containers; heavy jobs are spread by `scripts/pc/host.sh`.
- Open: the host's loop stood still for 4.5 min when a 4-bot pit started beside a 2-bot build; a dead pit bot's tools are never recovered.

## 2026-12-14: blueprint survey, sorter rule, early stop (PRs 71-100; `unit-bp-survey.md`, `unit-bp-sizes.md`, `unit-rule-sorter.md`, `unit-earlystop.md`)
- 8 of 52 blueprints built exactly, none of 100 blocks or more.
- Early stop is the default (`EARLY=0` off); `RESUME=1` and `NEED=` for sweeps. mine_b 24/30 on the Rust server.
- Both waits of `unit-waits.md` and limit-1 lost and were taken out.

## 2026-12-13: project renamed ALUMINUM (`docs/proposed/PLAN-20261212.md`, `DEBUG-PLAN-20261212.md`)
- Goal: main storage (369x57x369, 300,650 blocks) in 5 hours = 1,002 per game minute. Acceptance of B2: each T26 test >= 80 % and runs through.
- Kept: the mover keeps the bot's access column across walks (`unit-keep-access.md`).
- Dropped, do not retry as is: claims gated by the planner's order (`BUILD_ORDER=auto`), keep-access parts 2 and 4, the seven supply fixes of `fallback-supply`.
- Opt-in and not working: planner `build/sequence` with executor `build/line` (`BUILD_PLAN`). Built and not wired in: `procs.rs`, `repair.rs`, `mlrank.rs`.
- Open: the Helper page's "Clear the blueprint's site" is untested; `scripts/dev.sh sim` is not the simulated CI.
- Never `pkill -f` by pattern (it killed two agents).

## 2026-12-11: Rust-server fast mode and B2 (TASK-20261211-095; `docs/proposed/sim-real/unit-fast-measure.md`)
- `SIM_FAST=1` is faster with equal rates, except move_b: keep move_b exact.
- B2, equal seeds, second pass: move_a 82 %, move_b 83 %, mine_a 90 %, mine_b 57 %, place_a and place_b 100 %.
- Left: move_a drowned and tridents near water; mine_a shafts "not standing on ground".
- Parallel `scripts/bot/test.sh` runs take over 30 GB of disk each: `df -h /` first. Cancelling `sweep.sh` leaves PC containers: kill `sweep-<label>-*` by name. Compare only sweeps of one plan expansion.

## 2026-12-10: the owner edits code (CONTRIBUTING.md)
- `fix/*` and `owner/*` branches are the owner's. Unmerged history is kept as `archive/*` tags. The repository is public.

## 2026-12-08 and 12-09: Rust server against real servers (TASK-20261208-094; `docs/proposed/sim-real/B4-RESULT.md`, `B2-FITNESS.md`)
- Same verdict simulated and real in 6 of 11 tests (one real run).
- Server for the owner's own client: `scripts/sim/human.sh` (`unit-human.md`, `unit-h-*.md`). Not reproduced: diagonal placement with Tweakeroo.
