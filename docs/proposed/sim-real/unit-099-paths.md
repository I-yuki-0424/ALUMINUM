# Unit 099-paths: movement quality of the build mover on natural terrain (TASK-20261214-099 t6)

This unit measures the build mover's walking on natural terrain with a new movement metric, finds where the wasted movement comes from, and makes a first fix: a look-ahead in the walk follower.

Owner (2026-12-14): "climbing and walking take most of the time; in survival about 90 % of the movement is aimless looping, stopping and back-and-forth. Isn't the path calculator severely lacking?"

## What was built

- **Movement metric** (`rust/aipbot/src/build/mover/track.rs`). It samples the body at every wait of the mover while a top-level `goto` runs. The samples are game ticks; no wall clock is read. The counters are flushed into the build job's `stats` as `mv*` keys. `scripts/sim/msbench.sh` prints them at the end of its `MSBENCH` line:
  - `mv_waste` = 1 - straight / path: the share of the walked distance that a crow's flight to every reached goal would not need;
  - `mv_ratio` = path / straight of the reached walks;
  - `mv_stopped` = ticks with a goal set and the body still;
  - `mv_revisit` = cell entries into a cell left less than 10 s before, per cell change;
  - `mv_reversal` = horizontal direction reversals, per cell change;
  - `mv_replans` = searches beyond the first, per goal;
  - `mv_noplan` = tries whose search found no way;
  - `mv_in_walks` = the share of all bot-ticks spent inside a walk;
  - `mv_breaks` = routes given up mid-walk, by the follower's reason: `Floor` (the floor is gone), `NoProgress`, `OffRoute`, `EndedAt`, `NoRoom`, `Lava`, `Breath`, `Step`.

  The counters do not change behaviour: the `[det]` hashes were identical with and without them.
