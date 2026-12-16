# HANDOFF: current session state (TASK-20261215-100, updated 2026-12-16)

## 2026-12-16: START HERE (TASK-20261215-100, jobd plan p1215-1343, PRs 116-128, main c6ae27b1: sweep builder on the whole main storage; `docs/proposed/build-order/unit-sweep.md`)
- **Speed, whole blueprint, items from the chests, 30 game min, `valid=yes`, server-judged new right cells per crew game minute:** old builder 12 bots **138**; sweep builder 12 bots **522** (3.8x), 24 bots
  **643**. 1,002 (5 hours) is **not reached**; projected 9.0 h (12 bots) and 6.5 h (24 bots), without the 45,725 cells outside the strokes, whose speed is not measured.
- **Real server (one run, 4 bots, part of A1, valid):** 383.8 new right cells per crew game minute against 404.8 on the Rust server (-5.2 %); two strokes looped on the real server only (`unit-sweep.md` "Real server").
- **Default: off** (`BUILD_SWEEP=1` = on). `build_ci` gets worse with it: 919 to 1,078 wrong cells in 5 runs, main 921.
- **Where the time goes (12 bots):** trips to the chests 62 %, way between strokes 20 %, the rest 12 %, running strokes 4 %.
- **Tried once each, not decided:** boxes at the site's edge (8,303 new right against 15,665) and one shelf in the middle of the site (10,242, disturbed by about 1,000 failed walks); both taken out.
- **Next:** the way to the lanes (45 of 121 stroke runs at 12 bots ended `NoWay`, mostly to lanes high up; no access column per arm yet); fewer and shorter trips; a rule that sends small mixed blueprints to the old builder (measure sizes between 2,000 and 55,000 cells first), then the default; strokes that stop half way for want
  of an item (A1); natural terrain: measured 2026-12-16 on five seeds (small blueprint, 60 game min, one run each, Rust server): strokes start on all five, more than half right on four, no build finished (`docs/proposed/sim-real/unit-101-natural.md`). `scripts/bot/test.sh` and `validate.sh` were not run on this branch.
- **Not gated:** the PRs were merged on GitHub, not through `main-stage`, and the gate's last verdict is for `0a264f9c` (12-13). So `scripts/bot/test.sh` and `validate.sh` have not judged any of PRs 116-128, while
  `aip-deploy` follows main (hub and creative on `4b305c9f`, survival on `91ea4e94` at 08:00). Two changes reach the old builder and the Rust server: `state.rs` `decided`, `tools/sim/src/sim.rs` `pop_unsupported`.
- **GitHub CI `node` is red since 2026-12-14, before this plan:** only `tests/test_blueprint_pure.js:93`; it expects the size limit to refuse a side of 1,004, and `a493c7c9` raised `MAX_SIDE` from 512 to 1024. Fix the test.

## 2026-12-15: earlier (TASK-20261214-099, jobd plan p1214-1746, PRs 101-114, main 97730dad)
Owner instruction 2026-12-14: fix the survival Litematica build (unlisted Smooth_stone request, digging far from the site), build the rest when materials are short (buckets on demand),
the Pit keep column, the Tag page's My position, Pit that "keeps moving around the same spot"; speed up building (place while walking, path quality, chest waits, host load, memory).
Result page: `docs/proposed/sim-real/unit-099-result.md` (before `c195a931` vs main `85b41534`, one real run on test world 6).
- **Validity (owner 2026-12-15, CLAUDE.md "Measurement validity", TASK-20261215-100):** the real pit run below is **INVALID** (Normal at night, two of four bots shot by skeletons, kit lost, host stall 4.5 min)
  and so is the real build run as a measurement (`/fill` during the run); every builder rate below is the **builder's own count** (`JUDGE=0`). Measure again before building on them.
