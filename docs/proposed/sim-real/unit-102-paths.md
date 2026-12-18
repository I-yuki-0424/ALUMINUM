# Unit 102-paths: why the mover says "no plan / no way", one closed cause per failed search

TASK-20261218-102, task t4 of plan 102 (branch `p102-paths`). Every failed search of the builder's mover now logs one `[path]` line with one cause from a closed list;
`scripts/sim/path_report.py` counts them per run. Two changes were made against causes c and b; c is **not** fixed where it mattered most (main storage, start seed 5).
Every figure below comes from the Rust server (msbench on the PC, simulated); counts of failed searches are the host's own log, not the judge. Each run repeats exactly
(`[det]`), so a run is one seed of one condition, not a sample: **no rate or difference below is a conclusion** (fewer than 5 seeds per condition; `scripts/eval/run.sh` was not run).

## 1. The causes and the log line

`rust/aipbot/src/build/mover/moves.rs` `path_cause` (l.2847) and `Mover::path_line` (l.2881) write, for each `goto` that ends with no plan:

```
[path] <bot> cause=<a-f> purpose=<walk|stroke|climb|down|supply|container> why=<nodes|time|no-more-cells> nodes=N from=x,y,z to=x,y,z temps=T carried=C
       border_unknown=B to_unknown=0|1 cell_goal=0|1 goal_fit=n/f/s|- [probe=<lifted limit>:way|none:...]
```

| cause | meaning | how it is decided |
|---|---|---|
| a | a cell of the target, or a cell at the edge of what the search reached, is in a chunk the bot has not loaded | `to_unknown`, or `no-more-cells` with `border_unknown > 0` |
| b | the search hit its node (or time) limit | `why=nodes\|time`, and goal cells near the target exist (below) |
| c | shut in: no way out of its pocket and no temporary block to build one | `no-more-cells` and `temps <= 0` |
| d | walled in by cells it may not break or build through (bedrock, done blueprint cells, protected cells, NO_TEMP) | `no-more-cells` with temps, or (after a limit) goal cells near the target with no room for a body |
| e | the goal cannot be met (outside the world, the target cell solid and not diggable, or no cell within 6 of the target meets the goal or can be stood in) | `to_y` outside -64..319, `goal_solid`, or `goal_fit=0/../..` or `n/f/0` |
| f | the mover's view disagrees with its body (it cannot find its own start) | `nodes <= 2` while on the ground |

The cases are pinned by the unit test `path_cause_is_closed_and_goal_fit_splits_the_limit` (moves.rs, `mod tests`).

`goal_fit=n/f/s` (committed with this page; only after a node or time limit): of the cells within `GOAL_R` = 6 of the target, n meet the goal, f of them have room for a
body, s of them can also be stood in (a floor, or a temporary block may go under). It changes only the log line and the cause letter, not what the bot does: the runs
`pbc1y` and `pbd1y` (tree e5bda330 = d70a0b44 + this diagnostic) end with the same MSBENCH line (wall time and speed aside) and the same last `[det]` hash as `pac1`
(`6ea4f5d28853ee15`) and `pad1` (`48f9d48ea31465f6`), which ran without it.

`PATH_PROBE=1` searches once more with each limit lifted in turn (nodes 400,000; 64 temporary blocks; NO_TEMP off) and appends the first that finds a way (`probe=nodes400k:way`)
or `none`. It is a diagnostic that costs time, so it is off by default.

## 2. The runs and their trees

The msbench-pc folders end in the hash of the tree that ran (msbench snapshots the working tree), not in a commit. Mapped with `git rev-parse <commit>^{tree}`:

