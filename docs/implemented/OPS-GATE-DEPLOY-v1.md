# OPS-GATE-DEPLOY-v1: the main-stage gate and the automatic deploy of the standing consoles

Every change reaches `main` only through the branch `main-stage` and a gate on the VPS that runs all checks; the standing consoles and their Rust bot hosts follow `main` on their own, a world only when its bots have no running job (owner decisions of 2026-12-11, TASK-20261211-096).

## 1. The flow

```
owner / Claude  --push-->  main-stage  --gate (scripts/ops/gate.sh, every 5 min)-->  main  --deploy (scripts/ops/deploy.sh, every 5 min)-->  creative, survival, hub
```

- People push to `main-stage` (or merge into it), never to `main`. Pull requests go to `main-stage` too.
- GitHub branch protection on `main` requires the commit status `aip-gate`, for admins as well (`enforce_admins`), and allows no force push and no deletion (set on 2026-12-16; until then
  `main` had no protection, and PRs 71-129 went to it directly). A push or a merge of a commit without the gate's PASS is refused by GitHub.
  Tried on 2026-12-16 with an empty, unjudged commit: `remote: error: GH006: Protected branch update failed for refs/heads/main. - Required status check "aip-gate" is expected.`
- The gate always judges the **newest** `main-stage` commit S against `main` M. A commit replaced on `main-stage` during a run is never judged on its own.
- On PASS the gate sets the status `aip-gate` = success on S (its text is the score, for example `9/11 pass, 2 known failures within limits`) and pushes S to `main` as a fast-forward (`git push origin S:refs/heads/main`, never forced).
- The deploy turns each new `main` commit into a release and moves the services onto it: each world when it is idle, or 6 h after it fell behind at the latest. The hub moves right away.

## 2. The gate (`scripts/ops/gate.sh`)

Nothing to do when: `main-stage` does not exist, S == M, S is already in `main` (an old scratch use of `main-stage`), or S is already judged (`state.json`).

When the gate **cannot run**, the commit says so: status `error`, `aip-gate cannot run: <reason>` (once per commit and reason; also in `ops/gate/cannot.json`), and the unit ends with exit 1. It tries again on the next tick. The reasons:

- **Disk** (plan 103, 2026-12-19; replaces the fixed 60 GB floor `GATE_MIN_FREE_GB`): the gate never stops for space it can make itself. Before a run it deletes every build cache that no process or container uses, whatever its age (`scripts/ops/prune.sh`, one rule shared with `scripts/pc/rust.sh` and `scripts/pc/host.sh`: `aip/target/*`, `aip/src/*`, `tmp/aipbot-*`, dangling docker images; its own target `aip/target/gate` last, only when that is the one way left). Its floor is what the run needs on the VPS: `GATE_BASE_GB` 15 (npm, simulated CI) plus `GATE_RUST_GB` 20 (the persistent Rust target, 16 GB measured with `du`) while Rust runs there. Short of that with the PC reachable, the Rust checks (c) and (d) are pinned to the PC (`RUST_ON=pc`; `FX_CHECK=1` copies the fixtures there when missing or older than the corpus). The error `cannot disk` is left only for: the PC away or out of disk **and** the VPS below the floor after pruning. A low disk is never a FAIL, and `rust.sh` exit 75 (both machines full) is an ERROR, retried next tick. Check (c) runs fmt, clippy and every test of `rust/aipbot` through `scripts/pc/rust.sh` on the gate's persistent target (incremental builds, not 44 GB built anew); a heavy Rust job started by `host.sh` also needs `GATE_RUST_GB` free on the VPS after pruning, else the PC takes it.
- **Lock**: another gate run has held the lock, or a manual run the simulated CI's lock, for more than 3 h (`GATE_LOCK_MAX`).
- **Protection**: each run reads `main`'s branch protection back from GitHub. If the `aip-gate` check, `enforce_admins`, or the ban on force pushes or deletion is missing, nothing is judged or published.
- **Twice an ERROR in a row** (see the outcomes below), whatever the cause.

