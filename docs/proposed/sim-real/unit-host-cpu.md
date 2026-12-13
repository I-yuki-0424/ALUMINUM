# Unit host-cpu: where the bot host's cpu goes on the main storage, and a first cut (TASK-20261214-098, 2026-12-14)

The owner asked whether path search is what makes `aipbot sim serve` slow with many bots. It is not: on the main storage at 32 bots, path search is about 10 % of the game loop. The largest shares are the builder's claim (25 %, almost all in its stance search over seeds) and driver code outside every named span (35 %). This page gives the profile, the change made (outputs identical) and before/after numbers at 12, 32 and 48 bots.

## Method

- **Bench:** `scripts/sim/msbench.sh` with the 12-11 VPS copy of the blueprint (`MS_LITEMATIC=/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic`), whole blueprint.
  - **Length:** `GAME_MIN=15` for every speed row. "Steady" = from the first `[host] sim` sample past 480 game s to the end, about 7 game minutes.
  - **These numbers are not comparable with unit-loadcurve's.** The cost grows as the build grows: 32 bots measured 1.13-1.15 cpu s per game s at 15 game minutes, 1.37 at 20 (this tree) and 1.85 at 30 (loadcurve, an older tree).
- **Tree:** main `9a6d5c4b` plus this unit's span commits. No run used `origin/main` itself.
  - The spans read no clock without `SIM_PROF=1`.
  - Proof that the spans are inert: a 32-bot run with `SIM_PROF=1` (`1214-040509`) and two without (`1214-043328`, `1214-045849`) give the same 7 `[det] t=` lines and the same final hash `016652df7003cf07`, with `placed=3000` in all three.
- **Hosts:**
  - 32 and 48 bots ran on the owner's PC (`MSBENCH_ON=pc`).
  - 12 bots ran on the VPS. The PC's `BOTS=12` bench lock was held by another agent's run all session.
  - Both hosts carried other agents' runs: PC 1-minute load 2.4-4.0, VPS 4-8.
- **Profiling only:** the runs for the perf sample and the before/after speed runs used `strip = false` and `debug = "line-tables-only"` in `rust/aipbot/Cargo.toml`. Code generation is the same. The edit was reverted and is not committed.

### Two profilers

1. **Spans (`SIM_PROF=1`).**
   - New `aipcore::prof` (`rust/aipcore/src/prof.rs`): nested wall-time spans on the game-loop thread, each with its self time, its inclusive time and a call count.
   - Printed in the host's `[prof]` minute line after `host:` as `name=self/inclusive/calls` (ms), plus `nodes=` (the search node count of `aipcore::work`).
   - Spans:
     - the four searches: walk A* `walkPlan`, walk reach `walkReach`, nav A* `navSearch`, crew search `crewSearch`;
     - the mover's plan slice `moverSlice`, nav's plan slice `navPlan`;
     - `claim` and its phases `claimPre` / `claimKeys` / `claimUntemp` / `claimScan` / `claimDoable` / `claimSeeds`;
     - `claimNext`, `widen`, `way`, `survey`;
     - the service brain's `runTurns` (every bot's driver: `build/drive`) and `snapshot`.
   - The existing `Prof` phases (`poll step brain rest exchange srvTick pump deliver`) and the server's `tprof` parts stay as they were.
   - `build/drive/run.rs` and `work.rs` belong to other tasks now and have no spans. Their own code is `runTurns` self time.
2. **perf on the PC.**
   - `perf record -e cpu-clock -F 250 --call-graph dwarf` was attached for 45 s to the 32-bot host at about game minute 9.
   - perf could not open the binary inside the container, so it took no call stacks. The leaf addresses were resolved with `addr2line` against a copy of the running binary (`/proc/<pid>/exe`).
   - Result: a flat profile by function (11,139 samples).

## Profile: 32 bots, whole blueprint, steady window (game 514-932 s)

From the `[prof]` lines of `1214-040509` (`SIM_PROF=1`), differences over the window. The game loop took 536 s of wall time for 418 game s, i.e. 1.28 s per game s; the host's own cpu counter gave 1.17.

