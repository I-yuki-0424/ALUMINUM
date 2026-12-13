# Unit loadcurve: the builder's crew output on the main storage at 12-64 bots, after keep-access (TASK-20261213-097, 2026-12-13)

How many blocks per game minute the default builder (no `BUILD_PLAN`) places on the owner's whole main storage blueprint at 12, 24, 32, 48 and 64 bots, where the bot time goes, how fast the Rust server runs it, and the two causes that keep it far from the 1,002 blocks per game minute a 5-hour build needs.

## Method

- Bench: `scripts/sim/msbench.sh` (docs/proposed/sim-real/unit-msbench.md), whole blueprint, `GAME_MIN=30 CAP=90`, `CI_CPUS=2`, the blueprint file from outside the repository.
- **Judge off:** `placed` is the builder's own count of placements, not a cell-by-cell check.
- Tree: main `0a264f9c`, plus the diagnostics of this unit and the deadlock fix below. Commits: `03534467` (time-table names), `9e4e23a2` (deadlock fix; the five rows), `5870ebd0` (`task_gross`; the reruns).
- Hosts:
  - 12, 24 and 32 bots ran on the VPS (12 cores).
  - 48 and 64 bots ran side by side on the owner's PC, which was idle apart from them (load 2.0).
  - The VPS carried other agents' jobs. Its 1-minute load during the 24/32 runs had a median of 24 and peaked at 170.
  - Game-time numbers are exact (lockstep) and do not depend on the host. Wall-time numbers (speed, cpu seconds) do.
- Derived figures:
  - Crew output = placed / game minutes.
  - Steady = placed / game minutes after the first placement (the first progress sample with a placement; 480 s at every crew size).
  - Per-bot steady = steady / bots.
  - Steady shares = growth of the time table from that sample to the end, over bots x the same game seconds.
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
- `5870ebd0` (with `task_gross`) against `9e4e23a2`, 12 bots, whole blueprint: {{R12PROOF}}

## Results (whole blueprint, 30 game minutes)

| bots | game min | placed | crew output per game min (whole run) | steady crew output per game min | per-bot steady | startup_s | temps per block | placed @15 / @20 game min | crew output, last 10 game min | speed (game min per wall min) | host cpu s / game s | host rss MB | host, load |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 | 30.0 | 3,965 | 132 | 180 | 15.0 | 480 | 1.07 | 1,541 / 2,202 | 172 | 1.35 | 0.69 | 1,072 | VPS, load 5-15 |
{{ROW24}}
{{ROW32}}
| 48 | 30.0 | 7,863 | 262 | 357 | 7.4 | 480 | 0.86 | 2,606 / 4,904 | 288 | 0.58 | 1.55 | 1,122 | PC, idle (2.0) |
| 64 | 30.0 | 7,657 | 255 | 348 | 5.4 | 480 | 1.04 | 3,240 / 5,591 | 201 | 0.50 | 1.81 | 1,328 | PC, idle (1.9) |

(`speed` and cpu are from the host's own `[host] sim t=... game=... cpu=...` lines. Host rss is the bot host's, about 1 GB at every size: the world and the blueprint dominate.)

### Time table: shares of bot time (bot-seconds / (bots x game seconds))

Whole run, the five largest names and the rest:

| bots | supply_wait | trip (+ trip_retry) | idle | walk + walk_up + walk_down | place | peer + handover | spawn | named in all |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 | 19.4 % | 9.2 % | 7.1 % | 37.0 % | 13.3 % | 0.0 % | 3.2 % | 94.0 % |
{{TT24}}
{{TT32}}
| 48 | 20.7 % | 31.6 + 0.7 % | 16.4 % | 15.3 % | 5.9 % | 3.5 % | 0.7 % | 96.7 % |
| 64 | 20.8 % | 38.2 + 0.8 % | 13.5 % | 14.0 % | 3.7 % | 4.2 % | 0.7 % | 97.6 % |

Steady state (after the first placement; the 480 s start-up taken out):

| bots | trip (+ retry) | idle | walk + up + down | place | peer + handover | named |
| --- | --- | --- | --- | --- | --- | --- |
| 12 | 8.5 % | 9.5 % | 49.5 % | 18.0 % | 0.0 % | 92.6 % |
{{ST24}}
{{ST32}}
| 48 | 38.7 + 1.0 % | 22.4 % | 20.8 % | 8.0 % | 4.6 % | 96.5 % |
| 64 | 47.7 + 1.1 % | 18.4 % | 19.0 % | 5.1 % | 5.9 % | 97.8 % |

The 8-minute start-up is the same at every size:
- **The supply read** (`supply_read` 380 s): one bot walks to and opens all 112 supply chests while every other bot waits (`supply_wait` = (bots - 1) x 380 s). Then each bot sets its spawn at a bed (`spawn`).
- **Share of a 30-minute bench:** 20 %, the largest single share at every crew size.
- **Share of a 5-hour build:** 2 %. So it is not one of the two limiters below. It is a cheap later win: split the 112 chests among the waiting bots (`run.rs` supply-read block, `read_supply` already takes a site list).

## Speed and the crew size N*

The Rust server and the bot host run in one process (`aipbot sim serve`), and its game loop is one thread.
- The host's cpu seconds per wall second stay at about 0.9-0.95 whatever the crew size or `CI_CPUS`.
- So speed is about 0.93 / (cpu seconds per game second). It reaches 1.0 only while the host needs at most about 0.93 cpu seconds per game second.
- Measured on an idle machine:

  | bots | cpu s per game s | speed |
  | --- | --- | --- |
  | 12 (VPS at load 5-15) | 0.69 | 1.35 |
  | 48 (PC) | 1.55 | 0.58 |
  | 64 (PC) | 1.81 | 0.50 |

  {{SPEEDLINE}}
