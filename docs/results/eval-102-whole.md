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
| 2 | sweep, 1 | `1219-041058-b12-ex28z-dbf5e5e73963` | SWEEP_STATE | SWEEP_MIN | 4,896 at start / not judged yet | not yet | not yet |
| 3 | old, 2 | `1219-081445-b12-ex2old-dbf5e5e73963` | queued on the PC, not started | 0 | | | |
| 4 | sweep, 2 | `1219-081445-b12-ex2swp-dbf5e5e73963` | queued on the PC, not started | 0 | | | |
| - | sweep, 3 | not started | - | - | | | |

- **Run 1:** the msbench `rate` is 6.29 right cells per bot game minute. Times 12 bots, that is 75.5 per crew game minute.
- **The goal:** the whole blueprint in 300 game minutes needs 1,002 per crew game minute.
- **Run 1's projected finish** (`projected_min`, at its steady rate): 3,878.5 game minutes, about 65 game hours.

## How it was run

- **Code under test.** Branch `p102-whole` at `b81260be`; the msbench snapshot is `7cbc3105` (tree `dbf5e5e73963`).
  - That commit is `origin/main-stage` `22885bdb` (t2 to t5 merged) plus the plan file. No bot or server code changed.
  - **Since then**, `main-stage` gained `91d7bb4b`, the pickaxe keep-policy fix (PR 160, `rust/aipbot/src/build/{drive,mover}`). These runs do NOT have it.
  - All four runs use the same tree, so no arm mixes two commits.
- **Settings.** As the plan says: `BOTS=12 GAME_MIN=300 CAP=300 EARLY=0 NODE_HEAP=6000 BENCH_ENV=JUDGE_ALL=1` (+ `BUILD_SWEEP=1`), `BENCH_MODE=supply`, start seed as listed.
  - The runner set `CKPT=0` (`scripts/eval/run.sh` line 197: "the runner resumes by runs, not by checkpoints"). **No run has a checkpoint, so none can be resumed with `RESUME=`.**
    A run that is cut must start again from minute 0.
- **Container memory.**
  - Run 1 ran with `CI_MEM=14g`. Its whole container used 1.58 GiB at game minute 282 (one `docker stats` sample). The host's RSS at the end was 1,181 MB.
  - Runs 2 to 4 were changed to `CI_MEM=11g` on the PC before they started. With 14g, our run and another task's 6 GB msbench runs did not fit together in the PC's 50 % budget
    (17,997 MB). Run 2 had waited 3.5 h for a slot (see "What happened to the first attempt").
  - Run 2's container used 1.71 GiB at game minute 96.
  - Container memory does not change outputs unless the run runs out of memory. None did.
- **Host.** The owner's PC: 16 threads, 35 GB in WSL, `PC_SHARE` 50 %, 2 threads per run. Only one of our 14g or 11g runs fits beside other tasks' runs, so our runs ran
  one after the other, not two at once.

### What happened to the first attempt (04:09 to 08:04)

- The first agent started `scripts/eval/run.sh` at 04:09 (`EVAL_ONLY=b EVAL_PAR=2 MSBENCH_ON=pc`). That started run 1 (tag `exbcq`) and run 2 (tag `ex28z`) on the PC.
- Run 1 waited 124 min for room in the PC's shared budget, then ran from 06:17.
- Run 2 never got room: two 14g runs do not fit in 17,997 MB.
- When that agent ended (about 08:04), its VPS wrappers ended with it. Their PC jobs went on, because `msbench-pc.sh` starts them detached.
- The "233 minutes without a result" of the hand-over were 124 min of waiting and 109 min of running. Run 1 had reached game minute 282 by then.

### Bringing results back without the wrappers

- `scripts/sim/msbench-pc-fetch.sh JOB [STDOUT]` (new) does the wrapper's last step for a job whose wrapper is gone:
  - waits for the PC job's `rc`;
  - copies the job folder to `$AIP_DATA/t26/out/msbench-pc/JOB/`;
  - writes the MSBENCH and RESULT lines into the eval run's `stdout`.
  - While it waits, it writes `<epoch s> <game min>` to `wall.tsv` every minute. That file is the wall time per game minute below.
- One fetcher runs for each of the four PC jobs. Each is a systemd user unit (`p102w-fetch-<tag>`, from a copy of the script in
  `$AIP_DATA/t26/out/eval/eval-102-whole/fetch/`), so it outlives this agent:
  - `exbcq` → `runs/b-old/1.sample.1/stdout` (done: has its `RESULT`);
  - `ex28z` → `runs/b-sweep/1.sample.1/stdout`;
  - `ex2old` → `runs/b-old/2.sample.1/stdout`;
  - `ex2swp` → `runs/b-sweep/2.sample.1/stdout`.
- **Seed 2 order.** Runs 3 and 4 were queued on the PC by hand, with the env of runs 1 and 2 and `START_SEED=2`. Run 3 waits until run 2 holds its slot. Run 4 waits until run 3
  holds its slot. Each then waits in the shared budget.
  - Their eval records (`runs/b-old/2.sample.1/meta.json`, `runs/b-sweep/2.sample.1/meta.json`) were written by hand in the runner's format.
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
- Up to game minute 284: at most 24 s per game minute.
- Minutes 284 to 300: 68.5 s per game minute (1,096 s for 16 minutes, measured by the fetcher). This coincides with the closed-in loop below: each pass re-surveys the box.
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

