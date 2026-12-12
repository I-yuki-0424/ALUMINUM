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

RESULTS

## Not done

NOTDONE
