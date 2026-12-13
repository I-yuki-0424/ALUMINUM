# ALUMINUM: Rust bots and a Rust port of the vanilla 1.21.1 server, built to place a very large blueprint in survival

> **Renamed (2026-12-12):** this project was `forge1201-MODED-AIPlayer` (ForgeAIP). It is now **ALUMINUM**: *AI Logic Using ML Is Not Ubiquitous Mashup*. Forge development is frozen, so the old name no longer described it. GitHub redirects the old URL; paths, branch names and task ids in older documents still use the old name.

This repository is a bot system for Minecraft (Fabric 1.21.1) that works with determinism, RL and ML and has no LLM in its loop. It has three parts:

1. **The bot host** (`rust/aipbot`, Rust, std only): many bots in one process, one world store per world, a work service over a unix socket. It moves, mines, builds and crafts.
2. **The Rust server** (`tools/sim`, Rust, std only): a port of vanilla 1.21.1 that must behave like the real Fabric server (bugs, order and random draws included). Bots and server run in lockstep in game ticks, so a simulated run is repeatable and nothing on that path reads the wall clock. It is checked against a real server by a differential test and a world-generation oracle.
3. **The harness and console** (JavaScript, maintained only as far as the Rust side needs it): the T26 test scripts, the simulated CI and the web console. The JavaScript bot body is frozen (owner 2026-12-03).

The current goal (owner 2026-12-12, `docs/proposed/PLAN-20261212.md`): build the owner's main storage blueprint (369 x 57 x 369 box, 300,650 blocks) in 4 hours with 50 bots, which is 25 blocks per bot-minute. The one number that judges every builder change is blocks placed per bot-minute of game time.

100 % of the code was written by Claude Code. The architecture and the decisions are the owner's.

## Quick start (dev container, only Docker is needed)

```bash
git clone https://github.com/I-yuki-0424/ALUMINUM.git && cd ALUMINUM
scripts/dev.sh build          # image on first use, `npm ci`, then aipbot and the Rust server in release mode
scripts/dev.sh sim move_a     # one test of scripts/ci/plan.txt on the Rust server, all inside the container
```

`scripts/dev.sh test` runs rustfmt, clippy `-D warnings`, the Rust unit tests of `rust/aipbot` and `npm test`. `scripts/dev.sh shell` opens a shell in the container.
"Reopen in Container" works with `.devcontainer/devcontainer.json`. Everything about this path, what it does not cover and the measured times: `docs/guides/PORTABLE.md`.
Exit code of `sim`: 0 = every trial passed, 1 = the run worked and a trial failed, 2 or more = the run itself broke.

### Without the container

You need Cargo (rustup; `rust-toolchain.toml` picks 1.99.1):

```bash
tools/sim/build.sh                         # the Rust server -> tools/sim/target/bookworm/release/forgeaip-sim
scripts/bot/build.sh                       # the bot host    -> rust/aipbot/bin/aipbot
mkdir -p /tmp/w/region && rust/aipbot/bin/aipbot sim run --regions /tmp/w/region --seed 42 --spawn auto --bots 2 --ticks 600 --mode walk --hash
(cd tools/sim && cargo test --release)     # tests whose fixtures are absent print SKIP
```

`scripts/env.sh` sets the roots: `AIP_DATA` holds local data (cached worlds, results, build dirs) and defaults to `~/.local/share/aip`.

## The throughput bench (the number that judges the builder)

```bash
export MS_LITEMATIC=/path/to/the/owner/mainstorage.litematic    # NOT in this repository (it is public); unset = exit 2
BOTS=12 GAME_MIN=30 CAP=25 scripts/sim/msbench.sh                                  # the whole blueprint
BOTS=12 GAME_MIN=30 REGION=138,0,138,233,56,233 scripts/sim/msbench.sh             # a 96 x 57 x 96 box of it
```

It prints one line: `MSBENCH bots=.. placed=.. rate=.. steady=.. startup_s=.. temps_per_block=.. trip_s=.. idle_s=.. walk_s=.. climb_s=.. place_s=.. speed=.. state=..`
(`rate` counts the whole run, `steady` only what was placed after the first placement). It runs through `scripts/sim/ci.sh`, so it is **VPS-bound** (see PORTABLE.md,
"Files that follow this guide, and those that do not"), and it needs the owner's blueprint, which is not published. Method and baselines: `docs/proposed/sim-real/unit-msbench.md`.
The blueprint-free builder regression is the `build_ci` line of `scripts/ci/plan.txt` (`tests/fixtures/CI-build.litematic`, 1,908 cells); Whether `scripts/dev.sh sim build_ci` runs it is unverified.

## Status (measured, 2026-12-12 unless a date is given; every number has a file behind it or is marked)

