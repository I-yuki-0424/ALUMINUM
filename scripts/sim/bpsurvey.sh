#!/usr/bin/env bash
# scripts/sim/bpsurvey.sh DIR LABEL | --table LABEL   THE BLUEPRINT SURVEY (TASK-20261214-098, docs/proposed/build-order/unit-bp-survey.md): which of the owner's blueprints the
# bots build on the Rust server, which they do not, and why.
# For every *.litematic under DIR (recursive; smallest first) it writes ONE line to $AIP_DATA/t26/out/bp-survey/LABEL/results.tsv:
#   file blocks box bots state judged wrong contents game_min bpm dry_faults class evidence on log
#   (1) load: scripts/sim/bp_stats.py (regions, box, blocks, containers, renamed items, rails, redstone, water) and the Rust reader (`aipbot sequence static`: its error = load_error);
#   (2) dry build: `aipbot sequence static --bots N` + `aipbot sequence verify --whole` (faults per kind, in <name>.dry.txt);
#   (3) the build on the Rust server: scripts/sim/msbench.sh with JUDGE=1 (build_t.js: every cell asked of the server, every container stack: slot, item, count, custom name),
#       BOTS 1 below 500 blocks, 4 below 5 000, 12 above; GAME_MIN = blocks / (bots x 5) + 10 (at most 120); early stop on (stalled / below); no checkpoint;
#   (4) a verdict and a failure class (built, load_error, plan_fault, out_of_stock, unplaceable_state, unreachable, stall, circuit_fired, contents_wrong, wrong_cells, timeout,
#       harness_error). The verdict is the server's judge (cells and stacks), never the builder's own `placed`.
# A file that has a line already is skipped (FORCE=1 redoes them). The blueprints are the owner's files: never copy them into the repository (it is public).
# Env: PAR_PC=3 runs at once on the owner's PC (MSBENCH_ON=pc), PAR_VPS=2 on this VPS (a VPS run starts only while the 1-minute load is below VPS_LOAD=20; PAR_VPS=0: PC only);
#      ONLY=<regex> only the files whose path (relative to DIR) matches; EXCLUDE=<regex> not those (e.g. EXCLUDE='^main-storage/');
#      MS_SRC=$AIP_DATA/simci/repo-bpsurvey the VPS runs' own bench clone (msbench.sh MS_SRC: cloned from this checkout's repository, so an old clone's `origin` is never used); NO_BUILD=1 load and dry build only; AIPBOT=<binary> (default rust/aipbot/bin/aipbot, scripts/bot/ensure.sh builds it);
#      DRY_S=600 time limit of each dry-build step (s); CAP_MAX=200 wall-minute cap of one build.
# --table LABEL prints the results as an aligned table (and the class counts).
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
. "$HERE/scripts/env.sh"
ROOT=$AIP_DATA/t26/out/bp-survey

if [ "${1:-}" = --table ]; then
  [ -n "${2:-}" ] && [ -f "$ROOT/$2/results.tsv" ] || { echo "bpsurvey: no $ROOT/${2:-?}/results.tsv" >&2; exit 2; }
  python3 -I - "$ROOT/$2/results.tsv" <<'PY'
import sys, collections
rows = [l.rstrip('\n').split('\t') for l in open(sys.argv[1]) if l.strip()]
head, rows = rows[0], rows[1:]
cols = head[:12]
w = [max(len(r[i]) if i < len(r) else 0 for r in [head] + rows) for i in range(len(cols))]
w[0] = min(w[0], 60)
for r in [head] + rows: print('  '.join((r[i] if i < len(r) else '')[:w[i]].ljust(w[i]) for i in range(len(cols))))
print()
for k, n in collections.Counter(r[11] for r in rows).most_common(): print(f'{k}: {n}')
PY
  exit 0
fi

