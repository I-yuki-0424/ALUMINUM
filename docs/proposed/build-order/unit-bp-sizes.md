# Blueprint size ladders: the owner's main-storage folder on the Rust server (TASK-20261214-098, unit bp-sizes)

How large a piece of each main-storage blueprint the builder gets right on the Rust server, and at what rate; measurement only, no code changed.

Data: the PC's `schematics/main-storage/` (7 top-level `.litematic`, 10 in `main-storage-temp/`, and the folder `The Ultimate Storage`), synced read-only to `/mnt/data/forgeaip-play/schematics/pc-20261214/main-storage/` (not in the repo). Results, logs and helpers: `/mnt/data/forgeaip-play/t26/out/bp-sizes/` (`results.tsv` one line per run, `run-*.txt`, `dry/`, `lane2.sh`, `gen.py`).

## How it was measured

- **Dry build** per file: `aipbot sequence static` (plan: cells, areas, steps, temps) and `aipbot sequence verify --threads 2`, capped at 20 min (`verify_exit=124` = no result in the cap; the big storages do not finish, as the 12-12 note says).
- **Rung run**: `MS_LITEMATIC=<file> REGION=<centred crop, full height> JUDGE=1 MSBENCH_ON=pc scripts/sim/msbench.sh`, 4 bots for crops up to 32 wide and for small whole builds, 12 bots for 64 wide and the whole-12 runs, `GAME_MIN` 60 (30 for the whole-12 runs), `STALL_MIN=5`, `CAP` of at most 30 wall minutes for every run started after the first pass (the first pass used 30/45/90). Crops are `width x full height x width`, centred (`REGION=x0,0,z0,x1,H-1,z1`).
- Ladders are run on the PC only (at most 2 runs at once), one design per lane. The rule "stop a ladder at its first failing rung" was applied in the first pass; in the second pass every requested rung was run anyway (the 16-wide rung of every large design already failed the judge), so rows past the first failing rung are extra data on size and rate, not a claim that those sizes are built correctly. "Largest size built" always means the largest rung with state done, 0 wrong cells and 0 wrong contents.

## What the numbers mean (read before using them)

- **`right=` in the MSBENCH line is the builder's own count**, not the judge's: it counts every cell (air included) that the builder believes matches (7,460,527 on the 369 x 57 x 369 whole run is about all of its cells). It is not a correctness measure and is not used in the tables. `placed` is the number of blocks the builder placed (not that they are right); `blocks/bot-min` is `rate=` = placed / (bots x game minutes).
- **Correctness comes only from the judge line** (`[judge] N cells checked; WRONG M {...}` and `[judge] contents: N containers checked; WRONG M`), read from the server at the end of the run (`JUDGE=1`), and copied into `results.tsv`. "judged" = cells checked (all cells of the crop, air included), "wrong cells" = cells that differ from the blueprint in what the world decides (power, connections, flow), "contents wrong" = containers whose contents differ. The judge line is not part of the MSBENCH line; if it is missing for a row the cell shows `-`.
- A run ends at `GAME_MIN`, at the stall rule, or at the CAP. **Cells the builder had not reached when the run ended count as wrong**, so a run that ended early (`stalled`, `capped`) cannot be built; a `done` run with wrong cells is the more telling failure (the wrong kinds: observers, hoppers, chests, rails, redstone parts, i.e. state that needs power or neighbours, and containers without their items).
- The judge does count contents (containers checked/wrong), but every container tested so far was wrong, including in designs where the cells are almost right: the builder's contents did not hold (`contents_wrong` is then a builder gap, not a size effect; fixed on 2026-12-16 after these runs, `unit-sweep.md` "Container contents"). The sibling task bp-survey extends the judge.
- State `done` = the run reached `GAME_MIN` without stalling; it does not mean the blueprint is finished.

## Failure classes

load_error, plan_fault, out_of_stock, unplaceable_state, unreachable, stall, circuit_fired, contents_wrong, wrong_cells, timeout, built (as in the sibling survey). One class per row: stall > wrong_cells > contents_wrong > timeout.