- **Holds (real run):** one job after a restart (`create_construct` refuses a duplicate, `construct_resume`); the Tag page picks the operator in the page's dimension (`public/work/operator_pick.js`).
- **Pit:** canopy is no station or unit cell, a rise with no block parks the unit: forest repro 16,337 -> 27,271 dug (+67 %), no cobblestone wait (`unit-099-pit.md`); real run INVALID:
  two bots dug 8-9 blocks below ground in 18 min, two lost their kit to skeletons at night and never worked. Keep rank (`keepMin`, 0/10/40/60) is shown and saved for every pit; its effect was not observed.
- **Build:** `item_of` asks only for listed or stocked items, the quarry is next to the box, skip-missing parks out-of-stock kinds, buckets capped at 3 (`unit-099-survival.md`, `unit-099-skip-missing.md`).
  NOT decided in the real run: the placing stage was never reached (36 game min of site clearing on natural terrain).
- **Old builder's switches** (their speeds are replaced by the section above):
  Defaults: placement on the way ON (`BUILD_ONWAY=0` off; +29 % on its own branch, +4 % on main, see result page 2.1), look-ahead ON (`BUILD_SMOOTH=0` off), parallel supply OFF
  (`BUILD_SUPPLY_SPREAD`, lost at 24 bots), worker rounds OFF (`AIPBOT_WORKERS=1`; not deterministic across worker counts, no wall gain), host caches on (identical `[det]`, unit-099-host-cache.md).
- **Ops:** limits follow the crew (`scripts/t26/limits.sh BOTS`, standing worlds sized for 60 bots); heavy jobs spread over the VPS and the PC by free capacity (`scripts/pc/host.sh`, `--selftest`).
- **Next (result page section 7 and 5.5):** find the 26 % lost at 12 bots between unit-scale's variant C (5,955) and `c195a931` (4,379); why the onway gain vanishes with PRs 108/109 (a second seed);
  (site clearing on natural terrain: since 2026-12-16 the ordinary builder places over half on five of five seeds in 60 game min, the hill 706 of 1,275, one run each, `unit-101-natural.md`); the host's game-loop thread spinning 4.5 min when a 4-bot pit starts beside a 2-bot build; (a tagged chest the bots cannot reach is reported and tried again since 2026-12-16, `unit-101-chests.md`); a dead pit bot's tools are never recovered.

## 2026-12-14 13:10 JST: START HERE (plan "survey every owner blueprint, sorter rule, builder speed toward 1,002/min"; main 90e4afa9)
- **Blueprints:** after the fix units (rerun on fixed main, sections "After the fixes" of `docs/proposed/build-order/unit-bp-survey.md` and `unit-bp-sizes.md`) 8 of the owner's 52 non-main-storage blueprints build exactly (was 7; new: CommandLeo box loader; the largest is still 57 blocks); nothing of 100+ blocks and no main-storage crop is built correctly (best: Original-ver1 16 wide, 101 of 15,360 cells wrong, all 8 containers wrong). Container contents are nearly all wrong in every large blueprint. `water-base` whole at 12 bots placed 0 blocks in 15 game min (speed 0.21); the Original-ver1 whole-12 rerun never got a PC slot. Largest classes: stall, unreachable (no stance), timeout.
- **Sorter rule:** `rust/aipbot/src/circuits/rules.rs` + builder and planner fill order (`build-order/unit-rule-sorter.md`).
- **Where the time goes:** path search is 10 % of the host loop at 32 bots; driver 35 %, claim stance search 25 %, server tick 19 % (`sim-real/unit-host-cpu.md`). Bot time at 12 bots: walking + climbing 44.6 %, placing 27.6 %. Both waits of `unit-waits.md` lost and were reverted.
- **Speed:** N* = 12, default old builder; dense-seed claim kept: 270 per game minute steady (290 late), 3.5-3.7x short of 1,002 (`sim-real/unit-scale.md`). The 300-minute run on 90e4afa9 stopped `state=below` at 15.5 game min, 1,583 placed, projected minute 1,434 (`sim-real/unit-loadcurve.md`, last section; resume id `1214-124757-b12` on the PC). **5-hour goal not met.**
- Next: `docs/proposed/PLAN-20261212.md` section 9 and REMAINING-WORK A5.

