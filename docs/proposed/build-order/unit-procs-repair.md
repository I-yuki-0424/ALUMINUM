# Procedure registry and destroy-and-redo analysis (unit P3, TASK-20261212-097)

Hard cells get placement procedures that a micro-simulator has checked, kept in a registry. A cell the executor finds wrong gets the
smallest set of cells to break and the steps to redo them, also checked on the micro-simulator.
Owner's design (2026-12-12 evening): "generate detailed placement procedures for each assigned area ... each decision verified by the fastest
local simulator ... the corrected version is registered. If the result turns out to be wrong ... analyse which part should be destroyed and
redone." Code: `rust/aipbot/src/build/sequence/procs.rs`, `rust/aipbot/src/build/sequence/repair.rs`; registry `rust/aipbot/data/procs.txt`.

## Shared files touched

`rust/aipbot/src/build/sequence/mod.rs` only: `pub mod procs;` and `pub mod repair;` after `pub mod plan;`, and two match arms in `main`
(`Some("procs") => procs::main(..)`, `Some("repair") => repair::main(..)`). The new modules read `dry::Dry`, `edges::{Model, click_mask,
attached_to, needs_under}`, `rails::{is_rail, links}`, `planfile::read` and `mod.rs`'s private helpers (`opt`, `num`, `make`, `read_bp`) without
changing them.

## Procedures (`procs.rs`)

- **Hard cells:** rails that are not a plain straight track (curves, slopes, a rail beside a rail of another track), observers, pistons,
  hoppers not facing down, repeaters and comparators, waterlogged blocks.
- **Pattern:** the wanted states of the 3x3x3 box around a hard cell (at most 12 cells, the nearest first). It also holds:
  - piston heads and flowing water, marked `free`;
  - the ground when it touches the box;
  - **anchors**: blueprint cells outside the box that the pattern stands or hangs on. These are the cells under the bottom layer, the
    block an attached cell hangs on, the sides and top of a cell with nothing under it, and the allowed click faces of a cell that has
    none inside the box. Anchors stand before the pattern and must not change.
- **Key:** the least of the 8 horizontal symmetries (4 turns times a mirror), using `blueprint::rotate_props` / `mirror_props`. Steps are
  stored in that canonical frame and mapped back on lookup.
- **Micro-simulator (`Micro`):** the Rust server's block-update logic through `dry::Dry`.
  - One server costs about 10 ms to create and a tick about 13-30 µs. So one world (8x8 chunks) is cut into 192 slots of 24 cells (4x4
    columns times 12 layers). Each check takes a fresh slot. A grounded pattern above the first layer gets an 11x11 stone floor.
  - Context and anchor cells are set without updates, in the state the plan leaves them in (`place_spec`: a piston retracted, an
    observer unpowered, a waterlogged block dry). They are judged against their wanted state.
  - Each step is `setblock` plus ticks until two quiet ticks (at least 2). The end is `finish` (at least 10 ticks).
  - A placement needs a click face: one allowed by `click_mask` whose neighbour is a block (ground, anchor, placed cell). A stored face is
    required as given. A placement into an occupied cell is refused.
  - **Judge:** every target and context cell holds its decided state. Every other cell the steps changed in the slot ends as air
    (temporaries removed, nothing pushed, popped or spilled), except fluids running off a case that holds fluids.
  - After a check, dropped items and lit TNT are killed and the slot is wiped to air without updates. A slow clock passes the quiet test,
    and without the wipe it would keep every later step ticking to its limit.
  - `order_procs_slot_world_gives_the_fresh_world_outcomes` compares the slot world with a fresh world per check: 42 candidates, equal
    outcomes.
- **Search (bounded, breadth first):**
  - Level 0, in this order:
    - the click-greedy order. Cells are taken in base order, the first one that has something to click on goes next. When none has, the
      first gets a temporary block on an allowed free face. Temporaries come off at the end, or right after their cell.
    - the base order: by height, plain blocks first, the hard cell last.
    - the hard cell at every position.
    - every order of the reactive cells when there are at most 5.
    - every cell moved to the front or to the end.
    - for waterlogged blocks, buckets right after each block or all at the end.
  - Level 1: one temporary block or rail (`R`/`Q`) on the 6 nearest level-0 failures, ranked by fewest wrong cells, then by the latest step
    without a click.
  - Level 2: a second temporary on the 3 best level-1 candidates.
  - The first candidate that passes is registered. The budget defaults to 1500 checks per pattern (`--budget`).
- **Larger context (`--context`):**
  - Each instance is checked with the cells the static plan (`make`) places before it within `CTX = 2`. At most `CTX_SAMPLES = 8`
    different contexts per pattern; they run in parallel.
  - On a failure the search runs on the context case. If the procedure found there also makes the bare pattern, it **replaces** the entry
    (`ctx 1`).
  - Otherwise it is registered as a **context variant** (`x` lines, key = pattern plus context), and the generic entry stays.
  - `Registry::lookup_ctx` gives the variant when that context stands.
