# DEBUG-PLAN-20261212: how builder faults are found, measured and kept fixed, from a one-pattern simulation up to the one real run (TASK-20261212-097)

This page is the debugging method for the plan in `PLAN-20261212.md`: five levels from cheap to expensive, one number per change, and every failure turned into a registered case at the lowest level that reproduces it.

## 1. Principles

1. **One number per change.** Every change names the number it moves: msbench `steady` (blocks per bot-minute), dry-build faults, or a sweep pass rate. It is measured before and after on equal seeds, equal region and equal crew. No number, no merge.
2. **A change that loses is removed.** It is not kept behind a switch or a default-off flag. (Seen on 2026-12-12: the access-column variants M4 and M5 lost the A/B on `build_ci` and were deleted; keeping personal access columns was rejected for the third time.)
3. **Find a fault at the cheapest level that shows it** (section 2), and fix it there.
4. **Every failure becomes a case** at the lowest level that reproduces it (section 3), so the same fix is never made twice.
5. **Name 95 % of bot time.** The time table must account for at least 95 % of bot-seconds (`bots x game seconds`). Unnamed time is a bug in the measurement and is fixed before the rate is trusted. Measured counter-example: at 50 bots only 46 % of bot time was named (`unit-msbench.md`); the rest was waiting for a turn at the materials, which the `pauses` line counts separately.
6. **Stop a run as soon as the fault is visible** (minutes, not hours). Use the progress lines; do not wait for the end of a 240-minute run to see a stall.
7. **Equal seeds only.** Sweeps with different drawn seeds are not comparable (`HANDOFF.md`, 2026-12-11). Pin `SWEEP_SEED` or list the seeds.
8. **Rust server first, the real server once** (owner 2026-12-08): the real run is the final confirmation, not an instrument.
9. **Read the last line, not the log.** Scripts print one verdict line (`MSBENCH ...`, `VERDICT: OK`); chain nothing on a grep of the log.

## 2. The levels

| Level | What runs | Cost | Command | What it shows |
| :-- | :-- | :-- | :-- | :-- |
| **L0** micro-simulation of one pattern | one local pattern (an L-shaped rail, an observer facing a piston, a waterlogged block) on a small slot world, no bots | seconds | `pipe-p3` procedure registry and its candidate log (`sequence/procs.rs`, in progress, not on main); today the Rust tests `cd rust/aipbot && cargo test order_plan_ci_build` and the synthetic cases in `sequence/verify.rs`, or `scripts/dev.sh test` | whether a placement procedure is correct and how many steps it needs |
| **L1** dry build of an area | the plan replayed on a world without bots, any interleaving | minutes (CI-build); main storage per area did not finish in 55 minutes (`unit-plan.md`) | `aipbot sequence static <blueprint> --out plan.txt`, then `aipbot sequence verify <blueprint> plan.txt --interleave K --skew [--per-area --only N,..] [--faults-out PREFIX]` | order faults by kind; final state equals blueprint; temporaries left |
| **L2** region bench with N bots | a `REGION` of the blueprint, bots and server in lockstep | wall minutes at 12 bots on a 96 x 57 x 96 box | `BOTS=12 GAME_MIN=30 REGION=x0,y0,z0,x1,y1,z1 scripts/sim/msbench.sh` (needs `MS_LITEMATIC`, VPS-bound); `bench-targets` fixes six regions (in progress) | `steady`, time table, trips, temporaries per block |
| **L3** whole blueprint on the Rust server | all of it, N bots | longer than the game time at the speeds measured (0.52 to 0.78 game minutes per wall minute at 50 bots) | `BOTS=50 GAME_MIN=<m> CAP=<wall min> scripts/sim/msbench.sh`; `CI_ENV=SIM_PROF=1` for host cost | scale faults: memory, job lock, host speed, start-up |
| **L4** one real run | test world 9, the chosen crew | hours | `scripts/t26/run.sh 9 build_t.js` with the plan's settings, once per task | what the simulator does not model (section 6) |

Rules of the ladder: a fault seen at L3 or L4 is first reduced to L2, then L1, then L0, and fixed at the lowest level. A level is not entered before the one under it passes (`PLAN-20261212.md` section 5).
Walkers and miners (B2) use `scripts/sim/sweep.sh LABEL PLAN` with `REF` set to a pushed ref, and `SIM_FAST=1` except for move_b (`unit-fast-measure.md`).
A portable one-test check without the VPS: `scripts/dev.sh sim TEST` (PORTABLE.md).

## 3. Registering a case