| tree (folder suffix) | commit | state |
|---|---|---|
| f5a0aa9461e5 | acb6a4f1 | `[path]` line only, no fix (before) |
| 47fa3dc591b8 | dcc4b04e | the same + path_report.py (before) |
| 6ab8d41ac9ea | e695ea58 | the changes against c and b |
| 49dfa70151ae | be131b0b | the same + main-stage merge 3ba30754 |
| bf07a878ea83 | 0233d87e | as be131b0b + aipcore.wasm rebuilt (JS only) |
| 9dca97a180e3 | none (a working tree, 21:43) | an early form of `goal_fit` (it printed one number); base not recorded |
| e5bda33080aa | d70a0b44 + the `goal_fit` diagnostic, before the unit test and the merge of main-stage 1bca07ab | |

The trace-only runs reproduce the before figures exactly: `p102c` mv_noplan 104 = eval-101 c-sweep hill 104, `p102d1` 100 = eval-101 d-old seed 1 100.
Runs of trees f5a0aa94 and 47fa3dc5 with the main storage (`p102s5`, `p102s5p`, `p102s3`, the first `p102d1`) brought no host log back; they are not counted.

## 3. Failed searches per cause and run, before and after

**Before** = eval-101-sim (commit bc1a8377, no `[path]` line): `mv_noplan` from the MSBENCH line, and `path_report.py --legacy` splitting the callers' `no plan (` messages
by their text (b = nodes/time; c = no more cells with 0 temps; `d|a` = no more cells with temps, which the text cannot split). **After** = the run's own `mv_noplan` (like for
like with the before column) and its `[path]` lines (failed searches: a goto with two tries can fail twice for one message).

| condition (plan line) | seed | before: mv_noplan | before: legacy split | traced run (tree) | mv_noplan | a | b | c | d | e | f | `[path]` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| b-sweep (main storage, 12 bots, 30 min) | start 5 | 27,512 | b 329, c 26,479, d\|a 1 | pab5 (49dfa701) | **48,156** | 0 | 99 | **48,101** | 1 | 0 | 0 | 48,201 |
| b-sweep | start 3 | 8,971 | b 8,218, d\|a 541 | pab3 (bf07a878) | 51 | 0 | 50 | 0 | 2 | 2 | 0 | 54 |
| c-sweep (natural, 4 bots, 60 min) | hill 1910909542698516191 | 104 | b 61 | p102c (f5a0aa94, no change) | 104 | 0 | 112 | 0 | 0 | 0 | 0 | 112 |
| c-sweep | desert 1138 | 303 | b 295, d\|a 1 | pac1 (bf07a878) | 140 | 0 | 142 | 0 | 0 | 0 | 0 | 142 |
| c-sweep | desert 1138 | | | pbc1x (9dca97a1, early goal_fit) | 140 | 0 | 132 | 0 | 0 | 10 | 0 | 142 |
| c-sweep | desert 1138 | | | pbc1y (e5bda330, goal_fit) | 140 | 0 | 130 | 0 | 0 | 12 | 0 | 142 |
| c-sweep | forest 8573729881198107154 | 174 | b 162, d\|a 30 | pac8 (bf07a878) | 64 | 0 | 67 | 0 | 2 | 0 | 0 | 69 |
| d-old (CI-build, 8 bots, 30 min) | start 1 | 100 | b 94, d\|a 6 | p102d1 (47fa3dc5, no change) | 100 | 0 | 94 | 0 | 2 | 2 | 7 | 105 |
| d-old | start 1 | | | p102da (6ab8d41a) | 69 | 0 | 71 | 0 | 1 | 0 | 1 | 73 |
| d-old | start 1 | | | pad1 (bf07a878) | 64 | 0 | 65 | 0 | 0 | 2 | 0 | 67 |
| d-old | start 1 | | | pbd1x (9dca97a1, early goal_fit) | 64 | 0 | 36 | 0 | 0 | 31 | 0 | 67 |
| d-old | start 1 | | | pbd1y (e5bda330, goal_fit) | 64 | 0 | 31 | 0 | 5 | 31 | 0 | 67 |
| d-sweep, region rdae8, 8 min | start 1 | (69, whole site, 30 min) | | pdt1 = pdt2 (bf07a878) | 5 | 0 | 8 | 0 | 0 | 0 | 0 | 8 |

