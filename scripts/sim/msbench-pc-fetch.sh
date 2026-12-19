#!/usr/bin/env bash
# scripts/sim/msbench-pc-fetch.sh JOB [STDOUT]   brings back a PC bench whose VPS side (scripts/sim/msbench-pc.sh) is gone (TASK-20261218-102, docs/results/eval-102-whole.md).
# msbench-pc.sh starts the bench on the PC detached (setsid), so the bench outlives its VPS wrapper; this script does the wrapper's step 4 for it: waits for the PC job's `rc`,
# copies the job folder ($PCDATA/msb/jobs/JOB: env, line, err, rc, load, slot, started, msbench-fixed.log, ...) to $AIP_DATA/t26/out/msbench-pc/JOB/ and writes the MSBENCH and RESULT
# lines (as msbench-pc.sh prints them) to STDOUT (e.g. an eval run's runs/<cond>/<seed>.sample.<n>/stdout) or to stdout. It removes nothing on the PC.
# While it waits it appends `<epoch s> <game min>` (the last `[progress N min]` line of the run's log) to wall.tsv in the VPS job folder every FETCH_POLL (60) s: the wall time per game minute.
# When STDOUT is an eval run's stdout (meta.json beside it), the record is finished as scripts/eval/run.sh does it (rc, host, det, wall_s from the PC slot to its rc), so report.py reads it.
# Run it detached so it outlives the caller: `setsid nohup scripts/sim/msbench-pc-fetch.sh JOB OUT > LOG 2>&1 < /dev/null &`.
# Env: FETCH_POLL=60, FETCH_MAX_H=12 (gives up after that many hours: exit 1), MSBENCH_PC_DATA=/root/aip/data, FORGEAIP_PC / FORGEAIP_PC_KEY (pc-lib.sh). Exit: the bench's rc, 1 gave up, 2 bad use.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
. "$HERE/scripts/env.sh"
. "$HERE/scripts/sim/pc-lib.sh"
JOB=${1:-}; DEST=${2:-}
[[ $JOB =~ ^[0-9]{4}-[0-9]{6}-b[0-9]{1,2}(-[a-z0-9]{1,8})?-[0-9a-f]{12}(-r[0-9a-f]{4})?$ ]] || { sed -n '2,8p' "$0" >&2; exit 2; }
PCDATA=${MSBENCH_PC_DATA:-/root/aip/data}; J=$PCDATA/msb/jobs/$JOB; OUT=$AIP_DATA/t26/out/msbench-pc/$JOB; mkdir -p "$OUT"
POLL=${FETCH_POLL:-60}; MAXS=$(( ${FETCH_MAX_H:-12} * 3600 )); T0=$(date +%s)
TAG=$(sed -n 's/.*-b[0-9]*-\([a-z0-9]*\)-[0-9a-f]\{12\}.*/\1/p' <<< "$JOB")
pc() { timeout 120 "${PCSH[@]}" 2>/dev/null | tr -d '\r'; }
while :; do
  # one call: the rc, else the run's last progress minute (its simci folder carries the tag in its name)
  R=$(printf '%s\n' "if [ -s $J/rc ]; then echo rc \$(cat $J/rc); else L=\$(ls -dt $PCDATA/t26/out/simci-*-msbb*-$TAG 2>/dev/null | head -1); [ -n \"\$L\" ] && grep -a -o '^\[progress [0-9]* min\]' \"\$L/msbench-fixed.log\" 2>/dev/null | tail -1 | tr -dc '0-9'; echo; fi" | pc | tail -1)
  case $R in rc\ *) RC=${R#rc }; break;; [0-9]*) echo "$(date +%s) $R" >> "$OUT/wall.tsv";; esac
  [ $(( $(date +%s) - T0 )) -le "$MAXS" ] || { echo "msbench-pc-fetch: no rc for $JOB after ${FETCH_MAX_H:-12} h" >&2; exit 1; }
  sleep "$POLL"
done
echo "tar -C $J -cf - . | gzip -1 | base64 -w0" | timeout 900 "${PCSH[@]}" 2>/dev/null | tr -d '\r\n' | base64 -d 2>/dev/null | tar -xzf - -C "$OUT" 2>/dev/null
[ -f "$OUT/rc" ] || { echo "msbench-pc-fetch: copying $J failed" >&2; exit 1; }
# the line as msbench-pc.sh prints it: the host's rss and cpu seconds and the PC's mean load on the MSBENCH line, RESULT last
emit() {
  [ -s "$OUT/line" ] || return 0
  local HL RSS CPU LD
  HL=$(grep -a '\[host\] simulated: stopped' "$OUT/msbench-fixed.log" 2>/dev/null | tail -n 1); [ -n "$HL" ] || HL=$(grep -a '\[host\] sim t=' "$OUT/msbench-fixed.log" 2>/dev/null | tail -n 1)
  RSS=$(sed -n 's/.*rss[= ]\([0-9]*\) kB.*/\1/p' <<< "$HL"); CPU=$(sed -n 's/.*cpu[= ]\([0-9.]*\) s.*/\1/p' <<< "$HL")
  LD=$([ -s "$OUT/load" ] && awk '{ t += $1 } END { printf "%.1f", t / NR }' "$OUT/load")
  sed "/^MSBENCH /s/\$/ host_rss_mb=$(( ${RSS:-0} / 1024 )) host_cpu_s=${CPU:-0} pc_load=${LD:-?} on=pc/" "$OUT/line"
}
if [ -n "$DEST" ]; then emit > "$DEST"; else emit; fi
# an eval run's record (DEST's folder has meta.json): what scripts/eval/run.sh's finish() writes, so report.py reads it (rc, host, det; the err line det_of follows)
RD=$(dirname "${DEST:-/nonexistent/x}")
if [ -f "$RD/meta.json" ]; then
  echo "msbench-pc: result in $OUT (exit $RC)" >> "$RD/err"; echo pc > "$RD/host"
  python3 -I - "$RD/meta.json" "$OUT/tests.txt" "$RC" "$OUT/started" "$OUT/rc" <<'PY'
import json, os, sys, time
m, tests, rc, started, rcf = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4], sys.argv[5]
meta = json.load(open(m, encoding='utf-8'))
det = next((w[7] for w in (l.split() for l in (open(tests).read().splitlines() if os.path.isfile(tests) else [])) if len(w) >= 8 and w[0] == 'ran'), None)
t0 = int(open(started).read().strip()) if os.path.isfile(started) else None
meta.update(host='pc', det=det, rc=rc, wall_s=int(os.path.getmtime(rcf)) - t0 if t0 else None)   # from the PC slot to the PC's rc (tar keeps the mtime)
with open(m + '.tmp', 'w', encoding='utf-8') as f:
    json.dump(meta, f, indent=1)
os.replace(m + '.tmp', m)
PY
fi
echo "msbench-pc-fetch: result in $OUT (exit $RC)" >&2
exit "$RC"
