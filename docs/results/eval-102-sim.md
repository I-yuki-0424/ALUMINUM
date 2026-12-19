# Long simulated evaluation of the old and the sweep builder at the build limits of plan 102 (task t6)

This page reports the long simulated evaluation of TASK-20261218-102 (plan file `scripts/eval/plans/p102-sim.txt`, label `eval-102-sim`). It covers how every run ended,
speed and correctness per condition, late faults, the fix that was tried, and the decision on the default builder. Every figure comes from the Rust server (msbench, simulated).
`placed` and anything marked "builder's own count" are not checked by the server's judge.

## How it was run

- **Code under test.**
  - a, c and d: `cdcc47d3`. This is `origin/main-stage` `22885bdb` (t2 retry, t3 containers, t4 paths and t5 limits merged) plus the plan file and two runner switches. No bot or server code changed.
  - e: `d2bc4715`. Its code is the same as `cdcc47d3`; only the e lines of the plan file differ.
  - Each label ran from a detached checkout of its commit, so no condition mixes two commits.
- **Command.** From the checkout:
  `EVAL_MAIN_STORAGE=… EVAL_IRONFARM=… EVAL_NATURAL_SEEDS=scripts/sim/natural-seeds.txt MSBENCH_ON=pc EVAL_PC_SHARE=100 EVAL_ONLY="a c d" EVAL_PAR=6 scripts/eval/run.sh scripts/eval/plans/p102-sim.txt --label eval-102-sim`
  Then the same with `EVAL_ONLY="e" EVAL_PAR=5`.
  - Results are in `$AIP_DATA/t26/out/eval/eval-102-sim/` (`report.md`, `runs/`).
- **Runner changes (this task).**
  - `EVAL_PC_SHARE` passes `PC_SHARE` through `run.sh`. t5 could not do this: `run.sh` always unset it.
  - `EVAL_ONLY` starts only the named conditions or groups. The report still covers the whole plan.
- **Host.** Every run ran on the owner's PC: 16 threads, 35 GB in WSL, with other jobs' msbench runs beside ours. About 5 to 6 of our runs ran at once.
  - Wall time per run: a/old about 7 to 13 min, a/sweep 20 to 40, c 20 to 25, d 10 to 13.
- **End states.** The closed set of unit-102-limits section 2: finished, time_up, stalled, invalid, crashed, hung.

## The script's conclusions (quoted as they stand; `python3 scripts/eval/report.py $AIP_DATA/t26/out/eval/eval-102-sim`)

Conclusions for a, c and d, at the end of wave 1 (03:03; the e runs were added later, see "e" below):

```
CONCLUSION a/old: median 10.9 new right cells per crew game minute, 95 % interval 8.2 to 14.1 (n=5 simulated seeds)
CONCLUSION a/sweep: median 208.2 new right cells per crew game minute, 95 % interval 195.6 to 210.9 (n=5 simulated seeds)
CONCLUSION d/old: median 19.2 new right cells per crew game minute, 95 % interval 18.8 to 19.7 (n=5 simulated seeds)
CONCLUSION d/sweep: median 20.2 new right cells per crew game minute, 95 % interval 19.5 to 20.6 (n=5 simulated seeds)
CONCLUSION c/old: INCONCLUSIVE: 4 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION c/sweep: median 6.7 new right cells per crew game minute, 95 % interval 6.7 to 6.7 (n=5 simulated seeds)
CONCLUSION b/old: INCONCLUSIVE: 0 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION b/sweep: INCONCLUSIVE: 0 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION f/old: INCONCLUSIVE: 0 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION f/sweep: INCONCLUSIVE: 0 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION g/sweep: INCONCLUSIVE: 0 valid simulated seeds of 1 planned; at least 5 needed
CONCLUSION a (sweep - old): sweep is higher: paired difference median +196.8 new right cells per crew game minute, 95 % interval +187.3 to +199.8 (n=5 pairs)
CONCLUSION d (sweep - old): sweep is higher: paired difference median +0.7 new right cells per crew game minute, 95 % interval +0.5 to +1.8 (n=5 pairs)
CONCLUSION c (sweep - old): INCONCLUSIVE: 4 paired simulated seeds; at least 5 needed
CONCLUSION b (sweep - old): INCONCLUSIVE: 0 paired simulated seeds; at least 5 needed
CONCLUSION f (sweep - old): INCONCLUSIVE: 0 paired simulated seeds; at least 5 needed
```

