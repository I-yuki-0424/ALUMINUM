# Unit bp-reach: the first failing rungs of the main-storage ladders, their causes, and a chest fix held back (TASK-20261214-098, 2026-12-14)

The smallest failing rungs of `unit-bp-sizes.md` were rerun on the Rust server and their logs read for parks, stalls, pockets and stock. One cause in the placement model was found and fixed. The fix is **held back** because it made 2 of the 4 rungs worse; the measurement says why. No ladder went a rung higher. Every cause is listed below with evidence.

## Result in short

- **No rung went higher.** 2 of 4 rerun rungs got worse with the fix, 2 got better. Every design with containers stays `contents_wrong`: the builder fills no container contents (unit-bp-sizes).
- **Found, fixed, then held back: the chest model had the vanilla sneak rule backwards.**
  - In `rust/aipbot/src/build/vanilla.rs`, `predict`'s chest branch has `if !c.sneak && horiz(f)`. Vanilla `ChestBlock.getStateForPlacement` and the Rust server (`tools/sim/src/serve/place.rs` `chest_type`) join the half behind the clicked side face on a *sneaking* click (`isSecondaryUseActive`).
  - A click on a chest or a hopper is always sneaked (`place.rs` `sneak0`: interactive neighbour). So a chest half with only chests and hoppers beside it never has a way. It is parked with `no stance reaches it (40 stances in range; rejected {... "way":12 ...})`: all 12 stances tried had no way.
  - The fix is that one condition, `c.sneak`, plus a unit test (`place.rs` `a_sneaked_side_click_joins_the_chest_half`) and retiring the chest rows of the JS-oracle hash in `tests/work_l3.rs` (`states_recipes_orient_predict_equal_js`).
  - It was committed as 66afdb26 and 07faa1fb and reverted in this branch. It re-applies as is once the enclosure below is handled.
- **Why it is held back: chests placed first wall in the hoppers on them and the crew.**
  - With the chests parked, the hoppers of a storage cell went in first. With chests placeable, the chests go in first.
  - The hopper on top of a chest then has no way: `parked place 33,-51,4 (hopper): no stance reaches it (40 stances in range; rejected {... "way":12 ...}); neighbours up:hopper down:chest west:chest`, and `unblock: nothing to dig out ... (hopper: kept; chest: kept ...)`.
  - A bot that places there is closed into one or two cells: `Bd0d: nothing to do in the 1 cells it can reach: out of the pocket`.
  - It leaves by digging a built block, which becomes a place task again: `dug the built smooth_quartz_stairs at 34,-51,9 on the way out ... a place task again`.
  - Pocket escapes rise from 7 to 189 on doubnle-16 and from 0 to 6 on temp-original.
  - The fix belongs to the enclosed-cells layer: a hopper or other cell enclosed by a chest pair must go in before the pair, or the stance must be kept open. That is the claim and order code (`job/claim.rs`, `sequence/*`), which is outside this unit's files.

## Before -> after with the fix (4 bots, GAME_MIN 60, STALL_MIN 5, JUDGE=1, all @pc)

"before": temp-original and doubnle-16 were rerun on this branch's base, main 1527fcef (`base` runs). They gave the same `placed` as bp-sizes (306, 2562), so the base had not moved. temp-temp1 and SuperBulk use the bp-sizes runs.

| design, rung | state | wrong / judged | chest cells wrong | placed | pocket escapes | run before -> after (t26/out/msbench-pc/) |
|---|---|---|---|---|---|---|
| temp-temp1, whole | stalled -> stalled | 25 -> 25 / 648 | 6 -> 0 | 290 -> 307 | 0 -> 0 | 1214-042301-b4 -> 1214-093223-b4-rt1 |
| temp-original, whole | stalled -> stalled | **54 -> 78** / 780 | 18 -> 4 | 306 -> 260 | 0 -> 6 | 1214-104544-b4-bto -> 1214-091146-b4-rto |
| mainstorage-doubnle-192, 16 | done -> done | **1243 -> 1659** / 6912 | `chest <- chest` 61 -> 48 | 2562 -> 2362 | 7 -> 189 | 1214-105719-b4-bd16 -> 1214-095841-b4-rd16 |
| ms_Self_Assigning_SuperBulk, 16 | **stalled -> done** | 4413 -> 4075 / 13312 | - | 1986 -> 2270 | 17 -> - | bp-sizes -> 1214-095923-b4-rsb16 |