DIR=${1:-}; LABEL=${2:-}
[ -d "$DIR" ] && [[ $LABEL =~ ^[A-Za-z0-9._-]{1,40}$ ]] || { echo "usage: bpsurvey.sh DIR LABEL | --table LABEL" >&2; exit 2; }
DIR=$(cd "$DIR" && pwd)
OUT=$ROOT/$LABEL; mkdir -p "$OUT/runs"; RES=$OUT/results.tsv
[ -s "$RES" ] || printf 'file\tblocks\tbox\tbots\tstate\tjudged\twrong\tcontents\tgame_min\tbpm\tdry_faults\tclass\tevidence\ton\tlog\n' > "$RES"
AIPBOT=${AIPBOT:-$HERE/rust/aipbot/bin/aipbot}; [ -x "$AIPBOT" ] || "$HERE/scripts/bot/ensure.sh" || { echo "bpsurvey: no aipbot binary" >&2; exit 2; }
PAR_PC=${PAR_PC:-3}; PAR_VPS=${PAR_VPS:-2}; VPS_LOAD=${VPS_LOAD:-20}; DRY_S=${DRY_S:-600}; CAP_MAX=${CAP_MAX:-200}
export MS_SRC=${MS_SRC:-$AIP_DATA/simci/repo-bpsurvey}
log() { echo "bpsurvey: $(date +%H:%M:%S) $*" >&2; }

# the queue: relative paths, smallest first (by the stats' block count), without the ones that have a line
QUEUE=$OUT/queue.txt; : > "$OUT/sizes.tmp"
while IFS= read -r -d '' f; do
  rel=${f#"$DIR"/}
  [ -n "${ONLY:-}" ] && ! [[ $rel =~ $ONLY ]] && continue
  [ -n "${EXCLUDE:-}" ] && [[ $rel =~ $EXCLUDE ]] && continue
  if [ "${FORCE:-0}" != 1 ] && awk -F'\t' -v f="$rel" '$1 == f {found = 1} END {exit !found}' "$RES"; then continue; fi
  n=$(python3 -I "$HERE/scripts/sim/bp_stats.py" "$f" | python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("blocks", 0))' 2>/dev/null)
  printf '%s\t%s\n' "${n:-0}" "$rel" >> "$OUT/sizes.tmp"
done < <(find "$DIR" -type f -name '*.litematic' -print0)
sort -n -k1,1 "$OUT/sizes.tmp" | cut -f2- > "$QUEUE"; rm -f "$OUT/sizes.tmp"
log "$(wc -l < "$QUEUE") blueprints to survey -> $RES"

# one blueprint: load, dry build, build, verdict; ON = pc | vps, TAG = the run's msbench tag
survey_one() {
  local rel=$1 ON=$2 TAG=$3 f="$DIR/$1" key st blocks box bots gmin cap dry rline rlog rc
  key=$(printf '%s' "$rel" | md5sum | cut -c1-10); local R=$OUT/runs/$key; mkdir -p "$R"; printf '%s\n' "$rel" > "$R/file"
  python3 -I "$HERE/scripts/sim/bp_stats.py" "$f" > "$R/stats.json"
  blocks=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1])).get("blocks", 0))' "$R/stats.json" 2>/dev/null || echo 0)
  box=$(python3 -I -c 'import json,sys; print("x".join(map(str, json.load(open(sys.argv[1])).get("box", []))))' "$R/stats.json" 2>/dev/null)
  if [ "$blocks" -lt 500 ]; then bots=1; elif [ "$blocks" -lt 5000 ]; then bots=4; else bots=12; fi
  gmin=$(( blocks / (bots * 5) + 10 )); [ "$gmin" -le 120 ] || gmin=120
  cap=$(( gmin * 3 / 2 + 20 )); [ "$cap" -le "$CAP_MAX" ] || cap=$CAP_MAX
  # (1)+(2) the Rust reader and the dry build
  timeout "$DRY_S" "$AIPBOT" sequence static "$f" --bots "$bots" --out "$R/plan.txt" > "$R/static.txt" 2>&1; local src=$?
  dry=-
  if [ $src -eq 0 ] && [ -s "$R/plan.txt" ]; then
    timeout "$DRY_S" "$AIPBOT" sequence verify "$f" "$R/plan.txt" --whole --faults-out "$R/faults" > "$R/dry.txt" 2>&1
    dry=$(sed -n 's/^VERIFY .* faults=\([0-9]*\) by_kind=\({[^}]*}\).*/\1 \2/p' "$R/dry.txt" | head -1 | tr -d ' "'); [ -n "$dry" ] || dry=verify_error
  fi
  # (3) the build
  rline=; rlog=; rc=-
  if [ $src -eq 0 ] && [ "${NO_BUILD:-0}" != 1 ]; then
    [ "$ON" = vps ] && until awk -v m="$VPS_LOAD" '{exit !($1 < m)}' /proc/loadavg; do sleep 30; done      # a VPS build waits while the VPS is loaded
    if [ "$ON" = pc ]; then
      # one PC start at a time, until it holds a slot (msbench-pc.sh ships the tree once per content: two shipping the same tree at once broke both)
      exec 7>"$OUT/pcstart.lock"; flock 7
      MSBENCH_ON=pc MS_LITEMATIC=$f MS_TAG=$TAG JUDGE=1 BOTS=$bots GAME_MIN=$gmin CAP=$cap CKPT=0 MS_TOOL_VOL=$blocks "$HERE/scripts/sim/msbench.sh" > "$R/line.txt" 2> "$R/err.txt" 7>&- &
      local mp=$!; until grep -q ' min: \|result in' "$R/err.txt" 2>/dev/null || ! kill -0 $mp 2>/dev/null; do sleep 5; done
      flock -u 7; exec 7>&-
      wait $mp; rc=$?
      local pco; pco=$(sed -n 's/^msbench-pc: result in \([^ ]*\) (exit.*/\1/p' "$R/err.txt" | tail -1); [ -n "$pco" ] && [ -f "$pco/msbench-fixed.log" ] && rlog=$pco/msbench-fixed.log
    else
      MS_LITEMATIC=$f MS_TAG=$TAG JUDGE=1 BOTS=$bots GAME_MIN=$gmin CAP=$cap CKPT=0 MS_TOOL_VOL=$blocks "$HERE/scripts/sim/msbench.sh" > "$R/line.txt" 2> "$R/err.txt"; rc=$?
      rlog=$(sed -n 's/^msbench: log \([^ ]*\) (wall.*/\1/p' "$R/err.txt" | tail -1)
    fi
    rline=$(grep '^MSBENCH ' "$R/line.txt" | tail -1)
    [ -n "$rlog" ] && [ -f "$rlog" ] && cp "$rlog" "$R/build.log"
  fi
  # (4) the verdict
  python3 -I - "$R" "$rel" "$blocks" "$box" "$bots" "$src" "$dry" "$rc" "$ON" "$rlog" "$rline" <<'PY' > "$R/result.tsv"