## 2026-12-13 14:15 JST: START HERE (project renamed ALUMINUM; repo github.com/I-yuki-0424/ALUMINUM)
Goal (owner 2026-12-12): main storage blueprint (369x57x369, 300,650 blocks) in 4 h with 50 bots = 25 blocks per bot-minute (crew size may be lowered to where
load and speed balance); B2 acceptance = every T26 test >= 80 % and runs through; portable dev container; README; debug plan. Schedule: task `sch_5zfANAE18q9_Kpg1`,
fix queue `sch_zgdfI-oksBlrKAR4`. Plans: `docs/proposed/PLAN-20261212.md`, `docs/proposed/DEBUG-PLAN-20261212.md`. Designs outside the repo: `/mnt/data/forgeaip-play/msbuild/design/`.

State: GitHub main = 555f57e7 (gated, deployed to hub, creative, survival: consoles + bot hosts); main-stage = local main (third mine_b fix, being judged by the gate
timer). aip-gate.timer and aip-deploy.timer ACTIVE: push work to `refs/heads/main-stage`, the gate (about 2.3 h) fast-forwards main, the deploy follows when a world is idle.

Measure of the builder: `scripts/sim/msbench.sh` (`MSBENCH_ON=pc`), six fixed regions `scripts/sim/msbench-set.sh` (docs/proposed/sim-real/unit-msbench.md).
- Old builder, whole blueprint, steady blocks per bot-minute: 12 bots 5.44 -> 15.60 after "the mover keeps the bot's access column across walks" (unit-keep-access.md,
  on main). 24 bots: 2,195 placed in 14.9 game min (per bot about 6). Crew output saturated at about 100 blocks per game minute before that change (load curve in unit-msbench.md).
- Tried and dropped (do not retry as is): claims gated by the planner's dependency order (BUILD_ORDER=auto, branch order-claim: no gain, temporaries not reduced);
  keep-access parts 2 and 4 and the column cap (collapse at 12 bots); the seven supply fixes of branch fallback-supply on top of keep-access (whole blueprint 12 bots
  steady 7.38 vs 15.60: loses; R5 x 12 gains 12 %: bisect was not finished, runs in /mnt/data/forgeaip-play/t26/out/msbench-set/sk-*).
- New path (opt-in, not working yet): planner `rust/aipbot/src/build/sequence` (AIPORDER 2, areas by dependency depth, difficulty, stances, seams; dry-build faults on the
  main storage 1,745 = 0.6 %, CI-build 0) and executor `rust/aipbot/src/build/line` (BUILD_PLAN): executor places little (plans send bots to unreachable stances; supply.rs:677
  takes whole stacks). Planner model: best finish 10.6 h at 50 bots, 23-55 % blocked. Two planner tests are #[ignore]d with their defects named (rails plan_all end cells;
  CI-build blocked share 25.9 %). Procedure registry + repair (`sequence/procs.rs`, `repair.rs`), ML ranker (`sequence/mlrank.rs`, tools/order-ml: hand rules 91.9 %, model 90.3 %,
  hand rule + 8 model samples 99.6 %): built, not wired in.
