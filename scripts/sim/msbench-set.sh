#!/usr/bin/env bash
# scripts/sim/msbench-set.sh   the COMPARISON TARGETS of the builder: scripts/sim/msbench.sh over six fixed regions of the owner's main storage x several crew sizes, one TSV, an A/B table
# (TASK-20261212-097, docs/proposed/sim-real/unit-msbench.md, "Comparison targets"). The runs go to the VPS or the owner's PC by free capacity (MSBENCH_ON=auto: scripts/pc/host.sh; pc|vps pin a host; scripts/sim/msbench-pc.sh: ships the tree and the blueprint,
# builds and runs there at nice 10, brings the MSBENCH line and the log back); this VPS is overloaded and starts none.
#   scripts/sim/msbench-set.sh LABEL                  run the set (runs that already have a line in the label's folder are skipped; FORCE=1 runs them again)
#   scripts/sim/msbench-set.sh --compare A B          the A/B table of two labels: per (region, bots) rate, steady, startup, temps per block, B/A ratios, geometric means
#                                                     exit 3 = refused: a run of either label is INVALID or has no validity verdict, or the modes (supply / place) differ
#   scripts/sim/msbench-set.sh --regions              the regions and their boxes
#   scripts/sim/msbench-set.sh --summary LABEL        rebuild the TSV from the runs that have a line (a set still running or stopped), as a table
#   scripts/sim/msbench-set.sh --table LABEL          the TSV of a label, as a table
# Regions (box = x0,y0,z0,x1,y1,z1 in blueprint cells, msbench.sh's REGION; found offline by scripts/sim/msb_regions.py, content in the unit page):
#   R1 plain blocks (glass, quartz slabs and stairs, soul soil, concrete)   R2 high cells over open air (29-40 up)   R3 powered/activator rails, parallel and ascending
#   R4 a sorter row (hoppers, comparators, repeaters, chests, barrels)      R5 a piston / observer / slime / honey machine   R6 water cells with their walls   A1 one arm: long parallel lanes (only with REGIONS=A1)
# Env: REGIONS="R1 R2 ..." (all six), BOTS_LIST="1 4 12", GAME_MIN=30, CAP=45 (wall minutes per run: the PC is shared), PAR=6 (runs at once; the PC's slots: MSBENCH_PC_THREADS = 2 x PAR unless set: a set with PAR=1 then takes any free slot of the shared PC),
# JUDGE=1 (also the containers' contents; msbench.sh: the cells are judged by default; JUDGE=0 = no rate), BENCH_MODE=supply|place (msbench.sh), BENCH_ENV="A=b C=d" (more NAME=value settings for build_t.js and the host, e.g.
# BUILD_PLAN=line SIM_FAST=1; a BUILD_PLAN in the environment is passed on too), MS_LITEMATIC (the VPS path of the blueprint; default the owner's copy), STAGGER=45 (seconds between run starts: the
# first one ships and builds the tree), MSBENCH_SH (the bench script; default the one next to this file), FORCE=1.
# Output: $AIP_DATA/t26/out/msbench-set/LABEL/{summary.tsv, runs/<region>-b<bots>.{line,err,log}, set.log}. Exit 0 when every run produced a VALID line, 1 otherwise, 2 bad setup.
# A SPEED measurement: a run's exit 3 (msbench.sh: a valid measurement, the build not complete or not correct, as after GAME_MIN) counts like 0; its RESULT line is in runs/*.line.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
. "$HERE/scripts/env.sh"
declare -A BOX=(
  [R1]=168,0,176,191,56,199      # plain: glass, quartz slabs and stairs, soul soil, concrete (3 118 blocks; half of them have nothing under them)
  [R2]=180,30,156,227,40,187     # high cells: 999 cells with 29-40 open cells under them (3 434 blocks)
  [R3]=156,12,192,203,30,235     # rails: 207 powered + 36 activator, 160 side by side, 82 ascending, 48 curves + 81 corners (4 038 blocks)
  [R4]=48,1,156,71,21,167        # sorter row: 840 hoppers, 336 repeaters, 72 comparators, 552 chests, 384 barrels (3 560 blocks)
  [R5]=124,1,192,163,56,211      # machine: 332 sticky pistons, 100 pistons, 517 observers, 20 slime, 12 honey (3 326 blocks)
  [R6]=164,47,164,207,56,207     # water: 236 water, 32 bubble columns, 31 slime, with glass, concrete and ice walls (3 641 blocks)
  [A1]=202,30,172,366,53,196     # the repetition: one whole arm (about 44 100 cells in about 269 parallel lanes of 165; R1-R6 are at most 72 long); not in the default set: REGIONS="A1"
)
ALL="R1 R2 R3 R4 R5 R6"
TSVHEAD=$'region\tbots\trate\tsteady\tstartup_s\ttemps_per_block\tplaced\tright\twrong\tjudged\ttrip_s\tidle_s\twalk_s\tclimb_s\tplace_s\twall_s\tspeed\tgame_min\tstate\texit\tvalid\twhy\tmode'
OUTBASE=$AIP_DATA/t26/out/msbench-set

