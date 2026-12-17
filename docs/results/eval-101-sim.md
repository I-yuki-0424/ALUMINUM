# Simulated evaluation of the old and the sweep builder: rules and result (plan 101, task t16)

This page holds the plan and the decision rules of the simulated evaluation `scripts/eval/plans/final-sim.txt`, committed before the first run, and (below the line "Result") what the runs gave.

## Rules, fixed before the first run (2026-12-17; not changed after the first result)

**Commit under test.** `bc1a83772a61c348ceb2d9b96258935f6971bebd` = `origin/main` = `origin/main-stage` at the start; GitHub status `aip-gate` = success (`gh api repos/I-yuki-0424/ALUMINUM/commits/main/status`, see `docs/results/gate-101.md`). The runs use a detached checkout of exactly that commit plus the one commit that adds this page, so no code differs from the gated commit. Code under test is not changed; a fault found goes into "Findings" with its log line.

**Conditions** (the plan file is the truth; `final-sim.txt` as of that commit, `scripts/eval/run.sh scripts/eval/plans/final-sim.txt --label eval-101-sim`):

| condition | blueprint | bots | game min | seeds | n | arms |
|---|---|---|---|---|---|---|
| a | main storage, region `202,30,172,281,53,196` | 4 | 30 | start seeds 1 to 5 (`MS_START_SEED`, flat site) | 5 | old; sweep (`BUILD_SWEEP=1`) |
| b | the whole main storage (369 x 57 x 369), every cell judged (`JUDGE_ALL=1`) | 12 | 30 | start seeds 1 to 5 | 5 | old; sweep |
| c | small iron farm (`easy-ironfarm-lowcost`), natural terrain, `MS_TOOL_VOL=2000` | 4 | 60 | world seeds from `scripts/sim/natural-seeds.txt` (plain, forest, hill, shore, desert) | 5 | old; sweep |
| d | build_ci's blueprint (`tests/fixtures/CI-build.litematic`), `MS_TOOL_VOL=4000` | 8 | 30 | start seeds 1 to 5 | 5 | old; sweep |

Blueprint files of the owner (`main.litematic`, `easy-ironfarm-lowcost.litematic`) are private and are not in the repository. Each condition also has one repeated run (same seed, same commit) for the `[det]` check. Equal seeds in both arms of a pair. `EARLY=0` in every run (no early stop), so every run lasts its game minutes.

