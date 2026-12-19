# CLAUDE.md

@HANDOFF.md

Commands and the code map for this repository. Behaviour rules: `docs/core/MASTER_GUIDANCE.xml` (wins over this file); this file wins over
`/home/coder/projects/CLAUDE.md`.

## Rules

1. Work is done when it is on main (gate PASS), not when merged to main-stage. Whoever sees main-stage red fixes it before any other work.
2. Rust changes pass `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` before push.
3. The report is the PR description, at most 10 lines: change, number, command. No new REPORT-*, eval-*, unit-*.md or result pages. A doc is edited only where the behaviour it describes changed, and in that line.
4. A decision a tool prints (e.g. report.py `DECISION`) is applied in code in the same task.
5. A resource shortfall or a found blocker is solved in the task (free rebuildable files, use the PC, fix the fault), never handed back.

## Owner rules still in force

- **JS is frozen.** Rust is the main language. No fixes or features in the JS bot body (`src/build/`, `src/work/` bot logic, `src/skills/`, `src/nav/`, `src/experts/`, `src/stack/`);
  no JS comparison runs. A test that uses JS as oracle and breaks on a Rust change is retired. The web console and the test harness stay maintained.
- **Owner branches.** `fix/*` and `owner/*` are the owner's: read only unless asked. Uncommitted files in the main checkout that Claude did not write are the owner's:
  work in a worktree. Unmerged history is kept as `archive/*` tags. Never remove a worktree a running jobd job uses.
- **Acceptance** is "runs end to end and >= 80 %" on an equal-seed Rust-server sweep, with the real run agreeing. Leftover failures of working parts go to REMAINING-WORK.
- **main via main-stage only.** Nobody pushes to main. Push or merge to `main-stage`; the gate advances main when every check passes. Live worlds and the hub follow main.
- **Measurement validity.** A number counts only when its preconditions held start to end (`scripts/t26/validity.js`, check `tests/test_t26_validity_pure.js`).
  INVALID runs give no rate and are never compared. Fewer than 5 valid simulated seeds or 3 valid real worlds = INCONCLUSIVE (`scripts/eval/report.py`).
  Builder counts and `JUDGE=0` rates are the "builder's own count": say so.
- **Real servers.** Debug on the Rust server. A final evaluation uses >= 3 real worlds and >= 5 simulated seeds: `scripts/eval/run.sh PLAN`; quote its `CONCLUSION` lines.

## Flow diagrams

`docs/flows/README.md` shows every flow; `docs/flows/TEST-COVERAGE.md` says what each test proves. A change that adds or reroutes a flow updates its `.mmd`, the `.svg`
(`scripts/flows/render.sh`) and `docs/flows/coverage.tsv`; check with `python3 scripts/flows/check.py --strict`.

## Open work

`docs/proposed/REMAINING-WORK-20261206.md` is the ordered list of what is left. Read it before picking work; update the item's line when it closes.

## The Rust server (`tools/sim`) and its three checks

`tools/sim` is a Rust port of vanilla 1.21.1 that must behave exactly like the real Fabric server (`docs/proposed/FABRIC-ENGINE-v1.md`). A change merges only when all three checks hold:

```bash
# Rust builds and tests go through scripts/pc/rust.sh: scripts/pc/host.sh sends a job to the VPS or the owner's PC by free share (PC: at most 50 % of threads and memory,
# scripts/pc/share.sh); nice 10, RUST_JOBS 4 on the PC, 6 on the VPS; exit 75 = both busy, retry; RUST_ON=vps|pc pins a host (same-host speed comparisons only).
scripts/pc/gate.sh FILTER MIN                 # working tree: tools/sim builds without warnings, every test passes, >= MIN test names contain FILTER
DIRTY=1 scripts/pc/rust.sh run 'cd tools/sim && cargo +1.99.1 test --release -q NAME'    # one test; `scripts/pc/rust.sh test` = the full suite (about 1 h)
# 1. differential test (docs/proposed/fabric-engine/dt.md): the same scenario on a throwaway real server and on the Rust server
STRICT=1 scripts/dt/check.sh NAME...          # exit 0 = identical at every step; scenarios: tools/sim/dt/*.json
python3 scripts/dt/catalogue.py tools/sim/dt  # regenerate the scenarios; known differences: tools/sim/dt/KNOWN_DIFF.txt
DT_TRACE=id scripts/dt/run.sh id              # every Level.random draw with its caller on both sides
# 2. world generation oracle (docs/proposed/fabric-engine/wg-oracle.md): `cargo test --release wg7_oracle` prints `ORACLE wg-all total N/N`; wg6_oracle, wg9_oracle
# 3. host_sim (rust/aipbot/tests/host_sim.rs): the bot host on the server, byte-identical run to run
scripts/pc/validate.sh FILTER MIN             # THE MERGE GATE: all of the above; read its last line `VERDICT: OK`
```