- **Learning hook:** every candidate tried is logged as one line:
  `C <key> <kind> <features> <level> <outcome> <steps> <micros>`. The features are order kind, temporary kind and direction, where it goes
  on and off. `Stats::from_log` turns a log into success counts per (kind, feature). Within a level, candidates are ordered by the
  Laplace-smoothed mean rate of their features. The PC can train a ranking policy on the same log; no trainer is built.

Registry file (`AIPPROCS 1`, full spec at the top of `procs.rs`): `pattern <kind> ground <dy|-> cells <n> checks <c> ctx <0|1>`, then
`c` (target cells), `a` (anchors), `x` (context of a variant) and `s <K> <dx> <dy> <dz> <face>` (steps), then `end`. `procs::builtin()`
reads the copy compiled in. `aipbot sequence procs BP [--registry R --write] [--log L] [--budget N] [--threads N] [--context]`: `--write`
needs `--registry`.

## Destroy and redo (`repair.rs`)

- **Input:** the plan file, the blueprint (the wanted states) and the executor's dump:

  ```text
  AIPWORLD 1
  done <area> <i>
  cell <x> <y> <z> <state>
  end
  ```

  `done` lines are optional; without them the whole area counts as built. Each `cell` line gives a state that differs from the plan.
- **Break sets**, tried from smallest to largest:
  1. the wrong cells;
  2. plus their dependents: what stands on them (`needs_under`), hangs on them (`attached_to`), continues their rail, or watches them;
  3. the transitive closure of 2;
  4. plus every cell within 1 that the plan placed after them;
  5. plus every cell within 1.

  Sets over 24 cells or a span of 8 are reported as too large for the micro world.
- **Break order:** power sources first (redstone block, torches, levers, observers, wire, buttons, plates), then from the top down, and
  what hangs on a cell before the cell. A break of a cell that is already air does nothing.
- **Check:** the micro world holds every standing or reported cell within 2 of the set, in its actual state. The breaks run as a prefix;
  then the procedure search finds the redo steps (temporaries and click faces included). Every cell of that world must end in its wanted
  state. At most 400 checks per set.
- **Library:** `repair::analyse(micro, model, standing, after, actual, stats, budget)` and `repair::analyse_plan(micro, model, plan, dump, ..)`.
- **CLI:** `aipbot sequence repair --plan P --world DUMP --bp BLUEPRINT [--budget N]`. `--bp` is required because the plan file holds no
  states. It prints `REPAIR wrong= break= redo= verified= checks=`, then a `# wrong ... have ... want ...` line per wrong cell, the sets
  tried, the `X` breaks and the redo steps (planfile step letters and faces).

## Tests (`cargo test order_procs order_repair`)

| test | what it shows |
|---|---|
| `order_procs_canonical_form_is_the_same_under_rotation_and_mirror` | 8 symmetries give one key; step transforms invert |
| `order_procs_l_rail_corner_beside_a_parallel_track` | an L corner with a parallel track on its west: solved with a temporary rail (`R 0 0 2`, taken off at the end), 284-413 checks |
| `order_procs_art_corner_needs_a_temporary` | a corner with nothing to its east beside a track: two temporary rails, about 845 checks |
| `order_procs_observer_facing_a_cell_placed_later` | observer + watched stone + TNT behind: stone last fails (the TNT is lit); the procedure places the watched cell first |
| `order_procs_piston_that_would_push` | a piston driven by an observer: watched block last pushes the front block away (checked as a failure); solved |
| `order_procs_slot_world_gives_the_fresh_world_outcomes` | 42 logged candidates, the same outcome in a fresh world |
| `order_procs_a_context_failure_is_corrected_and_stays_generic` | contexts on and around the art corner's temporaries: Held, Kept and Variant outcomes; a variant is what `lookup_ctx` gives, it holds there and survives the file round trip |
| `order_procs_builtin_registry_entries_check_out` | all 213 procedures of `data/procs.txt` pass on the micro-simulator |
| `order_procs_checks_per_second` | 300 checks of a 4-cell rail case |
| `order_repair_a_rail_that_took_the_wrong_shape` | a corner that came out `north_south`: break it, place it again (1 check) |
| `order_repair_a_wrong_orientation_under_two_later_blocks` | a log with the wrong axis under sand under a rail. The log alone fails (the sand falls, the rail pops), so does log + sand; breaking the rail, the sand, the log (top down) works. The redo puts a temporary beside the log, because an x-axis log is clicked on a side |
| `order_repair_a_missing_cell_is_placed_again` | a popped rail: no break, place it again |
| `order_repair_dump_reads` | the dump format |

## Numbers (2026-12-12; VPS load average 20-30 from parallel units, so rates are low)