- A second cpu does not help until the host itself is split.

{{NSTAR}}

**Required:** 300,650 blocks in 300 game minutes = **1,002 blocks per game minute** (the blueprint's 300,650 place tasks).

**Measured best:** {{BEST}}. The crew output per game minute rises from 12 to 32 bots and then stops rising:
- placed at 20 game minutes: 2,202 / 3,809 / 4,807 / 4,904 / 5,591 for 12 / 24 / 32 / 48 / 64 bots;
- placed at 30 game minutes: 48 bots 7,863, 64 bots 7,657;
- crew output in the last 10 minutes: 288 at 48 bots, 201 at 64, falling.

Per-bot steady falls from 15.0 (12 bots) to 5.4 (64 bots). The gap is a factor of {{GAPX}}, and the steady time tables say where it goes.

## Limiter 1: supply trips that bring nothing, because the bot's pack is full

**Evidence:**
- From 24 bots up, most supply trips come back empty. Each `supply trip for` line in the logs:

  | bots | trips | empty (`got {}`) | of them with 0-1 free slots | bots looping |
  | --- | --- | --- | --- | --- |
  | 12 | 56 | 0 | 0 | 0 |
  | 24 | 1,091 | 992 | 991 | 3 |
  | 32 (23.5 min) | 750 | 619 | 587 | 4 |
  | 48 | 816 | 608 | 564 | 9 |
  | 64 | 1,151 | 902 | 898 | 11 |

- Typical line: `Bd0x15: supply trip for {"composter":4} (1 kinds, 1 free slots, chest 20,-60,33): got {}; short {"composter":4}`.
- The items were in stock: the 48-bot run ended with no `outOfStock` list.
- The empty trips are made by a few bots, again and again: Bd0x19 124 times, Bd0x15 120 times in the 48-bot run.
- **Steady trip share:** 8.5 % (12 bots), 16.8 + 3.1 % (24), 38.7 + 1.0 % (48), 47.7 + 1.1 % (64).
- **Idle:** the largest idle reason at 48 and 64 bots follows from these trips: `idleBy:the ready work needs items that are out of stock`, 9,644 and 11,370 bot-seconds. These are bots whose own trips failed (the claim's `skip` from the stock index).
- **The hand-over pool:** it serves few of the asks (`pool 157/506` at 48 bots, `330/976` at 64) and adds `peer` + `handover` 4.6-5.9 %.
- **Effect:** the trips take the per-bot rate down from 15.0 to 5.4. Output falls in the last 10 minutes (64 bots: 348 -> 201) as more bots get stuck.

**Code:**
- `rust/aipbot/src/build/drive/trips.rs:148` `supply_trip`: the first leg starts with no free-slot check. Only legs 2-3 check `free_slots() <= 2.0` (line 154).
- `trips.rs:353` `trip_bill`: the bill's room is clamped to `max(free - reserve - FETCH_SLACK, 1)`, so a full pack still asks for one slot.
- `rust/aipbot/src/build/supply.rs` `fetch`: it gives up at once with `free_slots() <= 1` (lines 1107, 1147, 1168), and takes no box out of the chest with `<= 2` (line 1217). A box needs one slot to carry it and one for what it holds.
- `rust/aipbot/src/build/drive/run.rs` (the `base` trip at line 709 and the `Claim::Need` trip at line 890): after an empty trip, the bot tries again 1 s later (`trip_retry`) or a minute later. It never frees its pack.

**Change:**
- When a trip starts with 2 or fewer free slots, put back at the chest first what the bot carries that is not on its own upcoming bill. The bill is `job.upcoming(name, ...)`, as `trip_bill` reads it; the temporary block and tools stay.
- Use `supply::deposit` (`supply.rs:770`), then fetch.
- If nothing can be put back, park the trip and let the claim pick work from what it carries, instead of walking to the chest.
- Log what was put back. This also shows what clogs the packs, which these logs do not.
- Files: `rust/aipbot/src/build/drive/trips.rs`, `rust/aipbot/src/build/supply.rs`.

**Not a retry of the measured losers:**
- The seven fallback-supply fixes changed stock order and supply choice. This change only empties a full pack.
- It is not a supply gate or claim order either.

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
- On this blueprint most cells in reach are not clickable from the stance (hanging floors: no face to click against), so the chosen stance is clickable for the seed and little else.

**Change:**
- Rank the stance candidates by the batch they really give: run `way` for each cell of `c.reach` in the candidate pass, cheaply, with the same `over`.
- Choose the seed among the first few ready seeds by that batch.
- Refuse a 1-2-cell claim while a stance with a batch of 8 or more is ready within the bot's tour area. Fall back to the small claim only when none is.
- Files: `rust/aipbot/src/build/job/claim.rs` (`claim`, the candidate scoring and `EVAL`), `rust/aipbot/src/build/job.rs` (the constants).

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
  - `simci-1213-1810-9e4e23a2-msbb32/` (32 bots; `state=ended` at 23.5 game min, the harness's wall guard under VPS load 50-170).
- PC, tree of `9e4e23a2`: `msbench-pc/1213-180423-b48-b39eef4044ec/` (48 bots), `msbench-pc/1213-180358-b64-b39eef4044ec/` (64 bots).
- {{PCRERUNS}}
- `task_gross` rerun: `simci-*-5870ebd0-msbb12/`.
- Frozen runs before the fix (tree `03534467`): `simci-1213-1733-03534467-msbb12/`, `-msbb48/`, `-msbb64/`, and the PC's `simci-1213-165*-661fd28d-msbb{12,64}` on the PC.
- Proof runs: `simci-1213-1655-0a264f9c-msbb4-rd2ea/` (main) and `simci-1213-1705-03534467-msbb4-rd2ea/` (names).
