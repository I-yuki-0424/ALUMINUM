# The line executor: one area per bot, the planned queue worked step by step (unit line, TASK-20261212-097)

The executor of the owner's pipeline of 2026-12-12 (blueprint -> one area per bot -> kit in first-use order -> the planned queue, placed from as
few stances as possible). It replaces the claim/park/tour/pool builder on the placing path; the old builder still runs when `BUILD_PLAN` is unset.
Code: `rust/aipbot/src/build/line/` (`mod.rs` selection, shared progress, plan loading; `plan.rs` the reader; `kit.rs` the kit list; `exec.rs` one
bot's drive). Hook: `host/service/construct.rs` (`order_drive` registers the crew's members and file, `run_of` picks the drive).

## How to select it

| `BUILD_PLAN` | what runs |
|---|---|
| unset, empty, `0` | the old builder (`build/drive`), unchanged |
| `auto` | the host runs the order planner (`build/sequence::make`, as `aipbot sequence static`) on the job's `.litematic` when the first bot starts: one area per crew member, the operator's temporary block (`TEMP_BLOCK`) |
| a path | an `AIPORDER 1` or `AIPORDER 2` file (`aipbot sequence static <bp> --areas N --temp-block packed_mud --out plan.txt`) |

The plan's cells are checked against the job's target when it is loaded (`line: plan vN with A areas, P place steps, K off the target`); more
than 5 % of the place steps on no target cell refuses the plan (`no_plan`): a plan of another blueprint, rotation or crop.
`scripts/sim/msbench.sh` takes `MS_PLAN=auto` (with `REGION` too: the host plans the cropped file) or `MS_PLAN=<host path>`.

## What a bot does

1. **Area.** Bot k of the crew's members takes area k; when it is done (or has none) it takes any area nobody took.
2. **Stock index.** The first bot reads the materials chests (`supply::read_supply`), the others wait for it (one read per crew).
3. **Kit.** From the current step on (6,000 steps), the items in the order they are first BUILT (`kit::first_use`), less what the pack holds,
   as much as the free pack slots hold (6 kept free): `kit::horizon` takes the longest run of the next steps whose items fit, each item
   topped up to whole stacks; the rest is the `unsecured` list (logged with the kit line, fetched by the next kit trip when the pack runs
   short of the next step's item, again in first-use order). The trip is the old builder's `supply_trip` (stock index, nearest chest holding
   the item, depot boxes unpacked beside the chest). An item a trip did not bring is not asked for again for 2 minutes (its steps are
   skipped as `lineNoStock`). `kit::split` (pack + carried shulker boxes, 27 stacks each, + unsecured) is written and tested but NOT used
   yet: the executor carries no kit boxes (see Not done).
4. **Steps** in queue order. Seam dependencies (`b:i`) wait on area b's shared counter (an atomic per area: steps handled), up to 90 s,
   then the step goes on (logged). P/T/R: if a face is in sight from where the bot stands, it clicks from there (`place::ways` from its
   feet, the plan's face preferred); else it walks (the crew mover, travel only) to the best stance: the plan's stance (version 2), then
   standable cells in reach scored by the walk, how many of the next 8 steps they reach too, and the pull toward the area's middle. The
   block is confirmed from the bot's world (the server's block update). A failure is retried once from a fresh stance, then recorded
   (`lineNoWay`) and skipped. A far bot whose check finds no stance walks to the best-scored one and looks again (its view of a far place
   may be partial). U/Q: the temporary block broken from a cell in reach. B (buckets) and F (fill) are recorded as `lineNotDone`.
   Temporary blocks are registered in the job's ledger at the click (`lineTemps`), so the mover's rules and the feed's watch know them.
   `BUILD_LINE_LAZY=1` (experiment): T/R steps are set aside and placed only when a place step finds no way without them (the ones in its
   column or within 4), U/Q of a set-aside block are dropped (`lineLazyDropped`).
5. **Stats.** Counters are atomics on the shared line; the job's `stats` (`placed`, `trips`, `lineAlready`, `lineNoStock`, `lineNoWay`,
   `lineNotDone`, `lineSeamWaits`, `lineStances`, `lineRemoved`) and `time` (`walk`, `walk_up`, `walk_down`, `place`, `trip`, `idle`, `dig`)
   are flushed every 3 s of the bot's clock: the bench's `[progress]` line reads them unchanged.

## Tests

`cargo test --release build_line`: `build_line_reads_version_1_and_2` (reader), `build_line_kit_first_use_order`,
`build_line_kit_shulker_split_and_unsecured` (kit), `build_line_places_a_small_plan_on_the_simulator` (tests/build_line_sim.rs: one bot
on the simulator, 7 blocks, a temporary block, a pillar of three with a bridge block out of its top, all taken away again, a bucket step
recorded as not done: `finished` in 163 ticks; it runs only with `AIP_DATA=/mnt/data/forgeaip-play` (or AIPBOT_SIM_WORLD) set, else it
prints `skipped`).

## Measured

