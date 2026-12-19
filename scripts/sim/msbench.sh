#!/usr/bin/env bash
# scripts/sim/msbench.sh   THE THROUGHPUT BENCH of the builder on the owner's main storage blueprint, on the Rust server (TASK-20261212-097, docs/proposed/sim-real/unit-msbench.md).
# One number judges every builder change: cells the SERVER confirms per bot-minute of GAME time (the blueprint's non-air cells right at the end minus those right at the start, / (bots x game
# minutes)), and only of a VALID run (CLAUDE.md "Measurement validity", scripts/t26/validity.js; owner 2026-12-15). `placed` is the builder's own count, information only.
# build_t.js runs on a SUPERFLAT world on the simulated server (`aipbot sim serve`, bots and server in lockstep), through scripts/sim/ci.sh (its own CI home, so it never waits for
# or disturbs the regression CI): the working tree of THIS checkout (committed or not: a snapshot commit of it, nothing is pushed and no branch is made) is fetched into the bench's own clone,
# built there, and run in a container. No real server, no world of scripts/t26 is touched.
# Env:
#   MSBENCH_ON=auto (default; pc | vps pin a host) runs the bench on the owner's PC when it answers, else here; on the PC (scripts/sim/msbench-pc.sh: ships the tree, builds and runs there, brings the line and the logs back; MS_LITEMATIC is the VPS path, copied to the PC)
#   MS_LITEMATIC  REQUIRED  host path of the blueprint (a file of the owner's; NOT in the repository: the repository is public). It is copied to $OUTROOT/msbench/bp/main-<sha256 12>.litematic.
#   BOTS=12       crew size (1..64; the real run: 12)
#   GAME_MIN=120  game minutes the build runs (LIMIT_MIN; the survey and the first trips are part of it; 30 before TASK-20261218-102: late faults never showed)
#   REGION=       a sub-box of the blueprint, x0,y0,z0,x1,y1,z1 in blueprint cells (inclusive, from the enclosing box's minimum corner; scripts/sim/msb_crop.js), so a run finishes in minutes of
#                 wall time; default the whole blueprint (369 x 57 x 369: 300 650 non-air cells; the dense core is e.g. REGION=96,0,96,271,56,271)
#   CAP=90        wall-minute cap of the run (the container is killed then; the line has the last progress line's numbers, valid=no why=wall_cap end=hung, exit 7)
#   CI_CPUS=2 CI_MEM=<4g + 0.25g per bot>   the container's cpus and memory (outputs do not depend on the cpus)
#   MS_VIEW=32    the simulated server's view distance (the site is 24 chunks wide: the chest search and the survey read what the bots' chunks hold; ci.sh's default 10 finds no chest)
#   MS_PLAN=      the line executor (rust/aipbot/src/build/line, docs/proposed/build-order/unit-line.md): `auto` = the host runs the order planner on the job's .litematic
#                 (aipbot sequence static, one area per bot; also with REGION: it plans the cropped file), or a host path of an AIPORDER file (copied to $OUTROOT/msbench/plans/);
#                 unset = the default builder (the sweep, BUILD_SWEEP below)
#   BUILD_SWEEP=0 the old builder alone (default: the sweep builder in front of it: rust/aipbot/src/build/sweep/drive.rs, docs/proposed/build-order/unit-sweep.md); BUILD_KIT=boxes (default) | given: its items from the
#                 chests or put into the pack (given = what BENCH_MODE=place sets). Both travel inside BENCH_ENV. BUILD_SWEEP_PLAN=<host path of an AIPSWEEP file> instead of the planner's plan
#                 (copied to $OUTROOT/msbench/plans/; such a run stays on this host). Not together with MS_PLAN
#   EARLY=1       early stop (EARLY=0: off): the run ends with state=stalled when `placed` has not changed for STALL_MIN=5 game minutes after its first placement, and with state=below
#                 when GOAL_MIN is given (the whole blueprint's goal: GOAL_MIN=300) and, after WARM_MIN=15 game minutes, the blocks still to place cannot be placed by GOAL_MIN at the steady
#                 rate so far times MARGIN=1.5 (scripts/t26/build_t.js EARLY)
#   CKPT=1        a checkpoint (CKPT=0: none) in $OUTROOT/msbench/ckpt/<run id>/ every CKPT_MIN=5 game minutes and at the end (time up, early stop): the world as the simulated server
#                 saves it (worlds/88088: region files, block entities, playerdata = the bots' inventories and places), the host's state.json (data/ and state.json: the job, the
#                 tagged chests, the temporary-block ledger) and harness.json (box, chest, job, game ms, placed, right); a killed run (CAP, kill) leaves its last periodic one
#   RESUME=<run id>   continue that checkpoint's build (BOTS and REGION as it had): the server on a copy of its world, the host restores its state (the job comes back paused and
#                 is started when the bots are online), no stock, no cleared inventories; GAME_MIN is the TOTAL (this run gets GAME_MIN minus the checkpoint's game minutes) and
#                 placed, game_min and the time counters go on from the checkpoint's. The run is a checkpoint of its own (its id in the line: ckpt=)
#   MS_TAG=       (the blueprint survey, scripts/sim/bpsurvey.sh) a tag [a-z0-9]{1,8} in the run's key and its blueprint copy (bp/main-<tag>-<content hash>.litematic): runs of other blueprints with the same BOTS
#                 may go side by side without overwriting each other's file; unset = as before
#   JUDGE=1       (default) build_t.js's server judge: every cell of the box before and after the build, asked of the server (boxes it finds all air in one command; more than 900,000 cells left:
#                 whole sample columns, their share in judged_share=; JUDGE_MAX_CELLS in BENCH_ENV changes it), and after it every container the blueprint fills (slot, item, count, custom
#                 name; above CONTENTS_JUDGE_S=60 wall seconds a fixed choice of containers, their share in containers_share=); JUDGE=cells: the cells only (RESULT judged=cells);
#                 JUDGE=0: no judge, hence no rate (valid=no why=not_judged)
#   BENCH_MODE=supply  (default) the normal build, trips to the chests included | place: materials are not what is measured: the flat site is checked clear and the host gets BUILD_KIT=given (read
#                 by the sweep builder only, the default). The two are never compared with each other (msbench-set.sh --compare refuses). Goes to the PC inside BENCH_ENV
#   MS_TOOL_VOL=300650 the
#                 non-air cells of the blueprint for the kit's tools (TOOL_VOL; the main storage's count by default; ignored with REGION)
#   NODE_HEAP=    MB of node heap for build_t.js (NODE_OPTIONS=--max-old-space-size in the test container; node's default is about 2 GB, which a blueprint of about 280k cells or the
#                 whole main storage runs out of before its first progress line: bp-survey harness_error, bp-sizes whole12); raise CI_MEM with it; unset = node's default, as before
#   MS_SEED=      (TASK-099) a NATURAL world instead of the superflat one: the seed of a world in $AIP_DATA/sim/worlds/<seed> (level.dat + meta.json; the Rust server
#                 generates its terrain), e.g. MS_SEED=1910909542698516191 (build_t's CI world); the site is drawn as build_t.js draws it on natural terrain (dry land,
#                 seeded draws, the same site run to run); no FLAT=1. Unset = the superflat world 88088, as before. Part of the run's key (-n<4 hex>).
#                 Five seeds with different ground: scripts/sim/natural-seeds.txt; a world from its seed alone: scripts/sim/natural-world.py <seed>
#   MS_START_SEED=n  (TASK-20261216-101, flat site only) another sample of the same build: the world (random) seed of the simulated server is one of its own, its Level.random is moved on,
#                 and the crew starts on other cells beside the chests in another order (scripts/t26/build_t.js START_SEED; scripts/eval/run.sh, docs/implemented/EVALUATION-v1.md). Unset = as before
#   BENCH_ENV=MS_OWN_SRC=1   the bench's clone is this tree's own ($AIP_DATA/simci/repo-eval-<tree>; unused ones go after 7 days; MS_SRC wins). The shared clone repo-msbench can be checked out by
#                 the next bench while a run that is starting still loads its code from it, so that the run executes another tree: scripts/eval/run.sh sets this
#   BENCH_ENV="A=b C=d"   more NAME=value settings for build_t.js (e.g. SIM_FAST=1; PROGRESS_MS=15000 samples the progress lines more often)
# Output: TWO lines. First the numbers:
#   MSBENCH bots=N game_min=M placed=P right=R rate=<cells the server confirms per bot-minute | none> trip_s=.. idle_s=.. walk_s=.. climb_s=.. place_s=.. wall_s=.. speed=<game min per wall min> state=..
#       steady=<blocks per bot-minute after the first placement> startup_s=<game s to the first placement, to the sample> temps_per_block=<temporaries placed / placed>   (appended: the start-up is the read and the survey, not builder speed)
#       right_server=<non-air cells right at the end> wrong_server=<the others> right_start=<right before the first block> judged_share=<of the non-air cells> valid=yes|no [why=<reason>] mode=supply|place
#       end=<end state> [end_why=<cause>] (after mode=; see below)   (valid=no: rate=none steady=none, exit 5, 6 or 7. right= and placed= are the builder's own numbers)
#       sweep_cells=<cells the strokes build> rest_cells=<the others> run_share=<of the crew's time since the strokes began: running them> longest_stall_s=<game s: the longest time without a new cell between
#       the first one and the end of the strokes; scripts/sim/stall_report.py says what the crew did> given_up=<strokes given up> given_up_by=<class:n,... (noItem, noWay, blocked, fell, plan, closed) | none>   (the sweep builder only, no BUILD_SWEEP=0; the builder's own count)
#       projected_min=<game minutes at which the build would be done at the steady rate since its first placement, `none` before one> [ckpt=<run id>]   (states: time_up (the game minutes are up: it says
#       nothing of the build; `done` in runs before TASK-20261216-101), finished, incomplete, capped, ended, stalled, below)
# then the verdict, ALWAYS the last line (scripts/t26/validity.js result; build_t.js prints it, this script overrides its validity with its own reason):
#   RESULT validity=VALID|INVALID:<reason> progress=complete|incomplete|timeout|stalled|below|crashed correct=yes|no|unjudged wrong=<n> unbuilt=<n> misplaced=<n> extra=<n>
#          containers_wrong=<a>/<b> judged=cells+contents|cells|none end=<end state> [end_why=<cause>]        (unbuilt: still what was there before; extra: should be empty; unbuilt + misplaced + extra = wrong)
# taken from the run's last [progress] line (build_t.js prints one when the time is up: MSBENCH=1). *_s are bot-seconds summed over the crew (walk = level + downhill, climb = uphill).
# Runs with different BOTS or REGION may go side by side (own lock, CI home, run id); a second run with the same BOTS and REGION exits 75. (They share one clone and one tree: do not edit the tree
# between their starts; the clone is prepared by one run at a time.)
# The END STATE (TASK-20261218-102, docs/proposed/sim-real/unit-102-limits.md; scripts/t26/validity.js endOf), `end=` in both lines, a closed set: finished (the job ended by itself) | time_up (GAME_MIN
# reached) | stalled (no progress for STALL_MIN, or the job gave up) | invalid (a disturbance, no judge: why=) | crashed (a crash, out of memory, no progress or result line) | hung (the wall cap).
# Only finished and time_up are measurements; every other end names its cause (end_why= or why=) on stderr too.
# Exit, agreeing with the RESULT line: 0 = VALID, complete and correct | 3 = VALID measurement, finished or time up, the build is not complete or not correct (a speed measurement over GAME_MIN
# ends so: its callers accept 0 and 3) | 4 = stalled | 5 = INVALID: no measurement (a disturbance, no judge; why= names it) | 6 = crashed (a crash, out of memory) | 7 = hung (the wall cap)
# | 1 = the run did not start (build failure) | 2 = bad setup | 75 = a run with this BOTS and REGION is going.
set -uo pipefail
# the whole script is one function, called last: bash reads a script while it runs, so an edit of this file during a run (a second checkout, a new snapshot) cannot break a run that is going
main() {
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
# MSBENCH_ON=auto (default) | pc | vps: auto = spread over the VPS and the owner's PC by free capacity (owner 2026-12-14; scripts/pc/host.sh: slot tables, the larger free share, a wait only when both are full); prints `[host] pc|vps (free: ...)`; pc|vps pin a host; msbench-pc.sh sets vps on the PC side
# BENCH_MODE travels inside BENCH_ENV (msbench-pc.sh passes that on); read here on both hosts
BENCH_ENV=${BENCH_ENV:-}; case " $BENCH_ENV " in *" BENCH_MODE="*) ;; *) BENCH_ENV="$BENCH_ENV BENCH_MODE=${BENCH_MODE:-supply}"; BENCH_ENV=${BENCH_ENV# } ;; esac
BENCH_MODE=$(sed -n 's/.* BENCH_MODE=\([^ ]*\) .*/\1/p' <<< " $BENCH_ENV "); 
# the sweep builder's switches travel the same way
for k in BUILD_SWEEP BUILD_KIT; do case " $BENCH_ENV " in *" $k="*) ;; *) [ -z "${!k:-}" ] || BENCH_ENV="$BENCH_ENV $k=${!k}" ;; esac; done; export BENCH_ENV BENCH_MODE
# the start seed travels in BENCH_ENV too (the PC side reads it from there)
[[ ${MS_START_SEED:-} =~ ^([0-9]{1,9})?$ ]] || { echo "msbench: MS_START_SEED must be a number (at most 9 digits)" >&2; exit 2; }
[ -z "${MS_START_SEED:-}" ] || case " $BENCH_ENV " in *" START_SEED="*) ;; *) BENCH_ENV="$BENCH_ENV START_SEED=$MS_START_SEED" ;; esac
START_SEED=$(sed -n 's/.* START_SEED=\([^ ]*\) .*/\1/p' <<< " $BENCH_ENV ")
[[ $START_SEED =~ ^([0-9]{1,9})?$ ]] && { [ -z "$START_SEED" ] || [ -z "${MS_SEED:-}" ]; } || { echo "msbench: MS_START_SEED is for the flat site (no MS_SEED), a number" >&2; exit 2; }
SWEEP=$(sed -n 's/.* BUILD_SWEEP=\([^ ]*\) .*/\1/p' <<< " $BENCH_ENV "); KITV=$(sed -n 's/.* BUILD_KIT=\([^ ]*\) .*/\1/p' <<< " $BENCH_ENV ")
[[ $SWEEP =~ ^[01]?$ && $KITV =~ ^(boxes|given)?$ ]] || { echo "msbench: BUILD_SWEEP must be 0 or 1, BUILD_KIT boxes or given" >&2; exit 2; }
[ "$BENCH_MODE" = place ] && [ "$KITV" = boxes ] && { echo "msbench: BENCH_MODE=place gives the kit: no BUILD_KIT=boxes" >&2; exit 2; }
[ "$SWEEP" = 1 ] && [ -n "${MS_PLAN:-}" ] && { echo "msbench: MS_PLAN or BUILD_SWEEP=1, not both" >&2; exit 2; }
if [ -n "${BUILD_SWEEP_PLAN:-}" ]; then
  [ "$SWEEP" != 0 ] && [ -f "$BUILD_SWEEP_PLAN" ] || { echo "msbench: BUILD_SWEEP_PLAN needs the sweep builder (no BUILD_SWEEP=0) and a file" >&2; exit 2; }
  [ "${MSBENCH_ON:-auto}" = pc ] && { echo "msbench: BUILD_SWEEP_PLAN is a file of this host: no MSBENCH_ON=pc" >&2; exit 2; }; MSBENCH_ON=vps
