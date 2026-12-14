# Unit 099 skip-missing: build what can be built when materials are short, water buckets carried on demand (TASK-20261214-099, 2026-12-14)

The old builder (`rust/aipbot/src/build/drive`, no `BUILD_PLAN`) must not stall when some item kinds are in no chest, and must not fill the pack with water buckets.

## Owner's request

"Even if materials are short, skip what can't be done and build the rest. Water buckets take a lot of inventory space, so restock them as needed and save materials."

## Reproduction (Rust server, in process)

Test `rust/aipbot/tests/build_stock_sim.rs` (`build_skips_missing_kinds_and_refills_buckets_on_the_simulator`).

Setup:
- One bot and one chest, on a stone floor built by RCON over the cached CI world.
- The chest holds stone, dirt (the temporary block), tools and two water buckets. It holds no gold block.
- The blueprint has 31 cells:
  - a stone row with a gold block in it;
  - a stone resting on the gold block, placeable against its stone neighbour;
  - a stone ring around six water cells.
- A 2 x 2 water pool stands beside the site, outside its footprint (a pool under the footprint is sealed with the temporary block).

What happened on main (`c195a931`), over 30 game minutes:
- The stones were placed, and the gold block was parked (`missing_item gold_block`).
- The first supply trip asked for six water buckets: one per water cell, capped only by the stack-1 rule of 9. It got the two the chest had.
- The two pours left flowing water in the other four cells.
- Every later survey turned those four cells into `clear` tasks ("want water has water[level=1]").
- The claim never took them: the rule "next to water at" blocks them, and the stall relaxation did not help.
- The stage went prepare -> survey -> prepare for the rest of the run. `quiet_tail` never parks in the prepare stage.
- The job never ended: `ended None after 36000 ticks`.
- Idle time by reason:
  - `nothing ready in stage prepare`: 1,592 bot-seconds;
  - `the ready work needs items that are out of stock`: 178 bot-seconds.

## Changes

- **Flowing water is poured into, not cleared** (`build/survey.rs`, the `Op::Pour` branch).
  - A cell that wants water and holds flowing water of the same fluid becomes a `pour` task.
  - The bucket's ray passes through the flowing water, and the source replaces it.
  - Before, it became a `clear` task that no rule let the claim take. That was the endless loop above.
- **Buckets capped per kind** (`drive/pure.rs` `bucket_cap`, `BUCKETS_MAX = 3`).
  - Applies in `needs_for` (the claim's need) and in `pack_bill` (the trip's bill with the upcoming work).
  - Other filled buckets that are carried count toward the cap. Empty buckets do not: they stack to 16 (one slot), and a bot that cannot
    refill them must still be able to take filled ones from the chest (nothing returns empty buckets to a chest).
  - Past the cap, the bill goes on with the next items; reaching the cap is not treated as a full pack.
  - The cap is for `*_bucket` items only. The do-not-retry cap of the whole bill (unit-limit-1.md) is not repeated.
- **Water refilled on the way** (new `drive/refill.rs`, called from `drive/work.rs` `pour`).
  - A bot that is to pour water but carries only empty buckets walks to the nearest infinite water source within 24 blocks: a source with two source neighbours over a full block or water.
  - It takes water with an empty bucket and walks back within reach of the cell.
  - The blueprint's own water counts once it is an infinite source.
  - In the claim (`job/claim.rs`), a pour task with a water bucket item is doable when the bot carries an empty bucket.
  - In stock (`drive/ground.rs` `out_of_stock`), water is not out of stock while a chest or a pack holds an empty bucket.
  - At the survey (`job/stage.rs` `water_refill`), a water cell is not parked `missing_item` when the supply holds empty buckets.
- **A failed refill is remembered** (`job/stage.rs` `refill_ok` / `refill_result`, job stat `refillFailAt`).
  - When no source is found, the three refill paths above stop applying for `REFILL_RETRY_MS` = 2 game minutes; a success clears it.
  - The bot then takes filled buckets from the chest, at most three at a time (the cap ignores its empties).
  - The pour fails with its own reason, "no water bucket and no water source to fill one at", not "no ray into the cell".
- **Cells parked for want of an item are parked with their task** (`job/stage.rs`).
  - At the survey, `missing_item` cells now go through `park`, so they also enter `parked_tk`, not only `parked`.
  - So `stock()` brings them back when the item appears in a chest.
  - Like `out of stock:` cells, they are skipped by the revive timer and by the quiet rounds (`stock_park`).
  - Before, those only parked them again.
- **The end:** the job finishes with `result.parked` listing the parked cells and their reasons. The log line is "build finished: N cells parked".

## Measured

Test `rust/aipbot/tests/build_stock_sim.rs`, two cases, on the VPS (branch commit 494e4d8f). The water read back from the server must be
`water[level=0]` (a source, not flowing water).

| case | chest | placed / placeable | parked at the end | most filled buckets carried | refills | ended |
| --- | --- | --- | --- | --- | --- | --- |
| pool beside the site, 2 x 3 basin | 4 water buckets, no gold | 30 / 30 | `missing_item gold_block` only | 3 | 3 (at the basin's own water once it was an infinite source) | `finished` after 947 ticks |
| no water source, 6 lone water cells | 6 water buckets, no gold | 45 / 45 | `missing_item gold_block` only | 3 | 0 (one failed search, then two chest trips of 3) | `finished` after 1,413 ticks |

On main (`c195a931`), the first case with two buckets never ended (36,000 ticks; see Reproduction). Idle on the branch: "settle" 16 bot-s and
"nothing ready in stage late" a few bot-s; no `the ready work needs items that are out of stock`.

Whole main storage (`mainstorage-Original-ver1`), `BOTS=12 GAME_MIN=20 CKPT=0`, both arms on the VPS (the PC was unreachable):

| arm | commit | placed | steady | idle_s | walk_s | climb_s | place_s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| main (`MS_TAG=u099b4`) | c195a931 | 2,590 | 17.93 | 1,232 | 2,047 | 1,513 | 1,990 |
| branch (`MS_TAG=u099b4b`) | 494e4d8f | 2,496 (-3.6 %) | 17.28 | 1,642 | 2,167 | 1,604 | 1,809 |

The drop is inside the 5 % limit. Neither run touched water (no refill, no bucket trip), and the idle time of both is all "nothing
ready in its tour area": the difference comes from the order of work changing, not from the bucket or refill code.

## Not done / open

- If the first supply read finds only empty buckets in the chests, the water cells now stay open (`water_refill`). If no source is in reach,
  they fail with the no-source reason and are parked after the usual tries; they are not `stock_park`, so the revive rounds try them again.
- Lava (`lava_bucket`) is capped too, but it is not refilled: no source of lava refills itself.
- Empty buckets are never put back in a chest (supply.rs, owned by another unit). With no water source, a bot's empties pile up in one
  slot (stacks of 16), and the chest's buckets are not shared out again.
- The prepare stage still never parks unclaimable cells (`quiet_tail` skips `Stage::Prepare`). The flowing-water case that led there is fixed at the survey. Other causes of that loop are not.
- The refill memory is job-wide (one stat), not per bot or per place: a bot far from water stops refills for the crew for two minutes.
