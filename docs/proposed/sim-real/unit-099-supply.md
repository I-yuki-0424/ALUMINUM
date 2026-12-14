# Unit 099-supply: parallel supply (home chest, reservations, shared chest, no futile trips) behind BUILD_SUPPLY_SPREAD: loses at 24 bots, kept off (TASK-20261214-099, 2026-12-14)

The owner's points 2 and 3: bots should not wait for each other at chests, several bots may open chests at once, each bot has a home materials chest, and the
empty-trip loops should go. Built behind `BUILD_SUPPLY_SPREAD=1`. On the whole main storage at 24 bots it removed two thirds of the empty trips but placed
6.8 % fewer blocks than main. So the switch stays **off by default**. With it off, the code takes main's paths unchanged: gate, lock, take and index fall through, and `BUILD_SUPPLY_PAR` keeps its default of 2. This was checked by reading the diff; no switch-off run was made. Each arm is a single run.

## What the switch changes (`BUILD_SUPPLY_SPREAD=1`)

- **Home chest** (`drive/pure.rs` `pick_site_home`, used by `drive/trips.rs` `pick_site`):
  - Home rule: the bot's place in the crew (`job.bots`, an `OrdMap`, so deterministic) picks `sites[(idx / 5) % n]`. Bots 1-5 get chest 1, 6-10 chest 2, and so on.
  - Ranking: `pick_site`'s class ranking still decides (wanted kinds first). The home wins inside the best class.
  - Fallback: if the home is not in the best class, the bot takes the nearest chest of that class. Each bot at a chest or waiting for it adds 8 blocks to that chest's distance. Ties go to the next chest after the home in index order.
- **Reservations in the shared stock index** (`pure::Reserve`, `net_holds`, `reserve_of`; `trips.rs` `reserve` / `unreserve`; `DriveShared::reserved`):
  - When a bot decides on a chest, it reserves the part of its wants that the chest holds after the other bots' reservations.
  - Every other bot sees the index minus those reservations until the leg ends. Nobody waits for this, and two bots never head for the same last stack.
- **Shared chest** (`supply.rs` `FetchOpts::shared`, `wait_chest` / `unlock_chest`, `take_shared` / `live_slot`):
  - No chest lock: several bots stand in one chest window.
  - Each take first re-reads the live slot. If another bot emptied it, the take gets 0.
  - Box cells (depot shulkers) keep their per-cell locks. Locks on different cells never wait on each other (`try_lock`).
  - The gate (`drive.rs` `Gate::admits`) lets in `BUILD_SUPPLY_PAR` bots per chest: default 6 with the switch, 2 without. Bots at other chests never count.
- **No futile trips** (`pure::trip_futile`):
  - A pack with one free slot or none does not walk to a chest. `fetch` takes nothing then, because it skips every stack and box.
  - The leg ends at once and counts `tripsFull`.

The start-up supply read is unchanged. Splitting it among bots (unit-waits change 1) lost earlier and was not retried.

## Where the waits were (main, 24 bots)

- **Chest lock:** one bot per chest during `fetch`, with up to 20 s of `wait_lock` before the chest is opened and again for each box, reshelve, deposit and surplus.
- **Gate:** at most `SUPPLY_PAR`=2 bots per chest, ordered by need. `no turn at the supply within 60 s` appeared 47 times in the main log and 7 times in the branch log.
- **Stock index:** read under the crew's mutex only (by reading the code, not traced).
- **`crew_now`** (`trips.rs:768`): returns the crew's positions. It is not a wait or an order (by reading the code; the gate's need order lives in `enter_supply`).
- **The loops:** 729 of main's 752 empty trips came from bots with **1 free slot**, mostly Bd0x21 (485 trips to chest 20,-60,-1) and Bd0l (244 to chest 23,-60,3). With one free slot, `fetch` skips every stack (`free_slots > 1` guard). The index still lists the kinds, so the same chest wins again and again.

## A/B (msbench, whole main storage, `GAME_MIN=30`, `EARLY=0`, `CKPT=0`, `MS_TAG=u099p8`; game-time numbers, deterministic)

Main = tree `62b9fb66` (base `c195a931`), on the PC. Branch = `708f8851` with `BENCH_ENV="BUILD_SUPPLY_SPREAD=1"`, on the VPS.

