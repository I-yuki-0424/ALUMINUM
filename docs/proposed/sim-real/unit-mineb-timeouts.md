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

- **C1, water back in the box (5-7 lines: s010, s011, s015, s016, t6; partly t4, s008):** the layers are dug, then water comes back into the box (the grader reads water as dirty);
  the layer checks send units back, the end pass does not get the water out, and the job never reaches `finished` before 240 min.
- **C2, units under a lake surface that cannot be finished (r6, t4, s008):** the first/upper layers are in or under standing water; rescue fills and lake fills cost the time and the units are parked twice per layer.
