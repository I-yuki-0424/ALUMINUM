# Sweep executor and crew board: strokes run without stopping (TASK-20261215-100, t7)

`build/sweep/exec.rs` runs one `Stroke` of a sweep plan with the lane motor (`act/rush.rs`), and `build/sweep/crew.rs` hands strokes to the bots
of a crew. Nothing is searched while placing: no path, no stance, no ray test. The build job runs it through `build/sweep/drive.rs` (`unit-sweep.md`).

## Result

`tests/sweep_exec_sim.rs` on the in-process Rust server (game ticks, no latency, survival, peaceful, items given by RCON): a cross-section
7 x 5, 64 long, in the air, from three hand-written strokes (floor laid ahead of the body; two walls; droppers, sticky pistons facing up,
observers facing across and four blocks in turn). `right` is read back from the server with the decided properties; ticks count from the
first click to the last.

| bots | cells | right | ticks | blocks per bot-minute |
|---|---|---|---|---|
| 1 | 1,216 | 1,216 | 557 | 2,620 |
| 2 | 1,216 | 1,216 | 384 | 1,900 |

This is the speed of the placing alone: items are in the pack, the lanes are free and flat, nothing is powered. It is not a rate of a whole
build, and no real server was used.

## How a stroke is read

`types.rs` leaves some points open; the executor fixes them, and the planner (`order.rs`, `verify.rs`) and `kit.rs` must read strokes alike:

- Coordinates are blueprint coordinates, `p` is the one along the axis. The body runs from cell `from` to cell `to`; the **clicked cells are
  those with `p` in that same range** and `p mod period == phase`. `phase` belongs to the coordinate, not to the distance from `from`, so a
  lane run backwards repeats the same pattern.
- `lead` is the earliest moment: the click is due when the body is `lead` cells before its cell (negative: past it). What would be due before
  the start or after the end is due at the start or the end. It goes out on the first tick on which it can, while the hit point is within 4.4.
- A `Floor::Own` stroke starts in the cell **before** `from`, which needs a floor already. Every other stroke starts in `from`.
- `Touch::Face(d)`: the click waits until the cell at `d` holds a block. Where `d` is not the cell below, any block in the 26 cells around the clicked one will do instead; what falls off without its floor waits for the floor; clicks of the same tick count, in the
  stroke's order. `Touch::Edge` is
  not checked (the server needs no neighbour at all, dt.md "Catalogue 5").
- `After` with gap `n`: this body stays `n` cells behind the other one until that stroke is finished. Against the other's direction the rule is
  checked at the start only (where the other has passed already stays passed). On another axis a gap counts as "finished".
- `items` are block names; the item is `state::item_of` of it. The index is the hotbar slot.

## A run

1. Eat if the food will not last for the stroke, walk to the start with the mover (skipped when the body is on the lane already), load the
   hotbar with one number-key swap per slot.
2. Per tick, between the physics step and the position update: the server's answers, the cells that became due, one swap for a slot below two
   slices' need, the clicks (16 at most), and the yaw to report for the next tick: that of the oldest click that only waits for its head yaw,
   so a slice with several yaws alternates them.
3. A clicked cell counts as placed when the server's own state is there (the bot's prediction does not count). Not right after 10 ticks
   (60 when the server has not answered at all: a second click would put a block on top of the first): clicked again while in reach, until 3 tries on the run (5 with the return pass) have failed; then missed. After the lane
   one return pass runs back over the missed cells when there are enough of them (4, and one per 8 m of the way back) or one is a floor; with 16 or more still open the stroke is run a
   second time. What still fails goes to `Board::rest` with its reason. A wrong block in a cell is never clicked on.
4. The run ends early with a reason and the position reached: lane blocked for 30 ticks (200 while a body stands there), 400 ticks in one place without a click, fall, missing item, food at 6, death, cancel. The next
   run starts there; cells that are right already are skipped, so a stroke can be run again from anywhere.

The per-tick part hangs on the bot (`Bot::motor`, called by `Bot::update`), because an async task is resumed only after the position update: a
use sent then would be judged with a head yaw the server does not have yet, and observers, pistons and droppers would face the wrong way.

## The board

`Board::take` gives, of the strokes whose `After` rules hold, those begun already first, then the lowest level, then the bundle the bot is in, then the nearest start; a start in
the direction it ran last counts 12 cells farther, so it comes back along the next lane. Two bodies share a lane only in the same direction and with
a gap rule between them; then the return pass of the front one is put off until the lane is free. Positions are atomics; the lock is held only
while a stroke is taken or given back. A stroke that fails three times at the same place is closed, its cells go to the rest. In a build job a stroke whose
start has no way is parked for 8 s instead, and given up only after 20 tries and 4 minutes (`drive.rs`). `Stats`: placed,
already, missed, again, dropped, refills, strokes, run, wait and between ticks.

`crew::run` is one bot's loop. It returns "missing <item>" and frees the stroke when the pack is empty: fetching is the caller's (`kit.rs`).

## Not covered

- Eating and the put-off return pass have no simulator test (the board's side has unit tests). Going on after a stop is in `sweep_drive_sim` (`unit-sweep.md`).
- Latency: the simulator answers within a tick. The slot counts allow for late answers, unproven.
- `exec::Travel`, the mover's rules used in the test, does not dig or pillar: a start it cannot walk to is `NoWay`. A build job's bots climb with temporary blocks; reaching high lanes is still the open
  problem (`unit-sweep.md`).
