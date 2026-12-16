# Flow diagrams of every live part (docs/flows)

Every flow of this repository exists here twice: as Mermaid source (`.mmd`, for LLMs and for editing) and as the image rendered from it (`.svg`, for people).
They show what the code does, not what other documents say about it.

| System | Directory | State |
| :-- | :-- | :-- |
| the Rust server (`tools/sim`) and the launcher `rust/aipserver` | `sim/` | drawn |
| the bot (`rust/aipbot`, `rust/aipcore`) | `bot/` | pending |
| the test harness and the evaluation | `tests/` | pending |
| operations: gate, deploy, consoles, worlds, tools | `ops/` | pending |

## How to read a diagram

- A box names the file and the functions that do the step: `serve/mod.rs tick()` is `fn tick` in `tools/sim/src/serve/mod.rs`. The `%% root:` lines at the top of the `.mmd` say
  where paths start; a file name alone after another file is in the same directory. A box without a function describes data or a decision.
- An arrow is a call or the next step in time. Numbers in boxes or on arrows give the order. A dotted arrow is an input or an optional path.
- A box with a dashed border is **a switch, or off by default**; a blue box is stored data.

## How to change one

1. Edit the `.mmd`. One flow per file, about 40 boxes at most (the check refuses more than 45): split it when it grows. No line numbers.
2. `scripts/flows/render.sh` renders what changed (docker, pinned mermaid-cli; `--png DIR` also writes images to look at).
3. A new diagram also gets a heading, one sentence, its image and its link in this file, and its name in [coverage.tsv](coverage.tsv).
4. `python3 scripts/flows/check.py` and `scripts/flows/render.sh --check` must pass. `npm test` runs both (`tests/test_flows_pure.js`); without python3,
   as in the gate's `node:20-slim`, it runs only the second and prints SKIP for the rest, so run `check.py` yourself.

**Added, renamed or removed a file or directory?** `check.py` fails until [coverage.tsv](coverage.tsv) has its row. Name the diagram that shows it, or run
`python3 scripts/flows/check.py --add-pending` to add `pending` rows. Delete the row of a file that is gone. The inventory is every directory and top-level file of `tools/sim/src`,
`rust/aipbot/src`, `rust/aipcore/src`, `rust/aipserver/src` and `src/work`, every file in `scripts/`, the units in `deploy/systemd`, every docker compose service and every directory of `tools/`.
A row is `item<TAB>diagrams`, `item<TAB>pending` or `item<TAB>excluded<TAB>frozen: ...` (or `discarded: ...`) with the document that decides it.
`check.py --strict [PREFIX...]` also refuses `pending`.

**What the check cannot see:** a function that still exists but is called from elsewhere, and a new file below a directory that already has its row. Look at the diagram when you change a flow.

## Where the code and its documents disagree

Found while drawing (2026-12-16); the diagrams follow the code.

| Text | What the code does |
| :-- | :-- |
| "bench" and "human" as modes of the server | `main.rs` knows `export`, `run`, `replay`, `compare`, `serve` and `dt`. The benches are ignored cargo tests; human mode is `aipbot sim serve` started by `scripts/sim/human.sh`. |
| `tools/sim/dt/KNOWN_DIFF.txt`, comments: 17 + 8, 23 + 17 and 1 differences | Two ids are listed. The comments are counts from earlier units. |
| `level.rs`, header: weather, raids and spawning are not modelled | They run as steps of the same file (`Step::Thunder`, `Step::SpawnState`, `Step::Spawn`). |
| `ticking.rs`, header: no spawning, lightning, freezing or snow | `chunks_next()` and `tick_chunk_rest()` do all of them. |
| `redstone.rs`, header: slime and honey are pushed as normal blocks, pistons move no entities | `sticky_block()` and `branch()` handle them, and `push.rs` moves entities. |
| `serve/mod.rs`, header: only moving pistons, furnaces and hoppers do something in the ticker list | Brewing stands, campfires, jukeboxes, crafters, bee hives, sculk catalysts and gateways tick too. |
| `poi.rs`, header: the `poi` region files are neither read nor written | `serve/save.rs` writes them; `serve/save_more.rs` reads the tickets. |
| `wg/structure/place.rs`, header: the pieces' blocks are not ported yet | `wg/structure/post.rs` and the piece files place them. |