**Metric.** New right cells per crew game minute (the server judge's `rate` x bots), valid runs only (`scripts/eval/report.py`; validity as in CLAUDE.md "Measurement validity"). Report conclusions are the script's: INCONCLUSIVE under 5 valid seeds or without a checked repeat, NOT REPRODUCIBLE when the `[det]` hashes of a repeat differ, "no difference shown" when the 95 % bootstrap interval of the paired difference contains 0. An INVALID run is repeated at most twice by the runner; its reason is listed. With n = 5 the interval is close to the range of the values.

**What counts as better.** Sweep is better on a condition only when the script's comparison line says `sweep is higher` (the interval of the paired difference lies above 0). `no difference shown`, `lower`, `INCONCLUSIVE`, `NOT REPRODUCIBLE` or `REFUSED` is not better.

**Not worse** (for the conditions where it is asked): the comparison line is not `sweep is lower` **and** the median of "wrong" cells of the sweep arm is not more than 5 % above the median of the old arm (both from the script's table "What stands there"). If either arm of the condition is INCONCLUSIVE, the answer is "not shown", which is not "not worse".

**Recommendation.** The sweep builder becomes the recommended default only if all three hold:
1. condition b (whole blueprint, 12 bots): sweep is better (rate);
2. condition d (build_ci): sweep is not worse (rate and wrong cells);
3. condition c (natural terrain): sweep is not worse (rate and wrong cells).

Otherwise the page says "not recommended" with the failing rule; an INCONCLUSIVE condition makes the recommendation "not decided". Condition a is reported and compared with the earlier single-run figure but takes no part in the rule. Nothing in this task changes the default (`BUILD_SWEEP` stays off).

**If time is short.** Whole-blueprint seeds (b) are dropped last; whatever is not run is marked with the reason and the condition is INCONCLUSIVE.

**Earlier single-run figures to compare with** (`HANDOFF.md`, 2026-12-16, one run each, same unit `new right cells per crew game minute`): whole blueprint 12 bots, 30 game min: old 138, sweep 522 (24 bots: 643); region of the main storage, 4 bots (real server one run 383.8 against 404.8 on the Rust server, part of A1; the 404.8 is the Rust-server figure to compare condition a with); `build_ci` with the sweep: 919 to 1,078 wrong cells in 5 runs against 921 on main (that is wrong cells, not a rate). For each, the result says whether it lies inside the new min to max range.

## Result

Run on 2026-12-17, 21:20 to 23:13 (1 h 52 min wall, `scripts/eval/run.sh scripts/eval/plans/final-sim.txt --label eval-101-sim`, VPS and PC, PC inside its 50 % share). 48 runs: 8 conditions x (5 seeds + 1 repeat). **Every run was valid (0 INVALID, no run repeated by the runner).** Nothing was dropped for time.

- Commit under test: `bc1a8377` (`origin/main`, `aip-gate` = success). The runs used a detached checkout of it plus the one commit that adds the rules above (`a95c4c5a`, same content as `77a82be5` on this branch); the report's commit column shows `a95c4c5a` for every run, one commit per condition. The only difference from `bc1a8377` is `docs/results/eval-101-sim.md`.
- Run folders (per run `meta.json`, `stdout` with the MSBENCH and RESULT lines, `err`, `host`): `/mnt/data/forgeaip-play/t26/out/eval/eval-101-sim/runs/<condition>/<seed>.<sample|repro>.1/`; the plan and the report: `/mnt/data/forgeaip-play/t26/out/eval/eval-101-sim/{plan.json,report.md}`. Each run's full log (with the `[det]` lines): `/mnt/data/forgeaip-play/t26/out/msbench-pc/<run>/msbench-fixed.log` for runs on the PC (the folder named in the run's `err`, line `msbench-pc: result in ...`), `/mnt/data/forgeaip-play/t26/out/simci-*/` for runs on the VPS.
- The script exited 3 because of the `d/old` conclusion (NOT REPRODUCIBLE) and the `d` comparison that depends on it.

### Conclusions as the script made them, and the rules applied

| condition | what the script says | rule |
|---|---|---|
| a, region, 4 bots | old median 16.9 (15.3 to 25.8), sweep 800.8 (799.9 to 806.5); sweep is higher, paired +784.0 (+774.5 to +791.2), n=5 | not in the rule |
| b, whole blueprint, 12 bots | old median 146.5 (94.0 to 159.2), sweep 817.0 (635.2 to 890.9); **sweep is higher**, paired +670.4 (+475.9 to +769.9), n=5 | rule 1: **met** |
| c, natural terrain, 4 bots | old median 18.0 (14.7 to 19.6), sweep 20.0 (17.6 to 20.1); sweep is higher, paired +2.1 (+0.4 to +2.8), n=5. Wrong cells median: sweep 130, old 241 (sweep is 46 % below, not above) | rule 3: **met** (rate not lower, wrong cells not more than 5 % above) |
| d, build_ci, 8 bots | `d/old`: **NOT REPRODUCIBLE** (seed 1: `f362767bad65a83a` and `81c54f53b4b46790`); `d/sweep` median 50.0 (47.7 to 54.4); the comparison: NOT REPRODUCIBLE, no number. Wrong cells median: sweep 627, old 722 | rule 2: **no number from the script** (see below) |

**Recommendation: not decided.** Rules 1 and 3 are met. Rule 2 has no number from the script, because the old arm of `d` is NOT REPRODUCIBLE and the script gives no comparison. Rule text and the script's conclusion are the ones fixed before the run and are not changed. The rules page named INCONCLUSIVE as the case that makes the answer "not decided" and did not name NOT REPRODUCIBLE; I treat it the same way, because a conclusion without a number is not a conclusion (the report's own convention, `EVALUATION-v1.md`). Read literally the rule's two tests would also hold on the figures that are there (the comparison line is not `sweep is lower`; wrong cells 627 against 722), and the five paired differences in `d`'s rate are all positive (+5.4, +5.8, +7.6, +6.9, +2.6 on seeds 1 to 5, from the run table below), but that is not the script's conclusion and does not settle the recommendation. To close it, `d/old` seed 1 (and a repeat of it) has to be run again and the `[det]` difference understood (finding 1); the default stays `BUILD_SWEEP` off in this task.

### Against the earlier single-run figures