FAIL at once when M is not an ancestor of S: "not based on main". Rebase `main-stage` on `main` and push again.

The checks run in a detached worktree at S (`/mnt/data/forgeaip-play/ops/gate/wt`, reset each run) and stop at the first failure:

| | check | FAIL when |
| --- | --- | --- |
| s | static: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` of `rust/aipbot` through `scripts/pc/rust.sh`, both always run | either exits != 0 (the FAIL names the first locations of both) |
| a | `npm test` (node:20-slim, `--network none`, node_modules of S's `package-lock.json` mounted read-only) | exit != 0 |
| b | `npm audit --omit=dev --audit-level=high --json` | any high or critical advisory (the counts are kept in the report) |
| c | `scripts/bot/test.sh --tests` (every aipbot test; fmt and clippy ran in `s`) | exit != 0 |
| d | `NAME=gate scripts/pc/validate.sh fast 14` (the merge gate: tools/sim gate, oracles, host_sim, differential catalogue) | the last line is not exactly `VERDICT: OK` |
| e | the simulated CI on 5 seeds per test, `SEEDS=5 RERUN=1 REF=<S's sha> scripts/sim/ci.sh` (the gate's own history `ops/gate/simci`, own clone `ops/gate/simci-repo`), judged by `scripts/ci/judge.py` | any rule of "How (e) judges" is broken |

**Docs only** (plan 105, 2026-12-19). When every file of `git diff --name-only --no-renames M S` (the whole change, not the head commit) is under `docs/` or ends in `.md`, and none is in the list `DOCS_READ` at the top of `gate.sh` (documents that code or tests read, found by grep: `docs/flows/TEST-COVERAGE.md`, `docs/flows/coverage.tsv`, `docs/flows/README.md`, `docs/core/MASTER_GUIDANCE.xml`, the specifications named by tests, `data/wiki/`), the gate skips the disk plan and checks s to e. After the protection check it runs in the worktree at S only `python3 scripts/flows/check.py --strict` (`docs-check`) and `scripts/flows/render.sh --check` (`docs-render`); PASS publishes and fast-forwards `main` as usual. An empty or failed diff, a listed document or any other file takes the full path.

### How (e) judges

The limits are absolute and checked in: `scripts/ci/baseline.json` of the judged commit. What `main` did last is not asked, so a change that reached `main` around the gate can never become the measure.

Per test, `baseline.json` holds:

- `seeds`: the fixed seed of `plan.txt` (cached real region files), then four drawn ones whose worlds the Rust server generates (`scripts/sim/mkworld.py`).
- `require`: `{pass, of}`, how many of the seeds must pass. A seed passes when every trial of its run does; a crash, a run without a result and an INVALID run are not a pass.
- `known_failure` (only for a test that misses `require` today): `reason`, `issue`, and limits: `max_wrong` and `max_containers_wrong` (on every seed), `max_median_wrong` (the median of the seeds: catches a fault that makes all seeds a little worse), `min_pass`, `max_no_result`.
- `measured`: the figures of the run the limits were set from: commit, n, and min, median and max of the game time, the wrong cells and the wrong containers.

The commit FAILS when:

- a test passes on fewer seeds than `require` says;
- a known failure is worse than one of its limits;
- a known failure meets `require`: take the `known_failure` off the list in the same change;
- a test has no entry, a seed did not run, or an entry has no run;
- the fixed seed, run twice, gives two different `[det]` hashes.

`last.json` (`sim`) lists every test with its verdict per seed, and the known failures with their numbers and limits. When S accepts more than `main`'s `baseline.json` did (a lower `require`, a higher limit, other seeds, a new known failure), the PASS text ends with `limits loosened: <which>`.

The runs repeat exactly (the same bot and server code gives the same `[det]` hash and the same wrong cells), so a commit that changes no behaviour meets the measured figures to the cell; the
margin above them is only for changes of behaviour.

