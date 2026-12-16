# unit-101-natural: building on natural terrain, five seeds, both builders

On natural ground the crew now clears the site and builds within 60 game minutes: the ordinary builder passes half of a small blueprint on five of five seeds (four of five before), the sweep builder starts
its strokes on all five and has more than half of the cells right on four. TASK-20261216-101, t12.

## What was wrong, what changed

Where the crew's time went on the hill before (4 bots, 60 game min, bot seconds in the pit, `spent` in the job's detail): mining 3,453, walking to the stations 2,715, pauses 1,642, trees 1,592, getting out of
failures 1,142. 2,514 of 2,530 units were dug and nothing was placed: the last units never ended.

| Fault | Change |
| :-- | :-- |
| A worn-out pickaxe ended a unit as `stuck`: no new one was fetched, the unit was parked after two tries | it ends as `missing_tool`, and a worker that ended for want of a tool the chests hold does not count against the pit (`pit_unit.rs` `worn_out()`, `drive/run.rs` `clear_by_pit()`) |
| A blueprint with cobblestone kept every cobblestone dug: the pack stayed full and no trip brought a tool | kept up to the blueprint's count (`drive/pure.rs` `KeepRubble`) |
| Rubble thrown out to have room was picked up again | rubble of every filling block stays where it was thrown (`drive/ground.rs` `recover_ground()`) |
| Nothing was placed until the pit over the whole site was done | **sweep builder only:** a site with 1,500 cells or more to dig is cut into parts about 22 wide, across the side that leaves more strokes whole. A part that is clear is built on while the next one is dug (`job/ground.rs`, `sweep/drive.rs` `undug()`) |
| Sweep builder: a bot sets a box down to unpack it, and finds no face to click through a plant. On overgrown ground no box was ever opened, and all 85 strokes went to the ordinary builder without material | grass, flowers and snow in the box's cell and in the bot's own are broken first (`sweep/kit.rs` `weeded()`); torches, wires, signs and crops are left alone |

## Before and after