Reading the table:

- **Seed 5 of the main storage is not fixed; it got worse** (mv_noplan 27,512 before, 48,156 after). The same one bot (Bd0a) is shut in: 48,101 of the 48,201 failures,
  all from 205,-16,166 with `temps=0 carried=0`. It climbed from the ground (its stroke search at log line 1693 shows `carried=159`), ran stroke 2 of its lane at y -16
  (44 above the ground, x 205) to its end (`Done at 166`), and from then on every search (the way down, the next supply trip) finds 62 cells and no way
  (`no plan (no more cells, 62 cells ...; 0 null; ...)`). The probe finds a way with 64 temporary blocks (`temps64:way:43`). The log does not say which placements used
  the 159 blocks between the climb and the end of the stroke. The change against c (`Mover::walk_temps`, below) holds blocks back for walks and climbs only, so nothing
  holds them back during a stroke. Why the count rose from 27,512 to 48,156 was not looked into.
- **Seed 3 of the main storage** fell from 8,971 to 51. Before, 8,751 of the 8,759 messages were one bot (Bd0c) at y -19, failing at the node limit to reach a chest at
  the site's corner (`[kit] Bd0c: a chest read again: not reached: no plan (nodes, 40001 cells from 220,-19,173 ...; 22 packed_mud ...)`). The greedy second search is **not**
  what removed them: in pab3 it found a way once (`[path-retry] ... way=1`: 1 of 53). The run differs from before in the 128 climbing blocks, `walk_temps` and the main-stage
  commits since bc1a8377; these runs cannot tell which of them did it.
- Natural ground and the CI-build: no chunk failures (a = 0) and no shut-in bot (c = 0). Fewer failures after than before (303 to 140, 174 to 64, 100 to 64), one seed each.
- With `goal_fit`, part of what looked like b is e: the same desert run has 12 e of 142, the CI-build 31 e of 67. Every one of them has `probe=nodes400k:none`: ten times the
  node limit finds no way either, which agrees with a goal no cell can meet.

## 4. What the two changes did

- **Against c: walks keep their way down** (e695ea58). `Mover::walk_temps` (moves.rs l.475): with `ground_y` set (the sweep builder sets it to the site's floor,
  sweep/drive.rs l.1035) a walk or a climb to a cell high up plans with the temporary blocks carried minus the height of that cell over the ground, so it arrives with enough
  to come down (sweep/exec.rs l.1142). The sweep carries 128 climbing blocks instead of 64 (`CLIMB`, sweep/drive.rs l.57). Seen: c is 0 in every after-run except main
  storage seed 5, where a stroke, which the change does not cover, used the blocks.
- **Against b: a greedier second search** (e695ea58). When `goto` stops at its node limit it searches once more with the estimate weighted 4x (`PlanOpts::weight`, aipcore
  `Params::weight`, 1 = as before; `BUILD_GREEDY=0` turns it off), logged as `[path-retry] ... way=0|1`. Seen: it rarely finds a way: way=1 in 1 of 53 (pab3), 1 of 108
  (pab5), 3 of 161 (pac1), 0 of 81 (pad1). It costs one more search per failure and helps little; keep it only if a later run shows a use.

## 5. What remains

