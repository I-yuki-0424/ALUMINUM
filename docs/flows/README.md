# Flow diagrams of every live part (docs/flows)

Every flow of this repository exists here twice: as Mermaid source (`.mmd`, for LLMs and for editing) and as the image rendered from it (`.svg`, for people).
They show what the code does, not what other documents say about it.

| System | Directory | State |
| :-- | :-- | :-- |
| the Rust server (`tools/sim`) and the launcher `rust/aipserver` | `sim/` | drawn |
| the bot (`rust/aipbot`, `rust/aipcore`), the hub and the consoles (`src/work`, `public/work`), training | `bot/` | drawn |
| the test harness and the evaluation; per test: [TEST-COVERAGE.md](TEST-COVERAGE.md) | `tests/` | drawn |
| operations: gate, deploy, consoles, worlds, tools | `ops/` | drawn |

## How to read a diagram

- A box names the file and the functions that do the step: `serve/mod.rs tick()` is `fn tick` in `tools/sim/src/serve/mod.rs`. The `%% root:` lines at the top of the `.mmd` say
  where paths start; a file name alone after another file is in the same directory. A box without a function describes data or a decision.
- An arrow is a call or the next step in time. Numbers in boxes or on arrows give the order. A dotted arrow is an input or an optional path.
- A box with a dashed border is **a switch, or off by default**; a blue box is stored data.
- In `bot/`, an orange box is where an error is **detected** and a green box where it is **reported** (or a result is shown). A red box, in every directory, is a path that **ends nowhere**: see "Open ends".
- In `tests/` and `ops/`, a violet box says where the proof of a test ends: what it does not see.

## How to change one

1. Edit the `.mmd`. One flow per file, about 40 boxes at most (the check refuses more than 45): split it when it grows. No line numbers.
2. `scripts/flows/render.sh` renders what changed (docker, pinned mermaid-cli; `--png DIR` also writes images to look at).
3. A new diagram also gets a heading, one sentence, its image and its link in this file, and its name in [coverage.tsv](coverage.tsv).
4. `python3 scripts/flows/check.py --strict` and `scripts/flows/render.sh --check` must pass. `npm test` runs both (`tests/test_flows_pure.js`); without python3,
   as in the gate's `node:20-slim`, it runs only the second and prints SKIP for the rest (GitHub CI runs all of it), so run `check.py` yourself.
5. A new or changed test also changes its row in [TEST-COVERAGE.md](TEST-COVERAGE.md).

**Added, renamed or removed a file or directory?** `check.py` fails until [coverage.tsv](coverage.tsv) has its row. Name the diagram that shows it, or run
`python3 scripts/flows/check.py --add-pending` to add `pending` rows, then draw them: `npm test` refuses `pending`. Delete the row of a file that is gone. The inventory is every directory and top-level file of `tools/sim/src`,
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
| `CLAUDE.md`: a world with a running job is updated when the job ends, at most 6 h later | `ops/deploy.sh` waits 1 h, or 30 min for a job without progress. |
| `tests/test_work_update_pure.js`, header: runs `gate.sh --selftest` | It runs the selftests of `update-request.sh` and `deploy.sh` only. |
| `scripts/sim/wallclock_lint.sh` as a standing rule | No test and no gate check calls it. |
| `scripts/world/systemd`: hourly snapshot of the world | The old Forge world is gone: `snapshot.sh` leaves with exit 0 and saves nothing. |

Three behaviours differ from vanilla and no differential scenario shows them:

- **Drops of a dug block go straight into the digger's pack** (`serve/dig.rs destroy()`); only what does not fit becomes an item entity. The differential test sets `pop_drops`, so it runs the vanilla path.
- **A mob's hit ignores resistance and absorption** (`serve/mob/mod.rs player_hurt()`); falls, fire and hunger go through `serve/mod.rs hurt()`, which applies them.
- **A block can be placed into a mob**: `serve/place.rs place()` looks for players in the way only.

## Open ends

A red box in a diagram: a path that ends without telling anybody who could act on it. Found while drawing (2026-12-17), not repaired.

