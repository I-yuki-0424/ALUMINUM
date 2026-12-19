# Unit 102-finish: why small builds do not end `finished` (TASK-20261218-102, t6b, F1)

This page lists what holds every open build task at the end of a CI-build run, the fixes tried, and their measured effect. No CI-build run ends `finished` yet.

## Summary

- **No run ends `finished`** on CI-build (8 bots, 90 game minutes), with either builder. The done criterion "3 of 5 runs per builder `finished`" is **not met**. The blockers that remain are named below.
- **The two builders fail in different ways.**
  - The old builder is still placing at minute 90. It placed 1,514 blocks at minute 50 and 1,802 at minute 90 on seed 1, with only 238 bot-s idle. It is slow, not stuck. Its 445 extra cells are temporary blocks (`air <- packed_mud`) that are never taken away. At minute 69, 657 untemp tasks wait under other temporary blocks.
  - The sweep builder stands idle from about minute 55 (idle 9,366 bot-s on seed 1). It still holds strokes until time is up, so its end (`far_temps`, the wide untemp pass) never comes. The temporary blocks more than 24 blocks from an idle bot are never tried.
- **New tool:** `BUILD_OPEN_MIN=N` (commit e8bec172) writes an `[open]` report every N game minutes from an idle bot. The report gives the counts by class and one line per open task. **It is read-only:** with `BUILD_OPEN_MIN=10` the `[det]` hash is identical to the run without it (sweep seed 1 `46684463146918fc`, old seed 1 `842a2d39ea4f6d96`).
- **Fixes on this branch:**
  - 9f73c875 changed the quiet rule of `exhausted()`. It has **no effect**: the `[det]` hash is the same as without it. It was **reverted**.
  - cacbf09b + b580cbfe: an idle bot takes temporary blocks up to 200 blocks away. It is **off by default** (`BUILD_FAR_UNTEMP=1`) because it is **not measured**: in 2.5 hours no PC bench slot came free.

## The 1873/62 run (1219-061435-b8-f1s1, tree cf38ba432ba7)

The earlier attempt's best run did not come from a lost fix.

- **What differed in the tree:** it differs from the measured tree 354d5f2491ef only in the `[open]` report's default (15 min there, off later).
- **What differed in the settings:** it ran with checkpoints on (`CKPT` unset) and `CI_MEM=3g`.
- **Other runs:** the runs with `CKPT=0` give `[det] 46684463146918fc`, whether the report is on (h1s) or off (b0s1, a1s1). The f1s1 run gives `aaf7a355b86f5fd9`.
- **Conclusion:** the setting is what differs, not the code. It is one seed, so it is no evidence of anything, and there is nothing to restore.

## Open tasks at the end of the run, by blocker (before)

### CI-build, sweep, seed 1

Run `1219-081105-b8-h1s-6b7b39b12425`. This is the last `[open]` report, at game minute 86: 132 tasks.

| class | tasks | cause |
|---|---|---|
| untemp: under another temporary block | 64 | Bodies of temporary columns, taken top-down. The blocker is each column's top (next row). |
| untemp: ready, not claimed | 12 | Tops 40-50 blocks above the idle bots on the ground. The claim takes untemps only within 24 blocks. The wide pass (200) needs `far_temps`, which the sweep sets only when all its strokes have run. The `[temps]` table at the end shows 61 of 98 left temporaries "not tried yet" (39 orphaned by a died owner, 14 orphaned with their strokes done, 8 released). |
| place / clear parked: out of stock: rail | 14 | The rails' bill rose from 16 to 28 ("to place 28"). Rails were placed and then lost (popped or cleared) while the supply had 17. Builder fault (rails lost), not stock. |
| place rail: waits for its group's step | 11 | Powered rails of the same rail groups. They wait for the rails out of stock above. |
| no task, parked: no stance | 9 | Cells 30-50 up (e.g. 44,-15,2; 45,-12,2; 31..36,-20,12). Parked after `MAX_FAILS` with no standing cell. Revived at most `REVIVE_MAX` times. |
| place ready, in no bot's area, no bot at its height | 8 | Blueprint cells at y 257-258 (6 scaffolding, 2 oak_fence_gate), 317 blocks above the site. They are in no tour area, and the tour rule (help outside the area only within `TOUR_HELP_DY` = 6) keeps every bot away. They are wrong in every run of both builders (`wrongBy` scaffolding 6). |
| out of stock: crying_obsidian, oak_leaves, anvil | 3 | Stock. |
| no stance, cooling, waits for a parked cell, observers | 11 | Single cells. |

### CI-build, old builder, seed 1

Run `1219-081127-b8-h1o-6b7b39b12425`. This is the last `[open]` report, at minute 69, because the old builder is rarely idle: 865 tasks.

