# Unit mineb-timeouts: why mine_b's pits time out on the Rust server (TASK-20261213-097)

mine_b was the one T26 test under the owner's 80 % bar in sweep `sweep-b2-1213r` (commit 9a6f6b7d, 30 lines): 19/30 = 63 %, 8 of the 11 failures `state timeout`.
This page reads those 8 lines, groups them into causes, fixes the top cause in `rust/aipbot/src/work` and measures it on equal seeds.

## The 8 timeout lines (sweep-b2-1213r, from the existing logs)

`state timeout` is only the job's state at the test's 240 min cap; the trial fails because of `dirtyLayers` (and temp blocks left), read from the result JSON.
Progress = units done/total at 240 min (`done:stuck`, sampled every ~16 min); the dirty cells are what the grader saw at the end.

| line | pit at 240 min | progress over time (min:done/stuck) | dirty layers (control) / temps left | top time sink | repeated failures |
|---|---|---|---|---|---|
| real-mnb-r6 | 34/62, 5 stuck | 0 done until 180 min, then 26 in 50 min | 53 (123) / 122 | first layer (y 63, the lake surface): unit timeout, lake fill 128 temps; 87 breath reflexes | timeout at unit x2, water rescue x13 |
| real-mnb-t4 | 26/62, 3 stuck | 25 done at 49 min, flat for 190 min | 67 (116) / 26 | layer y 12-14 under water: rescue fills 37-49 blocks each, units time out | timeout at expert x3, timeout at unit x2, water rescue x18 |
| real-mnb-t6 | 60/66, 0 stuck, 6 pending | 60 at 131 min, flat after | 16 (114) / 27 | layers y -36..-40: sent back 2-3 times each, leftover pass, 268 fall reflexes | cooling down after cancelled x8 |
| mine_b-s008 | 28/62, 10 stuck | 28 at 82 min, flat for 160 min | 67 (123) / 128 | lake pit (961 lake temps), every layer from y 5 down parked twice | not_confirmed at fill_above x11, not_visible at mine x4, rescue x24 (missing_item x5) |
| mine_b-s010 | 49/64, 6 stuck | 64/64 at 131 min, then 15 units sent back, flat | 31 (127) / 128 | water back into finished layers; 662 breath reflexes | unreachable at expert x9, rescue x28 |
| mine_b-s011 | 14/67, 28 stuck | 67/67 at 115 min, then done drops to 8, climbs to 65, drops to 14 | 118 (133) / 0 | the box floods again and again after it was dug; 83 water rescues | unreachable x9 (cooling down) |
| mine_b-s015 | 86/86 finished at 144 min | ledger finished, the end pass runs 96 min | 113 (172) / 24 | the job's end: bot stands at 14,31,65 for ~70 min; water in the box floor (y -59..-57) | none logged |
| mine_b-s016 | 62/62 finished at 137 min | ledger finished, the end pass runs 103 min | 124 (124) / 12 | the job's end: bot swims in the flooded box (394 breath reflexes after the finish) | none logged |

## Causes

- **C1, the job's end floods a finished box (3 lines: s011, s015, s016; s010 and t6 look alike but never reached the end):** every unit is done
  and the box is dry when the end starts; the end's seal pass breaks water-holding temporary blocks (`seal`/`rescue`/`lake`) whose direct
  neighbours hold no fluid ([`holds_nothing_back`] passes), but water a few cells away behind air flows in once the hole opens (vanilla's
  flow turns toward the nearest drop). The reseal finds the broken cells dry or cannot fill them, the range check sends the flooded units back,
  the end runs again (up to three rounds), and the job is still running at 240 min. PIT_TRACE (box cells left / fluid after each pass of the end,
  added by this unit), rerun on current main 918e592f:

  | line | after lake_blocks | after seals+reseal | after leftover |
  |---|---|---|---|
  | s011 | 7 left, 0 fluid | 49 left, 48 fluid (from 511,58,-95: a broken in-box `rescue` block) | 161 / 160 |
  | s015 | 7 / 0 | 2 / 0 | 403 / 402 (from 15,31,54, beside the broken seals at 13..15,31,53..58) |
  | s016 | 0 / 0 | 1660 / 1648 | 1662 / 1648 |

- **C2, mid-pit water (3 lines: r6, t4, s008):** the upper layers are in or under standing water (r6: the lake surface y 63, nothing done for
  180 min; t4 flat at y 12-14 with 37-49-block rescue fills; s008 every layer from y 5 parked twice at `fill_above`). Not addressed here.