import json, os, re, sys
R, rel, blocks, box, bots, src, dry, rc, on, rlog, rline = sys.argv[1:12]
def rd(p):
    try: return open(os.path.join(R, p), errors='replace').read()
    except OSError: return ''
static, log = rd('static.txt'), rd('build.log')
m = lambda pat, s, g=1, d=None: (lambda x: x.group(g) if x else d)(re.search(pat, s, re.M))
state = judged = wrong = contents = gmin = bpm = '-'; cls, ev = None, ''
if src != '0':
    cls = 'load_error' if re.search(r'bad size|not a litematic|region .*:|NBT|enclosing box', static) else 'plan_fault'
    ev = (static.strip().splitlines() or ['static: exit ' + src])[-1][:200]
elif rline or log:
    kv = dict(x.split('=', 1) for x in rline.split()[1:] if '=' in x)
    gmin, bpm = kv.get('game_min', '-'), kv.get('rate', '-')
    tstate = m(r'^\[build_(?:t|ci)[^\]]*\] (?:PASS|FAIL) .*?"state":"(\w+)"', log)
    early = m(r'^\[early\] state=(\w+)', log)
    state = early or ('finished' if tstate == 'finished' else kv.get('state', tstate or 'none'))
    jm = re.search(r'^\[judge\] (\d+) cells checked; WRONG (\d+) (\{[^}]*\})', log, re.M)
    if jm: judged, wrong = jm.group(1), jm.group(2)
    sm = re.search(r'^\[judge\] stacks: right (\d+)/(\d+)', log, re.M)
    contents = f'{sm.group(1)}/{sm.group(2)}' if sm else ('0/0' if jm else '-')
    left = m(r'^\[left\] \d+ tasks: (.*)$', log, d='')
    crash = m(r'^(\[work\] error.*|.*panicked at.*|.*bot host exited.*|Error: .*)$', log)
    wby = jm.group(3) if jm else ''
    if not jm:
        cls = 'timeout' if kv.get('state') == 'capped' and not crash else 'harness_error'
        ev = (crash or (rd('err.txt').strip().splitlines() or ['no judge line'])[-1])[:200]
    else:
        c_ok = not sm or sm.group(1) == sm.group(2)
        if state == 'finished' and wrong == '0' and c_ok: cls, ev = 'built', f'judge: {judged} cells right' + (f', stacks {contents}' if sm else '')
        elif state == 'finished' and wrong == '0': cls, ev = 'contents_wrong', (m(r'^  stack (.*)$', log) or f'stacks {contents}')
        else:
            why = left.lower()
            if re.search(r'stock|no item|not in the (pack|kit|chest)|missing item|supply', why): cls = 'out_of_stock'
            elif re.search(r'unplace|orient|no click|state', why): cls = 'unplaceable_state'
            elif re.search(r'unreach|no stance|no way|no path|reach', why): cls = 'unreachable'
            elif state == 'stalled': cls = 'stall'
            elif state in ('done', 'capped', 'below', 'ended'): cls = 'timeout'
            elif re.search(r'piston|observer|moving_piston|redstone|repeater|comparator', wby) and state == 'finished': cls = 'circuit_fired'
            else: cls = 'wrong_cells'
            ev = f'state={state} wrong={wrong} {wby[:90]} left {left[:80]}'
