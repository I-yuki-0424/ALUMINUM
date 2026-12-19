# Real-server evaluation of plan 102: iron farm on natural ground and the main-storage region with 12 bots, three new worlds each (task t7)

This page holds the conditions and rules of the real-server evaluation `scripts/eval/plans/p102-real.txt`, written before any result came in, and (below the line "Result") what the six real runs gave.

## Rules, fixed before the first result (2026-12-19 12:30 JST; not changed after)

**Commit under test.** `f892af41` = `origin/main-stage` `849db269` (PR 162, every plan-102 fix merged) plus one commit that adds the plan file and its coverage row. No bot, server or harness
code differs from `849db269`. The runs use a detached checkout of `f892af41` (`/mnt/data/forgeaip-play/tmp/eval102real-src`); the bot host was built once from it before the first run.

- **`849db269` is not gated.** The gate's last verdict is PASS for `a1e78b6f` (2026-12-18, main). Since then the gate refuses to start: `CANNOT RUN: only 51 GB free on the disk, needs 60` (journal of `aip-gate.service`,
  12:03). So no gated commit carries the plan-102 fixes; this evaluation measures the newest `main-stage` instead.
- **The builder is the default, the old one** (`BUILD_SWEEP` unset). eval-102-sim did not switch the default ("Not switched. `BUILD_SWEEP=1` stays opt-in").

**Conditions** (the plan file is the truth). Both at the same time, each on three real Fabric 1.21.1 test worlds made new for it, `supply`, 20 ticks/s (`SPEED=1`), early stop off, the arguments of `final-real.txt`
(`WRAP_MIN=0 EARLY=0 TEMP_BLOCK=packed_mud AIPBOT_VIEW_DISTANCE=32 BUDGET_WALL_X=20 PROGRESS_MS=30000 MEM=5g`):

| condition | blueprint | ground | worlds | bots | game min | set beside |
|---|---|---|---|---|---|---|
| `c/old` | `easy-ironfarm-lowcost` (1,501 non-air cells) | natural, `SEED_SITE=1`, three new random seeds | 1, 2, 3 | 4 | 120 | simulated `c/old` of eval-102-sim (180 min); real `c/old` of eval-101-real (60 min) |
| `r/old` | main storage, region `202,30,172,281,53,196` | superflat, three new random seeds | 4, 5, 6 | 12 | 90 | simulated `a/old` of eval-102-sim (4 bots, 120 min); real `a/old` of eval-101-real (4 bots, 30 min) |

**How the two conditions run at once.** `scripts/eval/run.sh` gives the real worlds to one suite condition at a time. So two runners ran side by side, one label each, on separate worlds:
`EVAL_ONLY=c EVAL_FIRST_WORLD=1 ... --label eval-102-real-c` and `EVAL_ONLY=r EVAL_FIRST_WORLD=4 ... --label eval-102-real-r`. After both ended, the folder `eval-102-real` was put together from them: `plan.json` = the `c/old`
entry of `eval-102-real-c` and the `r/old` entry of `eval-102-real-r` (each label draws its own `world:new` seeds), and `runs/c-old`, `runs/r-old` copied unchanged. `scripts/eval/report.py` then made the report
and its `CONCLUSION` lines from that folder. Nothing else was edited.

**No "confirmed" verdict is possible, and none is claimed.** eval-101-real confirmed a condition when the real median lay inside the simulated range widened by 15 %. Here neither condition has a simulated twin:
- simulated `c/old` ran 180 game minutes, not 120, and is itself INCONCLUSIVE (4 valid seeds of 5: F3, the pickaxe, fixed since in `91d7bb4b`);
- no simulated condition has 12 bots on the region.

New right cells per crew game minute depend on the limit (the iron farm is nearly done by minute 90 in the simulator), so rates of different limits are shown side by side, not compared by a rule.
The script's `CONCLUSION` line per condition is the only rate conclusion.