- doubnle-16's time lines say the same: `escape` rises from 6 to 157 bot-s and `trip_retry` from 149 to 1321 bot-s.
- The extra chests also crowd the inventories: tosses rise from 18 to 45 (`[materials]`, polished_blackstone_button). That loses only 2 to 4 items, a minor part of the loss.

## Every design: top park, top stall, the mover's failed plans (bp-sizes runs, before any change)

| design, rung | top parks | top stall | `no way ... (no plan (nodes, 80001` | pocket escapes |
|---|---|---|---:|---:|
| temp-temp1, whole | 18 untemp (outside), 6 place chest | 13 wait: nothing to claim | 118 | 0 |
| temp-original, whole | 23 untemp, 13 place chest | 6 wait: nothing to claim | 73 | 0 |
| temp-mainstorage-upperonly, whole | 4 place white_shulker_box, 3 untemp | 4 wait: nothing to claim | 72 | 0 |
| temp-original-1slice, whole | 20 untemp, 3 place observer | 6 wait: hand-over | 139 | 1 |
| temp-sloce-bace, whole | 2 scaffold (outside) | 9 wait: hand-over | 103 | 0 |
| storage-slice-c3-bulk-2-2, whole | 10 place chest, 9 scaffold | 8 wait: hand-over | 156 | 6 |
| storage-slice-c3-bulk-4-2-double, whole | 17 untemp, 11 scaffold | 8 retry: the trip brought nothing | 105 | 11 |
| storage-slice-c3-bulk-4-2-single, whole | 10 untemp, 10 place chest | 12 retry: the trip brought nothing | 26 | 1 |
| mainstorage-doubnle-192, 16 | 15 untemp, 13 place chest | 2 wait: hand-over | 46 | 7 |
| ms_Self_Assigning_SuperBulk, 16 | 19 scaffold, 14 place powered_rail | 3 wait: nothing to claim | 81 | 17 |
| mainstorage-Original-ver1, 16 (full height: the high cells) | 4 place sea_lantern, 2 scaffold | 5 retry: the trip brought nothing | 88 | 0 |
| water-base-main-storage, 16 | none | 3 wait: the supply read | 62 | 0 |
| Pyra, Krebs, PEIS, IL002, encorder, The Ultimate Storage | no run log, or not a blueprint (see bp-sizes) | | | |
| water-base, Original-ver1, whole12 | the node harness ran out of heap (bp-sizes), no builder log | | | |

## The causes, by class

1. **out_of_stock from hoarding: what ends most small whole builds.** The fix is in `supply.rs`, not this unit's file.
   - The bench stocks `ceil(n x 1.05)` of each kind (scripts/t26/build_t.js), so a kind with fewer than 20 blocks has at most one spare.
   - Supply trips take whole boxes. temp-temp1: `supply trip for {..."observer":30...}: got {"observer":57,...}`; temp-original: `"hopper":30` for 10 wanted.
   - The other bots then find the kind empty: `out of stock (dispenser, composter)`, `the trip brought nothing`.
   - The last claims read `4 ready, 1 doable with what it carries`: the ready work waits for items other bots hold.
   - The stalls above are mostly `wait: nothing to claim` and `retry: the trip brought nothing`.