- **C3, t6:** 60/66, six units sent back again and again at y -36..-40 with 268 fall reflexes. Not addressed here.

## Rerun on current main

Current main (918e592f; the mine guard, the deep leftover and "water is terrain" were already in 9a6f6b7d) gives the same `[det]` hashes on
s015/s016 and the same table: 19/30, 8 `state timeout` (sweep `mbase-918e`).

## Fix (C1)

`temps::leak_paths` (pure, unit tests `leak_tests`): the open cells beside a block (four sides and above, outside the box) from which fluid or an
unloaded cell is reached through air outside the box within 8 steps. The end's `clean_temps` breaks a water-holding block only when it has none:
outside the box such a block stays (the end's `to_terrain` replaces it with rubble, as before for kept seals); inside the box the open cells are
first sealed with a dug block (`place`, temp `seal`, never the temporary block) and the block is broken only if no way remains. The same check
gates the cluster breaks. The remedy is the job's (a planner decision), not inside an atomic instruction.

## Before / after (equal seeds: the 30 mine_b lines of b2plan-1213r, explicit seeds; PC + VPS)

| | main 918e592f (`mbase-918e`) | this branch, fix C1 (32cb44eb, `mfix1-32cb`) |
|---|---|---|
| passed | 19/30 (63 %) | **22/30 (73 %)** |
| failures | 8 state timeout, 1 fall, 1 lava, 1 dirty layers | 6 state timeout (s008, s010, s015, r6, t4, t6), 1 fall (s014), 1 lava (s017) |
| game s median | 7436 | 6976 |

Lines that changed: s002 (dirty layers -> pass), s011 (timeout -> pass, 14418 -> 7948 s), s016 (timeout -> pass, 14418 -> 9412 s); every other line keeps its
verdict, passing lines end at the same or an earlier game time (q6 8568 -> 6168 s). No new failure class.

move_a and mine_a on 32cb44eb (sweep `mvmna-32cb`). The code is the same as this branch's: the later commits change only the pit's end, and
everything this unit changed is called only from the pit's `end()`, which neither test runs.
- move_a: 97/120 (81 %), all 30 `[det]` hashes equal to sweep-b2-1213r.
- mine_a: 108/120 (90 %), as in sweep-b2-1213r.
- 9 mine_a lines ran into the plan's 9-min wall cap in that sweep (yesterday's lines took up to 1622 s wall, so yesterday's sweep had a larger cap). They were
  rerun with CAP=30 (`mfix2-9d9b`); 7 give the same `[det]` hash as on 9a6f6b7d.
- Three mine_a lines have other hashes than on 9a6f6b7d with the same passes: a1, a6 (rerun) and a3 (not rerun). The hashes are compared with
  9a6f6b7d, not main 918e592f, so these differences cannot be traced to a commit.

### Tried and reverted: sealing before the end's leftover pass

s015 still floods after fix C1. PIT_TRACE shows its box dry after the seal pass and flooded during the deep leftover (a cell left high on the wall is mined from a pillar).
Holding back every box cell with a leak path until its way was sealed (9d9bfea5, sweep `mfix2-9d9b`) kept s015 dry: the job ended at 9360 s with one held
cobblestone at 15,31,54 (the bot cannot reach the outside cell from the floor to seal it). But s016 went from pass back to dirty layers: the cells it held
had not flooded when they were mined. Net 21/30, so it was reverted (e675c22e).

## Open (next causes)

- Continued in [unit-mineb-water](unit-mineb-water.md) (2026-12-13): the s008/r6 loop is a masked `missing_item` (fill stock out); stock fix landed, still 22/30.

- C2, mid-pit water (s008, r6, t4) and s010: units under or in standing water that are parked twice per layer (`fill_above` not_confirmed, rescue fills, `unreachable at expert`).
- t6: units sent back again and again at y -36..-40 with fall reflexes.
- s015: a wall cell high over the floor holds back water. It must be mined and its outside cell plugged from the pillar, in one visit.
- Stuck snapshots for the next unit: `$AIP_DATA/t26/out/stuck/sweep-mfix1-32cb-{real-mnb-t4,mine_b-s010}` (t4: 13 events, `unreachable` at u5/u6 then
  `not_confirmed`). This unit did not read them (budget).
- Not run on this branch: the full `scripts/bot/test.sh`. Run here: `leak_tests`, `work_unit` and `work_registries` pass, and clippy is clean on `src/work`. In the same
  `--lib` run, 4 `build::` tests failed: 2 because `tools/order-ml` was not mounted, and `rails` / `sequence` for reasons not checked against main.
  These are files the branch bot-test-clean is changing.
