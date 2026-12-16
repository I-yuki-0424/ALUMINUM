# MS bench: builder throughput on the owner's main storage, on the Rust server (TASK-20261212-097, 2026-12-12)

`scripts/sim/msbench.sh` runs `build_t.js` on a superflat world of the Rust server with the owner's 369 x 57 x 369 main storage blueprint and prints two lines: the numbers (blocks placed per bot-minute of game time) and, last, the verdict (`RESULT`, section "The verdict line and the exit code").
**Since TASK-20261215-100 (2026-12-15, CLAUDE.md "Measurement validity")** `rate` and `steady` count cells the SERVER confirms (right at the end minus right at the start) and only a valid run has them
(`valid=no`: `rate=none why=<reason>`, exit 5); `JUDGE` is on by default (`1` = cells and containers since TASK-20261216-101; it was `cells`); every rate below without `right_server=` is the **builder's own count**. `BENCH_MODE=place` measures without the
material supply (it passes `BUILD_KIT=given`, which only the sweep builder reads: the old one walks to the chests all the same) and is never compared with `supply`. Region `A1` (one arm, not in the default set) stands for the repetition.
First line of the new kind (R1, 4 bots, 8 game minutes, VPS, judge under 1 s):
`MSBENCH bots=4 game_min=8.0 placed=397 rate=12.75 steady=15.66 startup_s=96 state=done right_server=506 wrong_server=2612 right_start=98 judged_share=1.000 valid=yes mode=supply`
(98 cells count as right before the first block: flowing water and piston heads, for which the judge accepts air; the rate takes them off).

Every builder change from now on is judged by that number (target 25; the last real run, 12 bots, 211 minutes: 0.66).

## What it measures

`rate = stats.placed / (bots x game minutes)`, both from the build job's last `[progress]` line (`build_t.js` prints one more when the time is up, with `gameMs`, the exact game milliseconds since the job started).
`stats.placed` is the builder's own count of placements (the real run's 0.66 is 1 676 placed / (12 x 211 min)); the judge is off (`JUDGE=0`, as in the real run), so a placement is not
checked cell by cell. `right` is the builder's count of cells already right, air included (7 460 527 of 7 761 177 after the survey, with nothing built: the same number as in the real run).
`trip_s idle_s walk_s climb_s place_s` are the job's `time` table, bot-seconds summed over the crew (`walk` = level + downhill, `climb` = uphill, `trip` = going to the chest and back with materials).
The rest of the line: `wall_s` of the container, `speed` = game minutes per wall minute, `state` (`time_up` = the GAME_MIN minutes are up, which says nothing of the build; it was `done` before TASK-20261216-101 and the recorded lines below keep that word; `finished` = the job ended itself, `capped` = the wall cap killed it, `ended` = it stopped before GAME_MIN).

## How to run

```bash
export MS_LITEMATIC=/mnt/data/forgeaip-play/msbuild/app/msb/mainstorage.litematic   # the owner's file: NOT in the repository (it is public); unset = a clear error, exit 2
BOTS=12 GAME_MIN=30 CAP=25 scripts/sim/msbench.sh                                   # the whole blueprint
BOTS=12 GAME_MIN=30 REGION=138,0,138,233,56,233 scripts/sim/msbench.sh              # a 96 x 57 x 96 box of it: finishes in 20 wall minutes
```

Options (header of the script): `BOTS` 1..64, `GAME_MIN`, `REGION=x0,y0,z0,x1,y1,z1` (blueprint cells, cut by `scripts/sim/msb_crop.js`, checked cell by cell against the original),
`CAP` wall minutes, `CI_CPUS` (2) and `CI_MEM` (4 GB + 0.25 GB per bot), `MS_VIEW` (32), `BENCH_ENV="SIM_FAST=1 ..."`. Exit codes: next section.

## The verdict line and the exit code (TASK-20261216-101, 2026-12-16)

Three things were mixed: was the measurement valid, how far did the build get, is what stands there correct. A valid run exited 0 with 276 469 wrong cells, and `state=done` only meant the time was up.
Every `build_t.js` run and every msbench run now ends with one line (`scripts/t26/validity.js` `result`), and the exit code agrees with it:

```
RESULT validity=VALID|INVALID:<reason> progress=complete|incomplete|timeout|stalled|below|crashed correct=yes|no|unjudged wrong=<n> unbuilt=<n> misplaced=<n> extra=<n> containers_wrong=<a>/<b> judged=cells+contents|cells|none
```

| exit | meaning |
|---|---|
| 0 | VALID, complete and correct |
| 3 | VALID measurement, the build is not complete or not (known to be) correct. A speed measurement over `GAME_MIN` ends so: its callers accept 0 and 3 |
| 5 | INVALID: no measurement |
| 1, 2, 75 | the run did not start, bad setup or a broken run, another such run is going |

