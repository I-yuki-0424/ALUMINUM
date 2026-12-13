# Unit limit-2: larger place claims and a taller ready window for the builder at N* = 12 (TASK-20261213-097, 2026-12-14)

What limiter 2 of `docs/proposed/sim-real/unit-loadcurve.md` (two or three blocks per walk) turned out to be on the owner's main storage, the two changes kept, and what they bought at the crew size the Rust server runs in real time (N* = 12 bots).

## Result in one table (whole blueprint, 12 bots, 30 game minutes, PC, equal conditions)

| arm | commit | placed | crew output per game min (whole run) | steady per bot-min | steady crew per game min | crew output, last 10 game min | temps per block | host cpu s (run) | steady cpu s per game s | speed (steady) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| main | `174d8bda` | 4,054 | 135 | 15.33 | 184 | 183 | 1.12 | 991 | 0.63 | 1.44 |
| seed change only | `8a1d3233` | 4,069 | 136 | 15.39 | 185 | 202 | 0.92 | 903 | 0.57 | 1.59 |
| WINDOW 10 only | main + `WINDOW = 10` | 4,490 | 150 | 16.98 | 204 | 221 | 0.86 | 790 | 0.49 | 1.85 |
| **both (kept)** | `9f173d0a`, `ccc4b1e5` | **5,420** | **181** | **20.51** | **246** | **271** | **0.66** | 846 | 0.53 | 1.70 |

- Against the baseline row of unit-loadcurve (12 bots: 3,965 placed, 132 per game minute whole run, 180 steady), the kept change gives 5,420 placed, 181 per game minute, 246 steady: **+37 % over that row, +34 % over main on equal conditions**.
- Host cost per game second fell (0.63 -> 0.53 cpu s, PC): N* = 12 stays in real time with room to spare.
- Lines (`MSBENCH ... on=pc`, under `$AIP_DATA/t26/out/msbench-pc/`):
  - main `1213-223747-b12-fa1cdab03aef`;
  - seed only `1213-230630-b12-9e27a357678b`;
  - WINDOW only `1213-235132-b12-0fa52b6f3514`;
  - both, WINDOW 10 for every crew `1213-232950-b12-dcd33899d0b7`;
  - both, final shape (crew of 8 or more only) `1214-011759-b12-9b6c93c75c66`.
  The last two have the same `[det] 978927c15b2aff83` and the same line: with 12 bots the crew-size switch is on before the first place claim.
- The cpu and speed columns are from the host's `[host] sim` lines on the PC (idle apart from other benches, load 1.5-3). Game-time columns do not depend on the host.
- **Remaining gap:** 1,002 blocks per game minute are needed; the crew now makes 246 steady at N* (4.1x short; it was 5.6x).

## Step 1: count first (`CLAIM_DIAG=1`, commit `86f0d1d7`, no behaviour change)

`BuildJob::diag_reach` (`rust/aipbot/src/build/job/claim.rs`) classifies each doable cell in reach of a claim's chosen stance that is not in its batch, and a `[l2]` line sums them once a game minute. It runs only with `CLAIM_DIAG=1` (`BENCH_ENV="CLAIM_DIAG=1"`), so the measured arms pay nothing for it.

