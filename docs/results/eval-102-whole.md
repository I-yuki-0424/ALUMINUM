# Whole main-storage build at 300 game minutes with 12 bots, old and sweep builder (plan 102 task t6d)

This page reports the runs of the whole main-storage blueprint (369 x 57 x 369, 300,650 non-air cells), with 12 bots for 300 game minutes (the 5-hour goal), for the old builder
and the sweep builder (`BUILD_SWEEP=1`). The runs used the Rust server (msbench, simulated) on the owner's PC. This is condition b of `scripts/eval/plans/p102-sim.txt`, run alone from
`scripts/eval/plans/p102-whole.txt` (label `eval-102-whole`).

**There is no conclusion on this page.** Each arm has at most one seed (n = 1). A CONCLUSION needs at least 5 valid seeds per arm (CLAUDE.md "Measurement validity"), so every
run is reported on its own:

- Figures marked "server" come from the server's judge, at the start and the end of a run only.
- `placed`, the builder's work queue and the sweep's given-up strokes are the builder's own count.

## Runs at a glance

| run | arm, start seed | PC job | end state | game min reached | server: right at start / end | new right cells per crew game minute | validity |
| :-- | :-- | :-- | :-- | --: | :-- | --: | :-- |
| 1 | old, 1 | `1219-040938-b12-exbcq-dbf5e5e73963` | time_up | 300 | 4,896 / 27,527 | 75.5 | VALID |
| 2 | sweep, 1 | `1219-041058-b12-ex28z-dbf5e5e73963` | running; may be cut by its wall cap at 13:45 (no `[validity] INVALID` line up to minute 145) | 145 at 10:24, 182 at 11:02 | 4,896 / not judged yet | none yet | none yet |
| 3 | old, 2 | `1219-081445-b12-ex2old-dbf5e5e73963` | queued on the PC, not started | 0 | | | |
| 4 | sweep, 2 | `1219-081445-b12-ex2swp-dbf5e5e73963` | queued on the PC, not started | 0 | | | |
| 5 | sweep, 1 (attempt 2, `CAP=600`) | queued on the PC behind run 4 (job in `$AIP_DATA/t26/out/msbench-pc/*-ex1sw2-*`) | queued, not started | 0 | | | |
| - | sweep, 3 | not started | - | - | | | |

- **Run 1:** the msbench `rate` is 6.29 right cells per bot game minute. Times 12 bots, that is 75.5 per crew game minute.
- **The goal:** the whole blueprint in 300 game minutes needs 1,002 per crew game minute.
- **Run 1's projected finish** (`projected_min`, at its steady rate): 3,878.5 game minutes, about 65 game hours.

## How it was run

- **Code under test.** Branch `p102-whole` at `b81260be`; the msbench snapshot is `7cbc3105` (tree `dbf5e5e73963`).
  - That commit is `origin/main-stage` `22885bdb` (t2 to t5 merged) plus the plan file. No bot or server code changed.
  - **Since then**, `main-stage` gained `91d7bb4b`, the pickaxe keep-policy fix (PR 160, `rust/aipbot/src/build/{drive,mover}`). These runs do NOT have it.
  - All five runs use the same tree, so no arm mixes two commits.
- **Settings.** As the plan says: `BOTS=12 GAME_MIN=300 CAP=300 EARLY=0 NODE_HEAP=6000 BENCH_ENV=JUDGE_ALL=1` (+ `BUILD_SWEEP=1`), `BENCH_MODE=supply`, start seed as listed.
  - The runner set `CKPT=0` (`scripts/eval/run.sh` line 197: "the runner resumes by runs, not by checkpoints"). **No run has a checkpoint, so none can be resumed with `RESUME=`.**
    A run that is cut must start again from minute 0.
- **Container memory.**
  - Run 1 ran with `CI_MEM=14g`. Its whole container used 1.58 GiB at game minute 282 (one `docker stats` sample). The host's RSS at the end was 1,181 MB.
  - Runs 2 to 4 were changed to `CI_MEM=11g` on the PC before they started. With 14g, our run and another task's 6 GB msbench runs did not fit together in the PC's 50 % budget
    (17,997 MB). Run 2 had waited from 04:11 to 08:37, about 4.4 h, without a slot. Its waiting job was stopped and queued again at 11g, and it got its slot at 08:39 (see "What happened to the first attempt").
  - Run 2's container used 1.71 GiB at game minute 96.
  - Container memory does not change outputs unless the run runs out of memory. None has, so far.
