# Unit es-harness: T26 tests stop early, seed sweeps stop at a decided count and resume

`TASK-20261213-097`, plan "Main storage in 5 h, early-stop and resumable test runs, mine_b to 24/30", task t1. Before this unit a T26 test always ran to its
`LIMIT_MIN`, even after its result was already settled: a failing mine_b line ran to 14,418 game s (240 min), while a passing one ends at 4,600-9,700 s. A
sweep always started again from nothing (`rm -rf "$OUT"`). Everything below is harness code (`scripts/t26`, `scripts/sim`). Nothing on the simulated path
reads wall time, and the bot body is unchanged.

## 1. Line level: a test ends once its verdict is decided (on by default, `EARLY=0` turns it off)

| Rule | Where | What ends the trial |
| :-- | :-- | :-- |
| (a) death | `T.command(..., { deaths })` (move_a, move_b, place_a), place_b's job loop | The first death the test already grades as a failure. The command is cancelled at once (`early: 'death'` in the trial detail); place_b pauses its job (state `died`). mine_a and mine_b do not grade deaths, so they do not use this rule. |
| (b) stall, commands | `T.command(..., { stall: true })` (move_a, move_b, mine_a, place_a) | Neither the command's own progress (`rec.cmd.progress`, any change) nor the bot's position (a move of more than one block) changed for `STALL_MIN` game minutes (default 30). The command is cancelled and the detail gets `early: 'stalled'`; the grade is the server's view of the world, as after a timeout. |
| (b) stall, place_b | its job loop | The job view's progress and the bot's position, as above (30). The job is paused and the state is `stalled`. |
| (b) stall, mine_b | its job loop | Default 45 min. Progress is any of: the ledger's counts change (`done`, `total`, `stuck`, `pending`, `finished`, `regionsDone`, so a new ledger after the end check counts; `leased` flips while a bot idles and does not count); a new low of the box cells still holding a block or fluid; a new low of the box's fluid cells alone (a lake fill turns water into blocks without changing the first count). The cell counts are read from the bot's chunks every 2 game minutes. The state is `stalled`, and the same wrap-up as `timeout` runs before grading. |

- **Game time only.** The stall clock is `T.clock.now()`: the host's game clock on the simulator, and the world-age clock on a real server.
  `scripts/sim/wallclock_lint.sh` checks Rust only, and this unit adds no Rust. It already fails on main, in Rust files of other units (`build/sequence/*.rs`,
  `litematica.rs`); that failure is not this unit's.
- **No new requests in the command poll.** It reads only the mirror (command state, bot position, death events). The one new request is mine_b's box read every
  2 game minutes. A host request runs while the game stands still (`scripts/sim/front/follow.js`, unit SIMDET), so it cannot change a line's `[det]`. The
  check below confirms this.
- **Code.** `T.EARLY`, `T.stallMin(default)` (the `STALL_MIN` env, `0` = no stall rule) and `T.stallWatch(min)` are in `scripts/t26/lib.js`.
  `scripts/sim/seed_probe.js` prints `early=` on its `[probe] done` line. `scripts/sim/sweep.py` classes add `early: stalled|death` and `step <item>: stalled`.

### Calibration (replayed over recorded logs before any live run)

**mine_b.** The replay uses the `[mine_b w0] N min {progress}` lines (every 2 game min) of `sweep-mtd-b` (30 lines, commit 3d3f1a45) and `sweep-mbl-b6` (r6,
PIT_TRACE). "Gap" is the longest time with no change of the ledger key (the cell counts were not logged, so they can only add progress events and shorten gaps).

| Lines | Longest gap without a ledger change |
| :-- | :-- |
| 23 passing lines of mtd-b | 0-22 min (22 = the end pass after `finished`: s002, s011) |
| mbl-b6 r6 (0 -> 61/62 units, still working at 195 min) | 39 min (min 0-41 with `done` 0; then lake fills, seen in its PIT_TRACE: water cells -> blocks, i.e. the fluid count) |
| 7 failing lines of mtd-b | final gaps 53-199 min (s010 64, s014 70, s015 55, s017 152, r6 199, t4 53 from 146, t6 109) |

A rule on `done` alone does not work: it stops mbl-b6 r6 at minute 41, and r6 still has to go from 0 to 61 units. `STALL_MIN` 45 lies above every line
that must not stop (39 at the most, before the fluid count is added) and below the final gaps of every failing line.

**Command tests.** A bot's server position from the `[probe]` lines (every 60 game s) while its command runs, in `sweep-mtd-mvmna` (60 move_a/mine_a lines)
and the `sweep-b2mbfall-*` sweeps:

| Trials | Longest time standing still (one block) while a command runs |
| :-- | :-- |
| move_a passing (97) | 9 min at the most (night shelter) |
| mine_a passing (120) | 5 min at the most |
| mine_a failing (12) | up to 88 min |

`STALL_MIN` 30 for commands is three times the longest still time of a passing trial. `rec.cmd.progress` is not in the logs: any change of it counts as
progress, which can only delay a stop. move_b (`LIMIT_MIN` 20), place_a (15) and place_b (30) are shorter than 30, so for them only the death rule matters.

## 2. Sweep level: `NEED` (opt-in)

`NEED="mine_b=24" scripts/sim/sweep.sh LABEL PLAN` (several: `mine_b=24,move_a=90`) checks after every finished line (`sweep.py need OUT SPEC`):

- **Reached:** every named test has k passing trials.
- **Unreachable:** some test cannot reach k any more. Its lines still to run are counted with the most trials a finished line of that test had, or 1 if none
  has finished.