Negative control (2026-12-16, the real gate on a local stand-in for GitHub, checks a to d stubbed): `main-stage` `1bc71210` with a builder that skips every second block and counts it
as right is refused. `build_t` passes on 0 of 5 seeds (4 without the fault), and `build_ci`'s median rises from 1,018 to 1,247 wrong cells (limit 1,120). `place_c` does not change
with that fault (it builds through another path), so it cannot show faults of this kind.

To measure again after an intended change of behaviour (push the work to a `stage-<topic>` branch first):

```bash
REF=origin/stage-<topic> LABEL=base SEEDS=5 RERUN=1 JOBS=6 scripts/sim/ci.sh      # exit 75 = another simulated CI or a sweep holds the lock: try again
python3 -I scripts/ci/judge.py judge <simci>/runs/<id>.json scripts/ci/baseline.json               # what the gate would say
python3 -I scripts/ci/judge.py measure <simci>/runs/<id>.json scripts/ci/baseline.json > new.json  # the same file with `measured` renewed; limits are edited by hand
```

There are three outcomes:

- **PASS**: the status is success and `main` moves to S. If `main` moved during the run, S gets `failure` instead (rebase `main-stage`), so that no commit keeps a success that could not reach `main`. If posting the status or the push fails, the PASS is kept as unpublished, and only the publishing is retried on the next tick.
- **FAIL**: the status is `failure`, with a description of at most 140 characters naming the check (a status that could not be posted is posted on the next tick). S is not judged again: push a new commit.
- **ERROR**: the cause is outside the commit (`npm ci`, the audit service unreachable, the worktree, the simulated CI's lock). S is judged again on the next tick; the second ERROR in a row sets the status `error` with the reason.

Every check has a time limit (npm test 45 min, bot tests 3 h, validate 5 h, simulated CI 4 h); a check that times out counts as FAIL.

`--dry-run` fetches and prints the decision. `--selftest` checks every rule offline: the decision, the judge on made-up runs, the protection's answers, the cache pruning, and whole runs against a local repository in GitHub's place.

### Where to see why a commit was refused

- On GitHub: the commit's status `aip-gate` (its description names the check).
- `/mnt/data/forgeaip-play/ops/gate/last.json`: sha, main, verdict, description, each check with result, seconds and detail, and `sim` (above).
- `ops/gate/runs/<time>-<sha8>.log` (kept 90 days; deploy logs 30 days): the whole run, plus `.npmtest.log`, `.audit.json`, `.bottest.log` and `.validate.log` next to it. The simulated CI's own folder is `/mnt/data/forgeaip-play/t26/out/simci-<id>-gate`.
- `ops/gate/state.json`: `judged` (sha -> verdict, description, report, published) and `errors` (ERRORs in a row).
- `ops/gate/last-poll`: the last tick's decision; `ops/gate/cannot.json`: the last reason it could not run.

To judge the same commit again after an ERROR, do nothing. After a FAIL whose cause was outside the commit, delete its entry: `jq 'del(.judged["<sha>"])'` on `state.json`.

## 3. The deploy (`scripts/ops/deploy.sh`)

**Which commit.** The newest commit of `main` that has the status `aip-gate` = success and descends from the current release. GitHub's status is asked for the newest 100 commits; the PASS verdicts in the gate's `state.json` count too (older commits, or GitHub not answering). When there is none (a commit reached `main` without the gate), the current release stays: nothing is rolled back, the run log says `main tip <sha> has no aip-gate success`, and `status.json` has `tip_gated: false`. A release that went out before this rule stays until a newer gated commit exists, and `status.sh` marks its containers `UNGATED`.

Releases are blue/green: `/mnt/data/forgeaip-play/deploy/releases/<sha>` is a detached worktree of the deploy clone (`deploy/repo`) at the commit chosen above. Each release gets:

- `node_modules`: hard links of the previous release's when `package-lock.json` is unchanged, else `npm ci` in docker;
- `rust/aipbot/bin/aipbot` from `scripts/bot/ensure.sh`;
- a passing `tests/test_modules_load_pure.js`.

Then `.ready` is written and `deploy/current` points to the release. A release that fails to build three times is marked `bad` and skipped until another commit is the target.

`current` means "the newest gated release that built"; the timers run the ops scripts from it. Which release a service runs is its containers' `/app` mount, recorded in `state.json` (`services.<w>.path`). A rollback therefore moves the service, not `current`.

The containers mount the release's real path, never `current`. `AIP_REPO=<release> <release>/scripts/t26/<world>.sh restart-console` recreates the world's bot host and its console, and `console.sh hub` recreates the hub. All compose files take `AIP_REPO`.

Per standing world (creative, survival):

- **Which jobs hold a deploy**: a job is running when the world's `console-data/<world>/state.json` or the console's view (`/w/<world>/api/state` on the hub) says `running`. Each run classifies it:
  - **offline**: none of its bots is online (also a bot that is no longer in the roster). It holds nothing.
  - **stuck**: its progress counters (`progress` without `leased`, `pit.done`, `pit.round` of `/api/jobs/<id>`) have not changed for 30 min (`DEPLOY_STUCK`). It holds nothing.
  - **working**: anything else with a bot online. It holds the deploy.
  - **unknown**: the console does not answer, or `state.json` is unreadable. It counts as working.
  A job that holds nothing is not cancelled or edited. A construct job resumes after the restart (`construct_resume`).
- **When it moves**: at once when no job holds it. Else it waits until 1 h (`DEPLOY_MAX_WAIT`) after the world first fell behind, then it is deployed anyway (`deploy-forced`). Newer releases do not restart that clock.
- **Stopped worlds**: a world whose console is not running is left alone.
- **The hub**: it has no jobs and moves on the first tick, after the worlds.

### Checks after each restart (security included)

1. The console's (and the bot host's) `/app` mount is the release (`docker inspect`).
2. The hub answers `http://100.77.246.23:3034/api/worlds` with 200, and lists the world as `up`.
3. `127.0.0.1:3020/api/worlds` gives 200 without proxy headers (the control). With `X-Forwarded-For` and no Access assertion it gives **403** (`src/work/hub/server.js`: proxy headers without a valid `Cf-Access-Jwt-Assertion` are refused). With `Cf-Connecting-Ip` and a bad assertion it also gives **403**.
4. `ss -ltn` shows no new listener outside loopback (127.0.0.0/8, ::1) and the tailnet (100.77.246.23, fd7a:115c:a1e0::/48).