fi
[[ $BENCH_MODE =~ ^(place|supply)$ ]] || { echo "msbench: BENCH_MODE must be place or supply" >&2; exit 2; }
[ "$BENCH_MODE" = place ] && [ -n "${MS_SEED:-}" ] && { echo "msbench: BENCH_MODE=place needs the flat clear site: no MS_SEED" >&2; exit 2; }
. "$HERE/scripts/pc/host.sh"; HEAVY_CLASS=bench; HEAVY_THREADS=${CI_CPUS:-2}; HEAVY_MEM_GB=$(( 4 + ${BOTS:-12} / 4 + 1 )); pc_pick "${MSBENCH_ON:-auto}" || exit 2; [ "$PICK" = pc ] && exec "$HERE/scripts/sim/msbench-pc.sh" "$@"     # the same bench on the owner's PC (see docs/proposed/sim-real/unit-msbench.md)
. "$HERE/scripts/env.sh"    # AIP_DATA: the VPS's /mnt/data/forgeaip-play, the PC's /root/aip/data
[ -n "${MS_LITEMATIC:-}" ] || { echo "msbench: MS_LITEMATIC is not set: it must be the host path of the owner's main storage .litematic (kept out of the repository, which is public)" >&2; exit 2; }
[ -f "$MS_LITEMATIC" ] || { echo "msbench: MS_LITEMATIC=$MS_LITEMATIC is not a file" >&2; exit 2; }
BOTS=${BOTS:-12}; GAME_MIN=${GAME_MIN:-120}; REGION=${REGION:-}; CAP=${CAP:-90}; BENCH_ENV=${BENCH_ENV:-}
[[ $BOTS =~ ^[0-9]{1,2}$ && $BOTS -ge 1 && $BOTS -le 64 ]] || { echo "msbench: BOTS must be 1..64" >&2; exit 2; }
[[ $GAME_MIN =~ ^[0-9]{1,4}$ && $GAME_MIN -ge 1 && $CAP =~ ^[0-9]{1,4}$ && $CAP -ge 1 ]] || { echo "msbench: bad GAME_MIN or CAP" >&2; exit 2; }
[[ $REGION =~ ^([0-9]+(,[0-9]+){5})?$ ]] || { echo "msbench: REGION must be x0,y0,z0,x1,y1,z1" >&2; exit 2; }
MS_TAG=${MS_TAG:-}; JUDGE=${JUDGE:-1}; MS_TOOL_VOL=${MS_TOOL_VOL:-300650}
[[ $MS_TAG =~ ^[a-z0-9]{0,8}$ && $JUDGE =~ ^([01]|cells)$ && $MS_TOOL_VOL =~ ^[0-9]{1,8}$ ]] || { echo "msbench: bad MS_TAG, JUDGE or MS_TOOL_VOL" >&2; exit 2; }
for a in $BENCH_ENV; do [[ $a =~ ^[A-Z][A-Z0-9_]{0,40}=[A-Za-z0-9._/,:-]{0,100}$ ]] || { echo "msbench: bad BENCH_ENV entry $a" >&2; exit 2; }; done
MS_SEED=${MS_SEED:-}; [[ $MS_SEED =~ ^(-?[0-9]{1,20})?$ ]] || { echo "msbench: MS_SEED must be a world seed" >&2; exit 2; }
OUTROOT=$AIP_DATA/t26/out; BENCH=$OUTROOT/msbench; SEED=${MS_SEED:-88088}; FLATW=$AIP_DATA/sim/worlds/$SEED
[ -z "$START_SEED" ] || SEED=$(( 88088000000000 + START_SEED ))          # (the flat world's level.dat stays FLATW's: the seed the server takes is the plan line's, SIM_SEED)
[ -f "$FLATW/level.dat" ] || { echo "msbench: no level.dat at $FLATW (the superflat build_ci world of scripts/ci/plan.txt, or MS_SEED's world)" >&2; exit 2; }
  KEY=b$BOTS${REGION:+-r$(printf %s "$REGION" | md5sum | cut -c1-4)}$([ "$SWEEP" != 0 ] && [ -z "${MS_PLAN:-}" ] && echo -s)${MS_PLAN:+-p}${MS_TAG:+-$MS_TAG}${MS_SEED:+-n$(printf %s "$MS_SEED" | md5sum | cut -c1-4)}          # one run per (BOTS, REGION, line or old) at a time
  mkdir -p "$BENCH/bp" "$BENCH/worlds/$SEED/region" "$BENCH/ci-$KEY"
  exec 7>"$BENCH/msbench-$KEY.lock"; flock -n 7 || { echo "msbench: a bench run with BOTS=$BOTS REGION=${REGION:-whole} is going" >&2; exit 75; }   # runs with different BOTS may go side by side (one tree: do not edit it meanwhile)