The simulated CI (`scripts/sim/ci.sh`) is repeatable: the same commit gives the same `[det] <hash>` line. It takes `REF`, `TESTS`, `LABEL`, `JOBS`, `CI_ENV` as environment
variables and tests a commit fetched from GitHub: push to `refs/heads/stage-<topic>` (not `main-stage`) and run `REF=origin/stage-<topic> scripts/sim/ci.sh`. Exit 75 = locked.

T26 tests stop early by default: a failing death ends the trial; no progress for `STALL_MIN` game minutes = `stalled` (`EARLY=0` turns both off).
Sweeps: `NEED="mine_b=24" scripts/sim/sweep.sh ...` stops once the count is reached or unreachable; `RESUME=1 scripts/sim/sweep.sh LABEL PLAN` reruns lines without a result.

Units: one `jobd_agent` per unit in its own worktree with a test command; briefs in `docs/guides/briefs/`. A blocking `jobd_exec` / `jobd_wait` is killed after
about a minute at the MCP layer: start with `wait: false` and block on `scripts/pc/waitany.sh ID...`. Efficiency work keeps outputs identical (`E3_DIGEST`, oracles, host_sim).

## T26 tests

Test worlds: Fabric 1.21.1 (`docker/tw/PROFILE`, docs/implemented/TEST-WORLDS-T26.md). `scripts/t26/suite.sh <test> 3` runs three new random-seed worlds in parallel,
server-graded. The six tests and their required rates are in that doc; `/dev run <test>` starts one in game.

## Boot

1. Search the knowledge-DB (`search_knowledge`, `path_prefix` `repos/ALUMINUM/` and `LLM-records/`) and run `schedule_check`. Runtime state lives there: quote values, never invent them.
2. Do not read `docs/core/` in full; read `GOAL.md` or `docs/ARCHITECTURE.md` sections only when the task touches goals or structure.
3. No active task: pick from REMAINING-WORK. Documentation map: `docs/README.md`.

`docs/core/STATE.yaml` is a frozen snapshot: do not update it. `hazards` and `smoke_status` are single knowledge-DB records, updated in place.

## Commands

There is no Node.js on the VPS. Run Node through rootless docker:

```bash
# All tests (tests/suite.txt, one file per line). Node 20 or 22.11; NOT 22.23.4 (docs/LESSONS.md L2).
docker run --rm --network none -v "$PWD":/w -w /w node:20-slim npm test
docker run --rm --network none -v "$PWD":/w -w /w node:20-slim node tests/test_fml3_handshake_logic_pure.js   # one file
docker run --rm -v "$PWD":/w -w /w node:20-slim npm ci                       # restore node_modules
docker run --rm -v "$PWD":/w -w /w node:20-slim npm audit --omit=dev
```

Rust bot host (docs/implemented/BOT-RUST-v1.md; `rust/aipbot`, std only). Default runtime on Fabric 1.21.1; `src/work/service/runtime.json` decides (BOT_RUNTIME=rust|js wins):

```bash
scripts/bot/test.sh [cargo test args]     # fmt, clippy -D warnings, every Rust test incl. corpus parity (CORPUS=/mnt/data/forgeaip-play/corpus)
scripts/bot/build.sh | ensure.sh [--check]   # rust/aipbot/bin/aipbot + source stamp; ensure.sh rebuilds only when stale
scripts/t26/run.sh N test.js [BOT_RUNTIME=js]            # the harness: host started next to the test by src/work/service/remote.js
scripts/sim/ci.sh [CI_ENV="BOT_RUNTIME=js"]               # simulated CI: rust = `aipbot sim serve`, js = scripts/sim/front.js
MAX_PLAYERS=60 scripts/t26/up.sh N --new ; scripts/t26/run.sh N swarm.js BOTS=50 WALK_MIN=10 PIT_MIN=5   # many bots in one host on a real world
```

