# Unit limit-1: the empty supply trips of full packs (limiter 1 of the load curve) removed, and the crew output did not rise (TASK-20261213-097, 2026-12-13)

The change docs/proposed/sim-real/unit-loadcurve.md proposes for limiter 1 was built and measured against main on the main storage blueprint. It removes the empty trips (1,002 of 1,101 at 24 bots go to 2 of 690). The crew output does not rise at any crew size, so the code was removed again. Main's behaviour is unchanged.

## What was built (`rust/aipbot/src/build/drive/trips.rs` only; `supply.rs` needed no change)

Variant A (commit `c03fea6d`), the page's four parts:
1. **Cap the bill.** `trip_bill` adds a kind only when the bot's next 1,024 upcoming place entries use it. `FETCH_SLACK` 3 -> 4.
2. **Free room in a full pack.** At the chest, with 2 or fewer free slots, `free_room` puts back carried building kinds into the chest until 4 slots are free, using `supply::deposit`.
   - Order: first the kinds that no upcoming entry uses, then the kind whose first use is furthest ahead.
   - Never put back: the claim's `need`, the temporary block, scaffolding, tools, boxes.
   - That trip's bill leaves out the kinds it put back.
3. **Log it.** `pack full (N free slots): put back {...} at chest x,y,z; M free now`, and the stat `putBack`.
4. **No walk with a pack that cannot be freed.** With 1 or fewer free slots and nothing to put back, return or drop, `supply_trip` returns at once (stat `tripsFull`).

Variant B (commit `a369a322`) is A without part 1, because part 1 lost at 12 bots.

## Measurements

Setup:
- Tool: `scripts/sim/msbench.sh`, whole blueprint (`mainstorage-Original-ver1.litematic`, kept outside the repository), `GAME_MIN=30`, `CAP=90..150`, `CI_CPUS=2`.
- Main is `174d8bda`.
- Every game-time number is exact (lockstep) and does not depend on the host. Runs went to the VPS or the PC (`MSBENCH_ON=pc`), whichever had a free slot.
- Crew steady = per-bot steady x bots (blocks per game minute after the first placement; start-up 480 s at every size).
- Trips counts the `supply trip for` lines in the log; empty counts those with `got {}`.

| bots | tree | placed | crew steady / game min | trips | empty | put-backs | trip_s | idle_s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 (N\*) | main | 4,054 | 184 | 55 | 0 | 0 | 1,851 | 1,535 |
| 12 | A | 3,842 | 174 | 53 | 0 | 0 | 1,776 | 2,313 |
| 12 | B | 4,054 | 184 | 55 | 0 | 0 | 1,851 | 1,535 |
| 24 | main | 6,190 | 281 | 1,101 | 1,002 | 0 | 6,678 | 4,420 |
| 24 | A | 6,226 | 283 | 304 | 2 | 87 | 7,116 | 5,184 |
| 24 | B | 6,141 | 279 | 690 | 2 | 302 | 8,339 | 4,727 |
| 32 | main | 7,974 | 362 | 1,261 | 1,123 | 0 | 10,800 | 8,871 |
| 32 | B | 7,885 | 358 | 256 | 4 | 64 | 10,713 | 9,781 |

- **12 bots (N\*):**
  - B is byte-identical to main: same `placed`, same final `[det] 37594ad99b1d4e96` (ticks 36,686).
  - At 12 bots no pack gets full within 30 game minutes. The fullest trip starts with 4 free slots in all three runs, with 0 empty trips and 0 put-backs. So the free-room parts never run.
  - A's bill horizon alone costs 5.2 % (3,842 vs 4,054): smaller bills, more idle.
- **24 and 32 bots:** the empty trips are gone, but the output is flat or lower:

  | variant | 24 bots | 32 bots |
  | --- | --- | --- |
  | A | +0.6 % | not run |
  | B | −0.8 % | −1.1 % |

  A and B differ by 1.4 % at 24 bots through bill details alone, so these numbers are within that noise.
- **Regions** (R1/R2/R5 at 4 and 12 bots, label `l1-a369a322` against `l1-main-174d8bda`): identical MSBENCH numbers in all six cells (rate and steady 1.00x; R2 x 12 does not freeze, 30.0 game min).