**When a world is INVALID.** When the harness says so (`scripts/t26/validity.js`), and also when the server ran below 19 ticks/s over a window of more than 10 s during the measured run (game time read every 2 s
through one RCON session per world, `sample.py` and `facts.py` of eval-101-real, copied to `/mnt/data/forgeaip-play/t102-real/`). The runner repeats an INVALID world at most twice. **Time box:** a repeat of `c/old`
takes about 2 hours; a runner still repeating after 14:45 is stopped, and the world stays INVALID with its reason.

**One run, no iteration.** This is the task's one real-server run. A fault that shows is recorded with its log lines; no code is changed and nothing is run again for it.

**Known differences to the simulated runs, not removed:** real view distance 10 (the bots ask for 32 in both); other seeds and sites than the simulated ones; the flat worlds have the crew's normal start cells, the simulated
ones `MS_START_SEED` 1 to 5. Six worlds ran at once on the VPS (eval-101-real ran three); the tick rule above decides whether that mattered.

**Plumbing.** The first start at 12:14 failed in setup for all six worlds within 60 s each (3 attempts per world, no bot started): the fresh checkout had no `node_modules` directory to serve as mount point
(`make mountpoint "/app/node_modules": ... read-only file system`, `eval-eval-102-real-r-r-old-1219-121405/up-w4.log`), the fault eval-101-real met in its smoke run. The empty directory was made, the two
state folders were kept as `eval-102-real-c.setupfail` and `eval-102-real-r.setupfail`, and both runners were started again at 12:20 under the same labels (the same seeds). These 18 setup failures are not measurements.

## Result

Run on 2026-12-19, 12:20 to 14:28 JST, both conditions at the same time: `r/old` on worlds 4 to 6 (to 13:53), `c/old` on worlds 1 to 3 (to 14:28).
**All 6 runs were valid on the first attempt.** No world was INVALID, none was repeated, and the time box was not needed. The tick rule holds for each run: the lowest window over 10 s was 19.12 ticks/s (`r/old`, world 6).
The gate did not run during the batch: it refuses to start for lack of disk.

`report.py` names commit `f892af41` for every run (section "Rules").

### The script's conclusions (quoted as they stand; `python3 scripts/eval/report.py /mnt/data/forgeaip-play/t26/out/eval/eval-102-real`)

```text
CONCLUSION c/old: median 9.8 new right cells per crew game minute, 95 % interval 9.8 to 9.9 (n=3 real worlds)
CONCLUSION r/old: median 97.7 new right cells per crew game minute, 95 % interval 84.2 to 98.1 (n=3 real worlds)
CONCLUSION overall: 2 of 2 conclusions stand
```

### End state of every run

| condition | seed | world | end | validity | judge right at start → end (non-air cells) | wrong / unbuilt / misplaced / extra | containers wrong (class) | deaths | disconnects before the verdict |
|---|---|---|---|---|---|---|---|---|---|
| `c/old` | 628785733390756064 | 1 | `time_up` (120.3 min) | VALID | 232 → 1,415 of 1,501 | 121 / 60 / 26 / 35 | none in the blueprint | 0 | 0 |
| `c/old` | 1016862558542973507 | 2 | `time_up` (120.3 min) | VALID | 233 → 1,405 | 109 / 64 / 32 / 13 | none | 0 | 0 |
| `c/old` | 160484384731087589 | 3 | `time_up` (120.3 min) | VALID | 226 → 1,407 | 123 / 63 / 31 / 29 | none | 0 | 0 |
| `r/old` | 312417925831565131 | 4 | `time_up` (90.4 min) | VALID | 454 → 9,252 of 26,919 | 17,717 / 17,444 / 223 / 50 | 65 of 69, all `not_placed` | 0 | 0 |
| `r/old` | 737723598030610635 | 5 | `time_up` (90.3 min) | VALID | 454 → 9,284 | 17,708 / 17,392 / 243 / 73 | 69 of 69, all `not_placed` | 0 | 0 |
| `r/old` | 290675913140083540 | 6 | `time_up` (90.4 min) | VALID | 454 → 8,032 | 18,948 / 18,606 / 281 / 61 | 67 of 69, all `not_placed` | 0 | 0 |