**Reproducibility.** Every repeated run had the same `[det]` hash as its first run. No condition is NOT REPRODUCIBLE:

| condition | seed | first and repeated run |
|---|---|---|
| a/old | 1 | 3f9471150f7ed10b, 3f9471150f7ed10b |
| a/sweep | 1 | 2b7ea5b5f5814cc8, 2b7ea5b5f5814cc8 |
| c/old | 7909… | 3a57be26159c86c1, 3a57be26159c86c1 |
| c/sweep | 7909… | 05840f9b236120f3, 05840f9b236120f3 |
| d/old | 1 | 842a2d39ea4f6d96, 842a2d39ea4f6d96 |
| d/sweep | 1 | 46684463146918fc, 46684463146918fc |

R4's mismatch did not appear here.

## Per condition

Notes on the columns:
- "right" and "wrong" are the server judge's counts at the end.
- "stall" is the longest stretch in game minutes in which the builder's own `placed` count did not rise, over the whole run, from its `[progress]` lines. This is the builder's own count (`stall_report.py` stops at the end of the strokes).
- "path failures" are summed over the valid sample runs (`scripts/sim/path_report.py`). The causes are:
  - b: node or time limit
  - d: walled in
  - e: goal impossible
  - f: the view disagrees with the body

### End states (every run)

| condition | finished | time_up | stalled | invalid | crashed | hung | n valid / planned |
|---|---|---|---|---|---|---|---|
| a/old | 0 | 5 + 1 repeat | 0 | 0 | 0 | 0 | 5 / 5 |
| a/sweep | 0 | 5 + 1 | 0 | 0 | 0 | 0 | 5 / 5 |
| c/old | 0 | 4 + 1 | 0 | 2 (the same seed twice) | 0 | 0 | 4 / 5 |
| c/sweep | 0 | 5 + 1 | 0 | 0 | 0 | 0 | 5 / 5 |
| d/old | 0 | 5 + 1 | 0 | 0 | 0 | 0 | 5 / 5 |
| d/sweep | 0 | 5 + 1 | 0 | 0 | 0 | 0 | 5 / 5 |
| e/old, e/sweep | see "e" below | | | | | | |
| b (12 bots, whole), f (24 bots, whole), g (50 bots, 1 seed) | not run | | | | | | 0 / 5, 0 / 5, 0 / 1 |

- No run stalled, crashed or hung. No run finished its build either: every valid run ended `time_up`.
- The INVALID run is c/old on world 1910909542698516191, attempts 1 and 2, both with `[det]` 639a6acd77ce8bae.
  - Its reason is `lost_tool_diamond_pickaxe_(none_left_in_the_crews_packs_and_chests)@180.0min`: the crew's last diamond pickaxe was gone at the last game minute.
  - The run is deterministic, so a third attempt would give the same result. The runner was stopped before attempt 3 ended, and attempt 3 has no result.
  - At b9b1e10a (the t5 baseline) the same seed was valid. This is a late fault that appeared after the t2 to t4 merges (see the late-fault list).

### Speed and correctness (median (min..max) over valid runs; the script's tables)