When either holds, no further line is claimed, the sweep's running containers are killed by their exact names (the existing `cleanup`), and `summary.txt` ends
with `SWEEP-EARLY reached|unreachable ...` after the usual `SWEEP-OK|SWEEP-INCOMPLETE` line. The lines that were cut appear as `NO_RESULT`.

## 3. Resume: `RESUME=1`

`RESUME=1 scripts/sim/sweep.sh LABEL PLAN` works on the existing `OUT`:

- **Checks:** it refuses unless `OUT/plan.in` equals PLAN, the commit `REF` gives equals `OUT/sha`, and the plan expands to the same `lines.txt`.
- **Leftovers:** it kills the earlier run's leftover containers by name.
- **Lines run:** it claims in advance every line that has a `status` with `rc=` and a result JSON (`sweep.py done OUT`). Every other line runs from its start
  (`sweep_line.sh` empties its folder). Lines are deterministic, so a cut line rerun gives the line it would have been.
- **Output:** it rebuilds `summary.txt` over all lines. `wall_s` adds the runs up.

## 4. Check

**Comparable commit.** This branch is based on origin/main, which also contains the K1 keep-access mover change (rust `build/mover/moves.rs`). The reference
sweep `sweep-mtd-b` ran on 3d3f1a45 (stage-mineb-toodeep), which does not have it. For `[det]` to compare at all, the check ref `stage-es-harness` is
3d3f1a45 plus this unit's harness commits, cherry-picked (275464da; the later commits change only seed_probe.js, sweep.sh/.py and `T.command`'s opt-in, none of them on mine_b's path). The PR branch carries the same harness diff on main.

`REF=origin/stage-es-harness SWEEP_PC=0 JOBS=6 LINE_MEM=5g CAP=45 scripts/sim/sweep.sh es-check .../sweep-mtd-b/plan.in` gave the following
(`$AIP_DATA/t26/out/sweep-es-check/summary.txt`, 2026-12-13; VPS slots cut to 5 for memory):

- **Pass rate:** 23/30, the same 23 passing lines as sweep-mtd-b.
- **`[det]`, 21 of the 23 passing lines:** the final hash and the game seconds are identical.
- **`[det]`, s000 and s002:** 21 of the 23 final hashes are identical; these two are not. Every periodic `[det] t=` hash is identical (57 and 65 lines). Only the final hash differs, at the stop tail:
  `[det] a request during a grant at ... ms: Stop`. The service's stop request arrives while a grant runs, so the last few ticks depend on timing. The cause
  is not this unit: mtd-b's s002 itself logs that line, two runs of this branch gave two different final hashes for s000 (59b968aa, 83c7d810), and sweeps of ten earlier commits without this unit (mtd-c, mbw-fix1..3, mbl-final, mfix1/2, mbase-918e ...) log the same race on s000.
- **The 7 failing lines:** together 79,024 game s against 100,933 in mtd-b (78 %). On the passing lines, the longest time without progress on the new
  measure was 17 min (s002, s019; the `idle` field of the progress line), against STALL_MIN 45.

| Failing line | mtd-b game s | es-check game s | How it ended |
| :-- | --: | --: | :-- |
| mine_b-s010 | 14,418 | 13,264 | stalled (min 219) |
| mine_b-s014 | 14,418 | 12,822 | stalled (min 213) |
| mine_b-s015 | 14,425 | 13,686 | stalled (min 228) |
| mine_b-s017 | 14,418 | 7,998 | stalled (min 131) |
| real-mnb-r6 | 14,418 | 5,958 | stalled (min 98) |
| real-mnb-t4 | 14,418 | 14,418 | timeout: its rescue loop keeps changing the ledger (stuck/pending) |
| real-mnb-t6 | 14,418 | 10,878 | stalled (min 180) |

The saving is modest. Late in a failing run the bot keeps reaching new lows of the box cells and new `stuck` counts. A rule on the ledger alone would stop the
lines sooner, but it would also stop lines that are still working (mbl-b6 r6, section 1).

**Resume.** The same plan cut to 8 lines (s001, s005, s010, s014, s017, q5, t5, t6; `sweep-es-resume`). The sweep was killed (SIGTERM) after 2 lines had
results: 4 lines were killed (rc=137, no result) and 2 had not started. Its own trap killed the containers. Then
`RESUME=1 ... scripts/sim/sweep.sh es-resume plan` logged `RESUME=1: 2 of 8 lines already have a result, 6 to run` and ended `SWEEP-OK results=8`. For all
8 lines, its table has the same passed, game s and `[det]` as es-check.

**NEED.** `NEED=mine_b=1` on three lines (q5, t5, s017; `sweep-es-need`, VPS load 58 at the time). When t5 passed, sweep.log logged
`NEED mine_b=1: reached mine_b=1: 1 passed of 1 trials, 2 lines not run: no further line, the running ones are killed`, and the other two containers
ended the same second. The run's final steps (the summary with `SWEEP-EARLY`) then failed with a bash syntax error: sweep.sh had been edited while the run was
reading it. The script as committed passes `bash -n`. Offline on sweep-mtd-b, `sweep.py need` gives `unreachable ... 23 passed of 30 trials` for
`mine_b=24` and `reached` for `mine_b=23`. A test stays undecided until one of its lines has a result, because only then is its number of trials per line
known (move_a has 4). A refused `RESUME=1` (another commit, another plan) now leaves OUT as it was.

**Opt-in for commands.** The stall rule of `T.command` runs only for callers that pass `stall: true` (move_a, move_b, mine_a, place_a). The other
scripts that call `T.command` (swarm, probes, `scripts/native/*`) are unchanged. `scripts/sim/seed_probe.js` passes the options through, so the death
rule also works in sweeps.