Three behaviours differ from vanilla and no differential scenario shows them:

- **Drops of a dug block go straight into the digger's pack** (`serve/dig.rs destroy()`); only what does not fit becomes an item entity. The differential test sets `pop_drops`, so it runs the vanilla path.
- **A mob's hit ignores resistance and absorption** (`serve/mob/mod.rs player_hurt()`); falls, fire and hunger go through `serve/mod.rs hurt()`, which applies them.
- **A block can be placed into a mob**: `serve/place.rs place()` looks for players in the way only.

## The Rust server (`sim/`)

### How the server starts and is driven

**start modes** ([source](sim/start-modes.mmd)): The commands of the `forgeaip-sim` binary, the bot host that links the same library, the human mode and the benches.

![start modes](sim/start-modes.svg)

**open world** ([source](sim/open-world.mmd)): How a world folder or a recorded trace becomes a running `Server`.

![open world](sim/open-world.svg)

**request** ([source](sim/request.mmd)): One JSON request from the front end to the answer: every `op`, and what runs after each of them.

![request](sim/request.svg)

**lockstep** ([source](sim/lockstep.mmd)): One game tick shared by the bots and the server in one process, and who decides when time moves.

![lockstep](sim/lockstep.svg)

**login packets** ([source](sim/login-packets.mmd)): Login, configuration and play packets, in and out, in the front end that stands in for the network.

![login packets](sim/login-packets.svg)

### The tick

**tick** ([source](sim/tick.mmd)): One server tick in order, from the chunks beyond the window to the autosave.

![tick](sim/tick.svg)

**level steps** ([source](sim/level-steps.mmd)): The phases of the level inside the tick, and the steps the level hands back to the server.

![level steps](sim/level-steps.svg)

**scheduled random ticks** ([source](sim/scheduled-random-ticks.mmd)): How a block or fluid tick is scheduled and run, and how random ticks pick their cells.

![scheduled random ticks](sim/scheduled-random-ticks.svg)

**random draws** ([source](sim/random-draws.mmd)): Every source of random numbers and who draws from it.

![random draws](sim/random-draws.svg)

### Players

**join respawn** ([source](sim/join-respawn.mmd)): Where a player appears at a join and after a death, and what is sent.

![join respawn](sim/join-respawn.svg)

**player move** ([source](sim/player-move.mmd)): The checks a move packet passes before the position is taken.

![player move](sim/player-move.svg)

**player tick** ([source](sim/player-tick.mmd)): What the connection tick does for one player: fire, air, food, motion, portal.

![player tick](sim/player-tick.svg)

**survival damage** ([source](sim/survival-damage.mmd)): Damage to players and mobs, death, drops and experience.

![survival damage](sim/survival-damage.svg)

**containers** ([source](sim/containers.mmd)): Opening a menu, clicking in it, and keeping the client's copy right.

![containers](sim/containers.svg)

**commands rcon** ([source](sim/commands-rcon.mmd)): A command from RCON or a player to the change in the world.

![commands rcon](sim/commands-rcon.svg)

### Blocks

**block break** ([source](sim/block-break.mmd)): Digging: start, stop, the 70 % rule, the delayed break and the drops.

![block break](sim/block-break.svg)

**block place** ([source](sim/block-place.mmd)): Using an item on a block: menus, tools, placement and its checks.

![block place](sim/block-place.svg)

**block rules** ([source](sim/block-rules.mmd)): Plants, trees, bone meal, fire, falling blocks, dripstone and support rules.

![block rules](sim/block-rules.svg)

**block entities** ([source](sim/block-entities.mmd)): The block entities that tick, hoppers, and dispensers.