compare() {   # compare A B
  python3 -I - "$OUTBASE" "$1" "$2" <<'PY'
import csv, math, os, sys
base, a, b = sys.argv[1:4]
def load(l):
    p = f'{base}/{l}/summary.tsv'
    if not os.path.exists(p): sys.exit(f'msbench-set: no {p}')
    return {(r['region'], int(r['bots'])): r for r in csv.DictReader(open(p), delimiter='\t')}
A, B = load(a), load(b)
# only what counts is compared (CLAUDE.md "Measurement validity"): every run of both labels valid, one mode
bad = [f"{l} {r} x {n}: {('INVALID ' + (x.get('why') or '')) if x.get('valid') == 'no' else 'no validity verdict (the rate is the builder\'s own count)'}"
       for l, T in ((a, A), (b, B)) for (r, n), x in sorted(T.items()) if x.get('valid') != 'yes']
modes = sorted({x.get('mode') or 'supply' for T in (A, B) for x in T.values()})
if len(modes) > 1: bad.append(f"modes differ: {' and '.join(modes)} are not the same measurement")
if bad: print('msbench-set: comparison refused:\n  ' + '\n  '.join(bad), file=sys.stderr); sys.exit(3)
def f(r, k):
    try: return float(r[k])
    except (KeyError, TypeError, ValueError): return None
def ratio(x, y): return f'{y / x:.2f}x' if x and y is not None and x > 0 else '-'
keys = sorted(set(A) | set(B), key=lambda k: (k[1], k[0]))
print(f'A = {a}   B = {b}   (ratio = B / A; rate = cells the server confirms per bot-minute of game time, steady = after the first placement; * = the run did not reach its game minutes)')
print(f'{"region":6} {"bots":>4} | {"rate A":>7} {"rate B":>7} {"ratio":>7} | {"steady A":>8} {"steady B":>8} {"ratio":>7} | {"startup A":>9} {"startup B":>9} | {"temps/blk A":>11} {"B":>6} | {"wall A":>6} {"wall B":>6}')
gm = {}
for k in keys:
    ra, rb = A.get(k), B.get(k)
    g = lambda r, c: f(r, c) if r else None
    fm = lambda v, w=7, d=2: f'{v:{w}.{d}f}' if v is not None else f'{"-":>{w}}'
    star = lambda r: '*' if r and r.get('state') not in ('time_up', 'done', 'finished') else ' '
    print(f'{k[0]:6} {k[1]:>4} | {fm(g(ra, "rate"))}{star(ra)}{fm(g(rb, "rate"))}{star(rb)}{ratio(g(ra, "rate"), g(rb, "rate")):>7} | {fm(g(ra, "steady"), 8)} {fm(g(rb, "steady"), 8)} {ratio(g(ra, "steady"), g(rb, "steady")):>7} | '
          f'{fm(g(ra, "startup_s"), 9, 0)} {fm(g(rb, "startup_s"), 9, 0)} | {fm(g(ra, "temps_per_block"), 11)} {fm(g(rb, "temps_per_block"), 6)} | {fm(g(ra, "wall_s"), 6, 0)} {fm(g(rb, "wall_s"), 6, 0)}')
    for c in ('rate', 'steady'):
        x, y = g(ra, c), g(rb, c)
        if x and y and not star(ra).strip() and not star(rb).strip(): gm.setdefault((c, k[1]), []).append(y / x)
for (c, bots), v in sorted(gm.items(), key=lambda t: (t[0][1], t[0][0])):
    print(f'geometric mean of B/A {c:6} bots={bots:>2}: {math.exp(sum(math.log(x) for x in v) / len(v)):.2f}x over {len(v)} regions')
PY
}

have() { [ "${FORCE:-0}" != 1 ] && grep -q ' valid=yes ' "$1" 2>/dev/null; }   # have LINE_FILE: a valid line is there (an invalid one is run again)

