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