Standing servers (Fabric 1.21.1, docs/implemented/MIGRATION-1.21.1.md): creative `scripts/t26/creative.sh` (25620), survival `scripts/t26/survival.sh` (25630).
Work console (`src/work/web/`, `src/work/service/`, `public/work/`, docs/implemented/WORK-CONSOLE-v1.md, map `src/work/README.md`): `scripts/t26/console.sh up|deploy|test N`;
hub `src/work/hub` on tailnet `100.77.246.23:3034` and `https://bots.i-yuki.com` (Cloudflare Access, loopback 3020); worlds registry docs/implemented/WORLDS-REGISTRY-v1.md;
ports 25620-25639 and 3030-3039 reserved (`scripts/t26/ports.sh check`). It has no login: the network decides. When changing it keep the hub's `X-Work` header and Origin check,
the session/CSRF, Host checks, the proxy-header refusal and closed validation.

RL and experts (docs/implemented/MOVE-v3.md, PIT-EXPERT-v1.md, docs/proposed/MOE-v1.md, MOE-v2.md):

```bash
scripts/rl3-py.sh -m unittest rl3.tests.test_sim                  # simulator rules on the VPS CPU
scripts/rl3/pc.sh install | run NAME train ... | status | tail NAME | pull NAME | stop NAME   # training on the PC GPU (nice 10, GPU cap 35 %)
scripts/moe/test.sh ; scripts/moe/train-all.sh [--par 3] ; scripts/moe/router.sh
scripts/moe/pc.sh probe | install | status | peek TAG | report TAG | pull TAG | stop [NAME] ; scripts/moe/pc.sh run NAME train --tag TAG
```

Never stop test containers by image or ancestor filter (the production console shares the node image): `docker kill <name>`.

### Gate and auto-deploy (docs/implemented/OPS-GATE-DEPLOY-v1.md)

