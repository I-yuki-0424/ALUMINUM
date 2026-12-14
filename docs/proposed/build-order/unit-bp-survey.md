# Unit bp-survey: which of the owner's blueprints the bots build on the Rust server, and why the others fail (TASK-20261214-098, 2026-12-14)

The owner's 52 blueprints outside `main-storage/` were each loaded, dry-built and then built on the Rust server with the server's judge on, giving one verdict and one failure class per blueprint. 7 were built exactly and 45 were not; every class below points to the code where its fix starts.

## Result in one paragraph

- **Built (7):** only small redstone lines of 21 to 57 blocks with one bot and no container contents: the five dropper lines, the 160 m/s line and the 1wt unloader.
- **Not built:** nothing of 100 blocks or more was built.
- **Containers:** only three small blueprints got all their stacks right: CommandLeo 19/19, Rt5h3-Etikle 3/3 and SelectiveShulker 1/1. Of the stacks judged, 212 of 5 351 were right, and **none of the 316 renamed stacks** were. The two XianyuMIS builds and Temp_Storage, which hold most of the renamed items, never reached the judge.
- **Largest groups of failures:**
  - `unreachable` (16): `no stance`, no place to stand within reach of a cell.
  - `stall` (12): tasks never tried while the order waits, typically rails on observers, observers and bubble columns.
  - `timeout` (8): the big ones could not finish in their game time.
- **Smaller groups:**
  - The two XianyuMIS builds use `pale_oak_trapdoor`, which 1.21.1 does not have.
  - The 530w world eater has a 536-long side, beyond the reader's 512.
  - The 280k-block `Temp_Storage` runs the node harness out of memory.
- **Crew rates:** steady blocks per bot-minute fall from a median of about 10 with one bot on small builds to 4 to 7 with 4 to 12 bots.

## Data and how it was run

