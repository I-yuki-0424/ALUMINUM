# What each test proves and where its proof ends

One row per test that is in use: what it checks, who judges, when it passes, and what it does not see. Read from the code on 2026-12-17; the flows are drawn in [README.md](README.md) under "The tests".

**How to read the tables**

- **Judge** is the side whose answer decides: the *server* (its own state, asked by command), the *bot* (the builder's own count) or a *comparison* of two outputs.
- **Negative control** is the last recorded time the test was shown to fail on something broken on purpose. "Every run" means the test contains its own control. `none` means that no record was found.
- A test that was **skipped** can look like a passed one. Where that is possible, the row says so.

## The gate: checks of a commit on `main-stage`

`scripts/ops/gate.sh`, in this order. The first failure ends the run. A docs-only change (every file of the diff from `main` under `docs/` or `*.md`, none in the gate's `DOCS_READ` list of documents that code or tests read) runs `ancestor`, `protection`, `docs-check` and `docs-render` alone. The gate script and `judge.py` come from the release that is running, the tests and limits from the judged commit.

| Check | What it checks | Judge | Seeds, worlds | Passes when | Does not check | Negative control |
| :-- | :-- | :-- | :-- | :-- | :-- | :-- |
| `ancestor` | the commit contains the current `main` | git | none | `main` is an ancestor | anything about the content | `gate.sh --selftest` |
| `protection` | `main` on GitHub requires `aip-gate`, binds admins, forbids force pushes and deletion | GitHub's answer | none | all four hold; otherwise ERROR, the commit is not judged | who may write to the repository; that GitHub CI is green | `gate.sh --selftest`: each rule taken away |
| `static` | `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` of `rust/aipbot` through `scripts/pc/rust.sh`; both always run | exit code | none | both exit 0 within 1 h; `rust.sh` exit 75 = ERROR | `tools/sim` and `rust/aipcore` (only the crate `rust/aipbot`); whether the code works | reading of the locations only (`gate.sh --selftest`); a real refusal: none (the deployed gate does not run it yet) |
| `docs-check` | docs path only: `python3 scripts/flows/check.py --strict` of the judged commit | exit code | none | exit 0 within 10 min | the content of the prose; documents in `DOCS_READ` (they take the full path) | `gate.sh --selftest`: a stand-in check.py that fails is a FAIL |
| `docs-render` | docs path only: `scripts/flows/render.sh --check`, every `.svg` carries the hash of its `.mmd` | exit code | none | exit 0 within 10 min | what the diagram shows | `npm test` (`test_flows_pure.js`); on the docs path: `gate.sh --selftest` (stand-in) |
| `npm-test` | `npm test` in `node:20-slim` without network | exit code | none | exit 0 within 45 min | **everything that needs python3, git, jq or a browser: those cases print SKIP and the file passes** (this directory's strict check, parts of sweep, msbench and compare, the selftests of the deploy and the Update page) | real refusals, last `5d1ccdc0` (2026-12-16) |
| `npm-audit` | published advisories for the runtime packages | npm registry | none | 0 high and 0 critical; no report = ERROR | development packages, Rust crates, container images, server mods | `gate.sh --selftest` (made-up report with one high) |
| `bot-test` | every Rust test of the bot (`cargo test` of `rust/aipbot`; format and lints ran in `static`) | exit code | one cached world | exit 0 within 3 h | see "Rust tests of the bot" | real refusals, last `0e6b7fce` (2026-12-17) |
| `validate` | `scripts/pc/validate.sh fast 14`: the Rust server's checks below | comparison | see below | last line is exactly `VERDICT: OK`, within 5 h | bot behaviour, except the short `host_sim` run | reading of the verdict only (`gate.sh --selftest`); a broken server: none |
| `sim-ci` | the 11 tests of the next table, the fixed seed twice | server, then `scripts/ci/judge.py` | 5 seeds per test | see the next table; equal `[det]` line for the repeated seed; no invalid run, no missing seed | real servers; a loosened limit is named in the report and does not fail | 2026-12-16: a builder that skips every second block is refused ([OPS-GATE-DEPLOY-v1](../implemented/OPS-GATE-DEPLOY-v1.md)) |

## The simulated CI: every line of `scripts/ci/plan.txt`

All run on the Rust server, 5 seeds each (one fixed, four drawn once and written down in `scripts/ci/baseline.json`). A seed passes when every trial in the report is `ok` (`scripts/ci/history.js`); the exit code of the script does not count.
A test passes with **4 of 5 seeds**, unless it is a known failure. Figures "measured" are from `baseline.json`: commit `1bc71210`, 2026-12-16.

| Test | What it checks | Judge | Pass rule of one seed | Measured | Does not check | Negative control |
| :-- | :-- | :-- | :-- | :-- | :-- | :-- |
| `move_a` | 4 bots walk 500 blocks, one to each side, in 20 min | server: position, deaths | all 4 within 4 blocks, no death, not moved by the server | 5 of 5 | the way taken, blocks left behind (written down, not graded), the 2,000 blocks of the full test, other dimensions | `CONTROL=noop` exists; recorded run: none |
| `move_n` | the same over 300 blocks, starting at night, 15 min | server | as `move_a` | 5 of 5 | as `move_a`; one night only | none |
| `move_b` | 1 bot gets out of a cave to the sky, 15 min | server: `can_see_sky`, deaths | sky seen, no death; sky at the start or no cave = invalid | 4 of 5 (`s4` fails) | the mess left in the cave, how deep the cave was | `CONTROL=noop` exists; recorded run: none |
| `mine_b` | 1 bot clears the top 8 layers of its box, 60 min | server: every layer compared with empty | every layer empty but for kept fixtures, no death by own pit | 5 of 5 | the full depth, the collected items, the number of temporary blocks outside | every run (an untouched chunk must count as dirty); `CONTROL=noop` 0 of 1 on 2026-12-02 |
| `tags` | a bot takes a tool and torches from the right chest and sorts its pack into three others | server: chest contents | both trials, no death | 5 of 5 | full chests, many bots at one chest; **no validity watch** | `CONTROL=noop` 0 of 2 on 2026-11-28 and 2026-11-30; ores sorted as trash: 1 of 2 |
| `place_a` | 4 bots place 30 blocks each on a platform, 15 min | server: cell is not air | 30 of 30 per bot, no fall, no death | 5 of 5 | **which block was placed** and how it is turned; natural ground | `CONTROL=noop` 0 of 4 on 2026-11-14 |
| `place_b` | a 7 x 7 cottage, items in the pack, 30 min | server: compared with a copy made by commands | equal to the copy | 5 of 5 | getting the items, clearing the site (flat and cleared, foundation there) | every run (the empty site must differ) |
| `place_c` | 3 bots build an iron golem trap in the sky from a shared blueprint, 15 min | server, cell by cell | finished, all cells right | **0 of 5, known failure** | whether the trap works; **no validity watch** | every run (the empty site must differ); the fault of 2026-12-16 did not show here |
| `build_t` | 2 bots build a sorter cell from chests, 15 min | server: every cell and container | finished, all right, no own death | 4 of 5 (`s1` fails) | powered and connected states (written down only), whether the sorter sorts | every run (the empty site must differ); 2026-12-16: 0 of 5 with the skipping builder |
| `container_b` | 61 containers of a blueprint are filled | server: slot, item, count, name | 61 of 61 | 5 of 5 | the other 425 containers (items with extra components are left out), building them; the game stands still; **no validity watch**; needs a blueprint outside the repository | `CONTROL=noop` 0 of 1 on 2026-11-27 |
| `build_ci` | 8 bots build `CI-build` on flat ground, 15 min | server: every cell and container | finished, all right | **0 of 5, known failure** | as `build_t`; natural ground | every run; 2026-12-16: median 1,018 to 1,247 wrong cells with the skipping builder |

**Known failures and their limits** (both: issue A1 in [REMAINING-WORK](../proposed/REMAINING-WORK-20261206.md)). The gate refuses a commit above a limit, and also when the test starts to pass 4 of 5: then the entry has to go.

| Test | Wrong cells, worst seed | Wrong cells, median | Wrong containers | Measured |
| :-- | :-- | :-- | :-- | :-- |
| `place_c` | at most 1,200 | at most 1,180 | no limit | 1,156 to 1,157 |
| `build_ci` | at most 1,350 | at most 1,120 | at most 24, which is all of them | 921, median 1,018, worst 1,245; 24 containers |

These limits catch a build that gets worse. They do not show that a build works.

## The Rust server: parts of `scripts/pc/validate.sh`

| Test | What it checks | Judge | Seeds, worlds | Passes when | Does not check | Negative control |
| :-- | :-- | :-- | :-- | :-- | :-- | :-- |
| Build and unit tests (`scripts/pc/gate.sh`) | `tools/sim` builds without warnings, all its tests pass, the bot builds | exit code | small worlds in memory | all pass, at least MIN names match FILTER | tests marked as ignored (benches) | none |
| Differential test (`scripts/dt/run.sh --all`) | the same steps on a real Fabric 1.21.1 server and on the Rust server: blocks, entities, players, saved keys after each step | comparison | flat worlds, one per scenario | equal, or listed in `tools/sim/dt/KNOWN_DIFF.txt` (2 ids) | anything no scenario does; natural terrain, large crowds, light as a client sees it. A listed scenario that became equal is only printed | the two listed scenarios differ in every run; a planted fault: none |
| World generation oracle (`wg6`, `wg7`) | generated chunks against chunks of the real server, block for block | comparison | fixed dumped seeds | `wg-all` 100 %; 25 of 25 overworld and 9 of 9 nether chunks as served | seeds and regions that were not dumped | none |
| Loot and structure mobs (`wg9`) | chest contents and mobs of structures | comparison | dumped chunks | the tests pass (run with the unit tests) | structures without a dump | none |
| `host_sim` | 4 bots walk 8 blocks and dig; a second and a paced run send the same bytes | server, comparison | one world, about a minute | `3 passed` | whether the behaviour is good. **Without the cached world the tests return at once and still count as passed** | none |

GitHub CI runs the unit tests of `tools/sim` too, but without the dumped chunks and cached worlds.

## Unit tests

| Group | What it checks | Judge | Passes when | Does not check | Negative control |
| :-- | :-- | :-- | :-- | :-- | :-- |
| `npm test`: old bot, skills, builder, pit (JavaScript) | the frozen JS code on faked worlds | assertions | exit 0 | the bots in use today, which are Rust | none in general; some tests carry one |
| `npm test`: planner core (`test_core_*`) | `src/core/aipcore.wasm`, the planners the Rust bot uses too, against their JS originals | comparison | equal results | whether the built file matches today's Rust source; faults the original had | some tests carry one |
| `npm test`: link to the bot host (`test_work_remote*`) | what the console sends to the Rust bot host and how it shows the answers | assertions against a fake host | exit 0 | the real host: `host_service.rs` and the smoke test do that | none in general |
| `npm test`: `tests/browser/console_map.js` | the map page in a real browser: terrain, bot and player at the right place, position buttons | Chromium, with a fake bot host | exit 0; **without a browser it is skipped**, so in the gate and on GitHub; run `scripts/work/browser_test.sh` | a real host, jobs started from the page, login | none recorded |
| `npm test`: console, hub, Update page | closed list of requests, Origin, `X-Work`, proxy refusal, page states | assertions over HTTP on stand-ins | exit 0 | a browser, Cloudflare, the running worlds | refused requests in every run |
| `npm test`: harness (`test_t26_validity_pure.js`, `test_eval_report_pure.js`, `test_b4_compare_pure.js`, `test_ci_history_pure.js`) | that invalid runs get no rate, and which conclusions are refused | assertions on written-down runs | exit 0; parts need python3 | a real run | invalid and unequal runs in every run |
| `npm test`: `test_flows_pure.js` | these diagrams: every file has a place, every named function exists, images are current, this page has a row per plan line and gate check | `scripts/flows/check.py --strict` | exit 0; the checks need python3 | whether an arrow is still true | rows and functions taken out in every run |
| Rust tests of the bot: units (`scripts/bot/test.sh`) | planner, router, builder, state files, work service | assertions | exit 0 | a real server | none in general |
| Rust tests of the bot: parity | the same packets, states and commands as the frozen JS bot | comparison with fixtures and recordings | equal, with listed exceptions | whether the old bot was right. **Without the recordings on the host: skipped, counted as passed** | per level, recorded in `docs/proposed/bot-rust/` (for example [bot.md](../proposed/bot-rust/bot.md)) |
| Rust tests of the bot: short builds and walks on the Rust server (`*_sim.rs`) | single situations: chests, climbing, missing items, strokes | Rust server | assertions hold | long runs, many bots | none in general |
| Selftests of gate, deploy, Update page, `host.sh` | their decisions on made-up states | assertions | exit 0 | the real services. **`npm test` starts only those of the deploy and the Update page, and not in the gate's image; `gate.sh --selftest` and `host.sh --selftest` are run by hand** | each rule is shown refusing |

## Measurements and evaluation

| Test | What it checks | Judge | Seeds, worlds | Result and exit code | Does not check | Negative control |
| :-- | :-- | :-- | :-- | :-- | :-- | :-- |
| Seed sweep (`scripts/sim/sweep.sh`) | the pass rate of one test over many seeds | server, as in the plan table | as many as the plan has | `SWEEP-OK` or `SWEEP-INCOMPLETE` (invalid lines are not in the rate), `SWEEP-EARLY` | a real server; sweeps with different seeds cannot be compared | invalid lines: `npm test` |
| `scripts/sim/msbench.sh` | speed and correctness of one large build | server: `rate`, `steady`, right cells. `placed`, and all rates with `JUDGE=0`, are the builder's own count | one seed, flat ground | 0 finished and right, 3 valid but not, 5 invalid, 1 not started, 2 set-up, 75 same run going on | natural ground; one run shows no difference between two versions | none as a whole run |
| Evaluation (`scripts/eval/run.sh PLAN`) | whether two versions differ | `scripts/eval/report.py` | at least 5 valid seeds or 3 valid real worlds per condition | `CONCLUSION`, or REFUSED, NOT REPRODUCIBLE, INCONCLUSIVE, no difference shown; exit 0, 2 or 3 | sizes, crews and grounds that are not in the plan | each refusal in `test_eval_report_pure.js` |
| Real run (`scripts/t26/suite.sh TEST 3`) | `move_a`, `move_b`, `mine_a`, `mine_b`, `place_a`, `place_b` at full size | real server | at least 3 new random worlds | 0 at the required rate, 1 below, 5 an invalid world, 2 preconditions not met. Required: 100 % for `move_a`, `mine_b`, `place_a`, `place_b`, 90 % `mine_a`, 80 % `move_b` | **it is started by hand: no commit has to pass it** | `CONTROL=noop` sends no command and must fail; records as in the plan table |
| `mine_a` (not in the CI plan) | 4 bots each get 8 logs, cobblestone, coal, raw iron, raw gold | server: inventory | 4 bots per world | at least 90 % | other ores, tools needed on the way | recorded run: none |
| Regression on a real server (`scripts/ci/regress.sh`) | the CI plan on a real Fabric server | server | fixed and one random seed | a report; 3 outside its hours, 75 lock held | **switched off since 2026-11-28**, by hand only | 2026-11-28: ores sorted as trash were caught |
| Validity watch (`scripts/t26/validity.js`) | that a run was not disturbed: peace, day, kit, chests, no foreign death, no edit, no crash | server and its log | every run of a test that names its subject | invalid = exit 5 and no rate | `tags`, `place_c`, `container_b` do not use it; stalls of the host are seen on real servers only | made-up disturbances in `test_t26_validity_pure.js` |

## Deploy, Update page and smoke test

| Test | What it checks | Judge | Passes when | Does not check | Negative control |
| :-- | :-- | :-- | :-- | :-- | :-- |
| Smoke test (`scripts/ops/smoke.sh`), before a release is installed | on a throwaway Rust server, with and without a running job: add a bot, walk there and back, command during a walk, stop, resume, log, map with its saves, players, remove | Rust server (position) and console | exit 0 within 420 s. 1 = not installed. **2 = could not run: the release is installed as "untested"** | a real Fabric server, the hub, the page in a browser, digging, building, chests, other dimensions, survival | `SMOKE_BREAK=1` exit 1 on 2026-12-17; `main` `badd8314` failed for a real fault |
| Checks after the restart (`scripts/ops/deploy.sh checks()`) | containers run on the release, hub answers, world is up, requests with proxy headers get 403, no new open port | host and HTTP | all hold; otherwise the release before comes back | whether a bot still works on that world, whether a job goes on, whether a login through Cloudflare works | `deploy.sh --selftest` |
| Update page: hub (`src/work/hub/update.js`) and host (`scripts/ops/update-request.sh`) | who may ask for what: closed keys, size, age, repeats, links; only a commit the gate passed | assertions | `npm test` and `--selftest` pass | the button in a browser on the running hub; `scripts/ops/update-e2e.sh` goes the whole way on stand-ins, by hand; someone with access to the hub may update at any time, also during a job | each refusal in `test_work_update_pure.js` |

## What no test covers

1. **Loss of the creative or the survival world.** Nothing copies them, and no restore was ever tried.
2. **Bots on a real server before a commit reaches `main`.** The gate uses the Rust server only; real runs and the regression run are started by hand.
3. **A bot on the live worlds after a deploy.** The checks look at containers and addresses; no bot moves.
4. **A large build that is finished and right.** `place_c` and `build_ci` fail on every seed, and no test builds a whole main storage.
5. **Whether a finished machine works** (farm, sorter, storage). Cells are compared, nothing is switched on.
6. **Building on natural ground**: the site in the CI is flat or cleared.
7. **Long runs**: hours with a crew, memory growth of the bot host, a job over several nights, a restart in the middle of a large build.
8. **Nether and End** as places to walk, dig or build.
9. **Pit jobs at full depth**, recovery of a dead bot's items, and a crew that shares chests for hours.
10. **The pages in a browser**: one map test exists and is run by hand; no test clicks through the hub, the Update page or a build from the page.
11. **The way in through Cloudflare Access** with a valid login; only refusals are tested.
12. **A missing cached world, login capture or recording on the test machine**: the tests that need them count as passed.
13. **Wall time on the simulated path**: `scripts/sim/wallclock_lint.sh` finds it, but nothing runs it.
14. **Training** (`rl3`, `moe`, `scripts/train`): unit tests are run by hand; no check says that a new model is better before it is used.
15. **The owner's blueprints**: the survey of them is run by hand, and the files are not in the repository.
