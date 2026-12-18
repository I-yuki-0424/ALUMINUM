# Unit 102-retry: build, host-resume and reconnect retries on game ticks instead of doubling waits (TASK-20261218-102, t2)

Unit 102-retry replaces the doubling waits of the builder, the host's build and pit supervisors and the reconnect with retries that
resynchronise on game ticks: a failed action is tried again on the next game tick on which its cause can have changed, else after a short
fixed number of ticks. Code: `rust/aipbot/src/build/retry.rs`; tests `rust/aipbot/tests/zz_retry.rs` (`retry_*`).

## 1. What the waits cost before (step 1)

Source: the progress lines and host notes of the TASK-101 evaluation's simulated runs (`$AIP_DATA/t26/out/eval/eval-101-sim`, commit
`8c709cba0d77` tree, the bench folders under `$AIP_DATA/t26/out/msbench-pc/` named in the table; runs whose bench folder was not found are
left out). `idle`, `claim`, `supply_wait`, `sweepWait`, `sweepRest` are the job's time table (bot-seconds over the whole run; 4 bots x 30 game
min = 7,200 bot-s). The host timers are counted by their notes (`cooling down after` / `repair pass` / `back to work` / `resumed
automatically`). The per-cell cool of claim.rs logs nothing; its column is an estimate from the `parked ... after N tries` lines: the
cool-downs those cells went through before they were parked, `sum 2 s x min(i, 5)` for i < N (cell-seconds, not bot time: a cooling cell
does not stop a bot, which claims another one). `finds no way to fill` is the sweep's container no-way line (logged for the first three tries only).

| run | bots | idle s | claim s | supply_wait s | sweepWait s | sweepRest s | host timers (cool/repair/back/resumed) | parked lines | per-cell cool of parked cells (s, est.) | no-way fill lines | run folder |
|---|---|---|---|---|---|---|---|---|---|---|---|
| a-old 1.sample.1 | 4 | 0 | 0 | 27 | 0 | 0 | 0/0/0/0 | 65 | 300 | 0 | 1217-212048-b4-e4t7h-8c709cba0d77-rdae8 |
| a-old 2.sample.1 | 4 | 0 | 0 | 28 | 0 | 0 | 0/0/0/0 | 66 | 350 | 0 | 1217-213428-b4-e55ae-8c709cba0d77-rdae8 |
| a-old 3.sample.1 | 4 | 0 | 0 | 27 | 0 | 0 | 0/0/0/0 | 61 | 100 | 0 | 1217-215635-b4-evnt6-8c709cba0d77-rdae8 |
| a-sweep 1.repro.1 | 4 | 6 | 0 | 0 | 58 | 1546 | 0/0/0/0 | 86 | 0 | 0 | 1217-225646-b4-es9dg-8c709cba0d77-rdae8 |
| a-sweep 3.sample.1 | 4 | 0 | 0 | 0 | 77 | 1088 | 0/0/0/0 | 60 | 0 | 17 | 1217-215847-b4-e5qf5-8c709cba0d77-rdae8 |
| b-old 4.sample.1 | 12 | 1568 | 0 | 4394 | 0 | 0 | 0/0/0/0 | 101 | 0 | 0 | 1217-220836-b12-egxby-8c709cba0d77 |
| b-sweep 1.sample.1 | 12 | 0 | 0 | 0 | 150 | 0 | 0/0/0/0 | 58 | 0 | 7 | 1217-212226-b12-ewpf2-8c709cba0d77 |
| b-sweep 2.sample.1 | 12 | 0 | 0 | 0 | 139 | 0 | 0/0/0/0 | 58 | 0 | 3 | 1217-214426-b12-els2d-8c709cba0d77 |
| b-sweep 3.sample.1 | 12 | 0 | 0 | 0 | 0 | 0 | 0/0/0/0 | 58 | 0 | 10 | 1217-220000-b12-eg633-8c709cba0d77 |
| b-sweep 4.sample.1 | 12 | 0 | 0 | 0 | 67 | 0 | 0/0/0/0 | 58 | 0 | 0 | 1217-220942-b12-euiyt-8c709cba0d77 |
| c-old 7909747904445256419.sample.1 | 4 | 1 | 0 | 3 | 0 | 0 | 0/0/0/0 | 172 | 1450 | 0 | 1217-212331-b4-exrx6-8c709cba0d77 |
| c-old 8573729881198107154.sample.1 | 4 | 0 | 0 | 3 | 0 | 0 | 0/0/0/0 | 158 | 810 | 0 | 1217-215228-b4-e2236-8c709cba0d77 |
| c-sweep 1910909542698516191.sample.1 | 4 | 0 | 0 | 0 | 199 | 8437 | 0/0/0/0 | 119 | 0 | 0 | 1217-220146-b4-eh80k-8c709cba0d77 |
| c-sweep 7909747904445256419.sample.1 | 4 | 421 | 0 | 0 | 69 | 11130 | 0/0/0/0 | 203 | 1700 | 0 | 1217-212732-b4-e58if-8c709cba0d77 |
| d-old 1.repro.1 | 8 | 50 | 0 | 18 | 0 | 0 | 0/0/0/0 | 73 | 0 | 0 | 1217-230827-b8-ej37p-8c709cba0d77 |
| d-old 1.sample.1 | 8 | 50 | 0 | 18 | 0 | 0 | 0/0/0/0 | 73 | 0 | 0 | 1217-212951-b8-e5w08-8c709cba0d77 |
| d-old 2.sample.1 | 8 | 575 | 0 | 38 | 0 | 0 | 0/0/0/0 | 87 | 50 | 0 | 1217-215341-b8-e1yu0-8c709cba0d77 |
| d-old 3.sample.1 | 8 | 1572 | 0 | 25 | 0 | 0 | 0/0/0/0 | 91 | 0 | 0 | 1217-220435-b8-e5tew-8c709cba0d77 |
| d-sweep 1.repro.1 | 8 | 0 | 0 | 0 | 112 | 8219 | 0/0/0/0 | 67 | 0 | 1 | 1217-230932-b8-ea24s-8c709cba0d77 |
| d-sweep 1.sample.1 | 8 | 0 | 0 | 0 | 112 | 8219 | 0/0/0/0 | 67 | 0 | 1 | 1217-213242-b8-ezfsw-8c709cba0d77 |
| d-sweep 3.sample.1 | 8 | 0 | 0 | 0 | 150 | 7358 | 0/0/0/0 | 77 | 0 | 1 | 1217-220720-b8-eg5sa-8c709cba0d77 |