| earlier figure (HANDOFF 2026-12-16, one run each) | new range (min to max of 5 valid seeds) | inside? |
|---|---|---|
| whole blueprint, 12 bots, old builder: 138 | b/old 94.0 to 159.2 | **inside** |
| whole blueprint, 12 bots, sweep builder: 522 | b/sweep 635.2 to 890.9 | **outside** (below every new run; the new median is 817.0) |
| whole blueprint, 24 bots, sweep builder: 643 | not run (12 bots only) | not comparable |
| region, 4 bots, Rust server: 404.8 (sweep builder, "part of A1") | a/sweep 799.9 to 806.5; a/old 15.3 to 25.8 | **outside both** (half of the new sweep figure, 24 times the old one) |
| build_ci, sweep builder, wrong cells: 919 to 1,078 in 5 runs; main 921 | d/sweep wrong 511 to 863 (median 627); d/old wrong 675 to 891 (median 722) | **outside** (both arms lie below 919; 921 is above the largest old value, 891) |

The earlier figures are single runs of earlier trees, and the 404.8 of the region and the build_ci wrong cells came from other settings (region part, bots, tool volume, game minutes) than this plan's; so a difference says "the earlier number does not describe this plan", not that either is wrong.  The 404.8 falls between the two arms of `a` and none of the 10 runs of `a` is near it.

### Findings (code under test was not changed)