## Whole-blueprint 12-bot runs (water-base, Original-ver1): load_error, harness

Both runs ended `rc=1`, test exit 134, no MSBENCH line, no progress line. Cause, same in both logs (`/mnt/data/forgeaip-play/t26/out/msbench-pc/1214-045550-b12-bc0870065d77/msbench-fixed.log`, `.../1214-053932-b12-bc0870065d77/msbench-fixed.log`): `FATAL ERROR: Reached heap limit Allocation failed - JavaScript heap out of memory` at 2,0 GB (`Mark-Compact 2009.0 (2095.8) -> 1997.3 (2096.5) MB`), after 2,806 s (water-base) and 334 s (Original-ver1). It is the Node harness (`build_t.js` loading and diffing the whole blueprint), not the builder, and the heap is Node's default 2 GB with no knob in `msbench.sh`/`msbench-pc.sh` (`BENCH_ENV` only carries `build_t.js` arguments). A rerun would end the same without a code change, and this task changes none, so they were **not rerun**. The 16-wide crops of the same files run fine; the 32 and 64 rungs below show where the harness heap or the builder first gives out.

## Phase 2 (bpfix-load): the load_error rows

- **whole12 (node heap):** fixed in the harness. `msbench.sh` / `msbench-pc.sh` take `NODE_HEAP=<MB>` (NODE_OPTIONS=--max-old-space-size in the test container; raise CI_MEM with it).
  - Original-ver1 was rerun with `NODE_HEAP=12288 CI_MEM=20g`, 12 bots, GAME_MIN 15. It ran to the end: the judge checked all 8 169 660 cells and 3 236 stacks, with no OOM.
    - The class is now **timeout**: 1 554 placed, 294 956 cells wrong (not yet placed), stacks 1/3236 (renamed 0/724, out of scope: unit-bp-survey.md phase 2).
    - Run: `/mnt/data/forgeaip-play/t26/out/msbench-pc/1214-102845-b12-b9o-*`.
  - water-base was not rerun. It has the same cause and the same fix, and the PC slots were kept for the survey's rows.
- **The Ultimate Storage:** out of scope. It is a world save, not a blueprint (below).

## The Ultimate Storage: load_error, not a blueprint