What this says:

- **The host timers cost nothing in these runs.** `cooling down after`, `repair pass` and `resumed automatically` occur 0 times in all
  615 bench folders of msbench-pc; `back to work` 32 times in all of them, none in these runs. They matter on a live host (a bot that
  ends `unhealthy` again and again waited up to 2 min, an idle bot up to 2 min, a reconnect up to 1 min), not on the simulated bench.
- **The per-cell cool is small**: at most 1,700 cell-s per run, spread over cells a bot does not wait for.
- **The large waits are not retries**: `supply_wait` of the old builder at 12 bots (4,394 bot-s), `idle` of the old builder at 8 and 12
  bots (up to 1,572 bot-s) and `sweepRest` of the sweep builder (up to 11,130 bot-s on natural ground) are bots with nothing claimable or
  waiting for the chests. This unit does not touch them (t3 owns the container fill cool-down).

## 2. The policy (`build/retry.rs`)

| Constant | Value | Use |
| :-- | :-- | :-- |
| `TICK_MS` | 50 | one game tick |
| `FALLBACK_TICKS` | 20 (1 s) | a failed claim / place / skip with no event |
| `PATH_FALLBACK_TICKS` | 100 (5 s) | a failure for no way (claim.rs `why` with way/stance/path/reach; the sweep's container no-way) |
| `LONG_FALLBACK_TICKS` | 200 (10 s) | a container goal given up for now after `MAX_FAILS` attempts (was 60 s) |
| `STAGGER_TICKS` | 8 | per-bot offset 0..7 ticks, FNV-1a of the bot's name (the same in every run) |
| `CAP_PER_TICK` | 4 | retries falling due on one tick, per job (and the wakes): the rest go to the next free tick |
| `WAKE_RADIUS` | 2 | a block change wakes the retries of cells at most 2 blocks away (Chebyshev) |
| `COOL_TICKS` / `IDLE_TICKS` / `REPAIR_TICKS` | 100 / 120 / 60 | host: a bot ended `unhealthy`; an idle bot of a running job; a quick repair pass |

Events (each brings a waiting retry forward to the next free tick, never later than its fallback):

- **a block change near the cell**: `build/drive/feed.rs` `block()` (every change the bot's world sees in and around the job's box) calls
  `BuildJob::wake_block`.
- **a pack change**: the feed's periodic pack sample (`last_pack`) differs from the last one: `BuildJob::wake_items` wakes the retries whose
  cause is an item (`why` with missing/item/tool/stock).
- Not wired: a chunk loaded and the bot moved. The bot's own move is in every retry's fallback (1 s); a chunk load that changes a cell near
  the target arrives as block changes.

Parking stays as it was and counts attempts: a cell is parked after `MAX_FAILS` (8) failed attempts, a job's quick repairs stop after
`QUICK_REPAIRS` (6) passes. Only the waits between attempts changed: 8 attempts now take about 8 s (8 x (20 + stagger) ticks) instead of
2+4+6+8+10+10+10 = 50 s.

## 3. What changed

| Place | Was | Now |
| :-- | :-- | :-- |
| `build/job/claim.rs` a skipped task | 1.5 s | `FALLBACK_TICKS` + stagger, woken by a block change |
| `build/job/claim.rs` a failed task | `2 s x min(n, 5)` | `FALLBACK_TICKS` (no-way: `PATH_FALLBACK_TICKS`) + stagger, capped, woken by its event |
| `build/job/claim.rs` container goal after `MAX_FAILS` | 60 s | `LONG_FALLBACK_TICKS`, woken by its event |
| `build/sweep/drive.rs` container no-way (not the 60 s fill cool-down: t3) | `15 s x min(n, 8)` | `PATH_FALLBACK_TICKS` + stagger, woken by a block change near the container |
| `host/service/builder.rs` `unhealthy` cool-down | 5 s doubling to 120 s | `COOL_TICKS` + stagger |
| `host/service/builder.rs` `_watchResume` | 6 s doubling to 120 s | `IDLE_TICKS` + stagger every try (300 s while it waits for a tool: 6,000 ticks, kept) |
| `host/service/builder.rs` `maybe_finish` repair passes | 3 s doubling to 60 s | `REPAIR_TICKS` each, at most `QUICK_REPAIRS` |
| `host/service/pit.rs` the same three timers and the replace-tool script | doubling (to 120 s, 60 s, 300 s) | the same ticks; the script every 15 s |
| `host/service/mod.rs` reconnect (`backoff_due` -> `reconnect_due`) | `reconnect_ms x 2^min(n, 5)`, at most 60 s | `reconnect_ms` rounded up to ticks + stagger, every attempt (the floor stays `--reconnect-ms`, 100 ms at least) |

Left as they were, on purpose: the fixed waits of `build/drive/run.rs` (l.478 10 min, 525/641/659/806 60 s, 671 300 s) are rate limits of
periodic work (a bed trip, a respawn-anchor recharge, a pit supply trip, the guard's per-minute statistics window, the materials report, a
settle trip), not retries of a failed action; turning them into "retry on the next tick" would run that work all the time.
`work/jobs/crew.rs` `hold_ms` doubling belongs to the crew jobs, not the build path. `build/job/claim.rs` seed cools (3, 6, 30 s, l.1641-1809)
and the 0.5 s cool after a clear are not failure retries either.

**Clock.** Every timer reads the caller's ms clock: the build job's `Clock` (`Clocks::wall`) and the service's `wall()` / `clocks.real()`.
Under `aipbot sim serve` these are the virtual clocks (`Clocks::virtual_in`, advanced 50 ms per server tick), so every wait is game ticks;
on a live host they are the system clock and one tick is 50 ms at 20 ticks/s (the host has no server tick counter while a bot is offline).
The job's `cool` keeps absolute ms (aligned to tick starts), so a restored job (`load.rs`) reads them as before. Nothing reads wall time or
an unseeded random number: the stagger is a hash of the name and every table is a `BTreeMap`.

**The per-tick cap is per job and per service, not per host process**: the job's `Retry` holds it; the host timers (one per bot) are only
staggered.

## 4. A/B on the Rust server (step 4): one seed per arm, NOT a conclusion

Setup: `msbench` on the PC (`MSBENCH_ON=pc`, `BENCH_ENV=MS_OWN_SRC=1`), main-storage blueprint, region `202,30,172,281,53,196`, 4 bots,
60 game minutes, `mode=supply`, old builder (`r-old`), start seed 1. Both arms are under `/mnt/data/forgeaip-play/t26/out/eval/`.

| arm | commit | run folder | placed | right | rate | idle_s | trip_s | walk_s | climb_s | place_s | right_server | wrong_server | state | `[det]` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| before (doubling waits) | `9d5a2a2f` | `e102-retry-before/runs/r-old/1.sample.1` | 571 | 21,081 | 2.50 | 0 | 399 | 8,026 | 4,147 | 295 | 1,055 | 25,864 | time_up | `67840a10850717d2` |
| after (game-tick retries) | `29e5d066` | `e102-retry-after/runs/r-old/1.sample.1` | 690 | 21,482 | 2.74 | 0 | 475 | 8,810 | 2,874 | 300 | 1,111 | 25,808 | time_up | `76164000388f7d33` |

Both runs: `validity=VALID`, `judged_share=1.000`, `progress=timeout`, 69/69 containers wrong (`not_placed`), `steady` 2.49 against 2.73,
`projected_min` 2,847.5 against 2,347.3. `idle_s=0` in both: in this setup no bot sat out a cool-down long enough to be counted as idle, so
this run neither shows nor refutes a gain from removing the waits. The difference in placed blocks (+119, +21 %) and in `climb_s` is one run
of one seed against one run of another commit; the `[det]` values differ because the commits differ.

**Not run:** seeds 2-5 of `e102-retry-before` / `e102-retry-after`, the sweep arms (`r-sweep`), and the plans `p102-before` / `p102-after`
(`a-old`, `a-sweep` seeds 1-5, `d-old` seed 1). The PC queue was full: their `stdout` files hold only `waiting-for-a-slot` or are empty, and
they have no `MSBENCH` line. n = 1 per arm is not a conclusion (`INCONCLUSIVE`: fewer than 5 valid seeds). The 5-seed measurement
with `scripts/eval/run.sh` is phase 2's `eval-102-sim`.