# the blueprint, the superflat world (level.dat of the CI's flat world, no region files: the Rust server generates the flat chunks as they are needed)
# keyed by its tag and content (TASK-098): runs of other blueprints on the same host (the PC is shared) no longer overwrite this run's copy
BPF=main${MS_TAG:+-$MS_TAG}-$(sha256sum "$MS_LITEMATIC" | cut -c1-12).litematic
cmp -s "$MS_LITEMATIC" "$BENCH/bp/$BPF" || cp "$MS_LITEMATIC" "$BENCH/bp/$BPF" || exit 2
cp "$FLATW/level.dat" "$BENCH/worlds/$SEED/level.dat"
if [ -n "$MS_SEED" ]; then cp "$FLATW/meta.json" "$BENCH/worlds/$SEED/meta.json" || exit 2
else printf '{"seed": %s, "spawn": [0, -60, 0], "r": 16, "version": "1.21.1", "made": "msbench"}\n' "$SEED" > "$BENCH/worlds/$SEED/meta.json"; fi

# the tree under test: a snapshot commit of the working tree (tracked + untracked, not ignored) in a private ref, fetched into the bench's clone (ci.sh builds and runs THAT, as for any REF)
COMMON=$(git -C "$HERE" rev-parse --path-format=absolute --git-common-dir) || exit 2
TAG=$(printf '%s' "$HERE" | md5sum | cut -c1-8); TMPIDX=$(mktemp -u "$BENCH/idx.XXXXXX")
GIT_INDEX_FILE=$TMPIDX git -C "$HERE" read-tree HEAD && GIT_INDEX_FILE=$TMPIDX git -C "$HERE" add -A && TREE=$(GIT_INDEX_FILE=$TMPIDX git -C "$HERE" write-tree) || { rm -f "$TMPIDX"; exit 2; }
rm -f "$TMPIDX"
if [ "$TREE" = "$(git -C "$HERE" rev-parse 'HEAD^{tree}')" ]; then SNAP=$(git -C "$HERE" rev-parse HEAD); else SNAP=$(git -C "$HERE" commit-tree "$TREE" -p HEAD -m "msbench snapshot of the working tree") || exit 2; fi
git -C "$HERE" update-ref "refs/msbench/$TAG" "$SNAP" || exit 2
export GIT_LFS_SKIP_SMUDGE=1; SRC=${MS_SRC:-$AIP_DATA/simci/repo-msbench}
if [ -z "${MS_SRC:-}" ]; then case " $BENCH_ENV " in *" MS_OWN_SRC=1 "*)          # this tree's own clone: nobody else's tree is ever checked out under a run
  SRC=$AIP_DATA/simci/repo-eval-${TREE:0:12}; mkdir -p "$SRC"; touch "$SRC"
  find "$AIP_DATA/simci" -mindepth 1 -maxdepth 1 -type d -name 'repo-eval-*' -mtime +7 -exec rm -rf {} + 2>/dev/null ;; esac; fi
