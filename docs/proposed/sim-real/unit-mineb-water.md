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