11 bots, whole blueprint, 30 game minutes (VPS, `simci-1213-2218-86f0d1d7-msbb11`; 11 because another agent held the bench's 12-bot lock on the VPS), 528 place claims, per claim:

| doable cells in reach | batch | left out: no block on any side | clickable once the batch stands, left out by `widen` | room / recipe | no click, eye within 3.5 | no click, farther | not a place task |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 26.3 | 2.9 | **20.6** | 0.0 | 0.0 | 1.4 | 0.2 | 1.7 |

- 78 % of the cells left out hang in the air: none of their six neighbours holds a block, even counting the batch's own blocks (`widen` already chains through them).
- So the unit-loadcurve remedies 2 (chain through batch cells) and 3 (evaluate 12 stances, rank by batch) cannot help: the other stances of the same seed see the same floating cells. Readiness is not the cause either: every cell in `reach` is already ready and carried (`near` reads only `doable`).
- What helps is choosing a different seed: one whose stance has cells with a side to click against.

## Change 1: a small place claim waits for a later seed's larger batch (commit `8a1d3233`)

- In `BuildJob::claim`, a place seed whose best stance clicks `SMALL_BATCH` = 2 cells or fewer is set aside while seeds are left.
- The loop goes on over the remaining seeds (up to 12, the same list as before), on the same tour side (`in_tour` of the first seed).
- The first later seed with a larger batch is claimed. If none has one, the largest set-aside seed is evaluated again and claimed.
- A later seed with no stance at all is skipped without its side effects (cool-down, scaffold, park) while a seed is set aside.
- This is the doc's point 4 as "prefer rather than refuse": the bot never returns `None` because of it.

Alone it is flat (4,069 vs 4,054). Place claims carry more (batch 2.0 -> 3.4, uphill walking 15.5 -> 13.4 % of bot time). But the time saved turns into idle `nothing ready in its tour area or at its height` (1,535 -> 2,410 bot-s; `nothing` claims 3,757 -> 6,339). Larger batches empty the tour area's ready work sooner.

## Change 2: a taller place window, 7 -> 10 layers (commit `9f173d0a`; for crews of 8 or more since `ea6457cc`, `rust/aipbot/src/build/job.rs`)

- The place stage takes ready work up to `frontier_max + WINDOW` layers above the frontier (`claim`: `hi = frontier_max + win()`).
- Ten layers instead of seven give each tour area more ready cells, which is what change 1 ran out of.
- Alone: +10.8 % (4,490). With change 1: +33.7 % (5,420).
- Temporaries per block also fell, 1.12 -> 0.66 (not looked into; a likely reading is that with more layers open, more claims find cells with a side to click against).
- Claim statistics of the kept arm (last 12 game minutes): place batch 5.2 (main 2.0), doable in reach 26.5, place claims 9.2 per minute.
- Shares of bot time over the whole run, main -> kept: place 13.4 -> 17.4 %, uphill walk 15.5 -> 12.4 %, downhill 4.6 -> 2.1 %, idle 7.1 -> 7.8 %, trip 8.6 -> 9.1 %, supply wait 19.4 % (unchanged: the start-up read).

## Small crews: both changes only from 8 bots on (commits `ea6457cc`, `ccc4b1e5`)

The regression set showed that both changes hurt 4 bots:

| region, 4 bots | main | seed + WINDOW 10 for all (`9f173d0a`) | seed for all, WINDOW 10 from 8 bots (`ea6457cc`) |
| --- | --- | --- | --- |
| R3 | 1,710 | 1,668 (-2.5 %) | 1,798 (+5.1 %) |
| R4 | 1,471 | 1,103 (**-25.0 %**) | 1,489 (+1.2 %) |
| R6 | 2,644 | 2,307 (**-12.7 %**) | 2,362 (**-10.7 %**) |

- So `WINDOW_CREW` = 10 applies from `CREW_WINDOW_MIN` = 8 registered bots on (`BuildJob::crew_window`, called from `bot_set` / `bot_del`). The seed change takes the same switch (`crew` in `claim`).
- Below 8 bots the builder is main's: R6-b4 on `ccc4b1e5` has main's `[det] d9d548c60ec919a8` and the same 2,644 placed.
- 8 is a guess between the two measured sizes (4 and 12); sizes 5-11 were not measured.

## Regions (regression check): R3, R4, R6 at 4 and 12 bots, 30 game minutes, PC, final commit `ccc4b1e5`

Placed blocks in 30 game minutes (main = `174d8bda`, labels `l2-main-174d8bda` / `l2-ccc4b1e5`):

| Region x bots | main | `ccc4b1e5` | ratio |
|---|---|---|---|
| R3 x 4 | 1,710 | 1,710 | 1.00 |
| R4 x 4 | 1,471 | 1,471 | 1.00 |
| R6 x 4 | 2,644 | 2,644 | 1.00 |
| R3 x 12 | 2,250 | 2,543 | 1.13 |
| R4 x 12 | 2,122 | 2,368 | 1.12 |
| R6 x 12 | 2,828 | 2,835 | 1.00 |

Verdict: no row is below main (the 4-bot rows equal main exactly, as below 8 bots the builder is main's); at 12 bots R3 and R4 gain 12-13 % and R6 is level, so the 5 % regression limit holds.

## Checks

- `cargo test --release build` (rust/aipbot) on `9f173d0a`, `ea6457cc` and `ccc4b1e5`: 59 test binaries `ok`, none failed.
- clippy `-D warnings` and rustfmt clean on the changed files (`scripts/pc/rust.sh`, toolchain 1.99.1).
- The diagnostic commit changes nothing unless `CLAIM_DIAG=1` is set.

## Not tried, and why

- Remedies 2 and 3 of unit-loadcurve: the count shows chain 0.0 and the left-out cells have no side to click against.
- Refusing small claims (`return None`): it would idle the bot and is close to the claim gating that lost before.
- Keep-access parts 2/4, the column cap, `BUILD_ORDER=auto` gating, the fallback-supply set, the line executor: not retried (the brief).

## What is left

- Limiter 1 (empty supply trips, `drive/trips.rs`, `supply.rs`) is another unit's. At 12 bots it is small (trip 9 %).
- The start-up supply read (19.4 % of a 30-minute bench, 2 % of a 5-hour build) is unchanged.
- The crew is 4.1x below 1,002 blocks per game minute at N* = 12. The next lever at this size is the share of bot time spent walking and climbing (31 % of the run).
- The window was tried at 10 only. 12-14 may give more, at the cost of a build order further from bottom-up (more cells closed in later): one more equal-seed pair would settle it.
