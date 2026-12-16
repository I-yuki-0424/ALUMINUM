#!/usr/bin/env bash
# scripts/ops/update-request.sh [--summary [OPS_ROOT] | --install | --selftest]   the host's side of the console's Update page (docs/implemented/OPS-GATE-DEPLOY-v1.md section 6).
# No argument: take the request the hub wrote into ops/requests (check.json or update.json; the path unit aip-update.path starts this) and answer it:
#   check                                   start the gate now (aip-gate.service) on the newest main-stage commit, or say that it already runs
#   update creative|survival|hub|all        scripts/ops/deploy.sh --update SERVICE: the newest GATED version, same lock, checks and rollback as the timer
# The hub has no shell, docker or git: it can only write those two files. Each is moved out of its reach first and checked there: a regular file of at most 1 kB, exactly the known keys, a
# service from the closed list, at most 10 min old, not seen before, at least 30 s after the one before. Everything else is dropped and logged (ops/update/requests.log: time, kind, user).
#   --summary   write ops/public/summary.json, the only file of the host the hub can read: versions, changes, the gate's and the deploy's state. No paths, no log contents, no names.
#               deploy.sh and gate.sh call it whenever something changed (and at least every 5 min).
#   --install   the user units in place (no root; again without harm): deploy.sh calls it when the hub runs its release.
# State: ops/update/{state.json, requests.log, lock}. Stand-ins and tests set UPDATE_OPS, and with it UPDATE_SYSTEMCTL and UPDATE_UNIT_DIR.
set -uo pipefail
LIVE_OPS=/mnt/data/forgeaip-play/ops
ROOT=${UPDATE_OPS:-$LIVE_OPS}
UHERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
UMODE=${1:-}; UARG=${2:-}
[ "$UMODE" != --summary ] || [ -z "$UARG" ] || ROOT=$UARG
[[ $ROOT =~ ^/[A-Za-z0-9._/-]+$ && $ROOT != *..* ]] || { echo "update-request: bad ops folder" >&2; exit 2; }
export DEPLOY_OPS=${DEPLOY_OPS:-$ROOT/deploy} GATE_ROOT=${GATE_ROOT:-$ROOT/gate}
. "$UHERE/deploy.sh"                              # the functions only (names of the containers, commit_of)
REQ=$ROOT/requests; PUB=$ROOT/public; UP=$ROOT/update; GATE=$GATE_ROOT
MAX_AGE=600; MIN_GAP=30; MAX_BYTES=1024
UNITS=(aip-update.path aip-update.service)
say() { echo "[update $(date '+%F %T')] $*"; }
user_units() {   # systemctl --user, the live one for the live ops folder only
  if [ -n "${UPDATE_SYSTEMCTL:-}" ]; then $UPDATE_SYSTEMCTL "$@"
  elif [ "$ROOT" = "$LIVE_OPS" ]; then systemctl --user "$@"
  else say "not the live ops folder: systemctl $* not run"; return 1; fi
}
held() { [ -e "$1" ] && ! flock -n "$1" true 2>/dev/null; }      # held LOCK_FILE: does somebody hold it?