All on the Rust server, 2026-12-12, host load 10-30. Main storage = the owner's blueprint (`MS_LITEMATIC`, whole, not in the repo), GAME_MIN 30,
CAP 25, `MS_PLAN=auto` (the planner in the host: cells=295561 steps=425871 temps=64581 for 1 area, 426141 / 64716 for 12, 5-6 s).

```
old builder (unit-msbench.md):  MSBENCH bots=1  game_min=30.0 placed=354 rate=11.80 ...
old builder (unit-msbench.md):  MSBENCH bots=12 game_min=30.0 placed=1084 rate=3.01 ...
line, plan order (35510071):    MSBENCH bots=1  game_min=30.0 placed=0 right=0 rate=0.00 trip_s=180 idle_s=0 walk_s=654 climb_s=88 place_s=496 wall_s=380 speed=4.74 state=done      (temps 1654, skipped 206)
line, BUILD_LINE_LAZY=1 (69cb98e8): MSBENCH bots=1 game_min=30.0 placed=0 right=0 rate=0.00 trip_s=182 idle_s=0 walk_s=564 climb_s=482 place_s=190 wall_s=465 speed=3.87 state=done temps=633 skipped=1926
line, plan order (69cb98e8):    MSBENCH bots=12 game_min=16.0 placed=0 right=0 rate=0.00 trip_s=1501 idle_s=1989 walk_s=1668 climb_s=767 place_s=405 wall_s=1531 speed=0.63 state=capped temps=1354 skipped=12495
```

**The line executor places no blueprint block of the main storage in the first 30 (1 bot) / 16 (12 bots) game minutes.** Why: the
planner's queue for an area opens with its access temporaries (1 area: the first place step is step 2,063; steps 0-2,062 are T on
layers 0-6), and the first place steps are high (P 46,6,160 is the first). One bot sets ~55 steps per game minute (1,654 temporaries
in 30 min: the executor itself is fast), but from layer 2-3 up a part of the temporaries finds no stance with a face in sight
(`lineNoWay`; the logged skips have all six neighbours air), and every step above a skipped one fails in turn. **Verified cause: the
crew mover digs the plan's temporary blocks while it walks** (1-bot log 35510071: 8 of 9 sampled `dig packed_mud` cells are T steps of the
plan; 12 bots: `untemp` 1,234 against `lineTemps` 1,354, `lineRemoved` 0): `add_temp(.., bot name, ..)` makes them the bot's own
temporaries, which the mover's rules may dig. With 1 bot, 0.00 is also fixed by the plan's order: 1,860 steps handled in 30 min, the
first place step is 2,063. `BUILD_LINE_LAZY=1` (temporaries only on demand) does not help: the early place steps need them.
Two earlier 1-bot lines (37.50, 37.77) counted temporary blocks as `placed` (fixed in c. "temporary blocks counted apart"): not results.

CI-build fixture (`tests/fixtures/CI-build.litematic`, the build_ci line of scripts/ci/plan.txt with BOTS=4 and BUILD_PLAN=auto, own clone
and CI home, judge on): **placed 318 in 15 game min (5.3 per bot-minute), 1,649 wrong cells** of 1,899 (about 330 right; wrongBy:
scaffolding 325, note_block 58, powered_rail 54, sticky_piston 50, ...; 81 cells hold something where air belongs), `lineNoWay` 792,
`lineNoStock` 137 (oak_sign, scaffolding, sticky_piston, sand: "not in the pack after a kit trip"), 109 temporaries, 10 seam waits.
Log: `t26/out/simci-1212-1900-69cb98e8-line097ci4/build_ci-fixed.log`.

## Second pass (2026-12-12 evening, branch line-fix1): CI-build, 4 bots, 15 game minutes, one run per line (PC, 2 cpus, ~100-300 s wall)

Judge `wrong` (cells wrong of 1,899; the old builder on the same fixture and crew: 1,080). Step log: `BUILD_LINE_TRACE=1` (`line-trace <bot> a<area> #<step> <kind> <cell> <s> <result> feet | item | reason`),
per-bot skip reasons, `lineFreeDug/lineFreePlaced/lineTravelDug/lineTravelPlaced/lineReturned/lineRetried` counters. Logs `t26/out/line-fix1/s1..s10-ci4.log`.

| run | change | wrong | lineNoStock | lineNoWay | note |
|---|---|---|---|---|---|
| s1 | step-1 commit + free-walk fallback | 1,743 | 160 | 758 | **step 1 NOT confirmed**: `lineTravelDug` 501, `lineFreeDug` 627, `lineFreePlaced` 1,334 (the mover digs and pillars on its own in the fallback and after it in "strict" walks: its clean-up of earlier temporaries goes through `Mover::dig`, which asks only `may_dig`) |
| s3 | strict by default (`may_dig` refuses while travelling; fallback only with `BUILD_LINE_FREE=1`), kit asks no more than the area uses | 1,588 | 366 | 1,505 | `lineTravelDug` = `lineTravelPlaced` = 0; every walk that needs a pillar fails and is counted (`walk failed: no plan (nodes` 1,521) |
| s4 | one bot at the chests (`BUILD_LINE_TRIPS=par` = old) | 1,610 | 441 | 1,834 | the last of four bots starts placing after 543 s |
| s5 | supply legs repeated while a trip brings something | 1,609 | 231 | 1,184 | |
| s7 | retry passes over the skipped steps at the end of an area | 1,608 | 428 | 1,824 | 0-3 of ~500 skipped steps per area done in a retry: the roots stay missing |
| s9 | surplus returned to the chest after a trip (`BUILD_LINE_KEEP=1` = off) | 1,602 | 155 | 2,061 | 739 blocks given back; trips take 50-75 % of bot time |