| Diagram | What gets lost |
| :-- | :-- |
| [login-protocol](bot/login-protocol.mmd) | Why the server closed a connection: `client/state.rs` passes the reason on, `host/service/mod.rs pass()` logs only "bot NAME disconnected". |
| [login-protocol](bot/login-protocol.mmd), [play-packets](bot/play-packets.mmd) | Packets and chunks that could not be decoded are counted in `client/session.rs`; no console shows the number. |
| [state-restore](bot/state-restore.mmd) | A state file that is unreadable or too large counts as a first start: no log line, and the next save overwrites it. |
| [host-process](bot/host-process.mmd) | The bot host handles no SIGTERM: a stopped container is killed after the grace time, and up to 500 ms of changes are lost without a line. |
| [host-process](bot/host-process.mmd) | A panic in a worker thread stops every bot of that thread; the console goes on showing their last state. |
| [death-reconnect](bot/death-reconnect.mmd) | The items of a dead pit bot stay where they fell; no line names the place. |
| [construct-job](bot/construct-job.mmd) | A bot whose drive ended while it is online (it died in the pit phase, or the drive ended with `error`) gets no new drive; the job goes on showing `running`. |
| [experts](bot/experts.mmd) | A missing or bad `models/experts/pit.json`: the pit goes on with the greedy rule and no log line says so. |
| [standing-worlds-backups](ops/standing-worlds-backups.mmd) | The creative and the survival world have no backup: no script, timer or unit copies their volumes. |
| [standing-worlds-backups](ops/standing-worlds-backups.mmd) | The hourly snapshot timer runs and saves nothing; two more units (`forgeaip-scn-resume`, `forgeaip-train-hold`) start scripts from a path that no longer exists. |
| [host-sim](tests/host-sim.mmd), [bot-test](tests/bot-test.mmd) | Without the cached world or the corpus, tests return early and count as passed; `validate.sh` reads `3 passed` all the same. |
| [sim-worlds](tests/sim-worlds.mmd) | Nothing runs the search for wall time on the simulated path. |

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

## The bot (`bot/`)

The bodies of the frozen JavaScript bots are not drawn (CLAUDE.md, "JavaScript is frozen"); [js-fallback](bot/js-fallback.mmd) shows where they are switched on.

### The whole, and how it runs

**overview** ([source](bot/overview.mmd)): The whole bot system: browser, hub, world console, bot host, Minecraft server, and what runs beside them.

![overview](bot/overview.svg)

**console start** ([source](bot/console-start.mmd)): How the containers of a world's console, its bot host and the hub are started.

![console start](bot/console-start.svg)

**host process** ([source](bot/host-process.mmd)): The bot host from its start to its end, with its threads.

![host process](bot/host-process.svg)

**bot tick** ([source](bot/bot-tick.mmd)): What a worker thread does for one bot in one pass, and the order inside a game tick.

![bot tick](bot/bot-tick.svg)

**state restore** ([source](bot/state-restore.mmd)): The state file: what is saved when, and how a restarted host or console finds its jobs again.

![state restore](bot/state-restore.svg)

**death reconnect** ([source](bot/death-reconnect.mmd)): Death, respawn, lost connection, and how a bot gets back to its work.

![death reconnect](bot/death-reconnect.svg)

### The connection to the server

**login protocol** ([source](bot/login-protocol.mmd)): A bot's connection: login, configuration, play, and what ends it.

![login protocol](bot/login-protocol.svg)

**play packets** ([source](bot/play-packets.mmd)): Where a play packet goes: the shared world store, the bot's own state, its inventory, its body.

![play packets](bot/play-packets.svg)

### One command, and walking

**command path** ([source](bot/command-path.mmd)): One command from the page to the packet, and its result back to the page.

![command path](bot/command-path.svg)

**instruction** ([source](bot/instruction.mmd)): One instruction of the action layer: checks, the loop per tick, the ways it ends.

![instruction](bot/instruction.svg)

**router** ([source](bot/router.mmd)): The router: the only place that knows what to do when an instruction cannot run.

![router](bot/router.svg)

**nav walk** ([source](bot/nav-walk.mmd)): The walker, part 1: look at the state, plan a piece, again until the goal holds.

