# Real-server evaluation on three worlds in parallel: rules and result (plan 101, task t18)

This page holds the conditions and decision rules of the real-server evaluation `scripts/eval/plans/final-real.txt`, committed before the first measured run, and (below the line "Result") what the runs gave.

## Rules, fixed before the first measured run (2026-12-17; not changed after the first result)

**Commit under test.** `bc1a83772a61c348ceb2d9b96258935f6971bebd`, the gated commit of `docs/results/eval-101-sim.md`. The runs use a detached checkout of exactly that commit plus the one commit that adds this page,
the plan file and the report's server table (`scripts/eval/report.py`, its test): no bot, server or harness code differs. The bot host is built once, before the first run. A fault found becomes a finding; no bot code is changed.

**Conditions** (the plan file is the truth). Each on three real Fabric 1.21.1 test worlds (1, 2, 3) at the same time, one condition after the other, 4 bots, `supply`, 20 ticks/s, early stop off:

| batch | condition | blueprint | ground | game min | builder | set beside |
|---|---|---|---|---|---|---|
| A | `a/sweep` | main storage, region `202,30,172,281,53,196` | superflat, world seeds 1601, 1602, 1603 | 30 | sweep (`BUILD_SWEEP=1`) | simulated `a/sweep` |
| B | `c/old` | `easy-ironfarm-lowcost` | three new random natural worlds (seeds drawn from the label) | 60 or until done | old (the default) | simulated `c/old` |
| C | `a/old` | as A | as A, the same seeds | 30 | old | simulated `a/old` |

- **Builder of batch B.** The simulated report says "Recommendation: not decided", so it recommends no new default, and the builder in force stays the old one (`BUILD_SWEEP` off). B therefore runs the old builder.
- **If the time runs out, C is left out**, with the reason written down.

**When the simulator counts as confirmed for a condition.** Only if the condition has 3 valid real worlds and their median lies inside the simulated min to max range widened by 15 % (minimum x 0.85, maximum x 1.15),
in new right cells per crew game minute, both counted by the server's judge:

| condition | simulated min to max (5 seeds) | widened by 15 % |
|---|---|---|
| `a/sweep` | 799.9 to 806.5 | 679.9 to 927.5 |
| `c/old` | 14.7 to 19.6 | 12.5 to 22.6 |
| `a/old` | 15.3 to 25.8 | 13.0 to 29.7 |

Outside it: not confirmed. Fewer than 3 valid worlds: INCONCLUSIVE, neither confirmed nor refuted. The verdict is about the rate only; wrong cells and containers are reported beside it.

**When a world is INVALID.** When the harness says so (`scripts/t26/validity.js`), and also when the server ran below 19 ticks/s over a window of more than 10 s during the measured run: game time is read every 2 s
through one open RCON session, and for each sample the shortest window after it that is longer than 10 s is judged. Setup (world generation, stock) and the judge's readout are outside the measured run. An INVALID world is
repeated at most twice, on its own seed. It stays in the list of INVALID runs.