| The failure is | It becomes | Where | Check that it stays fixed |
| :-- | :-- | :-- | :-- |
| a local pattern placed wrongly (rail corner, observer ring, water basin) | a pattern with its corrected procedure | procedure registry `rust/aipbot/data/procs.txt` (`pipe-p3`, in progress) | the registry's micro-simulation test |
| an order fault of a region | a region fixture and its fault count | `bench-targets` region list; a synthetic blueprint under `rust/aipbot/tests/fixtures/` (blueprint data of the owner's file stays out: only sizes and counts go in docs) | `cargo test` of the planner (`order_plan_ci_build` holds CI-build at most 58 faults today; it is lowered when faults are fixed) |
| a builder or walker failure that depends on the seed | a sweep seed in the plan | the sweep plan file (`scripts/ci/plan.txt` for the CI lines, a plan file for sweeps) | `scripts/sim/sweep.sh` on equal seeds |
| a host or server speed fault | a line in the unit page with the `SIM_PROF=1` counters | `docs/proposed/sim-real/unit-*.md` | `[det]` equal run to run |
| a fault the simulator cannot show | an entry in section 6 and, after the real run, a model of it in game ticks | this page and `docs/proposed/sim-real/` | the next real run |

Every fix goes in with its case. A fix with no case is incomplete.

## 4. Time accounting

- The progress line's `time` table is bot-seconds summed over the crew: `trip`, `idle`, `walk`, `climb`, `place`, `untemp`, `dig`, `claim`, `peer`. `idleBy:*` splits idle; `pauses` counts the waits.
- `sum(time) / (bots x game seconds)` must be at least 0.95 (principle 5). If it is not, the first task is a new counter, not a speed change.
- `time.claim` is 0 in the simulated run: in lockstep a claim costs wall time, not game time, so claim cost shows up only as host speed (`SIM_PROF=1`).
- The target budget per placed block at 25 blocks per bot-minute is 2.4 bot-seconds, of which one bot placing alone already costs 0.73 s (design `scale.md`). Report `trip`, `walk + climb`, `place` and the rest per placed block next to the rate.

## 5. Triage: symptom -> first check -> tool

| Symptom | First check | Tool / command |
| :-- | :-- | :-- |
| `rate` far below `steady` | the start-up: survey and supply read before the first placement | `startup_s=` of `msbench.sh`; `pauses` line "wait: the supply read" |
| `trip` is the largest share of the time table | trips that return nothing; the bill larger than the pack; one chest used | `trips` lines "got {}", `packDeposits`, `[materials]` line (`unaccounted` should be about 0) |
| `idle` large, label "needs items" | stock index wrong or stock really out | `outOfStock` list against the index; `[materials]` supplied vs placed + store |
| `walk` or `climb` large, many temporaries per block | cells floating over unbuilt parts; personal pillars; wrong order | `temps_per_block=`; scaffold request lines with the reason; `aipbot sequence verify` for the order |
| tasks parked "no stance reaches it" | click face missing in the plan | L1 `verify` fault kind NoClick; stance list of the plan |
| dry build: rail shapes bent | rail group larger than the planner takes, or rails placed in the wrong order | `verify --faults-out`; `rails::plan` / `plan_all` (`pipe-p1b`, in progress) |
| dry build: observers or pistons moved | machine edges: power source before its parts | `verify` fault table, `machine_edges.rs` |
| dry build: water leaves the area | basin gate; a per-area artefact when the area cut crosses a basin | `verify --per-area` against `--whole` |
| something placed wrong and nothing can fix it by placing | destroy-and-redo analysis | `sequence/repair.rs` (`pipe-p3`, in progress); until it lands, record the case |
| bot slower the more bots there are | one lock or one chest: `SIM_PROF` host counters, lag of the harness event loop | `CI_ENV=SIM_PROF=1`; `AIPBOT_WORKERS` is opt-in; lock order check in `build/lockorder.rs` |
| host killed, memory | survey and task maps | the host's memory in the bench log and the container memory (`CI_MEM`); the 12-12 real run died at 3 GB |
| `[det]` hash differs between two runs of one commit | a wall-clock read on the simulated path | `scripts/sim/wallclock_lint.sh` |
| a walker or miner test fails on the sweep | failure class (death, unreachable, timeout, dirty layer) on equal seeds | `scripts/sim/sweep.sh` table, line log; classes in `B2-FITNESS.md` |
| sim and real disagree | the list in section 6 | `docs/proposed/sim-real/B4-RESULT.md`, `unit-base.md` |
| server differs from vanilla | one scenario on both servers | `STRICT=1 scripts/dt/check.sh NAME`, `DT_TRACE=id scripts/dt/run.sh id` (needs a real server in docker) |

## 6. What the bench cannot model, so only the real run shows it

- The real server's tick time under 50 players and 300,650 changes (the Rust server's tick speed against the Java server is unmeasured).
- Real-time chunk sending and generation latency, as far as they are not modelled in game ticks (`docs/proposed/sim-real/`).
- Memory of the host and of the Java server together; the 12-12 run died at 3 GB.
- Order-dependent decoration that depends on the real server's worker threads (`unit-r5fluid.md`): one seed can differ by chance.
- Mod behaviour and server settings of the test world, and anything a person sees (lighting, unlit portals, a machine that does not cycle): the dry build checks block states, not that a machine works.
- Stalls of the harness, network and docker on a loaded VPS.

Everything seen here is reduced to a case (section 3) and fixed on the Rust server; a second real run only with the owner's word.

## 7. Routine for one change

1. State the number and the level. 2. Write the case (section 3). 3. Measure before on equal seeds. 4. Change. 5. Measure after; if the number does not improve, remove the change. 6. `scripts/bot/test.sh`; the unit page with before and after. 7. Land through `main-stage` (`CONTRIBUTING.md`).