**Verified causes (measurement, not guesses):**
1. A kind that the stock holds in ONE stack (sticky_piston 53, note_block, observer ...) goes whole to the first bot that asks (`supply.rs take` withdraws a part only below a quarter of the stack): in the 4-bot run the
   first trip of one bot took 53 of the crew's 53 sticky pistons for 21 steps. The other bots then log `no stock` for every layer-1 block (266 of the first 1,785 steps), and everything above a skipped block is skipped as
   `nothing around the cell (floating)` (1,131 P + 661 T): a cascade, not 1,792 independent faults. Fix: give back what the rest of the area does not use (s9: `lineNoStock` 413 -> 155).
   It did not lower `wrong`, because the next root is movement/placement, not stock:
2. Layer 2 and up: `P ... no click after the walks` / `1 blocks around, no way (rail|chest)` (rails and chests on glass, scaffolding on scaffolding) and strict walks that find no plan (`walk failed: no plan (nodes` 3,908 tries).
   The executor never climbs: no stance is on top of its own work except the T-pillar jump (`lineJumps` 86). The old builder's pillars/bridges are what places the 819 cells it gets right.
3. `scaffolding` is 324 of the 1,602 wrong cells (a 1-wide tower: the base is skipped for stock, then `no click`).

**Time accounting** (`line: <bot> time of N s`, names 100 % of bot time): at 15 game minutes walk 3-68 %, seam 5-44 %, trip 20-75 %, place 1-8 %, failed/other/idle ~0 %.

**Skip-reason table** (the last run's `line: reasons`, counts every try incl. retries): walk failed: no plan (nodes) 3,908; P nothing around the cell (floating) 2,863; T nothing around the cell (floating) 1,588;
walk failed: no plan (no more cells) 262; no stock: redstone 68, white_concrete 49, redstone_torch 43, comparator 41, repeater 41 ...; P no click after the walks 24; R floating 24; F steps not done 24; P/R rail no way ~15.

## Regions (msbench-set, PC, BUILD_PLAN=auto, 30 game minutes, judge off; rate = placed per bot-minute, 1 / 4 bots; label `line-s10`, tree of 6114cc47)

| region | line 1 bot | line 4 bots | old builder (old-9a6f6b7d) 1 / 4 |
|---|---|---|---|
| R3 rails | 13.47 | 4.13 | 29.93 / 13.95 |
| R4 sorter | 23.75 (queue finished at 17.1 min, 407 placed) | 3.47 | 14.27 / 12.12 |
| R6 water | 2.57 | 2.94 | 22.87 / 17.76 |

R4 with one bot is above the old builder; R6 (F/B steps: `not done`, water cells) and every 4-bot line are far below it. Counts are the builder's own `placed`, not judged.

## Not done

- **The mover digs plan temporaries (fix first).** Register them under an owner that is not the bot (or as kept) so the mover's rules
  never dig them; extend the sim test with a far step between a T pillar and its U steps.
- **Climbing.** No stance is ever on top of the bot's own work in the air: a T pillar beyond reach from the ground, a floor at layer 29,
  a bridge out of a pillar's top all need the bot to stand on what it set (the planner's T pillars assume it). The stance search only
  takes cells with a floor (or air cells the mover pillars to, at a cost). This is the main fault: fix it first (stance = the top of the
  plan's own pillar, the mover's jump-place), then the planner's AIPORDER 2 stances. (Not verified as a cause; see the item above.)
- **Kit boxes.** `kit::split` is tested, but the executor carries no shulker boxes and does not set one down beside the stance; the kit is
  the pack only (`kit::horizon`).
- **Stock misses.** Items the trip did not bring (`lineNoStock`: CI-build oak_sign, scaffolding, sticky_piston, sand) are not looked into.
- **B and F steps** (water, container contents) are recorded as `lineNotDone`. Rails (R/Q) are placed as plain `rail`.
- **Seam waits** run in queue order only (no later independent step meanwhile; the file has no in-area dependencies) and go on after 90 s.
- **Out-of-order work.** Consecutive steps of one area can be far apart (the queue is wave-major); nothing reorders them locally.
- **AIPORDER 2** is read (stances, `bots`), but no planner writes it yet; untested on a real version-2 file.
- The 12-bot run hit the wall cap (load 30, 0.63 game min per wall min).
