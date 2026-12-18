# Unit 102-containers: why container contents are wrong (gaps or other items), TASK-20261218-102

The owner asked: are the chests that hold a large variety of items gaps left by failed moves, or are entirely different items being put in? This page answers with
counts from the Rust server and names the code path behind each foreign item.

## Answer

- **Most wrong containers are gaps, not other items.** 0 of 50 wrong-item containers of the whole main storage (eval-101 b-sweep seeds 1-3) and 0 of 45 in this
  unit's whole-blueprint runs held an item the blueprint does not ask for there. Every one was `short`. They are the blueprint's own sorter chests
  (x=206-207, y=-38, z=202-220 in the run's coordinates), which **the blueprint itself fills with 1 each of 15-27 different items**. A "variety" chest is
  the goal. The bots placed some of those items and missed the rest (n = 6-26 missing item types per chest).
- On the live creative world, the 43 "Materials: mainstorage-Original- (n/43)" double chests are the Helper's material stock for the main storage
  (`creative121/console-data/creative/helper.json`, `state.json` sites hm1-hm43). Each one holds many item types by design. That is very likely what was
  seen. The live world was read, not changed. No build job is in its state (jobs: 0), so no build log was available to check against.
- **Foreign items do occur, but only in the small CI-build blueprint**, and only in its item filters (hoppers). There were 4 in eval-101 (d-sweep seeds 4-5) and
  5 in this unit's before runs (3 runs of 10). They came in three ways:
  1. **Barriers ran down a filter.** The upper hopper (open) was filled before the lower one (locked) was full, so its barriers (and glass)
     ran down into the lower hopper: lower `foreign` (barrier 5-66), upper `short` or `empty`. Runs: cbs5 (3 containers), eval-101 d-sweep 4 and 5 (4).
     Code path: `BuildJob::contents_wait` (`rust/aipbot/src/build/job.rs`). An open hopper waited for the container it points at to stand filled,
     **except when that container is a hopper**. Fixed in 7e4fe66d: it waits for a lower hopper to be filled too. Test:
     `circuits::rules::tests::an_open_hopper_waits_for_the_hopper_it_points_at_to_be_filled`.
  2. **Scaffolding fell into a hopper.** In cbs2, the upper filter hopper 39,-10,2 holds 5 scaffolding and no barriers. Bd0h, wedged at 40,32,6, ran
     `unwedge` (`rust/aipbot/src/build/drive/out.rs` `unwedge`). That dug the blueprint's built scaffolding at 40,33,6, so the column above it popped
     (224 `[items] popped ... scaffolding` lines). The items fell onto the filter and the open hopper pulled them in. Fixed in 01661fa9: `unwedge` does
     not dig scaffolding. A bot can climb or drop through it.
  3. **cbo3 (old builder, before): hopper 46,-10,3 holds white_stained_glass x64 and activator_rail x1** (goal: glass x1, barrier x4). The host log
     has no fill attempt at 46,-10,3 and no hand-over or death near it. A whole stack of 64 suggests a stack lying above the hopper was pulled in
     (the hopper picks up items lying above it), but the source is **not identified**. With the hopper fix, the same seed (cao3) has no wrong
     container. Not proven to be fixed.
- Not found in any run: leftover or inventory deposits into blueprint containers (`work/bot/upkeep.rs` deposit, `build/drive/chests.rs`). Supply
  chests are not blueprint containers either: they stand outside the box, at 29,-60,5 and 29,-60,-1.
- The remaining `short` containers come from failed or partial moves. Example: cas1 39,-10,2 is missing 65 barriers. Bd0c fetched them
  (`supply trip for {"barrier":65}: got 65`), then found `no way to the stance` and kept them. The next bot found the stock short
  (`got 4; short 61`). That is a path failure (unit t4), not a content error.

## Counts per run

Classes are from `scripts/t26/judge.js` (`judgeContainers` with `itemDiff`):

- `short`: only goal item types, some fewer.
- `foreign`: an item type the goal does not have.
- `surplus`: only goal types, some more.
- `mixed`: some fewer and some more.
- `slots`: counts right, but the slots or names differ.

`surplus`, `mixed` and `slots` were 0 in every run and are left out of the table. Before = 28df15d8 (the judge only, Rust as on main-stage; bench
snapshot 4935573c). After = d14b0658 (+ hopper order; snapshot 4ab96f16). `*` = 01661fa9 (+ unwedge without scaffolding). Start seeds = `MS_START_SEED`.
Every run is VALID unless the table says otherwise.

CI-build (`tests/fixtures/CI-build.litematic`, 24 containers), `BOTS=8 GAME_MIN=90 CAP=90 EARLY=0`, on the PC:

| builder | seed | before not_placed / empty / short / foreign | after not_placed / empty / short / foreign |
|---|---|---|---|
| old | 1 | 2 / 20 / 0 / 0 | 2 / 20 / 0 / 0 |
| old | 2 | 4 / 20 / 0 / 0 | 4 / 20 / 0 / 0 |
| old | 3 | 3 / 8 / 1 / **1** | 3 / 6 / 0 / 0 |
| old | 4 | 3 / 9 / 1 / 0 | 3 / 9 / 1 / 0 |
| old | 5 | 9 / 13 / 0 / 0 | 9 / 13 / 0 / 0 |
| sweep | 1 | 1 / 12 / 0 / 0 | 1 / 7 / 1 / 0 |
| sweep | 2 | 0 / 10 / 1 / **1** | 0 / 9 / 0 / 0 |
| sweep | 3 | 4 / 7 / 0 / 0 | INVALID (wall cap, exit 137, no verdict; rerun cas3r also INVALID) |
| sweep | 4 | 2 / 8 / 3 / 0 | 2 / 6 / 0 / 0 |
| sweep | 5 | 0 / 13 / 0 / **3** | 0 / 15 / 2 / 0 |
| **sum, 10 runs** | | 28 / 120 / 6 / **5** | not summed (sweep 3 has no valid run) |
| **sum, the 9 seeds valid in both columns** | | 24 / 113 / 6 / **5** | 24 / 105 / 4 / **0** |

Whole main storage (300,650 cells, 1,121 containers), `BUILD_SWEEP=1 BOTS=12 GAME_MIN=60 CAP=90 NODE_HEAP=6000 CI_MEM=14g EARLY=0`, on the VPS (the PC was full):

| seed | before not_placed / empty / short / foreign | after not_placed / empty / short / foreign |
|---|---|---|
| 1 | 723 / 371 / 27 / 0 | 723 / 371 / 27 / 0 |
| 2 | 816 / 287 / 18 / 0 | 816 / 287 / 18 / 0 `*` |
| 3 | not finished (no verdict; log stops at 38 game min, stage survey) | not run |

eval-101 (judged again with the new classes from the `contents` lines of its logs, commit a95c4c5a / 8c709cba):

- b-sweep seeds 1, 2 and 3: short 19, 16 and 15; foreign 0.
- a-sweep seed 5: short 1 (sticky_piston).
- d-sweep seed 4: short 1, foreign 1. Seed 5: short 1, foreign 3. All four foreign containers are barriers in a lower filter hopper (cause 1).

In the whole blueprint, the before and after rows are equal: neither fix touches it. In CI-build, foreign goes from 5 to 0 on the same seeds. The other
changes in the after column (fewer `empty`, some `short` moved) follow from the changed fill order, which changes the rest of the run. The old builder's
seeds 1, 2, 4 and 5 are unchanged. Five runs per arm are a sample of one condition, not proof of a rate.

## Run folders

- CI-build: `/mnt/data/forgeaip-play/t26/out/msbench-pc/1218-19*-b8-{cbo,cao,cbs,cas}<seed>-*` (before trees `7b7baaf68d03`, after `fa25677801cc`). Each holds
  `msbench-fixed.log` (host log, judge lines `contents <at> <kind> want .. has ..`, all of them with `JUDGE_ALL=1`).  The sweep seed 3 runs `...-b8-cas3-fa25677801cc` and `...-b8-cas3r-f72bd5367ad5` ended `INVALID:wall_cap` (test exit 137): no classes.
- Whole: `/mnt/data/forgeaip-play/t26/out/simci-1218-2004-28df15d8-msbb12-s-wbs1`, `simci-1218-2050-d14b0658-msbb12-s-was1`,
  `simci-1218-2128-28df15d8-msbb12-s-wbs2`, `simci-1218-2205-01661fa9-msbb12-s-was2`, `simci-1218-2234-28df15d8-msbb12-s-wbs3` (unfinished).
- eval-101: `/mnt/data/forgeaip-play/t26/out/eval/eval-101-sim/runs/*/<seed>.sample.1` (their `err` names the log).

## What the judge reports now

`RESULT ... containers=not_placed:<n>,wrong_block:<n>,empty:<n>,wrong_items:<n>,short:<n>,foreign:<n>,surplus:<n>,mixed:<n>,slots:<n>,named:<n>`. The trial
JSON's `contents.cells` carry `class` and `diff` ([item, want, has] for each item whose count differs). `CONTENTS_DIFF=<file>` in the test's environment
writes every wrong container's entry to that file. Unit test: `tests/test_t26_validity_pure.js`, one case per class.

## Open

- **The fix 01661fa9 (unwedge does not dig scaffolding) has not been re-run yet.** Only the whole-blueprint seed 2 ran with it (equal to before, as that
  fix targets CI-build's cbs2 case). Phase 2's eval-102-sim measures it.
- Whole-blueprint seed 3 and CI-build sweep seed 3 (after) have no valid run.
- The source of cbo3's glass x64 + activator_rail is not identified (see above).
- `short` is the main remaining class: whole-blueprint sorter chests are filled only partly in 60 game minutes, and in CI-build filters are short where
  a bot holding the items finds no way to the stance (path work, t4).