Main's 184 at 12 bots is above the 180 baseline row of unit-loadcurve. That is main's own drift since that page's tree (`9e4e23a2`, 3,965 placed), not this unit's work.

## Why removing the empty trips does not help

**The ceiling: few bots make the empty trips.**
- On main, 3 of 24 bots made all 1,002 empty trips (Bd0x17 350, Bd0x15 337, Bd0x18 315).
- At 32 bots, 10 bots made the 1,123, five of them almost all (356, 278, 227, 134, 95).
- So even a perfect cure of those bots frees at most 3/24 = 12.5 % of the crew's bot time at 24 bots, about 5/32 at 32, and nothing at N\* = 12, where no pack fills.
- The freed time is then spent like the rest of the crew's: idle ("the ready work needs items ...") and walking.

**What the looping bots do with the put-back (observation; the cause is not tested).**
- B, 24 bots: the same three bots make most trips (Bd0x18 224, Bd0x17 193, Bd0x15 176 of 690).
- Bd0x18 repeats one cycle:
  - `supply trip for {"sea_lantern":3} ... got {"sea_lantern":7}`
  - `supply trip for {"chest":4} ... got {"chest":4}`
  - `pack full (2 free slots): put back {"chest":4,"sea_lantern":7}`
  - `{"smooth_quartz_stairs":4}`, then `{"quartz_pillar":3}`
  - `pack full: put back {"quartz_pillar":3,"smooth_quartz_stairs":4}`
- Every trip asks for one kind (`1 kinds`); none of the fetched items is placed before it goes back.
- Two readings fit and neither was tested:
  1. **The claim.** Each new claim asks for a kind the bot does not carry, while the cells of the 30-odd stacks it carries are not ready (`job/claim.rs`, limiter 2's files).
  2. **This variant.** `ROOM` 4 less `FETCH_SLACK` 3 leaves one bill slot per trip. The put-back order (furthest first use) then picks the kinds just fetched, so a need of several kinds can never be held at once.
- **At 32 bots the cycle was not examined.**
  - B made 256 trips: Bd0x17 43, Bd0x21 25, Bd0l 19, Bd0x25 18.
  - It made 54 put-backs and 0 `tripsFull` returns.
  - `trip_s` is unchanged (10,713 vs 10,800) and idle is up by 910 bot-seconds.

## What is left

- **Gap to the goal:** 1,002 blocks per game minute needed (300,650 in 300 game min). At N\* = 12: 184 now, a factor of 5.4 short. At the peak of 32 bots: 362, a factor of 2.8 short, and those runs go at speed 0.64-0.72.
- **Leads this unit leaves (not tried):**
  - A claim that prefers ready cells of kinds the bot carries before it sends the bot for a new kind (`claim.rs`: limiter 2's files, outside this unit's list).
  - A put-back that keeps what the claim just asked for.
  - Both stay under the ceiling above: at most the time of the few looping bots.
- **Do not retry, as built here:**
  - the bill horizon of 1,024 entries with slack 4 (−5.2 % at 12 bots);
  - the put-back with the furthest-first-use order and `ROOM` = 4 (0 % at 12, −0.8 % at 24, −1.1 % at 32).

## Runs (`$AIP_DATA/t26/out`)

- Main, 12/24 bots, PC: `msbench-pc/1213-215324-b12-fa1cdab03aef/`, `msbench-pc/1213-222058-b24-fa1cdab03aef/`.
- Main, 32 bots, VPS: `simci-1213-2252-174d8bda-msbb32/`.
- A, VPS: `simci-1213-2202-c03fea6d-msbb12/`, `simci-1213-2202-c03fea6d-msbb24/`.
- (`c03fea6d`, `a369a322` are the pre-rebase commits of this branch; the run folders carry them.)
- B, VPS: `simci-1213-2227-a369a322-msbb12/`, `simci-1213-2239-a369a322-msbb24/`.
- B, 32 bots, PC: `msbench-pc/1213-232726-b32-1e863e0edec0/`.
- Regions: `msbench-set/l1-main-174d8bda/`, `msbench-set/l1-a369a322/`.
