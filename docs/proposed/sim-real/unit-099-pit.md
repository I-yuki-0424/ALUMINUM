# Unit 099-pit: a pit on a forest box digs (TASK-20261214-099, plan task t12)

A pit job on a forest box spent its time pillaring up to stations on the canopy. This page has the owner's evidence, the reproduction, the
causes and the fixes. Code: `rust/aipbot/src/work/jobs/{pit.rs,pit_expert.rs,pit_unit.rs}`. Harness: `scripts/t26/pit_f.js`.

## Evidence (the owner's creative world, 2026-12-14)

`docker logs fabric121-aipbot-creative`. The job's data was in `/mnt/data/forgeaip-play/creative121/console-data/creative/`; it was deleted afterwards.

- `job j4 created: pit 112x112x160`, started with 4 bots (Work1-4). The box was at about x 1568-1679, z -368..-257, with its top on the canopy.
- Within minutes:
  - Work1 and Work2 parked c98_-22 u14 and c99_-22 u14: `unreachable at expert_station: could not stand at the station`.
  - Work3 parked c98_-23 u13: `unreachable at mine: the same unmet precondition at the same place after two attempts`.
  - Work4: `short of an item: cobblestone`, then `waiting for cobblestone: give some in Inventory`. Its fetch-item script failed with
    `missing_item` because no chest held cobblestone.
- After that, the layer checks kept sending the units `back to work` with cells such as y 71-73 left in them. This is the loop the owner saw.
- The world's temporary block setting is empty (`settings.tempBlock ""`, so the default list starting with cobblestone).

## Reproduction