On a failed check the service is restarted on the `/app` source it had before: the previous release, or the developer checkout at the first cut-over. This is recorded in `state.json` (`services.<w>.rollback`: when, where to, why, and the checks after the rollback), and that sha is not tried again for that service (`services.<w>.failed`).

**Smoke test.** Before anything moves to a new release, `scripts/ops/smoke.sh <release>` of that release runs, once per release (the verdict stays in `state.json`, `releases.<sha>.smoke`). Exit 0: installed. Exit 1, last line `SMOKE FAIL <step>: <why>`: the release is not installed and `current` does not move. Exit 2, a time-out, or a release from before 2026-12-17 that has no such file: installed as `untested`, and the Update page says "not tested". What it tests: `WORK-CONSOLE-v1.md`, v30 "Smoke test".

Pruning keeps the newest 3 releases (`DEPLOY_KEEP`), plus every release that a container mounts or that a rollback needs.

### Test worlds and the other containers

- **Test worlds** (the containers of slot 1-9: `forgeaip-w*-N`, `forgeaip-w*-dev-N`, `fabric121-console-test-N`, `fabric121-aipbot-test-N`) are not updated. One that nobody uses for 2 h (`DEPLOY_TEST_IDLE`) is stopped: `docker stop` by name, the hub leaves its network and drops it from the world list. Used means: a player or bot is online (`rcon-cli list`; no answer counts as used), or another container (a harness run) is on the world's network. The world volume is kept; `scripts/t26/up.sh N` starts the world again (its console starts on empty bot data, as at every start).
- **`aipsim-human`** (the owner's play server, `scripts/sim/human.sh`) is never touched. Its world is not saved: the region files are mounted read-only and everything built lives in the container's memory, so `human.sh down` / `up` would lose it.
- **Game servers** of creative and survival run a server image, not the repository.

### What runs where (`scripts/ops/status.sh`)

`scripts/ops/status.sh` prints one line for every running `fabric121-*`, `forgeaip-w*-*` and `aipsim-human` container: name, commit (or source), commits behind the gated main, age since start, and the reason (idle, busy since, not managed). It exits 1 when a managed service (creative, survival, hub) has been behind for over 1 h. Every deploy run writes the same as `ops/deploy/status.json` (`--write`; `--json` prints it).

State and reports live in `/mnt/data/forgeaip-play/ops/deploy/`:

- `state.json`: `services.<creative|survival|hub>` (sha, path, previous, deployed, how, pending_since, failed, rollback), `releases`, `gate` (tip, tip_gated, target, from), `watch.<world>` (the jobs' classification) and `test.<N>` (idle since);
- `updates` in `state.json`: the last 20 updates with result, seconds and reason; `progress.json` while something moves; `answer.json`, the outcome of the last `--update`;
- `last.json`, `status.json`;
- `runs/<time>-<sha8>.log`. A tick with nothing to do writes no log.

The other modes: `--update SERVICE` is the Update page's button (section 6), `--dry-run` prints the plan, `--prepare` makes the release and `current` but restarts nothing, and `--selftest` checks the decision logic offline (the gated commit with an ungated tip, offline, stuck and working jobs, the 1 h rule, pending clock, idle test worlds, pruning, rollback choice, listener diff).

### Rolling back by hand

```bash
ls -t /mnt/data/forgeaip-play/deploy/releases/                 # the kept releases (newest first by .ready)
R=/mnt/data/forgeaip-play/deploy/releases/<sha>                # or /home/coder/projects/ALUMINUM
AIP_REPO=$R $R/scripts/t26/creative.sh restart-console         # same for survival.sh; the hub: AIP_REPO=$R $R/scripts/t26/console.sh hub
systemctl --user stop aip-deploy.timer                          # else the next tick moves it forward again; start it when main is fixed
```

A bad commit on `main` is fixed by a new commit through `main-stage` (a revert), not by resetting `main`. The deploy takes the revert only with its `aip-gate` status: a revert merged to `main` without the gate is not deployed.

**A manual `scripts/t26/console.sh deploy` (or `creative.sh restart-console`) from the developer checkout now remounts the developer checkout.** The next deploy tick moves the service back to the release. Stop `aip-deploy.timer` first when you want the checkout to stay.

## 4. What the owner does

- Work on `fix/*` or `owner/*` as before (CONTRIBUTING.md), then `git push origin HEAD:main-stage` (or merge into `main-stage` and push). Never push to `main`: GitHub refuses it, for the owner's account too.
- `main-stage` must be based on the current `main`: `git fetch && git rebase origin/main` first. Otherwise the gate refuses with "not based on main".
- Watch the commit's `aip-gate` status on GitHub. `error` means that the gate itself cannot run, and why; `failure` names the check. When it is green, `main` has the commit, and the consoles follow within minutes (a busy world within 6 h).

## 5. Units and cut-over

`deploy/systemd/aip-gate.{service,timer}` and `aip-deploy.{service,timer}` are user units (oneshot, Nice=10, every 5 min after boot and after the last run). They run the scripts of the deployed release (`/mnt/data/forgeaip-play/deploy/current/scripts/ops/`), so a change to the gate takes effect only after it passed the gate itself.

Install them by hand once:

1. Land this branch on `main`, and make sure the developer checkout is on a commit that has it: it is the first rollback target, and its `console.sh` needs `hub` and the bot-host recreate.
   Check that the gate can push: `git -C <a clone> -c credential.helper= -c 'credential.helper=!gh auth git-credential' push --dry-run origin origin/main:refs/heads/main`.
   `npm audit --omit=dev --audit-level=high` on main's package-lock.json (2026-12-11) reports 3 high advisories (ws 8.0-8.22.2, engine.io <= 6.6.12, socket.io-adapter
   2.5.2-2.5.8; fixes available): the gate would refuse every commit until a lock update (`npm audit fix`) lands. Make that the first commit through `main-stage`.
2. Run `scripts/ops/deploy.sh --prepare` (it makes the first release and `current`; nothing restarts).
3. Run `scripts/ops/gate.sh --dry-run`, then `cp deploy/systemd/aip-*.{service,timer} ~/.config/systemd/user/ && systemctl --user daemon-reload`.
4. Run `systemctl --user enable --now aip-gate.timer aip-deploy.timer`.
5. Protect `main` on GitHub (done on 2026-12-16). The gate's direct push passes the protection because S already carries the success status:

```bash
gh api -X PUT repos/I-yuki-0424/ALUMINUM/branches/main/protection --input - <<'JSON'
{"required_status_checks": {"strict": false, "contexts": ["aip-gate"]}, "enforce_admins": true, "required_pull_request_reviews": null, "restrictions": null,
 "allow_force_pushes": false, "allow_deletions": false}
JSON
```

## 6. The console's Update page (2026-12-16, TASK-20261216-101)

The owner sees and runs updates on the console's page **Update**, without Claude and without a shell: what each world and the console run, the next checked version, the waiting changes and what the gate says about them, the last five updates. Two buttons:

- **Check now** starts the gate on the newest `main-stage` commit at once, or says since when and at which of the 6 checks (2 for a docs-only change) it already runs.
- **Update now** (creative, survival, the console, or everything) installs the newest version that **passed the gate** at once, without the 1 h wait for working jobs. It uses the timer's lock, checks and rollback. A version that failed its checks on a service is not tried again by the timer, but the button there becomes "Try again". One that failed its smoke test cannot be installed.

```
page --POST, X-Work--> hub (src/work/hub/update.js) --check.json | update.json--> ops/requests --aip-update.path--> scripts/ops/update-request.sh --> aip-gate.service | deploy.sh --update SERVICE
page <--GET /api/update-- hub <--summary.json (read-only mount)-- ops/public <--update-request.sh --summary-- called by deploy.sh, gate.sh and update-request.sh at every step
```

What keeps it closed (the hub can be reached through Cloudflare Access):

- The hub has no docker socket, shell or git, and no new port. It writes one file of under 1 kB into `ops/requests` (mode 700, mounted for this only) and reads one file from `ops/public`.
- The list of requests is closed: `check`, or `update` with `creative`, `survival`, `hub` or `all`. No request can name a commit. Both sides check it. A request must be a regular file of at most 1 kB with exactly the known keys, at most 10 minutes old, not seen before, at least 30 s after the last one, and the only one.
- The host moves the file out of the hub's reach before it looks at it. `ops/update/requests.log` has time, kind and the Access user.
- The summary has no paths, no log contents and no user names.
- X-Work, Origin, Host and the refusal of proxy headers without a valid Access assertion apply as everywhere in the hub.

| the page says | meaning |
| --- | --- |
| no answer from the host | the request was not picked up within 60 s: `systemctl --user status aip-update.path` |
| the console is restarting | the hub's own update; the page goes on by itself and reloads when its files changed |
| the host last reported at ... | no summary for 15 minutes: is `aip-deploy.timer` running? |

The units `aip-update.{path,service}` come in by themselves: `update-request.sh --install` is called by `deploy.sh` once the hub runs its release (also by a run with nothing else to do, because the run that brings this page in is still the old script). Running it again changes nothing. To switch the buttons off, run `systemctl --user stop aip-update.path`; the deploy leaves a stopped but enabled unit alone.

Tests: `tests/test_work_update_pure.js` (HTTP and page states), `update-request.sh --selftest`, `deploy.sh --selftest`, `gate.sh --selftest`, all offline. `scripts/ops/update-e2e.sh` runs the real hub, path unit and deploy on a stand-in with its own names, places and loopback port: an update, the hub's own restart, a check, an unchecked version that is not installed, and a version that fails its checks and goes back.
