# The sweep builder: overview and how a build job runs it (TASK-20261215-100)

A build job (by default; `BUILD_SWEEP=0` = off) turns the blueprint into strokes ("run along this lane and place this slice up to here"), the whole crew runs them, and the ordinary builder
(`build/drive`) does what the strokes do not cover: other cells, container contents, later clicks. With `BUILD_SWEEP=0` nothing of this runs.

| Part | Code (`rust/aipbot/src/build/sweep/`) | Page |
|---|---|---|
| Features, levels, scaffold | `analyze.rs`, `levels.rs`, `scaffold.rs` | `unit-sweep-analyze.md` |
| Plan and its check | `order.rs`, `verify.rs` | `unit-sweep-order.md` |
| Running a stroke, the crew's board | `exec.rs`, `crew.rs` | `unit-sweep-exec.md` |
| Items | `kit.rs` | `unit-sweep-kit.md` |
| Inside the build job | `drive.rs` | this page |

> **Status of the figures on this page (2026-12-18, [REPORT-101](../../results/REPORT-101.md) section 6).** The speeds of 2026-12-16 are single runs of older code and are replaced by the evaluation on `bc1a8377`
> (5 seeds, 3 real worlds): [eval-101-sim](../../results/eval-101-sim.md), [eval-101-real](../../results/eval-101-real.md). Marked below where they stand: **[replaced]**, **[withdrawn]**, **[unproven]**.

## Switches

- **`BUILD_SWEEP`**: on by default (TASK-20261219-104, the decision of eval-102); `BUILD_SWEEP=0` = the old builder alone. `BUILD_PLAN` (the line executor) goes before it.
- **`BUILD_KIT=given`**: items put into the pack by RCON (simulated and T26 test worlds only); else the supply's boxes. An unknown or refused value refuses the new job; a job
  brought back after a restart then runs without the sweep. It never falls back to the other kit.
- **`BUILD_SWEEP_PLAN=<file>`**: an `AIPSWEEP 1` file instead of the planner's plan. Its size must be the blueprint's as placed (turned and mirrored).
- **`BUILD_SWEEP_CELLS=1`** (off): the log gets every stroke's cells; with `JUDGE_ALL=1`, `scripts/sim/sweep_wrong.py LOG` splits the judge's wrong cells into those of strokes and
  the rest (last line `SWEEP-WRONG in_strokes= wrong= share= ...`).
- `scripts/sim/msbench.sh` passes all three on and adds `sweep_cells= rest_cells= run_share=`. A run with a plan file stays on the host it is started on.

## How a job runs

The drive's loop asks `Sweep::turn` once per round. True: the round was the sweep's. False: nothing for this bot now, and the ordinary drive goes on.

1. **Plan**: after the supply read the first bot starts the planning on its own thread; the others wait without stopping the game loop. The log gets the features summary, the check's
   notes and one line per stroke. A stroke with a click on a cell the blueprint wants otherwise, or one the check names (`stroke <id>`, only when it counts wrong cells), is marked
   `NOT RUN` and its cells stay with the rest. A check that counts wrong cells and names no stroke: no stroke is run.
2. **Clear**: until a survey finds nothing to dig, the ordinary builder clears the site (pit included) and gets no other task. Cells not loaded hold the start back for 20 s only.
3. **Strokes**: board -> refill from the pack and the boxes in it -> if short, leftovers away, then one trip for this and the nearest free strokes -> run. A stroke not begun waits until all its
   items are on board: after a short trip it is left alone for 15 s and the next trip is for it alone; after six it begins with what there is. An item that is nowhere in the stock sends its
   stroke to the rest after three shorts, one that is only slow to come after 15. A stroke run before asks for the items of its open cells only. Nobody gets a stroke that could go on for fewer
   than 8 cells behind one that stands still. A bot without a stroke waits up to 5 s (13 s when it has just found no way to one), then works on the rest.
4. **Close**: when no stroke is left (or the job wraps up), a new survey gives every remaining cell to the ordinary builder.