![nav walk](bot/nav-walk.svg)

**nav steps** ([source](bot/nav-steps.mmd)): The walker, part 2: the steps of one piece, and when it gives up.

![nav steps](bot/nav-steps.svg)

**nav plan** ([source](bot/nav-plan.mmd)): The path search of the walker. The other searches: see search-views.

![nav plan](bot/nav-plan.svg)

**search views** ([source](bot/search-views.mmd)): The searches beside the walker's: who asks, and which search of the shared core answers.

![search views](bot/search-views.svg)

**stuck ways out** ([source](bot/stuck-ways-out.mmd)): Being stuck: where it is noticed and the ways out, from the body's reflex to the parked unit.

![stuck ways out](bot/stuck-ways-out.svg)

**reflexes** ([source](bot/reflexes.mmd)): What the body does by itself: falls, water, lava, being buried, attackers, food, falls into nothing.

![reflexes](bot/reflexes.svg)

**aipcore** ([source](bot/aipcore.mmd)): The shared core library: which part of the bot calls which planner, and what it reads.

![aipcore](bot/aipcore.svg)

### Jobs: the worker loop, pits, gathering

**worker loop** ([source](bot/worker-loop.mmd)): The loop of a bot on a pit or build job: what it looks at, claims and runs.

![worker loop](bot/worker-loop.svg)

**worker failure** ([source](bot/worker-failure.mmd)): What a worker does after a failed unit: park the unit, fetch what is missing, get free, or stop.

![worker failure](bot/worker-failure.svg)

**worker ends** ([source](bot/worker-ends.mmd)): What the service does when a pit worker ends: death, waiting, cooling down, repair, finish.

![worker ends](bot/worker-ends.svg)

**pit job** ([source](bot/pit-job.mmd)): A pit from the order on the page to its wrap-up.

![pit job](bot/pit-job.svg)

**pit unit** ([source](bot/pit-unit.mmd)): One unit of a pit: station, water, cells, drops.

![pit unit](bot/pit-unit.svg)

**gather** ([source](bot/gather.mmd)): Collecting N of an item, and the goal layer that also crafts and smelts.

![gather](bot/gather.svg)

**upkeep** ([source](bot/upkeep.mmd)): Keeping the pack in order: what is thrown away, what goes to which chest, food and tools.

![upkeep](bot/upkeep.svg)

**chest visit** ([source](bot/chest-visit.mmd)): One visit to a container: which one, the way, the line, the clicks.

![chest visit](bot/chest-visit.svg)

**scripts** ([source](bot/scripts.mmd)): Scripts, routines and the recovery scripts: small JSON programs on one bot.

![scripts](bot/scripts.svg)

**travel dimensions** ([source](bot/travel-dimensions.mmd)): Long ways: go to a player or place, gates between dimensions, the server's own moves.

![travel dimensions](bot/travel-dimensions.svg)

### Building

**construct job** ([source](bot/construct-job.mmd)): A construct job from the blueprint file to `finished`, `incomplete` or `cancelled`, and what brings each state back to `running`.

![construct job](bot/construct-job.svg)

**construct stages** ([source](bot/construct-stages.mmd)): The stages of a build: how a survey decides the next one, and how the end is judged.

![construct stages](bot/construct-stages.svg)

**construct bot** ([source](bot/construct-bot.mmd)): One round of one bot in the ordinary builder, in the order the loop asks.

![construct bot](bot/construct-bot.svg)

**construct claim** ([source](bot/construct-claim.mmd)): How a bot gets a standing place with the tasks around it, and what happens to a task nobody can do.

![construct claim](bot/construct-claim.svg)

**construct work** ([source](bot/construct-work.mmd)): One claim done from its standing place: walk, click, read back, put right.

![construct work](bot/construct-work.svg)

**construct supply** ([source](bot/construct-supply.mmd)): Materials: the first read of the chests, trips, turns at a chest, and chests nobody can reach.

![construct supply](bot/construct-supply.svg)

**construct temps** ([source](bot/construct-temps.mmd)): The life of a temporary block: pillars, bridges, scaffolds and seals, from the click to its removal.