`scripts/t26/pit_f.js` on the Rust server:
- seed 1359280 (the creative seed), `BOX=1568,-368`, a 112 x 112 box;
- top = the highest block, trees included, as the console's map selection gives it: y 78 here;
- 4 bots with the best tools and no blocks, a tools chest and an empty materials chest;
- 30 game minutes, `TEMP_BLOCK=` (the owner's setting).

Ground under the box (trees and plants not counted): min 47, median 62, max 66. The box also holds a lake, about 44,000 water cells at y 41-62.

How it was run: `scripts/sim/sweep.sh` with plan line `pit pit_f 1359280 1624,-352 LIMIT_MIN=30 CAP=150 BOX=1568,-368 TEMP_BLOCK= AIPBOT_DEBUG_NOTES=1 @vps`.
- `REF` named a branch of a local clone whose origin is this repo (`CI_SRC`, `CI_HOME` in `/mnt/data/forgeaip-play/u099pit`), so nothing was pushed.
- Everything ran on the VPS: the PC's ssh hung on 2026-12-14 evening.
- A run takes 6-10 minutes of wall time.
- `AIPBOT_DEBUG_NOTES=1` prints every unit's result with its detail.

A measurement fix in pit_f.js: an unloaded cell (null) counts as unknown, not as dug. The first runs counted unloaded columns as dug.

### Before (base 82aad0a6 + the pit_f measurement fix)

First run, `TEMP_BLOCK=pumpkin` (the sweep default), box at the spawn: 13 blocks dug in 30 game minutes.
- 3 of 4 bots ended `waiting for pumpkin`.
- Their stock-tools and fetch-item scripts could not reach the chests.

Run with per-unit notes (`sweep-p099dbg`, `TEMP_BLOCK=pumpkin`, the owner's box):
- Each region's tree pass (once per region, at its first unit) took 110-133 s.
  - It mined 313-365 tree blocks per region and left 35-56 (`risen 0`: the bots had no block to pillar on).
  - It failed on 37-71 cells per region.
- Units u3 and u4 (y 69-72) are canopy over ground at y 62-66. In them, three of four bots failed over and over:
  - `could not stand at the station` with the station cell at y 69-71 and the bot at y 64, i.e. a station on leaves;
  - then `missing_item ... stage rise`: no block to pillar up to it;
  - then the host retired the bot `waiting for pumpkin`, and fetch-item was refused.
  - So 3 of 4 bots were out of work for most of the run.
- The fourth bot (Pf2w0, region c98_-23) got past the canopy through `lastResort`. After that it dug a full 512-cell unit every 60-77 s (about 410 blocks per bot-minute).

Run with the owner's setting (`sweep-p099before`): see Results.

## Causes

1. **The canopy is the top of the box.** The console's box top is the highest block, trees included. In a forest the first layers of every region are leaves and logs several blocks above the ground.
   - The region's tree pass reaches only part of them: it pillars, and the bots have no blocks yet.
   - The expert then plans stations in those layers.
2. **Stations on tree blocks.** `run_expert`'s `floor_ok` and `pit_expert::footing_station` took any solid or partial block as a station's floor, leaves and logs included.
   - Standing on leaves 5-7 blocks above the ground needs a pillar.
   - The walk fails (`could not stand at the station`, 40-130 s each) and the unit is parked.
3. **A rise with no block retired the bot.**
   - The station walk's pillar (`stage: rise`) ended in `missing_item`. The host treats that as the bot's shortage: `waiting for cobblestone`, the fetch-item script, the bot retired.
   - The bot itself had dug nothing yet that could be a temporary block: only leaves and logs, and neither is a temporary block.
   - The station was the problem, not the bot's pack.
4. **The layer check sent units back for leaves.**
   - `cell_state` counted every canopy cell left in a unit as "blocks left in them". The unit went `back to work` (up to `LAYER_ROUNDS`) for cells no station reaches.
   - `leftover_targets` sent the leftover pass after them as well.
5. Not a cause here: the seal path (`seal_item_at`). No run showed a seal-stage `missing_item`. A forest box's first seals would fail the same way, though, because logs are not in `SEAL_ITEMS` or `SEAL_MORE`.

## Fixes

1. `pit::high_tree(w, c)`: a tree block with no terrain block (solid, not a tree block) within `pit_trees::LOW` (3) below it is canopy.
   - Units skip canopy cells: `canopy_skip` in the idle check, `left_cells`, the expert's model and the cell rule. The counter is `canopySkip`; `PIT_CANOPY=0` restores the old behaviour.
   - The layer check (`cell_state`) and the leftover pass (`leftover_targets`) ignore canopy cells.
   - The region's tree pass still fells what it reaches from the ground, and the job's end pass (`clean_trees`) takes what hangs.
   - Trunks and bushes within 3 blocks of the ground are dug as before.
2. `pit::station_floor`: a station's floor is solid or partial and not a tree block. It is used by `run_expert`'s `floor_ok` and by `footing_station`. `PIT_CANOPY=0` restores the old floors too (2026-12-16); `tests/pit_runs.rs` replays the JS recordings that way.
3. A station walk whose rise fails with `missing_item` returns `unreachable` with `stage: rise`.
   - The unit is parked (the repair pass retries it) and the bot takes the next unit.
   - Other `missing_item` results, such as seals and fills, still make the job keep more stone and the bot wait. That is mine_b's water rule and is unchanged.

Test: `pit::tests::pit099_canopy_is_no_station_and_no_unit_cell`, run by `cargo test --release -q pit`. It checks:
- the crown is canopy, and the trunk near the ground and a bush are not;
- a station stands on dirt, never on leaves or logs;
- the layer check of a band in the crown finds nothing to send the unit back for.

## Results (2026-12-14, VPS, the owner's box and setting, 4 bots, 30 game minutes)

| | before (728c12e6 = base + measure fix) | after (fix) |
|---|---|---|
| blocks dug in the box (pit_f, loaded cells only) | 16,337 | **27,271** (+67 %) |
| blocks per bot-minute | 136 | **227** |
| units finished / failed | 54 / 28 | 97 / 15 (5 of them cancelled at the end) |
| bot time inside units: digging (ok) | 53.4 min (57 %) | **98.2 min (84 %)** |
| unreachable / missing_item / timeout | 27.5 (29 %) / 5.2 (6 %) / 6.7 (7 %) min | 11.3 (10 %) / 0 / 0 min |
| bot time outside any unit (retired, waiting, cooling) | about 26 of 120 min | about 4 of 120 min |
| `waiting for` / `short of an item` notes | 14 / 5 | **0 / 0** |
| units parked (stuck) at the end | 1 of 51 | 2 of 96 (2 %) |
| layer checks "sent back to work" | 5 | 5 |

- Logs: `/mnt/data/forgeaip-play/t26/out/sweep-p099{before,after}/lines/pit/log`.
- Dug kinds after the fix: stone 16,196, dirt 3,675, diorite 1,866, granite 1,288, andesite 1,071, grass 1,001, coal ore 160, copper ore 146, iron ore 58.
  Leaves and logs: 1,265 + 148 + 132, from the regions' tree passes.
- After the fix every bot works. Units done per bot: 26 / 27 / 23 / 21, against 25 / 4 / 22 / 3 before.
- The four regions in work were dug down to y 49-50, 12-13 blocks under the median ground.
- The two parked units are at y 49-50 (`could not stand at the station`, footing stations): there was no canopy at that depth.
- No bot waited for cobblestone or any other item.

### The bar "3 full layers under the ground, box-wide": NOT met

**The planner withdrew this bar (it does not fit 30 minutes); the section below stays as written.**

**Verdict: not met.** The measure is still box-wide, from the top down, and was not redefined.
- In 30 minutes no layer of the box is under 1 % left: `nearTo` 75, `underGround` -12, before and after.

Why:
1. **The crew digs regions downward, not the box layer by layer.**
   - Each bot owns a region (a 16 x 16 chunk column), and the next layer of a region opens when that region's layer is checked.
   - So after 30 minutes 4 of the 49 regions are 12-13 blocks deep and 45 are untouched.
   - Box-wide layers need every region; that is the crew's lease order, not this unit's fix.
2. **The arithmetic does not fit 30 minutes.**
   - Three layers under the median ground (62) across the box means the terrain from 66 down to 60: about 48,000 blocks, plus the lake's 44,000 water cells in the same layers, which must be sealed or filled.
   - At the measured 227 blocks per bot-minute, 4 bots dig 27,000 in 30 minutes.
   - Even a perfect lease order would reach about half of the solid blocks and none of the lake.

What was not done:
- The lease order (box-wide layers before depth) and the lake are not in this unit.
- A full equal-seed B2 sweep of mine_a / mine_b was not run: the PC was unreachable. See the B2 check below.

### B2 regression check: mine_a and mine_b, equal seeds (2026-12-15)

Plan `mine_a x10`, `mine_b x10` (same `SWEEP_SEED`, so the same ten seeds per test), `LINE_MEM=5g`. The PC was down, so every line ran on the VPS.
Base = origin/main 8a456640 (t2's keep rank included); this unit = branch 624dff30 (main merged in).

| test | origin/main | this branch | change |
|---|---|---|---|
| mine_a | 31/34 trials (91 %), 2 lines without result | 31/34 (91 %), 2 lines without result | none |
| mine_b | 10/10 (100 %) | 9/10 (90 %) | one line (s002) |

- mine_a: the same lines fail on both (`s000`, `s003` hit the wall cap, `s005` `raw_iron: unreachable`), and every passing line has the same `[det]` hash on both.
  The bot's behaviour on mine_a is unchanged by the canopy and rise changes.
- mine_b `s002` (seed -8150558769122695616): passes on main (7,862 game s), `state stalled` on the branch after all 66 units were done (`trees` 0 mined, so no canopy involved).
  It is a water pit: dirty cells are `water` at y -59, plus two temp pumpkins left (`tempScanLeft` 2, one temp `cancelled`). This is the known mine_b water/temp class (`unit-mineb-water.md`), not the canopy or rise path.
  The drop is one line out of 10, inside the allowed margin; no fix made here.
- Pit tests: `pit_pure_l3` passes. All 120 recorded audit worlds hold canopy, so their call rows are retired in that test; the other 25,711 checks stay exact.