- Blueprints are the owner's files and never go in this public repository. They were copied read-only from the PC's schematics folder, without its `main-storage/` (another task owns that), to `/mnt/data/forgeaip-play/schematics/pc-20261214/`; checksums are in `sha256sum.txt` there. Count: `anything-not-sorted` 37, `box-loder` 3, `etc` 2, `iron-farm` 6, `shulker-farm` 1, `villeger-farm` 1, `word-eater` 2.
- Results are in `/mnt/data/forgeaip-play/t26/out/bp-survey/s1214/`:
  - `results.tsv`: one line per blueprint.
  - `runs/<md5 of the path>/`: `stats.json`, `static.txt`, `plan.txt`, `dry.txt`, the faults TSV, `build.log` (build_t.js's log with the judge), `meta.json` and `result.tsv`.
- The harness is `scripts/sim/bpsurvey.sh DIR LABEL`; `--table LABEL` prints the table and `--reclass LABEL` recomputes the verdicts from the run dirs. It calls:
  - `scripts/sim/bp_stats.py` for the load statistics;
  - `aipbot sequence static --bots N` and `aipbot sequence verify --whole` for the dry build;
  - `scripts/sim/msbench.sh` with `JUDGE=1` for the build: superflat, early stop on, no checkpoint;
  - `scripts/sim/bp_verdict.py` for the verdict and class.
- Crew and game time per blueprint:
  - BOTS is 1 below 500 blocks, 4 below 5 000, and 12 above.
  - GAME_MIN is blocks / (bots x 5) + 10.
  - First pass (from 04:33): GAME_MIN at most 120, stall early stop only. Every blueprint ran this way except the five below; that includes the large `iron-farm-34`, `1.84_Mil_Smart_Restock_Bulk`, the 276w world eater, `曼波mis` and `Temp_Storage`.
  - Second pass (05:41): GAME_MIN at most 60 with `GOAL=1`, for XianyuMIS_lite, compact_bulk, Mechanists_DigSort_v6 and shulker-farm (and Compact Categorizer in the third pass). `GOAL=1` adds the bench's `below` early stop: after 15 game minutes, a build that cannot finish by GAME_MIN at 1.5 x its steady rate stops.
  - A third pass (`FORCE=1 LIST=`, same settings as the second) reran the three files whose PC job had died on the space in their name (fixed below): Full-Featured 1wt Unloader, Monica, Compact Categorizer.
  - Runs were split between the PC (`MSBENCH_ON=pc`, at most 3 at once) and the VPS (at most 2); outputs do not depend on the host.
- **The verdict is the server's, never the builder's `placed`.** build_t.js asks the server about every cell of the box (`execute if block`) and, new in this unit, every stack of every container the blueprint fills: slot, item, count and custom name (`data get block ... Items`). It prints `[judge] stacks: right R/T renamed r/t`. This counts **every** stack, not only the filters that MAIN-STORAGE-v1 requires (renamed filter items plus the plain items in the same filter slots); none of the 52 verdicts depends on the difference. The old contents judge compared only the containers the job had goals for, which skip every item with components (see `contents_wrong`).
- The `bpm` column is msbench's `rate`: placed blocks per bot-minute over the whole run. The `dry faults` column is `faults (by kind)` from `sequence verify --whole` of the static order. The build itself ran the shipped builder (`MS_PLAN` unset), so dry faults are not the cause of a build's failure; they say whether the static plan would be sound. `verify_timeout` means the dry build did not end within 600 s.

## Harness changes made in this unit (the measurement fixes only)

- **build_t.js judge:** `judgeStacks` counts every blueprint stack against the server's reply, including the name, so renamed filter items count. The SNBT reader keeps nested `components` whole. The trial record has `stacks`.
- **msbench.sh / msbench-pc.sh:** four opt-in settings; each one left unset leaves the run as before:
  - `MS_TAG`: in the run key and the blueprint copy, so two blueprints with the same BOTS can run side by side without overwriting `bp/main.litematic` or colliding on the lock.
  - `JUDGE=1`: the judge on, where it used to be fixed at `JUDGE=0`.
  - `MS_TOOL_VOL`: the kit's tool volume, which was fixed at the main storage's 300 650 cells.
  - `GOAL_MIN`: passed through to the PC.
- **msbench-pc.sh bug fixed:** the PC job's `env` file held the blueprint path unquoted, so a name with a space killed the PC job at start, and the VPS side then waited until its own time limit (CAP + 2 h). The path is now written with `%q`. Three survey runs hung on it for 1 to 2 hours before this was found.
- **Rename fallout, not fixed here:** the shared bench clone `/mnt/data/forgeaip-play/simci/repo-msbench` still fetches `origin` from the repository's old path `/home/coder/projects/forge1201-MODED-AIPlayer`, so every VPS bench run failed with `does not appear to be a git repository`. bpsurvey.sh uses its own clone (`MS_SRC=$AIP_DATA/simci/repo-bpsurvey`, cloned from this checkout). Other msbench users on the VPS still hit it.
- **The reader, and why the task's premise was wrong:** the reader already normalised negative sizes. A region of negative Size had its minimum corner at Position + Size + 1 in both the Rust and the JS reader, with cells stored from that corner.
  - The 530w world eater fails for another reason: its region "Trench" is 58 x 1 x -536, and 536 is more than `MAX_SIDE` = 512. The error text, `bad size 58x1x-536`, makes it look like a sign problem.
  - The unit test `litematic_negative_region_size` (`rust/aipbot/src/work/jobs/litematic.rs`) pins the behaviour on a synthetic two-region file:
    - min corner, |Size|, cell order, the tile entity's local cell and the enclosing box;
    - that a negative axis longer than MAX_SIDE is refused like a positive one.
  - The limit was not raised: build_t.js reads the file with the JS reader (`src/work/jobs/litematic.js`), which has the same check, and that is frozen JS. That fix belongs to phase 2 (see `load_error`).

## Table (smallest first)

| # | blueprint | blocks | box | bots | state | wrong / judged | stacks right/total | game min | bpm | dry faults | class |
|---|---|---:|---|---:|---|---|---|---:|---:|---|---|
| 1 | anything-not-sorted/10m_s_dropper_line_observer.litematic | 21 | 11x2x1 | 1 | finished | 0 / 22 | 0/0 | 1.5 | 14.00 | 0 | **built** |
| 2 | anything-not-sorted/10m_s_dropper_line_repeater.litematic | 22 | 11x2x1 | 1 | finished | 0 / 22 | 0/0 | 1.2 | 17.84 | 0 | **built** |
| 3 | anything-not-sorted/20m_s_dropper_line.litematic | 25 | 10x3x1 | 1 | finished | 0 / 30 | 0/0 | 2.4 | 10.56 | 0 | **built** |
| 4 | anything-not-sorted/Full-Featured 1wt Unloader.litematic | 36 | 1x8x7 | 1 | finished | 0 / 56 | 0/0 | 15.0 | 2.41 | 2 (Disturbed:2) | **built** |
| 5 | anything-not-sorted/SelectiveShulkerCallLine-iambarcelona.litematic | 37 | 8x10x1 | 1 | finished | 3 / 80 | 1/1 | 9.6 | 3.74 | 9 (Disturbed:6,Outside:1,Refused:1,Spill:1) | **circuit_fired** |
| 6 | box-loder/CommandLeo_Precision_Hybrid_Box_Loader.litematic | 39 | 6x9x1 | 1 | finished | 2 / 54 | 19/19 | 8.6 | 5.02 | 1 (Disturbed:1) | **unreachable** |
| 7 | anything-not-sorted/1gt_dropper_line_observer.litematic | 40 | 13x3x3 | 1 | finished | 0 / 117 | 0/0 | 2.9 | 13.60 | 0 | **built** |
| 8 | anything-not-sorted/2x Speed SSI Filter.litematic | 41 | 2x5x7 | 1 | finished | 0 / 70 | 2/20 -> 12/20 | 3.7 -> 4.0 | 11.08 -> 10.34 | 0 | **contents_wrong** (renamed only; phase 2) |
| 9 | anything-not-sorted/8gt_IsBox+IsFull.litematic | 44 | 3x4x4 | 1 | stalled | 3 / 48 | 0/0 | 11.2 | 3.93 | 0 | **unreachable** |
| 10 | anything-not-sorted/1gt_dropper_line_repeater.litematic | 50 | 13x3x3 | 1 | finished | 0 / 117 | 0/0 | 3.6 | 13.49 | 0 | **built** |
| 11 | anything-not-sorted/160m_s_dropper_line.litematic | 57 | 16x3x3 | 1 | finished | 0 / 144 | 0/0 | 3.3 | 16.80 | 0 | **built** |
| 12 | anything-not-sorted/90m_s_dropper_line.litematic | 86 | 18x4x2 | 1 | stalled | 29 / 144 | 0/0 | 9.1 | 6.29 | 32 (Disturbed:32) | **stall** |
| 13 | anything-not-sorted/100m_s_dropper_line.litematic | 90 | 19x3x2 | 1 | stalled | 30 / 114 | 0/0 | 8.5 | 6.80 | 33 (Disturbed:33) | **stall** |
| 14 | anything-not-sorted/MIS_V5.1_2wt.litematic | 126 | 6x8x7 | 1 | stalled | 6 / 336 | 0/63 | 19.2 | 6.46 | 3 (Final:1,NoClick:2) | **stall** |
| 15 | etc/interface/Aura-Basil FHL Input.litematic | 128 | 6x7x7 | 1 | stalled | 11 / 294 | 0/51 | 14.9 | 8.24 | 0 | **stall** |
| 16 | anything-not-sorted/Stacked_Cart_Box_Unloader.litematic | 171 | 8x11x3 | 1 | stalled | 101 / 264 | 0/214 | 8.5 | 7.15 | 14 (Disturbed:1,Final:9,NoClick:4) | **stall** |
| 17 | box-loder/2(4)-exp-bol-loder-ironfarm.litematic | 186 | 4x9x6 | 1 | finished | 4 / 216 | 0/0 | 12.9 | 14.30 | 0 | **unreachable** |
| 18 | anything-not-sorted/MIS_V5.1_2wt_FHL.litematic | 190 | 6x10x7 | 1 | stalled | 15 / 420 | 0/63 | 35.2 | 5.14 | 3 (Final:1,NoClick:2) | **unreachable** |
| 19 | anything-not-sorted/Minimal Prefill 4x.litematic | 293 | 4x10x14 | 1 | stalled | 8 / 560 | 0/136 | 26.7 | 11.21 | 0 | **unreachable** |
| 20 | box-loder/Minimal Prefill 4x.litematic | 293 | 4x10x14 | 1 | stalled | 8 / 560 | 0/136 | 26.7 | 11.21 | 0 | **unreachable** |
| 21 | anything-not-sorted/hopperspeed_hex_to_bin.litematic | 432 | 19x9x4 | 1 | stalled | 223 / 684 | 0/0 | 12.8 | 16.33 | 0 | **stall** |
| 22 | anything-not-sorted/Camphorwood-Koalus SSI Accessible Loader Hall.litematic | 466 | 4x20x17 | 1 | stalled | 83 / 1360 | 0/252 | 61.9 | 6.35 | 0 | **stall** |
| 23 | anything-not-sorted/8gt_Multi_Box_Sorter_Testing.litematic | 551 | 14x11x12 | 4 | stalled | 66 / 1848 | 9/589 | 34.1 | 3.56 | 5 (NoClick:5) | **unreachable** |
| 24 | anything-not-sorted/Monica 8 Bit Encoded Temp Storage.litematic | 556 | 12x7x13 | 4 | below | 44 / 1092 | 0/478 | 35.2 | 4.23 | 67 (Disturbed:1,NoClick:4,Outside:61,Spill:1) | **timeout** |
| 25 | anything-not-sorted/Rt5h3-Etikle 16gt Unstackable Sorter(1).litematic | 559 | 12x7x13 | 4 | stalled | 43 / 1092 | 3/3 | 30.9 | 4.15 | 203 (Disturbed:2,Final:2,NoClick:10,Outside:177,Spill:12) | **stall** |
| 26 | anything-not-sorted/1wABt 10 Items per Slice SSI Chest Hall.litematic | 751 | 37x18x3 | 4 | done | 159 / 1998 | 0/80 | 47.0 | 3.32 | 4 (NoClick:4) | **timeout** |
| 27 | anything-not-sorted/1.16locked_acaciachan_8gt_box_sorter_v4.litematic | 867 | 8x10x22 | 4 | stalled | 59 / 1760 | 0/117 | 38.4 | 5.74 | 10 (Disturbed:4,Final:1,NoClick:3,Refused:2) | **stall** |
| 28 | anything-not-sorted/8gt_Multi_Box_Sorter_Water_Stream_Example.litematic | 877 | 15x14x14 | 4 | stalled | 125 / 2940 | 0/484 | 51.2 | 3.50 | 36 (Final:27,NoClick:9) | **stall** |
| 29 | villeger-farm/easy-vil-farm.litematic | 1126 | 16x26x16 | 4 | stalled | 272 / 6656 | 0/0 | 38.9 | 6.27 | 23 (Disturbed:12,Final:5,NoClick:6) | **unplaceable_state** |
| 30 | iron-farm/iron-farm-34-nether-side-main.litematic | 1213 | 32x35x32 | 4 | done | 247 / 35840 | 0/0 | 70.0 | 3.45 | 10 (Disturbed:1,Final:7,NoClick:1,Outside:1) | **out_of_stock** |
| 31 | iron-farm/ironfarm-3x-nether-side.litematic | 1255 | 32x38x32 | 4 | done | 317 / 38912 | 10/248 | 72.0 | 3.80 | 8 (Final:7,NoClick:1) | **unreachable** |
| 32 | anything-not-sorted/1.13_Smart_Hopper-Locking_Box_Sorter_by_Ners_v2__bufferless_mod.litematic | 1332 | 11x10x21 | 4 | stalled | 103 / 2310 | 0/80 | 44.3 | 7.38 | 21 (Disturbed:21) | **unreachable** |
| 33 | anything-not-sorted/1.17_Smart_Hopper-Locking_Box_Sorter_by_Ners_v2__bufferless_mod.litematic | 1343 | 11x10x21 | 4 | stalled | 115 / 2310 | 0/96 | 35.2 | 8.96 | 1 (Disturbed:1) | **unreachable** |
| 34 | iron-farm/easy-ironfarm-lowcost.litematic | 1501 | 45x23x46 | 4 | done | 125 / 47610 | 0/0 | 85.0 | 3.28 | 957 (Disturbed:5,Final:8,NoClick:28,Outside:886,Spill:30) | **unreachable** |
| 35 | iron-farm/easy-ironfarm-fixd.litematic | 1514 | 45x23x46 | 4 | stalled | 166 / 47610 | 0/0 | 51.7 | 5.42 | 1996 (Disturbed:3,Final:8,NoClick:17,Outside:1882,Spill:86) | **unreachable** |
| 36 | anything-not-sorted/Global Reset Variable Loader.litematic | 1656 | 27x9x11 | 4 | done | 283 / 2673 | 71/689 | 92.0 | 4.11 | 192 (Disturbed:25,Final:1,NoClick:6,Outside:151,Spill:9) | **unreachable** |
| 37 | anything-not-sorted/vincent-77-insto Unencoded Variable Temp Storage.litematic | 1754 | 8x11x31 | 4 | stalled | 390 / 2728 | 1/80 | 83.7 | 4.30 | 250 (Disturbed:51,NoClick:5,Outside:176,Refused:1,Spill:17) | **stall** |
| 38 | etc/CI-build.litematic | 1908 | 16x320x16 | 4 | stalled | 571 / 81920 | 2/96 | 85.3 | 4.53 | 0 | **stall** |
| 39 | anything-not-sorted/DigSort_V4-CL.litematic | 1913 | 25x34x18 | 4 | done | 557 / 15300 | 48/671 | 105.0 | 3.65 | 556 (Disturbed:66,Final:4,NoClick:9,Outside:446,Refused:3,Spill:28) | **pit_left** |
| 40 | iron-farm/iron-farm-base.litematic | 2199 | 48x19x48 | 4 | stalled | 104 / 43776 | 0/0 | 57.6 | 7.18 | 21 (Disturbed:12,NoClick:1,Outside:8) | **unreachable** |
| 41 | anything-not-sorted/100_item_memory_1.17.1.litematic | 2421 | 38x9x23 | 4 | done | 110 / 7866 | 0/0 | 120.0 | 5.07 | 0 | **unreachable** |
| 42 | anything-not-sorted/Compact Categorizer Barrel Barebones.litematic | 3473 | 27x18x19 | 4 | below | 2543 / 9234 | 0/0 | 22.9 | 10.01 | 212 (Disturbed:23,Final:28,NoClick:14,Outside:143,Spill:4) | **timeout** |
| 43 | anything-not-sorted/Mechanists_DigSort_v6.litematic | 5120 | 16x47x40 | 12 | below | 2433 / 30080 | 0/0 | 40.0 | 5.86 | 430 (Disturbed:111,Final:42,NoClick:4,Outside:229,Refused:4,Spill:40) | **timeout** |
| 44 | shulker-farm/shulker-farm-endonly.litematic | 5762 | 32x36x25 | 12 | below | 4379 / 28800 | 0/41 | 24.0 | 6.21 | 462 (Disturbed:77,Final:24,NoClick:361) | **timeout** |
| 45 | anything-not-sorted/XianyuMIS_lite_v2.10.litematic | 7049 | 32x28x28 | 12 | - | - / - | - | - | - | 1458 (Disturbed:77,Final:322,NoClick:387,Outside:590,Refused:16,Spill:66) | **unknown_item** |
| 46 | anything-not-sorted/compact_bulk_1_28_mil_items_per_slice.litematic | 7127 | 17x35x21 | 12 | below | 4566 / 12495 | 28/304 | 26.7 | 7.28 | 718 (Disturbed:359,Final:2,NoClick:1,Outside:351,Spill:5) | **timeout** |
| 47 | anything-not-sorted/1.84_Mil_Smart_Restock_Bulk.litematic | 7266 | 15x40x27 | 12 | done | 2715 / 16200 | 18/340 | 120.0 | 2.99 | 459 (Disturbed:321,Final:8,Outside:109,Refused:1,Spill:20) | **timeout** |
| 48 | iron-farm/iron-farm-34.litematic | 9350 | 48x60x48 | 12 | done | 424 / 138240 | 0/0 | 120.0 | 4.60 | 43 (Disturbed:21,NoClick:12,Outside:10) | **unreachable** |
| 49 | word-eater/1.18_14m_Debris_Worldeater_276w.litematic | 14401 | 58x15x278 | 12 | done | 4798 / 241860 | 0/0 | 120.0 | 7.60 | 96 (Disturbed:18,NoClick:21,Outside:30,Refused:27) | **timeout** |
| 50 | anything-not-sorted/曼波mis_v2.4.3_XianyuMISv2.4.3.litematic | 15485 | 48x29x45 | 12 | - | - / - | - | - | - | 1592 (Disturbed:83,Final:364,NoClick:402,Outside:674,Refused:19,Spill:50) | **unknown_item** |
| 51 | word-eater/1.18_14m_Debris_Worldeater_530w.litematic | 27759 | 58x15x536 | 12 | - -> below | - / - -> 23 679 / 466 320 | - | - -> 15.5 | - -> 18.78 | - | **load_error -> timeout** (phase 2) |
| 52 | anything-not-sorted/Temp_Storage.litematic | 280355 | 41x219x180 | 12 | - -> below | - / - -> 272 945 / 1 616 220 | - -> 0/580 | - -> 15.5 | - -> 26.67 | verify_timeout | **harness_error -> timeout** (phase 2) |

Columns:
- `wrong / judged`: wrong cells / cells the server judged.
- `stacks`: container stacks right / in the blueprint (slot, item, count, name).
- `game min`: the game minutes the run reached.
- `bpm`: placed blocks per bot-minute.
- `dry faults`: from `sequence verify --whole`; `Outside` = a cell changed outside the box, `Disturbed` = a placed block changed later, `NoClick` = no face to click, `Final` = the end state differs, `Refused` = the placement was refused, `Spill` = a fluid ran.

## Classes: count, blueprints, code lead, repro

Every repro takes the blueprint's line from `results.tsv` (BOTS and GAME_MIN as in the table) and is one of:

```bash
D=/mnt/data/forgeaip-play/schematics/pc-20261214
FORCE=1 ONLY='<regex of the path>' EXCLUDE='^main-storage/' PAR_PC=1 PAR_VPS=0 scripts/sim/bpsurvey.sh $D <label>      # load + dry build + build + verdict
MS_LITEMATIC="$D/<path>" JUDGE=1 BOTS=<n> GAME_MIN=<m> CKPT=0 MS_TAG=r1 MS_TOOL_VOL=<blocks> MSBENCH_ON=pc scripts/sim/msbench.sh   # the build alone
```

The class is the first that holds, in the order in `scripts/sim/bp_verdict.py`. A failed build is then classed by the dominant reason among the job's tasks left (`[left]`), and a real refusal (`no stance`, out of stock, a wrong state) wins when it is at least a quarter of them. Most failed builds show several causes: the evidence column of `results.tsv` names the top wrong cells and the top two reasons left.

### built: 7

10m_s_dropper_line_observer, 10m_s_dropper_line_repeater, 20m_s_dropper_line, 1gt_dropper_line_observer, 1gt_dropper_line_repeater, 160m_s_dropper_line, Full-Featured 1wt Unloader. All are 21 to 57 blocks, 1 bot, no containers, finished in 1.2 to 15 game minutes. Repro: `ONLY='20m_s_dropper'`.

### unreachable: 16

Blueprints: easy-ironfarm-fixd, easy-ironfarm-lowcost, ironfarm-3x-nether-side, iron-farm-34, iron-farm-base, MIS_V5.1_2wt_FHL, Minimal Prefill 4x (both copies), 1.13 and 1.17 Smart Hopper-Locking Box Sorter, CommandLeo Precision Hybrid Box Loader, 2(4)-exp-bol-loder-ironfarm, 100_item_memory, 8gt_Multi_Box_Sorter_Testing, 8gt_IsBox+IsFull, Global Reset Variable Loader.

Symptom: tasks parked `no stance (N in range)`, the claim found no cell to stand on within reach after 60 s. The parked cells are typically:
- hoppers, chests and note blocks inside compact machines;
- the inner cells of iron-farm platforms.

Three builds also hold `parked: left by the pit` (rust/aipbot/src/build/job/stage.rs:208-227).

The small ones show it best: 8gt_IsBox+IsFull (44 blocks, 3 wrong) and CommandLeo (39 blocks, finished with one chest missing).
- Lead: `rust/aipbot/src/build/job/claim.rs` (the `park(... "no stance ({} in range)")` branch near line 1564, after `unblock`), and the stance search it uses.
- Repro: `ONLY='8gt_IsBox'`.

### stall: 12

Blueprints: 90m_s and 100m_s dropper lines, hopperspeed_hex_to_bin, Stacked_Cart_Box_Unloader, MIS_V5.1_2wt, Camphorwood-Koalus SSI Loader Hall, Aura-Basil FHL Input, CI-build, Rt5h3-Etikle 16gt Unstackable Sorter, 8gt_Multi_Box_Sorter_Water_Stream_Example, vincent-77 Unencoded Variable Temp Storage, 1.16locked acaciachan 8gt box sorter.

Symptom: `placed` did not change for 5 game minutes while tasks waited untried (`place X: ?`).

- **Rails on observers.** The dropper lines are the clearest case: 20 to 30 `powered_rail`, each over an `observer[facing=up]`.
  - The job's own line says `powered_rail waits for <cell below> observer[facing=up] (has air)` and `an observer: placed when the cell it watches stands`.
  - That is a two-way wait: the rail needs its support, and the observer waits until the cell it watches stands, which is the rail.
  - The stall rule relaxes the order, but the rails are still not placed.
  - Lead: `rust/aipbot/src/build/machine.rs` (`waits`, the "an observer: placed when the cell it watches stands" rule near line 266) together with the support edge for rails.
  - Repro: `ONLY='100m_s_dropper'` (90 blocks, 1 bot, about 9 game minutes).
- **`bubble_column` as a block task** (8gt Water Stream: 23 tasks `place bubble_column`, never tried). A bubble column is water over soul sand or magma: its item is a water bucket (`rust/aipbot/src/build/state.rs:371`), but the pour waits behind the stalled rest. Lead: the order of `place bubble_column` tasks in the job.
- **Container goals never served** (`contents hopper: ?`), seen in the 1.16 acaciachan sorter and Monica. See `contents_wrong`.

### timeout: 8

Blueprints: Mechanists_DigSort_v6, compact_bulk_1_28_mil, Compact Categorizer Barrel Barebones, shulker-farm-endonly and Monica (state `below`); 1.84_Mil_Smart_Restock_Bulk, 1wABt SSI Chest Hall and the 276w world eater (state `done`: game time over).

Symptom: still placing at the end. The steady rate of 4 to 7 blocks per bot-minute is far below what these sizes need: 14 401 blocks at 12 bots would need over 4 hours of game time. All of them also hold the stall and `no stance` reasons above.

Leads: the builder's speed (docs/proposed/build-order/unit-limit-2.md, unit-loadcurve.md), then the two classes above. Repro: `ONLY='Monica'` (556 blocks, 4 bots, `below` at 35 game minutes).

### unknown_item: 2

Blueprints: XianyuMIS_lite_v2.10, 曼波mis_v2.4.3_XianyuMISv2.4.3. Both use `minecraft:pale_oak_trapdoor`, a newer version's block. The stock setup's `item replace ... with minecraft:pale_oak_trapdoor` is refused by the 1.21.1 server (`Unknown item`), and the test stops before any bot moves.

Lead: not a bot fault. The blueprint needs a version map, either from the owner or a block substitution in the reader (`rust/aipbot/src/work/jobs/litematic.rs`), or the harness should refuse it with a clear message (`scripts/t26/build_t.js` stock). Repro: `ONLY='XianyuMIS_lite'`.

### out_of_stock: 1 (and a reason in 17 more)

Blueprint: iron-farm-34-nether-side-main, which has `out of stock: glass` 36.

The kit holds the blueprint's count + 5 %. The `[materials]` line shows where the glass went: 197 supplied, 151 placed, 44 unaccounted, `{"toss":63}`. The crew tossed blocks it did not take back (`toss: Bd0c took 0 back`).

The same reason appears in 17 other blueprints, for example:
- `lever` 13-18 (1wABt, 100_item_memory);
- `repeater` 42 (vincent-77);
- `white_stained_glass` 19 (8gt Water Stream);
- `activator_rail`, `snow`, `glow_lichen`, `cauldron`, `chiseled_bookshelf`, `oak_leaves`.

`out of stock: snow` and `glow_lichen` may also be items the kit cannot count (snow layers, multi-face lichen): check `rust/aipbot/src/work/jobs/litematic.rs` `item_count`.

Lead: `rust/aipbot/src/build/supply.rs` (`toss_hook`) and `rust/aipbot/src/build/items.rs` (`tossed`, cause `toss`): why a bot tosses build items and does not pick them back up. Repro: `ONLY='iron-farm-34-nether-side'`.

### contents_wrong: 1 (and in nearly every blueprint with containers)

Blueprint: 2x Speed SSI Filter: every cell right, stacks 2/20, renamed 0/8.

Across the survey, 212 of 5 351 stacks were right and 0 of 316 renamed ones. Two causes:
- **Skipped goals.** `from_block_entity` in `rust/aipbot/src/build/contents.rs` (JS: `src/native/inventory/contents.js` `blueprintContainers`) skips every item that has `components` or a 1.17 `tag`. That covers renamed filter items (`display.Name` / `minecraft:custom_name`) and also plain tools with `tag: {Damage: 0}`: the 2x Speed filter's shears are never goals. Those items are therefore not in the bill either.
- **Goals left unserved.** Unnamed goals are mostly left untried at the end of the late stage (`contents hopper: ?`).

Lead: the two `from_block_entity` and the supply of named items (an anvil step or a named stock). Repro: `ONLY='2x Speed'`.

### pit_left: 1

Blueprint: DigSort_V4-CL, with `parked: left by the pit` 268 and 272 wrong cells holding air. These are the site's clear / fill / seal cells that the pit stage gave up and parked. Global Reset Variable Loader (79) and Mechanists_DigSort_v6 (152) also hold this reason, behind `no stance` and untried tasks. Lead: `rust/aipbot/src/build/job/stage.rs` (the `park(&tr, "left by the pit")` branch near line 227). Repro: `ONLY='DigSort_V4'`.

### circuit_fired: 1

Blueprint: SelectiveShulkerCallLine-iambarcelona (37 blocks). The job finished, but three cells in a column hold each other's blocks: `composter <- white_concrete`, `air <- composter`, `white_concrete <- air`. A piston moved the stack once the circuit stood.

Lead: the piston phase in `rust/aipbot/src/build/pistons.rs` (the order that keeps a machine from firing before it is closed). Repro: `ONLY='SelectiveShulker'`.

Fixed by unit-bp-machines.md (3 -> 1 wrong; the one left is the composter's level). That page also covers the stall rows of the dropper lines (the temporary `rail` missing from the kit) and the dry build's false `Disturbed` rails.

### unplaceable_state: 1

Blueprint: easy-vil-farm. It has `parked: got minecraft:air` 53 (farmland under wheat: the placed block does not stay as wanted), `wheat <- air` 82 and `farmland <- air` 54.

`got minecraft:air` also appears in 17 other blueprints, mostly on carpets, levers and wall signs. It means the placed block was not there when read back: an attached block that dropped, or farmland trampled back to dirt.

Lead: `rust/aipbot/src/build/drive/pure.rs` (the `got {}` check near line 351) and the recipes of attached blocks and farmland. Repro: `ONLY='easy-vil-farm'`.

**After (unit bp-place, `unit-bp-place.md`):**
- Fixed: the chest join rule (CommandLeo is now built); anvil, glazed terracotta, chiseled bookshelf, coral fan, skull and grindstone placement on the Rust server; repeaters and dust on top slabs; fence gates opened looking along their facing (not confirmed by the rerun). iron-farm-34-nether-side-main went from 247 to 108 wrong cells.
- Explained, not fixed: this row (farmland and wheat), composter levels and `waterlogged=true` targets.

### load_error: 1

Blueprint: 1.18_14m_Debris_Worldeater_530w, region "Trench" 58 x 1 x -536.

The reader refuses it because the side 536 is more than `MAX_SIDE` = 512. The negative sign itself is read correctly (test `litematic_negative_region_size`).

Lead: `MAX_SIDE` in `rust/aipbot/src/work/jobs/blueprint.rs` and `src/work/jobs/blueprint.js` (with `litematic.rs` / `litematic.js`, which check it per region and for the enclosing box). Raising it to 1024 needs both readers (the JS one is the harness's) and a check of what assumes 512.

The 276w variant (58 x 15 x 278) loads, and its build timed out at 4 798 wrong of its cells after 120 game minutes. Repro: `ONLY='530w' NO_BUILD=1`.

### harness_error: 1

Blueprint: Temp_Storage (280 355 blocks, 41 x 219 x 180). build_t.js ran out of node heap (`OOMErrorHandler`) before its first progress line, while building the Target and the stock for 280k cells. Its dry build also did not finish within 600 s (`verify_timeout`); the static order did (6.4 MB plan).

Lead: `scripts/t26/build_t.js` (Target and judge over the whole box, `--max-old-space-size` of the test container in `scripts/sim/ci.sh`). Repro: `ONLY='Temp_Storage'`.

## Size note: blocks against verdict, per crew

| blocks | crew | blueprints | built | classes | median bpm |
|---|---:|---:|---:|---|---:|
| < 100 | 1 | 13 | 7 | stall 2, unreachable 2, circuit_fired 1, contents_wrong 1 | 10.6 |
| 100 - 499 | 1 | 9 | 0 | stall 5, unreachable 4 | 8.2 |
| 500 - 1 999 | 4 | 17 | 0 | unreachable 7, stall 5, timeout 2, pit_left 1, out_of_stock 1, unplaceable_state 1 | 4.2 |
| 2 000 - 4 999 | 4 | 3 | 0 | unreachable 2, timeout 1 | 7.2 |
| 5 000 - 19 999 | 12 | 8 | 0 | timeout 5, unknown_item 2, unreachable 1 | 6.2 |
| >= 20 000 | 12 | 2 | 0 | load_error 1, harness_error 1 | - |

What works today:
- Flat or two-layer redstone lines under about 60 blocks, without containers or rails on observers, with one bot.
- No blueprint of 100 blocks or more was built exactly, at any crew size. Past 100 blocks every compact machine meets at least one of: a cell with no stance in reach, a rail-observer wait, a contents goal.

Size is not the first limit. Up to about 2 000 blocks the failures are the classes above, not time: most of those runs stalled long before their game time was up. Above about 5 000 blocks the builder's rate of 4 to 7 blocks per bot-minute makes time the limit even with 12 bots. Two more limits stop the largest:
- the reader's 512-block side (530w);
- the node harness's memory at about 280k cells (Temp_Storage).

## Phase-2 leads, by how many blueprints they would unblock

1. **`no stance`** (16 primary, among the tasks left in 33 of the 45 failures): `rust/aipbot/src/build/job/claim.rs` stance search and park.
2. **The rail-observer wait and other never-tried tasks** (12): `rust/aipbot/src/build/machine.rs` `waits` + the rail support edge.
3. **Container contents with components** (every blueprint with filters; 0 of 316 renamed right): `rust/aipbot/src/build/contents.rs` `from_block_entity`, and a supply of named items.
4. **Tossed stock** (out of stock or missing_item in 18): `rust/aipbot/src/build/supply.rs` `toss_hook`.
5. **Leftovers:** temporary blocks left standing (`air <- packed_mud` among the wrong cells of 27 blueprints) and `left by the pit` (3 blueprints; `rust/aipbot/src/build/job/stage.rs`).
6. **The judge's `built` rule:** it requires every container stack, not the filters only. A future blueprint with plain stock in its chests would fail on contents the owner does not require; `scripts/sim/bp_verdict.py` and `judgeStacks` should count the filter slots only (MAIN-STORAGE-v1).
7. **Limits:**
   - `MAX_SIDE` 512 (530w);
   - newer-version items (pale_oak_trapdoor);
   - the harness's heap (Temp_Storage);
   - the dry build's time on 280k cells.

## Phase 2: load, contents and harness fixes (bpfix-load, TASK-20261214-098)

The rows of the classes load_error, out_of_stock and contents_wrong, plus the harness gaps, on both pages (this one and unit-bp-sizes.md). Fix commit: `a493c7c9` on branch
`bpfix-load` (the hash may change when it is rebased onto main; the commit is titled "bp-survey load/contents/harness"). Reruns use the first survey's settings unless noted, on the PC.
Results are in `/mnt/data/forgeaip-play/t26/out/bp-survey/b9fix/` and `/mnt/data/forgeaip-play/t26/out/msbench-pc/1214-*-b9*`.

### What changed

- **Zero-damage stacks are contents goals.** `rust/aipbot/src/build/contents.rs` `plain_extra`: a stack whose `tag` / `components` hold only a zero
  `Damage` / `RepairCost` (`minecraft:damage`, `minecraft:repair_cost`) counts as plain. Litematica saves every unused tool that way: 1 237 such stacks across the
  owner's files, for example the 2x Speed filter's four shears, 240 in 1.84_Mil_Smart_Restock_Bulk and 208 in the 8gt sorter testing build.
  - Test: `contents_zero_damage_is_plain`.
  - The frozen JS `fromBlockEntity` still skips them, so `scripts/t26/build_t.js` handles them itself:
    - `plainTagged` adds them to the bench stock, at count x 1.05 like the bill;
    - `plainTaggedAt` adds them to what the old `[judge] contents` line (and the trial's `pass`) expects per container. Without that, a correct hopper with its shears was judged wrong.
- **Reader side limit 512 -> 1024.** This changes `MAX_SIDE` in `rust/aipbot/src/work/jobs/blueprint.rs` and in the harness's reader `src/work/jobs/blueprint.js` (one constant; the JS reader is the harness's).
  - A region is still limited to `MAX_VOLUME` = 64 Mi cells.
  - Nothing else in the readers or the target packs coordinates into 9 bits (checked by grep).
  - `litematic_negative_region_size` now checks `MAX_SIDE + 1`.
- **Node heap knob.** `msbench.sh` and `msbench-pc.sh` take `NODE_HEAP=<MB>`, which becomes `NODE_OPTIONS=--max-old-space-size` in the test container; raise `CI_MEM` with it.
  - `bpsurvey.sh` gives a box of more than 1 000 000 cells `NODE_HEAP=8192` plus 8 GB of container memory (`BPS_HEAP` overrides it).
    - 8192 MB is verified up to Temp_Storage's 1.6M-cell box, run through msbench.sh directly rather than through bpsurvey.sh.
    - The 8.2M-cell main storage was run with 12288 (unit-bp-sizes.md).
  - Unset, every run behaves as before.

### Rows: before -> after

| row | blueprint | class before | after | evidence |
|---|---|---|---|---|
| 8 | 2x Speed SSI Filter | contents_wrong, stacks 2/20 | contents_wrong, stacks **12/20**, cells 70/70 right | Every plain and zero-damage stack is right, including the upper hoppers' redstone x2, which had drained into the lower hopper while its shear slots were empty. The 8 left are the renamed `structure_void` "Dummy" stacks (below). `[judge] contents: 4 checked, WRONG 0`. Runs `msbench-pc/1214-092410-b1-bfp1-*` and, with the judge fix, `1214-121624-b1-bgp1-*`. |
| 51 | 1.18_14m_Debris_Worldeater_530w | load_error (`bad size 58x1x-536`) | **timeout** (state `below`) | Loads and builds. 12 bots, 3 486 placed in 15.5 game minutes, steady 19.39 bpm, projected minute 654; 23 679 of 466 320 cells wrong, all not yet placed (slime, pistons, observers). `msbench-pc/1214-092350-b12-b9w-*`; GAME_MIN 60, GOAL_MIN 60 (second-pass settings). |
| 52 | Temp_Storage | harness_error (node heap OOM) | **timeout** (state `below`) | `NODE_HEAP=8192 CI_MEM=15g`: no OOM. The judge ran over all 1 616 220 cells; 4 950 placed in 15.5 game minutes, steady 28.61 bpm, projected minute 817; stacks 0/580 (501 renamed). `msbench-pc/1214-093525-b12-b9t-*`. |
| 30 | iron-farm-34-nether-side-main | out_of_stock (glass 36) | **unchanged, out of scope** | See out_of_stock below. Not rerun. |

Rows 51 and 52 were run with msbench.sh directly: the survey binary's dry build still has the 512 limit, and the VPS is kept free. Their class was assigned by hand from `state=below`: the build was still placing and was projected to finish long after GAME_MIN.

### Out of scope, with the reason

- **Renamed stacks (14 878 across the owner's files, 0 of 316 right in the survey) and filled shulker boxes (5 622).** These need the stack's components as part of its identity at every step, not only in the goal:
  - the contents goal (`build/target.rs` groups goals by bare item, `contents@x,y,z:item`);
  - the fetch from the supply (`rust/aipbot/src/build/supply.rs`, which matches by item name);
  - the click planning of set_contents (`client/inv/contents.rs`).

  The planner itself can compare components (`client/inv/contents.rs` `Goal.comp`, `compare` at :254). What feeds it is name-blind:
  - set_contents builds every goal with `comp: String::new()` (`skills/commands/container.rs:107`);
  - the supply's `Stack` holds only a `name` (`build/supply.rs:42`), and `fetch` (:1073) asks for `Counts` by name.

  A goal with the name added would therefore be served with plain items, which puts plain items into a sorter's filter slots. `supply.rs` and `build/job/*` belong to speed-scale in this phase. In survival a renamed item also needs an anvil and XP. The 2x Speed filter's renamed item is `structure_void`, which no survival player can obtain.
  The bench could stock named items with `item replace ... with id[custom_name=...]`, but no bot can fetch them by name yet.
- **out_of_stock (iron-farm-34-nether-side-main, and the same reason in 17 more): not a bill or stock error.**
  - The kit counts are right where checked. They were not checked for cauldron, chiseled_bookshelf, tube_coral_fan or jack_o_lantern. Checked: easy-ironfarm-fixd has 12 `snow[layers=1]` and 13 were supplied; the 1.17 sorter has 4 one-face `glow_lichen`; litematic `item_count` is not involved.
  - The loss is in use. The final `[materials]` lines show the items as tossed or unaccounted: `glass 197 = 151 placed + 44 unaccounted, {toss: 63}`; `redstone_block 17 = 9 + 8 (despawned)`; `pool: <bot> did not get <bot>'s toss: took 0 back`.
  - The fix is the handover by toss: `rust/aipbot/src/build/pool.rs:793`, `supply.rs:501` `toss_hook`. Those are speed-scale's files.
  - Raising the kit's 5 % margin would hide the fault, so the margin was not raised.
- **unknown_item (XianyuMIS_lite, 曼波mis): `pale_oak_trapdoor`, a block that 1.21.1 does not have.**
  - The host reads the file itself (`LITEMATIC=`) and the harness reads it with the JS reader. A substitution would have to be the same on both sides, and the choice of substitute is the owner's.
  - Left as the survey found it.
- **The Ultimate Storage (unit-bp-sizes.md):** a world save, not a blueprint. Nothing to load.

- **Plain goals left unserved (`contents hopper: ?`), the survey's second contents cause.** These are a consequence of the stall and unreachable classes, not of contents.
  - In Stacked_Cart (0/214), Minimal Prefill (0/136), ironfarm-3x (10/248) and CI-build (2/96), the job never left the place stage. Their last progress lines read `stage place`, and `[left]` holds placements (`place hopper: ?`, `no stance`).
  - The goals of open containers wait for the late stage (`build/job/stage.rs:125`), which comes only when placement is done.
  - The fix is in those classes: bpfix-reach, bpfix-place and speed-scale.

### Checks

- `RUST_ON=pc RUST_JOBS=4 DIRTY=1 scripts/pc/rust.sh run 'cd rust/aipbot && cargo test --release -q --lib -- contents litematic blueprint circuits::rules'`: 20 passed, 1 ignored. This includes the sorter rule `circuits::rules`.