2. **Tall temporary pillars dug from the bottom: the untemp parks.** The rule is in `job/claim.rs`, not this unit's file.
   - `drive/temps.rs` releases a tall own pillar with "a tall column: from its top".
   - The claim rule for `untemp` admits only standing stances unless the bot owns the block, wraps up, or is in its end game. So the crew digs the column's foot from the ground and leaves the upper blocks floating.
   - temp-temp1, column 33,-60..-55,2: the lower cells were dug. 33,-55,2, 33,-52,2 and 33,-51,2 were left (`neighbours up:air down:packed_mud`) and parked with `0 stances in range`.
   - These are 20 of the 25 parks of the rerun, and they hold the job in `stage cleanup`.
   - Possible fixes: offer an untemp only when no ledger temp of the same column stands above it, or let any bot build up for a released column.
3. **Scaffold parks: two different causes**, both in the support plan (`job/work.rs`, not this unit's file).
   - SuperBulk-16: 2 of the 20 scaffold cells lie in the ground. `parked scaffold 39,-61,10 (outside) ... "way":12 ...; the cell holds grass_block`: no click places into a solid cell.
   - The other 18 are air cells high up beside the build, for example `scaffold 42,-55,6 ... neighbours west:white_concrete east:observer`, also `way:12`. Their cause was not traced further.
   - The doubnle-16 scaffold parks were not inspected.
4. **Ascending powered rails in parallel rows (SuperBulk-16, 7 to 14 parks per run).** This is a hypothesis: `rails.rs` was not read.
   - Example: `parked place 42,-59,1 (powered_rail) ... "way":12`. The blueprint (local 18,1,54) wants `ascending_east` between `ascending_east` rails north and south and an `east_west` rail west.
   - In vanilla RailState.place, a straight rail with connectable neighbours on both axes takes the look's shape, and the shape ascends only from `east_west`/`north_south`.
   - So a north or south neighbour that still has a soft connection (its own west or east-up rail not yet placed) would keep the cell from `ascending_east`.
   - To confirm, check `rails::place` and the rail planner's order.
5. **The mover's failed plans.** Every run has dozens to 150 `no way to ... (no plan (nodes, 80001 cells ...))`: the path search used up its node cap, mostly toward cells several temps up. They were counted only (table above), not traced.
6. **Chest enclosure:** see the hold-back above. It is the cause that the chest fix exposes.

## Not reached

- **No 32/64 rung was ever run** (results.tsv has only the 16 and whole rungs).
- The view-distance and chest-site limits named in the task therefore did not show.
- The high cells (29 to 40 blocks up) are inside Original-ver1-16, which is full height. Its parks there are sea lanterns (4) and its stalls are supply stalls; the high cells were not traced separately.

## B2 check (the mover is shared with B2)

- **Plan:** equal seeds, the 6 move_a and 10 mine_b lines of `b2plan-1213r.txt`, all lines @pc (`LINE_MEM=5g PC_JOBS=6`).
- **Arms:** base main 1527fcef (`sweep-bpreach-base`) against the chest fix 07faa1fb (`sweep-bpreach-fix`).
- **Clone:** a private CI clone, `simci/repo-bpreach`, cloned from the local repository so that nothing was pushed. Its build step ran on the VPS (sweep.sh builds in its clone); that is the only VPS build of this unit.

**Result:** every line with a result in both arms ends with the same `[det]` hash, i.e. the runs are identical. Nothing on the move_a / mine_b path places a chest. The fix is now reverted, so this branch's code is the base's.

| test | base 1527fcef | fix 07faa1fb |
|---|---|---|
| mine_b | 8/10 | 8/10, the same 10 hashes |
| move_a | m1 3/4, m2 3/4, m4 4/4 (the same hashes as the fix); m3, m5, m6 rc 137 (killed, no result) | m1 3/4, m2 3/4, m3-m6 4/4 (22/24) |

No line that passed on the base fails on the fix. Summaries: `t26/out/sweep-bpreach-{base,fix}/summary.txt`.