run_one() {   # run_one LABEL REGION BOTS: one msbench run; writes runs/<region>-b<bots>.{line,err,log,rc}
  local label=$1 r=$2 bots=$3 d=$OUTBASE/$1/runs; local tag=$r-b$bots
  mkdir -p "$d"
  have "$d/$tag.line" && { echo "[set] $tag: have a valid line, skipped" >&2; return 0; }
  rm -f "$d/$tag".{line,err,log,rc}
  echo "[set] $tag: start (box ${BOX[$r]})" >&2
  BOTS=$bots REGION=${BOX[$r]} GAME_MIN=$GAME_MIN CAP=$CAP BENCH_ENV="$BENCH_ENV" MS_LITEMATIC=$MS_LITEMATIC MSBENCH_ON=${MSBENCH_ON:-auto} MSBENCH_PC_THREADS=${MSBENCH_PC_THREADS:-$((PAR * 2))} CI_CPUS=2 \
    bash "$MSBENCH_SH" > "$d/$tag.line.tmp" 2> "$d/$tag.err"
  local rc=$?; echo "$rc" > "$d/$tag.rc"
  { grep '^MSBENCH ' "$d/$tag.line.tmp" | tail -1; grep '^RESULT ' "$d/$tag.line.tmp" | tail -1; } > "$d/$tag.line"; rm -f "$d/$tag.line.tmp"
  # the test's log: msbench-pc.sh prints `result in <dir>` (the dir has msbench-fixed.log), msbench.sh `log <path>`
  local dir lg; dir=$(sed -n 's/^msbench-pc: result in \([^ ]*\) (exit.*/\1/p' "$d/$tag.err" | tail -1); lg=$(sed -n 's/^msbench: log \([^ ]*\) (wall.*/\1/p' "$d/$tag.err" | tail -1)
  [ -n "$dir" ] && [ -f "$dir/msbench-fixed.log" ] && lg=$dir/msbench-fixed.log
  [ -n "$lg" ] && [ -f "$lg" ] && { grep -E '^\[judge\] |^\[validity\]|^\[bench\]|^\[progress |^RESULT ' "$lg" | tail -60 > "$d/$tag.log"; }
  [ "$rc" = 3 ] && echo "[set] $tag: exit 3 = a valid measurement, the build not complete or not correct (accepted: this measures speed)" >&2
  echo "[set] $tag: exit $rc $(cat "$d/$tag.line" 2>/dev/null | cut -c1-150)" >&2
}

summarize() {   # summarize LABEL: summary.tsv from the runs' lines
  python3 -I - "$OUTBASE/$1" "$TSVHEAD" "${REGIONS_RUN:-$ALL}" "${BOTS_LIST:-1 4 12}" <<'PY'
import os, re, sys
d, head, regions, bots = sys.argv[1], sys.argv[2], sys.argv[3].split(), sys.argv[4].split()
rows = [head]
for r in regions:
    for b in bots:
        tag = f'{r}-b{b}'; p = f'{d}/runs/{tag}.line'
        if not os.path.exists(p) or not os.path.getsize(p): continue
        kv = dict(re.findall(r'(\w+)=(\S+)', open(p).read()))
        rc = open(f'{d}/runs/{tag}.rc').read().strip() if os.path.exists(f'{d}/runs/{tag}.rc') else ''
        g = lambda k: kv.get(k, '')
        g0 = lambda k: '' if g(k) == '-' else g(k)          # right / wrong: the server's, of the blueprint's non-air cells; judged = their sum
        right, wrong = g0('right_server'), g0('wrong_server'); judged = str(int(right) + int(wrong)) if right and wrong else ''
        rows.append('\t'.join([r, b, g('rate'), g('steady'), g('startup_s'), g('temps_per_block'), g('placed'), right, wrong, judged,
                               g('trip_s'), g('idle_s'), g('walk_s'), g('climb_s'), g('place_s'), g('wall_s'), g('speed'), g('game_min'), g('state'), rc, g('valid'), g('why'), g('mode')]))
open(f'{d}/summary.tsv', 'w').write('\n'.join(rows) + '\n')
PY
}

case ${1:-} in
  --regions) for r in $ALL A1; do echo "$r ${BOX[$r]}"; done; exit 0 ;;
  --compare) [ $# = 3 ] || { sed -n 2,6p "$0"; exit 2; }; compare "$2" "$3"; exit $? ;;
  --summary) summarize "${2:?label}"; column -t -s $'\t' "$OUTBASE/$2/summary.tsv"; exit $? ;;   # (re)build the TSV from the runs that have a line: a set that is still running or was stopped
  --table) column -t -s $'\t' "$OUTBASE/${2:?label}/summary.tsv"; exit $? ;;
  ''|-h|--help) sed -n 2,28p "$0"; exit 2 ;;