- **No build finished.** Every run ended `time_up` with `correct=no`.
- `c/old` medians (report): wrong 121 (109 to 123), unbuilt 63, misplaced 31, extra 29.
- The `disconnected` lines of every log come after `[validity] VALID`: they are the harness shutting down.
- **Containers.** The iron farm has none. In the region, every wrong container is `not_placed`. The classes `empty`, `short` and `foreign` are 0 in all three worlds.

### Path failures by cause (`scripts/sim/path_report.py` on each world's `build_t-wN.log`)

| world | a chunk | b limit | c shut in | d walled in | e goal impossible | f view vs body | largest repeat |
|---|---|---|---|---|---|---|---|
| `c/old` w1 | 0 | 105 | 0 | 91 | 27 | 3 | d: Bd1a at 79,99,-37, 79 times (`container`) |
| `c/old` w2 | 0 | 118 | 0 | 12 | 19 | 1 | d: Bd2c at 350,69,27, 10 times |
| `c/old` w3 | 0 | 119 | 0 | 33 | 18 | 15 | d: Bd3a at 582,81,463, 24 times, and f at the same cell 13 times |
| `r/old` w4 | 0 | 219 | 0 | 94 | 10 | **369** | f: Bd4j at 32,-53,4, 247 times |
| `r/old` w5 | 0 | 259 | 0 | 65 | 38 | **3,513** | f: Bd5h at 46,-53,4, 3,234 times |
| `r/old` w6 | 0 | 89 | 0 | 58 | 2 | **2,832** | f: Bd6g at 45,-53,20, 2,802 times |

- No chunk-border failure (a) and no shut-in bot (c) on any real world, natural ground included.
- Every `[path]` line has a cause from the closed list. But `path_report.py --fail-on-unexplained` **exits 1** on each real log (`UNEXPLAINED: no log of the bot host found`): on a real run the host's lines sit inside `build_t-wN.log` behind a `[host]` prefix, which the script does not take for a host log. That is a gap of the tool on real logs; the counts above are read from the same lines.

### Real and simulated side by side

Simulated: eval-102-sim (commit cdcc47d3, before the pickaxe fix and the F1 work). The limits differ, so this is a comparison of totals, not a verdict.

| | `c/old` real | `c/old` simulated | `r/old` real | `a/old` simulated | `a/old` real (eval-101) |
|---|---|---|---|---|---|
| bots, game min | 4, 120 | 4, 180 | 12, 90 | 4, 120 | 4, 30 |
| new right cells per crew game minute | 9.8 (9.8 to 9.9) | 6.6 (6.6 to 6.7), INCONCLUSIVE (4 valid) | 97.7 (84.2 to 98.1) | 10.9 (8.2 to 14.1) | 15.1 (14.2 to 18.7) |
| new right cells in the run (judge) | 1,172 to 1,183 | about 1,190 (6.6 x 180) | 7,578 to 8,830 | about 1,300 (10.9 x 120) | about 450 |
| wrong at the end | 121 (109 to 123) | 111 (87 to 134) | 17,717 (17,708 to 18,948) | 25,155 | 26,016 |
| containers wrong | none in the blueprint | none | 67 (65 to 69) of 69, `not_placed` | 69 of 69, `not_placed` | 69 of 69, `not_placed` |
| path f (view vs body), per run | 1 to 15 | 4 in 4 runs | 369 to 3,513 | 2 in 5 runs (a/sweep: 886 in 5) | not logged then |

What this shows:
- **Natural ground (`c/old`) agrees with the simulator in what stands at the end.** 1,405 to 1,415 right after 120 real minutes, against 1,423 to 1,428 after 180 simulated minutes (old builder, long baseline, unit-102-limits). Wrong 121 against 111.
  - The survey's `right` (builder's count; it includes the box's 46,109 air cells) changes little after minute 62 to 77 in all three worlds: 47,062 to 47,088 (w1), 47,038 to 47,278 (w2), 47,087 to 47,144 (w3).
  - That is like the late plateau of the simulator (unit-102-limits: "neither builder adds more than 60 blocks after minute 90"), reached earlier here.
  - So the rate per minute is higher here mainly because the limit is shorter.
