# Unit mineb-water: mine_b's mid-pit water loops on the Rust server (TASK-20261213-097)

Follows [unit-mineb-timeouts](unit-mineb-timeouts.md) (cause C2 there). Base: main b8faecd7. "Before" = sweep `mfix1-32cb` (22/30): the five lines rerun
on b8faecd7 with `AIPBOT_DEBUG_NOTES=1 PIT_TRACE=1` (sweep `mbw-diag1`: s008, s010, r6, t4, t6) gave the same `[det]` hashes.

## The loops found (from the per-unit details, `AIPBOT_DEBUG_NOTES=1` prints `[host] unit <bot>: {...}`)

- **s008, r6: the fill blocks run out.** From u28 on every lake fill of s008 ends `missing_item` (filled 0, `left` 12-119). The unit's `fill_above`
  step mines the fill block over a cell through `handle_cell(up)`, whose seal fails `missing_item` and returns `Defer` (33-93 deferred cells, 0 sealed);
  the caller turns every non-`Fail` result with the fill still there into `not_confirmed at fill_above`. So the host never sees `missing_item`,
  parks the unit twice, cools the bot down and sends it back to the same cell (u29-u31 all on 137,5,21): it never converges. Why the stock is empty:
  the expert mines `collect: false`, its drop sweep (`sweep_drops`) and the janitor stop at 64 cobblestone and 64 cobbled deepslate, and one wet layer
  takes 100-300 fill blocks.
- **r6:** the same signature on the FIRST layer (the lake surface, 0 units done for 180 min): nothing is dug yet, so no keep helps. Open: it needs a
  source of fill blocks (dig dry cells of the unit with collect first, or bring stone).
- **t4, s010:** other loops: fills `too_deep` (no standing place reaches the bottom of the water), `seal_after` not_confirmed, `unreachable at expert`. Open.
- **t6 (cause C):** unit u60 (cell -201,-48,143) is cancelled ~94 times by the fall reflex at the same spot (-198.06,-47.84,143.5, 5 blocks of air: a cave
  under the box floor); the walk to the station steps into the same hole again. Open (the station or route over the drop must avoid or cover it).
- **s008's end:** once the stock fix let s008 finish, its end looped: every round the temps pass broke a nav `bridge` block at the box corner
  143,10,16 and the terrain pass (walking to two unreachable ring pumpkins, 120 s budget spent on two 60 s walks) placed it again.

## Fixes (rust/aipbot/src/work)

1. `pit::stone_cap` + `PitState.short` + `Job::upkeep_policy` (worker hook, default unchanged): once a fill or seal of the job ran out (`missing_item`),
   the drop sweep and the janitor keep up to 256 cobblestone and cobbled deepslate (64 before). Unit test `mineb_water_stone_cap`.
   First tried for every pit that met water (7db87cb2): 19/30 (s001 lava death, s002 drowned, s016 dirty), so it was narrowed (74f2e124): 22/30,
   no verdict changed, s008 then finishes at 8656 s instead of the 240 min cap.
