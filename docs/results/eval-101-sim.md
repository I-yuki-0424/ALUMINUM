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

(not run yet)
