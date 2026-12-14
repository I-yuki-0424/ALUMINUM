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

Whole run (`speed` as msbench prints it: game / wall over the run, startup included):

| bots | arm | `[det]` | placed | wall s | host cpu s | run speed |
| --- | --- | --- | --- | --- | --- | --- |
| 24 | W=1 | final `b18610a17cef50da`; all 7 lines equal the unit's first commit cdc5db31 (serial loop before the `turn` refactor) | 2039 | 701 | 681.8 | 1.28 |
| 24 | W=4 | differs from t=2400 on | 1790 | 682 | 724.8 | 1.32 |
| 48 | W=1 | `t=2400 692b7e5fb7e6ba10` ... | 3198 | 708 | 686.0 | 1.27 |
| 48 | W=4 | differs from t=2400 on | 1858 | 633 | 685.4 | 1.42 |

Steady window (unit-host-cpu's definition: from the first `[host] sim` sample past 480 game s to the last one):

| bots | arm | game s | wall s per game s | host cpu s per game s | steady speed |
| --- | --- | --- | --- | --- | --- |
| 24 | W=1 (cdc5db31) | 518-895 | 1.114 | 1.101 | 0.90 |
| 24 | W=1 (90457491) | 511-921 | 1.176 | 1.161 | 0.85 |
| 24 | W=4 | 524-897 | 1.129 | 1.211 | 0.89 |
| 48 | W=1 | 519-893 | 1.126 | 1.111 | 0.89 |
| 48 | W=4 | 533-912 | 0.958 | 1.064 | 1.04 |

### Reading

1. **Determinism: not reached.**
   - W=1 and W=4 part at the first `[det]` line (t=2400) at both crew sizes. Placing has not begun by then (a 5-minute run places 0 blocks), so the survey and supply phase already diverge.
   - The serial path is exact. The W=1 arm equals the unit's first commit on all 7 lines, and that commit's serial loop is the one main had.
2. **Wall time per game second: no measurable gain.**
   - Two serial 24-bot runs of the same behaviour differ by 5 % (1.114 vs 1.176 s per game s): the host carries other agents' load.
   - 24 bots, W=4: 1.129, inside that spread.
   - 48 bots, W=4: 0.958 vs 1.126. But it placed 42 % fewer blocks, so it did less work and is not a like-for-like comparison.
   - Host cpu stays about one core with 4 threads (cpu ≈ wall): the threads mostly wait.
3. **Output falls with threads.** 48 bots place 42 % fewer blocks (1858 vs 3198), 24 bots 12 % fewer (1790 vs 2039). Running the passes in parallel is not just a different order; it builds less. That alone keeps the default at 1.
4. **Speed at 24 bots: 0.85-0.90 steady on the serial loop, so the >= 1.0 target is not met.** The gap is 10-15 %, measured with the arms of a pair running at the same time on the VPS.

### What differs between W=1 and W=N, exactly

- **Checked: thread-locals and the deferred holds and closes are not the cause.**
  - A probe ran the round on one fresh scoped thread per round, in bot order, with holds and closes applied after the round (`AIPBOT_WORKERS_PROBE`, temporary, not committed).
  - 24 bots, 5 game minutes, run `simci-1215-0308-cba6c800-msbb24-u099pr`.
  - It gave the serial run's `[det]` lines: t=2400 `2a2576e2e8682f83`, t=4800 `6708ffedcde9ab57`.
  - So the thread-locals starting empty each round change nothing. These are the per-kit table caches (`skills/planner.rs`, `nav/plan.rs`, `stack/router.rs`), aipcore's search slots (`crew.rs`, `walk.rs`, `nav.rs`), and the scoped budget override (`build/rails.rs`).
- **The cause is concurrency itself:** two or more bots' passes running at the same time.
  - **Crew state (by reading, not traced):** every bot's driver reads and writes the crew's shared state through mutexes. That covers `BuildJob` (`Crew::job`, 239 lock sites in build/drive), `DriveShared`, the pool, the item watch, the snapshots, the block watch and the box locks. With N threads, the order in which bots reach them is the OS scheduler's. Claims, reports and reservations come in another order, so bots get other tasks.
  - **World store (by reading, not traced):** which bot becomes a column's primary tracker, and the section versions from the world's clock, follow poll order.
  - **Check-then-act (unverified; a guess at the lost output):** code that reads the job, releases the lock and later acts was safe when no other bot ran in between. Under threads it can act on stale state.
- `aipcore::prof` spans on worker threads are not counted (`SIM_PROF` keeps the loop serial anyway).
- **No difference without a shared job:** the 4-bot command scenario gave identical streams in 3 of 3 runs.

### Why the gain is small

- A round ends when its slowest pass ends. The heavy passes (a claim's stance search, tens of ms) are rare: about 0.2 claims per tick at 32 bots (unit-host-cpu, a tree before t7's caches; not re-measured here). Most rounds have one heavy bot and many light ones.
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