# the bench's clone is shared by runs with different BOTS: one run at a time prepares it (ci.sh fetches, checks out and builds in it, up to its "simulated CI run" line), then the next one may
exec 6>"$BENCH/src.lock"; flock 6
[ -d "$SRC/.git" ] || git clone -q --no-checkout "$COMMON" "$SRC" || exit 2
git -C "$SRC" remote set-url origin "$COMMON" || exit 2   # (ci.sh fetches origin: a clone made before the checkout moved, e.g. the rename to ALUMINUM, points nowhere)
git -C "$SRC" fetch -q "$COMMON" "+refs/msbench/$TAG:refs/msb/snap" || exit 2
SHORT=$(git -C "$SRC" rev-parse --short=8 refs/msb/snap)

# build_t.js arguments: the real run's (RESTART.cmd: FLAT=1 JUDGE=0 TOURS=0 TEMP_BLOCK=packed_mud AIPBOT_VIEW_DISTANCE=32 TOOL_VOL=<non-air cells>) (the bench leaves TOURS at its default, on: the builder as shipped), a time limit in game minutes, no wrap-up
# the checkpoint of this run (CKPT, RESUME; docs/proposed/sim-real/unit-msbench.md "Early stop, checkpoint and resume"): the server reads its world from WSRC (the flat world, or the
# resumed checkpoint's) and saves into the run's own copy, the host keeps its data dir there; game minutes only (no wall clock on the simulated path)
find "$BENCH/ckpt" -mindepth 1 -maxdepth 1 -type d -mtime +"${CKPT_KEEP_DAYS:-7}" -exec rm -rf {} + 2>/dev/null   # checkpoints older than CKPT_KEEP_DAYS (7) go (a world copy each; disk)
RID=$(date +%m%d-%H%M%S)-$KEY; CK=$BENCH/ckpt/$RID; WSRC=$BENCH/worlds; LIMIT=$GAME_MIN; CKARGS=
EARLY=${EARLY:-1}; for v in EARLY STALL_MIN WARM_MIN MARGIN GOAL_MIN CKPT_MIN; do [[ ${!v:-0} =~ ^[0-9]{1,4}(\.[0-9]{1,3})?$ ]] || { echo "msbench: bad $v" >&2; exit 2; }; done
CKARGS="EARLY=$EARLY${STALL_MIN:+ STALL_MIN=$STALL_MIN}${WARM_MIN:+ WARM_MIN=$WARM_MIN}${MARGIN:+ MARGIN=$MARGIN}${GOAL_MIN:+ GOAL_MIN=$GOAL_MIN}${CKPT_MIN:+ CKPT_MIN=$CKPT_MIN}"
if [ -n "${RESUME:-}" ]; then
  [[ $RESUME =~ ^[0-9]{4}-[0-9]{6}-[a-z0-9-]+$ ]] && [ -f "$BENCH/ckpt/$RESUME/harness.json" ] && [ -f "$BENCH/ckpt/$RESUME/worlds/$SEED/meta.json" ] || { echo "msbench: RESUME=$RESUME: no checkpoint $BENCH/ckpt/$RESUME/harness.json" >&2; exit 2; }
  [ "${RESUME#*-*-}" = "$KEY" ] || { echo "msbench: RESUME=$RESUME was a run of ${RESUME#*-*-}, this one is $KEY (BOTS and REGION must be the checkpoint's)" >&2; exit 2; }
  PREV=$(python3 -I -c 'import json,sys; print(int(json.load(open(sys.argv[1]))["gameMs"]))' "$BENCH/ckpt/$RESUME/harness.json") || exit 2
  LIMIT=$(python3 -I -c 'import sys; print(round(int(sys.argv[1]) - int(sys.argv[2]) / 60000, 2))' "$GAME_MIN" "$PREV")
  python3 -I -c 'import sys; sys.exit(0 if float(sys.argv[1]) > 0 else 1)' "$LIMIT" || { echo "msbench: RESUME=$RESUME is at $((PREV / 60000)) game minutes already: GAME_MIN=$GAME_MIN is the total" >&2; exit 2; }
  WSRC=$BENCH/ckpt/$RESUME/worlds
  mkdir -p "$CK" && cp -a "$BENCH/ckpt/$RESUME/worlds" "$CK/worlds" && cp -a "$BENCH/ckpt/$RESUME/data" "$CK/data" || exit 2
  [ -f "$BENCH/ckpt/$RESUME/state.json" ] && cp "$BENCH/ckpt/$RESUME/state.json" "$CK/data/state.json"      # the host's state at the checkpoint, not at its later stop
  CKARGS="$CKARGS RESUME_FROM=/out/msbench/ckpt/$RESUME AIPBOT_RESTORE=1"
  echo "msbench: resuming $RESUME at $((PREV / 60000)) game minutes: $LIMIT more" >&2
