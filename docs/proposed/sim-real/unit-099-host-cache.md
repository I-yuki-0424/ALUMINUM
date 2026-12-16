# Unit 099-host-cache: the builder's stance search caches its answers per claim (identical outputs, TASK-20261214-099 t7, 2026-12-15)

The builder's per-claim stance search (`claimSeeds`) asked the same cells again and again and rebuilt a world reader for every question; this unit caches those answers for the life of one claim's view and removes repeated copies, with every output unchanged.

## The changes

All are in the stance search and the code it calls. Each keeps the same answers in the same order.

1. **One world reader per claim view** (`build/drive/jobbot.rs`, `SharedW` / `RefW`). Before, every `kind` / `stands` / `placeable` question of a view made a fresh `bot_world(bot)` (a new snapshot, so the first read of each column fetched and copied its sections again), and the rules made a second one. Now the view holds one reader for its whole life. The world does not change while a claim runs: no packet is read inside it, and the bot's overlay is only borrowed.
2. **Answers per cell for the view's life** (`SView::kind`, `stands`, `placeable`: `FxMap<u64, _>` keyed by `aipcore::fx::cell`). Stations of one seed share columns, so the same cells come up many times. An answer depends only on what the view borrows: the job's, bot's and mover's facts, the one reader and one `now`. None of these changes while the view lives.
3. **`temp_cost` and `touches_shape` without String copies** (`build/facts.rs`). `touches_shape_by` reads per-cell flags from `shape_flags`: `SHAPE_WIRE` and `SHAPE_CONNECTS`. Before, it copied each neighbour's name into a `String`. `touches_shape` keeps its old signature.
4. **`own_block_item_ref`** (`build/facts.rs`). This is `own_block_item` without copying the item name. It also replaces `decided_props(..).is_empty()` with `!props.any(decided)`, which tests the same thing without collecting. The rule `BUILD_BLOCK` and claim's "own column below" loop use it.
5. **Claim and tour bookkeeping** (`build/job/claim.rs`, `build/job/tour.rs`):
   - The bot's name is made into a map key once per call, not once per station.
   - The station loop copies the reject counts only for an access-column cell, the one case where `judge` reads the copy.
   - `tour_left` first tries the area of the last hit when the areas are pairwise disjoint. With disjoint areas, the first area that holds a cell is the only one, so the sums are the same.

The earlier attempt's temporary profiling spans inside `claimSeeds` (`seedStations` and others in `aipcore/src/prof.rs`) were removed. This keeps the `[prof]` line the same as on main, so the spans can be compared directly.

## Identity

The settings were the same for every run:
- `MS_LITEMATIC=.../mainstorage-Original-ver1.litematic`
- `BOTS=12 GAME_MIN=12 CAP=40 EARLY=0 BENCH_ENV="SIM_PROF=1"`
- Arm A was `origin/main` 241a1900, run from a detached worktree.
- Arm B was this branch, 05c74872: main merged in, plus the changes above.

| run | arm | host | `[det] t=2400 ... t=14400` | final hash | placed / right |
| --- | --- | --- | --- | --- | --- |
| simci-1214-2342-241a1900-msbb12-u099c7a | A | VPS | d76affae94ebe5db 7a54a015e3201d7a 49886614295d7ec3 e282b8fe1905f1c1 dec749dfd8096521 426aea30ab7c78ac | 7307d80a8c7e47e8 (15,086 ticks) | 725 / 7460527 |
| simci-1214-2336-05c74872-msbb12-u099c7b | B | VPS (at the same time as A) | the same six | the same | 725 / 7460527 |
| simci-1214-2351-241a1900-msbb12-u099s7a | A | VPS, pinned | the same six | the same | 725 / 7460527 |
| simci-1215-0006-05c74872-msbb12-u099s7b | B | VPS, pinned, after A | the same six | the same | 725 / 7460527 |

Every other field of the MSBENCH line is equal across all four runs except `wall_s` and `speed`, including the trip, idle, walk, climb and place times and all `mv_*` values.