`scripts/ops/gate.sh` (timer `aip-gate`, every 5 min) judges the newest `main-stage` commit: static (`cargo fmt --check` + clippy of rust/aipbot), npm test, npm audit (high/critical),
`scripts/bot/test.sh`, `NAME=gate scripts/pc/validate.sh fast 14`, the simulated CI (5 seeds per test against `scripts/ci/baseline.json`). A docs-only change (every file of
the `main..main-stage` diff under `docs/` or `*.md`, none in gate.sh's `DOCS_READ`) runs only `scripts/flows/check.py --strict` and `scripts/flows/render.sh --check`. PASS = GitHub status `aip-gate` success and fast-forward
of `main`. Why a commit failed: `/mnt/data/forgeaip-play/ops/gate/last.json` and `runs/`. `scripts/ops/deploy.sh` (timer `aip-deploy`) builds a release per `main` commit
in `/mnt/data/forgeaip-play/deploy/releases/<sha>`, moves the consoles, bot hosts and hub onto it (a world with a running job waits, at most 6 h), checks and rolls back
on failure. Both have `--dry-run` and `--selftest`.

## Environment

LLM credentials: the vault record `ollama/forgeaip` (read with the git-ignored `config/vault-llm.conf`), `.env` as fallback (never print or commit it):
`OLLAMA_URL`, `OLLAMA_MODEL` (default `gpt-oss:20b-cloud`), `OLLAMA_API_KEY`, `OLLAMA_AUTH_SCHEME`. Others: `docs/references/variable_map.md`.

## Repository layout

```
index.js            entry: AgentManager + WebUI
rust/aipbot/        the bot host in Rust: many bots per process, work service over a unix socket (host/service), simulated CI (host/sim);
                    src/build = the builder (sweep in front of drive = default; BUILD_SWEEP=0 = drive alone)
rust/aipcore/       planners and physics shared by aipbot and the JS bots (src/core/aipcore.wasm)
tools/sim/          THE RUST SERVER: src/serve (players, containers, entities, commands, dt runner), src/serve/mob, src/wg (world generation),
                    redstone / fluid / ticking / light, dt/ (differential scenarios + KNOWN_DIFF.txt)
tools/              dt-mod, wg-oracle-mod (Fabric mods for the checks), aipserver-mod, registry-dump, tblog, site-finder, tickrate, train-dash, route
rust/aipserver/     wraps a server jar for normal mode (Fabric 1.21.1 + mods)
src/work/           pure bots (JS, frozen): map in src/work/README.md; console, hub, service
src/skills/         action layer: 14 commands from player inputs (JS, frozen)
src/build/ src/stack/ src/experts/ src/nav/   JS builder, command-stack router, learned walk and pit expert (frozen)
src/rl/ src/transport/   RL environment; login/FML3 factory, mod_registry.js
src/                runtime (agent_manager, bot_actuator + actuator/*, forge handshake, llm_client, web_ui_server)
rl3/ moe/           RL trainer (JAX, PC GPU); experts, rule planner, router
modpack/            mod set lock and the bot's block/item table
tests/              files run by `npm test` (list: tests/suite.txt)
public/             WebUI (static)
aux_console/        Forge mod `aipconsole` (F12 web view of the console); aux_mod/ unused
docker/             compose files; data/ presets (tracked) and runtime state (ignored)
scripts/            tooling; scripts/adhoc = old probes, not tests
docs/               core/ (MASTER_GUIDANCE, GOAL; STATE.yaml frozen), ARCHITECTURE, LESSONS, guides, references, proposed, implemented, archive
```

## Architecture

Full spec: `docs/ARCHITECTURE.md` (the code wins on conflict).

- **Process model.** `index.js` -> `AgentManager` -> `skills_bot.js` (fork; `bot_actuator.js` when `BOT_RUNTIME=legacy`). IPC: `EXECUTE_ACTION` down; `USER_CHAT`, `ERROR`, `STATUS` up.
  The pure bots (`src/work/console.js`) are separate. Their runtime (`src/work/service/index.js`): rust = `RemoteWorkService` (remote.js) over one `aipbot serve` host
  (JSON lines over a unix socket, closed method list; on a console a sibling container `fabric121-aipbot-<world>`, socket `aipbot.sock` 0600); js = `WorkService`.
- **Direction.** The LLM only translates an instruction into a goal; the RL policy picks actions. No LLM calls on a per-tick path.
- **Forge and Fabric.** `src/transport/platform.js` (`MC_PLATFORM=forge|fabric`) picks `forge_bot.js` or `fabric_bot.js`; callers use `src/transport/index.js`.
  Litematica: `src/transport/syncmatica.js`, `src/work/jobs/litematic.js`, `orient.js`, `build.js`.
- **Forge bridge** (`src/forge_handshake_state_machine.js`): proxies `fml:loginwrapper`/`fml:handshake` (disc 1 mod list, 3 registry, 4 ack, 6 done); trigger host suffix `\0FML3\0`.
- **Mod registry** (`src/transport/mod_registry.js`): exact mod block/item ids from the handshake and `modpack/forgeaip-create.registry.json`.
- **Action layer** (`src/skills/`, docs/implemented/SKILLS-v1.md): commands are per-tick input frames; `execute(bot, name, args)`; success is what the server sends back.
- **Command stack** (docs/implemented/COMMAND-STACK-v1.md): operator -> router (`src/stack/router.js`) -> experts -> atomic instructions (`src/skills/preconditions.js`) -> body.
  An instruction checks its own preconditions and never repairs; only the router knows remedies. No robustness inside an instruction.
- **LLM client** (`src/llm_client.js`): returns `null` on error. Middleware: `event_debouncer.js`, `inventory_nbt_patch.js`, `create_contraption_hazard.js`.

## Task and docs workflow

- Task state lives in the knowledge-DB (schedule + one memory record per task). Specs: `docs/proposed/` -> `docs/implemented/`.
- Commit format `TASK:<task-id> <type>: <description>`. Work reaches `main` only through `main-stage` and the gate.
- Docs-only tasks do not modify `src/` or `tests/`.
- Before changing a symbol, scip-neo4j `analyze_change_impact` (repo `https://github.com/I-yuki-0424/ALUMINUM`) if `get_index_status` is active; else read the code.
- Do not track `node_modules`, build output, logs, runtime `data/*.json`, JDKs. Git LFS: archives only (`docs/LESSONS.md` L1).
- Security: WebUI and debug WS are unauthenticated and stay on loopback (L3).