The 24-bot arms ran at the same time, one on each machine. The PC became unreachable over ssh, so the 12-bot branch arm also ran on the VPS. That does not affect any number below: the bench runs in lockstep, so its game-time numbers do not depend on the host.

The VPS bench clone `simci/repo-msbench` still has the pre-rename repository as `origin`, so its runs fail at fetch. A private clone (`MS_SRC=.../simci/repo-msbench-u099`) was used instead.

| arm | placed | crew steady / game min (per bot) | supply trips | empty (`got {}`) | futile, not walked | trip + retry | supply_wait | idle | peer + handover | walk + up + down | place |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| main, 24 | **7,847** | 356 (14.84) | 853 | 752 (88 %) | - | 16.8 % | 20.3 % | 7.1 % | 1.4 % | 31.6 % | 13.3 % |
| branch, 24 | 7,312 (−6.8 %) | 332 (13.84) | 370 | 245 (66 %) | 1,002 | 14.8 % | 20.3 % | 7.9 % | 1.9 % | 32.5 % | 12.6 % |
| main, 12 | 4,386 | 199 (16.58) | 44 | 2 | - | 7.5 % | 19.4 % | 8.5 % | 0.0 % | 34.5 % | 15.9 % |
| branch, 12 | **4,550 (+3.7 %)** | 206 (17.19) | 60 | 0 | 0 | 9.7 % | 19.4 % | 8.1 % | 0.1 % | 33.9 % | 17.6 % |

How the table was made:
- Shares are of bot time over the whole 30 minutes, taken from the last `[progress 30 min]` time table.
- `supply_wait` is mostly the start-up read before the first placement at 480 game s. It is equal in all arms.
- Runs (`$AIP_DATA/t26/out/`):
  - main 24: `msbench-pc/1214-180431-b24-u099p8m-62b9fb66cd4b`
  - main 12: `msbench-pc/1214-180435-b12-u099p8m-62b9fb66cd4b`
  - branch 24: `simci-1214-1956-708f8851-msbb24-u099p8`
  - branch 12: `simci-1214-1957-708f8851-msbb12-u099p8`

What the numbers say:
- **24 bots:**
  - Empty trips: 752 → 245.
  - Trip time: 6,519 → 5,163 bot-s.
  - Output fell by 6.8 % (placed 7,847 → 7,312). The bot-seconds saved on trips went to climbing (4,389 → 5,878) and idle (3,057 → 3,425). The cause is not traced.
  - The criterion "crew steady output rises against main" is **not met**.
- **12 bots:** placed went up by 3.7 % (within the 3 % non-regression bound, in the good direction).
- **The loops are not gone, only cheaper.**
  - Main's 1-free-slot loops became 1,002 `tripsFull` legs that are not walked.
  - Bd0x21 now loops with **2 free slots** on `{"composter":4}` at chest 20,-60,33: 242 empty trips, each `got {}`. The index entry itself was not read.
  - The claims line shows `need white_shulker_box+composter`. A hypothesis, not checked: the composters sit in a depot box, and taking a box needs more room than `trip_futile`'s `<= 1` threshold allows. Another possibility: `pick_site_home` returns `pick_site`'s best even when no chest holds the kind (class 3).
- This matches unit-limit-1's do-not-retry: removing empty trips does not by itself raise output.

## Open

- An empty `fetch` should correct the bot's view of that chest (or skip that chest for those kinds) so the 2-free-slot loop ends. The `tripsFull` bot should free room or hand work over rather than idle-loop. Freeing room alone was already tried in unit-limit-1 and lost.
- The home index is computed over the open chests after `skip` (`trips.rs` `pick_site`), so a bot's home shifts whenever a chest is skipped. The owner's fixed bot-to-chest assignment needs the index over all tagged chests.
- The climbing growth at 24 bots with the home chest is unexplained. The home spreads bots over chests farther from their work, which may lengthen walks. Try the reservations and the shared chest without the home chest.
- Main is one seed per arm. The 12-bot gain and the 24-bot loss are single runs.

## Check

`DIRTY=1 scripts/pc/rust.sh run 'cd rust/aipbot && cargo test --release -q supply'` (VPS, because the PC slot was terminated) passes. The two new tests are:
- `supply_two_bots_two_chests_same_tick`: two bots with two home chests are admitted, and lock their chests, in the same tick.
- `supply_home_fallback_crowd_and_reserve`.