elif [ "${CKPT:-1}" != 0 ]; then
  mkdir -p "$CK/worlds/$SEED" "$CK/data" && cp "$BENCH/worlds/$SEED/level.dat" "$BENCH/worlds/$SEED/meta.json" "$CK/worlds/$SEED/" || exit 2
fi
if [ -n "${RESUME:-}" ] || [ "${CKPT:-1}" != 0 ]; then CKARGS="$CKARGS CKPT=/out/msbench/ckpt/$RID SIM_SAVE=/out/msbench/ckpt/$RID/worlds/$SEED AIPBOT_DATA=/out/msbench/ckpt/$RID/data"; else RID=; fi
if [ -n "$MS_SEED" ]; then TERRAIN="SEED_SITE=1"; else TERRAIN="FLAT=1"; fi
ARGS="LITEMATIC=/out/msbench/bp/$BPF $TERRAIN JUDGE=$JUDGE TEMP_BLOCK=packed_mud AIPBOT_VIEW_DISTANCE=32 SIM_VIEW=${MS_VIEW:-32} BOTS=$BOTS LIMIT_MIN=$LIMIT WRAP_MIN=0 MSBENCH=1 BUDGET_WALL_X=20 PROGRESS_MS=30000 $CKARGS $BENCH_ENV"
[ "$BENCH_MODE" = place ] && [ -z "$KITV" ] && ARGS="$ARGS BUILD_KIT=given"
if [ -n "${BUILD_SWEEP_PLAN:-}" ]; then
  mkdir -p "$BENCH/plans"; PF=sweep-$(md5sum < "$BUILD_SWEEP_PLAN" | cut -c1-8).txt; cp "$BUILD_SWEEP_PLAN" "$BENCH/plans/$PF" || exit 2; ARGS="$ARGS BUILD_SWEEP_PLAN=/out/msbench/plans/$PF"