![construct temps](bot/construct-temps.svg)

**mover** ([source](bot/mover.mmd)): How a builder walks: the crew's path search with the job's rules, the moves, and the watch on them.

![mover](bot/mover.svg)

**sweep plan** ([source](bot/sweep-plan.mmd)): Sweep builder, part 1: the blueprint is read once and turned into strokes (BUILD_SWEEP=1, off by default).

![sweep plan](bot/sweep-plan.svg)

**sweep turn** ([source](bot/sweep-turn.mmd)): Sweep builder, part 2: one turn of one bot: a stroke from the board, its items, the way to the lane, the run.

![sweep turn](bot/sweep-turn.svg)

**sweep handover** ([source](bot/sweep-handover.mmd)): Sweep builder, part 3: what the ordinary builder may touch meanwhile, the hand-over of the rest, and a restart.

![sweep handover](bot/sweep-handover.svg)

**order planner** ([source](bot/order-planner.mmd)): The order planner: a blueprint into one ordered queue per bot, checked on the server in memory (off by default).

![order planner](bot/order-planner.svg)

**line executor** ([source](bot/line-executor.mmd)): The line executor: every bot works its own planned queue (BUILD_PLAN, off by default).

![line executor](bot/line-executor.svg)

**station builder** ([source](bot/station-builder.mmd)): The `build` job: structures built by the station builder, unit by unit.

![station builder](bot/station-builder.svg)

### Hub and console

**request path** ([source](bot/request-path.mmd)): One request from the browser through the hub to a world's console, with every security check and where its refusal shows.

![request path](bot/request-path.svg)

**console state** ([source](bot/console-state.mmd)): How the page's picture of the bots stays current, and what it shows when a part is gone.

![console state](bot/console-state.svg)

**console pages** ([source](bot/console-pages.mmd)): Which file of the page shows what, and which route serves it.

![console pages](bot/console-pages.svg)

**world reads** ([source](bot/world-reads.mmd)): Map, inventories, players and surveys: what is read where, and how a block is moved by hand.

![world reads](bot/world-reads.svg)

**helper page** ([source](bot/helper-page.mmd)): The Helper page: chests and clearings made by server commands, off until two switches are on.

![helper page](bot/helper-page.svg)

**litematic** ([source](bot/litematic.mmd)): A blueprint from the game's share list to a build job: download, preview, materials, start.

![litematic](bot/litematic.svg)

**structure library** ([source](bot/structure-library.mmd)): Structures kept in the console: library, editor, generated shapes, and the start of a station build or a pit.

![structure library](bot/structure-library.svg)

**snapshots** ([source](bot/snapshots.mmd)): Pictures of a stuck bot: taken in test runs, shown in the console.

![snapshots](bot/snapshots.svg)

**world pages** ([source](bot/world-pages.mmd)): What the hub answers itself: the worlds, the Update page, CI history; and the Brain page of a world.

![world pages](bot/world-pages.svg)

**js fallback** ([source](bot/js-fallback.mmd)): The frozen JavaScript bots behind the same console: only with BOT_RUNTIME=js or on a version without a Rust host.

![js fallback](bot/js-fallback.svg)

### Models, data, tests and training

**experts** ([source](bot/experts.mmd)): The learned models the host can load, and which of them a live bot asks.

![experts](bot/experts.svg)

**rl runner** ([source](bot/rl-runner.mmd)): The bot as a reinforcement-learning environment: the file protocol with the learner (off by default).

![rl runner](bot/rl-runner.svg)

**training ppo** ([source](bot/training-ppo.mmd)): Training of the goal policy: environments on game servers or simulator shards, one learner (started by hand).

![training ppo](bot/training-ppo.svg)

**training experts** ([source](bot/training-experts.mmd)): Training of the small experts (moe) and of the walk and pit networks (rl3), up to the file a bot loads (started by hand).

![training experts](bot/training-experts.svg)

**rules data** ([source](bot/rules-data.mmd)): Where the bot's knowledge of blocks, packets and circuits comes from.

![rules data](bot/rules-data.svg)

**sim host** ([source](bot/sim-host.mmd)): The same bot host on the Rust server in one process: test runs without a network and without wall time.