**What the rest must not touch** (`Hold`, read by the job and by the mover's search): no task, temporary block or own block in the cells and lanes of unfinished strokes; no digging of
those cells or of the lanes' floors. The plan's temporary blocks are in the ledger as `plan` blocks of the owner `*sweep`, which the mover never digs; at the close they become
ordinary temporary blocks and are taken away.

**Pause and restart**: a paused job keeps its board. state.json gets `sweep: {plan, done, at}` (a hash of the plan, the finished strokes, the positions of those begun), after every
run and every 10 s. After a restart it counts only for the same plan at the same place; otherwise the strokes start again and keep the cells that are right.

**Stats** (the builder's own count): `sweepPlaced`, `restPlaced` (`placed` is both), `sweepStrokes` done/total, `sweepCells`, `restCells`; time table `sweepRun`, `sweepWait`,
`sweepFetch`, `sweepRefill`, `sweepBetween`, `sweepRest` (bot time since the strokes began; `run_share` is the first over their sum).
The crew's counters (`sweepAlready`, `sweepMissed`, `sweepAgain`, `sweepDropped`, `sweepRefills`, `sweepRunTicks`, `sweepWaitTicks`, `sweepBetweenTicks`), the kit's (`kitTrips`, `kitEmpty`,
`kitRefills`, `kitOpened`, `kitStows`, `kitStuck`) and `longestStallS` are in the progress line, too. After 60 game seconds without a new cell the log says `[no new cell]` with what every bot does and what
the free strokes wait for, and once more when it is over.

## The check

`rust/aipbot/tests/sweep_drive_sim.rs`: two survival bots, one chest, a hall of 760 cells in three strokes plus a fourth of temporary blocks, and ten cells of glass outside them, five on
a lane. The job is cancelled with one stroke finished and one begun, and a new crew goes on from the saved JSON. Read back from the server:

    SWEEP-DRIVE cells=770 right=770 rest=10 state=finished

## Container contents (TASK-20261216-101, 2026-12-16)

A container is filled as soon as its items stay in it, also while strokes run (before, only after the last stroke).

- **What a container waits for** (`BuildJob::contents_wait`, read from the world): a hopper the blueprint shows locked waits until it is locked, one that is open until the container it points at stands filled, any
  container over a hopper until that hopper is locked or filled. When nothing is left to build it is filled as it stands.
- **In the strokes:** between two strokes a bot fills what is ready (`drive.rs` `Sweep::fillable`, `fill`); the items are in its need list like a stroke's. Stat `contentsInSweep`.
- **Ordinary builder:** such a task is offered at any height, not only in the window above the lowest open layer, and it is not parked while something is still being built.
- **Closed in by its neighbours:** `set_contents` with `blind` opens it by a click without a sight line; the server checks the distance only.
- **Log:** `containers to fill: <goal> (<why>)` every 30 s. The judge counts `containers=not_placed:,wrong_block:,empty:,wrong_items:,named:` in the RESULT line; `JUDGE_ALL=1` lists all of them, and the cells that
  differ only in what the world decides (`[judge] other state`).

Check: `rust/aipbot/tests/contents_sim.rs`, 51 containers (hoppers over hoppers, droppers, a chest) with both builders, each read back from the server: 51 right. Without the fix (the test then had no chest): 38 of 50
with the ordinary builder, 41 of 50 with strokes.

Main storage, 4 bots, Rust server, `JUDGE=1`, `EARLY=0`, all runs VALID:

| Region | Builder | Game min | Containers right | Not placed | Empty |
|---|---|---|---|---|---|
| `202,30,172,281,53,196`, before the fix | sweep | 19 (stalled) | 0 of 69 | 47 | 22 |
| same, with it | sweep | 30 | 0 of 69 | 47 | 22 |
| `202,30,172,209,53,196` (8 wide) | sweep | 30 / 60 / 90 | 3 / 8 / 13 of 15 | 9 / 3 / 1 | 3 / 4 / 1 |
| same | ordinary | 60 | 7 of 15 | 5 | 3 |

**30 minutes are too short for the 80 wide region.** Of its 69 containers 47 do not stand by then, and the 22 that do are hoppers whose lock, a torch under the block beside them, comes with stroke 59 or 60 of 66. The
planner puts a power source behind what it feeds, so the torch cannot come earlier. A longer run of that region was not made. Left in the 8 wide one after 90 minutes: one dispenser that stands facing the wrong way
(its clearing was parked: no stance reaches it) and one hopper not placed.

## Limits

- The planning starts with the crew's supply read: without a readable chest it never begins, with `BUILD_KIT=given` either.
- While strokes run and no rest task is open, the job surveys the site every 5 s; its cost on a big blueprint is not measured.
- On the simulated server planning costs a fixed game time, 1/3 ms per cell of the blueprint (`drive.rs` `PLAN_MS`; the main storage: 100 s), counted from the start of the planning. The crew gets the plan then,
  never earlier; if the planning thread needs longer, the game stands still. The plan does not depend on the number of threads (`rust/aipbot/tests/sweep_threads.rs`), so equal runs give the same `[det]` hash on any
  number of cpus (section "Equal runs are equal"). On a real server the crew has the plan when the thread is done, as before.
- The fixed time fits the main storage and small farms (1,206 and 1,288 cells: 0.6 s on 4 threads, 0.4 s charged), not every blueprint: `iron-farm-34` (9,310 cells) takes 22 s and is charged 3.1 s, CI-build (1,899 cells)
  takes 61 s and is charged 0.6 s. There the simulated crew starts earlier than a real one, at CI-build by about a minute.
- The check drives the crew, not the host service: the save to and restore from state.json in `construct.rs` are not tested (the given kit and `msbench.sh` are: section "Region A1").
- A board of over 80,000 cells has had no dry build.
- Natural ground: five seeds with a small blueprint, one run each, on the Rust server only (`../sim-real/unit-101-natural.md`); the main storage was never built on natural ground. A site with much to dig is cleared in parts,
  and strokes whose ground is clear run while the next part is dug.
- After a restart only the parts of such a site that nothing was built on are dug (not tested); elsewhere blocks left by the crew are taken away as temporary blocks, other terrain is parked.

## The whole main storage with supply (2026-12-16)

> **2026-12-18.** 12 bots, sweep, 522: **[replaced]** by median 817.0 (635.2 to 890.9, n=5). Old builder 138: confirmed, median 146.5 (94.0 to 159.2, n=5). 24 bots, 643: **[unproven]**, not measured again.
> "Projected finish" (28 h, 9.0 h, 6.5 h): **[withdrawn]**; the time to finish is not measured. 1,002 is still not reached on any seed, and 1,121 of 1,121 containers are wrong.

300,650 cells, Rust server, flat clear site, items from the chests (150 chests, 1,046 boxes of one kind each, in one corner of the site), 30 game minutes, every row `mode=supply valid=yes`. Right
cells are the server judge's; 4,896 cells are right before the first block (cells that must stay as the ground is), so **new right** = right - 4,896. One run per row.
Both sweep rows in bold have the sweep code of this branch's end (commits as before the rebase; the 24-bot tree had the sweep on by default). When they were made planning still ended by wall time (until TASK-20261216-101), so the cpus are part of what was
measured, and the spread between equal runs is not known: the dropped variant, which differs in one step, gave 13,058 at 12 bots.

| Builder | Bots | Run (`msbench-pc/`) | Right | New right | New right per crew game min | Wrong at the end | Start-up | Projected finish (`projected_min`) | Game / wall |
|---|---|---|---|---|---|---|---|---|---|
| old (`7ec4aabd`, 2 cpus) | 12 | `1216-032023-b12` | 9,022 | 4,126 | 138 | 291,628 | 480 s | 1,683 min = 28 h | 3.28 |
| **sweep** (`290365c5`, 4 cpus) | 12 | `1216-051923-b12` | 20,561 | **15,665** | **522** | 280,089 | 224 s | 539 min = 9.0 h | 2.92 |
| **sweep** (`580ef44b`, 5 cpus) | 24 | `1216-064244-b24` | 24,181 | **19,285** | **643** | 276,469 | 224 s | 390 min = 6.5 h | 2.02 |
| sweep, boxes carried along (`cb94e616`, 5 cpus, dropped) | 12 | `1216-062553-b12` | 17,954 | 13,058 | 435 | 282,696 | 224 s | 681 min | 2.84 |
| sweep, boxes carried along (`dc86539c`, 5 cpus, dropped) | 24 | `1216-060357-b24` | 24,350 | 19,454 | 648 | 276,300 | 224 s | 406 min | 2.00 |

**1,002 per game minute (5 hours) is not reached:** 24 bots are 1.6 times short, 12 bots 1.9 times. The projections carry the rate of the first 30 minutes on and are too good: only 50 (12 bots) and
53 (24 bots) of 1,120 strokes were done, and the 45,725 cells outside the strokes had hardly begun (26 and 73 placed), so **how fast the ordinary builder finishes the rest is not measured**.
"Wrong" is nearly all "not built yet". With 24 bots the crew builds 1.2 times what 12 build, so a bigger crew is not the way on before the trips are shorter; for the finish time alone 24 is better than 12.

Share of the crew's time since the strokes began (the builder's own clock):

| Run | Trips to the chests | Way between strokes | The rest (ordinary builder) | Running strokes | Waiting for another stroke | Refill |
|---|---|---|---|---|---|---|
| 12 bots | 62 % | 20 % | 12 % | **4 %** | 2 % | 0.2 % |
| 24 bots | 62 % | 16 % | 13 % | **2 %** | 6 % | 0.2 % |

The old builder's clock has other names, so its table stands alone. 12 bots, bot-seconds of 21,600: walking 3,891, climbing up 3,329 and down 544, placing 3,624, waiting for supply 4,196, trips 2,022, going to the bed 916,
idle 610, reading the chests 381 (`task_gross` 12,734 holds several of these, so they do not add up to the whole).

**Trips per bot and empty trips are not shown:** a build job does not print the kit's counters (`kit.rs` `Stats`), and the `trips` of the job's stats are the ordinary builder's only.

**Reaching the lanes:** of the stroke runs that ended, `NoWay` ended 45 of 121 at 12 bots (`Done` 50) and 115 of 318 at 24 (`Done` 44). These runs are older than the fix in the next section; the whole
blueprint was not measured again.

**Changed for this** (`kit.rs`, `drive.rs`, `order.rs`, `verify.rs`, `build/drive/run.rs`):

- Boxes are opened once on a shelf beside the chests and everybody takes loose stacks out of them (before: every bot opened its own at the one chest, in each other's way).
- The chests are read by the whole crew and the planning starts at once. The whole blueprint is planned in about 100 s on 8 threads (before: over 20 minutes): 1,120 strokes, 254,925 cells.
  Over 80,000 cells the dry build is left out (note `no dry build: N cells`); the order check still runs.
- A stroke begins only with all its items on board; needs over one pack go along as closed boxes. A bot that left a lane half way seldom got back in.
- From a high lane a bot climbs down to open ground first; strokes are taken by nearness; a spawn bed is only tried near the chests.

Region A1 in `supply` mode, 12 bots, new code, 12 game minutes: 75.4 per bot-minute (`simci-1216-0525`, 11,791 right); 21.1 over 20 minutes before. It still stalls after about four minutes: a stroke that
needs more kinds than fit (chests, hoppers, droppers, observers) stops half way, and what waits for it stands still.

**Tried once and taken out** (whole blueprint, 12 bots, 30 minutes, valid):

| Idea (one run each, not decided) | New right | What the log shows; the cause was not looked into |
|---|---|---|
| Boxes set down at the edge of the site nearest to the strokes (`0bff12b4`, `simci-1216-0550`) | 8,303 | trips took more time than before; the lanes meet in the middle, about 180 blocks from every edge |
| One shelf on free ground in the middle of the site (`098cadfc`, `simci-1216-0612`) | 10,242 | about 1,000 walks of the supply failed, some bots were closed in: a fault of this attempt, so it says little about the idea. A longer run was not made |

**The largest kinds outside the strokes** (planner's reasons): nothing to stand on 20,580; no click or lead 7,911, of it powered rails 6,281; groups that wait for each other 5,563.

## The way into and out of a high lane (TASK-20261216-101, 2026-12-16)

**The fault was the return to a lane left half way**, not the first climb. On region A1 12 of the 13 runs that ended `NoWay` were such returns (strokes 9 from 41, 14 from 121, 11 from 127). Two causes:

1. Everything round the stop is closed: the lane behind the body is filled by the stroke itself, the walls stand, and the one open side is the lane's own unbuilt cells, where `Hold` refused every climbing block.
   Now the bot that goes on with a stroke half done may use that stroke's cells and lane (`Hold::runs`). It takes its blocks out again before it goes on (`clear_own`).
2. The crew's search lets a bot step off a deep column of its own only to the one cell beside its top, and ends there (`LEAN_DEPTH`, 4 blocks). A lane 20 blocks up is never reached so. The climb to a lane now
   passes its own limit (`GotoOpts::lean_depth`) and comes in at the open end, up to 8 steps ahead of the stop. The default, and so the old builder, is unchanged. No node limit was raised.

**Leaving:** `down()` may use the unbuilt cells of the bot's own stroke in the same way.

**Held up behind another body:** a stroke that stopped because the body in front stood still went straight back to the same bot, which waited `STILL` (20 s) again. The board now keeps it back until the one in front
has moved (`Inner::behind`).

**The columns left at the close:** the strokes put the lane's floor over the column the bot came up on, so nobody could stand on it or reach its top, and the job never ended. A bot with nothing to do now goes up
beside such a column and takes both away from the top down (`drive/temps.rs` `fell`, only after the strokes).

**A stroke given up is named:** `sweep: stroke N given up (class), n cells in [lo]..[hi] go to the rest: reason`, and counted by class in the job's stat `sweepGivenUp` (`noWay`, `noItem`, `blocked`, `fell`, `plan`, `closed`).

**No access column per arm was added to the plan.** First climbs to free lanes worked, and the returns fail at the lane, where a column at the arm's foot does not help.

**Strokes 21 and 64 of the real run: the likely reading, not proven** (from its log's positions; the plan's order rules were not printed and the real run was not repeated). 21 stood 6 cells, the smallest gap,
behind stroke 17, which had stopped at 60 for want of `soul_soil`; it ended when that item was given up. 64 stood 6 behind stroke 24 in the same lane, and 24 could not go on because 64 held the lane. Both are the
case "held up behind another body" above.

**Region A1**, `REGION=202,30,172,366,53,196 BOTS=12 GAME_MIN=20`, supply, Rust server, one run each, all `valid=yes`:

| | before `5d1ccdc0` (`simci-1216-1844`) | half way `33454622` (`simci-1216-2019`) | **final code `de6d6aad`** (`simci-1217-0017` on the PC; here `t26/out/msbench-pc/1217-000821-b12-t8-62b6a6466e81-rdcc9`) |
|---|---|---|---|
| runs that ended `NoWay` | 13 of 99 | 2 of 45 | **0 of 54** |
| strokes given up for `NoWay` | 0 | 0 | 0 |
| strokes given up, by reason | (not counted then) | 2 `noItem` | 3 `noItem`, 3 `blocked` |
| right cells (server) | 12,120 | 12,587 | 15,940 |

`de6d6aad` also holds main-stage's container and chest work (PRs 137 to 139). This is one run on one seed: it shows that the returns find their way, and is **no proven gain in speed**. The run does not reach the close, so
it does not test `fell`; the two tests do. **The whole blueprint (45 of 121 runs `NoWay` at 12 bots) was not measured again;** the evaluation of a later phase does that.

**Tests** (`sweep_drive_sim.rs`): `sweep_high_lane_left_half_way_is_reached_from_the_chest` and `sweep_high_lane_lets_a_bot_out_that_is_walled_in`, a lane 20 blocks up, half done, walls on both sides. Final code: 397 of 397
cells right, job `finished`, no temporary block on the whole site. Old code with the same tests: 383 and 390 of 397, job still `running` after ten game minutes.

**Still open, seen in the final A1 run:**

- The three `blocked` strokes (5, 7 and 23; 649 cells) stood at their place and found no floor to run on (`NoFloor`). Not new (26 runs ended so before, 10 now), and not looked into.
- **A way out needs climbing blocks on board.** One bot ended its run at the end of a finished lane with none left (`Bd0l`, 171,-46,1: `no more cells, 8 cells`, `0 null`). Its `down()` and its trips found no way and
  it got out by the crew's old rescue, which dug a built repeater. The test's bot has 64 blocks, so it does not cover this.
- The old rescue (`closed in ... out`) came eight times in all (0 in the first run, 1 in the second). Six were the ordinary builder's bots (`Bd0f`, `Bd0k`) on supply trips from 32 to 35,-50,3 to 4 with over 240 blocks
  on board, each out by digging a built piston; one was a supply trip after a finished stroke, with nothing built dug. None was a return to a stroke. Why the ordinary builder gets shut in there was not looked into.

> **2026-12-18, the whole blueprint measured again** (12 bots, 5 seeds, counted from the logs for REPORT-101): runs that ended `NoWay` 5 of 100, 7 of 107, 3 of 111, 5 of 104 and **684 of 803**. In the last seed one bot was shut in
> with no climbing block and caused 679 of them; 366 strokes were given up there and 72 in the third. The fault is **not solved** on the whole blueprint.

## The default: off

> **2026-12-18.** The wrong-cell comparison below (919 to 1,078 against 921) is **[withdrawn]**: one seed, planning ended by wall time. The evaluation's CI-build condition (30 minutes) gave no conclusion, because the old builder's repeat was
> NOT REPRODUCIBLE. The default stays off: not decided.

`BUILD_SWEEP` unset = the old builder. The sweep wins on the whole blueprint (3.8 times the right cells at 12 bots), but the second condition does not hold: **CI-build gets worse**
(`build_ci`, 1,908 cells, 8 bots, seed 88088, simulated CI, wrong cells at the time limit):

| Builder | Wrong cells |
|---|---|
| main `7ec4aabd` (`simci-1216-0526`); `cb94e616` with `BUILD_SWEEP=0` (`0633`) | 921; 921, the same `[det]` hash: without the sweep nothing changes |
| sweep, final code, 5 runs (`0533`, `0648` to `0654` `t12n1-4`) | 919, 970, 1,000, 1,035, 1,078 (mean 1,000) |
| sweep, boxes carried along, 4 runs (`0631`, `0644` to `0648` `t12l1-3`) | 937, 990, 1,007, 1,020 |

These runs differ because planning ended by wall time then; the next section has the runs since. At the end of one, 65 of 73 strokes had run and 796 of their cells went to the rest: strokes of two to six blocks of a kind cost a trip each.
Next step for the default: a blueprint too small or too mixed for strokes should go straight to the old builder. The limit has to come from blueprints between 2,000 and 55,000 cells, which nobody
has measured; a limit chosen to let CI-build through would prove nothing. A blueprint with no stroke goes to the old builder already.

## The standstill (TASK-20261216-101, 2026-12-16)

The placing curve had flat stretches of one to five minutes (from minute 16 in the first run where it was seen). `scripts/sim/stall_report.py LOG` finds every stretch over 60 game seconds without a new cell and
says per bot what it did; msbench prints `longest_stall_s`. Share of the bots' time in the stretches with fewer than 10 new cells a minute, logs from before the fixes:

| what the bots did | real server, 4 bots | Rust server, 4 bots | whole blueprint, 12 bots | region run before the fixes |
|---|---|---|---|---|
| leftovers put away | 19.9 % | 33.2 % | 17.8 % | 28.6 % |
| the rest has no way to its cells | 8.9 % | 28.7 % | 13.7 % | 20.0 % |
| the rest, or waiting for a stroke | 21.9 % | 11.7 % | 11.8 % | 14.1 % |
| items for a stroke came back short | 12.3 % | 6.1 % | 17.3 % | 10.2 % |
| items for a stroke that then ran | 11.2 % | 6.8 % | 26.1 % | 7.2 % |
| standing behind a body that does not come on | 9.2 % | | | 5.5 % |

Causes and what was done (the bench's stock was not at fault: it holds every item the crop needs plus 5 %; `build_t.js` now ends with exit 2 when it does not):

1. **Leftovers** went into the nearest chest, which was full: the pack stayed full and the next kit did not fit. They go to any chest with room, then into the boxes of the shelf; before every trip, not in the middle
   of the work; the crew's and the old builder's chest index tell each other what they changed.
2. **Kits that never fit**: 80 shulker boxes (one to a slot) or 30 kinds. Such boxes are left to the rest; kinds that do not fit loose come in closed boxes, opened on the lane.
3. **A second run asked for the items of the whole stroke again**; with 5 % spare in the stock it never got them, and 26 strokes waited behind it until the end. It asks for the cells still open.
4. **Standing behind a stroke that nobody runs**, 20 s each time, for the rest of the run; also behind one whose bot is still on its way. Not handed out any more.
5. **A short stroke went round the crew**, each bot walking for it. It is left alone for a while, and its bot keeps what it has fetched for other strokes.
6. **The same run again for nothing**: the second run for cells that have no block beside them placed none. It is left out.

Found when the branch was merged with the container contents (t10) and the chest list (t11); the first merged tree (`0e69ca56`) placed 19,862 cells with a stall of 114 s:

7. **Items for containers pushed a stroke's own items out of the kit** (384 of 480 chests for stroke 3, which 50 strokes wait for). They come along only in slots the strokes leave free.
8. **A bot asked for an item it had in the hand**: the second run's hotbar kept the only stack in the place of an item no longer carried, and the run ended `Missing` at the same cell 15 times (`kit.rs` `to_hand`).
9. **Several bots filled containers while strokes were free**, one of them with 12 searches in a row that found no way. One bot fills while strokes are free, and after a container without a way it runs strokes first.
10. **Two bots with 7 of a chest's 9 items each**: a bot's share of a bill holds one container's goal whole (`job/claim.rs` `share`; both builders).
11. **An item the index had in no chest was given up without looking again**, also when somebody had filled a chest since. The chests are read once more per item before the stroke goes to the rest.

Merged with the ways to the high lanes (t8): one rule in `crew.rs` `ready` for what stands behind another stroke. A stroke that was held up there before, or whose neighbour nobody runs or has not moved yet, is handed
out only when eight more columns are free than the gap asks for; otherwise the gap is enough.

Leftovers and the other two units: what a bot carries for containers it still has to fill is no leftover (`Source::spare`, at most six slots), and a chest the chest list has as left out takes none (`Stock::shut`). Such a
chest counts as read again only when somebody has seen its window since.

Region 202,30,172,281,53,196, 4 bots, 30 game min, supply, `valid=yes`, Rust server, one run each:

> **2026-12-18.** The row "cells per game minute" is per **bot** minute (24,497 cells in 30 minutes by 4 bots); the crew's rate is about four times as much. **[replaced]** by crew median 800.8 (n=5), real servers 790.3 (n=3); longest time
> without a new cell 53 to 92 s simulated, 63 to 90 s real.

| | before (5d1ccdc0) | the branch alone (cd63d2c1) | merged with t10, t11 (8a62d8a6) | and with t8, final code (d73e14f9) |
|---|---|---|---|---|
| state | stalled at 18.9 min | time up at 30 min | time up at 30 min | time up at 30 min |
| cells placed (of 26,919) | 5,514 | 24,502 | 24,504 | 24,497 |
| cells per game minute | 72 | 201 | 201 | 200 |
| longest time without a new cell | 304 s | 85 s | 75 s | 68 s |
| stretches over 60 s | | 4 | 3 | 2 |
| containers wrong (of 69) | 69 | 69 | 41 | 45 |
| of the crew's time running strokes | | 12.7 % | 13.4 % | 13.4 % |

**The aim of 60 s is not met.** Two stretches are left in the final run, 68 s (game 278) and 61 s (1470), each ending by itself. `stall_report.py` names no single cause for them together: trips of the rest 23 %,
waiting or the rest 14 %, no way to a cell of the rest 13 %, trips for a stroke that then ran 12 %, trips that came back short 12 %, a kit whose walk or box failed 10 %, running strokes 9 %, closed in 5 %.
In the first all four bots fetch or climb at once; the second, near the end, is mostly the ordinary builder's work on the rest, one bot of it closed in and searching for a way over and over. Shorter by: fewer and
shorter trips, the first run's return pass over cells that have nothing beside them (30 s, `exec.rs` `pass_over`), and a rest that takes only cells it can reach. The bench of `69979aef`, without cause 11's fix, has the
same `[det]` hash: that fix was not needed in this region; `sweep_drive_sim` shows it.

**These are single runs on one region with one crew size.** The spread between start seeds is not known, so 68 s against 75 s or 85 s, and 45 wrong containers against 41, say nothing; the evaluation
(docs/implemented/EVALUATION-v1.md) measures it.

## Equal runs are equal (TASK-20261216-101, 2026-12-16)

`build_ci` through `scripts/sim/ci.sh`, seed 88088, commit `cc5bfd75` (the code of the fixed planning time), base `badd8314`:

| Run (`simci-1216-`) | cpus | Last `[det]` | Wrong cells |
|---|---|---|---|
| `BUILD_SWEEP=1` (`1557`, `1600`, `1603`: `t101s1-3`) | 1 | `bbd88687a37ddd61`, all three | 912, all three |
| `BUILD_SWEEP=1` (`1606` `t101s4`) | 4 | `bbd88687a37ddd61` | 912 |
| `BUILD_SWEEP` unset (`1608` `t101off`) | 1 | `6d541837d8cd36ad` | 921 |
| `BUILD_SWEEP` unset, base (`1616` `t101base`) | 1 | `6d541837d8cd36ad` | 921 |

The `[det] t=` lines on the way are the same in the four sweep runs, too. 912 is one seed and no gain over 921 or over the mean of 1,000 above: the plan now comes about a minute earlier in the game than it did (Limits).

## Real server

> **[withdrawn] 2026-12-18:** the verdict below rests on one run on each side, of older code. Replaced by three real worlds in parallel: 677.0, 790.3 and 793.9 against the simulated 799.9 to 806.5
> ([eval-101-real](../../results/eval-101-real.md)). The observers in cells to stay empty were found again there; the cause is not found.

One run on a real Fabric 1.21.1 test world against the same run on the Rust server (TASK-20261215-100, 2026-12-16). Both at commit `4b305c9f`: region `202,30,172,281,53,196` (26,919 non-air cells),
4 bots, `mode=supply`, `BUILD_SWEEP=1`, 30 game minutes, flat clear site, view distance 10 on both servers, the validity gate's preconditions (peaceful, fixed day, no weather, keep inventory).
Right and wrong are the server judge's (`JUDGE=1`); 454 cells are right before the first block.

| Server | Validity | Right / wrong (non-air) | To stay empty, are not | **New right per crew game min** | Per bot-min (`rate`, `steady`) | Placed (builder's own count) | Strokes done | Trips (ordinary builder) |
|---|---|---|---|---|---|---|---|---|
| Rust (`simci-1216-0720`) | VALID | 12,597 / 14,322 | 79 | **404.8** | 101.19, 98.17 | 12,229 | 32 / 66 | 182 |
| real (test world 6, seed 4551526860609382075) | VALID | 11,967 / 14,952 | 286 | **383.8** | 95.93, 104.75 | 11,931 | 36 / 66 | 103 |

**Verdict: the simulated speed is confirmed for this region and crew. The real server gave 5.2 % less** (inside the 15 % limit). One run each, and the spread between equal runs is not known (planning
ended by wall time then). This says nothing about the 12 and 24 bot runs of the whole blueprint above.

**Wrong cells by kind** (real / Rust; the judge's full list, which also counts wrong states; most are cells not built yet): total 15,238 / 14,401. Observer 3,256 / 3,348, white concrete 1,799 / 1,996,
dropper 1,583 / 1,376, hopper 900 / 639, chest 852 / 484, note block 776 / 734, sticky piston 642 / 775, comparator 640 / 568, powered rail 640 / 878, repeater 379 / 391, composter 377 / 394,
dispenser 319 / 217, must stay empty 286 / 79, redstone wire 240 / 319, piston 81 / 13, blackstone wall 1 / 160. All 69 containers have wrong contents on both.
Cells holding another block than wanted (from the judge's 30 largest groups only; its examples also show white concrete <- packed mud on the real server): real has 149 packed mud and 133 **observers**
in cells to stay empty and 80 composters with the wrong state; Rust has 79 packed mud and the same 80 composters.

**Where the kinds differ:** both runs ended 24 strokes `Done`, not the same ones. Only on Rust: 10 (chests, hoppers, droppers, dispensers, stairs, slabs), 21, 24 and 26 (pistons among others), 25, 64.
Only on real: 18, 29 (powered rail), 33 and 39 (sticky pistons, observers, blackstone wall), 35, 58. The differences in chests, hoppers, pistons, powered rail and blackstone wall point the same way as these
sets; the cells were not matched one by one. **Open:** why the two runs finished different strokes, and why observers stand in cells to stay empty on the real server only.

**Server and movement, real run:**

- Tick time (`tick query` every 15 s while the harness ran, setup and judge included): mean 2.26 ms, median 2.2, highest mean of a sample 6.0, p99 3.9 median and 186 at worst; 20.00 ticks/s over the
  whole time, lowest 15 s window 19.87. The Rust server runs in lockstep: no comparable number.
- `moved too quickly`: 12 log lines, all while the harness set the bots up; none during the build. `moved wrongly`: none. Neither is in the Rust run's log (whether the Rust server writes such lines was not checked).
- Position corrections during the build (`player_position` packets after the first 40 s in the four server replays): **89, in 15 bursts**, 81 of them around the chests. The server log has no line
  for them. The Rust run has no recording: not shown there.
- **Missed clicks and repeats are not shown as such:** the job does not print the crew's `missed` / `again` counters (`sweep/crew.rs` `Stats::all` has no caller). What the stroke lines do show (the
  builder's own count, real / Rust): cells left at each stroke's last end 2,864 over 35 strokes / 1,347 over 33; on the `Blocked` lines, clicks `sent` 20 / 13, and `occupied`, `far`, `in_body`,
  `no_item`, `head_yaw` all 0 on both.

**Open: two strokes go round in circles on the real server.** Of 111 stroke runs that ended there, 60 ended `Cancelled` (Rust: 1 of 57, at the end of the run): stroke 21 29 times, stroke 64 30 times,
one other at the end. 54 of the 60 ended after about 20 s, which fits the lane executor giving a stroke back after 400 ticks behind its limit (`sweep/exec.rs` `STILL`, an inference from the times).
What held them is not in the log. Both strokes finished in the Rust run. The crew's `sweepWait` is 1,181 bot-seconds against 15, the ordinary builder's `sweepRest` 1,488 against 2,132.

Logs, replays and tick samples (outside the repository): `/mnt/data/forgeaip-play/t13/` (`real.log`, `server.log`, `speed.jsonl`, `replays/`, `count.py` (position packets), `strokes.py` (stroke ends), `sim.log`; `w6-volume-before.tgz` is what test
world 6 held before `--new`, the finished TASK-099 run). Run with `REPO=<checkout> MEM=5g scripts/t26/run.sh 6 build_t.js` and msbench's own arguments (`MSBENCH=1 WRAP_MIN=0 EARLY=0 TEMP_BLOCK=packed_mud
AIPBOT_VIEW_DISTANCE=32 BUDGET_WALL_X=20 PROGRESS_MS=30000`); without `REPO` the harness runs the main checkout. The world is down, its volume kept.

## Region A1 (first measurements, 2026-12-16, before the section above)

One arm of the main storage (`REGION=202,30,172,366,53,196`, 55,207 blocks), Rust server, flat clear site, 12 bots, 20 game minutes, every run `valid=yes`, right and wrong as the server's
judge counts them at the end. MSBENCH's `rate` is per **bot**-minute; the crew's is that times 12. 51,524 cells are in the 73 strokes, 3,683 are the rest.

| Run (`simci-1216-`) | Mode | Builder | Right / wrong | Wrong in strokes | Must stay empty, are not | Per bot-min | Crew per game min | Last stroke done (`t` + `all` of its log line, game time) |
|---|---|---|---|---|---|---|---|---|
| `0234-e3f66977` | place | sweep | 52,382 / 2,825 | 369 = 0.72 % | 764 | 214.37 | 2,572 | 702 s |
| `0250-5571ca64` (same tree, on the PC) | place | sweep | 52,432 / 2,775 | 354 = 0.69 % | 763 | 214.57 | 2,575 | 639 s |
| `0259-e3f66977` | place | old | 2,525 / 52,682 | - | 4 | 6.63 | 80 | - |
| `0308-e3f66977` | supply | old | 2,525 / 52,682 | - | 4 | 6.63 | 80 | - |
| `0312-64161bed` (same code, on the PC) | supply | sweep | 6,003 / 49,204 | 46,814 = 90.9 % | 69 | 21.12 | 253 | not built, see below |

The rate is over all 20 minutes; the strokes themselves end in about half of them. The two sweep runs differ because planning ended by wall time then. **The old builder does not read the given
kit**: in `place` mode it walked to the chests (15 trips) and gave the same result as in `supply` mode, so the fair pair is the one in `supply` mode. The modes are not compared with each other.

Bot-seconds of the two `place` sweep runs, since the strokes began: running strokes 1,755 / 1,755, between strokes 1,468 / 1,634, waiting 231 / 212, refill 53 / 56, **the ordinary builder's
rest 9,708 / 9,589** for 377 / 389 blocks placed and 2,767 / 2,953 temporary blocks removed (of it: trips 2,448 / 2,420, climbing up 2,373 / 2,879, hand-overs between bots 1,395 / 859, walking
644 / 901, digging temporaries 222 / 252).

**Faults found on this region and fixed** (the last one in part):

- A bot in a long path search holds the shared world's packets; another bot saw air where it had just placed and clicked a second layer into the lane. A bot now goes by the server's
  own answer to its clicks (`act/overlay.rs`). This was also the 1-in-10 failure of `sweep_drive_sim`.
- After a restart only the chests counted as stock, so cells whose items the crew carried were parked. The packs count now.
- The crew stood still at 33 of 73 strokes: no climbing blocks were allowed in lanes nobody was running, strokes inside a tunnel were approached from one side only, and the access
  columns of finished strokes closed lanes below them.
- Composters: the blueprint wants level 1 for some, a click of placing gives level 0, and the ordinary builder dug and placed them again and again. The level is no longer a property
  the builder decides (`state.rs` `decided`); this holds for the old builder too.
- Comparators on composters vanished in whole lanes: a fault of the **Rust server**, which dropped a repeater or comparator on a rigid rim when any block beside it was dug
  (`tools/sim/src/sim.rs` `pop_unsupported`). With the fix scenario `n5_diodes_rim` is identical to the real server (it was not run without it).
- 191 of 194 empty supply trips came from bots with at most two free slots: the pack was full of what the strokes left over. That goes into the chest first now; about 100 a run are left (below).
  The stock does hold the white shulker boxes asked for: no fault of the harness.

**What is still wrong:**

- **With items from the chests (`supply`) the sweep does not build A1.** It is 3.2 times the old builder there (253 against 80 per crew game minute) and 4 times short of 1,002. What the log of this one run
  shows: 45 times `goes to the rest: no <item> to be had` (observer, composter and soul_soil first), then 63 times `Blocked("NoFloor ...")` (none in `place` mode). Likely the second follows
  from the first (a stroke given away leaves no floor for the next). **Why the trips do not bring the items was not looked into**, nor whether this is older than this branch: A1 had no
  `supply` run of the sweep before. The first three strokes were given up before any pack was put back into a chest, so that fix did not start it; whether its 12 uses made it worse is open.
  `sweepStrokes 72/73` in that run means handed out, not built. Every good number above holds for the given kit only.
- Empty supply trips at the end of the build: still 104 and 107 in the two 20-minute `place` runs, by a bot with 0 to 2 free slots that asks for one to four blocks again and again.
- In strokes (`place`): 328 of the 369 / 354 cells are composters that stand at level 0 where the blueprint has level 1. Placing cannot give that level (it takes compost), so they are counted apart:
  without them 41 / 26 cells (0.08 % / 0.05 %) are wrong: in the first run 23 of them in one lane (y 9, z 6, stairs missing), the others single cells.
- In the rest, about 2,400 to 2,460 of 3,683: powered rails (about 800 missing, 78 in another state), observers (about 370), redstone wall torches 328, sea lanterns, comparators, white shulker
  boxes, hoppers and composters (about 150 to 165 each), water and scaffolding (36 each). Many are enclosed by what the strokes built: `no way to the stance`, `no stance reaches it`.
  They belong into the plan (left out there as `no floor`, `no click or lead`), not into a better rest.
- About 760 blocks of packed mud of the plan's strips and columns are still there at 20 minutes. They are taken away one claim at a time; one pass along each lane is not written.
- Not run for these changes: `scripts/bot/test.sh` and `scripts/pc/validate.sh`. Two of them reach beyond the sweep: `decided` (the old builder too) and `pop_unsupported` (the Rust server).