esac
LABEL=$1
[[ $LABEL =~ ^[A-Za-z0-9._-]{1,40}$ ]] || { echo "msbench-set: bad LABEL" >&2; exit 2; }
REGIONS_RUN=${REGIONS:-$ALL}; for r in $REGIONS_RUN; do [ -n "${BOX[$r]:-}" ] || { echo "msbench-set: unknown region $r (R1..R6, A1)" >&2; exit 2; }; done
BOTS_LIST=${BOTS_LIST:-1 4 12}; for b in $BOTS_LIST; do [[ $b =~ ^[0-9]{1,2}$ ]] || { echo "msbench-set: bad BOTS_LIST" >&2; exit 2; }; done
GAME_MIN=${GAME_MIN:-30}; CAP=${CAP:-45}; PAR=${PAR:-6}; STAGGER=${STAGGER:-45}
[[ $GAME_MIN =~ ^[0-9]{1,4}$ && $CAP =~ ^[0-9]{1,4}$ && $PAR =~ ^[0-9]{1,2}$ && $PAR -ge 1 && $STAGGER =~ ^[0-9]{1,4}$ ]] || { echo "msbench-set: bad GAME_MIN, CAP, PAR or STAGGER" >&2; exit 2; }
MS_LITEMATIC=${MS_LITEMATIC:-/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic}
[ -f "$MS_LITEMATIC" ] || { echo "msbench-set: MS_LITEMATIC=$MS_LITEMATIC is not a file (the owner's blueprint; it stays out of the repository)" >&2; exit 2; }
MSBENCH_SH=${MSBENCH_SH:-$HERE/scripts/sim/msbench.sh}
[ -f "$MSBENCH_SH" ] && [ -f "$(dirname "$MSBENCH_SH")/msbench-pc.sh" ] || { echo "msbench-set: $MSBENCH_SH has no msbench-pc.sh next to it: the runs go to the owner's PC (branch msbench-pc)" >&2; exit 2; }
BENCH_ENV=${BENCH_ENV:-}
[ -n "${BUILD_PLAN:-}" ] && BENCH_ENV="$BENCH_ENV BUILD_PLAN=$BUILD_PLAN"
[ -n "${BENCH_MODE:-}" ] && BENCH_ENV="$BENCH_ENV BENCH_MODE=$BENCH_MODE"
BENCH_ENV=${BENCH_ENV# }
OUT=$OUTBASE/$LABEL; mkdir -p "$OUT/runs"
{ echo "label=$LABEL"; echo "tree=$(git -C "$HERE" rev-parse --short=12 HEAD)$(git -C "$HERE" status --porcelain | grep -q . && echo +dirty)"; echo "regions=$REGIONS_RUN"; echo "bots=$BOTS_LIST"; echo "game_min=$GAME_MIN cap=$CAP par=$PAR"
  echo "bench_env=$BENCH_ENV"; for r in $REGIONS_RUN; do echo "$r=${BOX[$r]}"; done; echo "started=$(date +%s)"; } > "$OUT/set.env"
trap 'kill $(jobs -p) 2>/dev/null; exit 143' INT TERM HUP
# the biggest crews first (they take longest), PAR runs at once, a start every STAGGER seconds (the first run ships and builds the tree on the PC)
n=0
for b in $(printf '%s\n' $BOTS_LIST | sort -rn); do for r in $REGIONS_RUN; do
  while [ "$(jobs -rp | wc -l)" -ge "$PAR" ]; do wait -n; done
  have "$OUT/runs/$r-b$b.line" || { [ "$n" -gt 0 ] && sleep "$STAGGER"; n=$((n + 1)); }
  run_one "$LABEL" "$r" "$b" 2>&1 | tee -a "$OUT/set.log" >&2 &
done; done
wait
REGIONS_RUN=$REGIONS_RUN summarize "$LABEL"
echo "msbench-set: $OUT/summary.tsv" >&2
column -t -s $'\t' "$OUT/summary.tsv"
missing=0; for r in $REGIONS_RUN; do for b in $BOTS_LIST; do grep -q ' valid=yes ' "$OUT/runs/$r-b$b.line" 2>/dev/null || missing=$((missing + 1)); done; done
[ "$missing" = 0 ] || { echo "msbench-set: $missing run(s) without a valid line (see $OUT/runs/*.err)" >&2; exit 1; }
exit 0
