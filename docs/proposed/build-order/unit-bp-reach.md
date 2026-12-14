# Unit bp-reach: the first failing rungs of the main-storage ladders, causes and one fix (TASK-20261214-098, 2026-12-14)

The smallest failing rungs of `unit-bp-sizes.md` were rerun on the Rust server and their parks, stalls and stock logs read. One cause sat in the placement model and is fixed here. The other causes are in files this unit may not change; they are listed with evidence.

## Result in short

- **Fixed: double chests between interactive blocks had no way.** `build/vanilla.rs` `predict` (the chest branch) joined a chest half on an *unsneaked* side click.
  - Vanilla `ChestBlock.getStateForPlacement` and the Rust server (`tools/sim/src/serve/place.rs` `chest_type`) join it on a *sneaking* one (`isSecondaryUseActive`).
  - A click on a chest or a hopper is always sneaked (`place.rs` `sneak0`: interactive neighbour), so the model never gave a `left`/`right` half there.
  - Every chest of a storage cell that had only chests and hoppers beside it was parked: `no stance reaches it (40 stances in range; rejected {... "way":12 ...})`, all 12 stances tried had no way.
- **Effect:** chest parks 6/13/13 → 0 (temp-temp1 / temp-original / doubnle-16). Chest cells wrong 6 → 0 (temp-temp1), 18 → 4 (temp-original) and 61 → 48 `chest <- chest` (doubnle-16); in the last two runs the rest are right halves whose left half was not reached.
- **No rung went higher.**
  - Every design with containers stays `contents_wrong`, because the builder fills no container contents (see unit-bp-sizes).
  - The cell-only verdicts are held back by the causes below.
- **Cost.** In two of the four reruns more chests placed meant fewer of everything else placed, because the extra items in the crew's inventories are tossed and lost (see the doubnle row).

## Before -> after (4 bots, GAME_MIN 60, STALL_MIN 5, JUDGE=1, all @pc)

"before" = the bp-sizes run (tree bc0870065d77). On temp-original and doubnle-16 a rerun on this unit's base, main 1527fcef, gave the same `placed` (306 and 2562) as bp-sizes, so the base did not move under these rows.

| design, rung | state | wrong / judged | chest cells wrong | placed | out-of-stock lines | run (msbench-pc/) |
|---|---|---|---|---|---|---|
| temp-temp1, whole | stalled -> stalled | 25 -> 25 / 648 | 6 -> 0 | 290 -> 307 | 4 -> 5 | 1214-042301-b4 -> 1214-093223-b4-rt1 |
| temp-original, whole | stalled -> stalled | 54 -> 78 / 780 | 18 -> 4 | 306 -> 260 | 6 -> 3 | base 1214-104544-b4-bto -> 1214-091146-b4-rto |
| mainstorage-doubnle-192, 16 | done -> done | 1243 -> 1659 / 6912 | 61 -> 48 (`chest <- chest`) | 2562 -> 2362 | 0 -> 5 | base 1214-105719-b4-bd16 -> 1214-095841-b4-rd16 |
| ms_Self_Assigning_SuperBulk, 16 | **stalled -> done** | 4413 -> 4075 / 13312 | - | 1986 -> 2270 | 3 -> - | bp-sizes -> 1214-095923-b4-rsb16 |

- **The doubnle regression, from the run's `[materials]` and time lines:**
  - 112 chests are now placed (`chest 118 = 112 + 2 + 0 + 4`).
  - The crew's `toss` drops rise from 18 to 45 (polished_blackstone_button) and 22 for chest.
  - Tossed items despawn: 4 buttons are lost, 2 buttons are still to place, and the run reports `out of stock (polished_blackstone_button)`.
  - `trip_retry` rises from 149 to 1321 bot-s and `escape` from 6 to 157 bot-s.
- **Fix belongs in:** `supply.rs` (how much a trip takes) and the inventory's toss rule. Both are outside this unit's files.

## Causes that remain, by class (evidence from the logs above)