# ---- one request ----------------------------------------------------------------------------------------------------------------------------
# judge_request FILE KIND NOW STATE_JSON -> `ok` or why it is refused. FILE is the claimed one, out of the hub's reach.
judge_request() {
  local f=$1 kind=$2 now=$3 st=$4 j at id gap
  [ -L "$f" ] && { echo "a link"; return; }
  [ -f "$f" ] || { echo "not a regular file"; return; }
  [ "$(stat -c %s "$f")" -le "$MAX_BYTES" ] || { echo "over $MAX_BYTES bytes"; return; }
  j=$(jq -cse 'if length == 1 and (.[0] | type) == "object" then .[0] else error("x") end' "$f" 2>/dev/null) || { echo "not one JSON object"; return; }
  jq -e --arg k "$kind" '
    (.v == 1) and (.kind == $k) and (.id | type == "string" and test("\\A[0-9a-f]{16}\\z")) and (.at | type == "number" and . == floor and . > 0 and . < 100000000000)
    and (if has("user") then (.user | type == "string" and test("\\A[A-Za-z0-9._%+@-]{1,100}\\z")) else true end)
    and (if $k == "check" then (has("service") | not) else (.service | IN("creative", "survival", "hub", "all")) end)
    and ((keys - ["at", "id", "kind", "service", "user", "v"]) == [])' <<< "$j" >/dev/null 2>&1 || { echo "not a known request"; return; }
  at=$(jq -r .at <<< "$j"); id=$(jq -r .id <<< "$j")
  [ $((now - at)) -le "$MAX_AGE" ] && [ $((now - $(stat -c %Y "$f"))) -le "$MAX_AGE" ] || { echo "older than $((MAX_AGE / 60)) minutes"; return; }
  [ $((at - now)) -le 60 ] || { echo "from the future"; return; }
  jq -e --arg i "$id" '(.seen // []) | index($i)' "$st" >/dev/null 2>&1 && { echo "repeated"; return; }
  gap=$(jq -r '.request.picked // 0' "$st" 2>/dev/null); [[ $gap =~ ^[0-9]+$ ]] || gap=0
  [ $((now - gap)) -ge "$MIN_GAP" ] || { echo "less than $MIN_GAP s after the request before"; return; }
  echo ok
}
up_jq() { local t; t=$(mktemp "$UP/.state.XXXXXX") && jq "$@" "$UP/state.json" > "$t" && mv -f "$t" "$UP/state.json" || { rm -f "$t"; say "state.json not updated"; return 1; }; }
done_with() {   # done_with RESULT WHY
  say "$1: $2"; up_jq --arg r "$1" --arg w "$2" --argjson t "$(date +%s)" '.request += {state: "done", result: $r, why: $w, ended: $t}'
  echo "$(date '+%F %T') result $1: $2" >> "$UP/requests.log"; write_summary
}
gate_line() { jq -r '"check \(.step) of \(.of) (\(.name)), since \(.started | strflocaltime("%H:%M"))"' "$GATE/progress.json" 2>/dev/null; }
checking() { [ -s "$GATE/progress.json" ] && held "$GATE/lock"; }
do_check() {
  local t0 i at d s; t0=$(date +%s)
  checking && { done_with already "the checks already run: $(gate_line)"; return; }
  user_units start --no-block aip-gate.service || { done_with failed "the check could not be started"; return; }
  for i in $(seq 1 "${UPDATE_CHECK_WAIT:-40}"); do
    sleep 1
    checking && { done_with ok "started: $(gate_line)"; return; }
    read -r at d s _ < <(cat "$GATE/last-poll" 2>/dev/null; echo)
    if [[ ${at:-} =~ ^[0-9]+$ ]] && [ "$at" -ge "$t0" ] && ! held "$GATE/lock"; then
      case $d in
        none:judged) done_with nothing "the newest change $s was checked before; a new commit on main-stage is needed";;
        none:*) done_with nothing "no change is waiting on main-stage";;
        judge) done_with failed "the check could not run; the reason is shown under the waiting changes";;
        *) done_with ok "the waiting change $s was looked at; the result is shown under the waiting changes";;
      esac; return
    fi
  done
  done_with ok "started; it has not said yet what it checks"
}
do_update() {   # do_update SERVICE
  local rc a r
  rm -f "${DEPLOY_OPS:?}/answer.json"
  "$UHERE/deploy.sh" --update "$1" 8>&-; rc=$?
  a=$(cat "$DEPLOY_OPS/answer.json" 2>/dev/null); r=$(jq -r '.result // empty' <<< "$a" 2>/dev/null)
  if [ "$r" = busy ]; then
    done_with busy "an update is already running$(jq -r '": \(.service), \(.step), since \(.started | strflocaltime("%H:%M"))"' "$DEPLOY_OPS/progress.json" 2>/dev/null)"
  elif [ -n "$r" ]; then done_with "$r" "$(jq -r '.why // ""' <<< "$a")"
  else done_with failed "the update ended without a result (exit $rc)"; fi
}
serve() {
  local kind f why j svc now
  mkdir -p "$REQ" "$UP" || exit 2; chmod 700 "$UP"
  exec 8>"$UP/lock"; flock -w 20 8 || { say "another request is being answered"; exit 0; }
  [ -s "$UP/state.json" ] && jq -e . "$UP/state.json" >/dev/null 2>&1 || echo '{}' > "$UP/state.json"
  for kind in check update; do
    [ -e "$REQ/$kind.json" ] || [ -L "$REQ/$kind.json" ] || continue
    f=$UP/.claim.$kind; rm -rf -- "${UP:?}/.claim.${kind:?}"
    # a rename never follows a link; whatever it is, it leaves the folder, else the path unit starts this again and again
    mv -T -- "$REQ/$kind.json" "$f" || { rm -rf -- "${REQ:?}/${kind:?}.json"; continue; }
    now=$(date +%s); why=$(judge_request "$f" "$kind" "$now" "$UP/state.json"); j=
    [ "$why" = ok ] && j=$(jq -c . "$f")
    rm -rf -- "${UP:?}/.claim.${kind:?}"
    if [ "$why" != ok ]; then
      say "refused $kind: $why"; echo "$(date '+%F %T') refused $kind: $why" >> "$UP/requests.log"
      up_jq --arg k "$kind" --arg w "$why" --argjson t "$now" '.refused = {kind: $k, why: $w, at: $t}'; write_summary; continue
    fi
    svc=$(jq -r '.service // ""' <<< "$j")
    echo "$(date '+%F %T') $kind $svc by $(jq -r '.user // "the network (no Access user)"' <<< "$j")" >> "$UP/requests.log"; say "$kind $svc"
    up_jq --argjson r "$j" --argjson t "$now" '.request = {id: $r.id, kind: $r.kind, service: $r.service, at: $r.at, picked: $t, state: "running"} | .seen = ([$r.id] + (.seen // []) | .[:50])'
    write_summary
    case $kind in check) do_check;; update) do_update "$svc";; esac
  done
  tail -n 1000 "$UP/requests.log" > "$UP/.log" 2>/dev/null && mv -f "$UP/.log" "$UP/requests.log"
  return 0
}

