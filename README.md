# ALUMINUM: AI Logic Using ML Is Not Ubiquitous Mashup

> **Renamed (2026-12-12):** this project was `forge1201-MODED-AIPlayer` (ForgeAIP). It is now **ALUMINUM** (*AI Logic Using ML Is Not Ubiquitous Mashup*). Forge development is frozen for now so that things can first be perfected on vanilla, and the old name no longer described the project. GitHub redirects the old URL. Paths, branch names and task ids in older documents still use the old name.

This repository is a bot system for Minecraft (Fabric 1.21.1). It works with deterministic logic, RL and ML, and has no LLM in its loop. It has three parts:

1. **The bot host** (`rust/aipbot`, Rust, std only): many bots in one process, one world store per world, and a work service over a unix socket. It moves, mines, builds and crafts.
2. **The Rust server** (`tools/sim`, Rust, std only): a port of vanilla 1.21.1 that must behave like the real Fabric server (bugs, order and random draws included). Bots and server run in lockstep in game ticks, so a simulated run is repeatable and nothing on that path reads the wall clock. It is checked against a real server by a differential test and a world-generation oracle.
3. **The harness and console** (JavaScript, maintained only as far as the Rust side needs it): the T26 test scripts, the simulated CI and the web console. The JavaScript bot body is frozen (owner 2026-12-03).

The current priority debugging goal (owner 2026-12-12, `docs/proposed/PLAN-20261212.md`): build the owner's main storage blueprint (369 x 57 x 369 box, 300,650 blocks) in 4 hours with 50 bots, which is 25 blocks per bot-minute. Every builder change is judged by one number: **blocks placed per bot-minute of game time**.
If it works out, I plan to put a timelapse in a showcase video. Please look forward to it.

100 % of the code was written by Claude Code. The architecture and the decisions are the owner's.

## Why ALUMINIUM?
First, please turn a blind eye to the difference in the spelling of aluminium. I really wanted to make the initials fit.
Aluminium is a light metal that is easy to work. This bot system runs far more lightly than the many AI bots that lean heavily on LLMs, and it is as flexible in its work as aluminium is soft.
Aluminium is also used in aircraft and elsewhere as a substitute for copper and iron. I chose the name in the hope that this system will stand as a replacement for heavy copper, that is, a replacement for people.
Incidentally, as many of you may know, aluminium takes an enormous effort to refine. It uses a great deal of electricity and yields only a little.
This system is exactly the same: it melts through piles of tokens, electricity and money, and what comes out is a fix of a few lines :/

## Future development goals

1. In the Litematica structure building now in progress, make it possible to build circuits with deep order dependencies, such as BUDs.
2. Bring building speed up to human level. If the fast view movement and precise actions that only a machine can do mesh well with the decision process, it should be able to run extremely fast.
3. Add a mode that runs alongside a world eater and goes around breaking obsidian and the like. It needs a design that can keep processing a vast area, and the bot must be able to work without getting caught by falling TNT. Not started yet.
4. Make elytra usable. This will also be a prerequisite for goal 3. The current bot dies easily, and losing every elytra each time would be unbearable.
5. Add bot functions that are more flexible than Carpet's fake player and simply keep doing chores. For example, I want it to be able to keep fast-crafting, manage item counts in storage and make whatever is short, go and run farms, and so on.
6. Have a lightweight LLM handle instructions from chat, so there is no need to go back and forth to the console. This is not very difficult, but I dislike using LLMs for everything and built this around ML, so I have mixed feelings.

# Quick start (dev container, Docker is required)

```bash
git clone https://github.com/I-yuki-0424/ALUMINUM.git && cd ALUMINUM
scripts/dev.sh build          # image on first use and `npm ci`, then aipbot and the Rust server in release mode
scripts/dev.sh sim move_a     # one test of scripts/ci/plan.txt on the Rust server (all inside the container)
```

`scripts/dev.sh test` runs rustfmt, clippy `-D warnings`, the Rust unit tests of `rust/aipbot` and `npm test`. `scripts/dev.sh shell` opens a shell in the container.
"Reopen in Container" also works with `.devcontainer/devcontainer.json`. For details of this path, what it does not cover and the measured times, see `docs/guides/PORTABLE.md`.
Exit code of `sim`: 0 = every trial passed, 1 = the run worked and a trial failed, 2 or more = the run itself broke.

### Without the container

You need Cargo (rustup; `rust-toolchain.toml` picks 1.99.1).

```bash
tools/sim/build.sh                         # the Rust server -> tools/sim/target/bookworm/release/forgeaip-sim
scripts/bot/build.sh                       # the bot host    -> rust/aipbot/bin/aipbot
mkdir -p /tmp/w/region && rust/aipbot/bin/aipbot sim run --regions /tmp/w/region --seed 42 --spawn auto --bots 2 --ticks 600 --mode walk --hash
(cd tools/sim && cargo test --release)     # tests whose fixtures are absent print SKIP
```

`scripts/env.sh` sets the roots. `AIP_DATA` holds local data (cached worlds, results, build dirs) and defaults to `~/.local/share/aip`.

## Throughput bench (the number that judges the builder)

