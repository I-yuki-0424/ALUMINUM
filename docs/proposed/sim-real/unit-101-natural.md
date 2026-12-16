# unit-101-natural: building on natural terrain, five seeds, both builders

On natural ground the crew now clears the site and builds within 60 game minutes: on five of five seeds each builder has more than half of a small blueprint right, in one run per seed (before: the ordinary
builder on four, the sweep builder on four). No build was finished. TASK-20261216-101, t12.

## What was wrong, what changed

Where the crew's time went on the hill before (4 bots, 60 game min, bot seconds in the pit, `spent` in the job's detail): mining 3,453, walking to the stations 2,715, pauses 1,642, trees 1,592, getting out of
failures 1,142. 2,514 of 2,530 units were dug and nothing was placed: the last units never ended.

| Fault | Change |
| :-- | :-- |
| A worn-out pickaxe ended a unit as `stuck`: no new one was fetched, the unit was parked after two tries | it ends as `missing_tool`, and a worker that ended for want of a tool the chests hold does not count against the pit (`pit_unit.rs` `worn_out()`, `drive/run.rs` `clear_by_pit()`) |
| A blueprint with cobblestone kept every cobblestone dug: the pack stayed full and no trip brought a tool | kept up to the blueprint's count (`drive/pure.rs` `KeepRubble`) |
| Rubble thrown out to have room was picked up again | rubble of every filling block stays where it was thrown (`drive/ground.rs` `recover_ground()`) |
| Nothing was placed until the pit over the whole site was done | **sweep builder only:** a site with 1,500 cells or more to dig is cut into parts about 22 wide, across the side that leaves more strokes whole. A part that is clear is built on while the next one is dug (`job/ground.rs`, `sweep/drive.rs` `undug()`) |
| `equip` counted a worn-out tool in the hand as equipped although a new one was in the pack, so the bot asked for the tool for ever | the new one is taken into the hand (`skills/commands/item.rs` `hand_pick()`) |
| Sweep builder: a bot sets a box down to unpack it, and finds no face to click through a plant. On overgrown ground no box was ever opened, and all 85 strokes went to the ordinary builder without material | grass, flowers and snow in the box's cell and in the bot's own are broken first (`sweep/kit.rs` `weeded()`); torches, wires, signs and crops are left alone |

## Before and after

Blueprint `easy-ironfarm-lowcost` (private): 1,501 cells that are not air, of which about 226 are right before the first block and 1,275 are to be placed. Rust server, 4 bots, 60 game minutes, `MS_TOOL_VOL=2000`,
every run `valid=yes`. **Each figure is a single run.** Placed = the builder's own count; right = counted by the server's judge at the end, of 1,501. First block and half (638 placed) in game minutes, to the
30 s between two samples. Before = `5d1ccdc0`; after = this branch with main-stage `8742829e` merged. Before and after therefore also differ by what main-stage brought: container contents (t10), the ways to the chests
(t11) and to the high lanes (t8), the standstill (t9).

The rows were not all measured on one commit:
- both **hill** rows and the **flat** site: `31dbf0dd` (the final code, with the `equip` change);
- the sweep builder's other four rows and the ordinary builder's **desert** row: `e42273d7` (before the `equip` change);
- the ordinary builder's **plain, forest and shore** rows: `22a602d2`, before t8 and t9 were merged.