| What | Measure | Value | Where |
| :-- | :-- | :-- | :-- |
| Builder throughput, whole blueprint, Rust server, steady state | blocks per bot-minute, 1 / 12 / 50 bots | 16.0 / 4.1 / 4.1 (target 25) | the `steady=` column of `msbench.sh`; whole-run rates with the start-up in `unit-msbench.md`: 11.8 / 3.0 / 2.0 |
| Builder, real server, 12 bots, whole blueprint | blocks per bot-minute | 0.66 (1,676 blocks in 211 minutes; the host was killed by the OOM killer at 3 GB) | `unit-msbench.md` |
| Where real bot time went (that run, 12 bots) | share of counted bot time | supply trips 35 %, idle 29 %, walking 32 %, placing 0.9 % | design notes of 12-12, summarised in `PLAN-20261212.md` |
| Static order planner | dry-build faults on CI-build (8 areas) | 58, not clean; rails are the open class | `docs/proposed/build-order/unit-plan.md` |
| Static order planner, main storage (64 areas) | plan time; dry build | plan 6.6 s; dry build not passed (a 12-area sample gave 15,474 raw faults, most of them rails) | same page |
| T26 tests on the Rust server (before -> after the second B2 pass, 2026-12-11, same seeds, 152 lines) | success rate | move_a 78 -> 82 %, move_b 83 -> 83 %, mine_a 89 -> 90 %, mine_b 47 -> 57 %, place_a 100 -> 100 %, place_b 88 -> 100 % | `REMAINING-WORK-20261206.md` B2 |
| T26 acceptance (owner 2026-12-12) | each test about 80 % and a run that gets through to the end | mine_b reached it on 2026-12-13: 24/30 = 80 % on an equal-seed Rust-server sweep (was 23/30); the one real run is still to do | `PLAN-20261212.md` section 6, `docs/proposed/sim-real/unit-mineb-water.md` |
| Builder after 2026-12-14, whole blueprint, 12 bots (the crew size the Rust server runs in real time) | crew blocks per game minute, steady | 246 (main before: 184); 1,002 are needed for 5 hours, so 4.1x short; the 300-minute run was stopped early at 15.5 game minutes, projected finish minute 1,425 | `docs/proposed/sim-real/unit-loadcurve.md`, `docs/proposed/build-order/unit-limit-2.md` |
| Same verdict simulated and real | B4 | 6 of 11 | `docs/proposed/sim-real/B4-RESULT.md` |
| Server speed | game time per wall time on 12 move_a/mine_a lines | exact 2.72x, `SIM_FAST=1` 2.97x | `docs/proposed/sim-real/unit-fast-measure.md` |
| Memory of the survey | one 163 x 72 x 339 box | 301 MB -> 15 MB | landed 2026-12-12 |
| Real tick rate of the Rust server vs the Java server, memory of the whole host | | **unmeasured** | |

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

The first version was a Mineflayer bot with an LLM at its core on a Forge 1.20.1 server (FML3 bridge, action layer, command stack, learned movement experts). That path is frozen and no
longer the default; it is described in `docs/ARCHITECTURE.md`, `docs/implemented/` and `docs/archive/`. The Forge 1.20.1 mod support is set aside; the development environment is Fabric 1.21.1.

## Features of the console (JavaScript, maintained)

- WEBUI console, one page per world: BOT status, instructions and load. With RCON on and the bot opped, it can hold debug items; that is cheating, so be careful.
- Pit (open-pit mining; confirmed at 2 x 2 chunks, temporary movement blocks sometimes remain), Place (simple block placement), Structure (NBT builds), Tag (tag chests and shulker boxes so bots supply themselves from them), Inventory (view and move items).
- Litematica: builds from Litematica blueprints, with Syncmatica sharing. It places observers by direction, L-shaped rails, hoppers with filters and blocks at height; it succeeded on 90 % of the Extremely Efficient Portal based Farm by Verixs stacked 10 layers. Order-dependent machines are what the 2026-12-12 plan replaces.
- Other tabs are for development: Snapshot (a 2D view where a bot got stuck), Brain (the router's judgments and load), CI, LOG.

## Other

- The Rust server accepts clients, but it should not be expected to reach the level of something like Pumpkin. Its tick speed against the Java server is unmeasured here.
- My name or things that should not be seen might be somewhere in here. If you find them, please quietly let me know.
- Please overlook that the repository name differs from the README: it started for Forge 1.20.1, and I develop on Fabric now.

## Acknowledgments

I express my gratitude to the members of PrismarineJS, the developers of mineflayer, which is the origin.
I express my gratitude to Taichi of the Taichi server, which was the trigger for making this.
Decision-Process-order-driven, another repository I maintain, is derived from this AIBOT and reimports RL elements; please regard it as sloppy research by a self-proclaimed ML researcher.
