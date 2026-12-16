# Unit bp-place: placement states the builder could not produce, or produced wrong, in the owner's blueprints (TASK-20261214-098, 2026-12-14)

This unit fixed the `unplaceable_state` and placement-caused `wrong_cells` rows of the bp-survey (`unit-bp-survey.md`) and the bp-sizes ladders (`unit-bp-sizes.md`), and explains the rest. Several faults turned out to be in the Rust server's placement rules (`tools/sim`), not in the builder; both were checked against the decompiled vanilla 1.21.1 sources in `/mnt/data/forgeaip-play/vanilla/1.21.1/src`.

## How the rows were found

- The judge prints only the block name of what a wrong cell holds (`chest <- chest`). The held state therefore came from two other places:
  - the host's `parked place C after N tries: got <state>` lines;
  - the blueprints' palettes (a small reader over `scripts/sim/bp_stats.py`).
- Same-name wrong cells across the 52 survey runs, top ones:
  - chest 639;
  - light_gray_glazed_terracotta 191 (276w);
  - composter 73;
  - anvil 54;
  - cobblestone / stone_brick stairs 28 (iron farms);
  - repeater 7, plus a few each of rails, coral fans, glow lichen, slabs, fence gates, ladders and quartz stairs.
- Every builder click was compared with three things: the builder's model `rust/aipbot/src/build/vanilla.rs` `predict`, the server's `tools/sim/src/serve/place.rs` / `place_h.rs`, and the Java source.

## Fixed

| fault | where | vanilla | evidence before |
|---|---|---|---|
| Chest side click joins only while **sneaking**. The builder's model had the test inverted: a left half beside only its partner had no click, and a sneaked right half could join a foreign chest. | builder `vanilla.rs` `predict` | `ChestBlock.getStateForPlacement`: `direction2.getAxis().isHorizontal() && bl` (bl = isSecondaryUseActive) | CommandLeo: `parked: no stance` on the left half, `chest[type=right] has chest`; 639 `chest <- chest` in the survey |
| Anvil facing came out as the player's direction turned to face them; vanilla turns it clockwise. | server `place.rs` `placement_head` (family `anvil`) | `AnvilBlock`: `getHorizontalDirection().getClockWise()` | 276w: 54 `anvil <- anvil`, `got anvil[facing=south]` (CI-build) |
| Glazed terracotta and chiseled bookshelf had no family on the server, so they always got the default `facing=north`. | server `place.rs` (`facing_opposite`) | `GlazedTerracottaBlock`, `ChiseledBookShelfBlock`: `getHorizontalDirection().getOpposite()` | 276w: 191 wrong, `got light_gray_glazed_terracotta[facing=north]` x20; vincent-77: `white_glazed_terracotta[facing=north]` x10 |
| Repeaters, comparators and redstone dust need a sturdy top below. The server asked for a "solid" block, so it refused them on a top slab. | server `place.rs` `place` (`solid` for `down`) | `DiodeBlock.canSurvive` = `canSupportRigidBlock`; `RedStoneWireBlock.canSurviveOn` = `isFaceSturdy(UP)` or a hopper | 1.13 Smart Hopper sorter: `repeater` over `quartz_slab` `got minecraft:air` after 8 tries |
| Coral fans and skulls / heads (`StandingAndWallBlockItem`) were always the floor block on the server, and the builder had no model for them (no click gave the wall fan or the wall head). | server `place_h.rs` `placement_wall`; builder `vanilla.rs` `predict`, `rules.rs` `wall_attach` | `BaseCoralWallFanBlock`, `WallSkullBlock`, `SkullBlock` (rotation = `convertToSegment(yRot)`) | 151 coral wall fans in 4 blueprints (`tube_coral_wall_fan <- air`), 22 wall heads and skulls (`place wither_skeleton_wall_skull: ?`) |
| Grindstone (face-attached, survives anywhere) was handled as a plain block. | server `place.rs` `placement_attached_head`; builder `predict` | `GrindstoneBlock.canSurvive` = true, `FaceAttachedHorizontalDirectionalBlock` | 2 cells |
| A fence gate opened from its far side turns round. The fix clicks ignored the recipe's `look_h` and looked at the hit point. | builder `drive/work.rs` (`fix_opts`), `place.rs` `aim_along` | `FenceGateBlock.useWithoutItem`: opening sets `FACING` to the player's direction when it was the opposite | iron-farm-34-nether-side-main: `clears birch_fence_gate (wants birch_fence_gate)` x8, 5 `birch_fence_gate <- birch_fence_gate` |

Tests:
- Builder: `vanilla::tests::chest_side_click_joins_when_sneaking` and `wall_fans_heads_and_grindstones`.
- Server: `serve::place::tests::bp_place_families` and `diodes_and_dust_stand_on_top_slabs`.
- Checks run, all passing:
  - `cargo test --release --lib build::` (104 passed);
  - `--test build_place_l3 --test builder_unit` (JS parity, unchanged);
  - `serve::place` in tools/sim (18 passed);
  - `cargo clippy --lib -D warnings`.

**Not run:** the server's differential test and `scripts/pc/validate.sh`. The server changes touch only placement by a player click (anvil, glazed terracotta, chiseled bookshelf, coral fans, skulls, grindstone, diodes on non-solid sturdy tops). `[det]` hashes of runs that place those blocks will change.

## Before -> after (Rust server, judge on)