1. **out_of_stock from hoarding (supply.rs, not this unit's file): what ends the small whole builds.**
   - The bench stocks `ceil(n x 1.05)` per kind (scripts/t26/build_t.js), so a kind with 1 to 19 blocks has at most 1 spare.
   - Supply trips take whole boxes, for example `supply trip for {..."observer":30...}: got {"observer":57,...}` (temp-temp1) and `"hopper":30` for 10 wanted (temp-original).
   - The other bots then find the kind empty: `out of stock (dispenser, composter)`, `the trip brought nothing`.
   - The last claim lines are `4 ready, 1 doable with what it carries`: the ready work needs items that other bots hold.
   - Most stalls in the bp-sizes runs are `wait: nothing to claim` or `retry: the trip brought nothing` (temp-temp1 13 of 16, temp-original 10 of 11, slice-4-2-single 12 of 18).
2. **Tall temporary pillars dug from the bottom (claim rule in job/claim.rs, not this unit's file).**
   - `drive/temps.rs` releases a tall own pillar "a tall column: from its top".
   - The claim rule for `untemp` admits only standing stances unless the bot owns the block, wraps up, or is in its end game.
   - So the crew digs the column's foot from the ground, and the upper blocks are left floating.
   - Example, temp-temp1: column 33,-60..-55,2. Its lower cells were dug; 33,-55,2, 33,-52,2 and 33,-51,2 were left with `neighbours up:air down:packed_mud ...` and parked `0 stances in range`.
   - These are 20 of the 25 parks in the rerun, and they hold the job in `stage cleanup`.
   - A fix offers an untemp only when no ledger temp of the same column stands above it, or lets any bot build up for an untemp whose column is released. Both are in job/claim.rs.
3. **Scaffolds planned into terrain (job/work.rs, not this unit's file).**
   - SuperBulk-16: `parked scaffold 39,-61,10 (outside): no stance reaches it (... "way":12 ...); the cell holds grass_block`.
   - The support plan puts a scaffold into a ground cell under the flat surface. No click can place into a solid cell, so the task can only park. 20 scaffold parks in that run, 20 in doubnle-16.
4. **Ascending powered rails in parallel rows (rail order, rails.rs / sequence, not this unit's files).**
   - SuperBulk-16: `parked place 42,-59,1 (powered_rail) ... "way":12`. The blueprint (local 18,1,54) wants `ascending_east`, between `ascending_east` rails north and south and an `east_west` rail west.
   - Vanilla RailState.place takes `ascending_east` only when the north/south neighbours cannot connect (`ns` false) and the rail above-east stands.
   - While a north/south neighbour still has a soft connection (its own west or east-up rail not yet placed), the shape is the look's `east_west` and never ascends.
   - The order must place each row's neighbours first. Count: 7 to 14 parks per run.

## Not reached

- The 32/64 rungs and the whole-12 runs were not rerun: every 16 rung fails first (bp-sizes).
- The high-cells-over-air (29-40 up), view-distance and chest-site limits named in the task show only in larger rungs. They are not measured here.

## B2 check (mover shared with B2)

See the last section. Equal-seed sweep of the 6 move_a and 10 mine_b lines of `b2plan-1213r.txt`, both arms @pc:
- base: main 1527fcef (`sweep-bpreach-base`)
- fix: 07faa1fb (`sweep-bpreach-fix`)

The CI clone is a private one, `simci/repo-bpreach`, cloned from the local repository so that nothing is pushed. Its build step runs on the VPS (sweep.sh builds in its clone); that is the only VPS build of this unit.

**Result:** every line that has a result in both arms ends with the same `[det]` hash (identical runs). Nothing on the move_a / mine_b path places a chest.

| test | base 1527fcef | fix 07faa1fb |
|---|---|---|
| mine_b | 8/10, `[det]` per line | 8/10, the same 10 hashes |
| move_a | m1 3/4, m2 3/4, m4 4/4 (same hashes as fix); m3, m5, m6 rc 137 (killed, no result) | m1 3/4, m2 3/4, m3-m6 4/4 (22/24) |

No line that passed on the base fails on the fix. Summaries: `t26/out/sweep-bpreach-{base,fix}/summary.txt`.