Blueprint `easy-ironfarm-lowcost` (private): 1,501 cells that are not air, of which about 226 are right before the first block and 1,275 are to be placed. Rust server, 4 bots, 60 game minutes, `MS_TOOL_VOL=2000`,
every run `valid=yes`. **Each row is a single run.** Placed = the builder's own count; right = counted by the server's judge at the end, of 1,501. First block and half (638 placed) in game minutes, to the
30 s between two samples. Before = `5d1ccdc0`; after = `6f65b5e3` (this branch with main-stage `b9d5b144` merged) plus the change of `af988c66` in
`sweep/kit.rs`, which only the sweep builder uses; the ordinary builder's hill run was made without it. The sweep
rows of hill and shore were run again on the final code (`089be65c`): the same numbers.
Before and after therefore also differ by what main-stage brought (container contents, the chests' ways).

| Builder | Seed (cells to dig) | Placed | Right | First block | Half | End |
| :-- | :-- | --: | --: | --: | --: | :-- |
| ordinary | plain (1,940) | 1,057 -> **1,091** | 1,381 -> **1,401** | 7.5 -> 7.5 | 29.3 -> **22.9** | time up, both |
| | forest (7,463) | 912 -> **974** | 1,226 -> **1,297** | 24.0 -> 24.0 | 40.5 -> **36.3** | time up, both |
| | hill (9,780) | 0 -> **706** | 226 -> **1,013** | none -> **40.0** | none -> **56.5** | time up, both (before: still `prepare`) |
| | shore (556) | 996 -> 996 | 1,313 -> 1,313 | 19.7 -> 19.7 | 33.6 -> 33.6 | same `[det]` hash |
| | desert (2,893) | 1,081 -> 1,081 | 1,390 -> 1,390 | 10.7 -> 10.7 | 27.7 -> 27.7 | same `[det]` hash |
| sweep | plain | 1,201 -> **1,448** | 1,407 -> **1,424** | 7.5 -> **3.2** | 20.8 -> **11.7** | time up, both |
| | forest | 1,366 -> **1,437** | 1,410 -> **1,432** | 24.0 -> **11.2** | 26.7 -> 29.9 | time up, both |
| | hill | 286 -> **696** | 494 -> **730** | 50.7 -> **9.1** | none -> 59.2 | time up, both |
| | shore | 718 -> **1,355** | 897 -> **1,394** | 14.9 -> 14.9 | 57.1 -> **18.7** | time up -> stalled at 55.5 |
| | desert | 1,408 -> 1,414 | 1,428 -> 1,425 | 10.1 -> **5.9** | 12.3 -> 15.5 | stalled at 59.7 -> time up |

- No run is a finished build: 115 to 518 cells are wrong at the end with the ordinary builder, 118 to 1,005 with the sweep builder (air cells that hold something included).
- The ordinary builder already passed half on four seeds before; what this branch changes there is the hill, and 4 to 6 minutes on plain and forest.
- The sweep builder reaches the half later on forest (+3.2 min) and desert (+3.2 min), although it starts earlier: until the last part is clear, part of the crew digs.
- **Flat site:** with the sweep off the `[det]` hash is unchanged, `151a203e233484de` on this branch, on main-stage without it and on `5d1ccdc0` (20 game min, 693 placed).

## Why the hill stays under half with the sweep builder (730 of 1,501 right)

Mostly the digging: 9,780 cells. The first part was clear at 9 min, and only 16 of the 85 strokes fit it; 47 cells were placed and the crew went digging. The second part's 1,518 units took from minute 10 to
46, all four bots in it; the last 134 of them took 12 minutes, with one to three bots holding a unit at the end. Then 51 more strokes had clear ground, and about 650 cells were placed in the last 14 minutes
(638 placed were reached at 59.2 min, but some of them are wrong, so the judge counts under half). At the cut 754 cells were unbuilt,
and the 234 "extra" cells are all `packed_mud`, temporary blocks still to be taken away. A longer run was not made.

## Why the shore did not change until the last fix

- Only 556 cells are to be dug there, under the 1,500 from which a site is cut into parts, so that code never ran: the same hash before and after.
- The time before the first block is the sea: 867 cells of `seal` (walls against the water) from minute 3 to 14.5.
- The 604 wrong cells of the sweep builder came from the plants: 143 times `no box at ...: no face in sight`, 6 cells placed by strokes, the other 712 by the ordinary builder. With the
  plants broken: 6 such lines, 1,394 right.

## Open

- **Hill, sweep builder:** from minute 13 to 46 the crew placed nothing (47 placed, 16 of 85 strokes), with 52 cells to place and 32 temporary blocks to take away on the part that was clear: all four bots dug. A
  builder that finds nothing to do for 20 s digs; why these 52 gave no work was not looked into.
- **Hill, ordinary builder:** a bot shut itself in at the top of the structure (28,104,45), dug itself out, and each time the whole box was surveyed again: about 50 surveys in the last 6 minutes, and the rate fell from
  about 43 to 18 cells a minute.
- **The end of a pit:** the last tenth of the units takes a third of its time.
- **Cells by water (shore):** 157 times a bot left its temporary column because a fluid was beside it (sweep run, after).
- **After a restart** the sweep builder digs the parts nothing was built on (before: no new pit at all). Not tested.
- One blueprint, one run per row, peaceful, Rust server only: no real-server run was made.

## Seeds, tools, switches

- `scripts/sim/natural-seeds.txt`: the five seeds with spawn, box, cells to dig and terrain. The seed is the first field; `NAME=value` fields go to that seed's `BENCH_ENV` (the shore's draws lie in the sea, so its box is given with
  `SITE_BOX`). `scripts/eval/run.sh` reads it as `world:file:scripts/sim/natural-seeds.txt` (`docs/implemented/EVALUATION-v1.md`).
- `scripts/sim/natural-world.py SEED...` makes `$AIP_DATA/sim/worlds/<SEED>/` from the seed alone; the server generates the terrain and computes the spawn (`auto`). The evaluation runner calls it.
- `BUILD_PARTS`: unset = parts for the sweep builder only; `1` = for both builders, `0` = for none. The ordinary builder is slower with them: forest 930 placed, half at 42.1 min, against 974 and 36.3.
- `PIT_TREES=0` (there before) turns the pit's tree felling off, for comparisons.
- `detail.pit.spent`: where the pit's time went, in the `[progress]` lines of a run.

```bash
MS_LITEMATIC=<blueprint> MS_SEED=1910909542698516191 BOTS=4 GAME_MIN=60 CAP=90 JUDGE=cells MS_TOOL_VOL=2000 MS_TAG=x BENCH_ENV=MS_OWN_SRC=1 [BUILD_SWEEP=1] scripts/sim/msbench.sh
```