- **Host.** The owner's PC: 16 threads, 35 GB in WSL, `PC_SHARE` 50 %, 2 threads per run. Only one of our 14g or 11g runs fits beside other tasks' runs, so our runs ran
  one after the other, not two at once.

### What happened to the first attempt (04:09 to 08:04)

- The first agent started `scripts/eval/run.sh` at 04:09 (`EVAL_ONLY=b EVAL_PAR=2 MSBENCH_ON=pc`; `run.sh` at `b81260be` does not read `EVAL_ONLY`, and the plan holds only condition b anyway). That started run 1 (tag `exbcq`) and run 2 (tag `ex28z`) on the PC.
- Run 1 waited 124 min for room in the PC's shared budget, then ran from 06:17.
- Run 2 never got room: two 14g runs do not fit in 17,997 MB.
- When that agent ended (about 08:04), its VPS wrappers ended with it. Their PC jobs went on, because `msbench-pc.sh` starts them detached.
- The "233 minutes without a result" of the hand-over were about 124 min of waiting and 107 min of running. Run 1 had reached game minute 282 by then.

### Bringing results back without the wrappers

- `scripts/sim/msbench-pc-fetch.sh JOB [STDOUT]` (new) does the wrapper's last step for a job whose wrapper is gone:
  - waits for the PC job's `rc`;
  - copies the job folder to `$AIP_DATA/t26/out/msbench-pc/JOB/`;
  - writes the MSBENCH and RESULT lines into the eval run's `stdout`.
  - While it waits, it writes `<epoch s> <game min>` to `wall.tsv` every minute. That file is the wall time per game minute below.
- One fetcher runs for each of the five PC jobs. Each is a systemd user unit (`p102w-fetch-<tag>`, from a copy of the script in
  `$AIP_DATA/t26/out/eval/eval-102-whole/fetch/`), so it outlives this agent:
  - `exbcq` → `runs/b-old/1.sample.1/stdout` (done: has its `RESULT`);
  - `ex28z` → `runs/b-sweep/1.sample.1/stdout`;
  - `ex2old` → `runs/b-old/2.sample.1/stdout`;
  - `ex2swp` → `runs/b-sweep/2.sample.1/stdout`;
  - `ex1sw2` → `runs/b-sweep/1.sample.2/stdout` (run 5, added later; see "Who does what next").
- **Seed 2 order.** Runs 3 and 4 were queued on the PC by hand, with the env of runs 1 and 2 and `START_SEED=2`. Run 3 waits until run 2 holds its slot. Run 4 waits until run 3
  holds its slot. Each then waits in the shared budget.
  - Their eval records (`runs/b-old/2.sample.1/meta.json`, `runs/b-sweep/2.sample.1/meta.json`) were written by hand in the runner's format. The fetcher finishes a record as the runner's `finish()` does (`rc`, `host`, `det`, `wall_s`), and `report.py` reads it: run 1 shows as valid at 75.5.
- **Status:** `systemctl --user status 'p102w-fetch-*'`. Each unit's log is `fetch.log` in the VPS job folder.
- **Fetch a job by hand** if its unit is gone: `scripts/sim/msbench-pc-fetch.sh <PC job> $AIP_DATA/t26/out/eval/eval-102-whole/runs/<cond>/<seed>.sample.1/stdout`.
- **Report** once runs are in: `python3 scripts/eval/report.py $AIP_DATA/t26/out/eval/eval-102-whole`. Quote its CONCLUSION lines as they stand. With n ≤ 2 they say INCONCLUSIVE.

## Run 1: old builder, start seed 1 (VALID, time_up at 300)