fi
if [ -n "$REGION" ]; then ARGS="$ARGS REGION=$REGION"; else ARGS="$ARGS TOOL_VOL=$MS_TOOL_VOL"; fi
if [ -n "${NODE_HEAP:-}" ]; then [[ $NODE_HEAP =~ ^[1-9][0-9]{2,5}$ ]] || { echo "msbench: NODE_HEAP=$NODE_HEAP is not a heap size in MB" >&2; exit 2; }; ARGS="$ARGS NODE_OPTIONS=--max-old-space-size=$NODE_HEAP"; fi
case "${MS_PLAN:-}" in '') ;; auto) ARGS="$ARGS BUILD_PLAN=auto" ;;
  *) [ -f "$MS_PLAN" ] || { echo "msbench: MS_PLAN=$MS_PLAN is not a file" >&2; exit 2; }; mkdir -p "$BENCH/plans"; PF=plan-$(md5sum < "$MS_PLAN" | cut -c1-8).txt
     cp "$MS_PLAN" "$BENCH/plans/$PF" || exit 2; ARGS="$ARGS BUILD_PLAN=/out/msbench/plans/$PF" ;; esac
PLAN=$BENCH/plan-$SHORT-$KEY.txt; echo "msbench build_t.js $SEED $CAP $ARGS" > "$PLAN"
# cpus: 2, 3 from 24 bots (host loop + server tick + gen pool; more gave nothing in unit-fast-gen, and outputs never depend on it); memory 4g + 0.25g per bot (scripts/t26/limits.sh sizes the standing worlds)
export CI_CPUS=${CI_CPUS:-$(( BOTS >= 24 ? 3 : 2 ))}; export CI_MEM=${CI_MEM:-$(( 4 + (BOTS + 3) / 4 ))g}
RUNLOG=$BENCH/run-$SHORT-$KEY-$(date +%H%M%S).log
echo "msbench: $SHORT bots=$BOTS game_min=$GAME_MIN region=${REGION:-whole} cap=${CAP}m cpus=$CI_CPUS mem=$CI_MEM" >&2
CI_SRC=$SRC REF=refs/msb/snap LABEL=msb${KEY//[^a-z0-9-]/} JOBS=1 PLAN=$PLAN SIM_WORLDS=$WSRC CI_HOME=$BENCH/ci-$KEY WHY=manual "$HERE/scripts/sim/ci.sh" > "$RUNLOG" 2>&1 6>&- &
CIPID=$!
until grep -q '^simulated CI run' "$RUNLOG" 2>/dev/null || ! kill -0 "$CIPID" 2>/dev/null; do sleep 2; done
exec 6>&-          # the clone is prepared (or the run failed): the next bench run may prepare it
wait "$CIPID"; CIRC=$?
[ "$CIRC" = 75 ] && { echo "msbench: the bench's CI home is locked" >&2; exit 75; }
ID=$(sed -n 's/^simulated CI run \([^:]*\):.*/\1/p' "$RUNLOG" | head -1)
LOG=$OUTROOT/simci-$ID/msbench-fixed.log
[ -n "$ID" ] && [ -f "$LOG" ] || { echo "msbench: the run did not start (ci.sh exit $CIRC; $RUNLOG)" >&2; tail -5 "$RUNLOG" >&2; exit 1; }
WALL=$(awk '$1=="ran" && $2=="msbench" {print $5}' "$OUTROOT/simci-$ID/tests.txt" | tail -1); TRC=$(awk '$1=="ran" && $2=="msbench" {print $6}' "$OUTROOT/simci-$ID/tests.txt" | tail -1)
echo "msbench: log $LOG (wall ${WALL:-?} s, test exit ${TRC:-?})" >&2

python3 -I - "$LOG" "$BOTS" "$GAME_MIN" "${WALL:-0}" "${TRC:-1}" "$RID" "$BENCH_MODE" <<'PY'
import json, re, sys
log, bots, game_min, wall, trc, rid, mode = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5]), sys.argv[6], sys.argv[7]
text = open(log, errors='replace').read()
crash = re.search(r"^\[work\] error.*|panicked at.*|bot host exited.*|^\[build_t\] .*no dry site.*", text, re.M)
lines = [l for l in text.splitlines() if l.startswith('[progress ')]
def js(l, key):
    i = l.find(' ' + key + ' ')
    return json.JSONDecoder().raw_decode(l[i + len(key) + 2:])[0] if i >= 0 else {}