![block entities](sim/block-entities.svg)

**redstone** ([source](sim/redstone.mmd)): One block change through neighbour updates to wires, torches and diodes.

![redstone](sim/redstone.svg)

**pistons** ([source](sim/pistons.mmd)): A piston from the power check to the block that arrives.

![pistons](sim/pistons.svg)

**fluids items** ([source](sim/fluids-items.mmd)): Spreading water and lava, buckets, and the item entities that share the file.

![fluids items](sim/fluids-items.svg)

**light** ([source](sim/light.mmd)): The light engine: queued changes, decreases, increases, chunks that join or leave.

![light](sim/light.svg)

**weather** ([source](sim/weather.mmd)): Rain, thunder, lightning, ice and snow.

![weather](sim/weather.svg)

### Entities and mobs

**entity spawn** ([source](sim/entity-spawn.mmd)): Every way an entity gets into the level, with natural spawning in detail.

![entity spawn](sim/entity-spawn.svg)

**mob tick** ([source](sim/mob-tick.mmd)): The entity phase: which entities tick and what one mob's tick does.

![mob tick](sim/mob-tick.svg)

**mob goals path** ([source](sim/mob-goals-path.mmd)): Goals, targets, the path search and the walk along the path.

![mob goals path](sim/mob-goals-path.svg)

**mob brain** ([source](sim/mob-brain.mmd)): The mobs with a brain: memories, sensors, activities, behaviours; villagers.

![mob brain](sim/mob-brain.svg)

**mob families** ([source](sim/mob-families.mmd)): Which file holds which kind of mob.

![mob families](sim/mob-families.svg)

**entity packets** ([source](sim/entity-packets.mmd)): Which player is told what about which entity.

![entity packets](sim/entity-packets.svg)

**angles** ([source](sim/angles.mmd)): The angle and sine arithmetic that must match Java bit for bit.

![angles](sim/angles.svg)

### Chunks, world generation, files

**tickets sending** ([source](sim/tickets-sending.mmd)): Which chunks tick, which are loaded or dropped, and how they reach a client.

![tickets sending](sim/tickets-sending.svg)

**dimensions** ([source](sim/dimensions.mmd)): Portals, the other levels, and the change of level.

![dimensions](sim/dimensions.svg)

**worldgen serve** ([source](sim/worldgen-serve.mmd)): When the running server makes a chunk and what it does with the result.

![worldgen serve](sim/worldgen-serve.svg)

**worldgen stages** ([source](sim/worldgen-stages.mmd)): One chunk from its seed to CARVERS: biomes, noise, surface, caves.

![worldgen stages](sim/worldgen-stages.svg)

**worldgen structures** ([source](sim/worldgen-structures.mmd)): Structure placement, pieces and their blocks.

![worldgen structures](sim/worldgen-structures.svg)

**worldgen features** ([source](sim/worldgen-features.mmd)): The FEATURES stage: structures and features step by step.

![worldgen features](sim/worldgen-features.svg)

**save load** ([source](sim/save-load.mmd)): What is written to a world folder and what is read back.

![save load](sim/save-load.svg)

**fast mode cache** ([source](sim/fast-mode-cache.mmd)): `SIM_FAST`, the generation cache and the workers: what changes results and what does not.

![fast mode cache](sim/fast-mode-cache.svg)

### Checked against the real game, and the other modes

**known differences** ([source](sim/known-differences.mmd)): The differential test, its list of known differences, and limits no scenario covers.

![known differences](sim/known-differences.svg)

**rl run** ([source](sim/rl-run.mmd)): `run`: the simulator as the environment of the RL learner.

![rl run](sim/rl-run.svg)

**replay export** ([source](sim/replay-export.mmd)): `replay`, `compare` and `export`: recorded real traces against the simulator, and tiles from region files.

![replay export](sim/replay-export.svg)

**aipserver** ([source](sim/aipserver.mmd)): `aipserver run`: the launcher of the real Fabric server in normal mode.

![aipserver](sim/aipserver.svg)