```
MSBENCH bots=12 game_min=300.0 placed=22680 right=7483004 rate=6.29 ... wall_s=7950 speed=2.26 state=time_up steady=6.46 startup_s=512 temps_per_block=3.34 projected_min=3878.5
        right_server=27527 wrong_server=273123 right_start=4896 judged_share=1.000 valid=yes mode=supply end=time_up ... mv_noplan=1044 ... host_rss_mb=1181 pc_load=3.2 on=pc
RESULT validity=VALID progress=timeout correct=no wrong=274053 unbuilt=272739 misplaced=384 extra=930 containers_wrong=1074/1121 judged=cells+contents end=time_up
       containers=not_placed:1032,wrong_block:0,empty:9,wrong_items:33,short:33,foreign:0,surplus:0,mixed:0,slots:0,named:0
```

**Server, start and end:**
- Right cells: 4,896 at the start, 27,527 at the end, so 22,631 new.
- 273,123 of 300,650 cells are still wrong.
- 930 cells that must stay empty hold something (the packed_mud of temporary blocks).

**Containers by class (server judge, 1,121 in the blueprint):**
- 47 right.
- 1,032 not placed, 33 wrong items, 33 short, 9 empty.
- 0 of: wrong block, foreign, surplus, mixed, slots, named.

**Progress every 30 game minutes.**
- No checkpoints means the server judged only at minutes 0 and 300. The columns below come from the `[progress]` lines and are the builder's own count.
- `placed` is cumulative. `work.place` is the builder's queue of place tasks. `no plan` is cumulative `mvNoPlan`.
- The box `right` field of the progress lines changes only when a survey runs, so it is not shown.

| game min | placed | placed in the 30 min | work.place | escapes | stalls | no plan |
| --: | --: | --: | --: | --: | --: | --: |
| 30 | 5,128 | 5,128 | 286,281 | 0 | 17 | 242 |
| 60 | 8,159 | 3,031 | 283,112 | 0 | 17 | 281 |
| 90 | 10,164 | 2,005 | 281,020 | 2 | 18 | 313 |
| 120 | 12,493 | 2,329 | 278,600 | 9 | 19 | 355 |
| 150 | 14,167 | 1,674 | 276,920 | 11 | 19 | 420 |
| 180 | 15,469 | 1,302 | 275,560 | 11 | 20 | 457 |
| 210 | 17,288 | 1,819 | 273,789 | 13 | 20 | 525 |
| 240 | 18,811 | 1,523 | 272,187 | 15 | 20 | 565 |
| 270 | 21,713 | 2,902 | 269,234 | 15 | 20 | 615 |
| 300 | 22,680 | 967 | 268,744 | 395 | 28 | 1,044 |

- **Right cells per crew game minute:** 75.5 over the whole run (server, start to end).
- **Builder's own count:** 75.6 placed per crew game minute. Over the last 30 minutes it fell to 32.

**Wall time.**
- 7,950 s for the 300 game minutes: 26.5 s per game minute on average.
- Up to game minute 284: 24 s per game minute on average (6,805 s for 284 minutes).
- Minutes 284 to 300: 68.5 s per game minute (1,096 s for 16 minutes, measured by the fetcher). This coincides with the closed-in loop below: each pass re-surveys the box.
- From the host's `[host] sim t=... game=...` lines: game minute 6 at 65 s, 37 at 485 s, 70 at 905 s, 101 at 1,325 s, 131 at 1,865 s, 162 at 2,586 s, 193 at 3,306 s,
  223 at 4,087 s, 253 at 4,869 s, 283 at 6,136 s.
  - That is about 13 to 14 s per game minute up to minute 101, 18 s from 101 to 131, 23 to 26 s from 131 to 253, and 42 s from 253 to 283.
- The PC's mean 1-minute load average during the run was 3.2.

**Stalls and pauses.**
- 28 `[stall]` lines. The longest is 74 s without action (Bd0f, minutes 278 to 298, "wait: cells not loaded", at the chests).
- The host's pause table (`[pauses]`, whole run): 267 pauses, 10,637 bot-seconds. The largest are:
  - "wait: nothing to claim": 9 pauses, 5,268 s;
  - "wait: the supply read": 11 pauses, 4,596 s.
- 21 place tasks were parked after repeated "no way to the stance".

**Path failures** (`python3 -I scripts/sim/path_report.py <log>`): 1,346 `[path]` lines, 1,183 "no plan (" messages.