| run | before | after |
|---|---|---|
| CommandLeo_Precision_Hybrid_Box_Loader (39 blocks, 1 bot) | finished 8.6 min, 2 wrong (`chest[type=left] has air`, `chest[type=right] has chest`), stacks 19/19, class unreachable | **finished 7.2 min, 0 wrong, stacks 19/19: built** |
| 276w world eater, crop z 0-19 (`REGION=0,0,0,57,14,19`, 4 bots, 40 min) | whole run: 191 `light_gray_glazed_terracotta <- same`, 53 `anvil <- same` | 0 same-name wrong anvils or glazed terracotta (1 of each never tried); 146 wrong, all pistons / slime / observers / untried |
| iron-farm-34-nether-side-main (1213 blocks, 4 bots, 70 min) | 247 wrong; chest: 56 `<- chest`, 47 `<- air`, 9 `<- packed_mud` | 108 wrong (chest fix only); chest: 15 `<- chest`, 7 `<- air`, 8 `<- packed_mud`; fence gate 5 `<- same` |
| the same, rerun with the fence-gate fix (`bpp4`) | as above | 131 wrong (46 of them `air <- packed_mud`: temporary blocks left at the stall, which vary run to run); chest the same 30; fence gate 2 `<- same`, 7 clears. **The gate fix is not confirmed:** both wrong gates had been placed wrong earlier, and their clear tasks were parked (`no way to the stance`, `no stance`). The log does not show the state they held. |

Runs: `/mnt/data/forgeaip-play/t26/out/msbench-pc/1214-093056-b1-bpp1-*`, `1214-094229-b4-bpp2-*`, `1214-094834-b4-bpp3-*`, `1214-104349-b4-bpp4-*`.

## Explained, not fixed (with the reason and where the fix belongs)

- **`waterlogged=true` targets** (the largest class left): about 770 cells in the survey blueprints and 3 461 in water-base main storage. Examples are the iron farms' stairs (28 wrong, `parked ... got cobblestone_stairs[...,waterlogged=false]`), rails, ladders, quartz stairs and slabs.
  - `rules.rs` sets `Recipe.waterlog`, but nothing on the shipped path reads it, in Rust or in JS.
  - The block is placed dry, the read-back (`drive/pure.rs` `HoldKind::Want`) sees `waterlogged=false`, and the cell is cleared and re-placed until it is parked after 8 tries.
  - The fix is a second step, a water bucket used on the block itself (BucketItem places into a `LiquidBlockContainer`). It needs:
    - the dry state accepted as an interim in the hold check and the survey (`survey.rs` `clicks_for`, or a `pour` task on a waterloggable block);
    - a `pour` aimed at the block rather than at a neighbour's face (`drive/work.rs` `pour`);
    - water buckets in the stock (`scripts/t26/build_t.js`, which counts no bucket for a waterlogged cell) and a refill.
  - The `sequence/` planner already splits place and bucket (`sequence/edges.rs`).
  - It spans survey, drive and the harness's stock, so it is left as its own unit.
- **Composter `level`**: 73 wrong in 28 blueprints, `parked: got composter[level=0]`.
  - A composter's level comes only from composting items, with a random chance per item (`ComposterBlock.addItem`); no click places it.
  - The builder would need a repeat-until-level use step with compostables in stock.
  - Until then, any composter with level > 0 cannot be built.
- **easy-vil-farm** (the survey's one `unplaceable_state` row): 54 `farmland <- air`, 21 `farmland <- dirt`, 82 `wheat <- air`.
  - Farmland turns back to dirt when it has no water within 4 and no crop on it (`FarmBlock.randomTick`), and when something falls on it (bots walking over the field).
  - Wheat (`wheat_seeds`) survives only on farmland, so it fails with it.
  - These are not placement rules: the field needs its water first, then its seeds right after the farmland, and no walking on it (crew and order, `drive/`).
- **Left chest halves with no click** (the remaining 30 chest cells of nether-side-main): `parked: no stance ... way:12` with up, down and the other side all chests or hoppers.
  - Every neighbour except the partner is interactive (sneak, so no join), and the partner's face is seen only through the cell. That is a stance and ray question (`job/claim.rs`, the stance search), not a state rule.
  - In vanilla, too, only a sneaked click on the partner's side gives that half.
- **Coral fans lost when dug**: dead coral fans drop nothing without silk touch, so a fan dug by an untemp (`dig dead_tube_coral_wall_fan ... untemp`) is gone: `out of stock: dead_tube_coral_fan` in the 276w crop. The fault is the dig (pistons / untemp), not the placement.
  - Live coral without water (`tube_coral_wall_fan[waterlogged=false]`) turns into dead coral in the game itself, so such cells cannot stay as drawn.
- **Skull and head rotation**: only the multiples of 4 (the four exact looks) are reachable; the 4 standing `player_head` cells. A wall head's "not replaceable" block behind is modelled as a sturdy one on both sides.
- **`command_block`** (5 cells): a survival player cannot place it. Out of scope.
- **Glow lichen, sea pickles, snow layers**: the survey's same-name wrongs are `out of stock` or untried (`clear glow_lichen: ?`), not a placement state. The lichen's faces need one click per face (`MultifaceBlock`), which the builder does not model. 46 cells in 5 blueprints, left.
- **`repeater <- repeater`** (7): delay fixes exist (`survey.rs` `clicks_for`); the cells were left untried at the end (`place repeater: ?`), not placed wrong.
- **bp-sizes `wrong_cells` rows** (main-storage slices): their wrong kinds are observers, hoppers, chests, rails and redstone parts. The chest and diode faults above are part of them; the rest are untried or `no stance` cells (bpfix-reach, bpfix-machines) and container contents (bpfix-load).