- **Natural-terrain scenario** (`scripts/sim/msbench.sh MS_SEED=<seed>`, also on the PC). It runs on a natural world from `$AIP_DATA/sim/worlds/<seed>`, with build_t's seeded site draw (`SEED_SITE=1`, the same site on every run) in place of the superflat world.
  - The runs below use seed 1910909542698516191 (build_t's CI world) and the owner's `easy-ironfarm-lowcost` blueprint. That blueprint is copied outside the repository to `/mnt/data/forgeaip-play/u099p/` and is never committed.
  - The site is box 7 88 4, 45x23x46, on a hillside: 9,780 cells to clear and 1,250 to place.
  - `SITE_BIOME` does not help on this seed: the Rust server's `locate biome` finds no plains, desert or savanna.
- **msbench fix:** the bench clone's `origin` pointed at the checkout's old path, from before the rename to ALUMINUM. Every VPS run failed at the fetch until `msbench.sh` started setting it on each run.
- **The fix: look-ahead in the walk follower** (`moves.rs` `aim_ahead`, used in `follow_in`). The follower used to steer to the middle of each route cell (within 0.35). A diagonal way on open ground comes out of the search as a staircase (x+1, z+1, x+1, ...), so the bot turned 90 degrees on every cell.
  - Now, on a plain walk cell, it aims straight at the farthest of the next 6 plain walk cells on the same level whose straight line is clear for the 0.6-wide body. A clear cell is a route cell, or a cell the body fits in with a floor under it that is not deadly.
  - Route cells passed on the way count as reached.
  - `BUILD_SMOOTH=0` turns it off; it is read once.
  - Test: `mover_aim_ahead_walks_a_staircase_straight`. It tests the pure function `aim_ahead` on a synthetic staircase route, with a blocking cell, a step up, a dig and a straight line. It is not a case recorded from the bench.

## Where the time goes (the owner's case: 1 bot, a small blueprint, natural terrain)

- **With the pit clearing the site (the default):** the bot spent all 20 game minutes in `prepare`. The pit cleared 194 of its 2,530 units, and nothing was placed.
  - The build mover was active for 0.4 % of bot time: 6 walks, no reversals.
  - The clearing walks go through `nav::go` and the pit's sweep (`work/jobs/pit_*`), which this metric does not see.
  - So the owner's one-bot survival build on a slope spends its time clearing, not in the build mover.
- **With the builder clearing the site itself (`BUILD_PIT=0`), the scenario used below:** the build mover does the walking, and walks are 18-37 % of bot time.
  - Even then, nothing is placed within 20 game minutes: the site is still being cleared.

## Results

Each pair ran on one tree (081856d6), with BENCH_ENV `BUILD_SMOOTH=0` for "before". All runs were on the VPS (the PC was overloaded, then unreachable). All numbers are game time.

| scenario | arm | mv_waste | mv_ratio | mv_stopped | mv_revisit | mv_reversal | goals | breaks | walk_s | climb_s |
|---|---|---|---|---|---|---|---|---|---|---|
| natural, ironfarm, 1 bot, BUILD_PIT=0 | before | **0.480** | **1.92** | 0.030 | 0.082 | 0.047 | 169 | Floor 28 | 234 | 81 |
| | after | **0.415** | **1.71** | 0.017 | 0.089 | 0.052 | 168 | Floor 31, OffRoute 1, EndedAt 1 | 163 | 61 |
| natural, ironfarm, 4 bots, BUILD_PIT=0 | before | **0.466** | **1.87** | 0.051 | 0.115 | 0.038 | 551 | Floor 41, Step 6, OffRoute 2, NoRoom 1 | 1024 | 611 |
| | after | **0.443** | **1.78** | 0.038 | 0.113 | 0.035 | 547 | Floor 27, NoProgress 12, NoRoom 6, OffRoute 6, Step 6 | 837 | 743 |
| superflat, main storage whole, 12 bots, 15 game min | before (MS_TAG=u099p6b) | 0.184 | 1.22 | 0.053 | 0.111 | 0.019 | 1528 | NoProgress 1, OffRoute 3, Step 2 | 946 | 1120 |
| | after (MS_TAG=u099p6) | 0.171 | 1.21 | 0.054 | 0.118 | 0.022 | 1392 | OffRoute 14, NoProgress 3, Floor 1 | 884 | 1207 |

Work done in the natural runs (`cleared`, the builder's own clearing):
- 1 bot: 3,119 before, 3,317 after. That is 6 % more cells cleared with 30 % less walking time.
- 4 bots: 9,350 before, 9,015 after (-4 %). Walking plus climbing went from 1,635 s to 1,580 s, but climbing rose from 611 s to 743 s, so 4 bots show no time gain.

Abandoned walks on the whole blueprint (12 bots): 270 before and 238 after, of about 1,400-1,500. Nearly all of them are `no plan (nodes ...`: the search hit its node limit, which is the "search-node limits cut paths short" candidate. Log tally: 298 before and 253 after (one walk can log more than one try).

Non-regression on the whole blueprint at 12 bots:
- placed 1,426 before, 1,433 after (+0.5 %; the limit was -3 %);
- steady rate 16.88 before, 16.95 after;
- projected finish at game minute 1,493 before, 1,486 after.

The runs were also planned with 4 bots on the natural main-storage region R4. Those runs and the first 4-bot PC run were lost when the PC went down, and were not repeated.

## Reading

- **The look-ahead lowers the waste, but not by much.** With 1 bot, the wasted share fell from 0.480 to 0.415 (-14 % relative) and path/straight from 1.92 to 1.71. Walking time fell by 30 %, climbing by 25 % and stopped ticks by 43 %.
  - With 4 bots the gain is smaller: waste 0.466 to 0.443.
  - On superflat it is about neutral: 0.184 to 0.171.
  - **The owner's "90 % aimless" is not shown by these numbers.** Even before the fix, waste is 0.47-0.48 on the slope and 0.18 on superflat.
- **A cost of the look-ahead with 4 bots:** `NoProgress` breaks rose from 0 to 12 and `NoRoom` from 1 to 6. The 1-bot "after" run has neither, so these breaks need other bots. Two candidate causes, not yet confirmed:
  - The `clear` closure tests only the world (fits, floor, not deadly). It does not apply the crew rules the search applied to the route (occupied, busy column, doomed), so the straight line can cross a cell another bot holds or is about to change.
  - The passed-cell test `(i..ti)` leaves out `ti` itself. A bot standing in `route[ti]`'s cell with `i < ti`, and nothing further in sight, may stand on its aim until the 4 s no-progress timeout.
  - Each such break costs up to 4 s plus a replan. Next: apply the crew rules (`hooks.rules`) in `clear`, and count the bot as having reached `route[ti]` when it stands in that cell.
- **Most of the remaining waste is not in the follower:**
  - `Floor` breaks dominate on natural terrain: clearing digs the floor of the bot's own route, then the bot replans. That needs coordination between claim and dig (`claim.rs`, `drive/work.rs`: owned by t4, t5 and t7, not this unit).
  - Revisits are 8-12 % of cell changes with or without the fix: goals change between walks (the next claim is behind the bot), not inside one walk.
  - Replans per goal are low (0.00-0.20), and no route flips between equal-cost paths appear inside a walk. The search keeps its route; route flipping is not the cause.
  - `mv_in_walks` is 0.18-0.37: most bot time is outside the mover's walks (digging, placing, claim search, waits).
- **Open, in order:**
  1. Raise or slice the search's node limit for build walks: 238-270 walks per 15 minutes at 12 bots end `no plan (nodes`.
  2. The pit clearing of a sloped site (the owner's actual one-bot case) has no movement metric. Hook `nav::go`'s top-level walk the same way and measure it.
  3. Coordinate floor digging with the route, so a cleared floor does not break the route (`Floor`).
  4. Apply the crew rules in the look-ahead's cell test (`NoProgress`, `NoRoom` with 4 bots).
  5. Order claims so the next goal is ahead of the bot (revisits).

## Commands

```bash
# natural terrain, the owner's small blueprint (a copy outside the repository), builder clearing the site itself, before/after on one tree
MS_LITEMATIC=/mnt/data/forgeaip-play/u099p/easy-ironfarm-lowcost.litematic MS_SEED=1910909542698516191 BOTS=1 GAME_MIN=20 MS_TAG=u6a1 MS_TOOL_VOL=2000 \
  BENCH_ENV="BUILD_PIT=0" scripts/sim/msbench.sh            # before: BENCH_ENV="BUILD_PIT=0 BUILD_SMOOTH=0"
# non-regression
MS_LITEMATIC=/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic BOTS=12 GAME_MIN=15 MS_TAG=u099p6 scripts/sim/msbench.sh
DIRTY=1 scripts/pc/rust.sh run 'cd rust/aipbot && cargo test --release -q mover'    # 6 passed (VPS, 2026-12-14)
```

Note on the PC runs:
- `MS_SEED` on the PC (`msbench-pc.sh`) never completed a run: the PC first slowed (load above 30), then could not be reached. It is untested. Every number above comes from the VPS.
- The PC's blueprint cache (`msb/bp-<content hash>`) keeps the first file name it was given. A copy under another name finds no file, so use the owner's file name.
- Several runs started at the same moment race on shipping the same tree. Start them a minute apart.
