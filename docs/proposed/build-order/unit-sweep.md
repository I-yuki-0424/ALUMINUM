# The sweep builder: overview and how a build job runs it (TASK-20261215-100)

With `BUILD_SWEEP=1` a build job turns the blueprint into strokes ("run along this lane and place this slice up to here"), the whole crew runs them, and the ordinary builder
(`build/drive`) does what the strokes do not cover: other cells, container contents, later clicks. Without it nothing changes.

| Part | Code (`rust/aipbot/src/build/sweep/`) | Page |
|---|---|---|
| Features, levels, scaffold | `analyze.rs`, `levels.rs`, `scaffold.rs` | `unit-sweep-analyze.md` |
| Plan and its check | `order.rs`, `verify.rs` | still stubs on this branch: without a plan file the job logs `no plan` and the ordinary builder does it all |
| Running a stroke, the crew's board | `exec.rs`, `crew.rs` | `unit-sweep-exec.md` |
| Items | `kit.rs` | `unit-sweep-kit.md` |
| Inside the build job | `drive.rs` | this page |

## Switches

- **`BUILD_SWEEP=1`**: on. `BUILD_PLAN` (the line executor) goes before it.
- **`BUILD_KIT=given`**: items put into the pack by RCON (simulated and T26 test worlds only); else the supply's boxes. An unknown or refused value refuses the new job; a job
  brought back after a restart then runs without the sweep. It never falls back to the other kit.
- **`BUILD_SWEEP_PLAN=<file>`**: an `AIPSWEEP 1` file instead of the planner's plan. Its size must be the blueprint's as placed (turned and mirrored).
- `scripts/sim/msbench.sh` passes all three on and adds `sweep_cells= rest_cells= run_share=`. A run with a plan file stays on the host it is started on.

## How a job runs

The drive's loop asks `Sweep::turn` once per round. True: the round was the sweep's. False: nothing for this bot now, and the ordinary drive goes on.

1. **Plan**: after the supply read the first bot starts the planning on its own thread; the others wait without stopping the game loop. The log gets the features summary, the check's
   notes and one line per stroke. A stroke with a click on a cell the blueprint wants otherwise, or one the check names (`stroke <id>`, only when it counts wrong cells), is marked
   `NOT RUN` and its cells stay with the rest. A check that counts wrong cells and names no stroke: no stroke is run.
2. **Clear**: until a survey finds nothing to dig, the ordinary builder clears the site (pit included) and gets no other task. Cells not loaded hold the start back for 20 s only.
3. **Strokes**: board -> refill from the pack (at most 20 stacks of the stroke; a longer one stops for want of an item and goes on after the next refill) -> if short, one trip for this
   and the next free strokes -> run, as soon as the next slice can be placed. An item three fetches in a row do not bring sends its stroke to the rest.
   A bot without a stroke waits up to 5 s, then works on the rest.
4. **Close**: when no stroke is left (or the job wraps up), a new survey gives every remaining cell to the ordinary builder.

**What the rest must not touch** (`Hold`, read by the job and by the mover's search): no task, temporary block or own block in the cells and lanes of unfinished strokes; no digging of
those cells or of the lanes' floors. The plan's temporary blocks are in the ledger as `plan` blocks of the owner `*sweep`, which the mover never digs; at the close they become
ordinary temporary blocks and are taken away.

**Pause and restart**: a paused job keeps its board. state.json gets `sweep: {plan, done, at}` (a hash of the plan, the finished strokes, the positions of those begun), after every
run and every 10 s. After a restart it counts only for the same plan at the same place; otherwise the strokes start again and keep the cells that are right.

**Stats** (the builder's own count): `sweepPlaced`, `restPlaced` (`placed` is both), `sweepStrokes` done/total, `sweepCells`, `restCells`; time table `sweepRun`, `sweepWait`,
`sweepFetch`, `sweepRefill`, `sweepBetween`, `sweepRest` (bot time since the strokes began; `run_share` is the first over their sum).

## The check

`rust/aipbot/tests/sweep_drive_sim.rs`: two survival bots, one chest, a hall of 760 cells in three strokes plus a fourth of temporary blocks, and ten cells of glass outside them, five on
a lane. The job is cancelled with one stroke finished and one begun, and a new crew goes on from the saved JSON. Read back from the server:

    SWEEP-DRIVE cells=770 right=770 rest=10 state=finished

## Limits

- The sweep starts after the drive's supply read: without a readable chest it never begins, with `BUILD_KIT=given` either.
- While strokes run and no rest task is open, the job surveys the site every 5 s; its cost on a big blueprint is not measured. A stroke longer than one refill was not run on the simulator.
- Planning ends by wall time, so the `[det]` hash of a run with `BUILD_SWEEP=1` need not repeat.
- The check drives the crew, not the host service: the save to and restore from state.json in `construct.rs`, the given kit in a job and a run of `msbench.sh` with `BUILD_SWEEP=1` are not tested.
- Clearing a natural site before the strokes is not tested (the test site is empty). No speed has been measured.
- After a restart no new pit is dug: blocks left by the crew are taken away as temporary blocks, other terrain is parked.
