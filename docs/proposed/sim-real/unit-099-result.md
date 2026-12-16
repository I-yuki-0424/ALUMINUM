# Unit 099-result: TASK-20261214-099 measured end to end, before (c195a931) against after (main 85b41534)

This page measures what the 13 merges of TASK-20261214-099 (PRs 101-113) changed in the simulated load curve, on natural terrain, in the pit reproduction and in one real-server run, and what is still missing to 1,002 blocks per game minute (300,650 blocks in 5 hours).
**Short answer: only two owner fixes were shown to hold in the real run (one job after a restart, the Tag page's position); the build's other two fixes were not contradicted while the site was being cleared, but the placing stage never ran, so they are not decided; the pit keep rank is shown but its effect was not observed. The builder speed did not move: the whole blueprint at 12 bots places +1.0 % more than before, at 24 bots 6.1 % less, at 48 bots 2.3 % more. The unit page that claimed +29 % (placement on the way) reproduces on its own branch but not on merged main (+1.0 % whole blueprint, n = 1 per cell; the R1..R6 set shows 1.00x). The pit digs +67 % more on the forest reproduction, but in the real run half of the crew was out of work.**

> **Read with the rule "Measurement validity" (CLAUDE.md, owner 2026-12-15, TASK-20261215-100), which this page predates:**
> - **Every builder rate here (sections 2, 2.1, 3, 4.1, 7) is the builder's own count:** the runs had `JUDGE=0`, `placed` counts the builder's clicks, and no server confirmed the cells. They are not
>   compared with rates taken since (`right_server`); `msbench-set.sh --compare` refuses them.
> - **The real pit run (5.2) is INVALID:** Normal difficulty at night, two of four bots shot by skeletons in game minute 1-2, their kit lost, 18 minutes idle, and the host's loop stood still for 4.5 minutes. It says nothing about the pit.
> - **The real build run (5.1) is INVALID as a measurement of speed or progress:** `/fill` by the harness during the run, a bot slain, the host stall. What it shows about the job list (one job after a restart) is a check, not a rate, and stands.
> - The pit reproduction (4.2) has no validity verdict (its preconditions were not read back).

## 1. Method

- **Arms.** Before = `c195a931` (main before the task) plus the movement-metric commits `32246007` and `f6e8c60d` (they only count; `[det]` equal) and the scripts of main (the bench clone's `origin` fix), in a throwaway worktree. After = main `85b41534` (all of PRs 101-113). Tags `u099base` / `u099new`.
- **Equal inputs.** Whole blueprint = the owner's `mainstorage-Original-ver1.litematic`, `GAME_MIN=30`, view 32, superflat world 88088, `TEMP_BLOCK=packed_mud`, one copy of the blueprint outside the repository. The two arms of the 12-bot, 48-bot and 4-bot pairs ran at the same time (the 24-bot and 1-bot pairs started 30 and 12 minutes apart, on different hosts), each in its own bench clone (a shared clone would have switched the files under a running test).
- **Game-time numbers are exact.** The bench is deterministic across hosts (the base arm gave the same 4,379 placed as `unit-099-onway.md`'s main arm on the PC and the VPS). Wall-time numbers (speed) depend on the load of the machine and are indicative only.
- **Hosts.** The owner's PC did not answer ssh for the first hour of this session, so the picker (`MSBENCH_ON` unset = auto) used the VPS alone; later runs went where the slot table had room. The host of each run is in the tables; speeds are compared only where both arms had the same host. Both arms of a pair ran concurrently with each other and with other runs of this page (bisect runs, pit sweeps, the real world): speeds are therefore lower than a quiet run's.
- **Shares of bot time** are of the whole 30-minute run (bots x 1,800 s), start-up included (the first placement is at game second 480 in every run). "Crew steady per game minute" = steady blocks per bot-minute x bots (steady = after the first placement). `unit-scale.md`'s shares are over the steady window, so they are not the same numbers.

## 2. The load curve: whole blueprint, 12 / 24 / 48 bots, 30 game minutes (builder's own count, `JUDGE=0`)

| bots | arm | host | placed | crew steady / game min | steady / bot-min | walk | climb | place | trip | idle | supply trips (empty) | temps / block | run speed (game min per wall min) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 | before | VPS | 4,379 | 199 | 16.56 | 23.1 % | 11.0 % | 16.0 % | 8.1 % | 7.8 % | 47 (2) | 0.86 | 1.61 |
| 12 | after | VPS | **4,421 (+1.0 %)** | 201 | 16.71 | 18.1 % | 14.3 % | 17.6 % | 7.4 % | 7.8 % | 41 (1) | 0.65 | 1.68 |
| 24 | before | VPS | 7,703 | 349 | 14.56 | 21.9 % | 9.6 % | 13.2 % | 16.8 % | 7.1 % | 885 (784) | 0.92 | 1.01 |
| 24 | after | PC | **7,231 (-6.1 %)** | 327 | 13.64 | 19.8 % | 11.5 % | 13.4 % | 17.7 % | 6.0 % | 940 (836) | 0.92 | 1.16 (other host) |
| 48 | before | PC | 8,248 | 374 | 7.80 | 11.2 % | 5.3 % | 6.2 % | 30.2 % | 15.6 % | 1,143 (939) | 0.92 | 0.61 |
| 48 | after | PC | **8,440 (+2.3 %)** | 383 | 7.97 | 9.7 % | 6.4 % | 6.7 % | 29.8 % | 16.6 % | 1,419 (1,222) | 0.86 | 0.63 |

- Runs: 12 bots `simci-1215-0327-b04a3383-msbb12-u099base`, `simci-1215-0334-85b41534-msbb12-u099new`; 24 bots `simci-1215-0414-b04a3383-msbb24-u099base` and `msbench-pc/1215-044043-b24-u099new-0be9d594e5bd`; 48 bots `msbench-pc/1215-041831-b48-u099base-f6e1a75d8c0b` and `1215-041826-b48-u099new-0be9d594e5bd` (all under `/mnt/data/forgeaip-play/t26/out/`). The lines: `/mnt/data/forgeaip-play/u099res/` (copies of the driver output).
- **Walking and climbing** (the owner's complaint) fell from 34.1 % to 32.4 % of bot time at 12 bots (walk -5 points, climb +3), and from 31.5 % to 31.3 % at 24, 16.5 % to 16.1 % at 48. The climb share rose in every pair. Placing rose from 16.0 % to 17.6 % at 12 bots, not at the others.
- **Empty supply trips** (`supply trip for ... got {}`): 89 % of the trips at 24 bots in both arms, 82 % -> 86 % at 48 bots. The parallel supply (`BUILD_SUPPLY_SPREAD`) is off by default (`unit-099-supply.md`: 24 bots, empty trips 752 -> 245 but placed -6.8 %), so this did not change.
- **Host CPU and speed.** The host's CPU per game second (the `[host] simulated` line, `host_cpu_s` of the PC lines; 1,834 game s in each run): 12 bots on the VPS 0.592 -> 0.567 (-4 %), 48 bots on the PC 1.59 -> 1.55 (-3 %), 24 bots 0.83 after (no number for the VPS arm, other host). Wall speed at 12 bots on the VPS 1.61 -> 1.68 and at 48 bots on the PC 0.61 -> 0.63, both inside the noise of a loaded machine. The host-cache unit's -33 % host CPU (`unit-099-host-cache.md`, claimSeeds) is therefore not visible in a whole run here: the claim search is a small part of the host's time at these sizes, or the bench covers it with the server's own work.
- **The "270 per game minute" of `unit-scale.md` (variant C) and the README is not what c195a931 gives.** The same bench on c195a931 places 4,379 with a crew steady of 199 per game minute; `unit-scale.md`'s C arm placed 5,955 (270). C was measured on main `1527fcef` plus the dense-seed claim; `1527fcef..c195a931` also holds the blueprint-fix merges (PRs 94-96: observers, pistons, fence gates, static order). So the loss of about 26 % at 12 bots came between that measurement and c195a931, not in this task. The commits in between (`1527fcef..c195a931`, among them PRs 94-96) were not bisected: which one costs it is not known.

### 2.1 Where did the claimed +29 % of placement on the way go? (12 bots, whole blueprint, bisect by tree; builder's own count)

`unit-099-onway.md` measured +29.1 % (5,655 against 4,379). Merged main gives 4,421. Every row is a whole-blueprint 12-bot run of 30 game minutes with the same scripts; the trees are throwaway worktrees (merge reverted with `git revert -m 1`).

| tree | placed | steady / bot-min | temps / block | note |
| --- | --- | --- | --- | --- |
| `c195a931` (before) | 4,379 | 16.56 | 0.86 | |
| `e073f778` (PR 106, the first six merges) | 4,379 | 16.56 | 0.86 | identical to before: PRs 101-106 do not touch the bench |
| `241a1900` (PR 109: + parallel supply, skip-missing, path quality) | 4,243 | 16.04 | 0.63 | -3.1 % |
| `f88aeaae` (PR 110: + placement on the way) | 4,421 | 16.71 | 0.65 | +4.2 % over 241a1900 |
| `85b41534` (main: + host cache, pit, workers) | 4,421 | 16.71 | 0.65 | identical to `f88aeaae` |
| `eab31d8d` with `BUILD_ONWAY=1` (the unit's branch on `c195a931`) | **5,655** | 21.39 | 0.51 | the unit's number reproduces exactly |
| `85b41534` (main) with `BUILD_ONWAY=1` | 4,421 | 16.71 | 0.65 | the default is on: same run (this row and the next ran on main, not on `f88aeaae`) |
| `85b41534` (main) with `BUILD_SMOOTH=0` (no look-ahead) | 4,306 | 16.28 | 0.85 | the look-ahead is worth +2.7 % |
| `f88aeaae` minus PR 108 (skip-missing) | 4,386 | 16.58 | 0.93 | -0.8 % |
| `f88aeaae` minus PR 107 (parallel supply) | 4,421 | 16.71 | 0.65 | inert (flag off) |
| `f88aeaae` minus PR 109 (path quality) | 4,306 | 16.28 | 0.85 | the same run as `BUILD_SMOOTH=0`: PR 109 acts on this bench only through the look-ahead |
| `f88aeaae` minus PRs 107, 108 and 109 | **5,655** | 21.39 | 0.51 | the unit's number again; PR 107 is inert: it takes both PRs 108 and 109 out to get it back, either one present is enough to lose it |
| `f88aeaae` minus PRs 107 and 108 | 4,386 | 16.58 | 0.93 | as minus PR 108 alone |

- **Reading (two possible, not separated).** Taking out PR 108 alone (4,386), PR 109 alone (4,306) or PRs 107 + 108 (4,386) leaves the bench at 4.3-4.4k; only taking out all three gives 5,655 again, and PR 107 alone does nothing (4,421). (1) A real interaction: as long as PR 108 (skip-missing) or PR 109 (path quality) is present the placement-on-the-way gain stays near +4 %. (2) A bench artefact: this is one deterministic site and one trajectory per tree, and the +29 % exists on exactly one tree (`eab31d8d` and the three-way revert, which have identical code for this bench) while two unrelated changes each erase it; the six regions of section 3 never showed it (1.00x). Both fit the data. The bench has no missing kinds, so skip-missing's own purpose is not exercised by it.
- **n = 1 per cell.** Every whole-blueprint figure on this page (+1.0 %, -6.1 %, +2.3 %, the bisect rows) is one run of one deterministic trajectory: differences of a few percent are not shown to be more than which bots happened to claim which cell. The R1..R6 set (six regions, geometric mean 1.00x) is the sturdier evidence for "no gain".
- The unit pages' separate measurements each held on their own branch (onway +29 %, look-ahead +2.7 % here); the merged result is +1.0 % over the base; the whole task is 6 % lower at 24 bots.

## 3. R1..R6 x 12 bots, 30 game minutes (`scripts/sim/msbench-set.sh`, labels `u099base`, `u099new`; builder's own count, `JUDGE=0`)

| region | rate before | rate after | ratio | steady before | steady after | temps / block before | after |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1 plain blocks | 5.14 | 5.02 | 0.98x | 5.42 | 5.30 | 5.15 | 5.47 |
| R2 high cells | 8.68 | 9.34 | 1.08x | 9.15 | 9.84 | 1.69 | 1.21 |
| R3 rails | 7.29 | 7.11 | 0.98x | 7.78 | 7.58 | 2.10 | 2.15 |
| R4 sorter row | 6.30 | 6.95 | 1.10x | 6.63 | 7.32 | 1.98 | 2.54 |
| R5 piston machine | 4.70 | 4.28 | 0.91x | 5.04 | 4.59 | 5.08 | 4.60 |
| R6 water | 8.64 | 8.23 | 0.95x | 9.12 | 8.69 | 1.02 | 1.13 |
| geometric mean | | | **1.00x** | | | | |

Rates are blocks placed per bot-minute. Hosts: the PC (slot waits made the wall times meaningless). Two runs of each pair were repeated by a second invocation that exited 75 and emptied their `.line` files; the lines were restored from the runs' own result directories (`msbench-pc/1215-044414-...`, `-044459-`, `-050531-`, `-050616-`).

## 4. Natural terrain (the t6 movement scenario) and the pit reproduction (t12)

### 4.1 Natural terrain: `easy-ironfarm-lowcost` on seed 1910909542698516191, `BUILD_PIT=0`, 30 game minutes (builder's own count)

| bots | arm | host | placed | cleared | walk s | climb s | `mv_waste` | `mv_ratio` | `mv_stopped` | breaks |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 4 | before | VPS | **0** | 9,517 | 1,059 | 647 | 0.432 | 1.75 | 0.048 | Floor 41, Step 6, OffRoute 2, NoRoom 1 |
| 4 | after | VPS | **0** | 9,484 | 983 | 999 | 0.423 | 1.72 | 0.042 | Floor 29, NoProgress 13, OffRoute 11, Step 9, NoRoom 6 |
| 1 | before | VPS | **0** | 4,321 | 360 | 178 | 0.438 | 1.78 | 0.046 | Floor 29, Step 1 |
| 1 | after | PC | **0** | 4,176 | 212 | 259 | 0.402 | 1.67 | 0.027 | Floor 31, EndedAt 1, NoProgress 1, OffRoute 1 |

- **Nothing was placed in 30 game minutes by either arm**: the site is still being cleared (stage `prepare`, 5,441-5,613 clear tasks left with 1 bot). The wasted share of the walked distance fell by 2 % (4 bots) and 8 % (1 bot, different host), which is what the look-ahead was meant to do, but it is 0.40-0.43 after: **not** the owner's "90 % aimless", and not gone either. Clearing did not speed up (cells cleared -0.3 % and -3 %). The climb time rose in both pairs (4 bots +54 %). New `NoProgress`/`NoRoom` breaks with 4 bots are those the unit page predicted.
- The 1-bot pair ran on different machines (the picker); game-time numbers are exact, wall times are not compared.

### 4.2 Pit reproduction: forest box 112 x 112, 4 bots, no cobblestone anywhere, 30 game minutes (`scripts/t26/pit_f.js`, seed 1359280, `TEMP_BLOCK=` as the owner's world, VPS, `sweep-u099pit-{base,new}`)

| | before (c195a931) | after (main) |
| --- | --- | --- |
| blocks dug in the box | 16,337 | **27,271 (+67 %)** |
| blocks per bot-minute | 136 | **227** |
| bar "3 full layers under the ground, box-wide" | `underGround` -12, `nearTo` 75 | `underGround` -12, `nearTo` 75: **not met** |
| dug kinds | stone 9,054, dirt 1,918, leaves 1,563, ores 248 | stone 16,196, dirt 3,675, leaves 1,397, ores 364 |

The numbers equal `unit-099-pit.md`'s (its "before" was the pre-fix pit on the same code base). The canopy fix holds; the bar of three full layers under the ground box-wide does not fit 30 minutes and was withdrawn by the planner.

## 5. The one real-server run (test world 6, 2026-12-15 03:22-04:02 JST)

**Setup.**
- Test world 6 only: `scripts/t26/up.sh 6 --new` run from the release directory of main `85b41534` (`/mnt/data/forgeaip-play/deploy/releases/85b41534b58d46e7a4b066ec3fcbb91dbcd9e5f1`, the code the deploy timer was about to roll out, with its own `node_modules` and `aipbot` binary). World 1.21.1, seed -9014406010177682883, difficulty Normal, a fresh volume (`--new` replaced an older volume of world 6). The standing creative and survival worlds were not touched. **World 7's old data was discarded by mistake:** `up.sh 7 --new` removed its volume and then failed on a stopped container of 11 days ago (the volume `forgeaip-w121-7_data` is from 03:21 today, empty); that world was an abandoned, stopped test world. The run then used number 6.
- The console API was driven through the hub (`http://100.77.246.23:3034/w/test6/api/...`, `X-Work` header and Origin, as the pages do). The host container was `fabric121-aipbot-test-6` (1 CPU, 2 GB, from `scripts/t26/limits.sh`).
- A Syncmatica placement cannot be shared without a Litematica client. So the build job was made with the host's own `create_construct` call over the host socket (the call `createBuildFromPlacement` ends in: same code in the host, same file, same placement fields), with the owner's file `sm-7b41fd53-....litematic` copied outside the repository (never committed). The console's "Create from placement" page itself was not clicked. The page route, `litematicPreview` and Syncmatica download were not exercised here.
- The checks are on the host's behaviour and on the console API. No browser was used: for the Tag and the Pit page the API answers and the page's own pure function were checked, not a click.
- Artifacts: `/mnt/data/forgeaip-play/u099res/` (`real6-host.log` = the host log of the whole run, `real6-deaths.log`, `mon6.log` = bot positions every 30 s, `state6-before-restart.json`, `state6-final.json`, `hostcall.py`, `pitmon.sh`).

**Deviations from the brief (stated, not hidden).**
- The bots start with nothing in a survival world. They were given tools through the console's own "kit" call (iron pickaxes, bread, **64 cobblestone each**) after the first minutes, because the pit round was a loop of `missing_tool`.
- Four chests of materials were set by RCON beside the site and tagged `materials` through `/api/sites`. Kinds missing from every chest from the start: `lava_bucket`, `water_bucket`, `birch_trapdoor`, `white_bed`. The cobblestone slots of one chest were emptied later (for the pit check "no cobblestone in any chest").
- The first chest placed (`-43 71 26`) stands among spruce trees: the bot never reached it and the host's supply read skipped it without a word (see 5.5). A fourth chest was added later.
- After 25 game minutes in which the site was still being cleared, the box above the ground level (y 70-91) was emptied with `/fill ... air` over RCON (by the person running the test) so that the build could reach the placing stage. This is a shortcut; the build still never reached it (5.1).
- The Pit job was started while the build job was running (the host does both), at night (game tick 21,000), and the host spun for 4.5 minutes right after (5.5).

### 5.1 (a) Litematica build `easy-ironfarm-lowcost`, 2 bots, chest missing kinds, console restarted mid-build

**INVALID as a measurement** (world edit by the harness: `/fill` after the start; Work2 slain; host stall 4.5 min): no rate and no statement on progress follows from it.

Job `j1` (construct, bots Work1 and Work2, placement pos (-18,70,42), origin (-40,69,22), box 45 x 23 x 46 on a flat podzol forest at y 69-70, 1,263 cells, 18 kinds).

| owner problem | verdict | evidence |
| --- | --- | --- |
| no item outside the material list is requested | **not contradicted; placing stage not reached, not decided** | the host log has no `short of an item` and no `waiting for <item>` line in 36 minutes; the only requests were the pit's `missing_tool` pickaxe lines. The supply read said `temporary block NONE` and the build waited, as the fix intends (no `smooth_stone`). Parked cells name only items of the blueprint: `cobblestone` 199 (after the chest was emptied), `lava_bucket` 1; before the fourth chest, `cobblestone_wall` 188, `hopper` 9, `chest` 2 (all from the unreadable chest) |
| no digging away from the site | **not contradicted; placing stage not reached, not decided** | 142 position samples of the two bots (every 30 s): x -41.6..9.5, z -2.5..61.5; the 3 samples outside the box plus 6 blocks are the start (spawn) and the place where Work2 was slain (9,75,-3). No `quarry` line in the log; the pit clearing digs only inside `-40..4 x 22..67` |
| one job after the restart | **holds** | `docker restart` of the host and the console at about 03:32. The host log: `restored 2 bots, 1 jobs`, `j1: Work1 back to work`, `Work2 back to work`; state.json before and after: one job `j1`. A second `create_construct` of the same placement for Work1 was refused: `conflict: a bot is in running construct job j1 (or it builds this placement)` |
| the rest is built, with the missing kinds parked | **NOT reached** | the job stayed in stage `prepare` for the whole run (about 36 game minutes): 0 cells placed. Clearing by the pit (round 1: 8,763 cells to dig; after the `fill`, round 1 again: 1,965 cells at y 69; at the end 2,030 tasks pending, 1,204 of them clearing) did not finish; the log shows `pit worker ended unhealthy` and `[stall] ... no action for 60-71 s` over and over, `no progress for 180 s with 2791 tasks left in prepare and none claimed: surveyed again`. This is the same behaviour as t6's natural-terrain bench (section 3): on natural ground the site clearing eats the run |

### 5.2 (b) Pit over forest, about 64 x 64, 4 bots, no cobblestone in any chest

**INVALID** (`death_mob` Pit3 and Pit4, shot by skeletons at game minute 1-2; `lost_tool`; `host_stall` 4.5 min; preconditions not met: Normal, night): the observations below are what was seen, not a result of the pit.

Job `j2`: box x -100..-37, z -72..-9, top 72 (the highest block, trees included), bottom 42 (64 x 64 x 31), method expert, keep rank 40, 4 bots (Pit1-4) with an iron pickaxe x3, a shovel and bread each, no cobblestone given. The cobblestone slots of the one chest that held some were emptied first. It started at game tick 21,002 (night).

- **No bot waited for cobblestone.** No `waiting for cobblestone`, no `short of an item`.
- **Digging down through layers:** Pit1 reached y 61 and Pit2 y 62 (top 72 is the canopy; the ground there is about y 70, so about 8-9 blocks below it) at tick 43,100 (18.4 game minutes after the start). `done 7 of 400` units, regions 0 of 25: units are the large block, the count is low because two of four bots dug.
- **Two of the four bots were out of work, and the rest of the time is an owner problem again:**
  - Pit3 and Pit4 were **shot by skeletons at 18:42-18:43 (game minute 1-2 of the job)** while the host was spinning (5.5) and lost their kit. After the respawn Pit3 stood at the spawn (-0.5, 87, -6.6) for the rest of the run and logged `gave up its post c-3_-1 / c-4_-2: four units in a row failed on the way to it` 11 times, `cooling down after unreachable (try 4)`. Pit4 stood at (-40.5, 71, 31.6) on the build site and waited: `waiting for a pickaxe (to break mossy_cobblestone): give one in Inventory`; `replace-tool` found no usable pickaxe in the four tagged chests. Nobody gave them one, as an owner would have to.
  - The host's recovery of a dead bot's tools does not exist in this setup: only the operator's chest or `give`.
- **Verdict (b): INVALID, no verdict on the pit** (was: partly). Two bots dug through about ten layers, no one circled for cobblestone; but half the crew was out for 18 minutes, and the host spun for the first 4.5 minutes (5.5). The 20-minute bar was passed in game time (tick 45,280 = 20.2 game minutes after the job start, 15.7 after the host restart).

### 5.3 (c) The Pit page shows the keep rank, and the rank is applied

- **Shown: yes.** The Pit page has the select "Keep mined items" with the ranks 0 (store everything), 10 (the default: no stone, dirt, gravel, sand), 40 (ores, coal, wood) and 60 (valuable only) (`public/work/page_pits.js:13`), and sends it as `keepMin`. Job `j2` created with 40: the job view of the console, the host's `job_detail` (`spec.keepMin 40`) and the saved `state.json` all hold 40.
- **Applied: NOT shown in this run.** After 20 game minutes Pit1 and Pit2 carried 158-205 cobblestone, 78-94 andesite, 17-75 gravel and 32 dirt each (36 slots, not full); the host log has no toss or deposit line. No container with a purpose was tagged for the pit, and the packs never filled, so the point where the rank decides (deposit what is worth it, throw the rest when full) was not reached. What holds is the unit test `pit_keep_rank_decides_toss_or_deposit` (host/service/pit.rs); the effect in a world is untested.

### 5.4 (d) The Tag page's My position matches the in-game F3 position

A plain client `ProbeUser` (mineflayer in its own container on the world's network, not a bot of the host) joined, and was put at -12.5 75 84.5 and, later, in the Nether.

| where | `/api/players` (what the page's button reads) | RCON `data get entity ProbeUser Pos` / `Dimension` |
| --- | --- | --- |
| Overworld | `{x: -13, y: 75, z: 84}`, `minecraft:overworld` | `[-12.5d, 75.0d, 84.5d]`, `minecraft:overworld`; the F3 block position is the floor: -13 75 84 |
| Nether | `{x: 12, y: 80, z: -4}`, `minecraft:the_nether` | `[12.5d, 80.0d, -3.5d]`, `minecraft:the_nether`; F3: 12 80 -4 |

`pickOperator` (`public/work/operator_pick.js`, run in node on that answer) with the page on the Overworld answered `ProbeUser is in minecraft:the_nether, not in minecraft:overworld: choose the page's dimension or move there`; with the page on the Nether it picked ProbeUser. **Holds** for the API and the pick logic. A browser click was not made.

### 5.5 Faults seen in the run (not fixed here; docs-only task)

1. **The host's game-loop thread spun for 4.5 minutes.** Right after job `j2` was created with `j1` running (4 new bots), the `host-0` thread used 100 % of the container's one CPU (user time 21,213 -> 22,212 jiffies in 10 s, 212 s in all), printed nothing, the four Pit bots stayed `connecting` in the console although they were in the world, memory rose from 109 to 179 MB, and the two build bots logged `[stall] no action for 60-71 s`. The host container was restarted then (so whether it would have ended alone is not known); pausing `j1` before that did not stop the spin; after the restart it ran normally with both jobs. Not reproduced; the log is `real6-host.log`.
2. **A tagged container the bots cannot reach is dropped from the supply read without a word.** `supply::read_supply` collects such containers in `failed`, and `drive/run.rs` mentions them only when none could be read. The chest at -43 71 26 was walled in by spruce trees: the read said "11 item types", and 199 cells of the walls, hoppers and chests it held were parked `missing_item` although the chest held them.
3. **On natural terrain the clearing of the site takes the whole run.** `j1` stayed in `prepare` for 36 game minutes with 0 cells placed, in the real world as in the t6 bench (section 4.1): `pit worker ended unhealthy` 21 times, `[stall]` lines. Emptying the box above ground by `/fill` made it faster (8,763 to 1,965 cells to dig) but the bots still did not reach the placing stage in the time left.
4. **A dead bot's tools do not come back.** Pit3 and Pit4 were shot by skeletons within about two minutes of the job start (game night) and lost their kit; the host found no pickaxe in four tagged chests (`replace-tool: fail`), and Pit3 gave up its posts 11 times (`unreachable`, cooling down) for the remaining 18 minutes.
5. The console's "kit" call gives 64 cobblestone to every bot, so "no cobblestone" in a world means no cobblestone in chests, not in packs.

## 6. Verdict per owner problem

| owner problem (2026-12-14) | what changed | verdict |
| --- | --- | --- |
| survival Litematica build asked for `Smooth_stone` and other unlisted items | `item_of` returns only listed or stocked items | **not contradicted**: no unlisted request in 36 game minutes, but all of them in the clearing stage (`temporary block NONE`); the placing stage never ran, so not decided |
| digging far from the site | the quarry ring is next to the box | **not contradicted**: no quarry line, positions inside the box margin, but the quarry only runs in the placing stage, which was not reached: not decided |
| two jobs after a restart | `create_construct` refuses, `construct_resume` gives bots back | **holds**: one job after `docker restart` of host and console, a second create refused |
| the build finishing the rest with the missing kinds parked | skip-missing | **not reached**: 0 cells placed in 36 minutes (the site clearing); parked kinds were right (`cobblestone`, `lava_bucket`) |
| pit on forest circles and waits for cobblestone | canopy is no station, a rise with no block parks the unit | **real run INVALID** (two bots shot by skeletons, kit lost; host stall): no verdict from it; repro +67 % dug (136 -> 227 per bot-minute), no cobblestone wait in the real run, two bots dug about 8-9 blocks below the ground in 18 minutes; two bots lost their kit at night and never worked, and the host spun 4.5 minutes |
| Pit page keep rank ignored | the rank applies with or without a carried container | **shown and saved**, effect **not observed** (no toss, no deposit in 20 minutes) |
| Tag page My position is wrong | the page picks the operator in its dimension | **holds** (API and pick logic, Overworld and Nether) |
| the builder is slow | look-ahead, placement on the way, supply, caches, workers | **no measurable gain** (builder's own count): whole blueprint +1.0 % (12 bots), -6.1 % (24), +2.3 % (48); R1..R6 x 12 1.00x; natural terrain placed 0 both; walking + climbing share 34.1 % -> 32.4 % at 12 bots |

## 7. The remaining gap to 1,002 blocks per game minute (builder's own count, `JUDGE=0`)

| bots | crew steady per game minute (after) | short by | projected finish (game min, steady rate since the first placement) | run speed |
| --- | --- | --- | --- | --- |
| 12 | 201 | 5.0x | 1,507 | 1.68 (VPS) |
| 24 | 327 | 3.1x | 926 | 1.16 (PC) |
| 48 | 383 | 2.6x | 794 | 0.63 (PC; below real time) |

The goal is 300 game minutes. The README and PLAN figure of 270 (3.7x) at 12 bots is not reproduced by `c195a931` (199) or main (201); the best crew output measured here is 383 per minute with 48 bots, which does not run in real time. In order of what the numbers point to:
1. **The 26 % loss between `unit-scale.md`'s C arm (5,955) and `c195a931` (4,379)** at 12 bots, in `1527fcef..c195a931` (not bisected). Finding it is worth more than any tuning of this task.
2. **The gain that went missing** (section 2.1): placement on the way gives +29 % on its own branch and +4 % on main, and comes back only with PRs 108 and 109 both out. Whether that is an interaction or the luck of one trajectory is open; a second site or seed would settle it.
3. **Natural terrain:** nothing is placed in 30 minutes because the site clearing eats the run (sections 4.1 and 5.5; fixed since, `unit-101-natural.md`). The main-storage blueprint was benched on a flat world only.
4. **Empty supply trips:** 82-89 % of all trips from 24 bots up (the parallel supply loses and stays off).
5. **Above 12 bots the host is slower than real time** (0.63 at 48 on the PC); the worker rounds are off by default (`unit-099-workers.md`: not deterministic across worker counts, no wall gain).

## 8. Where things are

- Bench lines and drivers: `/mnt/data/forgeaip-play/u099res/` (`driver2.sh`, `diag.sh`, `diag2.sh`, `tab.py`), the sets `/mnt/data/forgeaip-play/t26/out/msbench-set/u099base` and `u099new`, the sweeps `/mnt/data/forgeaip-play/t26/out/sweep-u099pit-base` and `-new`.
- Real run: test world 6 (down and purged), the artifacts in `/mnt/data/forgeaip-play/u099res/` (`real6-host.log`, `real6-deaths.log`, `mon6.log`, `state6-*.json`).
- Housekeeping: early in the session a glob deleted `msbench/ci-b12-u099*`, `msbench/msbench-b12-u099*.lock`, `msbench/run-*-b12-u099*.log` and the plan files of the tags `u099base` and `u099new`; that also removed the CI homes and run logs of other 12-bot runs of this task's earlier units (tags `u099p5`, `u099p6` and so on). Their result logs `simci-*` and the `msbench-pc` result directories are intact.
- The owner's blueprint file was copied to `jobs/ic1.litematic` of that test world's data directory and outside the repository only.
