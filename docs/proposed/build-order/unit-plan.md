# Static build order: rules, linear planner, areas, dry-build verifier (units U1a-U3, TASK-20261212-097)

The order of a blueprint is computed before any bot moves, as one partial order over every cell, cut into areas with one queue each, and
judged by the Rust server's dry build. Design: `/mnt/data/forgeaip-play/msbuild/design/order.md` (units U1a, U1b, U1c, U2a, U2b, U3).
Code: `rust/aipbot/src/build/sequence/{edges,basins,machine_edges,static_order,areas,planfile,verify}.rs`, `dry.rs` (extended);
`aipbot sequence static|verify` (`sequence/mod.rs`). The job side does not use the plan yet (later unit: claim = queue pop).

## Rules (hard edges; `why` names in `edges::why`)

| rule | where | edge |
|---|---|---|
| support | edges | a block that needs the one under it (`needs_under`: wire, rails, torches, diodes, carpets, gravity blocks ...) after it |
| attachment | edges | wall torch, ladder, button, lever, hanging sign, down-pointing dripstone after the block it hangs on |
| click | static_order | an OR over the allowed faces (`click_mask`: the attached face, the floor, a hopper's output face, a log's axis, a slab's half); the neighbour that stands first becomes the click face and an edge |
| observer | edges, machine_edges | after its watched cell and that cell's neighbours (`watch_around`, only where no cycle); before its output cell and the parts beside it: an observer pulses once when placed (vanilla `updateShape` on its facing side); an observer holding up its watched cell (a comparator on it) is simply first |
| machine | machine_edges | a power source (redstone block, torch, lever on) after every part of its machine within `MR`=5 and the blocks a retracted piston there would push (up to 12): nothing is placed into a powered circuit; pistons are placed retracted, observers and diodes unpowered (`place_spec`) |
| piston heads | edges, machine_edges | heads (and moving pistons) are never steps (`Model::free`); a cell on a head waits for the sources near its piston (`head_gate`) |
| rails | machine_edges | `rails::plan_budget` (20k simulations per group) step chains, temporary rails as R/Q steps around the steps that need them |
| water | basins | per basin (6-connected water, flowing water, bubble columns, waterlogged blocks): every face neighbour, then a gate, then the buckets; a waterlogged block is placed dry and gets a bucket step; no temporaries within 1; flowing water and bubble columns are derived (judged at the end only). Nether portals use the same gate (frame first) |
| contents | edges | fill step after the container, before its last free face closes (the cell above for a chest) |
| temporaries | static_order | a cell with no click face after `DEFER`=12 waves gets temporary blocks: a bridge of up to 4 (breadth first) or a pillar of up to 64, never on no-temp cells (observer watched cells, beside water, scaffolding, temp rails); beside redstone only as a last resort and removed right after the cell; others are kept as click faces for any cell and removed at the end of their area |

Cycles left (observer rings, art rails) are broken at the open step with the fewest unmet predecessors and listed; cells with no click
face and no temporary are placed anyway and counted `unordered`. Both are in the PLAN line's `unordered`.

## Planner and areas

Kahn's algorithm over the step graph, ranks (wave, height, area), O((N+E) log N). Areas: k-d cut of the footprint into N, each plane at
the fewest crossing cell edges within 12 % of balance. Each area's queue is the global order restricted to it; a step's seam
dependencies are, per other area, the last queue index it waits for (through gates). Any interleaving that honours them is a linear
extension: it cannot deadlock (`verify::interleave` checks it).

## The owner's pipeline: `aipbot sequence plan --bots N` (plan file version 2, 2026-12-12 evening)

The owner's design replaces the straight-line equal split: blueprint -> dependency analyser -> order -> areas cut where dependencies are
shallow, balanced on difficulty -> seams scheduled so no bot waits long -> per area the placement procedure. Code (`sequence/`):
`areas_deep.rs`, `difficulty.rs`, `stance.rs`, `schedule.rs`, `planfile.rs`, `make2` in `mod.rs`. `--split equal` keeps the old split
as a baseline; `PLAN2_DEBUG=1` prints each round, the largest waits, the waits by edge kind and the critical path.

1. **Areas by dependency depth** (`areas_deep`): hard edges get a depth (deep: machine parts/sources, pushes, observers, rails, basins,
   waterlogging; medium: attachments, contents; shallow: support, click, temporaries). Areas are made of whole columns (a cell-level
   partition interleaved areas and left a quarter of the steps without a legal stance: forced 97k vs 28k). Columns joined by deep, then
   medium edges are united deepest / circuit-to-circuit / shortest first, up to 15 % of an area's difficulty per cluster; the clusters are
   cut by recursive x/z bisection at the least crossing edge weight within 5 % of balance; then connectivity repair and a diffusion
   balancer. A machine smaller than the cap is never cut (`order_plan2_deep_never_cuts_a_machine`); the storage hall's machines all
   touch, so on main storage the cap cuts about a third of the deep edges (`cut_deep`).
2. **Difficulty** (`difficulty.rs`, seconds): place 0.75 (+ circuit 0.5, + orientation 0.35), bucket 1.5, fill 4.0, temporary block or
   rail = place + dig 0.75, walking 0.25 per block. Place and walk are the owner's figures; the rest are estimates, not measured.
   Round 1 balances on this prior. Each later round charges every cell what it cost in the round before (its steps plus the
   temporaries, pillar blocks and walking before it), averages over rounds, and moves boundary clusters of the previous areas
   (`deep_from`): 5 rounds, the one with the lowest spread is kept. Spread = (max - min) / mean of the areas' `stats difficulty`.
3. **Stances** (`stance.rs`): per step the feet cell, greedy cover (most upcoming steps from one stance, nearest, ending toward the
   middle), standable at that point of the area's order; temporaries of the order count as the area's own blocks (pillar-jump: a
   temporary on the block under it is placed by jumping; dig-down from on top). `forced` = steps with no legal stance found.
4. **Seams** (`schedule.rs`): the N queues are simulated with the step durations (a step starts when its bot is free and every `b:i`
   it waits for is done). `reclick` first removes seams made by choice (a cell clicked on another area's block gets an own-area face
   that stands earlier). Mitigation rounds: `list_order` (a blocked bot takes the next step within 256 of its queue whose predecessors
   are done; the new global order = simulated starts) and `prioritise` (every node's deadline = its bot's unblocked time, lowered
   through successors; topological order by deadline); a round is kept when the finish time falls. Both give linear extensions
   (`consistent`), so the seams cannot deadlock. The graph's critical path is 600-1000 s on main storage: the waits come from the
   queue order and the imbalance, not from the dependencies.
5. **Crew size**: `--bots 1,8,12,16,24,32,50` plans each size and prints one PLAN2 line each.

PLAN2 line: `cells bots steps stances blocks_per_stance walk_per_block difficulty_min difficulty_max seam blocked_s_total
blocked_s_worst finish_s secs`, then `split spread blocked_share wait_max busy_s cut_deep forced pillars unordered stuck`.
`walk_per_block` = blocks walked per placed block (P, B); `blocked_s_worst` = the largest total wait of one bot; `blocked_share` =
blocked / busy over all bots; `secs` = wall time of the planner (`--threads`, default all cores).

## File format (`AIPORDER 1` and `2`, `planfile.rs` holds the full spec)

```
AIPORDER 1 / size sx sy sz / summary ... / temp_block NAME
area <a> <n> <x0> <z0> <x1> <z1>         then n lines, in order:
<K> <x> <y> <z> <face> [<b>:<i>,...]    K = P place, B bucket, F fill, T/U temp block on/off, R/Q temp rail on/off
                                        face = FACES index toward the clicked block (0 = down = the ground on layer 0), '-' none
                                        b:i = wait until area b has done its steps 0..=i
end
```

Version 2 (`aipbot sequence plan --bots N --out`): a `bots N` line after `size`; step lines `<K> <x> <y> <z> <face> <sx> <sy> <sz>
[<b>:<i>,...]` (sx sy sz = the stance feet cell; T with the stance on its own cell = pillar-jump, U with the stance on the cell above =
dig down from on top; the stance plan's own pillar blocks are T/U steps too); after each area's steps a comment `# stats steps=S stances=T walk=W
difficulty=D` (a comment since 2026-12-12 so the executor's reader `build/line/plan.rs`, which rejects unknown lines, skips it; the planner's reader still parses it). The reader takes both versions.

## PLAN2 numbers (2026-12-12 night, commit 0bd86621; owner's PC, `--threads 6`, nice 10, PC load ~19)

**`finish_s`, `blocked_*` and `difficulty_*` are the planner's MODEL (step durations from `difficulty.rs`, mostly estimates, simulated
queues), not a measurement of bots.** CPU = user+sys of the whole `aipbot sequence plan` process (`/usr/bin/time`).

| blueprint | bots | cells | steps | stances | blocks/stance | walk/block | difficulty min/max (spread) | seam | blocked_s total | blocked_s worst | blocked share | finish_s (model) | ideal busy/bots | forced | CPU s (wall s) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| CI-build deep | 4 | 1,899 | 9,597 | 6,589 | 1.46 | 7.24 | 2,189 / 3,332 (40 %) | 104 | 6,864 | 2,066 | 60.5 % | 5,197 | 2,836 | 86 | 16 (14) |
| CI-build equal | 4 | 1,899 | 10,039 | 7,089 | 1.42 | 7.19 | 1,390 / 3,816 (83 %) | 78 | 512 | 463 | 4.4 % | 3,865 | 2,912 | 67 | (in the test) |
| main storage | 1 | 295,561 | 717,985 | 355,653 | 2.02 | 5.94 | 1,130,844 (0 %) | 0 | 0 | 0 | 0 % | 1,130,844 | 1,130,844 | 21,428 | 62 (63) |
| main storage | 8 | 295,561 | 794,845 | 448,196 | 1.77 | 5.10 | 129,385 / 149,517 (14.3 %) | 16,690 | 309,049 | 43,105 | 27.4 % | 186,211 | 140,808 | 25,275 | 783 (228) |
| main storage | 12 | 295,561 | 817,143 | 479,196 | 1.71 | 5.26 | 85,742 / 108,343 (23.5 %) | 23,805 | 1,187,654 | 116,108 | 102.8 % | 206,994 | 96,273 | 27,021 | 770 (221) |
| main storage | 16 | 295,561 | 835,575 | 499,815 | 1.67 | 4.70 | 56,654 / 80,674 (34.1 %) | 28,049 | 440,716 | 33,280 | 39.1 % | 103,811 | 70,450 | 28,295 | 812 (226) |
| main storage | 24 | 295,561 | 856,925 | 523,320 | 1.64 | 4.43 | 40,762 / 52,015 (24.0 %) | 25,526 | 547,364 | 28,633 | 48.7 % | 75,067 | 46,803 | 27,232 | 613 (129) |
| main storage | 32 | 295,561 | 872,901 | 543,102 | 1.61 | 4.42 | 31,384 / 40,802 (26.6 %) | 27,577 | 483,040 | 19,069 | 42.6 % | 53,465 | 35,468 | 27,786 | 621 (140) |
| main storage | 50 | 295,561 | 857,739 | 528,263 | 1.62 | 4.02 | 18,785 / 28,613 (44.9 %) | 28,727 | 946,299 | 22,070 | 86.5 % | 43,393 | 21,875 | 27,813 | 688 (168) |

`walk/block` = the summed distance between consecutive stances of an area (over ALL its steps: temporaries T/U, pillars, places)
divided by the number of P/B steps; main storage at 12 bots has 260,198 T and 260,198 U steps besides 295,363 P, so most of the walking
is temporary work. `blocked share` = blocked / busy over all bots (can exceed 100 %).

**Targets.** Not met except where stated:
- difficulty spread within 10 %: NOT met at any crew size above 1 (best 14.3 % at 8 bots; 23-45 % elsewhere; CI-build 40 %).
- blocked under 2 % of bot time: NOT met (27-103 % on main storage; CI-build deep 60 %, worse than the equal split's 4.4 %).
- walk per block under 0.5: NOT met (4.0-5.9 main storage, 7.2 CI-build), an order of magnitude off.
- planning under 5 min CPU: met for CI-build (16 s) and 1 bot (62 s); NOT met for 8-50 bots (613-812 s CPU; 2.2-3.8 min wall on 6 threads).
- no stuck step and every order a linear extension: met at every size (`stuck=0`); `forced` 21-28k steps (7-9 % of P) carry a stance
  that is in reach but not standable.

**Crew size the model favours: 32** (finish 53,465 s = 14.9 h, bot time finish x bots = 1.51 x the 1-bot work); 16 costs about the same
(1.47 x) but takes twice as long (28.8 h); 50 finishes only 19 % sooner than 32 at 1.91 x; 8 is the cheapest (1.32 x) but takes 51.7 h;
12 is an outlier (blocked 103 %, slower than 8): the 12-area cut puts a long seam chain on one bot (`blocked_s_worst` 116k s).
Plan files for 8, 12, 16 and 24 bots: `/mnt/data/forgeaip-play/msbuild/plans/ms-b<N>.aiporder` (outside the repo); the first P step of
every 12-bot queue is within its first 210 steps. What the plan does not guarantee: `/mnt/data/forgeaip-play/msbuild/design/planner-open.md`.

## Numbers (2026-12-12)

| | CI-build (8 areas) | main storage (64 areas) |
|---|---|---|
| PLAN | cells=1899 steps=3491 temps=784 unordered=45 seam=160 secs=0.1 | cells=295561 steps=426125 temps=64708 unordered=967 seam=13644 secs=6.6 (7 s CPU, 440 MB) |
| width (bots 12 / 50) | 320 waves, schedule 36.8 % of ideal (a tall, narrow machine) | 184 waves, p50 434, neck < 50 for 57 waves, schedule 98.7 % of ideal |
| dry build | 58 faults, identical in round robin and 5 skewed random interleavings | see MAINSTORAGE below |

CI-build is NOT clean: check 1 (final state = blueprint, no unwanted change) is not met. Its residue (`order_plan_ci_build` holds it
at most 58 and fails if any interleaving differs from round robin): 15 art rails at y 1 (`rails::plan` finds no plan for them), 18 floating
scaffolding at y 318 (nothing in the blueprint holds that line), 8 observers and 4 shulker boxes moved by the flying machine's own
pistons, 8 NoClick (hoppers whose only click face comes later, one dropper, one wire).

MAINSTORAGE (`/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic`, sha256 fd88bec8..., never in the
repo): plan as above. Dry build per area (area + 2-cell halo, 12 threads): NOT passed. The full per-area run did not finish in 55 min
(a few areas tick to the settle limit at every step: clocks); a 12-area sample (0, 6, ..., 60, 63; 82,028 steps, 3 min) gave 15,474
raw faults: powered-rail shapes 8.4k (parallel tracks bend into each other; their groups exceed the 64 rails `rails::plan` takes, so
only 19 rail groups got chains), water leaving the area world 4.8k (a per-area artefact, excluded since), observers moved or broken
by pistons about 600, hoppers with no click face 35. Raw counts repeat a cell: a rail that fails stays not-standing and every later
change to it counts again; the `has` column of the TSV is the end-of-run state. `aipbot sequence verify ... --per-area --only ...
--faults-out PREFIX` writes every fault.

## Not covered

Rail groups over 64 rails (the main fault class on main storage); scaffolding hanging sideways (distance > 0: an attachment edge to its
distance - 1 neighbour is the fix, not done); temporary rails in blueprint cells filled later (`rails::plan`'s `free` allows them,
`add_rails` does not); the per-area replay is not in `order_plan_ci_build` (whole box + interleavings only).

Stances and access columns per step (design U2b/U7; `access.rs` is not run), container contents in the dry build (fill steps are
counted, not replayed), hopper locking by torches before contents, art-rail groups over 64 rails, the claim-as-queue-pop (U5/U6).