2. The end breaks the movement blocks its terrain pass left in the box (791086f9), only when that pass walked (4361bfe7: run always it changed s016's end).

## Sweeps (30 mine_b lines, plan = `mfix1-32cb`'s plan.in, equal seeds)

| sweep | commit | passed | failures |
|---|---|---|---|
| mfix1-32cb (before) | 32cb44eb = main code | 22/30 | 6 timeout (s008 s010 s015 r6 t4 t6), s014 fall, s017 lava |
| mbw-fix1 | 7db87cb2 (stock for every wet pit) | 19/30 | + s001 lava, s002 drowned, s016 dirty |
| mbw-fix2 | 74f2e124 (stock once short) | 22/30 | s008 finishes, fails on one dirty cell (the end loop above) |
| mbw-fix3 | 791086f9 (+ clean after terrain, always) | 22/30 | s008 passes (8136 s); s016 pass -> dirty (a vine regrown at the box top edge -64,64,130) |
| mbw-final | 4361bfe7 | see below | |

mbw-final (4361bfe7, + move_a): mine_b 22/30; s008 pass (14418 -> 8136 s), s016 pass -> dirty layers (the vine, 9412 -> 8560 s), every other line keeps its
verdict and game time (s000 6896 -> 6898). The gated clean did not keep s016 (its terrain pass walked too), so both end commits were **reverted**: the branch's
code is 74f2e124's again, measured in `mbw-fix2`: **22/30, no line changed verdict**, game s median 6978 (before 6976), s008 timeout -> finishes at
8656 s with one dirty cell, s016 9412 -> 9048 s, r6/s015/s000/s002 other hashes, same verdicts.

move_a (24 lines of `mvmna-32cb`'s plan, in mbw-final on 4361bfe7, whose only difference to the final code is the pit's end, which move_a never runs):
75/96, all 24 `[det]` hashes equal to `mvmna-32cb`: the worker hook changes nothing outside the pit. mine_a: not run (budget).

## Open

- s008: the end's terrain walk rebuilds a nav bridge in the box (above); the clean after it fixes s008 but changed s016's end, where a vine regrows at
  the box top edge (-64,64,130) between the end's passes (random ticks). Needs the vine's source (outside the box) cleared, or a last box check after terrain.
- r6: fill blocks short on the first layer (nothing dug yet): a source of fill blocks is needed (dry cells of the unit dug with collect first).
- The `fill_above` step reports a deferred `missing_item` as `not_confirmed`: the host cannot tell a stock shortage from a placement failure.
- t4, s010: `too_deep` fills and `unreachable at expert`; t6: the station walk over a 5-deep hole under the floor (fall reflex x94); s015 as in unit-mineb-timeouts.

## Unit mineb-toodeep (2026-12-13, branch mineb-toodeep on main d898fc8b)

Before = sweep `mbw-fix2` (74f2e124; `git diff 74f2e124 d898fc8b -- rust/aipbot` is empty, so it is main's code): 22/30.

### What was found

- **s008 fails on the in-box bridge only.** Its 41 ring pumpkins do not matter: s008 passed in `mbw-fix3` with `tempScanLeft` 41. The one graded
  defect is the `bridge` block at 143,10,16. The end's terrain pass places it again in every round while it walks from the pit floor to the ring.
- **t4: water falls into the dug cells from above.** `PIT_TRACE=1` (sweep `mtd-diag`) printed the six neighbours of each cell that "keeps filling".
  In 26 of 29 cases the cell above (+y) is water. `seal_plan` closes only the four sides, so each seal round fills the cell, the unplug opens it
  again, and the water comes back. `too_deep` is a side effect, not the cause: it also appears on units that end ok (t4 u1, u3-u9; s010 u32-36).
  In s010, `too_deep` (column depth 2) and `unreachable` come from the box corner x 15, z 12-14 at y -38..-41. The range check sends those units
  back after the pit is finished.
- **r6:** the first layer's lake needs about 300 fill blocks (`left` 277-302) before anything is dug, and nothing supplies them (fetch-item fails).
  Not addressed.
- **t6:** 84 of its fall reflexes fire at the same spot, -198.06,-47.84 over a dug lower layer, and u60 never finishes. The stuck snapshots do not
  cover u60. Not addressed.

### Changes (rust/aipbot/src/work)

1. `pit_job::end`: the movement blocks (bridge, pillar ...) that the terrain pass itself placed strictly inside the box are broken after it.
   They are found by comparing the in-box movement temps before and after the pass (`new_cells`, unit test `mineb_toodeep_new_cells`). Nothing
   that was there before the pass is touched. For s016 this is a no-op: its terrain pass placed nothing.
2. `pit_unit` `fill_above`: a deferred seal (no block left) is reported as `missing_item`, not `not_confirmed`. In `mbw-fix2` only r6 had it (6 times).
3. Diagnostics only: `PIT_TRACE=1` also prints each failed unit lake fill (reason, detail, position) and the neighbours of a cell that keeps
   filling. The trace leaves `[det]` unchanged (t4 and s010 hashes are equal with and without it).
4. Tried and dropped: plugging the water above a cell that keeps filling (`plug_above`, sweep `mtd-c`) gave **21/30**. s002 ended with dirty
   layers and s011 died of a fall. t4 still stood at 26/62 units at 240 min (the keeps-filling events fell from 29 to 8).

### Sweeps (30 mine_b lines, plan = `mbw-fix2`'s plan.in, equal seeds)

| sweep | commit | passed | failures | game s median |
|---|---|---|---|---|
| mbw-fix2 (main) | 74f2e124 | 22/30 | s008 temps+dirty, s010 s015 r6 t4 t6 timeout, s014 fall, s017 lava | 6978 |
| **mtd-b** | 3d3f1a45 (1+2) | **23/30** | s010 s015 r6 t4 t6 timeout, s014 fall, s017 lava | 6978 |
| mtd-c | 7c1c8e9d (+ plug_above, dropped) | 21/30 | + s002 dirty, s011 fall, s010 lava | 6977 |

In mtd-b, s008 moves from fail to pass (8656 -> 8136 s). No line changes verdict otherwise. s016 is faster (9048 -> 8194 s); s000, s002,
s015, q6 and r6 have other `[det]` hashes with the same verdicts and game times within 1 s. The owner's bar (24/30) is **not** reached: one more line is needed.

move_a and mine_a on 45ff25bb (= 3d3f1a45 + trace; sweep `mtd-mvmna`, the 60 lines of `mvmna-32cb`'s plan.in, CAP=45):
- move_a: 97/120, all 30 `[det]` hashes equal to `mvmna-32cb`.
- mine_a: 108/120. Every line passes as many trials as in `mvmna-32cb` / `mfix2-9d9b`, and 27 of 30 hashes are equal. a1, a3 and a6 differ,
  as unit-mineb-timeouts already saw between sweeps.

### Open after this unit

- t4: water from the cell above. A real remedy must find the column's horizontal source and close it there (in the ring at the column's top);
  plugging inside the box did not converge.
- r6: a source of fill blocks for a first-layer lake. t6: the walk at the bottom over the dug lower layer (u60, reflex fall x84).
- s010: the box corner x 15, z 12-14 left at y -31..-41 and sent back after the finish. s015, s014 (fall), s017 (lava) as before.

## Unit mineb-last (2026-12-13, branch mineb-last on main 0a264f9c)

Before = sweep `mtd-b` (23/30, the same 30 lines and seeds, plan `mtd-b`'s plan.in). Single lines rerun with `PIT_TRACE=1` (sweeps `mbl-a1`, `mbl-b1`..`mbl-b6`).

### A: s010, the box corner sent back after the finish

- **Cause.** In layer 48 (y -29/-30), the lake fill of the corner pool 14..15,-29,13..15 failed with `unreachable` ("no standing place
  reaches the bottom of the remaining water", column depth 1). `choose_station` only tries places at the water's height or above it.
  The cells beside the pool at y -30 were dug, so no place stood at y -29. The layer was given up with water in it. That water fell down
  the wall into every later layer (`keeps filling [15,-30,14]`: water at +y). The pool 14..15 x 13..15 at y -31..-41 then failed every
  check. When the pit finished (131 min), the range check sent 13 units back. Every lake fill there was `unreachable`, because the floor
  was 20 blocks below. The water rescues then flooded the box floor.
- **Tried:** `choose_station_below` (f38f0e4c). When no place at or above the water reaches it, the fill tries places 1-3 blocks below
  it, with the water at head height. In s010 the corner was then sealed: no send-back after the finish, 61/64 units done. The line then
  **died in lava** at 11,-56,7 near the floor. In the full sweep `mbl-s1` (with B), s002 (dirty) and s019 (fall death) were lost, s015
  became a fall death and s014 a timeout: **21/30. Reverted** (f9bcf306).

### B: r6, a first-layer lake with no fill blocks

- **Cause.** The lake surface needs about 300 blocks. The 128 pumpkins (the temporary block) run out. The pit's `missing_item` script
  only takes from containers, and every take failed (`unreachable`).
- **Fix** (kept, commits 30b6d1ed..5d845a96). It is a remedy in the job's router, not inside the fill:
  - **When it applies.** The fill or seal ran short (`tried` holds cobblestone; `fill_above` now names it too) and no unit of the job
    has ended ok yet (`PitState.dug`; the unit's failure detail carries `fresh`).
  - **The script.** `pit_fetch_script` puts a `quarry` step before the takes (new script step, `Env::quarry`).
  - **The quarry.** `gather_away` digs cobblestone, then dirt, from the natural terrain within 24 blocks.
    - It never digs in the box's columns.
    - It digs only open blocks from the bot's feet to 3 above them: no tunnels, nothing under the feet.
    - While it digs, the mine instruction's work area is widened to that radius. Otherwise `refusal` rejects everything past the ring
      of two.
    - Afterwards it walks back to where it set out from. The script's `go_back` lifts the bot, and that is refused in survival.
- **What each step showed** (all on r6):
  - `find` keeps the first 256 hits in scan order, and those were all in the box. So the quarry scans a slab of ±6 completely.
  - The ring alone gave nothing.
  - With tunnels allowed, the bot dug itself into a pocket 16 blocks out and gave up its post.
- **Result (`mbl-b6`, 5d845a96).** r6 now gets past the first layer: 5 quarries of 128 blocks, then 0 -> 61/62 units by 195 min,
  where it never did before (0 done in every earlier sweep). The line still fails. When the end clears the in-box lake temps of the top
  layer, the lake outside the box floods the box, the end's range check sends 48 units back, and the 240 min cap ends it.
  **r6 is not won.** It needs the end to seal the lake's way into the box through the ring before it breaks the top layer's fill, and
  it needs the time.
- Only r6 reaches the quarry. In `mbl-s1` and `mbl-s2` no other line logged a quarry, so the other 29 lines are unchanged.

### C, D: not addressed (budget)

## Unit mineb-24 (2026-12-13, branch mineb-24 = main + mineb-last's quarry)

Single r6 lines (`m24-r6a`..`m24-r6g`, one-line plan, `PIT_TRACE=1`), then the 30 lines of `mtd-b`'s plan.in (sweep `m24-full1`).

### r6: what floods the finished box

- **Not the leftover pass's mines.** With the end's leftover cells and every block the tree/leftover pass mines traced (`m24-r6a`), the
  pass mined only -465,62,29 (no leak path). The box held 2 cells and no fluid after the seal pass, and 185 fluid cells after the leftover pass.
- **The way in.** `PIT_WATCH` (new diagnostic: every state change the bot's world store applies in a box) on the ring around the column:
  the dirt at the ring cell -481,62,23 goes (dirt -> air) right after the seal pass, and the lake's water follows into the box
  column -480,*,23 within a tick. That dirt is the lake fill's own block (placed at about 75 min, `temp lake`, under a lily pad).
- **Not the bot.** `PIT_WATCH` also prints each command the bot starts near the box and each dig into it (`m24-r6e`). Nothing was started
  or dug there when the dirt went. It is night (`day=19376`): the block was taken off the world, most likely by an enderman (dirt is
  `#enderman_holdable`; the Rust server ports the enderman's take-block goal).
- **Tried and reverted:**
  - A lake fill of the entry cell (`fill_lake` from -481,62,23). It filled the box's own water as part of that body: boxLeft 2 -> 745.
  - `nav::go::tidy` keeping movement blocks with fluid beside them. It is not the breaker, and it kept a bridge in the box (-480,58,22).

### Fix (kept): the end plugs water that runs into the finished box

`pit_job::seal_inflow`, called in the end after the seal pass and again after the leftover pass:
- the box's fluid cells (the grader's scan);
- the fluid cells outside the box beside them, sides and above (`inflow_cells`);
- one dug block placed into each such entry (`seal_leaks`, the end's leak seal: `SEAL_ITEMS`, never the temporary block);
- then a wait of up to 45 s for the flow left in the box to drain.

Nothing happens when the box holds no water. r6 (`m24-r6g`) now passes: the end saw 185 wet cells with one entry, sealed it, and the
box drained (wetAfter 0). The box was then clean after two more end rounds (boxLeft 0), at 213 game min.

Code outside the pit is diagnostics only and is off unless `PIT_WATCH` is set (`world/store.rs`, `skills/mod.rs`, `bot.rs`).

### Result: sweep `m24-full1` on cc96bafb (the 30 lines of `mtd-b`'s plan.in, CAP 90 wall min, host load 100-250)

**mine_b: 24/30** (80 %, Wilson 63-90 %), against 23/30 in `mtd-b`. r6 is won, and every line that passed in `mtd-b` still passes.
`[det]` differs from `mtd-b` on s000, s002 (both still pass), s015 (still fails) and r6. Still failing: s010, s014, s015, s017, t4, t6 (causes as above).

| line | mtd-b (3d3f1a45) | m24-full1 (cc96bafb) | game s |
|---|---|---|---|
| mine_b-s000 | 1/1 | 1/1 | 6893 |
| mine_b-s001 | 1/1 | 1/1 | 5580 |
| mine_b-s002 | 1/1 | 1/1 | 7865 |
| mine_b-s003 | 1/1 | 1/1 | 5776 |
| mine_b-s004 | 1/1 | 1/1 | 7056 |
| mine_b-s005 | 1/1 | 1/1 | 5110 |
| mine_b-s006 | 1/1 | 1/1 | 5740 |
| mine_b-s007 | 1/1 | 1/1 | 5386 |
| mine_b-s008 | 1/1 | 1/1 | 8136 |
| mine_b-s009 | 1/1 | 1/1 | 5758 |
| mine_b-s010 | 0/1 | 0/1 | 14418 |
| mine_b-s011 | 1/1 | 1/1 | 7948 |
| mine_b-s012 | 1/1 | 1/1 | 9652 |
| mine_b-s013 | 1/1 | 1/1 | 5308 |
| mine_b-s014 | 0/1 | 0/1 | 14418 |
| mine_b-s015 | 0/1 | 0/1 | 14418 |
| mine_b-s016 | 1/1 | 1/1 | 8194 |
| mine_b-s017 | 0/1 | 0/1 | 14418 |
| mine_b-s018 | 1/1 | 1/1 | 5830 |
| mine_b-s019 | 1/1 | 1/1 | 7816 |
| real-mnb-q4 | 1/1 | 1/1 | 5688 |
| real-mnb-q5 | 1/1 | 1/1 | 4612 |
| real-mnb-q6 | 1/1 | 1/1 | 6168 |
| real-mnb-r4 | 1/1 | 1/1 | 6288 |
| real-mnb-r5 | 1/1 | 1/1 | 7846 |
| real-mnb-r6 | 0/1 | 1/1 | 12762 |
| real-mnb-s5 | 1/1 | 1/1 | 5592 |
| real-mnb-t4 | 0/1 | 0/1 | 14418 |
| real-mnb-t5 | 1/1 | 1/1 | 4822 |
| real-mnb-t6 | 0/1 | 0/1 | 14418 |