# does the run count (scripts/t26/validity.js)? The verdict and the rate are build_t.js's ([validity], [bench]: server cells); what ended the run before its verdict is read here
tok = lambda s: re.sub(r'[^\w.:/()+-]', '', re.sub(r'\s+', '_', s.strip()))[:100]
inv = re.findall(r'^\[validity\] INVALID (.*?) bot=(\S+) at=(\S+)$', text, re.M)
bm = re.findall(r'^\[bench\] (\{.*\})$', text, re.M); bench = json.loads(bm[-1]) if bm else {}
def why_not(capped):
    if re.search(r'OOMErrorHandler|heap out of memory', text) or (trc == 137 and not capped): return 'out_of_memory'
    if capped: return 'wall_cap'
    if inv: return tok(inv[0][0]) + (f':{inv[0][1]}' if inv[0][1] != '-' else '') + (f'@{inv[0][2]}min' if inv[0][2] != '-' else '')
    if crash and not bench.get('valid'): return 'crash:' + tok(crash.group(0))
    if not lines: return 'no_progress_line'
    if not re.search(r'^\[validity\] VALID$', text, re.M): return 'no_verdict'
    if bench.get('valid'): return None
    return bench.get('why') or 'no_bench_line'
# the run's end state (TASK-20261218-102; validity.js endOf: the same closed set, the same codes): hung (the wall cap) > crashed (a crash, out of memory, no line) > invalid > stalled > finished, time_up
END_CODE = {'stalled': 4, 'invalid': 5, 'crashed': 6, 'hung': 7}
def end_of(why, capped, res):
    if capped or why == 'wall_cap': return 'hung', 'wall_cap'
    if why == 'out_of_memory' or (why or '').startswith('crash:') or why in ('no_progress_line', 'no_result_line', 'no_verdict'): return 'crashed', why
    if why: return 'invalid', None
    e = re.search(r' end=(\w+)(?: end_why=(\S+))?', ' ' + (res or ''))
    return (e.group(1), e.group(2)) if e else ('crashed', 'no_end_state')          # (a build_t.js without end=: an older tree; no silent pass)
def with_end(line, end, ewhy):
    line = re.sub(r' end=\S+(?: end_why=\S+)?', '', line)
    return re.sub(r'( judged=\S+)', lambda m: m.group(1) + f' end={end}' + (f' end_why={ewhy}' if ewhy else ''), line, count=1)
def result_line(res, why, end, ewhy):
    if res is None:
        return with_end(f'RESULT validity=INVALID:{why} progress=crashed correct=unjudged wrong=- unbuilt=- misplaced=- extra=- containers_wrong=-/- judged=none', end, ewhy)
    return with_end('RESULT ' + (re.sub(r'^validity=\S+', lambda _: 'validity=INVALID:' + why, res) if why else res), end, ewhy)
if not lines:
    capped0 = trc in (124, 137) and wall >= 60
    why = why_not(capped0); end, ewhy = end_of(why, capped0 and why == 'wall_cap', None)
    print(f"MSBENCH bots={bots} game_min=0.0 placed=0 right=0 rate=none steady=none wall_s={wall} state=crashed valid=no why={why} mode={mode} end={end}" + (f" end_why={ewhy}" if ewhy else ''))
    print(result_line(None, why, end, ewhy))
    print('msbench: no [progress] line in the log' + (f' ({crash.group(0)[:160]})' if crash else ''), file=sys.stderr); sys.exit(END_CODE.get(end, 5))
l = lines[-1]
m = re.search(r' right (\d+)/(\d+) ', l); right = int(m.group(1)) if m else 0
gm = re.search(r' gameMs (\d+)', l); gms = int(gm.group(1)) if gm else 0
st, tm = js(l, 'stats'), js(l, 'time')
placed = int(st.get('placed', 0)); gmin = gms / 60000.0 if gms else 0.0
final = gms >= game_min * 60000 - 4000
ts = re.search(r'^\[build_(?:t|ci)[^\]]*\] (?:PASS|FAIL) \S+ .*?"state":"(\w+)"', text, re.M)
tstate = ts.group(1) if ts else 'none'
finished = tstate in ('finished', 'incomplete')
# start-up and steady state (the whole-run rate averages the survey and the supply read, with no placement, into the builder's speed): the samples are
# [progress] lines (PROGRESS_MS apart, some printed twice); the first with placed > 0 ends the start-up, the steady rate counts what was placed after it
samples = sorted({int(g.group(1)): int(js(x, 'stats').get('placed', 0)) for x in lines for g in [re.search(r' gameMs (\d+)', x)] if g}.items())
first = next(((t, n) for t, n in samples if n > 0), None)
# a resumed run (RESUME): its log starts at the checkpoint's game ms; the build's first placement and the game ms done before come from the [resume] line
rs = re.search(r'^\[resume\] .* game_ms=(\d+) first_ms=(-?\d+) first_placed=(\d+)', text, re.M)
g0 = int(rs.group(1)) if rs else 0
if rs and int(rs.group(2)) >= 0: first = (int(rs.group(2)), int(rs.group(3)))
startup_s = first[0] / 1000.0 if first else gms / 1000.0
temps_pb = int(js(l, 'temps').get('placed', 0)) / placed if placed else 0.0
capped = trc in (124, 137) and not final
em = re.search(r'^\[early\] state=(\w+)', text, re.M); early = em.group(1) if em else None          # build_t.js EARLY: stalled | below
why = why_not(capped)
# build_t.js's RESULT line (its last; the wall cap, a kill or out of memory leave none). A run it calls INVALID is no measurement here either, nor is one that ended without it.
found = re.findall(r'^RESULT (validity=\S+ .*)$', text, re.M); res = found[-1] if found else None
if why is None:
    iv = re.match(r'validity=INVALID:(\S+)', res or '')
    why = 'no_result_line' if res is None else iv.group(1) if iv else None