```bash
export MS_LITEMATIC=/path/to/your/mainstorage.litematic    # NOT in this repository (it is public); unset = exit 2. Downloadable from Discord servers such as Storage Tech
BOTS=12 GAME_MIN=30 CAP=25 scripts/sim/msbench.sh                                  # the whole blueprint
BOTS=12 GAME_MIN=30 REGION=138,0,138,233,56,233 scripts/sim/msbench.sh             # a 96 x 57 x 96 box of it
```

It prints two lines: `MSBENCH bots=.. placed=.. right_server=.. valid=yes|no rate=.. steady=.. startup_s=.. temps_per_block=.. trip_s=.. idle_s=.. walk_s=.. climb_s=.. place_s=.. speed=.. state=..`
(`rate` = cells the server confirms per bot-minute over the whole run, `steady` = after the first placement; `placed` is the builder's own count. A run that something unrelated disturbed
prints `valid=no rate=none why=..` and exits 5: CLAUDE.md "Measurement validity"). The last line is the verdict, `RESULT validity=.. progress=.. correct=..`,
and the exit code agrees with it: 0 = complete and correct, 3 = a valid measurement of a build that is not (a timed speed run ends so), 5 = invalid. It runs through `scripts/sim/ci.sh`, so it is **VPS-bound** (see PORTABLE.md,
"Files that follow this guide, and those that do not"). It also needs a main storage blueprint. Method and baselines are in `docs/proposed/sim-real/unit-msbench.md`.
The blueprint-free builder regression test is the `build_ci` line of `scripts/ci/plan.txt` (`tests/fixtures/CI-build.litematic`, 1,908 cells). Whether `scripts/dev.sh sim build_ci` runs it is unverified.

## Status (measured on 2026-12-12 unless a date is given; every number has a file behind it or is marked)

The builder rates of 2026-12-17 and 2026-12-18 are cells the server confirmed. The older ones were taken with `JUDGE=0`: they are the **builder's own count** and not comparable with them.