**Before each batch:** the gate is idle and `main-stage` has no commit it has not judged, no deploy is running, worlds 1 to 3 are free, memory and load are noted. No build and no bench is started beside a batch. If the gate
starts by itself during a batch (somebody else's push), the batch goes on and the tick rule above decides; the page says so.

**Known differences between the real and the simulated runs, not removed:** the real servers have view distance 10 (the simulated one 32; the bots ask for 32 in both); seeds and sites of the natural worlds are others than
the five simulated ones (the spread of the ground is part of the sample); the flat worlds have the crew's normal start cells, the simulated ones `MS_START_SEED` 1 to 5.

A plumbing check with 2 game minutes under another label (`t101-smoke`) comes before the measured runs; its numbers are not used.

## Result

Run on 2026-12-18, 01:10 to 03:22 (batch A 01:10 to 01:42, B 01:43 to 02:46, C 02:50 to 03:22), on worlds 1, 2 and 3 of the VPS at the same time. **All 9 measured runs were valid on the first attempt** (no INVALID world, so none was repeated);
the tick rule holds for each of them (lowest window over 10 s: 19.63 ticks/s, in batch B). Nothing was left out. The gate was idle before and after every batch.

The report names commit `3f6bfa5b` for every run: that is the gated `bc1a8377` plus the rules commit. The two differ only in this page, `scripts/eval/plans/final-real.txt`, `scripts/eval/report.py` and its test; no bot, server or harness code.

### Verdict by the committed rule

| condition | valid worlds | real min / median / max | widened simulated range | verdict (rate only) |
|---|---|---|---|---|
| `a/sweep` | 3 of 3 | 677.0 / **790.3** / 793.9 | 679.9 to 927.5 | **confirmed** |
| `c/old` | 3 of 3 | 17.9 / **18.5** / 19.5 | 12.5 to 22.6 | **confirmed** |
| `a/old` | 3 of 3 | 14.2 / **15.1** / 18.7 | 13.0 to 29.7 | **confirmed** |

The rule judges the median. One single world, `a/sweep` seed 1603 with 677.0, lies just below the widened range (finding 1).

### What this does not show

- "Confirmed" is about the **rate of new right cells** and not about correctness. Finding 2 is a fault class that the simulator hardly shows although the rates agree.
- Three worlds per condition, 4 bots, 30 game minutes (region) and 60 (natural terrain). No statement about 12 or more bots, about the whole blueprint or about longer runs.
- **No build was finished**: all nine runs ended at their time limit with `correct=no`.
- Batch B ran the old builder only. The sweep builder on natural terrain (`c/sweep`) has no real-server run.
- The natural worlds are other seeds than the simulated ones, so `c/old` compares two samples of terrain, not the same sites.
- The widened range is wide for `a/old` (13.0 to 29.7), so its confirmation is weak.

### Real and simulated side by side

Real: three worlds. Simulated: five seeds of `docs/results/eval-101-sim.md`. Median (min to max), counted by the server's judge. Strokes given up are `n/a` in the simulated report; they are counted here from the `given up` lines of the
simulated logs.

| | `a/sweep` real | `a/sweep` sim | `c/old` real | `c/old` sim | `a/old` real | `a/old` sim |
|---|---|---|---|---|---|---|
| new right cells per crew game minute | 790.3 (677.0 to 793.9) | 800.8 (799.9 to 806.5) | 18.5 (17.9 to 19.5) | 18.0 (14.7 to 19.6) | 15.1 (14.2 to 18.7) | 16.9 (15.3 to 25.8) |
| wrong cells | 3,290 (3,253 to 6,575) | 2,800 (2,650 to 2,878) | 187 (185 to 217) | 241 (168 to 415) | 26,016 (25,909 to 26,039) | 25,959 (25,690 to 26,007) |
| unbuilt | 2,502 (2,399 to 5,962) | 2,194 (2,026 to 2,227) | 153 (81 to 181) | 174 (77 to 372) | 26,006 (25,893 to 26,031) | 25,949 (25,682 to 26,001) |
| misplaced | 246 (193 to 248) | 243 (241 to 246) | 21 (20 to 26) | 20 (16 to 23) | 7 (6 to 12) | 8 (6 to 12) |
| extra | 540 (420 to 608) | 380 (355 to 421) | 16 (13 to 78) | 59 (20 to 71) | 4 (1 to 4) | 0 (0 to 1) |
| containers wrong | 53 (41 to 63) of 69 | 41 (39 to 52) of 69 | none in the blueprint | none | 69 of 69 | 69 of 69 |
| of them empty / not placed / wrong items | 51 (39 to 61) / 2 / 0 | 39 (39 to 49) / 2 (0 to 2) / 0 (0 to 1) | - | - | 0 / 69 / 0 | 0 / 69 / 0 |
| longest stall, s | 81 (63 to 90) | 63 (53 to 92) | n/a | n/a | n/a | n/a |
| strokes given up | 1 (1 to 2) | 1 (0 to 1) | n/a | n/a | n/a | n/a |

The differences of `c/old` and `a/old` are small against their spread, and no cause was looked for. The clear differences are all in `a/sweep`.

### Findings (nothing was changed in the code under test)

`build_t-wN.log` below means `/mnt/data/forgeaip-play/t26/out/eval-eval-101-real-a-sweep-1218-011001/build_t-wN.log`; "t" in a stroke line is the moment the bot took the stroke on, counted from the start of the sweep's work, about
2 minutes after the start of the run.

1. **`a/sweep` seed 1603 (world 3), 677.0 against about 790: for about seven minutes no stroke was begun, until the blocked stroke 10 was given up.**
   - What the log shows: stroke 10 ended `Blocked("Wall at 31.66,-53.00,5.48 ... packed_mud ...")` at t 777 s, with a temporary block of the crew in its lane (line 511). It was given up (`no chest`, 1,760 cells) only at about minute 28.5 of 30
     (lines 843 and 844). No stroke was begun between t 1,150 s (stroke 66) and t 1,575 s (stroke 26); in that time the crew did rest work (`sweepRest` from 336 to 1,616 bot-seconds, `sweepRun` unchanged at 746), and `placed` rose only from 19,807 to
     19,945 between minutes 22 and 29. Strokes 20, 24 and 26 started as soon as stroke 10 was given up; line 857 then counts 13 free strokes and names 12, each "after" another one (32 after 26, 41 after 20, 43 after 41 ...).
     Twelve strokes never ran. In the other two real runs and in all five simulated ones stroke 10 ended `Done`; its last run began at t 599 to 736 s.
   - Inferred, not logged: that 20, 24 and 26 waited for stroke 10 itself. No line says "after 10"; the order is the same in all eight runs.
   - Cause not found: why no chest was to be had for stroke 10. Checked: the supply trips, where "chest" comes up short in single trips and is delivered in others, and the giving-up code (`rust/aipbot/src/build/sweep/drive.rs`, which parks a short
     stroke and tries again). The two other worlds ended with 52 chests left over.
   - **The 801 position corrections are not the cause.** 722 of them are one burst of 37 s from minute 29.4 on, all of bot Bd3b: it stood against the supply chest at 30 -59 7 (line 884, `no progress toward 30,-59,7 (walk; there chest/air/air; bot at
     29.7,-59.1,7.4 ground false)`) and is logged as `wedged at 29 -59 7` when the job stops (line 930). Without it world 3 has 79 corrections, fewer than the other two (97 and 138).
   - **The disconnect is not in the measured time.** `[validity] VALID` is line 889, the judge's result follows, and `Bd3b ended disconnected` comes after the verdict together with the other bots' disconnects (harness shutdown). The 50 temporary
     blocks it held are normal for this builder at the end of a run.
2. **On the real servers the circuits push whole rows of observers one cell away; in the simulator they hardly do.** `air <- observer` (an observer where the blueprint wants air) is 157, 158 and 79 cells in worlds 1 to 3, and 1 in each of the
   five simulated runs. Each such observer is also missing at its own place.
   - Mechanism, from the block packets in the replays (column x 42 of worlds 1, 2 and 3): the sticky piston behind the observer gets block event 0 (extend) and 0.1 s later event 2 (retract and drop the block); the observer is then one cell
     further and stays there. World 1: local y 5, z 4 to 5 at 1,025 s, and the mirrored row z 20 to 19 at 1,138 s. World 2: z 4 to 5 at 1,306 s. World 3: z 20 to 19 at 1,042 s. A short pulse that makes a sticky piston leave its block is vanilla behaviour.
   - World 3 has half as many because stroke 33 (the pistons and observers of the first row) never ran there; stroke 39 (the other row) did.
   - Why the simulator does not show it: **cause not found.** Checked: strokes 33 and 39 ended `Done` in simulated run 1 and still only 1 observer is displaced; the simulator's code has the same block event 2 (`tools/sim/src/redstone.rs`, `check_extend`);
     the hosts' `[machine] extended/retracted` lines stop after 40 per run in all eight logs and name none of these pistons.
     The simulated runs keep no replay, so it is not known whether the pulse is missing or ends differently. A differential scenario of observer, sticky piston and observer would decide it.
   - Effect: it explains most of the higher `extra` (540 and 608 against 355 to 421 in worlds 1 and 2) and half to three quarters of the higher `unbuilt` there.
3. **The sweep's planning takes about eight times as long as the simulator charges.** Real: the four bots wait together 507 to 512 s for `wait: the sweep's plan`, about 127 s each. Simulated: 20 to 26 s together. The simulator charges a fixed time per cell
   (`PLAN_MS` in `rust/aipbot/src/build/sweep/drive.rs`, taken from the whole blueprint on 8 threads), which is 16 s for these 48,000 cells. So a real run begins its strokes nearly two minutes later in a run of 30. Three worlds planned
   at the same moment here; how long one alone takes was not measured.
4. **Containers: whether the limit of 30 minutes or a fault leaves them empty is not decided for the 39 that are common to both sides; the empty ones above that are reach (world 1) and unfinished strokes (world 3).** Wrong are 41 to 63 on the
   real servers and 39 to 52 in the simulator; nearly all are `empty`, that is placed and not filled.
   - The common 39: world 2 and simulated runs 1, 2 and 4 all end with exactly 39 empty ones. Filling comes in one burst and then nearly stops: the counter of fill tasks done stays at 29 from minute 22 to 30 in simulated run 4 and from minute 26 to 30 in world 2.
     Simulated run 1 writes the reason: `contents@33,-40,18:redstone (its items would not stay: it is not locked yet, x0)` and so on. So these wait for a lock, and more minutes alone do not fill them. Not known: whether the lock would come as the build goes on
     (then the limit is the cause) or never (then it is a fault); no run was longer. World 2 wrote no reason line; that it waits for the same thing is inferred from the equal number.
   - World 1, 12 more empty ones (51): bots found no way to 15 containers (33 lines `finds no way to fill contents@...`, 25 of them `no plan`). Simulated run 3 has the same fault (17 lines, 8 containers, 44 empty).
   - World 3, 22 more (61): only 6 fill tasks were done; the strokes never ended (finding 1).
   - Simulated run 5 has 49 empty ones; its cause was not looked for.
5. **Stroke 65 is given up in 6 of the 8 `a/sweep` runs, on both sides:** `NoFloor at 32.04,-47.00,18.5` in real worlds 1 and 3 and in simulated runs 1, 2, 3 and 5 (313 cells each). Simulated run 4 never ran it. World 2 was still at it when the time ended and gave up stroke 52 instead (`Wall at 112.30,-52.00,22.50`, again
   `packed_mud` in the lane, 475 cells). The simulator shows this fault as the real server does.
6. **`c/old` world 1 has 545 corrections, 476 of them one burst** of 24 s at minute 36.9 of bot Bd1d, which repeats `follow 136,76,94->137,76,94` on the spot (`build_t-w1.log` of batch B, line 889). Cause not found; checked: the bot's log lines and the server's log, which
   has no `moved wrongly` line for it. The world's rate (18.5) is the median, so no effect on the verdict is visible.

### Plumbing checks (not measurements)

- `t101-smoke`, 2 game minutes: **9 INVALID runs, all `no_result`** (3 worlds, 3 attempts each). No bot started: docker could not mount `node_modules`, because the fresh checkout under test had no such directory to serve as the mount point
  (`make mountpoint "/app/node_modules": ... read-only file system`, `eval-t101-smoke-a-sweep-1217-232722/up-w1.log`). The empty directory was made; no tracked file was changed.
- `t101-smoke2`, the same plan: 3 of 3 valid, 0 cells built, as expected: 2 minutes are over before the planning is (finding 3).

### Logs and replays

- Report, plan and run folders (`result.json`, `world.log`, `server.log`, `server.json` per run): `/mnt/data/forgeaip-play/t26/out/eval/eval-101-real/`; plumbing checks: `.../eval/t101-smoke/` and `.../eval/t101-smoke2/`.
- Harness logs: `/mnt/data/forgeaip-play/t26/out/eval-eval-101-real-{a-sweep-1218-011001,c-old-1218-014329,a-old-1218-025016}/build_t-w{1,2,3}.log`.
- Replays, one per bot (36 files, pinned, so never removed by the cap): `/mnt/data/forgeaip-play/t26/replays/build_t-eval-eval-101-real-*.mcpr`.
- Tick samples, server logs, state of the machine before and after each batch, helper scripts: `/mnt/data/forgeaip-play/t101-real/`.
- Simulated side: `/mnt/data/forgeaip-play/t26/out/eval/eval-101-sim/runs/`.

### The report, unedited (`report.md`, made again after the server figures of batch C were there)

```text
# Evaluation report

Metric: new right cells per crew game minute (the server judge's count, valid runs only). Intervals: 95 % bootstrap of the median, 10000 resamples.
With 5 runs or fewer such an interval is close to the smallest and the largest value: with 3, "higher" means no more than that all 3 pairs had the same sign.

## Conditions

| condition | tool | valid / started | commit | hosts | min | median | max | 95 % interval |
|---|---|---|---|---|---|---|---|---|
| a/sweep | suite | 3 / 3 | 3f6bfa5b | vps real world 1, vps real world 2, vps real world 3 | 677.0 | 790.3 | 793.9 | 677.0 to 793.9 |
| c/old | suite | 3 / 3 | 3f6bfa5b | vps real world 1, vps real world 2, vps real world 3 | 17.9 | 18.5 | 19.5 | 17.9 to 19.5 |
| a/old | suite | 3 / 3 | 3f6bfa5b | vps real world 1, vps real world 2, vps real world 3 | 14.2 | 15.1 | 18.7 | 14.2 to 18.7 |

## What stands there (median (min..max) over the valid runs)

| condition | wrong | unbuilt | misplaced | extra | containers wrong | longest stall s | strokes given up |
|---|---|---|---|---|---|---|---|
| a/sweep | 3290 (3253..6575) | 2502 (2399..5962) | 246 (193..248) | 540 (420..608) | 53 (41..63) | 90 | 1 (1..2) |
| c/old | 187 (185..217) | 153 (81..181) | 21 (20..26) | 16 (13..78) | 0 (0..0) | n/a | n/a |
| a/old | 26016 (25909..26039) | 26006 (25893..26031) | 7 (6..12) | 4 (1..4) | 69 (69..69) | n/a | n/a |

## Wrong containers by class (median (min..max))

| condition | empty | named | not_placed | wrong_block | wrong_items |
|---|---|---|---|---|---|
| a/sweep | 51 (39..61) | 0 (0..0) | 2 (2..2) | 0 (0..0) | 0 (0..0) |
| c/old | n/a | n/a | n/a | n/a | n/a |
| a/old | 0 (0..0) | 0 (0..0) | 69 (69..69) | 0 (0..0) | 0 (0..0) |

## The real servers during the runs

| condition | seed | attempt | ticks/s mean | lowest over 10 s | ms per tick median | ms per tick highest | p99 ms highest | position corrections | bursts | longest stall s | strokes given up |
|---|---|---|---|---|---|---|---|---|---|---|---|
| a/old | 1601 | 1 | 20.0 | 19.93 | 1.6 | 3.2 | 169.9 | 4 | 3 | n/a | n/a |
| a/old | 1602 | 1 | 20.0 | 19.93 | 1.8 | 3.7 | 201.6 | 1 | 1 | n/a | n/a |
| a/old | 1603 | 1 | 20.0 | 19.93 | 1.7 | 4.3 | 259.2 | 8 | 4 | n/a | n/a |
| a/sweep | 1601 | 1 | 20.0 | 19.93 | 2.2 | 4.3 | 195.6 | 97 | 17 | 81 | 1 |
| a/sweep | 1602 | 1 | 20.0 | 19.94 | 2.3 | 4.5 | 194.7 | 138 | 18 | 63 | 1 |
| a/sweep | 1603 | 1 | 20.0 | 19.93 | 2.2 | 3.9 | 184.6 | 801 | 16 | 90 | 2 |
| c/old | 104261234615599653 | 1 | 20.0 | 19.68 | 3.9 | 7.0 | 274.2 | 545 | 17 | n/a | n/a |
| c/old | 1061805481360698121 | 1 | 20.0 | 19.63 | 3.0 | 7.0 | 356.2 | 114 | 15 | n/a | n/a |
| c/old | 496372724958906637 | 1 | 20.0 | 19.9 | 2.8 | 6.3 | 205.1 | 227 | 28 | n/a | n/a |

## Runs

| condition | seed | role | attempt | valid | value | state | containers | [det] |
|---|---|---|---|---|---|---|---|---|
| a/old | 1601 | sample | 1 | yes | 14.2 | timeout | 69/69 | - |
| a/old | 1602 | sample | 1 | yes | 18.7 | timeout | 69/69 | - |
| a/old | 1603 | sample | 1 | yes | 15.1 | timeout | 69/69 | - |
| a/sweep | 1601 | sample | 1 | yes | 793.9 | timeout | 53/69 | - |
| a/sweep | 1602 | sample | 1 | yes | 790.3 | timeout | 41/69 | - |
| a/sweep | 1603 | sample | 1 | yes | 677.0 | timeout | 63/69 | - |
| c/old | 104261234615599653 | sample | 1 | yes | 18.5 | timeout | 0/0 | - |
| c/old | 1061805481360698121 | sample | 1 | yes | 17.9 | timeout | 0/0 | - |
| c/old | 496372724958906637 | sample | 1 | yes | 19.5 | timeout | 0/0 | - |

## INVALID runs (0)

none

## Reproducibility (one simulated run per condition, twice)

no simulated condition

## Conclusions

CONCLUSION a/sweep: median 790.3 new right cells per crew game minute, 95 % interval 677.0 to 793.9 (n=3 real worlds)
CONCLUSION c/old: median 18.5 new right cells per crew game minute, 95 % interval 17.9 to 19.5 (n=3 real worlds)
CONCLUSION a/old: median 15.1 new right cells per crew game minute, 95 % interval 14.2 to 18.7 (n=3 real worlds)
CONCLUSION a (old - sweep): old is lower: paired difference median -771.7 new right cells per crew game minute, 95 % interval -779.6 to -661.9 (n=3 pairs)
CONCLUSION overall: 4 of 4 conclusions stand
```