**Checks per second, one thread** (final code, LTO release build, `--test-threads 1`, host load about 25):

| case | checks/s |
|---|---|
| 4-cell rail case, 300 checks | 2,651 |
| art-corner search | 1,788 |
| L-corner search | 1,789 |
| slot world vs fresh world per check | 1,644 vs 36 |
| CI-build machine patterns, 10-12 cells + anchors, all 213 registered procedures | 344 |

Whole CI-build run on 10 threads (non-LTO build, load 20-25): 2,175 checks/s, 247 per thread. A typical machine-pattern check is 0.3-1.3 ms (35-90 ticks). The slow ones are
circuits that tick to the 24-tick step limit.

CI-build (`tests/fixtures/CI-build.litematic`), `--context --threads 10`, 158,520 checks, 73 s. The run is deterministic: two runs gave the
same registry.

| kind | instances | patterns | solved | unsolved | context failures (corrected / variant / left) |
|---|---|---|---|---|---|
| observer | 212 | 141 | 102 | 39 | 8 (1 / 1 / 6) |
| piston | 61 | 55 | 40 | 15 | 0 |
| hopper | 63 | 59 | 35 | 24 | 8 (0 / 8 / 0) |
| diode | 72 | 58 | 22 | 36 | 1 (0 / 1 / 0) |
| rail | 56 | 31 | 4 | 27 | 2 (2 / 0 / 0) |
| all | 464 | 344 | 203 | 141 | 19 (3 / 10 / 6) |

The registry after the run holds 213 procedures (203 + 10 variants); that is `data/procs.txt`. Most unsolved candidates fail at a click:
a cell whose only allowed face is an air cell taken by another cell of a tight machine, or a powered rail of a parallel track bending
into a neighbour.

Main storage (`/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic`, never in the repository): 109,074
hard cells, 3,246 patterns.

Run: `--context --budget 400 --threads 10`, 671,096 checks, 1,049 s (640 checks/s on 10 threads, 94 per thread at load about 28, next to an
LTO build). Registry, log and output are in `/mnt/data/forgeaip-play/msbuild/procs/` (`ms-reg.txt`, 1,889 procedures; `ms.log`;
`ms-run.txt`). They are not in the repository because they are fragments of the owner's design.

| kind | instances | patterns | solved | unsolved | context failures (corrected / variant / left) |
|---|---|---|---|---|---|
| observer | 43,676 | 1,254 | 816 | 438 | 169 (13 / 75 / 81) |
| hopper | 13,524 | 483 | 316 | 167 | 163 (0 / 148 / 15) |
| piston | 17,349 | 503 | 274 | 229 | 35 (5 / 13 / 17) |
| diode | 22,882 | 696 | 206 | 490 | 2 (0 / 0 / 2) |
| rail | 11,616 | 290 | 39 | 251 | 18 (12 / 0 / 6) |
| waterlogged | 27 | 12 | 4 | 8 | 0 |
| all | 109,074 | 3,238 | 1,655 (51 %) | 1,583 | 387 (30 / 236 / 121) |

Rails are the weak kind (13 % solved): parallel powered-rail tracks need more than two temporaries or the rest of the group. The 400-check
budget also cuts the search short.

The repair CLI on CI-build's plan (`sequence static --areas 8`):
- A dump with `10 8 8` missing gives break 1, redo `P 10 8 8 2`, verified, in 1 check.
- A dump with dirt at `8 110 6`, where floating scaffolding is wanted, is not verified. The wrong cell alone and with its dependents found
  no redo in 205 checks: the scaffolding's support column is cut at the micro world's edge. The closure (210 cells, the whole column) is
  reported too large.

## Not covered

- The procedures are not yet used by the planner or the executor. `static_order` (unit A) and `build/line` (unit C) can call
  `procs::Registry::lookup_ctx` / `procs::solve` and `repair::analyse`; nothing calls them yet.
- The micro world sees only the box and its anchors. A structure that needs more of the area to stand (scaffolding columns, long rail
  groups, clocks wider than 3) is judged wrong at the box edge. The context check (radius 2) and context variants partly cover it. A
  whole-area dry build of the procedures, which would correct entries against `verify::per_area`, is not done.
- Unsolved patterns are not retried with a larger budget or with 3+ temporaries.
- No trainer for the ranking policy (the log format is its input). The success-count ranking does not help yet. A CI-build rerun with
  the first run's log as `--log` solved the same 203 patterns in 166,689 checks, against 158,520 with an empty log.
- `P` writes the wanted state as `setblock` does. A state that only the neighbours or the look can give (an isolated curved rail, a chest
  half) may pass here even though a player could not place it that way.
- `lookup_ctx` matches only the exact context list that `context_case` builds, anchors included.
- The repair `after` relation crosses areas only coarsely: any two cells of different areas count as "after".