![sim host](bot/sim-host.svg)

**live checks** ([source](bot/live-checks.mmd)): Commands of the binary that check a bot against a running server, without a console.

![live checks](bot/live-checks.svg)

**replay tests** ([source](bot/replay-tests.mmd)): Replays of recorded games that compare the Rust bot with the frozen JavaScript bot (tests only).

![replay tests](bot/replay-tests.svg)

## The tests (`tests/`)

What each test proves, who judges it and what it does not see: [TEST-COVERAGE.md](TEST-COVERAGE.md). In these diagrams and in `ops/`, a violet box says **where the proof of a test ends**.

### `npm test`

**npm-test** ([source](tests/npm-test.mmd)): The unit tests in JavaScript, and what is skipped without python3, git, jq and a browser.

![npm-test](tests/npm-test.svg)

### GitHub CI

**github-ci** ([source](tests/github-ci.mmd)): Two jobs that mark a commit but do not stop it.

![github-ci](tests/github-ci.svg)

### `scripts/bot/test.sh`

**bot-test** ([source](tests/bot-test.mmd)): Format, lints and every Rust test of the bot.

![bot-test](tests/bot-test.svg)

### `scripts/pc/validate.sh`

**validate** ([source](tests/validate.mmd)): The check of the Rust server: tests, oracles, host_sim, differential test.

![validate](tests/validate.svg)

### Differential test against the real server

**differential** ([source](tests/differential.mmd)): The same steps on a real Fabric server and on the Rust server, compared after each one.

![differential](tests/differential.svg)

### World generation oracle

**worldgen-oracle** ([source](tests/worldgen-oracle.mmd)): Chunks written by the real server, compared with the generated ones.

![worldgen-oracle](tests/worldgen-oracle.svg)

### host_sim

**host-sim** ([source](tests/host-sim.mmd)): Four bots on the Rust server, byte for byte the same in every run.

![host-sim](tests/host-sim.svg)

### The simulated CI

**simulated-ci** ([source](tests/simulated-ci.mmd)): The lines of `scripts/ci/plan.txt` on the Rust server, five seeds each.

![simulated-ci](tests/simulated-ci.svg)

### How the simulated CI is judged

**ci-judge** ([source](tests/ci-judge.mmd)): The pass rule, the known failures and their limits.

![ci-judge](tests/ci-judge.svg)

### Seed sweeps

**sweep** ([source](tests/sweep.mmd)): One test on many seeds on both machines, with a rate and its interval.

![sweep](tests/sweep.svg)

### The builder benchmark

**msbench** ([source](tests/msbench.mmd)): One build of a large blueprint, its result line and its exit codes.

![msbench](tests/msbench.svg)

### Regions, comparison and analysis of the benchmark

**msbench-compare** ([source](tests/msbench-compare.mmd)): The six fixed regions, and what the comparison refuses.

![msbench-compare](tests/msbench-compare.svg)

### The evaluation runner

**evaluation** ([source](tests/evaluation.mmd)): The only place where a conclusion about a difference is made.

![evaluation](tests/evaluation.svg)

### Worlds of the simulated tests

**sim-worlds** ([source](tests/sim-worlds.mmd)): Where the cached worlds and the captured login come from.

![sim-worlds](tests/sim-worlds.svg)

### Test worlds

**test-worlds** ([source](tests/test-worlds.mmd)): A real Fabric server per slot, with its console and the `/dev` command.

![test-worlds](tests/test-worlds.svg)

### A test run on real worlds

**real-run** ([source](tests/real-run.mmd)): Set-up, preconditions, watch, grading, verdict, replay.

![real-run](tests/real-run.svg)

### What each test script grades

**real-run-judges** ([source](tests/real-run-judges.mmd)): The quantity read from the server, per script.

![real-run-judges](tests/real-run-judges.svg)

### Probes and speed measurements

**real-run-probes** ([source](tests/real-run-probes.mmd)): Single questions asked by hand; they give no verdict.

![real-run-probes](tests/real-run-probes.svg)

### The regression run on a real server

**live-regression** ([source](tests/live-regression.mmd)): Switched off since 2026-11-28, can be started by hand.