| Item | Measure | Value | Where |
| :-- | :-- | :-- | :-- |
| Builder, whole main storage, Rust server, 12 bots, 30 game minutes, items from the chests (2026-12-17, 5 start seeds, all valid) | new right cells per crew game minute, server-judged: median (min to max) | old builder (the default): 146.5 (94.0 to 159.2); sweep builder (`BUILD_SWEEP=1`): 817.0 (635.2 to 890.9). 1,002 are needed for 5 hours: **not reached on any seed**. No run finished; 1,121 of 1,121 containers wrong with the sweep builder. The time to finish is not measured | `docs/results/eval-101-sim.md`, `docs/results/REPORT-101.md` |
| Builder, region of 26,919 cells, real Fabric servers, 4 bots, 30 minutes (2026-12-18, 3 worlds) | the same | old builder 15.1 (14.2 to 18.7); sweep builder 790.3 (677.0 to 793.9). None finished | `docs/results/eval-101-real.md` |
| Small iron farm on natural ground, 4 bots, 60 minutes | the same | Rust server, 5 seeds: old 18.0, sweep 20.0; real, 3 worlds: old 18.5, sweep not run. None finished | same two pages |
| Builder, real server, 12 bots, whole blueprint | blocks per bot-minute (builder's own count) | 0.66 (1,676 blocks in 211 minutes; the host was killed by the OOM killer at 3 GB) | `unit-msbench.md` |
| Where real bot time went (the run above, 12 bots) | share of counted bot time | supply trips 35 %, idle 29 %, walking 32 %, placing 0.9 % | design notes of 12-12, summarised in `PLAN-20261212.md` |
| Static order planner | dry-build faults on a small CI blueprint packed with circuit components and the like (8 areas) | 58, not clean; rails are the main open class | `docs/proposed/build-order/unit-plan.md` |
| Static order planner, main storage (64 areas) | plan time; dry build | plan 6.6 s; dry build not passed (a 12-area sample gave 15,474 raw faults, most of them rails) | same page |
| T26 acceptance (owner 2026-12-12) | each test about 80 %, with a run that gets through to the end | mine_b reached it on 2026-12-13: 24/30 = 80 % on an equal-seed Rust-server sweep (was 23/30); the evaluation on at least 3 real worlds is still to do | `PLAN-20261212.md` section 6, `docs/proposed/sim-real/unit-mineb-water.md` |
| CI-build (1,908 cells), Rust server, 8 bots, 30 game minutes (2026-12-17, 5 start seeds) | wrong cells, median (min to max) | old 722 (675 to 891), sweep 627 (511 to 863): **no conclusion**, one repeat of the old builder was not reproducible. Switching the default is therefore not decided; it stays the old builder | `docs/results/eval-101-sim.md` |
| Owner blueprints on the Rust server (2026-12-14) | built exactly | 8 of 52 after the fix units (redstone lines and one box loader, up to 57 blocks); nothing of 100 blocks or more; no main-storage crop (best: 0.7 % cells wrong at 16 wide, contents wrong) | `docs/proposed/build-order/unit-bp-survey.md`, `unit-bp-sizes.md` |
| Where the host time goes, 32 bots (2026-12-14) | share of the game loop | path search 10 %, builder driver 35 %, claim stance search 25 %, server tick 19 % | `docs/proposed/sim-real/unit-host-cpu.md` |
| Sorter rule (owner rule 1) | lower hopper filled before the filter | in the builder and the planner; 129 sorters in the main storage | `docs/proposed/build-order/unit-rule-sorter.md` |
| Same verdict simulated and real | B4 | 6 of 11 | `docs/proposed/sim-real/B4-RESULT.md` |
| Server speed | game time per wall time on 12 move_a/mine_a lines | exact 2.72x, `SIM_FAST=1` 2.97x | `docs/proposed/sim-real/unit-fast-measure.md` |
| Memory of the survey | one 163 x 72 x 339 box | 301 MB -> 15 MB | landed 2026-12-12 |
| Real tick rate of the Rust server vs the Java server, memory of the whole host | | unmeasured | |

In progress on branches (not landed, so not counted above): `pipe-p1a` (areas by dependency depth, per-block difficulty, stances, plan file v2), `pipe-p1b` (rail, piston and
water rules, verifier), `pipe-p2` (the line executor `build/line`), `pipe-p3` (procedure registry and repair), `order-ml` (ranking model), `fallback-supply` (cheap fixes of the old path),
`bench-targets` (six fixed regions as comparison targets).

## Repository map

| Path | What |
| :-- | :-- |
| `rust/aipbot/` | the bot host: protocol, net, world, client, act, skills, nav, build (job, drive, mover, supply, `sequence/` = the static order planner), host service and the simulated CI |
| `rust/aipcore/` | planners and physics shared by the host and the JS side (wasm) |
| `rust/aipserver/` | wraps a real server jar for normal mode |
| `tools/sim/` | the Rust server: world generation, mobs, redstone, fluids, saving, the differential scenarios `dt/` |
| `tools/dt-mod`, `tools/wg-oracle-mod` | Fabric mods that produce the real-server side of the differential test and the generation oracle |
| `scripts/` | `dev.sh` (container), `sim/` (CI, sweeps, `msbench.sh`), `bot/` (build, tests), `pc/` (merge gate), `t26/` (real test worlds), `ci/` (test plan) |
| `src/`, `public/`, `tests/` | the JavaScript side: console, harness, frozen bot body; `npm test` |
| `docker/`, `.devcontainer/` | dev image, runtime image, test worlds |
| `docs/` | map in `docs/README.md` |

## Where the plan and the rules are

- Plan of 2026-12-12: `docs/proposed/PLAN-20261212.md`. Debugging method: `docs/proposed/DEBUG-PLAN-20261212.md`. Everything still open: `docs/proposed/REMAINING-WORK-20261206.md`.
- Rules for people and sessions that edit the code: `CONTRIBUTING.md` (branches, gates, what not to break) and `CLAUDE.md` (commands and the code map). Behaviour rules: `docs/core/MASTER_GUIDANCE.xml`.
- Main storage blueprint facts: `docs/proposed/MAIN-STORAGE-v1.md`. The Rust server: `docs/proposed/FABRIC-ENGINE-v1.md`.

## History

The first version was a Mineflayer bot with an LLM at its core on a Forge 1.20.1 server (FML3 bridge, action layer, command stack, learned movement experts). That path is frozen and
no longer the default. It is described in `docs/ARCHITECTURE.md`, `docs/implemented/` and `docs/archive/`. Forge 1.20.1 mod support is on hold, and the development environment is Fabric 1.21.1.

## Console features (JavaScript, maintained)

- WEBUI console (one page per world): shows bot status, instructions and load. With RCON on and the bot opped, you can give it debug items. That is cheating, so be careful.
- Pit (open-pit mining; confirmed at 2 x 2 chunks, temporary movement blocks sometimes remain), Place (simple block placement), Structure (NBT builds), Tag (tag chests and shulker boxes so bots supply themselves from them), Inventory (view and move items).
- Litematica: builds from Litematica blueprints and shares them with Syncmatica. It can place observers by direction, L-shaped rails, hoppers with filters and blocks at height. It succeeded on 90 % of Verixs's Extremely Efficient Portal based Farm stacked 10 layers. Order-dependent machines are what the 2026-12-12 plan sets out to replace.
- The other tabs are for development: Snapshot (a 2D view of where a bot got stuck), Brain (the router's judgments and load), CI, LOG.

## Other

- The Rust server accepts clients, but do not expect it to reach the level of something like Pumpkin. Its tick speed against the Java server is unmeasured here.
- My name or things that should not be seen might be somewhere in here. If you find them, please quietly let me know.
- ~~Please overlook that the repository name differs from the README.~~ It started for Forge 1.20.1, and I develop on Fabric now.

## Acknowledgments

I express my gratitude to the developers of mineflayer, the origin of this project, and to the members of PrismarineJS.
I express my gratitude to Taichi of the Taichi server, which was the trigger for making this.
Decision-Process-order-driven, another repository I maintain, is derived from this AIBOT and reimports RL elements. Please regard it as sloppy research by a self-proclaimed ML researcher.