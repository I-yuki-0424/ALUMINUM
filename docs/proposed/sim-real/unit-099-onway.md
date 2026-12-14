# Unit 099-onway: placing claimed cells on the way to the stance (TASK-20261214-099 t5, 2026-12-14)

A bot of the default builder now places blocks while it walks or climbs to a claim's stance, without stopping or slowing the walk. The owner's words: "Ordinary players place blocks while moving; they rarely stop every time."
Branch `u099-place-on-the-way`, code `eab31d8d`. Status: **on the whole blueprint the branch places 29 % more than main and no region falls more than 5 %; the simulated CI gives the same verdict as main on all 11 tests, so the switch is ON by default** (`BUILD_ONWAY=0` turns it off; see "Default").

## What it does

`rust/aipbot/src/build/drive/onway.rs`. `work` arms the hook with the claim's `place` tasks before `mv.goto` and disarms it afterwards (`drive/work.rs`).
On every tick of the mover's `walk_to` and `climb_to` (`mover/moves.rs`: one `self.hooks.walk_tick(..)` line in each loop, after the keys are set; the trait method is in `mover.rs`), `DriveHooks::walk_tick`
(`drive/hooks.rs`) calls `onway::tick`. Each tick that call does two things:

- It checks earlier on-the-way clicks against the server's block updates: `onwayTook` when the cell now matches, `onwayMiss` after 1.5 s without a match.
- It tests up to 3 of the nearest candidate cells, using the eye where the body is this tick (`place::ways` with `WaysOpts.eye`). It clicks the first cell that meets every condition below.