1. **Minute 271: a bot closed in at a container loops until the end.** Bd0e cannot reach the materials from 50,-29,190, digs the built repeater beside it, gets out, re-surveys
   the box, and is closed in again:
   - 339 times in the last 29 game minutes ("closed in at 49 -28 190").
   - Each pass is a survey of the whole box (`surveys` 125 at minute 281, 175 at minute 286) and one escape (`escapes` 15 → 395).
   - Placement fell from about 100 to about 32 per crew game minute, and the wall time per game minute almost tripled.
   - From minute 292, Bd0l does the same at 241,-21,191 (32 times).
   ```
   [aipbot] [host] info job j1: Bd0e: no way to the materials at 17 -60 35 (no plan (no more cells, 4 cells from 50,-29,190, closest 50,-29,190 (0 temps); 297 packed_mud; goal solid/free over solid stands)); edge [["free:air",8],["solid:repeater(keep)",6],["solid:white_concrete(keep)",2]]
   [aipbot] [host] info job j1: Bd0e: dug the built repeater at 49,-29,190 on the way out (got back)
   [aipbot] [host] info job j1: Bd0e: closed in at 50 -29 190: out
   [aipbot] [host] info job j1: Bd0e: dug out of a closed part of the build; the box is surveyed again
   ```
2. **Minute 300: a fall death.** Bd0a died in the last game minute. The validity check still graded the run VALID: a fall is not on its list of breaches.
   ```
   [aipbot] [sim] death t360857 day 6000 Bd0a hit the ground too hard at 252,-60,175; hits since last death: fall/- x17 53.0
   ```
   - 16 `reflex fall` warnings fall in minute 300, against 2 in each 30-minute window from minute 150 to 299.
3. **Minute 278: a bot idle at the chests**, "nothing to claim" and then "cells not loaded", for the rest of the run:
   ```
   [aipbot] [host] info job j1: [stall] Bd0f no action for 72 s at 27.50,-59.00,-1.49 in wait: cells not loaded; controls none; guard held 0; ...
   ```
4. **From minute 31: material hand-overs fail and supply trips come back short.**
   - Hand-overs: `pool: ... failed (did not meet)`, `nothing left to spare`, `nothing picked up`.
   - Supply trips: `short {"white_concrete":704,"observer":191,...}`. This is the same supply shortage as in eval-102-sim.
   ```
   [aipbot] [host] info job j1: pool: Bd0b <- Bd0i {"repeater":4}: failed (did not meet) in 31 s
   [aipbot] [host] info job j1: Bd0c: supply trip for {"white_concrete":704,"dropper":21,...} (7 kinds, 24 free slots, chest 23,-60,31): got {"activator_rail":32}; short {"white_concrete":704,"dropper":21,"shroomlight":4,"comparator":25,"observer":191,"powered_rail":183}
   ```
5. **Minute 40 on: "no way" walks** (b and e causes) and evacuations that find no plan.
   - From minute 63, a 16-block fall without a bucket.
   - A container's contents cannot be set: minute 226, `set_contents: precondition_failed` (the box was not in the pack).
   - Minute 234: a built dropper was dug and became a place task again.
   ```
   [aipbot] [host] info job j1: Bd0j: evacuation failed (no plan (nodes, 30001 cells from 226,-41,196, closest 226,-41,196 (0 temps); 273 packed_mud; goal free/free over free))
   [aipbot] [host] warn Bd0j: reflex fall (16 blocks of air below), no bucket at 226.71 -43.11 196.5 by null last null (last dug 227,-42,196)
   ```

SWEEP_SECTION

## Who does what next

- **Runs 2 to 4 finish without this agent.**
  - Run 2 ends when it reaches game minute 300 or its 300-minute wall cap. The pace is in "Run 2".
  - Then runs 3 and 4 start, one after the other: about 2 to 4 h each.
  - The fetchers write their `stdout`.
  - Check: `grep -c '^RESULT' $AIP_DATA/t26/out/eval/eval-102-whole/runs/*/*/stdout`.
- **Seed 3 (sweep) was not started.** Start it after run 4, on the same tree, so it measures the same code:

  ```
  # from a checkout of b81260be (the same tree dbf5e5e73963)
  EVAL_MAIN_STORAGE=<main storage .litematic> EVAL_ONLY=b3 MSBENCH_ON=pc EVAL_PAR=1 scripts/eval/run.sh scripts/eval/plans/p102-whole.txt --label eval-102-whole
  ```

  - Do not run `run.sh` on this label while a seed-1 or seed-2 PC job has no `rc`. The runner would see those attempts as unfinished and start duplicates.
  - `run.sh` passes `CI_MEM=14g` from the plan. That does not fit beside another 6 GB run in the PC's budget, so the run may wait for hours.
- **A run cannot be continued.** `RESUME=` needs a checkpoint and `run.sh` sets `CKPT=0`.
  - To measure past a cut, run msbench directly with checkpoints:
    `MSBENCH_ON=pc PC_SHARE=50 CKPT=1 CKPT_MIN=30 BENCH_ENV="JUDGE_ALL=1 MS_OWN_SRC=1 [BUILD_SWEEP=1] START_SEED=N" MS_LITEMATIC=... BOTS=12 GAME_MIN=300 CAP=300 EARLY=0 NODE_HEAP=6000 CI_MEM=11g scripts/sim/msbench.sh`.
  - Then continue it with `RESUME=<ckpt id> GAME_MIN=300`, again with `MSBENCH_ON=pc`, because the checkpoint stays on the PC.
  - A checkpoint every 30 minutes also gives the server's right and wrong counts over time, which this page could not give.
- **Kill a run** by its exact container name only (`docker ps` on the PC; `sim-ci-<id>-msbb12[-s]-<tag>-msbench-fixed`), and only after its log is copied. Never use `pkill -f`.