| condition | right cells per crew game min | wrong | unbuilt | misplaced | extra | containers wrong | stall, game min (builder's count) | strokes given up |
|---|---|---|---|---|---|---|---|---|
| a/old | 10.9 (8.2..14.1) | 25155 (24773..25478) | 25146 | 11 | 1 | 69 of 69 (all `not_placed`) | 12 to 18 | n/a |
| a/sweep | 208.2 (195.6..210.9) | 1611 (1209..3171) | 1179 | 254 | 105 | 39 (7..42), almost all `empty` | 1 to 5 | 2 (1..14) |
| c/old | 6.6 (6.6..6.7) | 111 (87..134) | 64 | 24 | 30 | 0 | 9 to 24 | n/a |
| c/sweep | 6.7 (6.7..6.7) | 102 (99..130) | 50 | 26 | 35 | 0 | 24 to 41 | 6 (2..10) |
| d/old | 19.2 (18.8..19.7) | 578 (264..699) | 164 | 10 | 433 | 19 (12..23): `empty` 16, `not_placed` 3 | 3 to 13 | n/a |
| d/sweep | 20.2 (19.5..20.6) | 149 (94..307) | 76 | 7 | 67 | 11 (7..13): `empty` 9 | 3 to 13 | 10 (1..20) |

- **Containers by class (t3).**
  - a/sweep: `empty` 39, `not_placed` 1.
  - d/old: `empty` 16, `not_placed` 3, `short` 0 (0..3), `foreign` 0 (0..1), `wrong_items` 0 (0..4).
  - d/sweep: `empty` 9, `not_placed` 0 (0..4), `short` 0 (0..1), `wrong_items` 0 (0..1).
  - No condition had `surplus`.
  - c has no containers.
- **c and d are not speed measures.** Both builders place nearly the whole blueprint well before the limit: about 1,420 right cells of the iron farm, and 1,700 to 1,870 of CI-build. The rate is therefore close to "final count / fixed minutes".
  - d's "sweep is higher" (+0.7) mostly says the sweep leaves fewer cells undone.
  - Only a separates the builders on speed: 208 against 11, about 19 times.
- **Correctness.** The sweep arm has fewer wrong cells in a (1611 against 25155, most of the old arm's being unbuilt) and in d (149 against 578; extra 67 against 433, which is temporaries left).
  - In c the medians are close (102 against 111).

### Path failures by cause (sum over the valid sample runs)

| condition | b | d | e | f |
|---|---|---|---|---|
| a/old | 47 | 1 | 4 | 2 |
| a/sweep | 4391 | 5894 | 69 | 886 |
| c/old (4 valid) | 1033 | 286 | 151 | 4 |
| c/sweep | 1308 | 159 | 221 | 65 |
| d/old | 452 | 76 | 402 | 135 |
| d/sweep | 798 | 1117 | 423 | 77 |

The sweep arm of a places about 17 times as many cells as the old arm, so it also makes about that many more searches. Its d failures (walled in) are its largest class: 969 to 2,775 per run.

### e: iron farm on natural ground, 12 bots, 180 game min

This wave started at 03:03 from `d2bc4715`, with the default container memory (7g). The e lines first copied `CI_MEM=14g NODE_HEAP=6000` from the main-storage condition; they were changed before any e record existed, because the 4-bot c runs peaked at a host RSS of 1.7 GB.
Its results are under "e results" at the end of this page, if they were in when the page was last committed. Otherwise e is INCONCLUSIVE with the count given there.

### b, f, g: not run, and why

- A 12-bot whole-blueprint run needs 14g of container memory and about 75 to 100 wall min for 300 game minutes (eval-101: 7 to 14 wall min per 30 game min).
  - 5 seeds plus a repeat for each arm is 12 runs. At most two fit in the PC's 35 GB at once, which is 7 to 10 hours.
  - At 24 bots (20g) only one fits at a time. The 50-bot run (30g) needs the whole PC with nothing else on it.
- The task's time box was 230 minutes, and the 4- and 8-bot conditions with their repeats took 3 hours of it.
- So b, f and g have no runs. Their CONCLUSION lines say INCONCLUSIVE with 0 seeds.
- Nothing about the large builds (the owner's goal) is concluded here.

## Late faults the runs show (after game minute 30)

| # | fault | where | evidence | state |
|---|---|---|---|---|
| F1 | **No build finished** | every condition | 0 of 31 valid runs ended `finished`. In c and d the crews stand idle late while 30 to 125 place tasks and 65 to 200 untemp tasks stay open (d/sweep seed 1: `work {"place":125,"untemp":88,…}` at minute 85, idle 7,162 bot-s) | open. It is unit-102-limits L1 (parked cells, "no stance") and L3 (temporaries) |
| F2 | **Late idle waiting for the tour area** | d (both builders), c/sweep | `idle_s` up to 9,366 of 43,200 bot-s (d/sweep 1) and 8,781 (d/old 3). In d/sweep seed 1 the largest `[stall]` class (30 of 54 lines in the fix run) is `in wait: nothing to claim (nothing ready in its tour area or at its height (N elsewhere))` (`build/job/claim.rs`); the rest are hand-over waits and empty trips | fix tried and taken out (below) |
| F3 | **Diamond pickaxe lost at the end** | c/old, world 1910909542698516191 | INVALID `lost_tool_diamond_pickaxe_(none_left_in_the_crews_packs_and_chests)@180.0min`, reproducible (same `[det]` twice). Valid at b9b1e10a | open: new since the t2 to t4 merges. It makes c INCONCLUSIVE |
| F4 | Strokes given up | sweep arms | given_up a 1 to 14, c 2 to 10, d 1 to 20 (the builder's own count) | open (unit-102-limits L7) |
| F5 | Containers left empty | a/sweep 39 of 69, d both arms | class `empty` dominates. `short`, `foreign` and `surplus` are near 0 (the t3 classes) | open (L9) |

### The fix that was tried for F2, and why it was taken out

- **The change** (commit `c9d34b38`, label `eval-102-sim-fix`, only d):
  - A bot that found nothing in its tour area or at its height for 60 game seconds without a break would help with ready cells elsewhere at any height (`TOUR_WAIT_HELP_MS`).
  - It built, passed clippy, and passed the `build::job` unit tests.
- **Result**, per seed (right / wrong; the same seeds, valid runs):

| arm | seed | before (cdcc47d3) | with the fix (c9d34b38) |
|---|---|---|---|
| d/old | 1, 2, 4 | 1775/578, 1734/607, 1698/699 | identical |
| d/old | 3 | 1704/333 | 1723/580 |
| d/old | 5 | 1780/264 | 1782/467 |
| d/sweep | 1 | 1814/188 | 1783/241 |
| d/sweep | 2 | 1826/149 | 1830/129 |
| d/sweep | 3 | 1764/307 | 1839/160 |

- **Assessment.**
  - The idle did not go away: d/sweep 1 had idle 7,632 against 9,366 before, and the help rule fired 29 times.
  - Right cells did not rise consistently.
  - On the old builder, wrong cells rose by about 200 on two seeds.
  - n is below 5 (d/sweep seeds 4 and 5 were stopped), so this is not a measured difference. It is also no evidence of a gain.
- **Decision.** The change was taken out. Branch `p102-evalsim` has no bot code change, so what was measured above is what this branch contains.
- **What remains.** The cells the idle bots wait for are not ready (parked, or blocked by the order). Letting the bots help elsewhere does not make those cells ready. That is F1.

## Decision on the default builder

**[Replaced by the rule of 2026-12-19, see "Decision under the rule of 2026-12-19" below.]**

**Not switched. `BUILD_SWEEP=1` stays opt-in.**

**What holds:**
- The sweep builder is faster where speed can be told apart. a: "sweep is higher", +196.8 right cells per crew game minute, n=5 pairs.
- It is higher in d as well: +0.7, n=5 pairs.
- Its wrong-cell medians are lower in a and d.

**What blocks the switch:**
1. **The whole blueprint (b, f) was not measured at all.** That is the build the switch is for (the main storage).
   - eval-101's rule asked for b first, and the same rule applies here.
   - The PC cannot hold that sweep in this task's time box (see "b, f, g").
2. **c (natural ground) is INCONCLUSIVE.** The old arm has 4 valid seeds of 5, because of F3. So "at least as correct on natural ground" is not shown.
3. **Neither builder finishes a build (F1).** "Finishes builds at least as correctly" cannot be judged on finished builds. Both arms end every run `time_up`.
4. **The gate's simulated CI baseline was measured with the sweep builder off** (`scripts/ci/baseline.json`, "sweep builder off").
   - A switch changes place_c, build_t and build_ci.
   - It needs a new baseline, or `BUILD_SWEEP=0` pinned in the CI, plus a simulated CI run on a staging ref. This worker may not push to a staging ref.

**Next.**
- Run b (and f) on a free PC: `EVAL_ONLY="b"`, about 10 hours. Use a new label, or this one once e is done.
- Fix F3 and F1.
- Then judge the switch by the same rule.

### Decision under the rule of 2026-12-19

The reasoning above ("Not switched", four blockers) is **replaced** by the rule in EVALUATION-v1.md ("The decision rule"); it is kept as it was written. Blockers 2 and 3 apply to the old builder as well, and 1 and 4 are work to do, not evidence for it.
`python3 scripts/eval/report.py` on this evaluation now prints, quoted as it stands:

```
DECISION default: sweep (sweep is higher on a, d, lower on none; no difference shown on e; conditions without a number (c, b, f) do not block; the criterion "finished" is failed by both arms on a, d, c, e and does not block; reversed when a valid run shows sweep lower than old on any condition or old finishes where sweep does not)
```

So the sweep builder is the default by the rule. The switch itself (the `BUILD_SWEEP` default in `rust/aipbot/src/build/sweep/drive.rs:61`) is a one-line code change for the next code task; nothing was switched here. It needs a new simulated CI baseline (blocker 4) in the same task.

## e results

State at 2026-12-19 04:06 JST (wave started 03:03, one hour in; nothing was started or stopped by this page's author).

**e is INCONCLUSIVE.** The script's lines for the whole report, from `python3 scripts/eval/report.py $AIP_DATA/t26/out/eval/eval-102-sim`:

- `CONCLUSION e/old: INCONCLUSIVE: 0 valid simulated seeds of 5 planned; at least 5 needed`
- `CONCLUSION e/sweep: INCONCLUSIVE: 0 valid simulated seeds of 5 planned; at least 5 needed`
- `CONCLUSION e (sweep - old): INCONCLUSIVE: 0 paired simulated seeds; at least 5 needed`

Reason: 1 of 10 planned e runs has a result. 3 seeds were started per arm (6 run directories), 5 were planned; the other 5 are still running or not yet started, and none is older than 4 h, so no container was killed. Its record is not yet in the script's tables (the report was made before it ended).

The one run with a result, **e/old, seed 7909747904445256419** (commit d2bc4715, ran on the PC, `[det]` 444c3705b0c29eaf, 2806 wall s, 12 bots, 180 game min):

| item | value |
|---|---|
| end state | `time_up`, valid, progress=timeout |
| right / wrong (server judge) | 1347 right, wrong 209 (unbuilt 128, misplaced 26, extra 55); `wrong_server` 154 |
| builder's own count | placed 1111; rate 0.52 per game min (builder's count; not comparable) |
| containers wrong | 0 of 0 |
| stall (builder's count) | 1 stall in the log; the longest length was not read out for this page |
| path failures (`path_report.py`) | b 469, d 92, e 147, f 22 (730 searches, 668 "no plan"); b is mostly `walk` (437), e mostly `supply` (136), d mostly `walk` (83) |
| largest repeat | d at bot Bd0i 28,95,45 x74, and f at the same cell x21 |

This is one run: no rate or difference can be quoted from it. The per-run table rows above for e/old and e/sweep stay empty until the rest end; rerun `report.py` and fill this section then (`RESUME=1 scripts/eval/run.sh p102-sim` with `EVAL_ONLY=e` continues the wave).