`main-storage/The Ultimate Storage/` is a Minecraft world save (level.dat, region/, datapacks/, scripts/*.sc); it holds no `.litematic`, `.schem` or `.nbt`. Nothing to build or judge: **load_error**, evidence: `find "The Ultimate Storage" -name '*.litematic' -o -name '*.schem*' -o -name '*.nbt'` prints nothing.

## Pyra Unstackable Sorters: the stuck run

The first Pyra run sat in `slot 1 of 7` for 140 minutes (PC job `1214-051121-b4-bc0870065d77`, never got a slot while another job held the PC); it was cancelled (the wrapper's own cancel: the job's process group and its named container) and Pyra was rerun with a CAP of 30 min, see its row.

## Designs

### Pyra Unstackable Sorters

- box 23x9x30; plan: 1347 cells, 64 areas, 2488 steps, 546 temps; dry `aipbot sequence static` ok; verify 218 faults {Disturbed:10,Final:3,NoClick:33,Outside:170,Spill:2}.
- runs: none yet

### Displacement Set PEIS 3.2

- box 21x43x39; plan: 6526 cells, 64 areas, 10213 steps, 1777 temps; dry `aipbot sequence static` ok; verify 1288 faults {Disturbed:54,Final:197,NoClick:41,Outside:948,Refused:3,Spill:45}.
- runs: none yet

### IL002_Main_Storage_1.21.11_Item_Layout

- box 101x39x132; plan: 2568 cells, 64 areas, 9101 steps, 2851 temps; dry `aipbot sequence static` ok; verify 67 faults {Disturbed:11,NoClick:19,Outside:3,Refused:34}.
- runs: none yet

### main-storage-temp/encorder

- box 25x32x46; plan: 5131 cells, 64 areas, 8965 steps, 1809 temps; dry `aipbot sequence static` ok; verify 341 faults {Disturbed:38,NoClick:28,Outside:229,Refused:45,Spill:1}.
- runs: none yet

### main-storage-temp/temp-temp1

- box 12x27x2; plan: 304 cells, 24 areas, 616 steps, 155 temps; dry `aipbot sequence static` ok; verify PASS, 0 faults.

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| whole | 4 | stalled | 648 | 25 | 2 | 290 | 1.74 | 41.6 | 230 | stall |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: whole: **stall**, evidence: `state=stalled; judge 25/648 wrong; contents 2/2 wrong (also wrong cells)`

### main-storage-temp/temp-original

- box 13x30x2; plan: 334 cells, 26 areas, 640 steps, 153 temps; dry `aipbot sequence static` ok; verify PASS, 0 faults.

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| whole | 4 | stalled | 780 | 54 | - | 306 | 2.66 | 28.8 | 145 | stall |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: whole: **stall**, evidence: `state=stalled; judge 54/780 wrong (also wrong cells)`

### main-storage-temp/temp-mainstorage-upperonly

- box 26x18x2; plan: 508 cells, 48 areas, 962 steps, 225 temps; dry `aipbot sequence static` ok; verify PASS, 0 faults.

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| whole | 4 | stalled | 936 | 41 | 4 | 468 | 2.61 | 44.8 | 208 | stall |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: whole: **stall**, evidence: `state=stalled; judge 41/936 wrong; contents 4/4 wrong (also wrong cells)`

### main-storage-temp/temp-original-1slice

- box 26x30x2; plan: 686 cells, 44 areas, 1446 steps, 378 temps; dry `aipbot sequence static` ok; verify 4 faults {Disturbed:4}.

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| whole | 4 | done | 1560 | 114 | 4 | 642 | 2.67 | 60.0 | 269 | wrong_cells |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: whole: **wrong_cells**, evidence: `state=done; judge 114/1560 wrong; contents 4/4 wrong (also contents wrong)`

### main-storage-temp/temp-sloce-bace

- box 27x29x4; plan: 900 cells, 51 areas, 1967 steps, 511 temps; dry `aipbot sequence static` ok; verify 355 faults {Disturbed:4,NoClick:26,Outside:325}.

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| whole | 4 | done | 3132 | 251 | 19 | 664 | 2.77 | 60.0 | 267 | wrong_cells |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: whole: **wrong_cells**, evidence: `state=done; judge 251/3132 wrong; contents 19/19 wrong (also contents wrong)`

### main-storage-temp/storage-slice-c3-bulk-2-2

- box 26x26x4; plan: 1293 cells, 60 areas, 2103 steps, 401 temps; dry `aipbot sequence static` ok; verify 12 faults {Disturbed:11,NoClick:1}.

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| whole | 4 | done | 2704 | 286 | 4 | 1001 | 4.17 | 60.0 | 314 | wrong_cells |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: whole: **wrong_cells**, evidence: `state=done; judge 286/2704 wrong; contents 4/8 wrong (also contents wrong)`

### main-storage-temp/storage-slice-c3-bulk-4-2-double

- box 26x26x4; plan: 1301 cells, 60 areas, 2139 steps, 415 temps; dry `aipbot sequence static` ok; verify 12 faults {Disturbed:12}.

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| whole | 4 | done | 2704 | 347 | 4 | 941 | 3.92 | 60.0 | 266 | wrong_cells |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: whole: **wrong_cells**, evidence: `state=done; judge 347/2704 wrong; contents 4/8 wrong (also contents wrong)`

### main-storage-temp/storage-slice-c3-bulk-4-2-single

- box 25x27x4; plan: 1294 cells, 60 areas, 2186 steps, 442 temps; dry `aipbot sequence static` ok; verify 12 faults {Disturbed:12}.

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| whole | 4 | stalled | 2700 | 496 | 6 | 917 | 4.21 | 54.4 | 306 | stall |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: whole: **stall**, evidence: `state=stalled; judge 496/2700 wrong; contents 6/8 wrong (also wrong cells)`

### Krebs Main Storage System

- box 114x101x109; plan: 90526 cells, 64 areas, 129873 steps, 18598 temps; dry `aipbot sequence static` ok; verify capped at 1200 s without result (verify_exit=124).
- runs: none yet

### ms_Self_Assigning_SuperBulk

- box 33x52x122; plan: 64839 cells, 64 areas, 91222 steps, 12972 temps; dry `aipbot sequence static` ok; verify capped at 1200 s without result (verify_exit=124).

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| 16 | 4 | stalled | 13312 | 4413 | 32 | 1986 | 12.25 | 40.5 | 269 | stall |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: 16: **stall**, evidence: `state=stalled; judge 4413/13312 wrong; contents 32/32 wrong (also wrong cells)`

### main-storage-temp/mainstorage-doubnle-192

- box 25x27x165; plan: 54571 cells, 64 areas, 77526 steps, 11454 temps; dry `aipbot sequence static` ok; verify 127 faults {Disturbed:70,Final:24,Refused:33}.

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| 16 | 4 | done | 6912 | 1243 | 6 | 2562 | 10.68 | 60.0 | 267 | wrong_cells |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: 16: **wrong_cells**, evidence: `state=done; judge 1243/6912 wrong; contents 6/6 wrong (also contents wrong)`

### water-base-main-storage

- box 163x72x339; plan: 183952 cells, 64 areas, 273425 steps, 40139 temps; dry `aipbot sequence static` ok; verify capped at 1200 s without result (verify_exit=124).

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| 16 | 4 | done | 18432 | 3713 | 258 | 1091 | 4.55 | 60.0 | 330 | wrong_cells |
| whole12 | 12 | no line | - | - | - | - | - | - | 2621s | load_error |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: 16: **wrong_cells**, evidence: `state=done; judge 3713/18432 wrong; contents 258/282 wrong (also contents wrong)`

### mainstorage-Original-ver1

- box 369x60x369; plan: 296319 cells, 64 areas, 430559 steps, 66537 temps; dry `aipbot sequence static` ok; verify capped at 1200 s without result (verify_exit=124).

| size | bots | state | judged | wrong cells | contents wrong | placed | blocks/bot-min | game min | wall s | class |
|---|---|---|---|---|---|---|---|---|---|---|
| 16 | 4 | done | 15360 | 377 | 8 | 934 | 3.89 | 60.0 | 356 | wrong_cells |
| whole12 | 12 | no line | - | - | - | - | - | - | 372s | load_error |
| whole12 (phase 2, `NODE_HEAP=12288 CI_MEM=20g`, GAME_MIN 15) | 12 | done | 8169660 | 294956 | 973 of 974 | 1554 | 8.63 (steady 18.43) | 15.0 | 4314s | timeout (was load_error) |

- largest size built correctly (state done, 0 wrong cells, 0 wrong contents): **none**
- first failing rung: 16: **wrong_cells**, evidence: `state=done; judge 377/15360 wrong; contents 8/8 wrong (also contents wrong)`

## Across designs

(see the section below; filled in from the rows above)

## Reruns with the chest placement fix of unit bp-reach (held back; causes in `unit-bp-reach.md`)

| design | size | state before -> after | wrong cells before -> after | placed before -> after | pocket escapes |
|---|---|---|---|---|---|
| main-storage-temp/temp-temp1 | whole | stalled -> stalled | 25 -> 25 (chests 6 -> 0) | 290 -> 307 | 0 -> 0 |
| main-storage-temp/temp-original | whole | stalled -> stalled | 54 -> 78 (chests 18 -> 4) | 306 -> 260 | 0 -> 6 |
| main-storage-temp/mainstorage-doubnle-192 | 16 | done -> done | 1243 -> 1659 (`chest <- chest` 61 -> 48) | 2562 -> 2362 | 7 -> 189 |
| ms_Self_Assigning_SuperBulk | 16 | stalled -> **done** | 4413 -> 4075 | 1986 -> 2270 | 17 -> - |

No ladder went a rung higher. The fix is reverted on the branch: chests placed first wall in the hoppers on them and the crew. Largest size built correctly: still none for every design (containers are never filled).

## After the fixes (2026-12-14)

Rerun of the ladders on the fixed main: for each design the first failing rung and the next one up (the 32-wide crops of the large designs, the whole-12 runs), with the judge on, `MSBENCH_ON=pc`, the commands recorded above (`MS_LITEMATIC=<file> REGION=<crop> JUDGE=1 scripts/sim/msbench.sh`), 4 bots, `GAME_MIN` 60 (15 for the whole-12 runs). Results: `/mnt/data/forgeaip-play/t26/out/bp-sizes/after-1214/results.tsv` and `run-*.txt` (the full judge lines are in each run's `.dir` result directory). The first pass is `/mnt/data/forgeaip-play/t26/out/bp-sizes/results.tsv`. State `done` means the game minutes ran out, not that the blueprint is complete.

### Plainly

- **No rung of any design builds correctly.** Every rerun has wrong cells, and every large-design rung has many: `ms_Self_Assigning_SuperBulk` 32 wide: 14,591 of 53,248 cells wrong; `water-base-main-storage` 32 wide: 13,126 of 73,728; `mainstorage-doubnle-192` 32 wide: 8,044 of 21,600; `mainstorage-Original-ver1` 32 wide: 4,172 of 61,440.
- **Almost every container's contents is wrong:** 628 of 628 containers (water-base 32), 88 of 96 (SuperBulk 32), 11 of 11 (doubnle-192 32), 21 of 21 (Original-ver1 32), 5,202 of 5,202 (water-base whole12).
- **Dominant wrong kinds** (top of each run's judge list; the cells the builder did not place or that changed afterwards):
  - observers: water-base 32 2,246; doubnle-192 32 1,570; SuperBulk 32 1,249; water-base whole12 25,595;
  - white concrete: SuperBulk 32 2,112; water-base 32 1,923; doubnle-192 32 1,336; water-base whole12 30,220;
  - hoppers: SuperBulk 32 1,940; water-base 32 826; doubnle-192 32 484; water-base whole12 13,756;
  - droppers, chests, repeaters, white stained glass (SuperBulk 32: chest 1,292, white stained glass 1,094, repeater 817; Original-ver1 32: white stained glass 791, smooth quartz slab 375);
  - sticky pistons: water-base 32 771; whole12 10,109;
  - powered rails: lead the small temp-* and storage-slice runs (8 to 40 cells each) and are 352 in doubnle-192 32.
- **The best rung is Original-ver1 at 16 wide:** 101 of 15,360 cells wrong (0.7 %), but 8 of 8 containers' contents wrong. That is the largest size whose cells are nearly right; **no size builds fully correctly.** The smallest ladder runs (temp-temp1, 648 cells) still have 18 wrong.
- **`water-base-main-storage` whole12 failed:** 12 bots, 15 game minutes, **placed 0 blocks** (`placed=0 right=0 rate=0.00`), speed 0.21 (wall 4,379 s for 15 game minutes), host RSS 1,185 MB, host CPU 3,492 s, startup 900 s. The judge then compared 3,978,504 cells: 184,078 wrong, 5,202 of 5,202 containers wrong. Evidence: `after-1214/run-water-base-main-storage-whole12.txt`, result dir `/mnt/data/forgeaip-play/t26/out/msbench-pc/1214-141644-b12-l3501764-8a00c8995926`. Before the harness fix this run died on the node heap (rc=1, no result); it now runs through, but builds nothing in the time given.
- **`mainstorage-Original-ver1` whole12: not finished.** `after-1214/run-mainstorage-Original-ver1-whole12.txt` holds only `msbench-pc` progress lines (job `1214-154425-b12-l3501764-8a00c8995926`, "slot 2 of 7" every 5 minutes up to minute 57), no MSBENCH line and no `[judge]` line. It was not rerun.

### Per design, before -> after

Cells: wrong / judged. Containers: wrong / checked (`-` = no container line). Steady = placed blocks per bot-minute in the steady phase. Before = first pass (`results.tsv`); `not run` = the rung was not in the first pass.

| design | rung | bots | before: state, cells, containers, steady | after: state, cells, containers, steady |
|---|---|---:|---|---|
| temp-temp1 | whole | 4 | stalled, 25/648, containers 2/2, steady 1.80 | stalled, 18/648, containers 2/2, steady 2.24 |
| temp-original | whole | 4 | stalled, 54/780, no contents line, steady 2.83 | stalled, 101/780, no contents line, steady 3.01 |
| temp-mainstorage-upperonly | whole | 4 | stalled, 41/936, containers 4/4, steady 2.64 | stalled, 37/936, containers 4/4, steady 3.57 |
| temp-original-1slice | whole | 4 | done, 114/1560, containers 4/4, steady 2.74 | stalled, 62/1560, containers 4/4, steady 3.43 |
| temp-sloce-bace | whole | 4 | done, 251/3132, containers 19/19, steady 2.86 | done, 158/3132, containers 19/19, steady 3.25 |
| storage-slice-c3-bulk-2-2 | whole | 4 | done, 286/2704, containers 4/8, steady 4.27 | done, 126/2704, containers 4/8, steady 4.97 |
| storage-slice-c3-bulk-4-2-double | whole | 4 | done, 347/2704, containers 4/8, steady 4.02 | done, 106/2704, containers 5/8, steady 5.15 |
| storage-slice-c3-bulk-4-2-single | whole | 4 | stalled, 496/2700, containers 6/8, steady 4.34 | done, 171/2700, containers 5/8, steady 4.64 |
| mainstorage-doubnle-192 | 16 | 4 | done, 1243/6912, containers 6/6, steady 10.80 | done, 2146/6912, containers 6/6, steady 8.55 |
| mainstorage-doubnle-192 | 32 | 4 | not run | done, 8044/21600, containers 11/11, steady 11.47 |
| ms_Self_Assigning_SuperBulk | 16 | 4 | stalled, 4413/13312, containers 32/32, steady 12.88 | stalled, 4080/13312, containers 32/32, steady 10.12 |
| ms_Self_Assigning_SuperBulk | 32 | 4 | not run | done, 14591/53248, containers 88/96, steady 23.07 |
| water-base-main-storage | 16 | 4 | done, 3713/18432, containers 258/282, steady 5.67 | done, 3752/18432, containers 266/282, steady 5.70 |
| water-base-main-storage | 32 | 4 | not run | done, 13126/73728, containers 628/628, steady 8.10 |
| water-base-main-storage | whole12 | 12 | no result (heap out of memory, rc=1) | done, 184078/3978504, containers 5202/5202, steady 0.00 |
| mainstorage-Original-ver1 | 16 | 4 | done, 377/15360, containers 8/8, steady 4.09 | done, 101/15360, containers 8/8, steady 5.35 |
| mainstorage-Original-ver1 | 32 | 4 | not run | done, 4172/61440, containers 21/21, steady 6.94 |

Design notes, before -> after (cells wrong): temp-temp1 25 -> 18; temp-original 54 -> 101 (observers 22, hoppers 15); temp-mainstorage-upperonly 41 -> 37; temp-original-1slice 114 -> 62; temp-sloce-bace 251 -> 158; storage-slice-c3-bulk-2-2 286 -> 126; 4-2-double 347 -> 106; 4-2-single 496 -> 171; mainstorage-doubnle-192 at 16 wide 1,243 -> 2,146 (worse; 2,050 blocks placed against 2,562 before, steady 10.80 -> 8.55); SuperBulk 16 4,413 -> 4,080; water-base 16 3,713 -> 3,752; Original-ver1 16 377 -> 101.

Judge details for every rung (cell counts by block kind) are in the `.dir` result directories listed by `after-1214/run-*.dir`.
