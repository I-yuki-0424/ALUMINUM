# Unit 099-workers: the bots' passes on worker threads in the lockstep host (TASK-20261214-099 t10, 2026-12-15)

The owner asked (point 3) whether the place where parallel work becomes serial is needed. This unit runs the bots' passes of a lockstep round on several threads (`AIPBOT_WORKERS`). The result is not deterministic across worker counts on a crew build, and it barely saves wall time, so it **lands off by default** (`AIPBOT_WORKERS` unset = 1 = the serial loop, byte-identical to main).

## What changed

- `rust/aipbot/src/host/sim.rs`:
  - `Lockstep::turn` is one bot's turn of a round: the body of the old `passes`, including unit lat's think times. The serial loop calls it as before.
  - `Lockstep::passes_par` runs a round's turns on `w` scoped std threads. Each thread takes the next bot not yet passed, so a long claim does not hold up a fixed share. Each thread keeps its own counters. Afterwards the round applies unit lat's holds and closes the bots that left, both in bot order.
  - `AIPBOT_WORKERS`: unset, empty, `0`, `1` or not a number = 1 (serial). `N` = N threads (never more than bots). `auto` = min(cores - 1, bots / 4) per round. With `SIM_PROF` phase timers on, the loop stays serial.
  - `aipbot sim run --workers N` sets it for a scripted scenario. `aipbot sim serve` prints `[host] workers N` when it is not 1.
- The live host (`aipbot serve`) already ran bots on `--workers` / `AIPBOT_WORKERS` threads (sched.rs, nondeterministic by nature): unchanged.
- Test `workers_1_and_n_pass_the_trials` (tests/host_sim.rs) and `workers_auto_and_bounds` (sim.rs).
  - The first runs the 4-bot service_e2e scenario. `--workers 1` gives the same packet streams as a run without the option. `--workers 4` (three runs) passes every trial, graded from serve.
  - All three 4-thread runs also gave streams identical to the serial run. This is printed, not asserted: those bots share no job.

## Measurements

- **Setup:** msbench, main storage whole (`mainstorage-Original-ver1`), `GAME_MIN=15`, `MSBENCH_ON=vps`, `CI_CPUS=5`.
- **Pairing:** both arms of a pair ran at the same time on the VPS. Tags `u099p10` (W=1) and `u099p1w` (W=4); the tag only names the run.
- **Commit:** 90457491.

| bots | arm | `[det]` | placed | wall s | host cpu s | speed (game/wall) |
| --- | --- | --- | --- | --- | --- | --- |
| 24 | W=1 | final `b18610a17cef50da`, identical to the pre-unit commit cdc5db31 (all 7 lines) | 2039 | 701 | 681.8 | 1.28 |
| 24 | W=4 | differs from t=2400 on | 1790 | 682 | 724.8 | 1.32 |
| 48 | W=1 | `t=2400 692b7e5fb7e6ba10` ... | 3198 | 708 | 686.0 | 1.27 |
| 48 | W=4 | differs from t=2400 on | 1858 | 633 | 685.4 | 1.42 |

### Reading

1. **Determinism: not reached.**
   - W=1 and W=4 part at the first `[det]` line (t=2400) at both crew sizes.
   - The serial path itself is exact: the W=1 arm equals the commit before the unit on all 7 lines.
2. **Wall time per game second:**
   - 24 bots: -3 % (0.75 -> 0.73 s per game s).
   - 48 bots: -11 % (0.76 -> 0.68).
   - Host cpu stays about one core (cpu s ≈ wall s) with 4 threads: the threads mostly wait.
3. **Output falls with threads:** 48 bots place 42 % fewer blocks (1858 vs 3198), 24 bots 12 % fewer. Running the passes in parallel is not just reordered; it is worse. That alone keeps the default at 1.
4. **Speed at 24 bots is already >= 1.0 on the serial loop** (1.28 here). This differs from unit-scale's earlier 12-bot ceiling: it comes from the phase-1 caches (t7) and this run's host.

### What differs between W=1 and W=N, exactly

- **Shared state in thread order, not bot order.** Every bot's driver reads and writes the crew's shared state through mutexes: `BuildJob` (`Crew::job`, 239 lock sites in build/drive), `DriveShared`, the pool, the item watch, the snapshots, the block watch, box locks. With N threads, the order in which bots reach these locks is the OS scheduler's. Claims, reports and reservations are then made in a different order, so bots get different tasks.
- **The shared world store** (`world/store.rs`): which bot becomes a column's primary tracker, and the section versions from the world's clock, follow poll order.
- **Check-then-act across lock releases** (likely cause of the lost output; not traced): code that reads the job, releases it and later acts was safe when no other bot ran in between. Under threads it can act on stale state.
- **Thread-local caches** (`skills/planner.rs`, `stack/router.rs`, `build/rails.rs`) see a bot on whichever thread takes it. `aipcore::prof` spans on worker threads are not counted.
- **Unchanged:** the 4-bot command scenario (no shared job) gave identical streams in 3 of 3 runs.

### Why the gain is small

- A round ends when its slowest pass ends. The heavy passes (a claim's stance search, tens of ms) are rare: about 0.2 claims per tick at 32 bots (unit-host-cpu). Most rounds have one heavy bot and many light ones.
- The light bots' work in parallel saves little. The round still waits for the heavy one, and the driver turns contend for the job's lock.
- Threads are spawned per round (scoped). That overhead is small but not zero.

## What determinism would need (not done)

The split the brief describes: a read-only job snapshot per tick, per-bot proposals (claims, reservations, plans), and a serial apply in bot order where the lower order wins a conflict.

- It means rewriting `BuildJob::claim` (1,450 lines that write `cool`, `no_stance`, `bad`, parks and deletes in the middle of the seed search, with the bot mutably borrowed) and the drive's 239 job lock sites into propose/apply form.
- Even then, given the numbers above, the gain is bounded by how often several bots need a heavy claim in the same tick.
- A cheaper deterministic target: parallelize *inside* one claim. The seeds' stance candidates would be evaluated on threads and reduced in seed order. That attacks the 25 % (`claimSeeds`) on the critical path directly, but needs the candidate loop free of writes first.

## Left

- Determinism across worker counts (above).
- The cause of the lost output with threads (check-then-act races in the drive): not traced.
- `AIPBOT_WORKERS` must stay unset in simulated CI, sweeps and msbench comparisons.