B2 on the Rust server (30 lines each, plan /mnt/data/forgeaip-play/t26/out/b2plan-1213r.txt; sweeps need LINE_MEM=5g PC_JOBS<=6): place_a 100 %, place_b 100 %, move_b 80 %,
move_a 81 %, mine_a 90 %, mine_b 23/30 = 77 % (was 63 %; docs/proposed/sim-real/unit-mineb-timeouts.md, unit-mineb-water.md). Running: jobd agent a1213-1210-2ddb0557 (branch
mineb-last: s010 corner, r6 fill blocks) for the one line still needed.
Console (work console, all on main): Helper page (debug cheats per world; materials chests, mining/travel kits, "Clear the blueprint's site" = UNTESTED), fast litematic preview,
job delete for every kind, crew default, job mirror refreshed after a host reconnect, Snapshots page for Rust-server runs (stuck snapshots incl. unreachable/step_failed).
Open (fix queue): site clearing on natural terrain fails (creative world build never reaches placement; use the helper's clear or fix the pit units); helper site-name fix not
exercised; `scripts/dev.sh sim` is not the simulated CI; README numbers predate keep-access. Heavy jobs are spread over the VPS and the owner's PC by free capacity (owner 2026-12-14, binding: "Distribute the load. Allocate it according to each machine's resource strength"; `scripts/pc/host.sh`, slot table per machine, wait only when both are full; pin a host only for same-host speed comparisons).
Never `pkill -f` by pattern (it killed two agents on 12-12); brief agents with file:line, where/what/how.

## Earlier sessions

## 2026-12-14: jobd plan p1213-1637 (PRs 71-83, all on main): START HERE
Instruction (owner 2026-12-13): main storage within 5 hours with a suitable crew; early stop as the standard for test runs, resumable; win B2 mine_b.
- **mine_b: done on the Rust server.** 24/30 = 80 % (sweep `m24-full1`, r6 won, none lost; `docs/proposed/sim-real/unit-mineb-water.md`). Left: B2's one real run; a move_a regression sweep of that branch was not run.
- **Early stop and resume: done.** `EARLY=0` turns it off; `STALL_MIN`, sweep `NEED=` and `RESUME=1` (`unit-earlystop.md`; two of 23 passing lines end with another `[det]` hash); msbench `GOAL_MIN`, `state=stalled|below`, `RESUME=<run id>` (`unit-msbench.md`).
- **5 hours: NOT met.** Needed 1,002 blocks per game minute. N* = 12 bots (real-time speed); steady 184 -> 246 after limit-2 (`docs/proposed/build-order/unit-limit-2.md`); limit-1 lost and was removed (`unit-limit-1.md`). The one 300-minute run stopped early at 15.5 game minutes, projected finish minute 1,425 (`unit-loadcurve.md`). Next: walking and climbing (31 % of bot time), host speed above 12 bots (output peaks at 32 bots, 369 per minute).

Goal (owner 2026-12-08): make the Rust server the place where bot behaviour is debugged at realistic conditions, so real-server testing drops to
at most one run per large task; then resume B2 (docs/proposed/REMAINING-WORK-20261206.md). Schedule task `sch_pMx1I1BGT9ovpIPd`, VPS hold `sch_helof5h2leXMzDew`.

Why the simulated CI could not be trusted (evidence): sim move_a 4/4 vs real 1/12 (B1, chunk borders under load); A4 727 vs 774-781 wrong;
chunks are served all at once (no PlayerChunkSender); wall-clock timers on the sim path (host back-off/debounce, client batch estimate,
TOTAL_MIN/WRAP_MIN); one fixed seed per CI test; night/mob deaths (all remaining real move_a failures) not shown by the sim (unverified).

Done: a1208-2147-6c6e7b6a `t094-base` landed on main 904d963d (docs/proposed/sim-real/unit-base.md: D1 chunks never sent if not ready, D2 spreadplayers into sea, D3 day 6000, D4 selectors miss mobs, D6 CI never at night, D7 deaths 1 vs 7).
Landed on local main, pushed only to stage-t094-main until validate.sh passes after chunks+fid: t094-clock (0ba350b9), t094-chunks (b3d23c6d; sim move_b now red: the round view finds a deeper cave where the bot gets stuck = a bot fault for B2), t094-fid (d30e5833: spreadplayers, day 0, selectors, SIM_VIEW=10, plan line move_n; open D8 join scatter), t094-b4tool (2bff9ec4: scripts/ci/b4.js), t094-spawn (join scatter, lint exception gone), t094-lat (7b823ee5: latency + think cost in SimProfile; no effect on move_a; place_c [det] not repeatable on main).
State 2026-12-09 05:35: every unit landed (base, clock, chunks, fid, b4tool, lat, spawn, pcdet, deaths); main 4d240534 validated (validate.sh deaths094 6: VERDICT OK; npm test 124/124) and pushed.
TASK-094 DONE 2026-12-09 09:25 (main 34407193+, validate.sh VERDICT OK, npm 125/125). Single real run ci-1209-0602-691f51d5-t094-real vs simci-1209-0538-4d240534-t094-sim:
B4 6/11 same verdict; docs/proposed/sim-real/B4-RESULT.md. Fixed after it: ServerReplay start dropped bots (tags/place_b/container_b NO_RESULT, harness),
sim dropped window -1 set_slot. The simulated CI now stands in for move_a, move_n, mine_b, build_t; tags/place_b/container_b once the next real run confirms.
NEXT (B2, per REMAINING-WORK): iterate on the Rust server only (scripts/sim/ci.sh, scripts/sim/seed_run.sh, SIM_PROFILE=quiet|loaded); the next real run is
B2's single confirmation. Open sim gaps: place_c 2 stuck units then `stalled` in the sim (123 vs 688 right cells), move_b/place_a starts differ (pin starts;
check the real view distance 4 vs 10 claim), host does not log a bot's close reason, deaths per night need more seeds.
Open (unit pages): move_b fragile at view 10 (bot), D8 done, deaths gap 6/8 9 vs real 5/8 7 measured before the last fixes, loaded profile harsh (move_a 0/8).

