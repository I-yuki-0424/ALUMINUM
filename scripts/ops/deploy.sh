#!/usr/bin/env bash
# scripts/ops/deploy.sh [--dry-run|--selftest|--prepare|--update SERVICE]   the standing services follow main by themselves (owner 2026-12-11, docs/implemented/OPS-GATE-DEPLOY-v1.md).
# A user timer (deploy/systemd/aip-deploy.timer, every 5 min) runs this. Blue/green: every deployed commit becomes a release
# /mnt/data/forgeaip-play/deploy/releases/<sha> (a detached worktree of the deploy clone, its own node_modules: hard links of the previous release's when
# package-lock.json is the same, else npm ci in docker; rust/aipbot/bin/aipbot by scripts/bot/ensure.sh; tests/test_modules_load_pure.js must pass), then the
# symlink deploy/current -> the release. The containers mount the release's real path (never the symlink).
# WHICH commit: the newest commit of main with the status `aip-gate` = success that is newer than the current release (GitHub; the gate's state.json when
# GitHub does not answer). None: the current release stays, and the run says so (never back to an older commit).
# Per standing world (creative, survival): its bot host + console move to that release (`AIP_REPO=<release> <release>/scripts/t26/<world>.sh
# restart-console`) unless a job is WORKING: state "running" (console-data/<world>/state.json or the console's view) with a bot online and progress within
# DEPLOY_STUCK (30 min). A job with every bot offline or without progress holds nothing; a working one holds at most DEPLOY_MAX_WAIT (1 h) since the
# world first fell behind. Then the hub (scripts/t26/console.sh hub).
# A world whose containers are not running is left alone (the owner stopped it). Checks after each restart: the /app mount is the release; the hub
# answers /api/worlds 200 on the tailnet and lists the world up; a request with a proxy header and no Access assertion to 127.0.0.1:3020 gets 403 (and
# the same request without the header 200); `ss -ltn` shows no new listener outside loopback and the tailnet. A failed check rolls that service back to
# the /app source it had before (a release, or the developer checkout at the first cut-over) and the sha is not tried again for it.
# Test worlds (containers of slot 1..9) nobody uses (no player online, no harness container on the world's network) for DEPLOY_TEST_IDLE (2 h) are
# stopped (`docker stop` by name: world volume and data kept). The other containers are only listed (scripts/ops/status.sh, written to
# ops/deploy/status.json by every run). The newest DEPLOY_KEEP (3) releases are kept, and every release a container still mounts or a rollback needs.
# State and reports: /mnt/data/forgeaip-play/ops/deploy (state.json, last.json, status.json, runs/<time>.log).   --prepare: make the release and
# `current`, restart nothing.
# --update creative|survival|hub|all: the Update page's button (scripts/ops/update-request.sh): that service moves to the newest GATED commit at once, without the
# wait for jobs; same lock, checks and rollback; a version that failed its checks before may be tried again. Its outcome is ops/deploy/answer.json.
# Before anything moves, scripts/ops/smoke.sh of the new release runs once per release (0 ok, 1 = not installed, 2 or no such file = "untested").
# While services move, ops/deploy/progress.json says what is happening; ops/public/summary.json (update-request.sh --summary) is what the page reads.
# A stand-in (scripts/ops/update-e2e.sh) sets DEPLOY_PREFIX and with it every one of DEPLOY_HUB, _LOOP, _DATA, _URL, _DEV, _ROOT, _OPS: it never sees the live containers.
set -uo pipefail
URL=${DEPLOY_URL:-https://github.com/I-yuki-0424/ALUMINUM.git}
DROOT=${DEPLOY_ROOT:-/mnt/data/forgeaip-play/deploy}
OPS=${DEPLOY_OPS:-/mnt/data/forgeaip-play/ops/deploy}
DEV=${DEPLOY_DEV:-/home/coder/projects/ALUMINUM}
MAX_WAIT=${DEPLOY_MAX_WAIT:-3600}
STUCK=${DEPLOY_STUCK:-1800}
TEST_IDLE=${DEPLOY_TEST_IDLE:-7200}
GH_REPO=I-yuki-0424/ALUMINUM
GATE_STATE=${GATE_ROOT:-/mnt/data/forgeaip-play/ops/gate}/state.json
OPS_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
KEEP=${DEPLOY_KEEP:-3}
TAILNET=100.77.246.23
PREFIX=${DEPLOY_PREFIX:-fabric121}                        # the standing containers' name prefix; another one = a stand-in: no test worlds, no status.json, no live unit
HUB=${DEPLOY_HUB:-http://$TAILNET:3034}
LOOP=${DEPLOY_LOOP:-http://127.0.0.1:3020}
DATA=${DEPLOY_DATA:-/mnt/data/forgeaip-play}
standin() { [ "$PREFIX" != fabric121 ]; }
NPM_IMG=node:20-slim
export GIT_LFS_SKIP_SMUDGE=1 XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/1000} DOCKER_HOST=${DOCKER_HOST:-unix:///run/user/1000/docker.sock}

say() { echo "[deploy $(date '+%F %T')] $*"; }
die() { echo "deploy: $*" >&2; exit 2; }
valid_root() { [[ $1 =~ ^/[A-Za-z0-9._/-]+$ && $1 != *..* ]]; }
is_sha() { [[ $1 =~ ^[0-9a-f]{40}$ ]]; }

# the containers of each service (the console's /app mount says which code runs)
console_of() { case $1 in creative) echo "$PREFIX-console-creative";; survival) echo "$PREFIX-console-survival-hard";; hub) echo "$PREFIX-console";; esac; }
bothost_of() { case $1 in creative) echo "$PREFIX-aipbot-creative";; survival) echo "$PREFIX-aipbot-survival";; esac; }
datadir_of() { case $1 in creative) echo "$DATA/creative121/console-data/creative";; survival) echo "$DATA/survival121/console-data/survival";; esac; }