| share | s per game s | % of the game loop | what |
| --- | --- | --- | --- |
| **path search** (crew search; walk and nav A* never ran) | 0.131 | **10.2 %** | 4,924 searches, 19.5 M nodes (about 2.8 µs per node) |
| mover plan around the search | 0.005 | 0.4 % | `moverSlice` self |
| claim: stance search over seeds (`claimSeeds`) | 0.325 | **25.3 %** | 1,854 calls, 72 ms each |
| claim: other phases (pre incl. tour areas, scan, keys, doable) | 0.054 | 4.2 % | scan 6 s, pre 15 s |
| claim_next, widen, way | 0.019 | 1.5 % | 328,842 `way` calls: 2 s |
| survey | 0 | 0 % | once, at the start (11 s) |
| **driver code outside every span** (`runTurns` self: build/drive, supply, job bookkeeping) | 0.453 | **35.3 %** | 534,768 bot turns |
| bot snapshot, poll, physics, brain | 0.017 | 1.3 % | |
| **server tick** (`srvTick`) | 0.237 | **18.5 %** | `next` (`level::next`, the level's step iterator) 7.1 %, `spawn` 5.9 %, `w10` 1.3 %, `gen` 1.2 % |
| network codec and exchange (exchange, pump, deliver) | 0.049 | 3.8 % | |
| world store | (inside poll / runTurns) | < 1 % as leaves | `World::col` 0.5 % of perf samples |

The flat perf profile (a second run of the same tree, about game minute 9) counts leaf functions over the whole process, with no callers. So it does not split the 35 % by itself: `frontier_now`, for one, is also reached through `top_at` inside claim's spans. `addr2line` without `-i` names the innermost inlined function, so small leaves (`min`, `abs`, `get`, `atomic_compare_exchange`) belong to outer functions.

| leaf | share of samples |
| --- | --- |
| libc, all of it (malloc, free, memcpy, ...) | 17.0 %; malloc and free with their callees about 10 % (4.9 % each) |
| `Mover::plan` closure (the crew search inlined) | 5.9 % |
| `BuildJob::frontier_now` (+ inlined min/max/abs, about 4 % more) | 5.8 % |
| SipHash on `String` keys (`Hasher::write`, `hash_one<&String>`, `make_hash`, `finish`) | about 7 % |
| `forgeaip_sim::tile::Tile::get` | 2.9 % |
| `CrewRules::rule` (+ its closures, `temp_cost`) | 4.4 % |
| `BuildJob::tour_area` (its `tour_left` scan inlined) | 2.0 % |
| `feed::Pump::before` | 1.4 % |
| `Server::surface`, `tick_level`, `spawn_for_chunk`, `signal_of`, `ticking::*` | about 6 % |

**Answer to "is path search slow?":** No.
- **Size:** the crew search is about 10 % of the host's time at 32 bots: 0.13 cpu s per game s, about 2.8 µs per node. It is not the cost that holds speed under 1.0.
- **Where the time goes:**
  - the builder's own bookkeeping: the stance search in `claim` and the driver code;
  - allocation and String hashing everywhere in it: malloc and free about 10 %, SipHash about 7 %;
  - full scans of all ~300,000 tasks (`frontier_now`, `tour_left`);
  - the server tick, 19 %.

## The change (outputs identical)

1. **`OrdMap`'s key index hashes with a fast deterministic hasher** (`KeyHash`, eight bytes per round) instead of std's SipHash.
   - File: `rust/aipbot/src/work/ordmap.rs`.
   - Every job map is an `OrdMap<String, _>`: `tasks`, `claims`, `parked`, `cool`, `no_stance`, the buckets, the tour maps and more.
   - The index is only looked up, never iterated (the order is the BTreeMap's), so the hash cannot change any result.
2. **The two full task scans skip the key lookups when the set is empty.** `frontier_now` (`build/job/stage.rs`: `parked`, `rail_hold`, `no_stance`) and `tour_left` (`build/job/tour.rs`: `parked`). Same answers.

### Check runs: same `placed`, identical `[det]` lines before and after

| run | before | after | `[det] t=` lines | final hash |
| --- | --- | --- | --- | --- |
| `BOTS=4 GAME_MIN=10 REGION=138,0,138,233,56,233` (VPS) | placed 232 (`1214-0350-4300e4ff`) | placed 232 (`1214-0629-cc9d45b4`) | 5, identical | `f47d4199c88a0f68` both |
| 32 bots, whole, first 15 game min (PC) | placed 3000 (`1214-043328`) | placed 3000 (`1214-062303`) | 7, identical | `016652df7003cf07` both |
| 12 bots, whole, 15 min (VPS) | placed 1483 | placed 1483 | 7, identical | `6a21eb7772cc51ce` both |
| 48 bots, whole, 15 min (PC) | placed 3027 | placed 3027 | 7, identical | `85342bf021ba1c41` both |

### Before and after: steady cpu s per game s and speed (GAME_MIN=15, no SIM_PROF)

| bots | host | before: cpu s per game s / speed | after: cpu s per game s / speed | change |
| --- | --- | --- | --- | --- |
| 12 | VPS (load 4-8) | 0.813 / 1.21 | 0.773 / 1.28 | -5 % |
| 32 | PC (load 2.4-4.0) | 1.127 / 0.80 and 1.150 / 0.78 (two runs) | 0.991 / 0.91 | -12 % |
| 48 | PC (load 2.6-2.7) | 0.953 / 0.95 | 1.036 / 0.87 | +9 % |

The steady windows differ a little: 12 bots 522-887 vs 529-836 game s, 32 bots 499-933 vs 518-902, 48 bots 494-893 vs 494-913. The cost rises with game time, so here is also the host cpu of the whole run, over the identical 18,686 ticks:

| bots | before: host cpu s | after: host cpu s |
| --- | --- | --- |
| 12 | 499.7 | 464.9 |
| 32 | 649.1 and 661.0 | 583.0 |
| 48 | 596.2 | 626.6 |

**Reading:** the change is smaller than the run-to-run noise of a host shared with other agents' benches.
- The two 32-bot "before" runs alone differ by 2 %, and the 48-bot pair moved the other way.
- The perf share it targets (SipHash about 7 %, plus part of `frontier_now`) puts the real gain at about 5 %.
- **It does not reach the 2-3x the 1,002-blocks crew needs.**
- (48 bots measure cheaper than 32 at 15 game minutes because more of the 48 bots are on supply trips then. See unit-loadcurve, limiter 1.)

## What is left (ordered by share)

1. **Driver code, 35 % (`runTurns` self).**
   - It allocates heavily: `Task::clone` through `TaskRef::snap` (a `String` key per copy), `name.to_string()` for every map lookup, and `key(x, y, z)` `format!` per neighbour cell.
   - Next step: name it with spans in callees of `build/drive/run.rs` and `work.rs` (owned by other tasks now), or with perf call stacks. The latter need the binary at its container path, or `perf record` inside the container.
2. **Claim's stance search, 25 % (72 ms per call).**
   - It evaluates up to 12 seeds x 40 stations with `StanceView` reads, `near()` grid lists, `world_over` and `way`, and clones per seed.
   - Candidates:
     - a per-claim memo of the stance views (`kind`, `stands`, `placeable`) keyed by cell;
     - hoisting `name.to_string()` and `self.bad` / `temps_of` lookups out of the per-station loop.
3. **Server tick, 19 %.** Block ticks (`next`) and natural spawning on a superflat world (`spawn` 5.9 %).
4. **Path search, 10 %.** Not worth caching first.
5. **Full scans of the task map.**
   - `frontier_now` runs at least every 1.5 s through `top_at`, every 5 s in `claim` and on each park; `tour_left` runs per bot every 5 s.
   - An incremental per-tile minimum and per-area work count would remove both. It needs a change hook on every task mutation (`set_kind`, `del_task`, park). That is the largest pure-speed change that stays in `build/job`.
6. **Worker pool.** Per-bot thinking on worker threads with results applied in bot order (`AIPBOT_WORKERS`) would spread the 60 % that is per-bot (claim + driver + search) over cores. It needs the job's shared state split first, since every bot's claim reads and writes the one `BuildJob`. Not started.

## How to profile again

- **Spans:** `BENCH_ENV="SIM_PROF=1"` on any msbench run. The `[prof]` line's `host:` part is cumulative; take differences between two minute lines.
- **perf on the PC:**
  1. Attach `/usr/lib/linux-tools/6.8.0-155-generic/perf record -e cpu-clock -F 250 -p <pid>` to the host. Find the pid with `docker top <container>` (the `aipbot sim serve` process).
  2. Copy `/proc/<pid>/exe` while it runs.
  3. Resolve the leaf addresses: `perf script -F ip,dso -G`, minus the mapping base from `--show-mmap-events`, then `addr2line -f -C -e <copy>`.
  4. Build with `strip = false` for symbols.