end, ewhy = end_of(why, capped, res)
num = lambda k: f"{bench[k]:.2f}" if why is None and bench.get(k) is not None else 'none'
pm = re.search(r' projected ([\d.]+)$', l); projected = pm.group(1) if pm else 'none'
line = (f"MSBENCH bots={bots} game_min={gmin:.1f} placed={placed} right={right} rate={num('rate')} trip_s={tm.get('trip', 0):.0f} idle_s={tm.get('idle', 0):.0f} "
        f"walk_s={tm.get('walk', 0) + tm.get('walk_down', 0):.0f} climb_s={tm.get('walk_up', 0):.0f} place_s={tm.get('place', 0):.0f} wall_s={wall} "
        f"speed={((gms - g0) / 60000.0 / (wall / 60.0)) if wall else 0:.2f} state={'capped' if capped else 'time_up' if final else tstate if finished else early if early else 'ended'} "
        f"steady={num('steady')} startup_s={startup_s:.0f} temps_per_block={temps_pb:.2f} projected_min={projected}" + (f" ckpt={rid}" if rid else ""))
cell = lambda k: '-' if bench.get(k) is None else bench[k]
line += (f" right_server={cell('right_server')} wrong_server={cell('wrong_server')} right_start={cell('right_start')} judged_share={bench.get('judged_share', 0):.3f} "
         f"valid={'no why=' + why if why else 'yes'} mode={mode} end={end}" + (f" end_why={ewhy}" if ewhy else ''))
# (TASK-099) the movement metric (rust/aipbot/src/build/mover/track.rs): wasted share = 1 - straight / path, path/straight of the reached walks, stopped share, back-and-forth
mv = lambda k: float(st.get('mv' + k, 0))
if mv('Goals'):
    line += (f" mv_goals={mv('Goals'):.0f} mv_abandoned={mv('Abandoned'):.0f} mv_waste={1 - mv('Straight') / mv('Path') if mv('Path') else 0:.3f} "
             f"mv_ratio={mv('PathOk') / mv('Straight') if mv('Straight') else 0:.2f} mv_stopped={mv('Stopped') / mv('Ticks') if mv('Ticks') else 0:.3f} "
             f"mv_revisit={mv('Revisits') / mv('Cells') if mv('Cells') else 0:.3f} mv_reversal={mv('Reversals') / mv('Cells') if mv('Cells') else 0:.3f} "
             f"mv_replans={mv('Replans') / mv('Goals'):.2f} mv_plan_ticks={mv('PlanTicks'):.0f} mv_noplan={mv('NoPlan'):.0f} "
             f"mv_in_walks={(mv('Ticks') + mv('PlanTicks')) / (bots * gmin * 1200) if bots and gmin else 0:.3f} "
             f"mv_breaks={','.join(k[7:] + ':' + str(int(v)) for k, v in sorted(st.items()) if k.startswith('mvBreak') and v) or 'none'}")
if 'lineTemps' in st: line += f" temps={int(st.get('lineTemps', 0))} skipped={int(st.get('lineNoWay', 0)) + int(st.get('lineNoStock', 0))}"   # the line executor (MS_PLAN): temporary blocks set, steps skipped
if 'sweepCells' in st:   # the sweep builder (the default; BUILD_SWEEP=0 = off): the run's share of the crew's time since the strokes began
    sw = {k: float(tm.get('sweep' + k, 0)) for k in ('Run', 'Wait', 'Fetch', 'Refill', 'Between', 'Rest')}
    line += f" sweep_cells={int(st['sweepCells'])} rest_cells={int(st.get('restCells', 0))} run_share={sw['Run'] / sum(sw.values()) if sum(sw.values()) else 0:.3f} longest_stall_s={int(st.get('longestStallS', 0))}"
    gu = st.get('sweepGivenUp') if isinstance(st.get('sweepGivenUp'), dict) else {}          # (R6, TASK-20261218-102) strokes given up, by class: the report showed n/a for them
    line += f" given_up={sum(int(v) for v in gu.values())} given_up_by={','.join(f'{k}:{int(v)}' for k, v in sorted(gu.items()) if v) or 'none'}"
print(line)
last = result_line(res, why, end, ewhy); print(last)
if end not in ('finished', 'time_up'): print(f'msbench: the run ended {end}' + (f' ({ewhy})' if ewhy else f' ({why})' if why else ''), file=sys.stderr)
sys.exit(END_CODE[end] if end in END_CODE else 0 if ' progress=complete correct=yes ' in last and ' own_deaths=' not in last else 3)
PY
}
main "$@"