# ---- decision logic (pure: used by the run and by --selftest) -------------------------------------------------------------------------------
# gated_of_state GATE_STATE_JSON: the commits the gate passed (its own record)
gated_of_state() { jq -r '.judged // {} | to_entries[] | select(.value.verdict == "PASS") | .key' "$1" 2>/dev/null; }
# gated_of_history ANSWER: the commits with aip-gate = success in GitHub's history answer; exit 1 when it is not such an answer
gated_of_history() {
  jq -e '.data.repository.ref.target.history.nodes | type == "array"' <<< "$1" >/dev/null 2>&1 || return 1
  jq -r '.data.repository.ref.target.history.nodes[] | select(.status.context.state == "SUCCESS") | .oid' <<< "$1"
}
# pick_target CANDIDATES GATED CURRENT: the newest candidate (file, newest first: the commits of main after CURRENT) that is in GATED (file), else CURRENT
pick_target() { local c; c=$(grep -Fxf "$2" "$1" | head -1); echo "${c:-$3}"; }
# classify_jobs STATE_JSON LIVE PREV NOW STUCK: does a job of this world hold the deploy? LIVE = {ok, bots:[{name,state}], jobs:[{id,state,bots,fp}]} (the
# console's view; fp = the job's progress counters), PREV = the record this printed last time. Prints {busy, since, why, jobs:{id:{fp,since,verdict}}}:
# offline (no bot of the job online) and stuck (fp unchanged for STUCK s) hold nothing; working holds; unknown (no live view, unreadable state) holds.
classify_jobs() {
  local state; state=$(jq -c '{jobs: [.jobs[]? | select(.state == "running") | {id, bots: (.bots // [])}]}' "$1" 2>/dev/null) || state=
  [ -n "$state" ] || state='{"unreadable":true,"jobs":[]}'
  jq -cn --argjson st "$state" --argjson live "$2" --argjson prev "$3" --argjson now "$4" --argjson stuck "$5" '
    ($live.ok == true) as $ok
    | [$live.bots[]? | select(.state == "online") | .name] as $on
    | [$live.jobs[]? | select(.state == "running")] as $lj
    | ([$st.jobs[].id] + [$lj[].id] | unique) as $ids
    | (reduce $ids[] as $id ({};
        ($prev.jobs[$id] // null) as $p
        | ([$lj[] | select(.id == $id)][0]) as $l
        | (([$st.jobs[] | select(.id == $id) | .bots[]] + ($l.bots // [])) | unique) as $bots
        | .[$id] = (
            if $ok | not then {fp: $p.fp, since: ($p.since // $now), verdict: "unknown"}
            elif ([$bots[] | select(. as $b | $on | index($b))] | length) == 0 then
              {fp: null, since: (if $p.verdict == "offline" then $p.since else $now end), verdict: "offline"}
            else (([$live.jobs[]? | select(.id == $id) | .fp][0] // "") | tostring) as $fp
              | (if $p.fp == $fp then $p.since else $now end) as $since
              | {fp: $fp, since: $since, verdict: (if $now - $since >= $stuck then "stuck" else "working" end)}
            end))) as $jobs
    | ($st.unreadable == true or any($jobs[]; .verdict == "working" or .verdict == "unknown")) as $busy
    | {busy: (if $busy then 1 else 0 end),
       since: (if $busy | not then null elif $prev.busy == 1 then $prev.since else $now end),
       why: ((if $st.unreadable == true then ["state.json unreadable"] else [] end) + [$jobs | to_entries[] | "\(.key) \(.value.verdict)"] | join(", ")),
       jobs: $jobs}'
}
# progress_fp JOB_DETAIL: the counters that move when a job gets on (not `leased`: claims taken and given back are no progress)
progress_fp() { jq -cS '[((.progress // null) | if type == "object" then del(.leased) else . end), .pit.done, .pit.round]' <<< "$1" 2>/dev/null || echo null; }
# players_of RCON_LIST_ANSWER: the number of players online, or nothing
players_of() { sed 's/\x1b\[[0-9;]*m//g' <<< "$1" | sed -n 's/.*There are \([0-9][0-9]*\) of a max.*/\1/p' | head -1; }
# test_decision IN_USE IDLE_SINCE NOW MAX -> keep | stop   (IN_USE: empty = nobody, else who)
test_decision() { [ -z "$1" ] && [ $(( $3 - $2 )) -ge "$4" ] && { echo stop; return; }; echo keep; }
# decision BUSY(0|1) PENDING_SINCE NOW MAX_WAIT -> deploy | wait | deploy-forced
decision() {
  [ "$1" = 0 ] && { echo deploy; return; }
  [ $(( $3 - $2 )) -ge "$4" ] && { echo deploy-forced; return; }
  echo wait
}
# smoke_verdict EXIT_CODE OUTPUT -> {result: ok|failed|untested, step, why} (the last line of smoke.sh: `SMOKE OK ...` or `SMOKE FAIL <step>: <why>`)
smoke_verdict() {
  local line step= why=; line=$(grep -v '^[[:space:]]*$' <<< "$2" | tail -1)
  case $1 in
    0) echo '{"result":"ok"}'; return;;
    1) if [[ $line =~ ^SMOKE\ FAIL\ ([^:]{1,60}):\ *(.*)$ ]]; then step=${BASH_REMATCH[1]}; why=${BASH_REMATCH[2]}; else step=unknown; why="no SMOKE FAIL line"; fi
       jq -cn --arg s "$step" --arg w "${why:0:200}" '{result: "failed", step: $s, why: $w}';;
    *) jq -cn --arg w "$([ "$1" = none ] && echo "this version has no smoke test" || echo "the smoke test could not run (exit $1)")" '{result: "untested", why: $w}';;
  esac
}
# pending_since OLD_PENDING NOW: the time the service first fell behind (kept while it stays behind, so newer releases do not restart the clock)
pending_since() { [[ ${1:-} =~ ^[0-9]+$ ]] && [ "$1" -gt 0 ] && echo "$1" || echo "$2"; }
# rollback_target PREVIOUS_APP_SOURCE: where a failed service goes back to (the developer checkout when it had none)
rollback_target() { [ -n "${1:-}" ] && [ -d "$1" ] && echo "$1" || echo "$DEV"; }
# prune_list RELEASES_DIR KEEP IN_USE...: the release dirs to delete (newest KEEP by .ready time kept, and every one in IN_USE)
prune_list() {
  local dir=$1 keep=$2; shift 2
  local -A use=(); local u; for u in "$@"; do [ -n "$u" ] && use[${u%/}]=1; done
  local i=0 r
  while read -r r; do
    [ -n "$r" ] || continue; r=${r%/}; i=$((i + 1))
    [ "$i" -le "$keep" ] && continue
    [ -n "${use[$r]:-}" ] && continue
    echo "$r"
  done < <(for r in "$dir"/*/; do r=${r%/}; is_sha "${r##*/}" || continue; printf '%s %s\n' "$(stat -c %Y "$r/.ready" 2>/dev/null || echo 0)" "$r"; done | sort -rn | cut -d' ' -f2-)
}
# outside_listeners: the listening addresses of `ss -ltnH` that are neither loopback nor the tailnet (one per line, sorted)
outside_listeners() {
  awk '{print $4}' | while read -r a; do
    local h=${a%:*}; h=${h#[}; h=${h%]}; h=${h%%%*}
    case $h in 127.*|::1|"$TAILNET"|fd7a:115c:a1e0:*) ;; *) echo "$a";; esac
  done | LC_ALL=C sort -u
}
# new_listeners BEFORE_FILE AFTER_FILE: listeners outside loopback/tailnet that appeared
new_listeners() { LC_ALL=C comm -13 <(outside_listeners < "$1") <(outside_listeners < "$2"); }

# ---- state ----------------------------------------------------------------------------------------------------------------------------------
st_init() { [ -f "$STATE" ] || echo '{"services":{},"releases":{}}' > "$STATE"; }
st_jq() { local t; t=$(mktemp "$OPS/.state.XXXXXX") && jq "$@" "$STATE" > "$t" && mv -f "$t" "$STATE" || { rm -f "$t"; say "state.json not updated"; return 1; }; }
st_get() { jq -r --arg w "$1" ".services[\$w].$2 // empty" "$STATE"; }
st_set() { st_jq --arg w "$1" --arg k "$2" --arg v "$3" '.services[$w][$k] = $v'; }
# step SERVICE WHAT: what this run is doing, for the page (only runs that move something say so; main removes the file at the end)
step() {
  [ "$DRY" = 1 ] && return 0
  jq -n --arg w "$1" --arg s "$2" --arg sha "${TARGET:-}" --arg by "$([ "$MODE" = request ] && echo request || echo timer)" --argjson t0 "$T0" --argjson t "$(date +%s)" \
    '{service: $w, step: $s, sha: $sha, by: $by, started: $t0, at: $t}' > "$OPS/.progress.$$" && mv -f "$OPS/.progress.$$" "$OPS/progress.json"
  summary
}
summary() { "$OPS_DIR/update-request.sh" --summary "$(dirname "$OPS")" >/dev/null 2>&1 9>&-; return 0; }
# record SERVICE FROM_SHA TO_SHA SECONDS RESULT WHY: one line of the history the page shows (newest first, 20 kept)
record() {
  st_jq --arg w "$1" --arg f "$2" --arg t "$3" --argjson sec "$4" --arg r "$5" --arg why "$6" --arg by "$([ "$MODE" = request ] && echo request || echo timer)" --argjson at "$(date +%s)" \
    '.updates = ([{service: $w, from: $f, to: $t, at: $at, sec: $sec, result: $r, why: $why, by: $by}] + (.updates // []) | .[:20])'
}
# outcome RESULT WHY: the outcome of --update (the newest wins; nothing outside that mode)
outcome() { [ "$MODE" = request ] && [ "$DRY" = 0 ] || return 0; jq -n --arg r "$1" --arg w "$2" --argjson t "$(date +%s)" '{result: $r, why: $w, at: $t}' > "$OPS/answer.json"; }
# commit_of APP_SOURCE: a release names its commit; a checkout has a HEAD; a copy or a removed directory has neither (nothing printed)
commit_of() {
  [[ $1 =~ /releases/([0-9a-f]{40})$ ]] && { echo "${BASH_REMATCH[1]}"; return; }
  [ -e "$1/.git" ] && git -C "$1" rev-parse -q --verify HEAD 2>/dev/null
}
app_source() { docker inspect -f '{{range .Mounts}}{{if eq .Destination "/app"}}{{.Source}}{{end}}{{end}}' "$1" 2>/dev/null; }
running() { [ "$(docker inspect -f '{{.State.Running}}' "$1" 2>/dev/null)" = true ]; }

# ---- the gated commit -----------------------------------------------------------------------------------------------------------------------
gh_history() {
  local q='query($o:String!,$n:String!){repository(owner:$o,name:$n){ref(qualifiedName:"refs/heads/main"){target{... on Commit{history(first:100){nodes{oid status{context(name:"aip-gate"){state}}}}}}}}}'
  timeout 30 gh api graphql -f query="$q" -f o="${GH_REPO%/*}" -f n="${GH_REPO#*/}" 2>/dev/null
}
gated_list() {   # gated_list OUT_FILE: the commits with aip-gate = success; GATED_FROM says who answered
  local j l; j=$(gh_history) || j=
  if l=$(gated_of_history "$j"); then GATED_FROM=github; else l=; GATED_FROM=gate-state; fi
  # the gate's own record too: GitHub is asked for the newest 100 commits only, and the gate passed every commit it ever set success on
  printf '%s\n' "$l" "$(gated_of_state "$GATE_STATE")" | grep -E '^[0-9a-f]{40}$' > "$1"; return 0
}
current_sha() { local c; c=$(readlink -f "$DROOT/current" 2>/dev/null) || return 0; is_sha "${c##*/}" && [ -f "$c/.ready" ] && echo "${c##*/}"; }
gated_target() {   # gated_target REPO CURRENT_SHA GATED_OUT -> sets TIP TARGET (empty: nothing to deploy) TIP_GATED GATED_FROM
  local repo=$1 cur=$2 gated=$3 cand
  TIP=$(git -C "$repo" rev-parse -q --verify 'origin/main^{commit}') || return 1
  gated_list "$gated"
  cand=$(mktemp) || return 1
  # only descendants of the current release: a gated commit beside it (merged later without the gate) would take its content away
  if [ -n "$cur" ] && git -C "$repo" cat-file -e "$cur^{commit}" 2>/dev/null; then git -C "$repo" rev-list --topo-order --ancestry-path "$cur..$TIP" > "$cand"
  else git -C "$repo" rev-list --topo-order -n 100 "$TIP" > "$cand"; fi
  TARGET=$(pick_target "$cand" "$gated" "$cur"); rm -f "$cand"
  TIP_GATED=0; grep -qxF "$TIP" "$gated" && TIP_GATED=1
  return 0
}

# ---- what the worlds are doing --------------------------------------------------------------------------------------------------------------
live_view() {   # live_view WORLD -> {ok, bots, jobs with the progress counters (fp)} from its console through the hub (read only)
  local base="$HUB/w/$1/api" s id d fps='{}'
  s=$(curl -sf --max-time 8 "$base/state") && jq -e '(.bots | type) == "array" and (.jobs | type) == "array"' <<< "$s" >/dev/null 2>&1 || { echo '{"ok":false}'; return 0; }
  for id in $( { jq -r '.jobs[]? | select(.state == "running") | .id' <<< "$s"; jq -r '.jobs[]? | select(.state == "running") | .id' "$(datadir_of "$1")/state.json" 2>/dev/null; } | grep -E '^j[0-9]{1,9}$' | sort -u); do
    d=$(curl -sf --max-time 8 "$base/jobs/$id") || d='{}'
    fps=$(jq -c --arg id "$id" --argjson f "$(progress_fp "$d")" '.[$id] = $f' <<< "$fps")
  done
  jq -c --argjson f "$fps" '{ok: true, bots: [.bots[] | {name, state}], jobs: ([.jobs[] | {id, state, bots}] as $j
    | $j + [$f | keys[] | select(. as $k | [$j[].id] | index($k) | not) | {id: ., state: "gone", bots: []}] | map(. + {fp: ($f[.id] // null)}))}' <<< "$s" || echo '{"ok":false}'
}
observe() {   # observe WORLD STATE_FILE -> the record of classify_jobs for now
  local prev; prev=$(jq -c --arg w "$1" '.watch[$w] // {}' "$2" 2>/dev/null); [ -n "$prev" ] || prev='{}'
  classify_jobs "$(datadir_of "$1")/state.json" "$(live_view "$1")" "$prev" "$(date +%s)" "$STUCK"
}

# ---- test worlds ----------------------------------------------------------------------------------------------------------------------------
test_slots() { docker ps --format '{{.Names}}' | sed -nE 's/^(forgeaip-w[0-9]+(-dev)?|fabric121-(console|aipbot)-test)-([1-9])$/\4/p' | sort -u; }
test_containers() { docker ps --format '{{.Names}}' | grep -E "^(forgeaip-w[0-9]+(-dev)?|fabric121-(console|aipbot)-test)-$1\$"; }
test_server() { test_containers "$1" | grep -E "^forgeaip-w[0-9]+-$1\$" | head -1; }
test_use() {   # test_use N -> who uses test world N (empty = nobody)
  local server out n others mine
  server=$(test_server "$1"); [ -n "$server" ] || return 0          # no server running: nobody can be on it
  out=$(timeout 20 docker exec "$server" rcon-cli list 2>/dev/null); n=$(players_of "$out")
  [ -n "$n" ] || { echo "players unknown (rcon does not answer)"; return 0; }
  [ "$n" = 0 ] || { echo "$n players online"; return 0; }
  mine=$(test_containers "$1"; console_of hub)
  others=$(docker ps --filter "network=${server}_net" --format '{{.Names}}' | grep -vxF "$mine" | xargs)
  [ -z "$others" ] || echo "harness containers: $others"
}
stop_test_world() {   # stop_test_world N: containers by name, watchers and consoles first, the server last; nothing is removed by hand
  local n=$1 server c; server=$(test_server "$n")
  for c in $(test_containers "$n" | grep -vxF "${server:-none}") $server; do say "test world $n unused: docker stop $c"; docker stop -t 60 "$c" >/dev/null || say "docker stop $c failed"; done
  [ -n "$server" ] && docker network disconnect "${server}_net" "$(console_of hub)" >/dev/null 2>&1
  "$OPS_DIR/../t26/worlds.sh" unregister "test$n" >/dev/null 2>&1
  return 0
}
started_of() { date -d "$(docker inspect -f '{{.State.StartedAt}}' "$1" 2>/dev/null)" +%s 2>/dev/null || date +%s; }
# idle_since OLD NEWEST_START NOW IN_USE -> since when the world has been unused: now while used or at first sight, never before its newest container started
idle_since() {
  [ -z "$4" ] && [[ $1 =~ ^[0-9]+$ ]] || { echo "$3"; return; }
  [ "$2" -gt "$1" ] && echo "$2" || echo "$1"
}
tend_test_worlds() {
  local n use since now c t newest; now=$(date +%s)
  for n in $(test_slots); do
    use=$(test_use "$n"); since=$(jq -r --arg n "$n" '.test[$n].since // empty' "$STATE")
    newest=0; for c in $(test_containers "$n"); do t=$(started_of "$c"); [ "$t" -gt "$newest" ] && newest=$t; done
    since=$(idle_since "$since" "$newest" "$now" "$use")
    st_jq --arg n "$n" --argjson s "$since" --arg u "$use" '.test[$n] = {since: $s, use: $u}'
    [ "$(test_decision "$use" "$since" "$now" "$TEST_IDLE")" = stop ] && stop_test_world "$n"
  done
  return 0
}

# ---- the release ----------------------------------------------------------------------------------------------------------------------------
make_release() {   # make_release SHA -> the release dir (ready) or exit 1
  local sha=$1 rel=$DROOT/releases/$1 prev lh plh
  [ -f "$rel/.ready" ] && { echo "$rel"; return 0; }
  [ "$DRY" = 1 ] && { say "dry-run: would build release ${sha:0:8} in $rel" >&2; echo "$rel"; return 0; }
  git -C "$REPO" worktree prune
  if [ -e "$rel" ]; then git -C "$REPO" worktree remove --force "$rel" 2>/dev/null; rm -rf "$rel"; fi
  git -C "$REPO" worktree add -q -f --detach "$rel" "$sha" >&2 || return 1
  lh=$(sha256sum < "$rel/package-lock.json" | cut -c1-16)
  prev=$(readlink -f "$DROOT/current" 2>/dev/null || true)
  plh=$([ -n "$prev" ] && [ -f "$prev/package-lock.json" ] && sha256sum < "$prev/package-lock.json" | cut -c1-16)
  if [ -n "$prev" ] && [ "$plh" = "$lh" ] && [ -d "$prev/node_modules" ]; then
    say "node_modules: hard links of ${prev##*/} (same package-lock.json)" >&2
    cp -al "$prev/node_modules" "$rel/node_modules" || return 1
  else
    say "node_modules: npm ci" >&2
    nice -n 10 timeout 20m docker run --rm --name "aip-deploy-npmci-$$" -v "$rel":/w -w /w "$NPM_IMG" npm ci --no-audit --no-fund >&2 || { docker kill "aip-deploy-npmci-$$" >/dev/null 2>&1; return 1; }
  fi
  nice -n 10 timeout 45m "$rel/scripts/bot/ensure.sh" >&2 || return 1
  local img; img=$(sed -n 's/^NODE_IMG=//p' "$rel/scripts/t26/profile.sh" | head -1)      # the consoles' node image (pinned by digest)
  [[ $img =~ ^node@sha256:[0-9a-f]{64}$ ]] || img=$NPM_IMG
  docker run --rm --network none -v "$rel":/w:ro -w /w "$img" node tests/test_modules_load_pure.js >&2 || { say "release ${sha:0:8}: modules do not load" >&2; return 1; }
  date +%s > "$rel/.ready"
  st_jq --arg s "$sha" --argjson t "$(date +%s)" '.releases[$s] = {appeared: $t}'
  echo "$rel"
}
smoke_release() {   # smoke_release SHA REL -> 1 when the release failed its smoke test (run once per release; the verdict stays in state.json)
  local sha=$1 rel=$2 out rc v
  v=$(jq -r --arg s "$sha" '.releases[$s].smoke.result // empty' "$STATE")
  if [ -z "$v" ]; then
    step "$ONLY" "smoke test"
    if [ -x "$rel/scripts/ops/smoke.sh" ]; then out=$(nice -n 10 timeout 20m "$rel/scripts/ops/smoke.sh" "$rel" 2>&1 9>&-); rc=$?; printf '%s\n' "$out"; else out=; rc=none; fi
    v=$(smoke_verdict "$rc" "$out"); say "smoke test of ${sha:0:8}: $v"
    st_jq --arg s "$sha" --argjson v "$v" --argjson t "$(date +%s)" '.releases[$s].smoke = ($v + {at: $t})'
    v=$(jq -r .result <<< "$v")
  fi
  [ "$v" != failed ]
}
smoke_why() { jq -r --arg s "$1" '.releases[$s].smoke | "smoke test failed at \(.step): \(.why)"' "$STATE"; }
set_current() { local l=$DROOT/.current.$$; ln -sfn "$1" "$l" && mv -T "$l" "$DROOT/current"; }

# ---- restart + checks -----------------------------------------------------------------------------------------------------------------------
restart() {   # restart SERVICE APP_DIR
  local w=$1 app=$2
  case $w in
    creative|survival) (export AIP_REPO=$app; nice -n 10 timeout 15m "$app/scripts/t26/$w.sh" restart-console 9>&-);;
    hub) (export AIP_REPO=$app; nice -n 10 timeout 15m "$app/scripts/t26/console.sh" hub 9>&-);;
  esac
}
hub_worlds() { curl -s --max-time 8 "$HUB/api/worlds"; }
code() { curl -s -o /dev/null -w '%{http_code}' --max-time 8 "$@"; }
checks() {    # checks SERVICE APP_DIR LISTEN_BEFORE -> 0 ok, else prints the failed check
  local w=$1 app=$2 before=$3 c src i
  c=$(console_of "$w"); src=$(app_source "$c")
  [ "$src" = "$app" ] || { echo "$c mounts ${src:-nothing}, not $app"; return 1; }
  running "$c" || { echo "$c is not running"; return 1; }
  if [ -n "$(bothost_of "$w")" ] && running "$(bothost_of "$w")"; then src=$(app_source "$(bothost_of "$w")"); [ "$src" = "$app" ] || { echo "$(bothost_of "$w") mounts $src"; return 1; }; fi
  for i in $(seq 1 30); do [ "$(code "$HUB/api/worlds")" = 200 ] && break; sleep 3; done
  [ "$(code "$HUB/api/worlds")" = 200 ] || { echo "hub /api/worlds does not answer 200 on $HUB"; return 1; }
  if [ "$w" != hub ]; then
    for i in $(seq 1 30); do [ "$(hub_worlds | jq -r --arg w "$w" '.worlds[]? | select(.id == $w) | .up')" = true ] && break; sleep 3; done
    [ "$(hub_worlds | jq -r --arg w "$w" '.worlds[]? | select(.id == $w) | .up')" = true ] || { echo "the hub lists world $w as not up"; return 1; }
  fi
  [ "$(code "$LOOP/api/worlds")" = 200 ] || { echo "$LOOP/api/worlds without proxy headers is not 200"; return 1; }
  [ "$(code -H 'X-Forwarded-For: 203.0.113.7' "$LOOP/api/worlds")" = 403 ] || { echo "a proxy header without an Access assertion is not refused (403)"; return 1; }
  [ "$(code -H 'Cf-Connecting-Ip: 203.0.113.7' -H 'Cf-Access-Jwt-Assertion: x.y.z' "$LOOP/api/worlds")" = 403 ] || { echo "a bad Access assertion is not refused (403)"; return 1; }
  ss -ltnH > "$OPS/.listen.after"
  local nl; nl=$(new_listeners "$before" "$OPS/.listen.after" | xargs)
  [ -z "$nl" ] || { echo "new listener outside loopback/tailnet: $nl"; return 1; }
  return 0
}

update() {    # update SERVICE SHA REL
  local w=$1 sha=$2 rel=$3 c prev now ps busy d why= from
  c=$(console_of "$w"); now=$(date +%s)
  running "$c" || { say "$w: $c is not running: left alone"; st_set "$w" note "not running"; STAYED+=("$w is not running"); return 0; }
  prev=$(app_source "$c"); from=$(commit_of "$prev")
  if [ "$prev" = "$rel" ]; then
    [ "$DRY" = 1 ] && { say "$w: already on ${sha:0:8}"; return 0; }
    [ -n "$(st_get "$w" pending_since)" ] && st_jq --arg w "$w" 'del(.services[$w].pending_since)'
    st_set "$w" sha "$sha"; st_set "$w" path "$rel"; STAYED+=("$w already runs ${sha:0:8}"); return 0
  fi
  [ "$MODE" != request ] && [ "$(st_get "$w" failed)" = "$sha" ] && { say "$w: ${sha:0:8} failed its checks before: stays on ${prev##*/}"; return 0; }
  ps=$(pending_since "$(st_get "$w" pending_since)" "$now"); [ "$DRY" = 1 ] || st_set "$w" pending_since "$ps"
  busy=0
  if [ "$w" != hub ] && [ "$MODE" != request ]; then
    local rec; rec=${WATCH[$w]:-}
    [ -n "$rec" ] || rec=$(observe "$w" "$STATE")
    busy=$(jq -r '.busy' <<< "$rec" 2>/dev/null); [ "$busy" = 0 ] || busy=1
    why="jobs: $(jq -r '.why | if . == "" then "none running" else . end' <<< "$rec" 2>/dev/null)"
  fi
  d=$(decision "$busy" "$ps" "$now" "$MAX_WAIT"); [ "$MODE" = request ] && d=requested
  say "$w: on ${prev##*/}, newest ${sha:0:8}, behind since $(date -d "@$ps" '+%F %T') ${why:+($why)}: $d"
  [ "$d" = wait ] && return 0
  [ "$DRY" = 1 ] && { say "dry-run: would restart $w on $rel"; return 0; }
  ss -ltnH > "$OPS/.listen.before"
  step "$w" "restarting"; restart "$w" "$rel"; step "$w" "checking"
  local bad; bad=$(checks "$w" "$rel" "$OPS/.listen.before")
  if [ -z "$bad" ]; then
    say "$w: on ${sha:0:8}, checks ok"
    st_jq --arg w "$w" --arg s "$sha" --arg p "$rel" --arg prev "$prev" --argjson t "$(date +%s)" --arg d "$d" \
      '.services[$w] = ((.services[$w] // {}) | del(.pending_since, .failed) | .sha = $s | .path = $p | .previous = $prev | .deployed = $t | .how = $d)'
    record "$w" "$from" "$sha" $(( $(date +%s) - now )) ok ""; MOVED+=("$w"); return 0
  fi
  local back; back=$(rollback_target "$prev")
  say "$w: CHECK FAILED ($bad): rolling back to $back"
  step "$w" "rolling back"; restart "$w" "$back"
  local bad2; bad2=$(checks "$w" "$back" "$OPS/.listen.before")
  st_jq --arg w "$w" --arg s "$sha" --arg b "$back" --arg why "$bad" --arg after "${bad2:-ok}" --argjson t "$(date +%s)" \
    '.services[$w].failed = $s | .services[$w].rollback = {at: $t, to: $b, why: $why, after: $after} | .services[$w].path = $b'
  record "$w" "$from" "$sha" $(( $(date +%s) - now )) rollback "$bad${bad2:+; after the way back: $bad2}"
  RESULT=rollback; FAILED+=("$w went back to its version before: $bad${bad2:+ (and after the way back: $bad2)}")
}

main() {
  valid_root "$DROOT" && valid_root "$OPS" || die "bad DEPLOY_ROOT / DEPLOY_OPS"
  [[ $MAX_WAIT =~ ^[0-9]{1,7}$ && $STUCK =~ ^[0-9]{1,7}$ && $TEST_IDLE =~ ^[0-9]{1,7}$ && $KEEP =~ ^[1-9]$ ]] || die "bad DEPLOY_MAX_WAIT / DEPLOY_STUCK / DEPLOY_TEST_IDLE / DEPLOY_KEEP"
  if standin; then local v; for v in HUB LOOP DATA URL DEV ROOT OPS; do v=DEPLOY_$v; [ -n "${!v:-}" ] || die "a stand-in (DEPLOY_PREFIX) must set $v too: the default is the live one"; done; fi
  mkdir -p "$DROOT/releases" "$OPS/runs" || die "cannot make $DROOT / $OPS"
  REPO=$DROOT/repo; STATE=$OPS/state.json; RESULT=ok; T0=$(date +%s)
  if [ "$MODE" = request ]; then
    rm -f "$OPS/answer.json"; exec 9>"$OPS/lock"         # a tick with nothing to do holds the lock for some seconds: wait that long
    flock -w "${DEPLOY_LOCK_WAIT:-30}" 9 || { say "another deploy run holds the lock"; outcome busy "another update is running"; exit 75; }
  else exec 9>"$OPS/lock"; flock -n 9 || { say "another deploy run holds the lock: next time"; exit 0; }; fi
  st_init; find "$OPS/runs" -type f -mtime +30 -delete 2>/dev/null
  # status.json: written however this run ends
  [ "$DRY" = 1 ] || { rm -f "$OPS/progress.json"; trap at_end EXIT; }
  [ -d "$REPO/.git" ] || git clone -q --no-checkout "$URL" "$REPO" 9>&- || die "clone failed"
  # (without the lock's descriptor: git may leave a gc in the background, which would go on holding the lock)
  git -C "$REPO" fetch -q --prune origin '+refs/heads/main:refs/remotes/origin/main' 9>&- || { say "fetch failed: next time"; outcome refused "GitHub did not answer (git fetch failed)"; exit 0; }
  local cur gated; cur=$(readlink -f "$DROOT/current" 2>/dev/null || true)
  gated=$(mktemp "$OPS/.gated.XXXXXX") || die "mktemp"
  gated_target "$REPO" "$(current_sha)" "$gated" || die "no origin/main"
  TARGET_GATED=0; [ -n "$TARGET" ] && grep -qxF "$TARGET" "$gated" && TARGET_GATED=1
  rm -f "$gated"
  local sha=$TARGET
  # what the worlds do, every run (the 30 min without progress are counted from samples)
  local w; for w in creative survival; do
    [ "$MODE" != request ] && running "$(console_of "$w")" || continue
    WATCH[$w]=$(observe "$w" "$STATE")
    [ "$DRY" = 1 ] || st_jq --arg w "$w" --argjson r "${WATCH[$w]}" '.watch[$w] = $r'
  done
  [ "$DRY" = 1 ] || st_jq --arg tip "$TIP" --arg t "$sha" --argjson g "$TIP_GATED" --arg f "$GATED_FROM" --argjson tg "$TARGET_GATED" '.gate = {tip: $tip, tip_gated: ($g == 1), target: $t, target_gated: ($tg == 1), from: $f}'
  is_sha "$sha" || { say "no gated commit on main and no release: nothing to deploy"; outcome refused "no version has passed the checks"; exit 0; }
  # a request installs checked versions only (the timer may keep a current release from before that rule; a request may not spread it)
  [ "$MODE" != request ] || [ "$TARGET_GATED" = 1 ] || { say "${sha:0:8} has no aip-gate success: refused"; outcome refused "the newest version ${sha:0:8} has not passed the checks"; exit 0; }
  [ "$MODE" != run ] || [ "$DRY" = 1 ] || standin || tend_test_worlds
  # a release that failed its smoke test is not installed: everything stays until another commit is the target
  if [ "$MODE" != prepare ] && [ "$(jq -r --arg s "$sha" '.releases[$s].smoke.result // empty' "$STATE")" = failed ]; then
    say "${sha:0:8}: $(smoke_why "$sha"): not installed"; outcome smoke-failed "$(smoke_why "$sha")"; exit 0
  fi
  # quiet when everything already runs the target release
  if [ "$DRY" = 0 ] && [ "$cur" = "$DROOT/releases/$sha" ] && [ -f "$cur/.ready" ] && [ "$MODE" = run ]; then
    local all=1; for w in creative survival hub; do
      running "$(console_of "$w")" || continue
      [ "$(app_source "$(console_of "$w")")" = "$cur" ] || [ "$(st_get "$w" failed)" = "$sha" ] || all=0
    done
    # everything is there: no pending clock stays behind for a later release to inherit
    # (also the way the units come in at first: the run that moved the hub here was the old release's script)
    [ "$(app_source "$(console_of hub)")" = "$cur" ] && install_units "$cur"
    [ "$all" = 1 ] && { st_jq 'if .services then .services |= with_entries(if .value.failed then . else del(.value.pending_since) end) else . end'; exit 0; }
  fi
  [ "$DRY" = 1 ] || { LOG=$OPS/runs/$(date +%Y%m%d-%H%M%S)-${sha:0:8}.log; exec >>"$LOG" 2>&1; }
  [ "$MODE" != request ] || { say "requested: $ONLY"; st_jq --arg s "$sha" 'if .releases[$s].bad then .releases[$s] |= del(.bad, .fails) else . end'; }
  [ "$TIP_GATED" = 1 ] || say "main tip ${TIP:0:8} has no aip-gate success ($GATED_FROM): deploying ${sha:0:8}, the newest gated or current release"
  [ "$(jq -r --arg s "$sha" '.releases[$s].bad // empty' "$STATE")" = true ] && { say "release ${sha:0:8} is bad (did not build): waiting for the next main"; exit 0; }
  # a release that fails to build three times is bad (a docker or registry blip is retried on the next ticks)
  [ -f "$DROOT/releases/$sha/.ready" ] || step "$ONLY" "making the release"
  local rel; rel=$(make_release "$sha") || { st_jq --arg s "$sha" '.releases[$s].fails = ((.releases[$s].fails // 0) + 1) | if .releases[$s].fails >= 3 then .releases[$s].bad = true else . end'
    say "release ${sha:0:8} not made (attempt $(jq -r --arg s "$sha" '.releases[$s].fails' "$STATE") of 3)"; RESULT=release-failed; report "$sha"
    record "$ONLY" "" "$sha" $(( $(date +%s) - T0 )) release-failed "the release could not be built"; outcome release-failed "the release ${sha:0:8} could not be built"; exit 1; }
  if [ "$MODE" != prepare ] && [ "$DRY" = 0 ] && ! smoke_release "$sha" "$rel"; then
    say "release ${sha:0:8}: $(smoke_why "$sha"): not installed"; RESULT=smoke-failed; report "$sha"
    record "$ONLY" "" "$sha" $(( $(date +%s) - T0 )) smoke-failed "$(smoke_why "$sha")"; outcome smoke-failed "$(smoke_why "$sha")"; exit 0
  fi
  [ "$DRY" = 1 ] || set_current "$rel"
  if [ "$MODE" != prepare ]; then
    for w in creative survival hub; do [ "$ONLY" != all ] && [ "$ONLY" != "$w" ] || update "$w" "$sha" "$rel"; done
    [ "$DRY" = 1 ] || [ "$(app_source "$(console_of hub)")" != "$rel" ] || install_units "$rel"
  fi
  if [ "${#FAILED[@]}" -gt 0 ]; then outcome rollback "$(joined "${FAILED[@]}")"
  elif [ "${#MOVED[@]}" -gt 0 ]; then outcome ok "${MOVED[*]} on ${sha:0:8}${STAYED[*]:+; $(joined "${STAYED[@]}")}"
  else outcome nothing "$(joined "${STAYED[@]}")"; fi
  # keep the newest KEEP releases, every one a container mounts and every rollback target
  local use=("$rel") c; for c in "$(console_of creative)" "$(console_of survival)" "$(console_of hub)" "$(bothost_of creative)" "$(bothost_of survival)"; do use+=("$(app_source "$c")"); done
  for w in creative survival hub; do use+=("$(st_get "$w" previous)" "$(st_get "$w" path)"); done
  local r; while read -r r; do
    [ -n "$r" ] && [[ $r == "$DROOT"/releases/* ]] || continue
    if [ "$DRY" = 1 ]; then say "dry-run: would remove release ${r##*/}"; continue; fi
    say "removing release ${r##*/}"; git -C "$REPO" worktree remove --force "$r" 2>/dev/null; rm -rf "$r"
  done < <(prune_list "$DROOT/releases" "$KEEP" "${use[@]}")
  [ "$DRY" = 1 ] || { git -C "$REPO" worktree prune; report "$sha"; }
}
joined() { [ $# -gt 0 ] || return 0; local o=$1; shift; local x; for x in "$@"; do o+="; $x"; done; echo "$o"; }
install_units() { standin && [ -z "${UPDATE_UNIT_DIR:-}" ] && return 0; [ -x "$1/scripts/ops/update-request.sh" ] || return 0; "$1/scripts/ops/update-request.sh" --install 9>&- || say "the update units are not in place"; }
at_end() { rm -f "$OPS/progress.json"; standin || "$OPS_DIR/status.sh" --write "$OPS/status.json" >/dev/null 2>&1 9>&-; summary; }
report() { jq --arg s "$1" --arg r "$RESULT" --argjson t "$(date +%s)" --arg log "${LOG:-}" '{at: $t, main: $s, result: $r, log: $log, gate: .gate, services: .services}' "$STATE" > "$OPS/last.json"; }

# ---- selftest: the decision logic on fixtures in a temp dir, offline ------------------------------------------------------------------------
selftest() {
  local tmp ok=0 bad=0; tmp=$(mktemp -d) || exit 1; trap "rm -rf '$tmp'" EXIT
  t() { if eval "$2"; then ok=$((ok + 1)); else bad=$((bad + 1)); echo "FAIL: $1" >&2; fi; }
  echo '{"jobs":[{"id":"j1","state":"paused","bots":["A"]},{"id":"j2","state":"running","bots":["Work1"]}]}' > "$tmp/busy.json"
  echo '{"jobs":[{"id":"j1","state":"cancelled"},{"id":"j2","state":"paused"},{"id":"j3","state":"finished"}]}' > "$tmp/idle.json"
  echo '{"jobs":' > "$tmp/broken.json"
  local on='{"ok":true,"bots":[{"name":"Work1","state":"online"}],"jobs":[{"id":"j2","state":"running","bots":["Work1"],"fp":[5]}]}'
  local off='{"ok":true,"bots":[{"name":"Work1","state":"offline"}],"jobs":[{"id":"j2","state":"running","bots":["Work1"],"fp":[5]}]}'
  local gone='{"ok":true,"bots":[],"jobs":[]}' down='{"ok":false}' r1 r2 r3
  c() { classify_jobs "$tmp/$1.json" "$2" "${3:-{\}}" "$4" 1800; }      # c STATE LIVE PREV NOW
  r1=$(c busy "$on" '{}' 1000)
  t "working job holds"                '[ "$(jq -r "[.busy, .since, .jobs.j2.verdict] | join(\" \")" <<< "$r1")" = "1 1000 working" ]'
  t "paused/finished jobs are idle"    '[ "$(c idle "$gone" "" 1000 | jq -r .busy)" = 0 ]'
  t "offline job holds nothing"        '[ "$(c busy "$off" "" 1000 | jq -r "[.busy, .jobs.j2.verdict] | join(\" \")")" = "0 offline" ]'
  t "job of a bot not in the roster"   '[ "$(c busy "$gone" "" 1000 | jq -r "[.busy, .jobs.j2.verdict] | join(\" \")")" = "0 offline" ]'
  r2=$(c busy "$on" "$r1" 2799)
  t "same progress under 30 min works" '[ "$(jq -r "[.busy, .jobs.j2.since, .since] | join(\" \")" <<< "$r2")" = "1 1000 1000" ]'
  t "stuck job holds nothing"          '[ "$(c busy "$on" "$r2" 2800 | jq -r "[.busy, .jobs.j2.verdict] | join(\" \")")" = "0 stuck" ]'
  r3=$(c busy "${on/\[5\]/[6]}" "$r2" 2800)
  t "progress restarts the clock"      '[ "$(jq -r "[.busy, .jobs.j2.since] | join(\" \")" <<< "$r3")" = "1 2800" ]'
  t "no live view holds, clock kept"   '[ "$(c busy "$down" "$r1" 9000 | jq -r "[.busy, .jobs.j2.since, .jobs.j2.verdict] | join(\" \")")" = "1 1000 unknown" ]'
  t "unreadable state counts as busy"  '[ "$(c broken "$gone" "" 1 | jq -r .busy)" = 1 ] && [ "$(c missing "$gone" "" 1 | jq -r .busy)" = 1 ]'
  t "idle world deploys"               '[ "$(decision 0 1000 1001 3600)" = deploy ]'
  t "working job: waits under 1 h"     '[ "$(decision 1 1000 $((1000 + 3599)) "$MAX_WAIT")" = wait ]'
  t "working job: deploys after 1 h"   '[ "$(decision 1 1000 $((1000 + 3600)) "$MAX_WAIT")" = deploy-forced ]'
  t "pending kept while behind"        '[ "$(pending_since 1000 5000)" = 1000 ]'
  t "pending starts now"               '[ "$(pending_since "" 5000)" = 5000 ] && [ "$(pending_since 0 5000)" = 5000 ]'
  mkdir -p "$tmp/rel" "$tmp/prevrel"
  t "rollback to the previous mount"   '[ "$(rollback_target "$tmp/prevrel")" = "$tmp/prevrel" ]'
  t "rollback to the checkout at first" '[ "$(rollback_target "")" = "$DEV" ] && [ "$(rollback_target "$tmp/gone")" = "$DEV" ]'
  local i s; for i in 1 2 3 4 5 6; do s=$(printf '%039d%d' 0 "$i"); mkdir -p "$tmp/rel/$s"; echo "$i" > "$tmp/rel/$s/.ready"; touch -d "@$((1000000 + i * 100))" "$tmp/rel/$s/.ready"; done
  mkdir -p "$tmp/rel/notasha"
  local old1 old2; old1=$tmp/rel/$(printf '%039d%d' 0 1); old2=$tmp/rel/$(printf '%039d%d' 0 2)
  t "prune keeps the newest 3"         '[ "$(prune_list "$tmp/rel" 3 | xargs)" = "$tmp/rel/$(printf "%039d%d" 0 3) $old2 $old1" ]'
  t "prune keeps what is mounted"      '[ "$(prune_list "$tmp/rel" 3 "$old2/" "$tmp/x" | xargs)" = "$tmp/rel/$(printf "%039d%d" 0 3) $old1" ]'
  t "prune never names other dirs"     '! prune_list "$tmp/rel" 1 | grep -q notasha'
  printf '%s\n' 'LISTEN 0 4096 127.0.0.1:3020 0.0.0.0:*' 'LISTEN 0 4096 100.77.246.23:3034 0.0.0.0:*' 'LISTEN 0 4096 127.0.0.53%lo:53 0.0.0.0:*' \
    'LISTEN 0 4096 [::1]:22022 [::]:*' 'LISTEN 0 4096 100.77.246.23%tailscale0:22022 0.0.0.0:*' 'LISTEN 0 4096 [fd7a:115c:a1e0::a74a:f619]%tailscale0:25565 [::]:*' 'LISTEN 0 128 0.0.0.0:22 0.0.0.0:*' > "$tmp/l1"
  cp "$tmp/l1" "$tmp/l2"; printf '%s\n' 'LISTEN 0 4096 127.0.0.1:4000 0.0.0.0:*' 'LISTEN 0 4096 100.77.246.23:3035 0.0.0.0:*' >> "$tmp/l2"
  cp "$tmp/l2" "$tmp/l3"; printf '%s\n' 'LISTEN 0 4096 0.0.0.0:3020 0.0.0.0:*' 'LISTEN 0 4096 [::]:3034 [::]:*' 'LISTEN 0 4096 *:9000 *:*' >> "$tmp/l3"
  t "old public listener is not new"   '[ -z "$(new_listeners "$tmp/l1" "$tmp/l1")" ]'
  t "loopback/tailnet are allowed"     '[ -z "$(new_listeners "$tmp/l1" "$tmp/l2")" ]'
  t "new public listeners are found"   '[ "$(new_listeners "$tmp/l1" "$tmp/l3" | wc -l)" = 3 ] && new_listeners "$tmp/l1" "$tmp/l3" | grep -qx "\[::\]:3034"'
  t "root paths validated"             'valid_root /mnt/data/x && ! valid_root "rel/x" && ! valid_root "/a/../b"'
  # the gated commit: A (gated) - B (current release, not gated) - C (gated) - D (tip, not gated)
  local g="git -C $tmp/r -c user.name=t -c user.email=t@t -c commit.gpgsign=false" A B C D x
  git init -q "$tmp/r"; for x in A B C D; do $g commit -q --allow-empty -m "$x"; printf -v "$x" %s "$($g rev-parse HEAD)"; done
  $g update-ref refs/remotes/origin/main "$D"
  answer() { printf '{"data":{"repository":{"ref":{"target":{"history":{"nodes":['; local sep=""; for x in "$@"; do printf '%s{"oid":"%s","status":{"context":{"state":"SUCCESS"}}}' "$sep" "$x"; sep=,; done; printf '%s{"oid":"%040d","status":null}]}}}}}}' "$sep" 0; }
  gh_history() { cat "$tmp/gh.json" 2>/dev/null; }
  GATE_STATE=$tmp/none.json
  gt() { gated_target "$tmp/r" "$1" "$tmp/gated" && echo "$TARGET $TIP_GATED $GATED_FROM"; }
  answer "$C" "$A" > "$tmp/gh.json"
  t "ungated tip: newest gated commit" '[ "$(gt "$B")" = "$C 0 github" ]'
  answer "$A" > "$tmp/gh.json"
  t "ungated tip: current kept"        '[ "$(gt "$B")" = "$B 0 github" ]'
  answer > "$tmp/gh.json"; printf '{"judged":{"%s":{"verdict":"PASS"}}}' "$C" > "$tmp/old.json"; GATE_STATE=$tmp/old.json
  t "gated beyond GitHub's answer"     '[ "$(gt "$B")" = "$C 0 github" ]'
  GATE_STATE=$tmp/none.json
  answer "$D" "$C" > "$tmp/gh.json"
  t "gated tip is the target"          '[ "$(gt "$B")" = "$D 1 github" ]'
  rm "$tmp/gh.json"; printf '{"judged":{"%s":{"verdict":"PASS"},"%s":{"verdict":"FAIL"}}}' "$C" "$D" > "$tmp/gate.json"; GATE_STATE=$tmp/gate.json
  t "no GitHub: the gate's state"      '[ "$(gt "$B")" = "$C 0 gate-state" ]'
  GATE_STATE=$tmp/none.json
  t "no answer at all: current kept"   '[ "$(gt "$B")" = "$B 0 gate-state" ]'
  t "nothing gated, no release: none"  '[ "$(gt "")" = " 0 gate-state" ]'
  # --update: whole runs of main() on the made-up repository; docker, the restarts and GitHub are stubs; C is gated, the tip D is not
  mkdir -p "$tmp/up/ops/deploy"; git clone -q "$tmp/r" "$tmp/hub" 2>/dev/null; git -C "$tmp/hub" update-ref refs/heads/main "$D"
  up() {   # up GATED_SHA SERVICE [STUB ...] -> the answer's result and why, then what each service runs
    ( local g8=$1 only=$2 e; shift 2; DROOT=$tmp/up/deploy; OPS=$tmp/up/ops/deploy; URL=$tmp/hub; MODE=request; ONLY=$only; DEPLOY_LOCK_WAIT=0; PREFIX=selftest; DEPLOY_HUB=x DEPLOY_LOOP=x DEPLOY_DATA=x DEPLOY_URL=x DEPLOY_DEV=x DEPLOY_ROOT=x DEPLOY_OPS=x
      GATE_STATE=$tmp/up/gate.json; if [ -n "$g8" ]; then printf '{"judged":{"%s":{"verdict":"PASS"}}}' "$g8"; else echo '{}'; fi > "$GATE_STATE"; gh_history() { :; }
      running() { true; }; app_source() { cat "$tmp/up/on-$1" 2>/dev/null; }; summary() { :; }; ss() { :; }; docker() { echo "docker $*" >> "$tmp/up/docker"; }
      make_release() { mkdir -p "$DROOT/releases/$1"; echo 1 > "$DROOT/releases/$1/.ready"; st_jq --arg s "$1" '.releases[$s] = {appeared: 1}'; echo "$DROOT/releases/$1"; }
      restart() { echo "$1 ${2##*/}" >> "$tmp/up/restarts"; echo "$2" > "$tmp/up/on-$(console_of "$1")"; }; checks() { :; }
      for e in "$@"; do eval "$e"; done; main ) > "$tmp/up/log" 2>&1
    jq -r '"\(.result): \(.why)"' "$tmp/up/ops/deploy/answer.json" 2>/dev/null; }
  on() { local x; x=$(cat "$tmp/up/on-selftest-console$1"); echo "${x##*/}"; }
  local u0=$tmp/up/deploy/releases/$A; mkdir -p "$u0"; echo 1 > "$u0/.ready"; ln -sfn "$u0" "$tmp/up/deploy/current"
  for x in "" -creative -survival-hard; do echo "$u0" > "$tmp/up/on-selftest-console$x"; done
  t "update: nothing gated is refused"  '[[ $(up "" all) == "refused: the newest version ${A:0:8} has not passed the checks" ]] && [ ! -e "$tmp/up/restarts" ]'
  ( flock 9; exec sleep 30 ) 9>"$tmp/up/ops/deploy/lock" & local holder=$!; sleep 0.3
  t "update: a held lock is said"       '[[ $(up "$C" all) == busy:* ]] && [ ! -e "$tmp/up/restarts" ]'
  kill "$holder"; wait "$holder" 2>/dev/null
  t "update: one service, the gated commit, not the tip" '[ "$(up "$C" creative)" = "ok: creative on ${C:0:8}" ] && [ "$(on -creative)" = "$C" ] && [ "$(on -survival-hard)" = "$A" ] && [ "$(on "")" = "$A" ]'
  t "update: never the ungated tip"     '! grep -q "$D" "$tmp/up/restarts"'
  t "update: again = nothing to do"     '[[ $(up "$C" creative) == nothing:* ]]'
  t "update: a failed check goes back"  '[[ $(up "$C" survival "checks() { [ \"\${2##*/}\" = $A ] || echo broken; }") == "rollback: survival went back"*broken ]] && [ "$(on -survival-hard)" = "$A" ]'
  t "update: history has both, newest first" '[ "$(jq -r "[.updates[] | .service + \" \" + .result + \" \" + .by] | join(\",\")" "$tmp/up/ops/deploy/state.json")" = "survival rollback request,creative ok request" ]'
  t "update: a failed version may be tried again by hand" '[[ $(up "$C" survival) == ok:* ]] && [ "$(on -survival-hard)" = "$C" ] && [ -z "$(jq -r ".services.survival.failed // empty" "$tmp/up/ops/deploy/state.json")" ]'
  t "update: a failed smoke test installs nothing" '[[ $(up "$D" all "smoke_release() { st_jq --arg s \$1 \".releases[\\\$s].smoke = {result: \\\"failed\\\", step: \\\"login\\\", why: \\\"x\\\"}\"; false; }") == "smoke-failed: smoke test failed at login: x" ]] && [ "$(on "")" = "$A" ] && [[ $(up "$D" hub) == smoke-failed:* ]] && [ "$(readlink "$tmp/up/deploy/current")" = "$tmp/up/deploy/releases/$C" ]'
  t "update: no running record stays"   '[ ! -e "$tmp/up/ops/deploy/progress.json" ]'
  t "smoke: exit 0, 1, 2 and no file"   '[ "$(smoke_verdict 0 "SMOKE OK 3" | jq -r .result)" = ok ] && [ "$(smoke_verdict 1 "$(printf "x\nSMOKE FAIL join: no bot\n")" | jq -r "[.result,.step,.why]|join(\" \")")" = "failed join no bot" ] && [ "$(smoke_verdict 1 "" | jq -r .step)" = unknown ] && [ "$(smoke_verdict 2 "" | jq -r .result)" = untested ] && [ "$(smoke_verdict none "" | jq -r .result)" = untested ]'
  t "claim churn is no progress"       '[ "$(progress_fp "{\"progress\":{\"done\":1,\"leased\":2}}")" = "$(progress_fp "{\"progress\":{\"done\":1,\"leased\":5}}")" ]'
  t "a finished task is progress"      '[ "$(progress_fp "{\"progress\":{\"pending\":9}}")" != "$(progress_fp "{\"progress\":{\"pending\":8}}")" ]'
  t "players counted"                  '[ "$(players_of "There are 2 of a max of 30 players online: a, b")" = 2 ] && [ -z "$(players_of "refused")" ]'
  t "unused test world stops at 2 h"   '[ "$(test_decision "" 1000 8200 7200)" = stop ] && [ "$(test_decision "" 1000 8199 7200)" = keep ]'
  t "used test world is kept"          '[ "$(test_decision "1 players online" 0 999999 7200)" = keep ]'
  t "idle clock: kept, reset by use"   '[ "$(idle_since 1000 500 9000 "")" = 1000 ] && [ "$(idle_since 1000 500 9000 busy)" = 9000 ] && [ "$(idle_since "" 500 9000 "")" = 9000 ]'
  t "idle clock: a restart counts"     '[ "$(idle_since 1000 8000 9000 "")" = 8000 ]'
  echo "deploy selftest: $ok ok, $bad failed"; [ "$bad" = 0 ]
}

DRY=0; MODE=run; ONLY=all; T0=$(date +%s); TARGET=; TARGET_GATED=0
MOVED=(); STAYED=(); FAILED=()
declare -A WATCH=()
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0      # sourced (scripts/ops/status.sh): the functions only
case ${1:-} in
  --selftest) selftest; exit;;
  --dry-run) DRY=1; main;;
  --prepare) MODE=prepare; main;;
  --update) [[ ${2:-} =~ ^(creative|survival|hub|all)$ && $# = 2 ]] || die "--update creative|survival|hub|all"
            MODE=request; ONLY=$2; main;;
  "") main;;
  *) sed -n 2,26p "$0"; exit 2;;
esac