| cause | where | count in the after-runs | a pathfinder fault? |
|---|---|---|---|
| c | main storage seed 5, Bd0a after stroke 2 at y -16 | 48,101 | no: the builder lets a stroke use the blocks of the way down, and `Sweep::down` (sweep/drive.rs l.2329-2396) has no fallback (dig out, wait for a giver, a survivable drop). Fix there: hold `height over ground` blocks back during a stroke as `walk_temps` does for walks, or give `down` a fallback |
| b with `probe=nodes400k:way` | strokes and walks | pab5 20, pab3 10, pac1 7, pbc1y 7 | yes: a way exists and the search does not find it within 40,000 nodes, weighted or not. Next: a search box around from and to, or a lane-aware estimate |
| b with `probe=nodes400k:none` | every condition | pab5 32, pab3 38, pac1 57, pac8 48, pad1 60, pbd1y 26 | not known: ten times the limit finds no way; some may be e or d that the 6-cell `goal_fit` window does not see. Not shown to be a fault |
| e, pool hand-over | `pool::near` (build/pool.rs l.468), searched with a 15,000 node limit at pool.rs l.1031-1041: the asker wants a cell 2 to 3.1 from the giver with a free line and a floor on both cells; a giver in a pillar or a tunnel has none. The caller falls back (`it waits for <giver> to come`, pool.rs l.1053) | pbd1y 24 of the e/supply (`nodes=15001 cell_goal=0`), pbc1y 10 | no: the goal is impossible where it is set; it should be checked before searching |
| e, chest stance | supply.rs l.662-669 (stances next to a chest, 5,000 nodes): `nodes=5001 cell_goal=1`, one cell down from the bot, `temps=0` | pbd1x 1 | no |
| e, claim stance | `no way to <stance>` (build/drive/work.rs l.220 goto with 30,000 / 80,000 nodes; message l.311), goal `solid/free over ...`: the stance's feet cell is solid | pbd1y 7 walk, pad1 2, p102d1 2 | no: correct at the stance choice |
| e, climb | pab3: climb to 30,-60,189, outside the site | pab3 2 | no |
| d | walks, `down` and supply walled in by NO_TEMP cells (the probe finds a way with NO_TEMP off) or with no room for a body near the goal | 0 to 5 per run | no: cells the bot may not build in |
| f | the view disagrees with the body at the CI-build's containers | 7 before, 0 to 1 after | no |

Done-when criterion: every failed search in the traced runs has one cause (`--fail-on-unexplained` exits 0 on all eleven runs with a host log). But `no plan` to a placeable
blueprint cell is **not** 0: the strokes and walks of seed 5 (shut in, a builder fault, the largest count) and the 37 b searches with a way the search missed (pab5, pab3, pac1;
a pathfinder fault) remain.

## 6. Answer to the owner: chunk border, shut in, walled in, or something else?

- **Chunk border (a): 0** in every traced run (11 runs, natural ground included). The pathfinder does not fail because of unloaded chunks.
- **Shut in (c):** one bot of the main storage at start seed 5 used its last block on a stroke 44 blocks up: 48,101 failed searches, more than all other causes together.
  It was 26,479 of 27,512 before and is not fixed: the change keeps blocks for the way down on walks and climbs, not on strokes.
- **Sandwiched between blocks it may not break (d): 0 to 5 per run.** Not a real cause of the counts.
- **Something else:** the node limit (b) is most of what remains everywhere else (31 to 142 per run on whole sites). Of 272 probed, 37 (about one in seven) had a way the search missed;
  the rest find no way at ten times the limit. Impossible goals (e), set by the pool hand-over and by stances inside blocks, are 2 to 31 per run.

## 7. Check

`python3 scripts/sim/path_report.py --fail-on-unexplained /mnt/data/forgeaip-play/t26/out/msbench-pc/1218-195650-b12-pab5-49dfa70151ae` (main storage seed 5, the newest
seed-5 run with the changes): exit **0** ("every failed search has a cause"). The same on the newest after-runs `1218-221335-b4-pbc1y-e5bda33080aa` and
`1218-221335-b8-pbd1y-e5bda33080aa` (this branch's Rust before the unit test and the merge): exit 0.

No new seed-5 run was started for this page: the PC's shared budget was full (35,840 of 35,995 MB held) when it was written. The pab5 tree differs from this branch in
aipcore.wasm (JS only), path_report.py, the `goal_fit` diagnostic (no behaviour change, section 1), the `path_cause` unit test and the merge of main-stage 1bca07ab
(t5's scripts and docs: msbench.sh, build_t.js, plans, baseline; no Rust).