elif os.environ.get('NO_BUILD') == '1':
    cls, ev = 'dry_only', 'NO_BUILD=1'
else:
    cls, ev = 'harness_error', (rd('err.txt').strip().splitlines() or ['no build ran'])[-1][:200]
ev = re.sub(r'\s+', ' ', ev).replace('\t', ' ')
print('\t'.join([rel, blocks, box or '-', bots, state, judged, wrong, contents, gmin, bpm, dry, cls, ev, on, rlog or '-']))
PY
  # append under a lock (FORCE=1: the old line goes)
  ( flock 9
    if [ "${FORCE:-0}" = 1 ]; then awk -F'\t' -v f="$rel" '$1 != f' "$RES" > "$RES.tmp" && mv "$RES.tmp" "$RES"; fi
    cat "$R/result.tsv" >> "$RES" ) 9>"$OUT/results.lock"
  log "$(cut -f1,4,5,7,8,12 "$R/result.tsv" | tr '\t' ' ')"
}

# workers: each takes the next file from the queue (under a lock)
take() { ( flock 8; l=$(head -n 1 "$QUEUE"); [ -n "$l" ] || exit 1; tail -n +2 "$QUEUE" > "$QUEUE.tmp" && mv "$QUEUE.tmp" "$QUEUE"; printf '%s\n' "$l" ) 8>"$OUT/queue.lock"; }
worker() {
  local ON=$1 TAG=$2 rel
  while :; do
    rel=$(take) || break
    survey_one "$rel" "$ON" "$TAG"
  done
}
pids=()
for i in $(seq 1 "$PAR_PC"); do [ "$PAR_PC" -gt 0 ] || break; worker pc "sp$i" & pids+=($!); sleep 5; done
for i in $(seq 1 "$PAR_VPS"); do [ "$PAR_VPS" -gt 0 ] || break; worker vps "sv$i" & pids+=($!); sleep 5; done
[ ${#pids[@]} -gt 0 ] || worker vps sv1
for p in "${pids[@]}"; do wait "$p"; done
log "done: $(($(wc -l < "$RES") - 1)) lines in $RES"