| class | tasks |
|---|---|
| untemp: under another temporary block | 657 |
| place: machine power source waits for its machine | 39 |
| place rail: waits for its group's step | 36 |
| place ready, in an area with a bot (being worked through) | 30 |
| place: observer waits for the cell it watches | 28 |
| place above the window | 24 |
| no task, parked: no stance | 11 |
| no task, parked: out of stock packed_ice | 7 |
| untemp no bot within 24 / ready / cooling | 13 |
| other | 10 |

### Largest class

The largest class in both builders is the **temporary blocks that stay**: the extra cells `air <- packed_mud`. The counts are 94 on sweep seed 1 and 445 on old seed 1.

- For the sweep builder, the cause is idle bots that never go for them (the 24-block rule).
- For the old builder, the cause is time: it places until minute 90 and takes temporary columns down one cell at a time, top first.

## Fixes

| commit | change | measured | decision |
|---|---|---|---|
| e8bec172 | `[open]` report (`BUILD_OPEN_MIN`, off by default) | read-only: `[det]` equal with and without it (h1s = b0s1 = a1s1; h1o = a1o1) | kept (diagnostics) |
| 9f73c875 | `exhausted()`: untemp claims and untemp successes no longer keep the place stage open | sweep seed 1: `[det]` 46684463146918fc before (b0s1) and after (a1s1), 1814/188 both. The quiet rule was never reached: 0 "no progress for" lines. In the sweep, every `work()` turn resets `ok_at` (sweep/drive.rs), and `exhausted()` runs only when `sw.turn` returns false. | **reverted** (dc6d0713) |
| cacbf09b, b580cbfe | `far_untemps`: a bot with nothing ready (after the tour filter, before revive) takes offered, ready untemps up to 200 blocks away (`BUILD_FAR_UNTEMP=1`) | **not measured**: the benches u1s, u1o (1219-095747, 1219-095819) waited 60 and then 90 min for a PC slot and never ran | kept **off by default** |

The fix tried in eval-102 (F2, "help elsewhere after 60 s", c9d34b38) was not retried. See docs/results/eval-102-sim.md.

## End states, CI-build seeds (right / wrong cells; state time_up in all)

- Right is `right_server`.
- Wrong is the server judge's `RESULT wrong`: unbuilt + misplaced + extra. It is the figure eval-102-sim uses.

"Before" means the code without this unit's fixes. These figures are identical to eval-102-sim, which is the same `[det]`.

| builder | seed | before | after (this branch, defaults) | after with `BUILD_FAR_UNTEMP=1` |
|---|---|---|---|---|
| sweep | 1 | 1814/188 (a1s1, b0s1, h1s) | = before (no behaviour change by default) | not run |
| sweep | 2 | 1826/149 (a2s) | = before | not run |
| sweep | 3 | 1764/307 (a3s) | = before | not run |
| old | 1 | 1775/578 (a1o1, h1o) | = before | not run |
| old | 2 | 1734/607 (a2o) | = before | not run |
| old | 3 | 1704/333 (eval-102-sim) | = before | not run |

Run folders are under `/mnt/data/forgeaip-play/t26/out/msbench-pc/`: `1219-072810-b8-a1s1-…`, `1219-072723-b8-b0s1-…`, `1219-081105-b8-h1s-…`, `1219-075402-b8-a2s-…`, `1219-075452-b8-a3s-…`, `1219-072855-b8-a1o1-…`, `1219-081127-b8-h1o-…`, `1219-075542-b8-a2o-…`.

## Why no run ends `finished`: the blockers that remain

1. **Temporary blocks left** (largest).
   - Sweep: idle bots never take temporaries more than 24 blocks away until the sweep has run all its strokes. That happens after time-up. `BUILD_FAR_UNTEMP=1` is the candidate fix, to be measured.
   - Old: the builder still places at minute 90, and the columns come down one cell at a time.
   - This is a builder fault.
2. **Rails out of stock.** Rails are placed and then lost (the bill goes from 16 to 28 against a supply of 17). The powered rails of their groups wait behind them. This is a builder fault. Next step: find where the rails go (`[materials]` "unaccounted").
3. **Cells 317 blocks up (y 257-258).** They are in no tour area, and the tour rule keeps every bot away. Building them needs a 317-block climb, which is out of reach in 90 minutes. They are a blueprint property, not something to fix in the claim.
4. **Parked "no stance" cells** (9-11 per run), 30-50 blocks up next to machines. This is limit L1 of unit-102-limits.md.
5. **Stock:** crying_obsidian, oak_leaves, anvil, packed_ice. These are supply, not the builder.

## Next

- Measure `BUILD_FAR_UNTEMP=1` on d seeds 1-5 for both builders (the same `BENCH_ENV` plus the flag). Keep it, and make it the default, only if wrong cells fall on the same seeds.
- Rails: trace the 11 lost rails per run.