## 2026-12-09 16:10 JST: Rust server for the owner's own client (unit human)
Running: container `aipsim-human` (`scripts/sim/human.sh up|down|status|rcon`), `aipbot sim serve --speed 1` = 20 ticks/s, tailnet 100.77.246.23:25632, seed -3948922381433624433,
schedule hold sch_OwP-z3Il4VtSw2FT (ends 2026-12-10 15:58). Verified by protocol checker + mineflayer only; owner's GUI check pending. Gaps: no light data, one heightmap
for all chunks, no block entities, no command tree/recipes/abilities/world border at join, chat text not shown (docs/proposed/sim-real/unit-human.md).
Branch: cf6c64be..4c953869 on local main, pushed only to refs/heads/stage-human; push to main after `scripts/pc/validate.sh` VERDICT OK (deferred: it would load the
VPS while the owner plays). SIM_HUMAN=1 gates every change except the status ping; sim CI [det] equality not yet run.

## 2026-12-09 20:40 JST: owner's first play test, 7 fixes landed (units h-*)
Owner (Seia_Y, OP level 4 now, ops in /mnt/data/forgeaip-play/sim/human/ops/ops.json) reported 7 problems; all fixed on local main f624d55b+ (gate.sh h: ok 791 tests,
scripts/bot/test.sh ok), redeployed to aipsim-human 2026-12-09 20:36, strict checker OK. Pages docs/proposed/sim-real/unit-h-{op,biome,sound,ore,respawn,proj,place}.md.
Bot packet streams CHANGED (biomes, sounds, event 13 at join/respawn + view resend, bundles + motion at pairing, head-yaw placement, needs-tool mining speed):
[det] hashes differ; run `scripts/pc/validate.sh` + `scripts/sim/ci.sh` before pushing main (deferred while the owner plays; pushed only to stage-human).
B2 lead from h-ore: the bots read minecraft-data's wrong material `incorrect_for_wooden_tool` for 101 blocks (iron/copper/gold/diamond ores, obsidian...): they dig them
up to 4x slower than a real client (90 vs 23 ticks) and build/mover.rs tool_for picks no pickaxe. Fix in the bot registry load (map to mineable/pickaxe).
Unreproduced: Tweakeroo diagonal placement (owner to retry with Carpet accurate-placement protocol off).