- `progress`: the job's end (`complete`, `incomplete`) or the run's (`timeout` = the game minutes are up, `stalled`, `below`, `crashed`).
- `unbuilt` = the cell holds what was there before the build, or nothing; `misplaced` = another block or state; `extra` = should be empty and is not. Their sum is `wrong`, over every wrong cell (not only the 100 000 the judge keeps as a list).
- `containers_wrong=a/b`: of the `b` containers the blueprint fills and the judge asked, `a` differ (slot, item, count, custom name, or a stack that should not be there). Renamed items count, so `b` can be larger than in runs before (the old `contents:` line counted only the containers the job had goals for).
- `correct=yes` needs every cell and every container judged. `-` = not judged. Appended only when they apply: `judged_share=` (a sample of the cells), `containers_share=` (the containers took over `CONTENTS_JUDGE_S`=60 wall seconds, so a fixed choice was judged), `unread=` (wrong cells whose block no bot could read; counted as misplaced), `own_deaths=`.
- The containers' judge asks 64 at a time, one `data get` each. The whole main storage fills 1 121 containers (3 187 stacks); 69 of them (region `202,30,172,281,53,196`) took under 1 s, so the 60 s are not expected to be reached there (not measured on the whole blueprint).
- First run with it (that region, 4 bots, 5 game minutes, VPS, exit 3): `RESULT validity=VALID progress=timeout correct=no wrong=26200 unbuilt=26189 misplaced=10 extra=1 containers_wrong=69/69 judged=cells+contents`.