| cause | meaning | searches | distinct bot+start |
| :-- | :-- | --: | --: |
| b | node/time limit | 609 | 138 |
| d | walled in (may not break or build) | 389 | 31 |
| e | goal impossible | 305 | 114 |
| f | view disagrees with body | 43 | 9 |

- By purpose: b/walk 609, d/container 352, d/supply 6, d/walk 31, e/supply 4, e/walk 301, f/container 43.
- 345 of the 352 d/container searches fall in minutes 270 to 300. 344 of them are Bd0e's (late fault 1 below).

**Faults first seen after game minute 30** (the minute is that of the last `[progress]` line before the log line):

1. **A bot closed in loops until the end (first seen at minute 60, endless from minute 271).** Bd0c is closed in 11 times from minute 60 and gets out each time. From minute 271 Bd0e cannot reach the materials from 50,-29,190. It digs the built repeater beside it, gets out, re-surveys
   the box, and is closed in again:
   - 339 times in the last 29 game minutes ("closed in at 49 -28 190").
   - Each pass is a survey of the whole box (`surveys` 125 at minute 281, 175 at minute 286) and one escape (`escapes` 15 → 395).
   - Placement fell from about 100 to about 32 per crew game minute, and the wall time per game minute almost tripled.
   - From minute 281, Bd0l does the same at 243,-25,190 and then 241,-21,191 (38 times).
   ```
   [aipbot] [host] info job j1: Bd0e: no way to the materials at 17 -60 35 (no plan (no more cells, 4 cells from 50,-29,190, closest 50,-29,190 (0 temps); 297 packed_mud; goal solid/free over solid stands)); edge [["free:air",8],["solid:repeater(keep)",6],["solid:white_concrete(keep)",2]]
   [aipbot] [host] info job j1: Bd0e: dug the built repeater at 49,-29,190 on the way out (got back)
   [aipbot] [host] info job j1: Bd0e: closed in at 50 -29 190: out
   [aipbot] [host] info job j1: Bd0e: dug out of a closed part of the build; the box is surveyed again
   ```
2. **Minute 300: a fall death.** Bd0a died in the last game minute. The run stays VALID: a fall is one of build_t's own causes (`OWN_CAUSES` in `scripts/t26/validity.js`), a FAIL that stays in the rate, not a breach.
   ```
   [aipbot] [sim] death t360857 day 6000 Bd0a hit the ground too hard at 252,-60,175; hits since last death: fall/- x17 53.0
   ```
   - `reflex fall` warnings per 30-minute window: 36 in 0 to 29, 2 in 60 to 89, 1 each in 150, 210 and 270, and 8 in minute 300.
3. **Minute 278: a bot idle at the chests**, "nothing to claim" and then "cells not loaded", for the rest of the run:
   ```
   [aipbot] [host] info job j1: [stall] Bd0f no action for 72 s at 27.50,-59.00,-1.49 in wait: cells not loaded; controls none; guard held 0; ...
   ```
4. **From minute 31: material hand-overs fail and supply trips come back short.**
   - Hand-overs: `pool: ... failed (did not meet)`, `nothing left to spare`, `nothing picked up`.
   - Supply trips: `short {"white_concrete":704,"observer":191,...}`.
   ```
   [aipbot] [host] info job j1: pool: Bd0b <- Bd0i {"repeater":4}: failed (did not meet) in 31 s
   [aipbot] [host] info job j1: Bd0c: supply trip for {"white_concrete":704,"dropper":21,...} (7 kinds, 24 free slots, chest 23,-60,31): got {"activator_rail":32}; short {"white_concrete":704,"dropper":21,"shroomlight":4,"comparator":25,"observer":191,"powered_rail":183}
   ```
5. **Minute 40 on: "no way" walks** (b and e causes) and evacuations that find no plan.
   - A container's contents cannot be set: minute 226, `set_contents: precondition_failed` (the box was not in the pack).
   - Minute 234: a built dropper was dug and became a place task again.
   ```
   [aipbot] [host] info job j1: Bd0j: evacuation failed (no plan (nodes, 30001 cells from 226,-41,196, closest 226,-41,196 (0 temps); 273 packed_mud; goal free/free over free))
   [aipbot] [host] warn Bd0j: reflex fall (16 blocks of air below), no bucket at 226.71 -43.11 196.5 by null last null (last dug 227,-42,196)
   ```