## 2026-12-10 00:50 JST: is the Rust server usable for B2? (owner question; sweep + speed units running)
Owner: B2 debugging made no progress; the Rust server must give wide, fast answers (many seeds on all cores: VPS 12 + PC 16 threads), not one slow test.
Found: a JOBS=3 fitness check (killed agent a1209-2329) took >1 h: full T26 tests run at ~2.7x real time on one core (mine_a), and seed_run.sh overwrote
every line's result (`<test>-w0.json`). Simulated CI on 6cfdbb9d (1209-2336-6cfdbb9d-b2fit): 73 s wall, verdicts as on 4d240534.
Running (jobd): a1210-0047-7f3f3024 branch sim-sweep (scripts/sim/sweep.sh: unique results, all VPS cores + PC shard, aggregate table, unit-sweep.md);
a1210-0047-2a6ee6cf branch sim-speed (profile + speed up one full test, outputs identical, unit-speed.md). Then: land both, run the B2 sweep
(move_a/move_b/mine_a/mine_b/place_a/place_b, dozens of seeds, real B2 seeds from simci-seed-b2fit-*/plan.txt) and compare to the real B2 runs in /mnt/data/forgeaip-play/b2.
2026-12-10 03:10: landed sim-sweep (scripts/sim/sweep.sh, VPS+PC, cross-host [det] equal) and sim-speed (SIM_PROF, per-seed gen cache; mine_a 2.8x, move_a 2.0x warm).
B2 sweep sweep-b2a (152 lines, 81 min, PC 101 / VPS 38): sim vs real rates mine_a 78 % vs 76 % (both unreachable), move_a 52 % vs 51 % (both deaths:
skeleton/creeper/drowned; 13 lines OOM at 2 GB), move_b 63 % vs 58 %, place_a 100 vs 100, place_b 50 % vs 100 % (sim-only timeouts: investigate),
mine_b 37 % vs 23 % (sim timeout vs real dirty_layer). Real table: /mnt/data/forgeaip-play/t26/out/real-b2.tsv.
Running: a1210-0307-83635883 sim-unload (vanilla chunk unloading/entity-ticking/spawn range; speed + likely mob-cap fidelity),
a1210-0308-27c75e0c sweep-mem (LINE_MEM, CAP override, gen cache in sweeps), a1210-0308-25f77d98 placeb/mine_b gap investigation.
2026-12-10 06:30: all four server units landed (sweep, speed, worldspawn, unload, r5fluid; main 28a6c062+). B2 fitness measured:
docs/proposed/sim-real/B2-FITNESS.md (sweep-b2b: failure classes match real on all six B2 tests; rates need one same-commit real run; move_a 1.2x/line).
validate.sh sim 39 running (jobd j1210-0625-6de93d35, log /mnt/data/forgeaip-play/t26/out/validate-1210.log): push main only on VERDICT OK.
NEXT: B2 bot work on the Rust server with sweeps (journey deaths, mine_a unreachable, mine_b water pits/rescue loop, builder tidy pass extras_of).

## 2026-12-10 13:00 JST: git tidy, owner starts editing code (read CONTRIBUTING.md)
Owner edits code by hand from now on: `fix/*` and `owner/*` branches are theirs (CLAUDE.md "The owner edits code too"). Git state: one branch (main) locally and on
GitHub; 78 remote branches deleted (all merged or patch-equal); unmerged history kept as tags archive/{b2water,t090-a-ground,t090-r-rails,
claude-fix-end-movement-bug-ViRg6,jules-ai-commands-mod-blocks}; all jobd/.claude worktrees removed. t094-pcdet (place_c repeatable, never landed
despite the 12-09 note) merged now; GitHub CI's SIGABRT (test_core_crew_pure heap) fixed in the test. rust-toolchain.toml pins 1.99.1.
validate.sh sim 39 on the merged main: jobd j1210-1245-694dc358 (log /mnt/data/forgeaip-play/t26/out/validate-1210b.log); push main after VERDICT OK.
The repo is PUBLIC (the VPS-wide CLAUDE.md wrongly lists it as private).