How it works: the script makes a snapshot commit of THIS working tree (tracked and untracked files; nothing is pushed, no branch is made, only `refs/msbench/<tag>`), fetches it into its own clone
`/mnt/data/forgeaip-play/simci/repo-msbench`, and calls `scripts/sim/ci.sh` with a one-line plan (own CI home `t26/out/msbench/ci-<key>`, the world `t26/out/msbench/worlds/88088`: the level.dat of
the CI's flat world, no region files, the Rust server generates the flat chunks). So `ci.sh` builds the server and the host binary of that tree and runs the test in its container, as for any commit.
The log is `t26/out/simci-<id>/msbench-fixed.log`. Runs with different BOTS or REGION may go side by side (one tree: do not edit it between their starts). The first run builds both binaries (about 5 minutes).
Nothing of `scripts/t26/` is started and no container but the bench's own is touched.

Harness changes this needed (JS harness only): `build_t.js` takes `REGION`, up to 64 bots (names `x12`..`x63` after the twelve letters), and prints the final progress line (`MSBENCH=1`);
`lib.js` `budget()` takes `BUDGET_WALL_X` (default 1: no change for the other tests): its wall guard is the limit in WALL minutes, so a simulated server slower than real time (50 bots: 0.7x) stopped
`LIMIT_MIN=30` at 21 game minutes; the bench sets 20 and the container's wall cap is the bound.

## Baseline (commit of this branch on `ms-build`, 2026-12-12, host load average about 33 on 12 cores from other jobs, 2-3 bench runs side by side with 2 cpus each)

Rebased on main (compact chest stock layout, supply stock index, survey memory), whole blueprint, 30 game minutes asked, cap 25 wall minutes, host load about 28, `TOURS=0` (the real run's setting):

```
MSBENCH bots=1 game_min=30.0 placed=354 right=7460895 rate=11.80 trip_s=9 idle_s=0 walk_s=874 climb_s=110 place_s=241 wall_s=764 speed=2.36 state=done
MSBENCH bots=12 game_min=25.6 placed=1140 right=7460527 rate=3.71 trip_s=1831 idle_s=2341 walk_s=5893 climb_s=1828 place_s=1003 wall_s=1530 speed=1.00 state=capped
MSBENCH bots=50 game_min=13.3 placed=996 right=7460527 rate=1.49 trip_s=13435 idle_s=435 walk_s=2367 climb_s=1258 place_s=722 wall_s=1531 speed=0.52 state=capped
```

(`right` is the survey's count and does not grow in a run without the judge; `placed` is the builder's own count.) Target 25; the real 12-bot run 0.66 over 211 minutes (0.30 at 22 minutes).
Shares of bot time (sum of bot-seconds = bots x game seconds; the rest is time the table does not name: digging, claiming, waiting for a turn at the materials, which the `pauses` line counts):
1 bot: walk 49 %, place 13 %, climb 6 %, trip 0.5 %. 12 bots: walk 32 %, idle 13 %, trip 10 %, climb 10 %, place 5 %. 50 bots: trip 34 %, walk 6 %, climb 3 %, place 2 %, idle 1 %
(only 46 % of the time is named: at 50 bots most of the rest is the wait for a turn at the materials, 136 pauses of 75 s in the first 11 minutes of the earlier 12-bot line).
Speed of the simulated server with the host: 1 bot 2.36, 12 bots 1.0, 50 bots 0.52 game minutes per wall minute (2 cpus, a loaded machine): 50 bots do not reach 30 game minutes in 25 wall minutes.

The bench's default (tours on, the builder as shipped; the script no longer passes `TOURS=0`; the tree is the same builder code as above):

```
MSBENCH bots=1 game_min=30.0 placed=354 right=7460895 rate=11.80 trip_s=9 idle_s=0 walk_s=874 climb_s=110 place_s=241 wall_s=450 speed=4.00 state=done
MSBENCH bots=12 game_min=30.0 placed=1084 right=7460527 rate=3.01 trip_s=1031 idle_s=2898 walk_s=9041 climb_s=1945 place_s=935 wall_s=1300 speed=1.38 state=done
MSBENCH bots=50 game_min=15.5 placed=1528 right=7460527 rate=1.98 trip_s=16495 idle_s=798 walk_s=4061 climb_s=1595 place_s=1082 wall_s=1530 speed=0.61 state=capped
```

One bot is identical with and without tours (same numbers, only `wall_s` differs: the run is repeatable; one bot has no tour to share). 12 bots: walk 42 %, idle 13 %, climb 9 %, trip 5 %, place 4 % of 21 600 bot-seconds
(12 bots place 3.0 per bot-minute, one bot 11.8: the crew loses three quarters of the per-bot rate to walking and idling). 50 bots: trip 35 %, walk 9 %, climb 3 %, place 2 %, idle 2 % (cap at 15.5 game minutes).
Where the time goes, in short: 1 bot walks (49 %); 12 bots walk and idle; 50 bots queue at the chest/materials (trip + unnamed waits ~ 80 %). The rate falls with the crew size
(11.8 -> 3.0 -> 2.0) because of the shared supply, not because of the server.

The runs are repeatable: two runs of `BOTS=2 REGION=138,0,138,185,56,185 GAME_MIN=6` give the same `[det] 7d9901cccd6b1167` and the same numbers; only `wall_s` differs. (The identical 12-bot
trajectory also came out twice, at 21 game minutes: `placed=0`.)

The real run's curve for comparison (12 bots, `full.log`, same blueprint, same chest, `packed_mud`): placed 0 at 12 min, 78 at 22, 164 at 33, 278 at 43, 370 at 63, 837 at 113, 1 676 at 211 (rate 0.30, 0.41, 0.54, 0.49, 0.62, 0.66).

## Reading the numbers

- **The sim reproduces the real start.** Survey result (right 7 460 527 / 7 761 177), chest place (29 -60 -3), 12 332 stacks, the first 15-20 minutes with `placed = 0` and mostly trips and idling, and the
  list of out-of-stock items (observer, sticky_piston, note_block, repeater, chest, dropper, powered_rail ...) are the real run's. The 12-bot sim (7 placed at 28 min against the real 164 at 33) is slower
  than the real run, not faster: the bench is not flattering the builder.
- **A whole-blueprint run of 30 game minutes with 1 or 12 bots measures the start-up only** (placed 0..7): trips to the chest take 40-70 % of the crew's time (1 bot 71 %, 12 bots 44 %, 50 bots 43 %). Use `REGION` for a steady-state number
  (12 bots, 96 x 57 x 96: 2.47), the whole blueprint with 50 bots (1.8-1.9), or a long whole run (hours of game time) for the end-to-end number.
- **Top builder leads visible in these logs** (builder side, not fixed here): most of the 300 650 tasks are parked `out of stock` / `missing_item` although the 246 shulker boxes hold 313 803 items
  (the real run's `outOfStock` list is the same); `trip_s` is the largest share of every whole-blueprint line.

## Can the Rust server run 50 bots? Speed and blockers

Yes. 50 bots on the whole blueprint run in one container: rss of the host about 1.05 GB after 21 game minutes (the container was given 17 GB), 524 567 chunk packets and 23 MB of packets out, no crash, no OOM.
The speed is the limit: game minutes per wall minute (host overloaded, so these are the slow end):

| bots | region | game min per wall min |
| --- | --- | --- |
| 1 | whole | 1.9 |
| 2 | 48 x 57 x 48 | 1.1-1.3 |
| 12 | whole | 0.7-1.0 |
| 12 | 96 x 57 x 96 | 1.5 |
| 50 | whole | 0.66-0.78 |

So 30 game minutes of 50 bots take about 45 wall minutes; the 20-wall-minute budget of the brief reaches 16 game minutes with 50 bots and 20 with 12.

Blockers found and what was done:

1. **View distance (harness, fixed).** `ci.sh`'s `SIM_VIEW=10` shows a bot 160 blocks: `build_t` finds no place for the chest of a 369-block site (`no place for the chest`, or `not loaded` on the first `setblock`). The real run had
   `AIPBOT_VIEW_DISTANCE=32` and a server that sent that far; the bench sets `SIM_VIEW=32` (`MS_VIEW`).
2. **Wall guard of `T.budget` (harness, fixed)** as above.
3. **Shared clone race (harness, fixed).** Two bench runs fetch into one clone: `ci.sh`'s own `git fetch --prune` raced (`cannot lock ref`). The script holds a lock until `ci.sh` has printed its start line.
4. **Not blockers, differences from the real server.** The simulated `forceload add` has no limit of 256 chunks (the real server refuses 676; the real run force-loaded in parts by hand). The temp scan before the build
   reports 9.5 M cells `not loaded` in the sim against 33 k in the real run (informational only; the survey itself matches the real run exactly: probably sections of pure air that the bot does not count as loaded: not looked into).
5. **Server or bot side, found and NOT fixed:** none stops the run. `bots=50` shows `lag max 293 ms` of the harness event loop, `34.9 M search nodes`, 3 945 bot ticks that were thinking; the only per-tick cost
   above 1 game minute per wall minute is the host (cpu 1 126 s in 1 888 s wall). A faster bench needs host speed (the survey of 7.7 M cells and the 50-bot planning), not the server.

Never started: any `scripts/t26/*` world, any other container (`docker ps` is untouched; the containers are named `sim-ci-<id>-msb...-msbench`).

## Running the bench on the owner's PC (2026-12-12)

The VPS (12 cores) carries 18-35 load from parallel agents, so `speed` and every wall-time number of a bench there is distorted. The owner allows the PC (WSL Ubuntu 24.04, 16 threads; "if there's no
instruction not to, you may use it"; nice 10, at most 14 threads of ours):

```bash
export MS_LITEMATIC=/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic    # the VPS path; the script copies the file to the PC (once per content)
MSBENCH_ON=pc BOTS=12 GAME_MIN=30 CAP=40 scripts/sim/msbench.sh      # or scripts/sim/msbench-pc.sh directly; same env, same ONE output line (+ host_rss_mb host_cpu_s pc_load on=pc)
```

`scripts/sim/msbench-pc.sh` (1) snapshots the working tree as `msbench.sh` does, (2) ships to the PC with the helpers of `sweep.sh` (now in `scripts/sim/pc-lib.sh`: `SSH`, `PCSH`, `pc_ship`) the tree
(`/root/aip/data/msb/trees/<tree hash>`), the blueprint (`msb/bp-<hash>`, outside any repository), the flat world's `level.dat`, and sweep's `node_modules` and capture copies (`/root/aip/sweep`), each once per content,
(3) starts `msbench.sh` there, detached, `AIP_DATA=/root/aip/data AIP_NATIVE=0 nice -n 10`, (4) polls, then fetches the two lines (stdout, same exit codes; the host fields go onto the `MSBENCH` line) and the logs to `$AIP_DATA/t26/out/msbench-pc/<job>/`
(`msbench-fixed.log` = the test, `err` = msbench.sh's stderr, `load` = the PC's 1-minute load every 30 s, `env`, `tests.txt`, `run.env`). `msbench.sh` itself now takes its paths from `scripts/env.sh` (`AIP_DATA`) instead of `/mnt/data/forgeaip-play`.
- **Build:** aipbot and forgeaip-sim are built on the PC in the `rust:1-bookworm` container (`AIP_NATIVE=0`, as on the VPS), not with the WSL cargo: the binaries run in the bookworm node image (glibc 2.36) and WSL's glibc 2.39 would not load there.
  The first run pulls that image; the first bench of a tree builds (one at a time, `msbench.sh`'s `src.lock`; about 8 minutes on a loaded PC), the next ones of the same tree find the binaries current.
- **Several at once:** a bench holds one of `MSBENCH_PC_THREADS / CI_CPUS` flock files (`/root/aip/data/msb/slots/N`; default 14 / 2 = 7) and waits for a free one (`N min: waiting-for-a-slot` every 5 minutes on stderr).
  The wall cap `CAP` counts from the slot, not from the call. Ctrl-C / SIGTERM kills the job's process group and its container on the PC.
- **Not in the repository:** the blueprint exists on the PC only under `/root/aip/data/msb/bp-<hash>/` (the owner's own machine, where the file came from).
- **Politeness:** the bench and the build wrapper run at nice 10; containers are capped by `--cpus` (CI_CPUS=2). Docker containers do not inherit nice: the PC's own foreground work still wins only through the cpu cap.
  Other agents use the PC too (the b2 sweeps, 12-27 containers at times): the PC's load was 22-41 during the runs below, so read `speed` with the `pc_load` column.

### Proof: the same run on the VPS and on the PC

`BOTS=4 GAME_MIN=10 REGION=138,0,138,233,56,233` (the same tree contents, VPS run of `a7331c20`, PC run of its successor that only differs in `scripts/sim/msbench-pc.sh`): the MSBENCH lines are identical in every game-time number
(`placed=131 right=460605 rate=3.27 trip_s=194 idle_s=0 walk_s=621 climb_s=141 place_s=185 steady=7.14 startup_s=352 temps_per_block=4.58`) and so are both `[det]` lines of the log
(`[det] t=12000 ea1aee38cb45535d` and `[det] 3251ec3dd226f0f4 (ticks 12686, the hash of every client's packets both ways)`); only `wall_s` differs (VPS 378 s at load 32, PC 269 s). The PC is a faithful second host for game-time results.

### Load vs speed: the whole blueprint, current main, on the PC (2026-12-12 19:18-20:30)

Whole blueprint, `GAME_MIN=30`, `CAP=40`, `CI_CPUS=2` each, all seven side by side on a PC with load 27-35 (mean per run in the table; the PC has 16 threads, other agents' sweeps ran meanwhile). Tree `c2ba97c02f89` (main `9a6f6b7d` + the PC wrapper). `rate` = placed per bot-minute over the run;
`@15 min` = placed at 15 game minutes from the progress lines (equal game time for every crew size, since the capped runs stop at different minutes); `speed` = game minutes per wall minute.

| bots | game min | placed | rate | steady | placed @15 min | per bot-min @15 | startup_s | speed | host rss MB | host cpu s | PC load | state |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 30.0 | 628 | 20.93 | 29.02 | 404 | 26.9 | 512 | 2.30 | 1019 | 470 | 35.0 | done |
| 8 | 30.0 | 1386 | 5.78 | 7.86 | 840 | 7.0 | 480 | 1.24 | 1079 | 1081 | 31.3 | done |
| 12 | 30.0 | 1442 | 4.01 | 5.44 | 738 | 4.1 | 480 | 0.98 | 1087 | 1271 | 33.3 | done |
| 16 | 22.4 | 2359 | 6.58 | 10.23 | 1088 | 4.5 | 480 | 0.61 | 1102 | 1541 | 33.2 | capped |
| 24 | 17.6 | 2059 | 4.87 | 8.92 | 1530 | 4.3 | 480 | 0.48 | 994 | 1666 | 32.1 | capped |
| 32 | not finished (the agent hit its time limit before this row was filled in) |
| 50 | 16.5 | 1926 | 2.33 | 4.51 | 1428 | 1.9 | 480 | 0.45 | 1194 | 1517 | 33.0 | capped |

(`startup_s` is the first progress sample with a placement; the samples are 30 s of wall time apart, so 480 is "the first sample after 8 game minutes".)

Reading it: the crew's total output per game minute rises to about 16-24 bots (1 530 blocks in 15 game minutes at 24 bots, 1 428 at 50) and then stops rising, while the per-bot rate falls from 27 (1 bot) to 7 (8) to 4 (12-24) to 1.9 (50) and the speed
falls from 2.3 to 1.0 (12 bots) to 0.45 (50): every bot beyond about 12-16 adds host load and no output. Where load and speed balance at this PC load: 8-12 bots (speed 1.0-1.2, a 30-game-minute run in 25-30 wall minutes); 24 and 50 bots need 2x the wall time per game minute for no more blocks.
Host rss is about 1 GB at every crew size (the world and the blueprint dominate, not the bots); the host's cpu seconds grow with the crew (470 s for 30 game minutes of 1 bot, 1 666 s for 17.6 min of 24). The speed column is at PC load 27-35 on 16 threads: on an idle PC every speed is higher (the VPS-measured 1.38 at 12 bots and 4.0 at 1 bot, load 33, are the same order).

## Comparison targets: six fixed regions x crew sizes (`scripts/sim/msbench-set.sh`, 2026-12-12)

The whole-blueprint run measures the start-up, and one number hides which kind of cell a builder change helps. So six boxes of the blueprint are fixed in advance, each 3 100-4 100 blocks, each chosen for
its content, and `scripts/sim/msbench-set.sh` runs `msbench.sh` over regions x crew sizes (default 1, 4, 12 bots; 30 game minutes) into one TSV; `--compare A B` prints the A/B table with ratios, so the new
builder path (planner `build/sequence`, executor `build/line`, `BUILD_PLAN`) can be judged the minute it lands. The runs go to the owner's PC (`MSBENCH_ON=pc`, `scripts/sim/msbench-pc.sh`, branch msbench-pc: it
ships the tree and the blueprint, builds and runs there at nice 10, up to `PAR` = 6 runs at once with 2 cpus each); the VPS starts none. The blueprint is copied to the PC and never into the repository (public).

Found offline with `scripts/sim/msb_regions.py BLUEPRINT BOX...` (what a box holds: kinds, rails by kind/shape/side by side/corners, containers, water, cells with nothing under them, cells with 29-40 open cells under them)
and a prefix-sum scan of the 369 x 57 x 369 blueprint for boxes of 3 000-8 000 blocks that maximise one kind of content. Boxes are in blueprint cells (`REGION`, inclusive, from the enclosing box's minimum corner; the lowest
layer that holds a block is y = 1). The structure is symmetric (sorter rows, rail arms repeat), so each region is the first copy. **There is no plain area in this blueprint**: no box has more than 24 % plain blocks that stand
on a block (the glass, concrete and slab floors hang in the air); R1 is the box with the most plain blocks (79 % of its cells are not redstone parts, containers, rails or water) and the fewest hard kinds.

| region | box (x0,y0,z0,x1,y1,z1) | blocks | what it is for | hard kinds in it |
| --- | --- | --- | --- | --- |
| R1 plain | 168,0,176,191,56,199 | 3 118 | glass 611, quartz slab 553, soul soil 398, concrete 185, packed ice 167, quartz stairs 165 | 1 568 cells with nothing under them, 435 of them 29-40 up; observers 62, hoppers 61, water 112 (the central pool) |
| R2 high | 180,30,156,227,40,187 | 3 434 | cells high over open air | 999 cells with 29-40 open cells under them (1 443 with nothing under them); chests 222, hoppers 200, observers 213, sticky pistons 159 |
| R3 rails | 156,12,192,203,30,235 | 4 038 | powered + activator rails, parallel tracks, ascending rails, curves and corners | rails 291 (207 powered, 36 activator, 48 curves), 160 side by side, 82 ascending, 48 curves; hoppers 229, observers 271, repeaters 172, chests 131, pistons 220; 1 205 cells with nothing under them, 228 of them 29-40 up |
| R4 sorter | 48,1,156,71,21,167 | 3 560 | a sorter row | hoppers 840, chests 552, barrels 384, repeaters 336, comparators 72, droppers 72; 24 containers with items (the filters) |
| R5 machine | 124,1,192,163,56,211 | 3 326 | piston / observer / slime-honey machine | sticky pistons 332, pistons 100, piston heads 60, observers 517, slime 20, honey 12, hoppers 210, repeaters 151, comparators 110, note blocks 160 |
| R6 water | 164,47,164,207,56,207 | 3 641 | water cells with their walls | water 236, bubble columns 32, slime 31, honey 8, rails 180 (powered, side by side), observers 324, redstone wire 280; glass 775, concrete 541, packed ice 345 |

Run (the PC does the work; `LABEL` names the folder `t26/out/msbench-set/LABEL/`: `summary.tsv`, `runs/<region>-b<bots>.{line,err,log}`):

```bash
scripts/sim/msbench-set.sh old-9a6f6b7d                                    # 6 regions x 1, 4, 12 bots, 30 game minutes, 6 runs at once on the PC (runs that have a line are skipped; FORCE=1)
BUILD_PLAN=line scripts/sim/msbench-set.sh new-<sha>                       # extra env goes to the builder: BUILD_PLAN, BENCH_ENV="SIM_FAST=1 ..."; REGIONS="R3 R4" BOTS_LIST="12" JUDGE=1 narrow it
scripts/sim/msbench-set.sh --compare old-9a6f6b7d new-<sha>                # rate / steady / startup / temps per block of both, B/A ratios, geometric means per crew size
```

TSV columns: region, bots, rate (cells the server confirms per bot-minute of game time; `none` = invalid run), steady (after the first placement), startup_s (game seconds to the first placement), temps_per_block, placed, right / wrong / judged
(the server's, of the blueprint's non-air cells; empty with `JUDGE=0`), trip_s, idle_s, walk_s, climb_s, place_s (bot-seconds), wall_s, speed, game_min, state, exit (3 = valid, build not complete or not correct: counts like 0 here), valid, why, mode. `--compare` refuses (exit 3) invalid runs, runs without a verdict and two modes.

The rail-dense alternative `40,1,96,95,21,147` (950 rails: 671 powered, 279 activator, 850 side by side, 56 ascending, no curve or corner; 3 601 blocks) is not in the set: R3 is the box that has activators, ascending rails,
the 48 curves and parallel tracks together (axis changes elsewhere sit in the power-only top network at y = 51). The scan that found the boxes was a coarse prefix-sum search (4-cell tiles, about ten fixed y bands), not an exhaustive one.

`JUDGE=1` works on a region: `REGIONS=R4 BOTS_LIST=1 JUDGE=1 GAME_MIN=8` judged 6 048 cells (the box volume, air included) in about a minute: right 2 929, wrong 3 119 (the rest was not built yet). The columns are empty without it.

### Baseline: the builder as of main 9a6f6b7d (`old-9a6f6b7d`, 2026-12-12 19:05-20:20 JST)

6 regions x 1, 4, 12 bots, `GAME_MIN=30`, 6 runs at once on the owner's PC (2 cpus each, nice 10). Tree: main 9a6f6b7d plus `msbench-set.sh` and the two commits of branch msbench-pc (`msbench-pc.sh`, `pc-lib.sh`; on main since the merge of msbench-pc,
so `msbench-set.sh` exits 2 on a tree without them); R3's three runs come from a tree that differs only in the set script's R3 box (label `old-9a6f6b7d-r3`; the first R3 box, `40,1,96,95,21,147`, was replaced for its missing curves).
`rate` = placed per bot-minute of game time, `steady` = the same after the first placement, `startup_s` = game seconds to the first placement. The PC was NOT idle (load average 25-31 from another sweep and other benches),
so `wall_s` and `speed` mean nothing here; the game-time columns are exact (lockstep, repeatable).

| region | bots | rate | steady | startup_s | temps/block | placed | trip / idle / walk / climb / place (bot-s) | game min | state |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| R1 | 1 | 9.67 | 10.83 | 160 | 3.94 | 232 | 73 / 0 / 747 / 288 / 162 | 24.0 | capped (HUNG) |
| R1 | 4 | 6.79 | 7.16 | 128 | 5.43 | 815 | 606 / 2 / 3126 / 1845 / 438 | 30.0 | done |
| R1 | 12 | 4.02 | 4.24 | 96 | 7.51 | 1448 | 2832 / 1445 / 5934 / 5684 / 773 | 30.0 | done |
| R2 | 1 | 3.87 | 4.02 | 128 | 8.25 | 116 | 56 / 0 / 1108 / 339 / 74 | 30.0 | done |
| R2 | 4 | 13.32 | 14.65 | 192 | 2.09 | 1598 | 510 / 0 / 4063 / 780 / 782 | 30.0 | done |
| R2 | 12 | 9.66 | 13.20 | 96 | 0.75 | 680 | 2453 / 0 / 500 / 300 / 384 | 5.9 | capped (HUNG) |
| R3 | 1 | 29.93 | 32.49 | 160 | 0.34 | 898 | 130 / 0 / 662 / 172 / 483 | 30.0 | done |
| R3 | 4 | 13.95 | 14.99 | 128 | 1.41 | 1674 | 563 / 0 / 3226 / 1323 / 917 | 30.0 | done |
| R3 | 12 | 6.04 | 6.43 | 128 | 2.43 | 2174 | 2505 / 1 / 4572 / 4933 / 1221 | 30.0 | done |
| R4 | 1 | 14.27 | 13.63 | 96 | 1.75 | 428 | 43 / 0 / 1090 / 270 / 145 | 30.0 | done |
| R4 | 4 | 12.12 | 13.30 | 160 | 1.56 | 1455 | 525 / 1 / 2772 / 1748 / 853 | 30.0 | done |
| R4 | 12 | 5.95 | 6.19 | 96 | 2.36 | 2141 | 2149 / 430 / 4123 / 4368 / 1347 | 30.0 | done |
| R5 | 1 | 14.37 | 15.11 | 96 | 2.15 | 431 | 134 / 0 / 844 / 401 / 246 | 30.0 | done |
| R5 | 4 | 9.46 | 9.97 | 96 | 3.70 | 1135 | 545 / 0 / 3889 / 1250 / 761 | 30.0 | done |
| R5 | 12 | 3.48 | 3.73 | 128 | 7.70 | 1252 | 2063 / 940 / 5908 / 4927 / 851 | 30.0 | done |
| R6 | 1 | 22.87 | 23.64 | 64 | 0.79 | 686 | 75 / 0 / 864 / 107 / 543 | 30.0 | done |
| R6 | 4 | 17.76 | 19.46 | 160 | 0.96 | 2131 | 707 / 0 / 3048 / 713 / 1308 | 30.0 | done |
| R6 | 12 | 8.63 | 9.11 | 96 | 1.19 | 3108 | 2618 / 0 / 5079 / 3504 / 1617 | 30.0 | done |

Reading it: the target is 25 per bot-minute. One bot reaches it only on R3 (29.9) and R6 (22.9); 4 bots 9-18; 12 bots 3.5-9: the per-bot rate falls with the crew on every region (R4 14.3 -> 12.1 -> 6.0,
R5 14.4 -> 9.5 -> 3.5), as in the whole-blueprint runs. `temps_per_block` is high on R1 (7.5 at 12 bots), R5 (7.7) and R2 (8.3 at one bot): scaffolding for hanging cells, not placing, is what they measure.

**The old builder hangs, twice.** Two runs froze with every thread asleep (cpu 0.2 %, no log line for 40 minutes): R2 with 12 bots at game tick 7 200 (5.9 game minutes; the same last log line and the same
`[det] t=7200 c1e67ff9ad4bdc01` in two runs, so it is repeatable: the last line is `pool: Bd0k <- Bd0b {...}: done`, a materials hand-over) and R1 with 1 bot at 24.0 game minutes (once, not rerun). Both were killed by hand
(the table's `capped` rows, their numbers cover only the game minutes before the freeze: `msbench-set.sh --compare` leaves them out of the geometric means). A new builder path that does not hang on R2 x 12 and R1 x 1 is a result in itself.
The runs are in `$AIP_DATA/t26/out/msbench-set/old-9a6f6b7d/` (`summary.tsv`, `runs/`; `runs-old-r3box/` = the replaced R3 box).

## Early stop, checkpoint and resume (2026-12-13, TASK-20261213-097 t2)

A bench run now ends early when it is hopeless and leaves a checkpoint, so a 300-game-minute build can be run in pieces. Everything counts game time only (`scripts/sim/wallclock_lint.sh`
reports no new lines: its two failures, `build/sequence/verify.rs:204` and `host/service/litematica.rs:574`, were there before).

```bash
export MS_LITEMATIC=/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic MSBENCH_ON=pc REGION=48,1,156,71,21,167 BOTS=4
GAME_MIN=10 scripts/sim/msbench.sh                                   # ... ckpt=1213-170107-b4-r4412  (the line names its checkpoint)
GAME_MIN=20 RESUME=1213-170107-b4-r4412 scripts/sim/msbench.sh       # 10 more game minutes: GAME_MIN is the total; game_min, placed and the time counters go on
GAME_MIN=300 GOAL_MIN=300 scripts/sim/msbench.sh                     # the whole blueprint: ends `below` once its steady rate x 1.5 cannot finish by minute 300
```

**Early stop** (`EARLY=1` by default in msbench; `EARLY=0` turns it off; build_t.js `EARLY`, off for every other caller). The run is judged at each `[progress]` sample (30 game s):
- `state=stalled`: `placed` has not changed for `STALL_MIN` (5) game minutes after the build's first placement. A resumed run starts its stall clock at the resume plus the build's own
  start-up (the game ms to its first placement: its new survey and first supply trip come again). So a piece of the whole blueprint (start-up 300+ s) is not called stalled in its survey.
- `state=below`: needs `GOAL_MIN`, and is checked only after `WARM_MIN` (15) game minutes of the whole build. The run ends when the blocks still to place cannot be placed by `GOAL_MIN` at the
  steady rate so far times `MARGIN` (1.5). The blocks still to place are `total - right` of the last survey, less what was placed since that survey (`right` is counted by surveys only).
  The steady rate is the placements since the build's first one, per game minute.
- The line gets `projected_min=`: the game minute at which the build would be done at that rate (`none` before a first placement), and `ckpt=<run id>`. Both early states exit 3 (a valid, unfinished build). The
  `[early]` line of the log gives the reason.

**What the stack keeps and where** (found first, as the task asked):
- The simulated server already saves the world as vanilla does (tools/sim `serve/save.rs`), but only with a save folder: `SIM_SAVE=<dir>`. `aipbot sim serve` builds it through `serve::open`,
  so the variable reaches it with no change. With a save folder, `save-all flush` writes the region files with the block entities (the chests' contents), the entities, level.dat, and
  `playerdata/<uuid>.dat` (inventory, position). A player who joins reads its file back from the save folder. Opening the world also reads level.dat's time, rules and spawn, and the containers'
  items and waiting ticks of the read folder. Without `SIM_SAVE` nothing is written: the CI never saves, and the CI is unchanged. tools/sim was not edited.
- The host's job state is `state.json` in its data dir (the construct job's spec and state, the tagged chests, the temporary-block ledger, `placed`), plus `jobs/<file>.litematic`.
  In a bench run that dir was a temporary one of `scripts/bot/sim_run.sh`, deleted at the end. Now `AIPBOT_DATA=<dir>` keeps it.

**Checkpoint** (`CKPT=1` by default; `CKPT=0`: none). It lives in `$OUTROOT/msbench/ckpt/<run id>/`, where the run id is `<MMDD-HHMMSS>-<key>`. On the PC it stays on the PC, so resume
there with `MSBENCH_ON=pc`; `harness.json` comes back with the result.
- Contents: `worlds/88088/` (the server's save folder, with `meta.json`), `data/` (the host's data dir), `state.json` (the host's state at the checkpoint, copied: the host saves `data/` again
  when it stops) and `harness.json` (box, chest, job id, game ms, placed, right, total, stats and time counters, the build's first placement). harness.json is written last.
- When: every `CKPT_MIN` (5) game minutes, and once when the time is up or the run stops early, at the numbers of the last `[progress]` line. After that last one the run sends `save-off`,
  so the crew's work during the judge does not reach the checkpoint.
- A run killed by the wall cap or a signal (`docker kill`: nothing runs at exit) keeps its last periodic checkpoint, at most `CKPT_MIN` old.

**Resume** (`RESUME=<run id>`; BOTS and REGION must be the checkpoint's: the key is checked):
- Setup: msbench copies the checkpoint (world, data, state.json) to the new run's own checkpoint dir. The server reads the old world (read-only) and saves into the copy, where the bots'
  playerdata already is. The host starts with `AIPBOT_RESTORE=1`: `Service::restore_with(false, true)` (rust/aipbot `host/service/mod.rs`, called by `host/sim.rs` before any bot) restores
  settings, sites, temporary blocks and the construct job without the saved roster, with the job `paused`.
- build_t.js (`RESUME_FROM`) skips the site choice (the checkpoint's box), the stock (the chests stand as the crew left them), the inventory clearing, every teleport and gamemode change of
  the setup (each bot stays where its playerdata put it) and the negative control. It adds the bots as always and, once they are online, starts the restored job (`start_job`: `construct_start`, a new survey: the world is the truth). Game ms, `placed` and the time and stats counters
  continue from harness.json.
- The old checkpoint is never changed, so one checkpoint can be resumed many times. Checkpoints older than `CKPT_KEEP_DAYS` (7) are deleted at the next run's start (a world copy each).
- The MSBENCH line of a resumed piece: `speed` counts only this piece's game minutes; `startup_s` and `steady` use the build's first placement (the `[resume]` line).

### Check (region R4, BOTS=4, on the PC, 2026-12-13)

| run | tree | game min | placed | right (survey) | MSBENCH line |
|---|---|---|---|---|---|
| A: GAME_MIN=20, uninterrupted | 6cc59dcf | 20.0 | **1196** | 2488 | rate 14.95, steady 17.24, wall 99 s, ckpt 1213-170919-b4-r4412 |
| A with CKPT=0 (no save folder, no checkpoint) | a56b75c0 | 20.0 | 1196 | 2488 | rate 14.95, steady 17.24: identical to A |
| B1: GAME_MIN=10 | 6cc59dcf | 10.0 | 829 | 2488 | rate 20.73, ckpt 1213-170107-b4-r4412 |
| B2: RESUME=1213-170107-b4-r4412 GAME_MIN=20 | a56b75c0 | 20.0 | **1219** | 3356 | rate 15.24, steady 17.57, state done, speed 16.22, ckpt 1213-175003-b4-r4412 |
| (B2 on the first tree, bots moved to the chest at the resume) | 6cc59dcf | 20.0 | 1123 | 3356 | rate 14.04: the teleport cost 96 blocks; fixed |

- B's final `placed` is **101.9 %** of A's (1219 / 1196), so the 90 % bar is met. (The first tree moved every bot onto the chest at the resume and reached 93.9 %.)
- Checkpointing does not change the run: CKPT=0 gives A's numbers exactly.
- B2 started from B1's blocks:
  - The restored job's first survey found **3356 right**, where B1's stop had 2488 (its start survey) + 829 placed + 51 cleared = 3368.
  - The 12 missing are about the 11 temporary blocks B1 left inside the box (`[temps] inBox 11`: packed_mud in cells that should be air).
  - Its first progress line carries placed 829, B1's value at the stop.
- The run is repeatable up to the checkpoint: A and B1 both had 418 placed at the 5.3-minute checkpoint.
- The kill path: `CAP=1 GAME_MIN=40` was killed by its wall cap at game minute 20.3 (exit 4, `state=capped`, ckpt 1213-175132-b4-r4412). Its last periodic checkpoint was at 16.0
  (placed 1068). `RESUME=1213-175132-b4-r4412 GAME_MIN=20` went on from there: "resuming at 16 game minutes: 4.0 more", placed 1070 at minute 20.

### Examples of early stops

- **below**, GAME_MIN=30 GOAL_MIN=30 WARM_MIN=10: ended at game minute 12.8, `state=below placed=953 projected_min=40.5 ckpt=1213-173323-b4-r4412` (steady rate x 1.5 cannot place the rest by 30).
- **stalled**, `RESUME=1213-170919-b4-r4412` (A's checkpoint at 20 minutes) with the default STALL_MIN=5. Tree c093e612 (bots moved at the resume): GAME_MIN=60 ended at game minute 25.3,
  `state=stalled placed=1196 right=3725` (ckpt 1213-173816-b4-r4412). Tree a56b75c0 (bots kept in place, start-up grace): GAME_MIN=40 ended at 28.0, `state=stalled placed=1196`
  (ckpt 1213-174647-b4-r4412).
  - The resumed job's prepare stage starts a clearing pit ("4 cells to dig in 34..47 x 4..7, y -57..-50"). The crew deadlocks in it: `pit l1 u9 precondition_failed: another player stands on it`
    on white_concrete at 42,-54,5, `standing on a container`, `pit worker ended unhealthy`.
  - Before the stall rule was fixed (it counted only from the resumed run's own first placement), the same run went 37 game minutes without a placement.
  - The same build uninterrupted to 40 minutes does not stall (placed 1808, `ckpt=1213-173918-b4-r4412`), and the resume from minute 10 did not either. Keeping the bots in place does not
    change it, so it is the restarted job's start-up, not the harness's setup.

**Open** (left for the builder, not this unit):
- A construct job restarted on a half-built site can deadlock in its start-up clearing pit (the stalled example above). This is the console restart path too.
- A resumed job starts with a fresh crew. Its ledgers of claims, posts and stances are rebuilt by the survey; only the temporary-block ledger and `placed` come back from state.json.
- `MS_PLAN` (the line executor) is not carried across a resume: the restored job is rebuilt from its saved spec.