## Run 2: sweep builder, start seed 1 (running; snapshot at game minute 145, 10:24)

**State at the snapshot.**
- The run started at 08:39 and is still running on the PC. It had no RESULT yet, so there is no server count past the start and no rate.
- Server at the start: `[judge] start: 4896/300650 of the blueprint's non-air cells right` (the same site as run 1).
- **Whether it reaches minute 300 is open.** Later sample: game minute 182 at 11:02.
  - Wall time per 30 game minutes: 120 to 150 took 45.5 min (91 s per game minute, during the closed-in loop); 150 to 180 took 27.6 min (55 s).
  - Its wall cap (`CAP=300`, set by the plan) ends the container at about 13:45 (it started at 08:45). At 55 s per game minute it reaches 300 at about 12:50; at 95 s it is cut near minute 250.
  - A run cut by the wall cap ends `valid=no why=wall_cap end=hung` (msbench.sh header): INVALID, no rate.
  - With `CKPT=0` it cannot be continued, so it would have to run again from minute 0 with a larger `CAP`.
  - The fetcher brings back whatever it ends with.

**Progress every 30 game minutes** (`[progress]` lines, builder's own count):
- `placed` is the first `placed` of the stats; the MSBENCH line will give the final one.
- `work.place` is the old builder's queue. The sweep hands it the cells it gives up ("go to the rest").

| game min | placed | placed in the window | work.place | escapes | no plan | wall time for the 30 min |
| --: | --: | --: | --: | --: | --: | :-- |
| 30 | 25,521 | 25,521 | - | 0 | 25,246 | 8.5 min (17.0 s per game min) |
| 60 | 35,386 | 9,865 | 170,883 | 0 | 66,844 | 14.8 min (29.7 s) |
| 90 | 41,462 | 6,076 | 170,883 | 0 | 67,378 | 18.1 min (36.1 s) |
| 120 | 43,589 | 2,127 | 241,386 | 49 | 76,090 | 24.4 min (48.8 s) |
| 145 | 43,976 | 387 (25 min) | 244,947 | 293 | 87,086 | about 95 s per game min since minute 124 |

- **Fast start.** Up to minute 30 the sweep placed 25,521 cells, about 850 per crew game minute (builder's own count). That is five times run 1's first 30 minutes (5,128) and 1.1 times run 1's whole 300 minutes (22,680).
  - The server has not judged these cells.
- **Then it stalls.** Placement falls to almost nothing after about minute 95: 41,909 at minute 96, 43,976 at minute 145.

**Strokes given up** (builder's own count, minutes 0 to 145): 906 strokes with 219,026 cells. Their cells go to the old builder's queue ("the rest").

| reason | strokes | cells |
| :-- | --: | --: |
| noItem (no such item to be had) | 718 | 193,314 |
| blocked (no floor at the stance) | 89 | 12,268 |
| noWay (no plan to the stroke) | 99 | 13,444 |

- noItem by 30-minute window: 278 in 0 to 29, 291 in 30 to 59, 0 in 60 to 89, 149 in 90 to 119.
- The largest single one, at minute 94: `sweep: stroke 302 given up (noItem), 2132 cells in [3, 45, 185]..[166, 49, 189] go to the rest: no dropper`.

**Path failures** (`path_report.py` on the log up to minute 145): 87,171 `[path]` lines, 82,819 "no plan (" messages.

| cause | meaning | searches | distinct bot+start |
| :-- | :-- | --: | --: |
| b | node/time limit | 1,752 | 672 |
| c | shut in, no temporary blocks | 83,828 | 300 |
| d | walled in (may not break or build) | 97 | 48 |
| e | goal impossible | 1,485 | 364 |
| f | view disagrees with body | 9 | 1 |

- By purpose: c/supply 71,090, c/down 8,704, c/stroke 3,368, e/stroke 1,328, b/stroke 1,226, b/walk 524, c/container 295, c/climb 256.
- **Mostly one bot, from the start.** 66,685 of the c searches are Bd0b at one start, 205,-16,166. Its `[path]` lines from there run from minute 23 to minute 50.
  - The same bot logs 5,448 `fetch` and `refill: no free cell beside the bot for a box` (1,533 in minutes 0 to 29, 3,915 in 30 to 59).
  - The only `[stall]` line of the run is this bot: 61 s at minute 47.
  - Later, 4,561 more at 156,-33,142 (minutes 93 to 97).
- This started before minute 30, so it is not a late fault. It is the shut-in bot of REMAINING-WORK R2.

**Faults first seen after game minute 30:**

1. **Minute 115: a closed-in loop, the same as run 1's late fault 1.** Bd0i cannot reach the materials, digs a built block beside it, gets out, and the whole box is surveyed
   again:
   - 295 times by minute 145 (49 re-surveys in minutes 90 to 119, 246 in 120 to 145).
   - Each survey writes about 3,000 `support cycle` lines.
   - The wall time rose from 49 to about 95 s per game minute at the same time.
   ```
   [aipbot] [host] info job j1: Bd0i: no way to the materials at 29 -60 39 (no plan (no more cells, 1464 cells from 218,-24,295, closest 215,-24,188 (0 temps); 0 null; goal solid/free over solid stands))
   [aipbot] [host] info job j1: Bd0i: dug the built smooth_quartz_slab at 218,-24,294 on the way out (got back)
   [aipbot] [host] info job j1: Bd0i: closed in at 218 -24 295: out
   [aipbot] [host] info job j1: Bd0i: dug out of a closed part of the build; the box is surveyed again
   ```
2. **Minute 31 on: strokes given up for want of an item** (table above).
   - The sweep found no dropper, redstone_torch, repeater, iron_door, glowstone, ... to fetch for them.
   - It logs "no dropper to be had" at minute 94.
   - Whether the stock lacks these items or the bots could not reach the boxes holding them was not checked.
3. **Minute 51 on: containers' contents cannot be filled.** Many bots (Bd0l, Bd0c, Bd0i, Bd0b, Bd0h, Bd0e, ...) find no way to the containers at 206,-38,202..216 (`finds no way to fill contents@206,-38,...`),
   repeatedly up to the snapshot.
   ```
   [aipbot] [host] info job j1: sweep: Bd0l finds no way to fill contents@206,-38,216:deepslate_brick_slab: no plan (nodes, 40001 cells from 77,-54,146, closest 198,-38,161 (33 temps); 91 packed_mud; goal solid/free over free)
   ```
4. **Minute 51 and 63: evacuations.**
   - Minute 51: Bd0a "nothing done for 4 min", and its evacuation finds no plan.
   - Minute 63: Bd0j leaves a 36-high column at 402,195, outside the box.
   ```
   [aipbot] [host] info job j1: Bd0a: evacuation failed (no plan (nodes, 30001 cells from 204,-60,184, closest 204,-60,184 (0 temps); 181 packed_mud; goal free/free over solid stands))
   ```
- No death up to the snapshot.

## Comparison of the two seed-1 runs (n = 1 each: no conclusion)

- **Different end points.**
  - Run 1 ended at minute 300 with 75.5 new right cells per crew game minute (server).
  - Run 2 has no server figure yet. Up to minute 145, its own count of placed blocks is about twice run 1's whole run (43,976 against 22,680).
- **The same failure.** Both runs fall into the same closed-in, dig-out, re-survey loop late in the run: run 1 at minute 271, run 2 at minute 115.
  - In run 1 it coincides with placement falling to a third and the wall time per game minute nearly tripling.
  - In run 2, placement was already flat from about minute 96 and the wall time already at 49 s per game minute before the loop. The loop coincides with the further rise to about 95 s.
- **One seed per arm says nothing about a difference.** The paired comparison needs 5 seeds per arm, and the report's CONCLUSION lines say INCONCLUSIVE (below).

## The script's conclusions (as they stand at 10:30; `python3 scripts/eval/report.py $AIP_DATA/t26/out/eval/eval-102-whole`)

```
CONCLUSION b/old: INCONCLUSIVE: 1 valid simulated seeds of 2 planned; at least 5 needed
CONCLUSION b/sweep: INCONCLUSIVE: 0 valid simulated seeds of 2 planned; at least 5 needed
CONCLUSION b3/sweep: INCONCLUSIVE: 0 valid simulated seeds of 1 planned; at least 5 needed
CONCLUSION b (sweep - old): INCONCLUSIVE: 0 paired simulated seeds; at least 5 needed
CONCLUSION overall: INCONCLUSIVE: 4 of 4 conclusions have no number
```

## Who does what next

- **Runs 2 to 4 finish without this agent.**
  - Run 2 ends when it reaches game minute 300 or its 300-minute wall cap (about 13:45). The pace is in "Run 2".
  - Then runs 3 and 4 start, one after the other.
    - Run 3 (old) has `CAP=300`: its env was read at about 08:40, before the change.
    - Run 4 (sweep) has `CAP=600`, changed in its env before it started, because the sweep cannot reach minute 300 in 300 wall minutes at run 2's pace.
    - Runs 3 and 4 could take until about 01:00 the next day.
  - Fetchers wait up to 40 h (`FETCH_MAX_H=40`).
  - Run 5 (sweep seed 1 again, `CAP=600`, record `runs/b-sweep/1.sample.2`, attempt 2, fetcher `p102w-fetch-ex1sw2`, 60 h) starts when run 4 holds its slot.
    It gives seed 1 a valid sweep run to pair with run 1, if run 2 ends INVALID at its cap.
  - The fetchers write their `stdout`.
  - Check: `grep -c '^RESULT' $AIP_DATA/t26/out/eval/eval-102-whole/runs/*/*/stdout`.
- **Seed 3 (sweep) was not started.**
  - `b81260be` has no `EVAL_ONLY` in `scripts/eval/run.sh`, so running the runner on this label would also start retries of every condition it finds missing or invalid.
  - Queue it on the PC as runs 3 and 4 were:
    1. Copy the env of run 4 (`$AIP_DATA/t26/out/msbench-pc/1219-081445-b12-ex2swp-dbf5e5e73963/env`) with `MS_TAG=ex3swp` and `START_SEED=3`.
    2. Write it to `/root/aip/data/msb/jobs/<MMDD-HHMMSS>-b12-ex3swp-dbf5e5e73963/env` on the PC.
    3. Start it in `/root/aip/data/msb/trees/dbf5e5e73963` with `setsid nohup bash scripts/sim/msbench-pc.sh --on-pc <job dir> > <job dir>/outer 2>&1 < /dev/null &`.
    4. Write a record `runs/b3-sweep/3.sample.1/meta.json` like run 4's, with condition `b3/sweep`.
    5. Start a fetcher (`systemd-run --user ... scripts/sim/msbench-pc-fetch.sh <job> <record>/stdout`).
  - The tree `dbf5e5e73963` stays on the PC for 3 days after its last use (`msbench-pc.sh` removes older trees).
- **A run cannot be continued.** `RESUME=` needs a checkpoint, and `run.sh` sets `CKPT=0`.
  - To measure past a cut, run msbench directly with checkpoints, from a checkout of `b81260be` (the tree `dbf5e5e73963`; HEAD of this branch is a different tree after the merge):
    `MSBENCH_ON=pc PC_SHARE=50 CKPT=1 CKPT_MIN=30 MS_START_SEED=N BENCH_ENV="JUDGE_ALL=1 MS_OWN_SRC=1 [BUILD_SWEEP=1]" MS_LITEMATIC=... BOTS=12 GAME_MIN=300 CAP=600 EARLY=0 NODE_HEAP=6000 CI_MEM=11g scripts/sim/msbench.sh`.
  - Then continue it with `RESUME=<ckpt id> GAME_MIN=300`, again with `MSBENCH_ON=pc`, because the checkpoint stays on the PC.
  - A checkpoint's `harness.json` holds `placed` and `right` (`scripts/t26/build_t.js`). Whether its `right` is the server's judged count was not checked.
- **Kill a run** by its exact container name only (`docker ps` on the PC; `sim-ci-<id>-msbb12[-s]-<tag>-msbench-fixed`), and only after its log is copied. Never use `pkill -f`.
