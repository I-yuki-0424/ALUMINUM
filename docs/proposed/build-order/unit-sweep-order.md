# Sweep order and check: lane bundles into strokes that stand on and click what is built already (TASK-20261215-100, t9)

`build/sweep/order.rs` turns the analysed lanes of a blueprint (`unit-sweep-analyze.md`) into strokes, and `build/sweep/verify.rs` proves that the
strokes can be run by the executor (`unit-sweep-exec.md`). The build job makes and checks the plan when it starts (`build/sweep/drive.rs`, `unit-sweep.md`).

```bash
aipbot sweep plan <blueprint.litematic> --bots N [--temp BLOCK] [--out plan.txt]   # last line: SWEEP-PLAN cells= strokes= in_strokes= rest= later= temps= metres= ideal_min= faults=
aipbot sweep verify <blueprint.litematic> <plan.txt>                               # the check of a plan file; exit 1 when it finds a fault
cargo test --release sweep_order                                                   # slab floor, machine slice, floating arm, 40 sorter cells, swapped orders
```

## Result

The numbers of this section are those of 2026-12-15 (`ed172897`). Since 2026-12-16 the whole main storage is planned in about 100 s on 8 threads: 1,120 strokes with 254,925 of the 300,650 cells, 45,725 outside
them (`unit-sweep.md`; its temporaries were not written down there).

The small builds of the test: 0 faults in all three readings of the check (below).

| build | cells | strokes | in strokes | temporaries |
|---|---|---|---|---|
| slab floor 60 x 20 on the ground | 1,200 | 3 | 1,194 | 0 |
| machine slice, 5 wide, 60 long (droppers, pistons, observers) | 720 | 7 | 720 | 5 |
| arm floating at y 30, 60 long | 780 | 3 | 780 | 36 |
| sorter cell of the fixtures, 40 times | 560 | 1 | 560 | 0 |

The owner's main storage (12 bots, 6 plans, 39 minutes on the VPS, most of it the planning and the dry build):

`SWEEP-PLAN cells=295561 strokes=1097 in_strokes=249573 rest=45988 later=3388 temps=14304 metres=60019 ideal_min=39.4 faults=0`

| goal | reached |
|---|---|
| 0 stance or click faults | **0** |
| at least 85 % of the cells in strokes | **84.4 %: missed** by 1,654 cells |
| fewer than 3,000 temporaries | **14,304: missed** (the old planner needed 64,581) |

`ideal_min` is no forecast: it has no supply trips, no climbing, no server; bodies are in strokes 35 % of that time.

Cells left to the rest, by the lane they wait for in the end:

| cause | cells | mostly |
|---|---|---|
| no floor: no strip that pays, or none that may stand there | 18,011 | powered rail 4,731, comparator 2,624, observer 2,393 |
| needs a cell of the rest, or had a fault in an earlier plan | 10,604 | observer 2,292, redstone block 1,241 |
| no click or no lead gives the state | 8,827 | powered rail 7,314 (see "Not covered") |
| lanes of several groups wait for each other | 5,612 | the power rows of the arms |
| nothing stands beside it | 2,620 | white concrete 1,924 |
| no running lane is open | 241 | |

Temporaries, counted in the first of the six plans (14,090): 67 strokes of 24 cells and more run on a strip, 9,411 m together, most of them in
corridors of the arms and the hall that have no floor in the blueprint (only access columns were expected there); 293 shorter ones, 2,718 m
(a strip may fill gaps only, so metres are the upper bound of its blocks); the rest are access columns. Dearer
temporaries trade one goal for the other: at a first-stage price with no cheap last stage the plan had about 8,400 and 82.5 % (one plan, before the check's faults were
taken out).

## How the order is found

- Lanes with the same axis and ends are a **group**; a stroke runs over a group's whole range and places whole lanes. Cells no lane covers become
  short bundles of at most 10 cells first (`with_patches`), else everything that waits for one of them would be left over.
- A **pass** is a running lane (feet y, c) with headroom and a floor, and the lanes it can place. Floors, best first: the ground or blocks that
  stand, a lane the body lays ahead of itself, a temporary strip. A strip fills only the gaps where part of the floor stands already.
- A lane belongs to a pass when it is in reach at its lead (4.4 from the eye, also 1.25 higher when jumping), touches something, has a click
  that gives its state (`order/click.rs`, by `vanilla::predict`), and all it waits for stands or goes out earlier in the same pass. What waits
  for what are the hard edges of the old planner (`levels::graph`) over the whole blueprint, cell by cell (`order/world.rs`).
- The leads are solved from those edges. An edge along the lane (the block ahead first) needs lead 1 or more for the first and 0 or less for
  the second: the executor holds due times at the first and the last cell of the run, and there the order is by cell.
- The pass with the most cells per metre is taken, then the best of every other group. A pass may not close the last running lane of a lane
  that is still open. Only when nothing else is left do temporaries become cheap, and after that lanes may be closed off.
- **The lane behind the body**: the two cells the body runs through can be filled at lead -2 or less, once nothing waits for them. The last two
  cells of such a lane are under the body when the run ends: they are never clicked and are in `rest`. The executor reports them after 3 idle ticks.
- `After` rules come from the check's own list of what every stroke needs of the others; a gap rule (at least 6 cells) where the axis and the
  direction are the same, else "finished". Rules that follow from others are left out.
- The plan is checked; a lane with a fault goes to the rest with all that waits for it, and the plan is made again (14 times at most).

## What the check reads

1. **Paper**: the strokes in the plan's order at their nominal times. Every click: reach, body, touch, the state `vanilla::predict` gives among
   what stands then, everything it waits for. Every step: floor and headroom. Every cell: placed once, or in the rest. What another stroke has
   to have done counts only if the `After` rules guarantee it. A stroke without a proven floor is a fault.
2. **Races**: the plan on the crew's own board (`crew.rs`) with 12 bodies, once at even and once at uneven speed, looking at the cells
   themselves. The even race gives `ideal_min`: run speed, 30 ticks between strokes and a straight way to the start; no supply, no food.
3. **Dry build** (a build job leaves it out above 80,000 cells in strokes, `verify::DRY`, and notes `no dry build: N cells`): the first and last four slices of every zone in the in-memory server (`build/sequence/dry.rs`) in the order of the uneven
   race. Blocks that fire, pop or move are faults; a piston that extends and comes back without moving anything is not.

Readings 2 and 3 run only when reading 1 finds nothing.

## For the stages after this one

- A cell that needs a second click (repeater delay, comparator mode, note, an open trapdoor) is placed by its stroke in the state one click
  gives **and** is in `rest` (`later=` counts them). A cell in `rest` may therefore stand already.
- `temps` holds every temporary; the check takes those no stroke lays (access columns) as standing before the first stroke. In a build job the bots set them on their way, and a group of temporaries
  becomes the crew's to take away when the strokes on it are done (`drive.rs` `give_back`).
- Water, waterlogged blocks and buckets are always in `rest`. Container contents are not part of the order.

## Not covered

- The way to the start of a stroke is not proven: the access column is there, the climb is the mover's.
- Rails: in a track two rails wide, and on single and ascending rails, the first rail of a slice turns towards the open end of the one beside it
  (straight rails prefer a neighbour that still has a free end). Vanilla needs a temporary rail there; these lanes go to the rest.
- The dry build sees samples at the ends of the zones, not the whole build.
- The numbers of this page are the plan's and the check's; runs on the Rust server and on a real one are in `unit-sweep.md`.
