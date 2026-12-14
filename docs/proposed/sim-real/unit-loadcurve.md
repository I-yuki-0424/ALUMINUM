# Unit loadcurve: the builder's crew output on the main storage at 12-64 bots, after keep-access (TASK-20261213-097, 2026-12-13)

How many blocks per game minute the default builder (no `BUILD_PLAN`) places on the owner's whole main storage blueprint at 12, 24, 32, 48 and 64 bots, where the bot time goes, how fast the Rust server runs it, and the two causes that keep it far from the 1,002 blocks per game minute a 5-hour build needs.

## Method

- Bench: `scripts/sim/msbench.sh` (docs/proposed/sim-real/unit-msbench.md), whole blueprint, `GAME_MIN=30 CAP=90`, `CI_CPUS=2`, the blueprint file from outside the repository.
- **Judge off:** `placed` is the builder's own count of placements, not a cell-by-cell check.
- Tree: main `0a264f9c`, plus the diagnostics of this unit and the deadlock fix below. Commits: `03534467` (time-table names), `9e4e23a2` (deadlock fix; the 12/24/48/64 rows), `5870ebd0` (`task_gross`; the PC reruns of 24 and 32, the 32 row).
- Hosts:
  - 12, 24 and 32 bots ran on the VPS (12 cores). The VPS carried other agents' jobs: its 1-minute load during the 24/32 runs had a median of 24 and peaked at 170.
  - 24 and 32 bots ran again, side by side, on the owner's PC (idle apart from them, load about 4) for clean speed numbers.
  - 48 and 64 bots ran side by side on the PC (load 2.0).
  - Game-time numbers are exact (lockstep) and do not depend on the host. Wall-time numbers (speed, cpu seconds) do.
- Derived figures:
  - Crew output = placed / game minutes.
  - Steady = placed / game minutes after the first placement (the first progress sample with a placement; 480 s at every crew size).
  - Per-bot steady = steady / bots.
  - Steady shares = growth of the time table from that sample to the end, over bots x the same game seconds.
- Line numbers are as of this branch's code (`5870ebd0`). They shift on main and after the rebase.
- Extraction (progress lines, time table, `[host] sim` lines, `supply trip` lines): a throwaway script outside the repository.

## Before the measurement: two things had to change