1. **`d/old` seed 1 is not reproducible by `[det]`, with an equal outcome.** Both runs were on the PC, same commit, same tool volume: `1.sample.1` `[det] f362767bad65a83a (ticks 37144 ...)` (`/mnt/data/forgeaip-play/t26/out/msbench-pc/1217-212951-b8-e5w08-8c709cba0d77/msbench-fixed.log`) and `1.repro.1` `[det] 81c54f53b4b46790 (ticks 37150 ...)` (`.../1217-230827-b8-ej37p-8c709cba0d77/msbench-fixed.log`). MSBENCH and RESULT lines of the two are identical (placed=1347, right_server=1346, wrong_server=562, `wrong=675 unbuilt=553 misplaced=9 extra=113`, containers 24/24). All 15 periodic `[det] t=` hashes of the two logs are equal; they differ in the `[det] a request during a grant at <ms>` lines (the first log has five of them, at 1119950, 1207200, 1328150, 1809950 and 1856650 ms (the last is `Stop`); the second has three, at 1119750, 1328200 and 1856950 ms (`Stop`)) and so in the final hash and tick count (37144 against 37150). The seven other conditions' repeats had equal hashes (rows of the report's reproducibility list). Not investigated further here.
2. **Fields the report shows as `n/a`:** `strokes given up` (`sweepGivenUp`) is n/a for all eight conditions, and `longest stall` is n/a for every old-builder arm, so those two columns say nothing about the old builder, and strokes given up cannot be compared. `longest stall` of the sweep arms: a 92 s, b 106 s, c **1,543 s**, d 99 s (maximum over the five runs, in the unit of the report's `longest_stall_s` field, game or wall time not checked here; the 1,543 s of c is far longer than the others and the rate does not show it).
3. **Contents of containers:** whole blueprint, old: 1,117 of 1,121 wrong, almost all `not_placed` (median 1,116); sweep: 1,121 of 1,121 wrong, `not_placed` 973, `empty` 148, `wrong_items` 15. Region: old 69 of 69 not placed, sweep 41 of 69 wrong (39 empty). build_ci: 23 of 24 wrong in the old arm, 20 of 24 in the sweep arm. In neither builder does any whole-blueprint run fill a container correctly.
4. **Extra cells are higher in the sweep arms** of a (380 against 0), b (2,116 against 236) and d (316 against 209); the sweep arm's `misplaced` is also much higher in a (243 against 8). The rate counts right cells only, so it does not show this.
5. **Region, old builder:** 15 to 26 per crew game minute, with 25,949 of the region's cells unbuilt after 30 game minutes in all five seeds and no container placed; it is a result of this plan's settings (4 bots, `CAP=60`, `EARLY=0`, start seeds 1 to 5), not compared with an earlier old-builder figure, as there is none.

### The report, unedited (`report.md`, copied by the script's output)

```text
# Evaluation report

Metric: new right cells per crew game minute (the server judge's count, valid runs only). Intervals: 95 % bootstrap of the median, 10000 resamples.
With 5 runs or fewer such an interval is close to the smallest and the largest value: with 3, "higher" means no more than that all 3 pairs had the same sign.

## Conditions

| condition | tool | valid / started | commit | hosts | min | median | max | 95 % interval |
|---|---|---|---|---|---|---|---|---|
| a/old | msbench | 5 / 5 | a95c4c5a | pc, vps | 15.3 | 16.9 | 25.8 | 15.3 to 25.8 |
| a/sweep | msbench | 5 / 5 | a95c4c5a | pc, vps | 799.9 | 800.8 | 806.5 | 799.9 to 806.5 |
| b/old | msbench | 5 / 5 | a95c4c5a | pc, vps | 94.0 | 146.5 | 159.2 | 94.0 to 159.2 |
| b/sweep | msbench | 5 / 5 | a95c4c5a | pc, vps | 635.2 | 817.0 | 890.9 | 635.2 to 890.9 |
| c/old | msbench | 5 / 5 | a95c4c5a | pc, vps | 14.7 | 18.0 | 19.6 | 14.7 to 19.6 |
| c/sweep | msbench | 5 / 5 | a95c4c5a | pc, vps | 17.6 | 20.0 | 20.1 | 17.6 to 20.1 |
| d/old | msbench | 5 / 5 | a95c4c5a | pc, vps | 42.6 | 45.0 | 48.6 | 42.6 to 48.6 |
| d/sweep | msbench | 5 / 5 | a95c4c5a | pc, vps | 47.7 | 50.0 | 54.4 | 47.7 to 54.4 |

## What stands there (median (min..max) over the valid runs)

| condition | wrong | unbuilt | misplaced | extra | containers wrong | longest stall s | strokes given up |
|---|---|---|---|---|---|---|---|
| a/old | 25959 (25690..26007) | 25949 (25682..26001) | 8 (6..12) | 0 (0..1) | 69 (69..69) | n/a | n/a |
| a/sweep | 2800 (2650..2878) | 2194 (2026..2227) | 243 (241..246) | 380 (355..421) | 41 (39..52) | 92 | n/a |
| b/old | 291662 (291191..293238) | 291259 (290802..292825) | 110 (75..176) | 236 (182..303) | 1117 (1091..1121) | n/a | n/a |
| b/sweep | 273361 (271184..278434) | 271219 (268815..276680) | 64 (19..279) | 2116 (1735..2158) | 1121 (1121..1121) | 106 | n/a |
| c/old | 241 (168..415) | 174 (77..372) | 20 (16..23) | 59 (20..71) | 0 (0..0) | n/a | n/a |
| c/sweep | 130 (101..523) | 57 (48..187) | 22 (12..38) | 59 (28..298) | 0 (0..0) | 1543 | n/a |
| d/old | 722 (675..891) | 535 (431..610) | 9 (9..15) | 209 (113..344) | 23 (19..24) | n/a | n/a |
| d/sweep | 627 (511..863) | 395 (261..464) | 5 (2..12) | 316 (97..394) | 20 (19..21) | 99 | n/a |

## Wrong containers by class (median (min..max))

| condition | empty | named | not_placed | wrong_block | wrong_items |
|---|---|---|---|---|---|
| a/old | 0 (0..0) | 0 (0..0) | 69 (69..69) | 0 (0..0) | 0 (0..0) |
| a/sweep | 39 (39..49) | 0 (0..0) | 2 (0..2) | 0 (0..0) | 0 (0..1) |
| b/old | 1 (0..1) | 0 (0..0) | 1116 (1089..1121) | 0 (0..1) | 0 (0..0) |
| b/sweep | 148 (96..258) | 0 (0..0) | 973 (847..1010) | 0 (0..1) | 15 (0..19) |
| c/old | n/a | n/a | n/a | n/a | n/a |
| c/sweep | n/a | n/a | n/a | n/a | n/a |
| d/old | 12 (10..15) | 0 (0..0) | 11 (7..12) | 0 (0..0) | 0 (0..0) |
| d/sweep | 14 (12..15) | 0 (0..0) | 6 (4..6) | 0 (0..0) | 0 (0..4) |

## Runs

| condition | seed | role | attempt | valid | value | state | containers | [det] |
|---|---|---|---|---|---|---|---|---|
| a/old | 1 | repro | 1 | yes | 15.3 | time_up | 69/69 | 9cfc51945197fba3 |
| a/old | 1 | sample | 1 | yes | 15.3 | time_up | 69/69 | 9cfc51945197fba3 |
| a/old | 2 | sample | 1 | yes | 21.7 | time_up | 69/69 | cf9be7a21ff12d1a |
| a/old | 3 | sample | 1 | yes | 15.5 | time_up | 69/69 | 99e165f8676e40c8 |
| a/old | 4 | sample | 1 | yes | 16.9 | time_up | 69/69 | cd013864ee42966e |
| a/old | 5 | sample | 1 | yes | 25.8 | time_up | 69/69 | d584bbaf635aa1cc |
| a/sweep | 1 | repro | 1 | yes | 806.5 | time_up | 39/69 | 6ea1743b27fc847f |
| a/sweep | 1 | sample | 1 | yes | 806.5 | time_up | 39/69 | 6ea1743b27fc847f |
| a/sweep | 2 | sample | 1 | yes | 801.5 | time_up | 41/69 | a6b89ca3dbac9c6c |
| a/sweep | 3 | sample | 1 | yes | 799.9 | time_up | 46/69 | df4a78c0e1412bc8 |
| a/sweep | 4 | sample | 1 | yes | 800.8 | time_up | 41/69 | 09fd63facde63e3d |
| a/sweep | 5 | sample | 1 | yes | 800.3 | time_up | 52/69 | cd4bdcd8a7519738 |
| b/old | 1 | repro | 1 | yes | 149.8 | time_up | 1117/1121 | af141ade88779214 |
| b/old | 1 | sample | 1 | yes | 149.8 | time_up | 1117/1121 | af141ade88779214 |
| b/old | 2 | sample | 1 | yes | 146.5 | time_up | 1118/1121 | 4155a998d06b2c33 |
| b/old | 3 | sample | 1 | yes | 159.2 | time_up | 1113/1121 | f2092b7b5a80dd6d |
| b/old | 4 | sample | 1 | yes | 94.0 | time_up | 1121/1121 | 89852cee14d6c697 |
| b/old | 5 | sample | 1 | yes | 121.0 | time_up | 1091/1121 | 0456b10b92005f68 |
| b/sweep | 1 | repro | 1 | yes | 751.3 | time_up | 1121/1121 | 34b71543a68a9d73 |
| b/sweep | 1 | sample | 1 | yes | 751.3 | time_up | 1121/1121 | 34b71543a68a9d73 |
| b/sweep | 2 | sample | 1 | yes | 817.0 | time_up | 1121/1121 | e1ac033e3b08cd0c |
| b/sweep | 3 | sample | 1 | yes | 635.2 | time_up | 1121/1121 | 618a4ff0aebd785f |
| b/sweep | 4 | sample | 1 | yes | 831.5 | time_up | 1121/1121 | dc73bfcf107c445d |
| b/sweep | 5 | sample | 1 | yes | 890.9 | time_up | 1121/1121 | 84bdd2cfb5f7332e |
| c/old | 7909747904445256419 | repro | 1 | yes | 19.6 | time_up | 0/0 | 1fcc6a3490c97c55 |
| c/old | 1138 | sample | 1 | yes | 19.4 | time_up | 0/0 | 6d5dd62e4a2e2d74 |
| c/old | 1391 | sample | 1 | yes | 18.0 | time_up | 0/0 | 552f1903f4cdf9b5 |
| c/old | 1910909542698516191 | sample | 1 | yes | 14.7 | time_up | 0/0 | 32c41377991bcd87 |
| c/old | 7909747904445256419 | sample | 1 | yes | 19.6 | time_up | 0/0 | 1fcc6a3490c97c55 |
| c/old | 8573729881198107154 | sample | 1 | yes | 17.6 | time_up | 0/0 | 19138896b3ba6733 |
| c/sweep | 7909747904445256419 | repro | 1 | yes | 20.0 | time_up | 0/0 | 6d94748517d56247 |
| c/sweep | 1138 | sample | 1 | yes | 20.0 | time_up | 0/0 | bf533ac02eeefe71 |
| c/sweep | 1391 | sample | 1 | yes | 20.1 | time_up | 0/0 | 026b9a9a5983196b |
| c/sweep | 1910909542698516191 | sample | 1 | yes | 17.6 | time_up | 0/0 | a3f63bb2dcc49625 |
| c/sweep | 7909747904445256419 | sample | 1 | yes | 20.0 | time_up | 0/0 | 6d94748517d56247 |
| c/sweep | 8573729881198107154 | sample | 1 | yes | 20.0 | time_up | 0/0 | 94e5c21db248d4a0 |
| d/old | 1 | repro | 1 | yes | 44.6 | time_up | 24/24 | 81c54f53b4b46790 |
| d/old | 1 | sample | 1 | yes | 44.6 | time_up | 24/24 | f362767bad65a83a |
| d/old | 2 | sample | 1 | yes | 48.6 | time_up | 23/24 | 3ef333504c1d34d1 |
| d/old | 3 | sample | 1 | yes | 45.0 | time_up | 19/24 | c65ea1a15e496d68 |
| d/old | 4 | sample | 1 | yes | 42.6 | time_up | 22/24 | 521c3186cbb8946e |
| d/old | 5 | sample | 1 | yes | 45.1 | time_up | 23/24 | b48f91a2c3f07d2e |
| d/sweep | 1 | repro | 1 | yes | 50.0 | time_up | 21/24 | de1052574633bed8 |
| d/sweep | 1 | sample | 1 | yes | 50.0 | time_up | 21/24 | de1052574633bed8 |
| d/sweep | 2 | sample | 1 | yes | 54.4 | time_up | 20/24 | 030be6920ffb21a3 |
| d/sweep | 3 | sample | 1 | yes | 52.6 | time_up | 20/24 | 1f603c4487e07485 |
| d/sweep | 4 | sample | 1 | yes | 49.5 | time_up | 19/24 | 5119a328bf784672 |
| d/sweep | 5 | sample | 1 | yes | 47.7 | time_up | 21/24 | 5ff292944e250dac |

## INVALID runs (0)

none

## Reproducibility (one simulated run per condition, twice)

- a/old: seed 1: 9cfc51945197fba3 and 9cfc51945197fba3
- a/sweep: seed 1: 6ea1743b27fc847f and 6ea1743b27fc847f
- b/old: seed 1: af141ade88779214 and af141ade88779214
- b/sweep: seed 1: 34b71543a68a9d73 and 34b71543a68a9d73
- c/old: seed 7909747904445256419: 1fcc6a3490c97c55 and 1fcc6a3490c97c55
- c/sweep: seed 7909747904445256419: 6d94748517d56247 and 6d94748517d56247
- d/old: seed 1: f362767bad65a83a and 81c54f53b4b46790 MISMATCH
- d/sweep: seed 1: de1052574633bed8 and de1052574633bed8

## Conclusions

CONCLUSION a/old: median 16.9 new right cells per crew game minute, 95 % interval 15.3 to 25.8 (n=5 simulated seeds)
CONCLUSION a/sweep: median 800.8 new right cells per crew game minute, 95 % interval 799.9 to 806.5 (n=5 simulated seeds)
CONCLUSION b/old: median 146.5 new right cells per crew game minute, 95 % interval 94.0 to 159.2 (n=5 simulated seeds)
CONCLUSION b/sweep: median 817.0 new right cells per crew game minute, 95 % interval 635.2 to 890.9 (n=5 simulated seeds)
CONCLUSION c/old: median 18.0 new right cells per crew game minute, 95 % interval 14.7 to 19.6 (n=5 simulated seeds)
CONCLUSION c/sweep: median 20.0 new right cells per crew game minute, 95 % interval 17.6 to 20.1 (n=5 simulated seeds)
CONCLUSION d/old: NOT REPRODUCIBLE: the [det] hashes of two equal runs differ (seed 1: f362767bad65a83a and 81c54f53b4b46790)
CONCLUSION d/sweep: median 50.0 new right cells per crew game minute, 95 % interval 47.7 to 54.4 (n=5 simulated seeds)
CONCLUSION a (sweep - old): sweep is higher: paired difference median +784.0 new right cells per crew game minute, 95 % interval +774.5 to +791.2 (n=5 pairs)
CONCLUSION b (sweep - old): sweep is higher: paired difference median +670.4 new right cells per crew game minute, 95 % interval +475.9 to +769.9 (n=5 pairs)
CONCLUSION c (sweep - old): sweep is higher: paired difference median +2.1 new right cells per crew game minute, 95 % interval +0.4 to +2.8 (n=5 pairs)
CONCLUSION d (sweep - old): NOT REPRODUCIBLE: see d/old
CONCLUSION overall: INCONCLUSIVE: 2 of 12 conclusions have no number
```