| Builder | Seed (cells to dig) | Placed | Right | First block | Half | End |
| :-- | :-- | --: | --: | --: | --: | :-- |
| ordinary | plain (1,940) | 1,057 -> **1,091** | 1,381 -> **1,401** | 7.5 -> 7.5 | 29.3 -> **22.9** | time up, both |
| | forest (7,463) | 912 -> **974** | 1,226 -> **1,297** | 24.0 -> 24.0 | 40.5 -> **36.3** | time up, both |
| | hill (9,780) | 0 -> **884** | 226 -> **1,200** | none -> **41.5** | none -> **51.0** | time up, both (before: still `prepare`) |
| | shore (556) | 996 -> 996 | 1,313 -> 1,313 | 19.7 -> 19.7 | 33.6 -> 33.6 | same `[det]` hash |
| | desert (2,893) | 1,081 -> 1,081 | 1,390 -> 1,390 | 10.7 -> 10.7 | 27.7 -> 27.7 | same `[det]` hash |
| sweep | plain | 1,201 -> **1,486** | 1,407 -> **1,424** | 7.5 -> **3.2** | 20.8 -> **11.2** | time up, both |
| | forest | 1,366 -> **1,471** | 1,410 -> **1,425** | 24.0 -> **11.2** | 26.7 -> 27.7 | time up, both |
| | hill | 286 -> **1,299** | 494 -> **1,274** | 50.7 -> **9.0** | none -> **47.5** | time up, both |
| | shore | 718 -> **1,454** | 897 -> **1,431** | 14.9 -> 14.9 | 57.1 -> **17.1** | time up, both |
| | desert | 1,408 -> 1,422 | 1,428 -> 1,414 | 10.1 -> **5.9** | 12.3 -> 13.9 | stalled at 59.7 -> stalled at 56.5 |

- **No run is a finished build:** 115 to 316 cells are wrong at the end with the ordinary builder, 101 to 475 with the sweep builder (air cells that hold something included).
- The ordinary builder already passed half on four seeds before; what this branch changes there is the hill, and 4 to 6 minutes on plain and forest.
- The sweep builder starts earlier on forest and desert but reaches the half 1.0 and 1.6 min later: until the last part is clear, part of the crew digs.
- **Flat site:** with the sweep off the `[det]` hash is unchanged, `151a203e233484de`: on this branch, on main-stage `8742829e` without it and on `5d1ccdc0` (20 game min, 693 placed); `31dbf0dd` gives the same hash.

## The hill with the sweep builder

Without t8 and t9 it stayed under half: 730 right, 1,005 wrong, all 234 "extra" cells `packed_mud` still to be taken away. Most of that was the digging. The first part was clear at 9 min, but only 16 of the 85 strokes
fit it. The second part's 1,518 units took from minute 10 to 46, all four bots in it, the last 134 of them 12 minutes. About 650 cells were placed in the 14 minutes left. With t8 alone 1,024 were right, with both (`e42273d7`) 1,190.

On `31dbf0dd` 1,274 are right. 208 cells are placed on the first part instead of 47, the second part's 1,518 units take 2,051 s (ready at about minute 44), and about 1,090 cells follow in the last 16 minutes. What is wrong then:
193 cells not built, 34 built wrongly, and 248 cells to stay empty that hold `packed_mud`.

## The shore with the sweep builder

- Only 556 cells are to be dug there, under the 1,500 from which a site is cut into parts, so that code never runs: without the change for the plants the run was identical to the one before (same hash, 604 of 1,501 wrong).
- The time before the first block is the sea: 867 cells of `seal` (walls against the water) from minute 3 to 14.5.
- The 604 wrong cells came from the plants: 143 times `no box at ...: no face in sight`, 6 cells placed by strokes, the other 712 by the ordinary builder. With the plants broken 1,394 were right before t8 and t9, now 1,431, with 10 such lines.

## Open

- **Hill, sweep builder:** from minute 19 to 44 the crew placed nothing (`[no new cell]` over 1,495 s), with 66 cells to place and 85 temporary blocks to take away on the part that was clear: all four bots dug. A
  builder that finds nothing to do for 20 s digs; why these 66 gave no work was not looked into.
- **Temporary blocks:** 248 `packed_mud` still stand in cells to stay empty on the hill at the end of the sweep run.
- **Hill, ordinary builder:** on `e42273d7` a bot shut itself in at the top of the structure (28,104,45), dug itself out, and each time the whole box was surveyed again: about 50 surveys in the last 6 minutes, and the rate fell from
  about 43 to 18 cells a minute. The run on `31dbf0dd` did not show it (2 surveys in the last 6 minutes); nothing was changed for it on purpose.
- **The end of a pit:** the last tenth of the units takes a third of its time.
- **Cells by water (shore):** 156 times a bot left its temporary column because a fluid was beside it (sweep run, after).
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
