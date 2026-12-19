# Evaluation runner: many runs in parallel, spread shown, no conclusion from too few (v1)

`scripts/eval/run.sh PLAN` runs an evaluation plan on the VPS and the owner's PC and writes one report that either concludes with numbers or says INCONCLUSIVE (TASK-20261216-101; the rule it
implements is CLAUDE.md "Real servers", owner 2026-12-16: at least 3 real worlds in parallel and at least 5 simulated seeds for a final evaluation).

## Use

```bash
export EVAL_MAIN_STORAGE=... EVAL_IRONFARM=... EVAL_NATURAL_SEEDS=scripts/sim/natural-seeds.txt      # blueprint paths are the owner's private files: never in the repository
scripts/eval/run.sh scripts/eval/plans/final-sim.txt --dry-run       # what would run
scripts/eval/run.sh scripts/eval/plans/final-sim.txt [--label NAME]  # run; the same command again goes on where it stopped
scripts/eval/report.py $AIP_DATA/t26/out/eval/NAME                   # the report of what is there now
```

State and report: `$AIP_DATA/t26/out/eval/<label>/` (`plan.json`, `runs/<condition>/<seed>.<role>.<attempt>/`, `report.md`). Start long evaluations as a jobd job and register them on the schedule.
Do not edit the tree while it runs: msbench runs the working tree, and a condition with two commits is refused.

## The plan file

One line per condition: `condition | tool | arguments | seeds or worlds | n`; `#` starts a comment line.

- `condition`: `name`, or `group/arm`. The two arms of a group are compared (second minus first) and must have the same tool and seeds.
- `tool`: `msbench` (simulated, `scripts/sim/msbench.sh`) or `suite` (real test worlds, `scripts/t26/suite.sh`, `TEST=build_t` by default).
- `arguments`: `NAME=value` words for the tool; `${VAR}` is read from the environment (`${REPO}` = this checkout). `MS_TAG`, `MS_SEED`, `MS_START_SEED`, `RUN`, `SEEDS`, `FIRST` are the runner's.
- `seeds or worlds`: `start:1-5` (flat site, msbench: `MS_START_SEED`), `world:11,12,13`, `world:file:PATH` (the first field of each line, `#` comments; the first n; the line's `NAME=value` fields go to that seed's `BENCH_ENV`, as `SITE_BOX` of the shore in `scripts/sim/natural-seeds.txt`), `world:new` (n seeds drawn
  from the label, so a second start keeps them).

## What runs

- **Parallel:** an msbench run takes its host from `scripts/pc/host.sh` (the PC only inside its 50 % share); at most 2 bench runs on the VPS (`EVAL_VPS_MAX`, others' bench containers count);
  one run at a time is starting (waits for a host, or ships to the PC), at most `EVAL_PAR=8` go at once. Suite conditions run one at a time, their 3 worlds in parallel.
- **One tree per run:** each msbench run has a bench clone of its own tree (`MS_OWN_SRC=1` in `BENCH_ENV`, `$AIP_DATA/simci/repo-eval-<tree>`). The shared `repo-msbench` clone can be checked
  out by the next bench while a starting run still loads from it: on 2026-12-16 a run labelled with one commit ran another task's tree. The commit is recorded per run at its launch.
- **Repeats:** a valid run is never repeated; an INVALID one (or one that did not start) is run again at most twice. A run stopped before its end is started again.
- **Sample:** equal simulated runs are identical, so the sample is different seeds. On natural terrain the world seed; on the flat site `MS_START_SEED=n`: the simulated server's world (random) seed
  is one of its own, its `Level.random` is moved on (`n mod 500 + 1` dropped items draw from it), and the crew starts on other free cells beside the chests, in another order
  (`scripts/t26/build_t.js` `START_SEED`). Unset, msbench runs as before.
- **Reproducibility:** one run per simulated condition runs twice; the `[det]` hashes must be equal.

## The report

Per condition: valid / started, commit, hosts, min, median, max and a 95 % bootstrap interval (of the median, fixed RNG seed) of **new right cells per crew game minute** (the server judge's `rate` x
bots); wrong, unbuilt, misplaced, extra, containers wrong, longest stall (`longest_stall_s`), strokes given up (`sweepGivenUp`), each `n/a` when no run's result line has it; every run; every INVALID
run with its reason. A comparison is the paired difference per seed with its interval.

Container classes (`containers=not_placed:..,empty:..` of the RESULT line) get a table of their own when a run has them.

Conclusions, the first rule that applies (`CONCLUSION` lines, the last one overall; exit 3 when any has no number):

| Case | Line |
|---|---|
| two commits in one condition | `REFUSED` |
| the repeated run's `[det]` differs | `NOT REPRODUCIBLE` |
| fewer than 5 valid simulated seeds / 3 valid real worlds (pairs, for two arms), or no repeated run | `INCONCLUSIVE` |
| the paired difference's interval contains 0 | `no difference shown` |
| else | the median or the difference with its interval |

### The decision rule (2026-12-19)

For a plan with a two-arm group the report ends with one line `DECISION default: <arm> (<reason>)`, after `CONCLUSION overall` (exit codes and CONCLUSION lines are unchanged). The incumbent is named by a plan line
`incumbent ARM` (stored as `incumbent` in each condition of `plan.json`), else it is the first arm of the group. Rules, in order:

1. The candidate is lower where a difference is shown on any condition: keep the incumbent.
2. The candidate is higher where a difference is shown on at least one condition and lower on none: switch. INCONCLUSIVE, unmeasured and NOT REPRODUCIBLE conditions do not block. A pass/fail criterion
   (`finished` = every valid run's `correct=yes`) that both arms fail does not block; only one the incumbent meets and the candidate does not does.
3. No difference shown anywhere: keep the incumbent; the line says which runs would decide it.

The line also says what would reverse the decision. Why: the old rule never switched while the incumbent was unfinished too (eval-102-sim); an open condition is work to do, not evidence for the incumbent.

With n = 5 (or 3) the bootstrap interval is close to the range of the values: it says how far the runs lie apart, not more.

## Limits

- `final-sim` and `final-real` are written, not yet run. The real-world path (`suite`) is checked by fixtures and `--dry-run` only.
- A real run is one per world: it has no `[det]` and no repeated run.
- Run once on 2026-12-16 (commit `0eaad4be`): 2 conditions (old and sweep builder, region (a), 4 bots), start seeds 1 and 2, 3 game minutes, 36 wall minutes with the first build of the tree on
  both machines: 6 of 6 runs valid, both repeated runs equal, PC and VPS gave equal hashes, all conclusions INCONCLUSIVE. 3 minutes say nothing about the builder. A natural world seed was run
  once at an earlier commit of this work (the runner makes the world's `level.dat` and `meta.json`).
- The first run of a new tree builds the simulator and the bot host in its clone, on each machine (several minutes, one build at a time).
- The suite runs replace the test worlds `EVAL_FIRST_WORLD` (1) to +2 and leave their servers up.
- Test: `tests/test_eval_report_pure.js` (skipped without python3).
