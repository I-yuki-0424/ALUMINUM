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

(written after the runs)
