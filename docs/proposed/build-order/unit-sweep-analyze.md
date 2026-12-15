# Unit sweep-analyze: features, repetition, levels, scaffold and targets of a blueprint (TASK-20261215-100, t6, 2026-12-15)

This unit fills steps 1 to 4 of the sweep builder: it reads a blueprint into bundles of straight repeating lanes, names the features, gives each bundle a level, and marks the lanes a body can run on and the lanes others are clicked on.

| where (`rust/aipbot/src/build/sweep/`) | what |
| --- | --- |
| `analyze.rs` | `features(bp)`: runs, bundles, features, `rest`. `all(bp)`: the three stages in order. Also the dense grid, lane owners and lane kinds the other two use. |
| `levels.rs` | `assign(bp, &mut f)`: a level per bundle. A bundle with lanes in several levels is split. |
| `scaffold.rs` | `mark(bp, &mut f)`: `Bundle.scaffold` and `Bundle.targets`. Call it after `assign`. |
| `cli.rs` | `aipbot sweep features FILE [--top N]` |

`types.rs` is unchanged.

## What the later stages can rely on

- Every block is in exactly one lane or in `rest`. Piston heads, flowing fluids and bubble columns are in neither: the world makes them.
- `Bundle.cells` is indexed by the absolute coordinate modulo the period (`pos.rem_euclid(period)`), the same as `Click.phase`.
- `Bundle.states` holds bare names and the properties a placement decides. `powered`, `lit`, `extended`, `enabled`, `triggered`, `power`, `waterlogged` and the other world-set ones (`state::decided`) are left out. **The water of a waterlogged block is therefore not in the bundle**: read it from the blueprint.
- `Lane.state` is the lane's commonest state.
- `scaffold` and `targets` hold the (y, c) of the bundle's own lanes, that is, the block's cell and not the feet.
- The same blueprint always gives the same output, ids included.

## Rules

1. **Runs.** Per line and axis: maximal periodic stretches, period 1 to 16, at least max(24, 3 periods) cells, from block to block (air may lie inside). The stretch with the most blocks takes its cells first. One that lost cells is cut into what is left of it.
2. **Cutting.** Few lanes that end at most 4 cells outside a bundle with more than 4 times as many lanes are cut to its ends.
3. **Short runs** (4 cells or more, at least three periods) need company. One of these must hold:
   - it shares an end with a lane beside it;
   - it goes on in the same block where a lane of the other axis ends;
   - lanes side by side share both ends and hold 24 blocks together. The task did not list this case. Without it a row of 20 sorters would not be a bundle.
4. **Bundles.** Lanes with the same ends and a common period of at most 16, else separate bundles.
5. **Features.** Circuit lanes side by side (or with one lane between them) form a machine. It is a sorter if `circuits::rules::detect` finds one in it, else `machine a+b+c`, counted once per period. Other lanes are named by content: item transport line, shulker loader, water channel, ice lane, rail line, slab floor, or the dominant block. These are counted in blocks; loaders are counted by shulker box.
6. **Groups.** Same side of the box (outer thirds), axis and ends. `continues` names the group whose lane ends where this one begins. Items flow from the first to the second; without a flow direction the larger group is first.
7. **Levels.** The planner's hard edges (`edges`, `basins`, `machine_edges`) on a sample: lane ends, one example of every combination of touching lanes with the surroundings of sources, observers and pistons, and `rest`.
   - A deep or medium edge between two units is worth one level; support only keeps the order.
   - A machine without its power sources is one unit, so the sources land above it. The order **inside** a machine is not a level: the order stage has to take it from the edges.
   - A sorter also waits for the shulker loader its items reach.
   - Lanes that wait for each other in a circle share a level.
   - A cell of `rest` passes a wait on and adds no level.
8. **Scaffold.** The top is walkable at one height over the whole length, and the two cells above are empty or built in the same or a later level. Cells of `rest` count as later.
9. **Targets.** Another lane or a `rest` cell stands on it, hangs from it, or may be clicked on it (`edges::click_mask`). The target is built in the same or an earlier level than what is placed against it.

Not covered: rail chains (`machine_edges::add_rails`: corners and temporary rails) are not in the level graph. Scaffold and target lanes are candidates; nothing here checks reach or look angles.

## Main storage

`sweep features` on the private file, VPS, release build. The file exists only there, so this run was pinned to the VPS.

| measure | value |
| --- | --- |
| blocks to place | 295,561 (+ 5,089 the world makes = 300,650) |
| in lanes | 289,333 = **97.9 %** (expected at least 90 %) |
| rest | 6,228 |
| lanes | 2,422 |
| bundles | 277 found, 372 after the split by level |
| levels | 11; levels 0 to 3 hold 269,863 blocks |
| blocks per period | 1: 26,851; 2: 7,761; 4: 189,928; 6: 55; 9: 61,994; 10: 64; 15: 2,680 |
| sorters | 129 (the count of unit-rule-sorter.md) |
| analysis time | **1.49 s** (features 0.79, levels 0.48, scaffold 0.22), reading the file 0.20 s |

The plan's measurement had about 154 bundles from 2,733 strokes of 4 or more and 277,359 cells. This analysis finds 277 bundles; which rule makes the difference was not examined.

## Check

`cargo test --release sweep_analyze` (3 tests, synthetic blueprints built in the test): 40 sorters split 20 and 20, 30 droppers north continuing 20 east, a slab floor, an A,B,C,D pattern, pistons under observers on their power source, and noise, with exact counts, groups, periods, levels and scaffold lanes; sorters waiting for the loaders they feed; period and crossing cuts.