The only `[det]`-tagged lines that differ are the service clock's warnings `a request during a grant at N ms` (`host/service/clock.rs`). They differ between the two A runs as well (97400 vs 97550 ms), so they reflect wall-clock timing, not output. No bisect was needed, and no cache was dropped.

Single check: `DIRTY=1 scripts/pc/rust.sh run 'cd rust/aipbot && cargo test --release -q build'` passes on the merged branch (no failures; 2 ignored, as on main).

## Speed: 12 bots, the same host (VPS), one run after the other

The PC could not be reached, so both arms ran on the VPS. The window is game 480-675 s, from the first placement (startup 480 s) to the last `[host]` line that A reached. Values come from the cumulative `[prof]` and `[host] ... cpu=` lines, linearly interpolated at those game times, and are given in seconds per game second.

| part | A (main) | B (this branch) | change |
| --- | --- | --- | --- |
| **host cpu** | **1.327** | **0.894** | **-33 %** |
| wall | 1.347 | 0.908 | -33 % |
| `claimSeeds` (self) | 0.702 | 0.292 | -58 % |
| `claim` (incl.) | 0.751 | 0.334 | -56 % |
| `runTurns` self (driver outside spans) | 0.197 | 0.186 | -6 % |
| `crewSearch` | 0.084 | 0.079 | -7 % |
| `claimPre` / `claimScan` | 0.026 / 0.014 | 0.020 / 0.014 | |
| server tick (`srvTickMs`) | 0.262 | 0.261 | 0 (the load control) |

Two things support a real effect rather than load noise:
- The server tick does not depend on the builder, and it is equal in both arms.
- The concurrent identity pair (A and B at the same time, windows 480-720 s) shows the same direction: `claimSeeds` 0.489 vs 0.317 with B's server tick higher (0.237 vs 0.298), so B ran on the more loaded host and was still lower.

Over the whole run (game 160-675 s), host cpu per game second was 0.715 for A and 0.529 for B (-26 %). The MSBENCH speed was 1.44 for A and 1.83 for B, in game minutes per wall minute.

## Speed: 24 bots

These runs used `BOTS=24` with the other settings unchanged, on the VPS, one after the other. They were simci-1215-0019-241a1900-msbb24-u099t7a (A) and simci-1215-0038-e07e09ba-msbb24-u099t7b (B). B's commit e07e09ba adds only this page to 05c74872.

**Identity:** every `[det] t=` line is equal (t=14400 `84ad1c24fb7c0ffa`). The final hash `2f2979d54dc782a7` (15,086 ticks) is equal. `placed=995` and `right` are equal, and so is the whole MSBENCH line apart from `wall_s` and `speed`.

Window: game 480-720 s, in seconds per game second.

| part | A (main) | B (this branch) | change |
| --- | --- | --- | --- |
| **host cpu** | **1.584** | **1.034** | **-35 %** |
| `claimSeeds` (self) | 0.620 | 0.214 | -65 % |
| `claim` (incl.) | 0.670 | 0.253 | -62 % |
| `runTurns` self | 0.383 | 0.341 | -11 % |
| `crewSearch` | 0.181 | 0.129 | -29 % |
| server tick (load control) | 0.309 | 0.265 | -14 % |

A ran on a busier VPS (load average 16 at its end, against 6 at B's end). Its server tick was 17 % slower, so part of the `runTurns` and `crewSearch` difference is load. Two measures correct for this:
- Scaled by the server tick, host cpu falls by about 24 %.
- The `claimSeeds` drop (-65 %) is far larger than the load difference.

Over the whole run (game 160-720 s), host cpu per game second was 0.900 for A and 0.640 for B. The MSBENCH speed was 1.00 for A and 1.43 for B.

## How it was measured

The windows were computed by a throwaway script, not part of the repository. It reads the log's `[host] sim t=.. game=..s .. cpu=.. s` lines and the `[prof] ... host: name=self/incl/count` lines that follow them. It interpolates both linearly at two game times and divides their differences by the game seconds. See "How to profile again" in `unit-host-cpu.md`.