**1. Half of the bot time had no name.** On 12-13 the whole-blueprint runs named 47-50 % of bot time (24 and 50 bots, keep-access tree).
- `rust/aipbot/src/build/drive/run.rs` now adds `Dx::time_since` spans (helper in `drive.rs`) for:
  - `join` (job start to the bot's first loop turn);
  - `settle`;
  - `supply_read`, and `supply_wait` (the other bots waiting while one bot reads every chest);
  - `survey` (survey waits);
  - `handover` (the giver's turn of the hand-over pool);
  - `ground` (drops and ground recovery);
  - `pit`, `column`, `moveoff`, `escape`, `evacuate`, `surface`;
  - `spawn` (bed / anchor);
  - `trip_retry`.
- `task_gross` times the whole work call. Walk, place and most of dig fall inside it, so it is GROSS and left out of every sum below.
- With these, 94-98 % of bot time is named at every crew size (whole run).
- The rest is mostly work-call time outside walk/place/dig (holding items, the 120 ms wait after each click, the 250 ms read-back) and spans still open at the last sample.
  - At 12 bots, `task_gross` is 73.1 % of steady bot time; walk + place + dig inside it is 64.5 %. So about 8.6 % is that batch overhead.
  - Batch overhead plus the 92.8 % named covers the steady time.
- The time table is read by nothing but the status line.

**2. The builder on main deadlocks on this blueprint, so no crew size reached 30 game minutes.**
- **Where they froze** (the same game time on the PC and the VPS, so the cause was in the code, not the host):

  | bots | froze at (game ms) |
  | --- | --- |
  | 12 | 1,184,000 (19.7 game min) |
  | 24 | 896,000 (14.9) |
  | 48 | ~544,000-560,000 (about 9) |
  | 64 | 576,000 (9.6) |

- **unit-keep-access's earlier runs were the same freeze.** Its "capped at 19.7 / 14.9 game min (wall cap)" runs, `1213-091537-b12`, `1213-093524-b24` and their repeats, froze at those same game times.
- **What the frozen process showed:** cpu 0 %, every thread asleep. The main thread was in `futex_do_wait`.
- **The stack** (gdb on the frozen 12-bot host, resolved against the same commit built without `strip`):
  - `Lockstep::step -> drive_loop -> claim_now -> BuildJob::widen -> <[TaskRef]>::sort_by(widen closure) -> quicksort -> Mutex::lock_contended`.
- **Cause:** `widen`'s comparator, `rust/aipbot/src/build/job/claim.rs` (`let (a, b) = (a.get().clone(), b.get().clone())`).
  - It keeps both `MutexGuard` temporaries alive to the end of the statement.
  - The stable sort compares its pivot with itself, which is the same `TaskRef`. The second `lock()` of that mutex then waits forever.
  - It only bites when a batch has enough candidates for the quicksort path, which is why it took minutes.
- **The same two-guard pattern** was in the two `sort_by(|a, b| js_cmp((a.get().y - b.get().y) as f64))` of `claim.rs` (`low` in claim, `cand` in claim_next).
- **Fix (commit `9e4e23a2`, a behaviour change):** one guard at a time (`a.snap()`; `let ay = a.get().y;`). It removes the hang and nothing else. Proof:
  - Same tree with and without the fix: the 12-bot run's `[det] t=2400 ... t=21600` lines are identical up to the freeze.
  - After the fix, the run goes on to 30 game minutes.
- The fix is a separate commit: the lead may keep or drop it. Without it, no 5-hour build on main gets past 20 game minutes with 12 bots.

**Proof that the diagnostics change nothing:**
- `BOTS=4 GAME_MIN=10 REGION=138,0,138,233,56,233` on main `0a264f9c` and on `03534467` (names added):
  - same `placed=223`, same steady 11.98, same temps/block 2.09;
  - the same three `[det]` lines (`t=9600 7e444592d6bd2aa9`, `t=12000 2eaa2767c1edc683`, final `32c41a0a41c85c0a`).
- `5870ebd0` (with `task_gross`) against `9e4e23a2`, 12 bots, whole blueprint: 
  - 24 bots on the PC (`5870ebd0`) and on the VPS (`9e4e23a2`): the same `placed=6190` and the same 15 `[det] t=` lines and final hash `12d9d2335a28425f`.
  - A 12-bot rerun of `5870ebd0`: its `[det]` lines through t=26400 equal those of `9e4e23a2`. It ended there when the VPS disk filled.
- **HEAD** (names, fix, `task_gross`), `BOTS=4 GAME_MIN=10 REGION=138,0,138,233,56,233`: `placed=223`, the same `[det]` lines as main, final `32c41a0a41c85c0a`.

## Results (whole blueprint, 30 game minutes)

| bots | game min | placed | crew output per game min (whole run) | steady crew output per game min | per-bot steady | startup_s | temps per block | placed @15 / @20 game min | crew output, last 10 game min | speed whole run / steady | host cpu s per game s, steady | host rss MB | speed measured on |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 | 30.0 | 3,965 | 132 | 180 | 15.0 | 480 | 1.07 | 1,541 / 2,202 | 172 | 1.35 / 1.15 | 0.81 | 1,072 | VPS, load 5-112 (median 15) |
| 24 | 30.0 | 6,190 | 206 | 281 | 11.7 | 480 | 1.10 | 2,195 / 3,809 | 232 | 0.93 / 0.69 | 1.31 | 1,030 | PC, idle (4.0) |
| 32 | 30.0 | 8,115 | 271 | 369 | 11.5 | 480 | 0.77 | 2,762 / 4,807 | 322 | 0.66 / 0.49 | 1.85 | 1,073 | PC, idle (3.9) |
| 48 | 30.0 | 7,863 | 262 | 357 | 7.4 | 480 | 0.86 | 2,606 / 4,904 | 288 | 0.58 / 0.45 | 2.02 | 1,122 | PC, idle (2.0) |
| 64 | 30.0 | 7,657 | 255 | 348 | 5.4 | 480 | 1.04 | 3,240 / 5,591 | 201 | 0.50 / 0.39 | 2.34 | 1,328 | PC, idle (1.9) |

Notes on the columns:
- `speed` and cpu are from the host's own `[host] sim t=... game=... cpu=...` lines.
  - Whole run = game / wall seconds of the run.
  - Steady = from the first sample past 480 game seconds to the end. The 8-minute start-up is cheap and inflates the whole-run speed.
- Host rss is the bot host's, about 1 GB at every size: the world and the blueprint dominate.
- The game-time columns do not depend on the host:
  - 24 bots ran on both hosts with the same `placed=6190` and identical `[det]` lines.
  - The 32-bot row is the PC run. The VPS run of 32 ended at 23.5 game min, and its `[det]` lines up to there are the PC run's.

### Time table: shares of bot time (bot-seconds / (bots x game seconds))

Whole run, the five largest names and the rest:

| bots | supply_wait | trip (+ trip_retry) | idle | walk + walk_up + walk_down | place | peer + handover | spawn | named in all |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 | 19.4 % | 9.2 % | 7.1 % | 37.0 % | 13.3 % | 0.0 % | 3.2 % | 94.0 % |
| 24 | 20.3 % | 15.5 + 2.3 % | 10.2 % | 29.7 % | 9.3 % | 3.1 % | 1.9 % | 95.2 % |
| 32 | 20.5 % | 17.8 + 2.5 % | 15.9 % | 21.7 % | 9.6 % | 4.0 % | 0.9 % | 96.1 % |
| 48 | 20.7 % | 31.6 + 0.7 % | 16.4 % | 15.3 % | 5.9 % | 3.5 % | 0.7 % | 96.7 % |
| 64 | 20.8 % | 38.2 + 0.8 % | 13.5 % | 14.0 % | 3.7 % | 4.2 % | 0.7 % | 97.6 % |

Steady state (after the first placement; the 480 s start-up taken out):

| bots | trip (+ retry) | idle | walk + up + down | place | peer + handover | named |
| --- | --- | --- | --- | --- | --- | --- |
| 12 | 8.5 % | 9.5 % | 49.5 % | 18.0 % | 0.0 % | 92.6 % |
| 24 | 16.8 + 3.1 % | 14.0 % | 40.2 % | 12.7 % | 4.2 % | 94.6 % |
| 32 | 20.0 + 3.4 % | 21.6 % | 29.5 % | 13.1 % | 5.3 % | 95.7 % |
| 48 | 38.7 + 1.0 % | 22.4 % | 20.8 % | 8.0 % | 4.6 % | 96.5 % |
| 64 | 47.7 + 1.1 % | 18.4 % | 19.0 % | 5.1 % | 5.9 % | 97.8 % |

The 8-minute start-up is the same at every size:
- **The supply read** (`supply_read` 380 s): one bot walks to and opens all 150 supply chests while every other bot waits (`supply_wait` = (bots - 1) x 380 s). Then each bot sets its spawn at a bed (`spawn`).
- **Share of a 30-minute bench:** 20 %, the largest single share at every crew size.
- **Share of a 5-hour build:** 2 %. So it is not one of the two limiters below. It is a cheap later win: split the 150 chests among the waiting bots (`run.rs` supply-read block, `read_supply` already takes a site list).

## Speed and the crew size N*

The Rust server and the bot host run in one process (`aipbot sim serve`), and its game loop is one thread.
- The host's cpu seconds per wall second stay at about 0.9-0.95 whatever the crew size or `CI_CPUS`.
- So speed is about 0.93 / (cpu seconds per game second). It reaches 1.0 only while the host needs at most about 0.93 cpu seconds per game second.
- Steady phase, cpu seconds per game second, then speed:

  | bots | cpu s per game s | speed | host |
  | --- | --- | --- | --- |
  | 12 | 0.81 | 1.15 | VPS, median load 15 |
  | 24 | 1.31 | 0.69 | idle PC |
  | 32 | 1.85 | 0.49 | idle PC |
  | 48 | 2.02 | 0.45 | idle PC |
  | 64 | 2.34 | 0.39 | idle PC |

- In the last 10 game minutes speed is lower still (0.64, 0.44, 0.31, 0.28 for 24-64 bots): the cost grows with the build.
- On the loaded VPS the 24-bot run, with the same game numbers, ran at 0.42 steady.
- A second cpu does not help until the host itself is split.

**N\* = 12 bots.** It is the only crew size measured whose steady speed stays at or above 1.0: 1.15 at 0.81 cpu-s per game-s, on the VPS at median load 15. 24 bots already run at 0.69 on the idle PC.
- Crew output at N\*: 180 blocks per game minute steady, 172 in the last 10 minutes.
- The crew output itself peaks at 32 bots: 369 steady, 8,115 placed in 30 game minutes. That is at speed 0.49, so it is not a size the Rust server runs in real time.

**Required:** 300,650 blocks in 300 game minutes = **1,002 blocks per game minute** (the blueprint's 300,650 place tasks).

**Measured best:** 180 blocks per game minute at N\* = 12; 369 at the peak (32 bots). The crew output per game minute rises from 12 to 32 bots and then stops rising:
- placed at 20 game minutes: 2,202 / 3,809 / 4,807 / 4,904 / 5,591 for 12 / 24 / 32 / 48 / 64 bots;
- placed at 30 game minutes: 3,965 / 6,190 / 8,115 / 7,863 / 7,657;
- crew output in the last 10 minutes: 172 / 232 / 322 / 288 / 201, falling beyond 32 bots.

Per-bot steady falls from 15.0 (12 bots) to 5.4 (64 bots). The gap is a factor of 5.6 at N\* (1,002 / 180) and 2.7 at the peak (1,002 / 369), and the steady time tables say where it goes.

## Limiter 1: supply trips that bring nothing, because the bot's pack is full

**Evidence:**
- From 24 bots up, most supply trips come back empty. Each `supply trip for` line in the logs:

  | bots | trips | empty (`got {}`) | of them with 0-1 free slots | bots looping |
  | --- | --- | --- | --- | --- |
  | 12 | 56 | 0 | 0 | 0 |
  | 24 | 1,091 | 992 | 991 | 3 |
  | 32 | 1,582 | 1,447 | 1,279 | 6 |
  | 48 | 816 | 608 | 564 | 9 |
  | 64 | 1,151 | 902 | 898 | 11 |

- Typical line: `Bd0x15: supply trip for {"composter":4} (1 kinds, 1 free slots, chest 20,-60,33): got {}; short {"composter":4}`.
- The items were in stock: the 48-bot run ended with no `outOfStock` list.
- The empty trips are made by a few bots, again and again: Bd0x19 124 times, Bd0x15 120 times in the 48-bot run.
- **Steady trip share:** 8.5 % (12 bots), 16.8 + 3.1 % (24), 20.0 + 3.4 % (32), 38.7 + 1.0 % (48), 47.7 + 1.1 % (64).
- **Idle:** the largest idle reason at 48 and 64 bots follows from these trips: `idleBy:the ready work needs items that are out of stock`, 9,644 and 11,370 bot-seconds. These are bots whose own trips failed (the claim's `skip` from the stock index).
- **The hand-over pool:** it serves few of the asks (`pool 157/506` at 48 bots, `330/976` at 64) and adds `peer` + `handover` 4.6-5.9 %.
- **Effect:** the trips take the per-bot rate down from 15.0 to 5.4. Output falls in the last 10 minutes (64 bots: 348 -> 201) as more bots get stuck.

**Code:**
- `rust/aipbot/src/build/drive/trips.rs:148` `supply_trip`: the first leg starts with no free-slot check. Only legs 2-3 check `free_slots() <= 2.0` (line 154).
- `trips.rs:353` `trip_bill`: the bill's room is clamped to `max(free - reserve - FETCH_SLACK, 1)`, so a full pack still asks for one slot.
- `rust/aipbot/src/build/supply.rs` `fetch`: it gives up at once with `free_slots() <= 1` (lines 1107, 1147, 1168), and takes no box out of the chest with `<= 2` (line 1217). A box needs one slot to carry it and one for what it holds.
- `rust/aipbot/src/build/drive/run.rs` (the `base` trip at line 709 and the `Claim::Need` trip at line 890): after an empty trip, the bot tries again 1 s later (`trip_retry`) or a minute later. It never frees its pack.

**What fills the packs:** the bill.
- The looping bots' earlier, successful trips each brought full stacks of many kinds for the cells ahead of them (`trip_bill` packs `job.upcoming(name, from, 4096)`).
- Bd0x15 in the 48-bot run, before its loop:
  - `dispenser 78, sticky_piston 192, piston 128, dropper 64` + tools;
  - `repeater 78, powered_rail 14, white_concrete 192`;
  - `observer 258`;
  - `chest 128, blackstone_wall 128`;
  - `hopper 248`.
  Its free slots went 36, 24, 18, 13, 8, 7.
- Bd0x19: 36, 21, 14, 13, 4, 2, then 124 empty trips.
- A bot whose next ready cell needs a kind it does not carry then has no room to fetch it.

**Change:**
1. **Cap the bill.** `trip_bill` leaves room: at least 4 free slots after the trip (`FETCH_SLACK` 3 -> 4 plus one slot per kind it may still need). It also stops adding kinds whose first upcoming use is beyond the next few hundred cells.
2. **Free room when the pack is full.** When a trip starts with 2 or fewer free slots, put back at the chest the stacks of the carried kinds whose first use in `job.upcoming(name, ...)` is furthest ahead (`supply::deposit`, `supply.rs:770`) until 4 slots are free, then fetch. The temporary block and the tools stay.
3. **Log it.** Log what was put back.
4. **When nothing can go back,** `supply_trip` returns at once without walking to the chest.

Files: `rust/aipbot/src/build/drive/trips.rs`, `rust/aipbot/src/build/supply.rs`.

**Not a retry of the measured losers:**
- It is not a personal access column.
- It is not a claim order (`BUILD_ORDER=auto`).
- It is not the line executor.
- Check it against the fallback-supply set before starting (that unit's page lists its seven fixes).

## Limiter 2: two or three blocks per walk: a claim's batch holds almost none of the cells in reach of its stance

**Evidence:**
- Walking is the largest steady share where trips are not:
  - 12 bots: walk + climb 49.5 % against place 18.0 %;
  - 24 bots: 40.2 % against 12.7 %;
  - 48 and 64 bots: still 19-21 %, more than placing (5-8 %).
- The claim's own minute line (`claims in the last minute: ... tasks per claim; place claims N: ready, doable, batch, doable in reach of the stance, of them no click from it`), mean of the last 12 minutes:

  | bots | tasks per claim | place batch | doable cells in reach of the chosen stance | of them not in the batch |
  | --- | --- | --- | --- | --- |
  | 12 | 3.1 | 2.3 | 32 | 31 |
  | 24 | 3.0 | 2.9 | 28 | 26 |
| 32 | 3.1 | 4.0 | 29 | 26 |
  | 48 | 4.2 | 6.4 | 32 | 27 |
  | 64 | 4.7 | 6.8 | 26 | 21 |

- So a claim walks (often climbs) to a stance that reaches about 30 doable cells, places 2-3 of them and walks again.
- Walk seconds per placed block at 12 bots: (3,697 + 3,311 + 992) / 3,965 = 2.0 bot-seconds for walking against 0.72 for placing.

**Code:**
- `rust/aipbot/src/build/job/claim.rs`, `BuildJob::claim` (line 424), the stance pass at lines 1323-1370:
  - For a seed it evaluates at most `EVAL = 4` stances (line 38) among the first 12 candidates by `reach.len()`.
  - Each stance's batch takes only the cells `self.way(bot, &over, &tk, Stance::at(c.f), false)` can click from it, plus `widen` (line 283).
  - The candidates are ranked by `score = reach.len() - tall + same_col` (line 1304): the cells in reach, not the cells clickable.
  - The statistic is `let nw = c.reach.len() + 1 - batch.len()` (line 1357).
- `reach` is every doable cell within reach distance of the stance's eye (`near(eye)`, line 1279), with no click test.
- `batch` is what `way` accepts, chained by `widen`'s 8 passes.
- The code already takes the largest real batch among the stances it evaluates, so the evaluated stances click only 2-3 of about 30 cells.
- **Why `way` refuses the rest is not shown by these logs:** no face to click against (hanging floors), or the readiness and order rules. That is the first thing to count.

**Change:**
1. **Count first.** Count `way`'s refusal reasons for the cells of `c.reach` in the stance pass (a diagnostic, no behaviour change). Then act on the larger of the two:
2. **If the cells have no face to click against:** let `widen`'s passes count a cell clickable once a batch cell next to it is placed, which `cube()` already records in `over`.
3. **If they are held by readiness or order:** take the batch from the stance with the most ready, clickable cells. Evaluate all 12 candidates (`EVAL` 4 -> 12) and rank them by the real batch, not by `reach.len()`.
4. **Either way,** refuse a 1-2-cell claim while a stance with a batch of 8 or more is ready in the bot's tour area.

Files: `rust/aipbot/src/build/job/claim.rs` (`claim`, the candidate scoring and `EVAL`, `widen`), `rust/aipbot/src/build/job.rs` (the constants).

**Not a retry of the measured losers:**
- No personal access columns (keep-access parts 2, 4, column cap).
- No planner order (`BUILD_ORDER=auto`).
- No line executor.

**Disjoint file sets:**
- Limiter 1: `drive/trips.rs`, `supply.rs`.
- Limiter 2: `job/claim.rs`, `job.rs`.

## Runs and logs (`$AIP_DATA/t26/out`)

- VPS, tree `9e4e23a2`:
  - `simci-1213-1810-9e4e23a2-msbb12/` (12 bots);
  - `simci-1213-1810-9e4e23a2-msbb24/` (24 bots; msbench's own line has `wall_s=0` because the root fs filled at the end, the log is complete);
  - `simci-1213-1810-9e4e23a2-msbb32/` (32 bots; `state=ended` at 23.5 game min, at the moment the VPS root fs filled (19:15); the full row is the PC rerun).
- PC, tree of `9e4e23a2`: `msbench-pc/1213-180423-b48-b39eef4044ec/` (48 bots), `msbench-pc/1213-180358-b64-b39eef4044ec/` (64 bots).
- PC, tree of `5870ebd0` (the 24 and 32 rows' speed, the 32 row): `msbench-pc/1213-191546-b24-25802d40ef28/`, `msbench-pc/1213-191546-b32-25802d40ef28/`.
- `task_gross` rerun: `simci-*-5870ebd0-msbb12/`.
- Frozen runs before the fix (tree `03534467`): `simci-1213-1733-03534467-msbb12/`, `-msbb48/`, `-msbb64/`, and the PC's `simci-1213-165*-661fd28d-msbb{12,64}` on the PC.
- Proof runs: `simci-1213-1655-0a264f9c-msbb4-rd2ea/` (main) and `simci-1213-1705-03534467-msbb4-rd2ea/` (names).

## The 300-minute run

**Outcome: not finished. The run stopped early (`state=below`) at 15.5 game minutes, with a projected finish at minute 1,425.** That is a valid, reported outcome, not a pass of the check (`state=finished`, `game_min <= 300`).

Run (2026-12-14, PC, one piece, no tuning, main at 8238e215, run id `1214-023932-b12`, checkpoint of that name on the PC):

```bash
export MS_LITEMATIC=/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic
MSBENCH_ON=pc BOTS=12 GAME_MIN=300 GOAL_MIN=300 CAP=240 scripts/sim/msbench.sh
```

N\* = 12 (the limiter sections above change no crew size: limit-1 and limit-2 improve the output at 12 bots, not the choice of N\*). Result line:
`MSBENCH bots=12 game_min=15.5 placed=1590 right=7460527 rate=8.57 ... wall_s=438 speed=2.12 state=below steady=17.68 startup_s=480 projected_min=1425.2 ckpt=1214-023932-b12`
(`rate` and `steady` are per bot). The `[early]` line: `right=7460527/7761177 rate=212.14 projected_min=1425.2: 299060 blocks to place in 284.5 game min at 212.1/min x 1.5`.

**Measured rate.** 212 blocks per game minute for the crew (1,590 placed in the 7.5 game minutes after the first placement at minute 8.0), against the 1,002 the goal needs: a factor of 4.7. Required with the margin 1.5: 1,577 per minute at the stop.

**Crew output over time** (placed, cumulative, from the `[progress]` samples; the survey of the 7.76 M cells took 6 game min, the first placement is at 8.0):

| game min | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 15.5 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| placed | 62 | 234 | 481 | 713 | 993 | 1,209 | 1,469 | 1,590 |
| per minute | | 172 | 247 | 232 | 280 | 216 | 260 | 242 |

The output rises from about 170 to 250-280 per minute and is still rising when the run stops, so a later steady rate would be somewhat higher than 212, but not four times higher. (Unit-loadcurve measured 180 per minute steady at 12 bots in the 30-minute runs.) 299,060 blocks were still to place (`total - right` of the survey; 291,713 `place` tasks, 3,811 scaffolds, 198 pours). The builder reported no cells as not placeable at the stop (stats `unaccounted`: 17 powered rails; 957 `failed` attempts, 401 temporary blocks removed).

**Speed and wall time.** 438 s wall for 15.5 game minutes = speed 2.12 (the survey minutes are cheap; the build phase is slower). Extrapolated with the loadcurve speed of 1.15 at 12 bots, the 300 minutes would need about 4.3 wall hours, but the rate says the build would not be done before minute 1,425. The early stop ended the run after 7.3 wall minutes of work instead of hours. No piece needed `RESUME`; the judge step (`REGIONS=R4 BOTS_LIST=4 JUDGE=1 scripts/sim/msbench-set.sh run5h-judge`) is only for a finished run and was not run.

**Time table** (bot seconds, 12 bots x 15.5 game min = 11,160 bot s, whole run):

| item | bot s | share |
| --- | --- | --- |
| supply_wait (start-up, before the survey ends) | 4,185 | 38 % |
| trip (supply trips) | 1,544 | 14 % |
| place | 1,208 | 11 % |
| idle | 818 | 7 % |
| walk (up 1,274 and down 77 are parts of the task gross 3,640) | 685 | 6 % |
| supply_read | 380 | 3 % |
| spawn | 213 | 2 % |
| evacuate | 165 | 1 % |
| untemp, settle, peer, handover, dig, ground | 45, 45, 22, 20, 7, 5 | 1 % |

The largest item overall is the start-up wait for the survey (a one-off, 8 game minutes). After the first placement the largest item is **supply trips**: 1,544 bot s against 1,208 for placing, i.e. a bot spends more time fetching than placing, and `walk`+`idle` add another 1,503. These are the limiters 1 and 2 above.

**Verdict.** With the builder of main 8238e215 the whole main storage cannot be built in 300 game minutes by 12 bots: 212 blocks per minute give a projected finish of about 1,425 game minutes. The next step is to raise the crew output per game minute (supply trips first), not to run longer.

## The 300-minute run on main 90e4afa9 (2026-12-14 12:47, after limit-2, host-cpu, waits and the dense-seed claim C of unit-scale)

The same command as above, on main `90e4afa9` (tree `8a00c8995926`), N\* = 12 from `unit-scale.md` section 3, default path (no `BUILD_PLAN`), early stop on, PC load mean 1.8:

```bash
MS_LITEMATIC=/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic BOTS=12 GOAL_MIN=300 GAME_MIN=300 CAP=240 MSBENCH_ON=pc scripts/sim/msbench.sh
```

`MSBENCH bots=12 game_min=15.5 placed=1583 right=7461638 rate=8.53 trip_s=1130 idle_s=835 walk_s=1025 climb_s=1184 place_s=1251 wall_s=441 speed=2.10 state=below steady=17.58 startup_s=480 temps_per_block=0.63 projected_min=1434.1 ckpt=1214-124757-b12 host_rss_mb=1065 host_cpu_s=426.5 pc_load=1.8 on=pc`

`[early] state=below game_min=15.5 placed=1583 right=7461638/7761177 rate=210.94 projected_min=1434.1: 299244 blocks to place in 284.5 game min at 210.9/min x 1.5`

Run dir: `/mnt/data/forgeaip-play/t26/out/msbench-pc/1214-124704-b12-8a00c8995926`; checkpoint `1214-124757-b12` (on the PC).

**Verdict: the 5-hour goal is not met.** The early stop fires at the first check (`WARM_MIN` 15), so the rate it judges is the first 7.5 game minutes after the
first placement at minute 8: 211 per game minute, almost the same as the run on 8238e215 (212, projected 1,425). The later gains of limit-2 and C
(246 -> 270 steady in 30-minute runs, `unit-scale.md` section 4) lie after minute 15 and do not show at this check. Even taking the best measured steady
crew rate, 290 per game minute (C, last 10 of 30 game minutes), the crew is **3.5x short** of 1,002 per game minute; the projection of this run is 4.7x.
Running past the stop would not change the verdict; `RESUME=1214-124757-b12 BOTS=12 GAME_MIN=<total> EARLY=0 MSBENCH_ON=pc scripts/sim/msbench.sh` continues it if a
long-build rate is wanted (unit-scale section 4 names the 60-minute pair that would show whether C holds late).