![live-regression](tests/live-regression.svg)

### Checks of the console page, by hand

**console-checks** ([source](tests/console-checks.mmd)): The map page in a real browser, and small checks of the console on a test world.

![console-checks](tests/console-checks.svg)

### The earlier acceptance worlds

**acceptance-worlds** ([source](tests/acceptance-worlds.mmd)): Tests and probes on Fabric 1.20.1 worlds, older than the test worlds and started by hand.

![acceptance-worlds](tests/acceptance-worlds.svg)

### Parity with the old bot: fixtures

**parity-fixtures** ([source](tests/parity-fixtures.mmd)): Answers of the frozen JS bot that the Rust tests compare with.

![parity-fixtures](tests/parity-fixtures.svg)

### Parity with the old bot: recordings

**parity-replay** ([source](tests/parity-replay.mmd)): Recorded runs replayed packet by packet.

![parity-replay](tests/parity-replay.svg)

### Containers and the old native physics

**native-probes** ([source](tests/native-probes.mmd)): The container test, its control, and probes of single clicks.

![native-probes](tests/native-probes.svg)

## Operations (`ops/`)

### From a push to `main-stage` to the running worlds

**main-to-live** ([source](ops/main-to-live.mmd)): The whole way: gate, protection of `main`, deploy, smoke test, rollback, status.

![main-to-live](ops/main-to-live.svg)

### How the gate judges a commit

**gate-run** ([source](ops/gate-run.mmd)): Its lock, what it decides first, and the five checks in order.

![gate-run](ops/gate-run.svg)

### The three outcomes of the gate

**gate-outcomes** ([source](ops/gate-outcomes.mmd)): PASS, FAIL and ERROR, what GitHub sees, and what is tried again.

![gate-outcomes](ops/gate-outcomes.svg)

### Which commit is installed, and when

**deploy-pick** ([source](ops/deploy-pick.mmd)): Only a commit the gate passed; a working job holds it back for at most one hour.

![deploy-pick](ops/deploy-pick.svg)

### Installing a release, checking it, going back

**deploy-install** ([source](ops/deploy-install.mmd)): Release, smoke test, restart, checks, rollback.

![deploy-install](ops/deploy-install.svg)

### The Update page

**update-page** ([source](ops/update-page.mmd)): Button, request file, host unit, gate or deploy, and the result back on the page, with every refusal.

![update-page](ops/update-page.svg)

### The smoke test of a release

**smoke-test** ([source](ops/smoke-test.mmd)): A bot is moved, stopped and removed through the real console on a throwaway Rust server.

![smoke-test](ops/smoke-test.svg)

### VPS or PC

**machine-choice** ([source](ops/machine-choice.mmd)): A heavy job goes to the machine with the larger free share; on the PC all kinds share one budget.

![machine-choice](ops/machine-choice.svg)

### The Rust server for the owner's own client

**human-server** ([source](ops/human-server.mmd)): One container at normal speed on the tailnet, and the tools that look at it.

![human-server](ops/human-server.svg)

### Standing worlds, snapshots and units that still run

**standing-worlds-backups** ([source](ops/standing-worlds-backups.mmd)): What is stored, what the hourly timer really does, and what no one copies.

![standing-worlds-backups](ops/standing-worlds-backups.svg)

### Building and the development container

**dev-tools** ([source](ops/dev-tools.mmd)): How the bot binary and the planner are built, and the by-hand helpers.

![dev-tools](ops/dev-tools.svg)

### Teacher samples for circuit classes

**circuits-label** ([source](ops/circuits-label.mmd)): The label world, the samples and the two classifiers.

![circuits-label](ops/circuits-label.svg)

### The wrapped Fabric server

**wrapped-server** ([source](ops/wrapped-server.mmd)): A test-world slot served by the launcher `rust/aipserver`.

![wrapped-server](ops/wrapped-server.svg)

### Tools around the training

**learning-tools** ([source](ops/learning-tools.mmd)): TensorBoard, start places, the order ranker and the route trainer; the training itself is in `bot/`.

![learning-tools](ops/learning-tools.svg)