- **12 bots on the region build much more than 4 bots.** About 8,800 new right cells in 90 minutes, against about 1,300 in 120 simulated minutes and about 450 in 30 real minutes with 4 bots. That is three times the bots and about six times the cells.
  - There is no simulated run with 12 bots on the region, so whether the simulator agrees is **not known**.
  - The survey's `right` (builder's count, including the box's 21,081 air cells) stood at 23,262 to 24,498 at minute 20, that is 2,200 to 3,400 non-air cells, and rose by 4,600 to 6,000 more up to minute 82.
- **Bots standing on hoppers cannot start a move** (finding 1). On the real region it is the largest path class (cause f). In the simulator the same message is rare: 8 lines in 2 of 5 `a/sweep` runs (`on dropper`), none in `a/old` (whose 4 bots do not get that far), and no 12-bot region run exists. So it is **seen on real servers and not checked in the simulator under the same conditions**.

### Findings (nothing was changed in the code under test)

`build_t-wN.log` means `/mnt/data/forgeaip-play/t26/out/eval-eval-102-real-{c-c-old,r-r-old}-1219-122011/build_t-wN.log`.

1. **A bot on top of a hopper, dropper or sticky piston is "in air" to the mover and cannot start a move for 26 to 37 game minutes** (`r/old`, all three worlds).
   - Example, world 5: `[move] Bd5h: no start at 46,-53,4 (in air, on hopper, body at -53.000, on the ground true)` (first at line 2,337, minute 18), then `closed in at 46 -53 4: no way out`. The same bot repeats `[path] Bd5h cause=f` 3,234 times, the last at minute 55.
   - The same in world 6 (Bd6g, `on hopper`, body at -53.313, 1,888 `no start` lines from minute 57 to the end at 90) and world 4 (Bd4j on a hopper 184 times, minutes 19 to 45; Bd4l on a dropper 14 times and on a sticky piston once).
   - So each world lost one bot of 12 for 26 to 37 game minutes. Whether that explains world 6's lower rate (84.2) is not shown.
   - The server says the body is on the ground; the mover's floor test does not count these blocks as floor. It is the same class as L2 of unit-102-limits ("in air, on smooth_quartz_stairs"). Cause in the code: **not looked for** (one real run, no iteration).
   - Position corrections are high on the region (604 to 2,758 per world, against 1 to 8 in eval-101's 4-bot `a/old`). They do not follow the f counts (world 6: 2,832 f, 604 corrections; world 4: 369 f, 2,333 corrections); their cause was not looked for.
2. **The region's containers are never placed** by the old builder in 90 minutes (65 to 69 of 69 `not_placed`), the same as in eval-101 and in every simulated `a/old` run. It is a limit of how far the old builder gets, not a fill fault: no container is `empty`, `short` or `foreign`.
3. **`c/old` world 1: one container goal, 79 failed searches of cause d** (`Bd1a` at 79,99,-37, purpose `container`). The cause was not looked for.

### Logs

- Report, plan and run folders: `/mnt/data/forgeaip-play/t26/out/eval/eval-102-real/` (assembled from `eval-102-real-c` and `eval-102-real-r`, `/mnt/data/forgeaip-play/t102-real/merge.py`).
- Harness logs: `/mnt/data/forgeaip-play/t26/out/eval-eval-102-real-c-c-old-1219-122011/` and `eval-eval-102-real-r-r-old-1219-122011/`.
- Replays, one per bot (pinned `eval102`): `/mnt/data/forgeaip-play/t26/replays/*-eval-eval-102-real-*.mcpr`.
- Tick samples, server logs, the machine's state before and after, and the helper scripts: `/mnt/data/forgeaip-play/t102-real/`.
  - `facts.py` was changed in one place: it picks a run folder only if that folder has the world's `build_t-wN.log`, so it skips the setup failures of 12:14.