# ---- the summary ----------------------------------------------------------------------------------------------------------------------------
# clean: text from commits, checks and reports for a page: no control characters, no host paths (a release becomes "version <short>"), no long tokens, 200 characters
CLEAN='def clean: if . == null then null else tostring | gsub("[\\x{00}-\\x{1f}\\x{7f}]"; " ") | gsub("\\S*/releases/(?<s>[0-9a-f]{8})[0-9a-f]*"; "version \(.s)")
  | gsub("/(mnt|home|tmp|var|run|root|etc|usr|opt|srv|data)(/[^\\s,;)\"]*)?"; "[path]") | gsub("[A-Za-z0-9_-]{41,}"; "[...]") | .[:200] end;'
# commits REPO RANGE...: [{sha, date, title}] (at most N, 50)
commits() {
  local r=$1; shift
  git -C "$r" log -n "${N:-50}" --format='%H%x1f%cs%x1f%s' "$@" -- 2>/dev/null \
    | jq -cRn "$CLEAN"' [inputs | split("\u001f") | select(length >= 3) | {sha: .[0][:8], date: .[1], title: (.[2:] | join(" ") | clean)}]'
}
one_commit() {   # one_commit SHA -> {sha, date, title}, without a title when neither clone knows it, null without a sha
  local r c
  [ -n "$1" ] || { echo null; return; }
  for r in "$DROOT/repo" "$GATE/repo"; do c=$(N=1 commits "$r" "$1"); [ -n "$c" ] && [ "$c" != "[]" ] && { jq -c '.[0]' <<< "$c"; return; }; done
  echo "{\"sha\":\"${1:0:8}\",\"date\":null,\"title\":null}"
}
slurp() { jq -ce . "$1" 2>/dev/null || echo "$2"; }          # slurp FILE DEFAULT
waiting_json() {   # the changes on main-stage that main does not have, and what the gate says about them
  local r=$GATE/repo s m st n=0 list='[]' prog=null can
  s=$(git -C "$r" rev-parse -q --verify 'origin/main-stage^{commit}' 2>/dev/null); m=$(git -C "$r" rev-parse -q --verify 'origin/main^{commit}' 2>/dev/null)
  st=$(slurp "$GATE/state.json" '{}'); can=$(slurp "$GATE/cannot.json" null); checking && prog=$(slurp "$GATE/progress.json" null)
  if [ -n "$s" ] && [ -n "$m" ]; then n=$(git -C "$r" rev-list --count "$m..$s" 2>/dev/null || echo 0); list=$(commits "$r" "$m..$s"); fi
  jq -cn --arg s "$s" --argjson n "${n:-0}" --argjson list "${list:-[]}" --argjson prog "$prog" --argjson can "$can" \
    --argjson j "$(jq -c --arg s "$s" '.judged[$s] // null' <<< "$st")" --argjson last "$(slurp "$GATE/last.json" null)" "$CLEAN"'
    ({sha: $s[:8], count: $n, changes: $list}) as $b
    | if $prog != null then $b + {state: "checking", sha: $prog.sha[:8], step: $prog.step, of: $prog.of, name: ($prog.name | clean), started: $prog.started, since: $prog.at}
      elif $n == 0 then $b + {state: "none"}
      elif $j.verdict == "FAIL" or ($j.verdict == "PASS" and $j.note != null) then $b + {state: "refused", why: (if $j.verdict == "FAIL" then $j.desc else $j.note end | clean), at: $j.at}
        + (if $last.sha == $s then {checks: [$last.checks[]? | {name: (.name | clean), result: (.result | clean), sec}]} else {} end)
      elif $can.sha == $s then $b + {state: "cannot", why: ($can.reason | clean), at: $can.at}
      elif $j.verdict == "PASS" then $b + {state: "waiting", why: "passed; main gets it with the next look"}
      else $b + {state: "waiting"} end'
}
service_json() {   # service_json SERVICE TARGET DEPLOY_STATE
  local c src sha= run=false b=null list='[]' repo=$DROOT/repo
  c=$(console_of "$1"); running "$c" && run=true
  src=$(app_source "$c"); [ -n "$src" ] && sha=$(commit_of "$src")
  if [ -n "$sha" ] && [ -n "$2" ]; then
    b=$(git -C "$repo" rev-list --count "$sha..$2" 2>/dev/null); [ -n "$b" ] && list=$(commits "$repo" "$sha..$2") || b=null
  fi
  jq -cn --arg w "$1" --arg t "$2" --argjson run "$run" --argjson c "$(one_commit "$sha")" --argjson b "$b" --argjson l "${list:-[]}" --argjson st "$3" "$CLEAN"'
    ($st.services[$w] // {}) as $s
    | {id: $w, running: $run, commit: $c, behind: $b, changes: $l, pending_since: ($s.pending_since | if . == null then null else (tonumber? // null) end),
       hold: (if $st.watch[$w].busy == 1 then ($st.watch[$w].why | clean) else null end),
       failed: (if $t != "" and $s.failed == $t then ($s.rollback.why // "its checks failed" | clean) else null end)}'
}
summary_json() {
  local st ust target dep=null rows upd u live=0 req
  st=$(slurp "$DEPLOY_OPS/state.json" '{}'); ust=$(slurp "$UP/state.json" '{}')
  target=$(jq -r '.gate.target // ""' <<< "$st"); is_sha "$target" || target=
  [ -s "$DEPLOY_OPS/progress.json" ] && held "$DEPLOY_OPS/lock" && dep=$(slurp "$DEPLOY_OPS/progress.json" null)
  rows=$(for u in creative survival hub; do service_json "$u" "$target" "$st"; done | jq -cs .)
  upd=$(while read -r u; do
      jq -c --argjson f "$(one_commit "$(jq -r .from <<< "$u")")" --argjson c "$(one_commit "$(jq -r .to <<< "$u")")" "$CLEAN"' {service, from: $f, to: $c, at, sec, result, why: (.why | clean), by}' <<< "$u"
    done < <(jq -c '.updates[:5][]?' <<< "$st") | jq -cs .)
  held "$UP/lock" && live=1
  req=$(jq -c --argjson live "$live" "$CLEAN"' .request | if . == null then null else {id, kind, service, picked, state, result, why: (.why | clean), ended}
    | if .state == "running" and $live == 0 then . + {state: "done", result: "failed", why: "stopped before it ended"} else . end end' <<< "$ust")
  jq -n --argjson at "$(date +%s)" --argjson rows "$rows" --argjson tg "$(one_commit "$target")" --arg t "$target" --argjson st "$st" --argjson w "$(waiting_json)" --argjson dep "$dep" \
    --argjson upd "$upd" --argjson req "$req" --argjson ust "$ust" "$CLEAN"'
    {v: 1, at: $at, services: $rows,
     target: (if $tg == null then null else $tg + {gated: ($st.gate.target_gated == true),
       smoke: ($st.releases[$t].smoke | if . == null then null else {result, step: (.step | clean), why: (.why | clean)} end)} end),
     main_unchecked: ($st.gate.tip_gated == false), waiting: $w,
     deploy: (if $dep == null then null else {service: $dep.service, step: ($dep.step | clean), by: $dep.by, started: $dep.started} end),
     updates: $upd, request: $req, refused: ($ust.refused | if . == null then null else {kind, why: (.why | clean), at} end)}'
}
write_summary() {
  local t; mkdir -p "$PUB" || return 1
  t=$(mktemp "$PUB/.summary.XXXXXX") && summary_json > "$t" && jq -e '.v == 1' "$t" >/dev/null 2>&1 && chmod 644 "$t" && mv -f "$t" "$PUB/summary.json" \
    || { [ -z "${t:-}" ] || rm -f "$t"; say "summary not written" >&2; return 1; }
}

# ---- the units ------------------------------------------------------------------------------------------------------------------------------
install_all() {
  local dir=${UPDATE_UNIT_DIR:-} src=$UHERE/../../deploy/systemd u new=0
  if [ -z "$dir" ]; then [ "$ROOT" = "$LIVE_OPS" ] || { say "not the live ops folder: units not installed"; return 1; }; dir=${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user; fi
  mkdir -p "$REQ" "$PUB" "$UP" "$dir" || return 1; chmod 700 "$REQ" "$UP"; chmod 755 "$PUB"
  for u in "${UNITS[@]}"; do cmp -s "$src/$u" "$dir/$u" || { install -m 644 "$src/$u" "$dir/$u" || return 1; new=1; say "$u put in place"; }; done
  [ "$new" = 0 ] || user_units daemon-reload || return 1
  if user_units is-failed --quiet aip-update.path; then user_units reset-failed aip-update.path aip-update.service; user_units start aip-update.path || return 1; fi
  [ "$new" = 0 ] && user_units is-enabled --quiet aip-update.path && return 0         # (stopped by hand but enabled: left alone)
  user_units enable --now aip-update.path && { [ "$new" = 0 ] || user_units restart aip-update.path; }
}

# ---- selftest: requests and the summary on fixtures in a temp dir, offline; docker and systemctl are stubs ------------------------------------
uselftest() {
  local tmp ok=0 bad=0; tmp=$(mktemp -d) || exit 1; trap "rm -rf '$tmp'" EXIT
  t() { if eval "$2"; then ok=$((ok + 1)); else bad=$((bad + 1)); echo "FAIL: $1" >&2; fi; }
  ROOT=$tmp/ops; REQ=$ROOT/requests; PUB=$ROOT/public; UP=$ROOT/update; GATE=$ROOT/gate; DEPLOY_OPS=$ROOT/deploy; DROOT=$tmp/deploy
  mkdir -p "$REQ" "$UP" "$GATE" "$DEPLOY_OPS" "$DROOT"; echo '{}' > "$UP/state.json"
  local now f=$tmp/f s; now=$(date +%s)
  local u='{"v":1,"kind":"update","service":"hub","at":'$now',"id":"0123456789abcdef"}' c='{"v":1,"kind":"check","at":'$now',"id":"0123456789abcdef","user":"a.b@example.com"}'
  q() { printf '%s' "$2" > "$f"; judge_request "$f" "$1" "$now" "$UP/state.json"; }
  t "known requests are taken"         '[ "$(q update "$u")" = ok ] && [ "$(q check "$c")" = ok ]'
  for s in creative survival all; do t "service $s is taken" '[ "$(q update "${u/hub/$s}")" = ok ]'; done
  for s in test1 '' Hub 'hub;id' '../hub' 'hub\nall'; do t "service '$s' is refused" '[ "$(q update "${u/hub/$s}")" = "not a known request" ]'; done
  t "a check with a service, an update without" '[ "$(q check "${c/check\"/check\",\"service\":\"hub\"}")" = "not a known request" ] && [ "$(q update "${c/check/update}")" = "not a known request" ]'
  t "a kind that is not the file's"    '[ "$(q check "$u")" = "not a known request" ] && [ "$(q update "$c")" = "not a known request" ]'
  t "an unknown key (a commit), a list" '[ "$(q update "${u/\"v\":1/\"v\":1,\"sha\":\"x\"}")" = "not a known request" ] && [ "$(q update "${u/\"hub\"/[\"hub\"]}")" = "not a known request" ]'
  t "a user that is no address"        '[ "$(q check "${c/a.b@/\$(id) }")" = "not a known request" ]'
  t "no JSON, two values, a list"      '[ "$(q update "x")" = "not one JSON object" ] && [ "$(q update "$u $u")" = "not one JSON object" ] && [ "$(q update "[]")" = "not one JSON object" ] && [ "$(q update "")" = "not one JSON object" ]'
  t "oversized is refused"             '[[ $(q update "$u$(printf "%1100s" " ")") == over* ]]'
  t "old by its time"                  '[[ $(q update "${u/$now/$((now - 601))}") == older* ]] && [ "$(q update "${u/$now/$((now - 590))}")" = ok ]'
  t "old by the file's time"           'printf "%s" "$u" > "$f"; touch -d "11 minutes ago" "$f"; [[ $(judge_request "$f" update "$now" "$UP/state.json") == older* ]]'
  t "from the future is refused"       '[ "$(q update "${u/$now/$((now + 120))}")" = "from the future" ]'
  q update "$u" >/dev/null; ln -s "$f" "$tmp/link"; mkfifo "$tmp/fifo"
  t "a link, a folder, a pipe"         '[ "$(judge_request "$tmp/link" update "$now" "$UP/state.json")" = "a link" ] && [ "$(judge_request "$tmp" update "$now" "$UP/state.json")" = "not a regular file" ] && [ "$(judge_request "$tmp/fifo" update "$now" "$UP/state.json")" = "not a regular file" ]'
  echo "{\"seen\":[\"0123456789abcdef\"],\"request\":{\"picked\":$((now - 100))}}" > "$UP/state.json"
  t "a repeated one is refused"        '[ "$(q update "$u")" = repeated ]'
  echo "{\"request\":{\"picked\":$((now - 29))}}" > "$UP/state.json"; t "29 s after the one before: refused" '[[ $(q update "$u") == less* ]]'
  echo "{\"request\":{\"picked\":$((now - 30))}}" > "$UP/state.json"; t "30 s after: taken" '[ "$(q update "$u")" = ok ]'
  # whole runs of serve(): the folder is empty afterwards whatever was in it
  echo '{}' > "$UP/state.json"
  ( write_summary() { :; }; do_update() { echo "update $1" >> "$tmp/did"; done_with ok x; }; do_check() { echo check >> "$tmp/did"; }
    echo secret > "$tmp/target"; ln -s "$tmp/target" "$REQ/update.json"; serve; mkdir "$REQ/update.json"; serve; ln -s "$tmp/gone" "$REQ/check.json"; serve
    printf '%s' "$u" > "$REQ/update.json"; serve; printf '%s' "$u" > "$REQ/update.json"; serve; printf '%s' "${c/0123/ffff}" > "$REQ/check.json"; serve ) > "$tmp/serve.log" 2>&1
  t "served: one update, the rest refused" '[ "$(cat "$tmp/did")" = "update hub" ] && [ "$(grep -c refused "$UP/requests.log")" = 5 ]'
  t "served: folder empty, link target kept" '[ -z "$(ls -A "$REQ")" ] && [ "$(cat "$tmp/target")" = secret ]'
  t "log: time, kind and user"         'grep -Eq "^[0-9-]+ [0-9:]+ update hub by the network" "$UP/requests.log"'
  # the summary: A runs, B is the gated target, C waits on main-stage
  local g="git -C $tmp/r -c user.name=t -c user.email=t@t -c commit.gpgsign=false" A B C
  git init -q "$tmp/r"; $g commit -q --allow-empty -m A; A=$($g rev-parse HEAD); $g commit -q --allow-empty -m 'B <img src=x> /mnt/data/secret/place'; B=$($g rev-parse HEAD); $g commit -q --allow-empty -m C; C=$($g rev-parse HEAD)
  $g update-ref refs/remotes/origin/main "$B"; $g update-ref refs/remotes/origin/main-stage "$C"; ln -s "$tmp/r" "$DROOT/repo"; ln -s "$tmp/r" "$GATE/repo"
  running() { true; }; app_source() { echo "$DROOT/releases/$A"; }
  jq -n --arg b "$B" --arg a "$A" --arg p "$DROOT/releases/$A" '{gate: {tip: $b, tip_gated: true, target: $b, target_gated: true},
    services: {hub: {sha: $a, path: $p, previous: $p, failed: $b, rollback: {to: $p, why: "c mounts \($p), not /home/x/y"}}},
    updates: [{service: "hub", from: $a, to: $b, at: 5, sec: 60, result: "rollback", why: "c mounts \($p)", by: "timer"}], releases: {($b): {smoke: {result: "ok"}}}}' > "$DEPLOY_OPS/state.json"
  echo '{"judged":{}}' > "$GATE/state.json"; echo '{}' > "$UP/state.json"
  sm() { write_summary; jq -r "$1" "$PUB/summary.json"; }
  t "summary: behind, titles, target"  '[ "$(sm "[.services[0].commit.title, .services[0].behind, .target.sha, .target.gated, .target.smoke.result] | join(\" \")")" = "A 1 ${B:0:8} true ok" ]'
  t "summary: waiting"                 '[ "$(sm "[.waiting.state, .waiting.count, .waiting.changes[0].title] | join(\" \")")" = "waiting 1 C" ]'
  t "summary: the failed version and why" '[ "$(sm ".services[2].failed")" = "c mounts version ${A:0:8}, not [path]" ] && [ "$(sm ".services[0].failed")" = null ]'
  t "summary: the history"             '[ "$(sm ".updates[0] | [.service, .from.title, .to.sha, .result, .why] | join(\" \")")" = "hub A ${B:0:8} rollback c mounts version ${A:0:8}" ]'
  echo "{\"sha\":\"$C\",\"step\":3,\"of\":5,\"name\":\"bot host tests\",\"started\":7,\"at\":9}" > "$GATE/progress.json"; : > "$GATE/lock"
  t "summary: a gate that died is not running" '[ "$(sm .waiting.state)" = waiting ]'
  ( flock 9; exec sleep 30 ) 9>"$GATE/lock" & local h=$!; sleep 0.3
  t "summary: being checked, step"     '[ "$(sm "[.waiting.state, .waiting.step, .waiting.of, .waiting.started] | join(\" \")")" = "checking 3 5 7" ]'
  ( UPDATE_SYSTEMCTL=false; do_check ) >/dev/null
  t "check: already running, says where" '[[ $(jq -r "[.request.result, .request.why] | join(\" \")" "$UP/state.json") == "already the checks already run: check 3 of 5 (bot host tests), since "* ]]'
  kill "$h"; wait "$h" 2>/dev/null; rm -f "$tmp/ops/gate/progress.json"
  local POLL; fake() { echo "$(date +%s) $POLL ${C:0:8} x" > "$GATE/last-poll"; }
  for s in "none:equal no change is waiting" "none:judged the newest change" "judge the check could not run"; do
    POLL=${s%% *}; ( UPDATE_SYSTEMCTL=fake; do_check ) >/dev/null; t "check: ${s%% *}" '[[ $(jq -r .request.why "$UP/state.json") == "${s#* }"* ]]'; done
  echo "{\"sha\":\"$C\",\"key\":\"disk\",\"reason\":\"only 3 GB free\",\"at\":4}" > "$GATE/cannot.json"
  t "summary: cannot run, why"         '[ "$(sm "[.waiting.state, .waiting.why] | join(\" \")")" = "cannot only 3 GB free" ]'
  echo "{\"judged\":{\"$C\":{\"verdict\":\"FAIL\",\"desc\":\"npm test failed (exit 1)\",\"at\":4}}}" > "$GATE/state.json"
  echo "{\"sha\":\"$C\",\"log\":\"/mnt/x.log\",\"checks\":[{\"name\":\"npm-test\",\"result\":\"fail\",\"sec\":4,\"detail\":\"raw log text\"}]}" > "$GATE/last.json"
  t "summary: refused, which check, why" '[ "$(sm "[.waiting.state, .waiting.why, .waiting.checks[0].name, .waiting.checks[0].result] | join(\" \")")" = "refused npm test failed (exit 1) npm-test fail" ]'
  echo '{"request":{"id":"0123456789abcdef","kind":"update","service":"hub","picked":5,"state":"running","user":"who@example.com"}}' > "$UP/state.json"
  t "summary: a killed request has an end" '[ "$(sm "[.request.state, .request.result] | join(\" \")")" = "done failed" ]'
  t "summary: no paths, logs or users" '! grep -Eq "/mnt|/home|/tmp|raw log|example.com|secret" "$PUB/summary.json" && [ "$(stat -c %a "$PUB/summary.json")" = 644 ]'
  # the units
  UPDATE_UNIT_DIR=$tmp/units; UPDATE_SYSTEMCTL=calls
  calls() { echo "$*" >> "$tmp/calls"; case $1 in is-failed) return 1;; is-enabled) [ -e "$tmp/enabled" ];; enable) touch "$tmp/enabled";; esac; }
  install_all >/dev/null; local n1; n1=$(grep -c 'enable --now' "$tmp/calls"); : > "$tmp/calls"; install_all > "$tmp/again"
  t "install: units in place and on; again = no change" '[ "$n1" = 1 ] && cmp -s "$UPDATE_UNIT_DIR/aip-update.path" "$UHERE/../../deploy/systemd/aip-update.path" && [ ! -s "$tmp/again" ] && ! grep -Eq "daemon-reload|enable --now|start" "$tmp/calls"'
  echo "update-request selftest: $ok ok, $bad failed"; [ "$bad" = 0 ]
}

case $UMODE in
  "") serve;;
  --summary) write_summary;;
  --install) install_all;;
  --selftest) uselftest;;
  *) sed -n 2,12p "$0"; exit 2;;
esac