A cell is clicked only if all of these hold:
- It is still this bot's claim.
- It is empty or replaceable, and is not fluid.
- It has no property that a later click must set, and needs no `room`.
- Its item is not a bed, door, bucket, redstone or a connecting item.
- The item is in the pack.
- It is not in any body, and not on any bot's planned route.
- It is not on or just above (up to two cells) this bot's own pillar that is still standing (ledger `pillar`, not released).
- It does not shut a bot in or close a bot in (the batch loop's `shuts_in_at` and `closes_in`).
- `ways` finds a ray: vanilla reach (`place::REACH`) to the hit point, a face to click, and a free line of sight.
- The way needs no sneak, no lean and no under-the-feet click.

The click goes out in the same tick's input frame, in this order:
1. A look packet with the rotation the click needs.
2. `block_place`, using the mover's own sequence.
3. The swing.
4. A look packet with the rotation the walk had, so the walk's steering and its next movement packet are unchanged.

A held-item swap is undone in the same tick.

Nothing is recorded as done on the way. The cell stays in the claim. At the stance the batch loop finds it built (`S::matches`, then `Done { ok: true }`), which is the same path as for a cell that is already right. If the server did not take the click, the batch loop places the cell as before.
With the switch off the hook is never armed: `tick` finds no walk and returns, so main's behaviour is unchanged.

Not done: the brief's optional "one more cell from the crew's ready set that no other bot claims". Only the walking bot's own destination claim is a candidate.

## Measurements

Bench: `scripts/sim/msbench.sh`, blueprint `mainstorage-Original-ver1.litematic`, 12 bots, 30 game minutes.
- **main**: `c195a931`, run in a detached worktree.
- **branch**: `eab31d8d` with `BENCH_ENV=BUILD_ONWAY=1`.

The bench is deterministic. Base ran on both machines: PC run `1214-180554-b12-u099b1` and VPS tag `u099p5`. The two lines are identical except `wall_s`, so the second run is a repeat, not an independent sample.
Branch ran on the VPS (tag `u099p5v`, `[det] 5c983e86198bfae1`). Its PC run (`1214-182445-b12-u099p5`) could not be collected: the PC stopped answering ssh during the session.

### Whole blueprint

| arm | placed | steady (blocks / bot-min) | rate | walk + climb s (share of 12 x 1800 bot-s) | place s (share) | temps per block | on the way: click / took / miss |
|---|---|---|---|---|---|---|---|
| main | 4,379 | 16.56 | 12.16 | 4,992 + 2,385 = 7,377 (34.2 %) | 3,457 (16.0 %) | 0.86 | - |
| branch | **5,655 (+29.1 %)** | **21.39 (+29.2 %)** | 15.71 | 4,242 + 2,482 = 6,724 (31.1 %) | 3,802 (17.6 %) | 0.51 | 286 / 284 / 1 |

Only 284 cells were placed on the way, but placed rose by 1,276. Most of the gain is therefore indirect. The temporaries per block fell from 0.86 to 0.51: cells placed on the way stand before the stance is reached, so the batch needs fewer bridge and pillar temporaries.
Which effect dominates was not taken apart. `right=` in the line comes from the build's last survey, which is stale in these runs (7,461,638 vs 7,460,527), so it does not show correctness.

### Regions R1..R6 x 12 (`scripts/sim/msbench-set.sh` boxes, 30 game min, all on the VPS)

Base R1, R2, R4, R5 and R6 come from the base set `msbench-set/u099-base` on the PC. Base R3 was run on the VPS (tag `u099b3`) because the set's R3 never got a PC slot. Branch runs: `msbench-set/u099-onway/runs/`.

| region | main placed | branch placed | change | main steady | branch steady | on the way click / took / miss |
|---|---|---|---|---|---|---|
| R1 plain | 1,850 | 1,822 | -1.5 % | 5.42 | 5.33 | 191 / 184 / 7 |
| R2 high cells | 3,125 | 3,195 | +2.2 % | 9.15 | 9.35 | 149 / 147 / 2 |
| R3 rails | 2,626 | 2,565 | -2.3 % | 7.78 | 7.60 | 95 / 84 / 11 |
| R4 sorter row | 2,267 | 2,413 | +6.4 % | 6.63 | 7.06 | 52 / 46 / 6 |
| R5 machine | 1,691 | 1,842 | +8.9 % | 5.04 | 5.49 | 152 / 144 / 8 |
| R6 water | 3,109 | 3,101 | -0.3 % | 9.12 | 9.09 | 80 / 75 / 5 |

No region falls more than 5 %. R1, R3 and R6 fall slightly (-0.3 % to -2.3 %).
R3 has the most misses per click (11 of 95). The cause of the small falls was not taken apart; they are within what one deterministic seed per arm can show.

## Check

`DIRTY=1 RUST_ON=vps scripts/pc/rust.sh run 'cd rust/aipbot && cargo test --release -q build'`: rc 0. The largest group is 119 passed, 2 ignored (the two planner tests already `#[ignore]`d on main), and every other group passes.
The PC attempt (`RUST_ON=pc`) produced no output for an hour and was stopped. `RUST_LOCK_WAIT` is not on this branch yet (t14).
After the merge with main and with the switch on by default, `DIRTY=1 scripts/pc/rust.sh run 'cd rust/aipbot && cargo test --release -q build'` (auto host) gave rc 0. The largest group is 127 passed, 2 ignored, and every other group passes.

## Default

**On by default** (`onway::on()` is true unless `BUILD_ONWAY=0`), decided by the simulated CI on 2026-12-14. Both runs used test world 9, seed set fixed, Rust bot host:
- **switch on**: `REF=origin/stage-u099-onway CI_ENV="BUILD_ONWAY=1" LABEL=onway-on scripts/sim/ci.sh`. This is the branch merged with main, `0b715ad8`, run `simci-1214-2257-0b715ad8-onway-on`.
- **main**: `REF=origin/main LABEL=onway-main`, `241a1900`, run `simci-1214-2305-241a1900-onway-main`.

| test | main | switch on | `[det]` |
|---|---|---|---|
| move_b | PASS 1/1 | PASS 1/1 | equal |
| mine_b | PASS 1/1 | PASS 1/1 | equal |
| tags | PASS 2/2 | PASS 2/2 | equal |
| place_a | PASS 4/4 | PASS 4/4 | equal |
| place_b | PASS 1/1 | PASS 1/1 | equal |
| move_n | PASS 4/4 | PASS 4/4 | equal |
| move_a | PASS 4/4 | PASS 4/4 | equal |
| container_b | PASS 1/1 | PASS 1/1 | equal |
| build_t | PASS 1/1, 0 wrong | PASS 1/1, 0 wrong | equal |
| place_c | FAIL 0/1, 1,156 wrong | FAIL 0/1, 1,156 wrong | equal |
| build_ci | FAIL 0/1 (timeout), 1,051 wrong | FAIL 0/1 (timeout), 974 wrong | differs |

Both runs pass 9 of 11 tests, and no test that passes on main fails with the switch on.
Only build_ci uses the builder's walk to a claim's stance, so it is the only test whose hash changes. In that run the bots made 54 clicks on the way; 53 took and 1 missed. The test still times out on both arms, but it ends with 77 fewer wrong cells.
place_c and build_ci already fail on main; their causes are unrelated to this unit.

## Outside the brief's file list

- `mover/moves.rs` has two inserted lines, one each in `walk_to` and `climb_to`, not one.
- `mover.rs` gains the trait method `MoverHooks::walk_tick`, which does nothing by default.
- `place.rs`: `aim_of` is now `pub`, and `WaysOpts.eye` was added.

No mover logic was changed.