## 2026-12-11 03:30 JST: TASK-20261211-095 Rust-server fast mode, speed measurement, B2 resumed (schedule sch_XVzVjPq18Gc-rG5D, VPS hold sch_9w-8-0KPZG1sXmnt)
Owner approved (chat 12-11): (1) Paper-style activation range for far idle mobs, (2) spawn cache + trimmed categories, (3) gen worker pool on spare cores;
then measure the gain, then B2. The owner's branch fix/rust-server-slow (main checkout, uncommitted .vscode/settings.json) is theirs: untouched.
Landed on main fa36159f (validate.sh fast 14: VERDICT OK, dt 372/374, wg 100 %, host_sim ok; log /mnt/data/forgeaip-play/t26/out/validate-1211.log), pushed:
- fast-act (docs/proposed/sim-real/unit-fast-act.md): SIM_FAST=1 / SIM_ACT, idle mobs > 48 blocks from every player get an inactive tick; mob tick -61..-73 % in the bench, mob counts/turnover equal; off = main's hash.
- fast-spawn (unit-fast-spawn.md): EXACT fixes always on (per-chunk column-height invalidation, air-section skip): spawn cost -60 % in moving runs, outputs identical. Its fast mode (bats off, water gate) gave no gain.
- fast-gen (unit-fast-gen.md): pool + gen cache proven identical (10,456 checked hits, [det] equal 1/2/4 cpus); 2 cpus per line = 1.07x only, LINE_CPUS stays 1.
Running: jobd j1211-0324-97fb5080 = /mnt/data/forgeaip-play/t095/measure.sh: three sweeps, gen cache off, VPS JOBS=6: t095-base (eb4fcebe = stage-t095-base, 12 move_a/mine_a real seeds @vps),
t095-exact and t095-fast (full B2 plan on main, the same 12 lines @vps + SIM_PROF=1). Outputs /mnt/data/forgeaip-play/t26/out/sweep-t095-{base,exact,fast}/summary.txt.
Speed = game/wall of the @vps lines across the three; fidelity of SIM_FAST = rates and failure classes exact vs fast on the same seeds.
B2 units running (brief /mnt/data/forgeaip-play/t095/B2-COMMON.txt; sweeps @pc; branches b2night a1211-0325-4cf234a6 (move_a deaths), b2tidy a1211-0325-d3b1983b
(builder tidy pass digs terrain), b2mineb a1211-0325-a06d18f8 (water pits, rescue loop), b2minea a1211-0325-3413bd25 (unreachable, ore tool material)).
NEXT: read the three summaries, write docs/proposed/sim-real/unit-fast-measure.md; land B2 units that show A/B gains; validate; push; one full B2 sweep.

## 2026-12-11 18:00 JST: TASK-095 done (fast mode measured, B2 second pass landed); main 629c0dbe+ pushed
- **Speed:** docs/proposed/sim-real/unit-fast-measure.md. The same 12 move_a/mine_a lines: old eb4fcebe 2.36x game/wall; new exact 2.72x (+15 %, `[det]` identical); `SIM_FAST=1` 2.97x (move_a +38 %, mine_a +29 %). Full B2 sweep 6197 s exact vs 3831 s fast.
- **SIM_FAST fidelity**, same commit and 152 lines: equal rates and classes on move_a, mine_a, mine_b, place_*; move_b 83 % vs 70 % (6 vs 1 mob deaths, p≈0.1): keep move_b exact.
- **B2 second pass:** b2night, b2tidy, b2mineb, b2minea, plus b2-regfix (JS-oracle rows retired for the ore-material change). Equal seeds, before -> after:
  move_a 78 -> 82, move_b 83 -> 83, mine_a 89 -> 90, mine_b 47 -> 57, place_a 100 -> 100, place_b 88 -> 100.
  Checks: validate.sh VERDICT OK on de4eb725; npm 125/125; scripts/bot/test.sh ok on 629c0dbe.
- **Hazards:**
  - Parallel `scripts/bot/test.sh` runs take 32 GB of disk each, and stale `aip/target/<unit>` dirs filled the root fs: check `df -h /` before parallel Rust units.
  - Cancelling sweep.sh leaves PC containers: kill `sweep-<label>-*` by name.
  - Drawn sweep seeds differ between old sweeps: compare only sweeps of one plan expansion.
- **NEXT (B2 third pass, REMAINING-WORK B2 "Second pass ... Left"):**
  - move_a: drowned and tridents by day near water.
  - mine_b: cave-bridge falls, coast water-rescue loop, s007.
  - mine_a: shaft refusals "not standing on ground".
  - Iterate with `CI_ENV`/line `SIM_FAST=1` (not move_b).
  - Then the single real B2 run on one commit and seed set.
