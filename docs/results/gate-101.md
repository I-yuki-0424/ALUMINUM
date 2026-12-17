# Gate result of plan 101: `bc1a8377` on main and on the live worlds (2026-12-17)

`main-stage` `bc1a8377` passed every gate check on 2026-12-17, the gate moved `main` to it, and creative, survival and the hub run it; the faults reported on 2026-12-16 were checked on the live worlds. One fault found there (an open map did not ask the server to save) is fixed in the commit that adds this page and is **not live yet**.

## The commit

- `bc1a83772a61c348ceb2d9b96258935f6971bebd` contains all merged work of phases 1 and 2, PRs 130 to 147 (140 was closed and replaced by 146), including t20 (PR 144), t21 (PR 141) and t22 (PR 146). PR 147 is flow diagrams and their checker only. No t101 branch on GitHub is unmerged.
- `origin/main` = `origin/main-stage` = this commit; GitHub status `aip-gate` = success. Nothing was pushed to `main` by hand, the protection stayed on.
- The new gate judged it (main already had it: `8742829e`), so there was no bootstrap problem.

## The checks (19:03 to 20:35, 92 min)

| check | result | time |
| --- | --- | --- |
| branch protection | ok | 0 s |
| npm test (137 files) | ok | 385 s |
| npm audit | ok: 0 high, 0 critical, 8 moderate | 2 s |
| `scripts/bot/test.sh` | ok | 3,138 s |
| `validate.sh fast 14` | `VERDICT: OK`: oracles 100 %, host_sim 3 of 3, 395 of 397 differential scenarios equal | 1,250 s |
| simulated CI, 5 seeds | 9/11 pass, 2 known failures within limits; no limit changed | 716 s |

The two differing scenarios are the ones listed in `tools/sim/dt/KNOWN_DIFF.txt` (`n3_dt13_mvs0`, `n3_dt13_swim`).

### Simulated CI per test (4 of 5 seeds required; the fixed seed run twice gave the same `[det]` hash for all 11)

| test | seeds passed | note |
| --- | --- | --- |
| move_a, move_n, mine_b, tags, place_a, place_b, container_b | 5 of 5 each | |
| move_b | 4 of 5 | seed s4 fails, as in the baseline |
| build_t | 4 of 5 | seed s1: 24 wrong cells, 2 containers, as in the baseline |
| place_c (known failure) | 0 of 5 | wrong cells 1,156 1,156 1,156 1,156 1,157; median 1,156 (limit 1,180), worst 1,157 (limit 1,200) |
| build_ci (known failure) | 0 of 5 | wrong cells 1,025 980 867 858 1,059; median 980 (limit 1,120), worst 1,059 (limit 1,350); 24 containers wrong (limit 24) |

Both known failures belong to REMAINING-WORK A1: the builder does not finish in the time limit.

### Runs before the PASS

- `39776f59` and `3b96e6a1`: FAIL in `scripts/bot/test.sh`. The cause was `pit_runs_l3` both times (a new field the frozen JS recordings lack), fixed by `c670737e`.
- `0e6b7fce`: FAIL in `scripts/bot/test.sh`, **not the commit's fault**. A second Rust build started by this task beside the gate took 45 GB, the gate's own tests about as much, and `/` was full at 18:53. The build was stopped and deleted,
  the verdict removed from `state.json` as OPS-GATE-DEPLOY-v1 section 2 describes. No service, world or state file was found damaged. `bc1a8377`, the same code, then passed.
- Lesson: the gate's bot tests alone use about 44 GB (27 GB were left of 71). Start no full Rust test build on the VPS while the gate runs. The gate calls a full disk during a check FAIL, not ERROR; that is still open.

## The deploy

- The timer's `deploy.sh` moved creative, survival and the hub by itself, done at 20:42, all checks ok, no rollback. `scripts/ops/status.sh` exits 0; every managed container is 0 commits behind.
- The Update page's units (`aip-update.path`, `.service`) were installed by the next deploy tick at 20:42:12, and the hub had its two new mounts. **No manual install step was needed.**

## Live proof

One bot with a new name (`AipCheck`), in no job, its pack empty, by day on natural ground. The positions are the server's (`data get entity`), never the bot's own. It was moved by command to the start of an even line near the spawn, then walked by the console's `go`.

| world | step | start (x y z) | end (x y z) | result |
| --- | --- | --- | --- | --- |
| creative | 10 blocks out | 21.5 78.0 -21.5 | 21.5 78.0 -30.5 | arrived, 2.3 s |
| creative | back | 21.5 78.0 -30.5 | 21.5 78.0 -20.4 | arrived, 2.7 s |
| creative | Stop during a walk | 21.5 78.0 -20.4 | 21.5 78.0 -23.0 | command `cancelled`; 0.00 blocks moved in the next 3 s |
| survival | 10 blocks out | -7.5 64.0 7.5 | -6.5 72.0 17.7 | arrived, 5.2 s (8 blocks uphill) |
| survival | back | -6.5 72.0 17.7 | -6.5 65.0 7.4 | arrived, 4.1 s |
| survival | Stop during a walk | -6.5 65.0 7.4 | -6.5 66.0 9.7 | command `cancelled`; 0.00 blocks moved in the next 3 s |

- The console's position of the bot agreed with the server's after each walk. The bot was removed; the rosters and jobs are as before.
- It broke and placed nothing: the server's statistics of this name have no mined block and no used item on either world.
- What stays behind: the player data and statistics files of `AipCheck` in both worlds.

**Map** (headless Chromium, page Map of the live hub): terrain, the bot's dot and a player's dot are drawn on both worlds (the dots checked by the pixel at the position, the terrain by the chunks drawn), no page error.

**My position** (page Tags). `AipCheck` logged in once more as an ordinary player that the console does not manage. The page's answer of `/api/players` got one invented player put in front, the case that used to give somebody else's
coordinates. With `AipCheck` chosen under "I am", the fields were exactly its position from `/api/players`: creative 21 78 -23, survival -7 66 9 (there with other people online). The owner's own name was not used.

**Update page** (the requests the page sends, `POST /api/update/...`):

| request | answer | took |
| --- | --- | --- |
| Check now | `nothing`: no change is waiting on main-stage | 1 s |
| Update now, hub | smoke test of the release, then `nothing`: hub already runs bc1a8377 | 47 s |
| an update that names a commit | refused, HTTP 400 | |

**Not proven live:** an update started by the button that really installs a newer version. None passed the gate during this task; `scripts/ops/update-e2e.sh` covers it on a stand-in.

**Open, harmless:** `Check now` writes `update-request.sh: line 67: echo: write error: Broken pipe` to the journal; the answer is right.

## Found on the live worlds and fixed here

The map's footer said `cannot ask for a new one: unknown argument flush`. A page with a map on the screen asks for a save every 30 s (`map_refresh {flush: false}`), but the host's list of allowed arguments (`proto.rs` `CONSOLE`) had none
for `map_refresh`, so every request was refused and the terrain was only as new as the server's last own save. Bots and players were not affected.

- Fix: the list allows `flush`; a test sends the real request through the parser.
- `scripts/ops/smoke.js` now sends what an open map sends. On the old binary it fails with the live message (`SMOKE FAIL empty/map: ... unknown argument flush`), on the fixed one it passes (`SMOKE OK`, 42 s).
- Checked: clippy, 104 tests of `host::service`. The full gate has not judged this fix; it goes live with the next PASS.
