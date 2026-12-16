#!/usr/bin/env bash
# scripts/ops/gate.sh [--dry-run|--selftest]   the merge gate of main (owner 2026-12-11, docs/implemented/OPS-GATE-DEPLOY-v1.md): every change reaches main
# through the branch main-stage. A user timer (deploy/systemd/aip-gate.timer, every 5 min) runs this; one run judges the NEWEST main-stage commit S
# against main M and, only when every check passes, sets the GitHub commit status `aip-gate` = success on S and fast-forwards main to S (never a force push).
#   nothing to do   main-stage missing, S == M, S already in main, or S already judged (state.json)
#   FAIL at once    M is not an ancestor of S ("not based on main")
#   checks          in a detached worktree at S, stopping at the first failure: (a) npm test (node:20-slim, no network); (b) npm audit --omit=dev
#                   (high/critical = FAIL); (c) scripts/bot/test.sh; (d) NAME=gate scripts/pc/validate.sh fast 14 (last line `VERDICT: OK`);
#                   (e) the simulated CI on several seeds (SEEDS=5 RERUN=1 REF=<sha> scripts/sim/ci.sh), judged by scripts/ci/judge.py against the limits that S
#                   carries in scripts/ci/baseline.json: absolute numbers, never main's last result.
# Three outcomes: PASS (the status names the score, e.g. `9/11 pass, 2 known failures within limits`), FAIL (status failure, <= 140 characters naming the check; S is
# never judged again) and ERROR (something outside the commit failed: npm ci, the audit service, GitHub): not judged, the next run tries again. A PASS whose status or push
# failed is kept as "unpublished" and only published again; success is set only on a commit that main can still fast-forward to.
# A gate that CANNOT run says so on the commit (status `error` with the reason): less than GATE_MIN_FREE_GB (60) GB free on / after the stale build caches were
# deleted, another gate run or the simulated CI's lock holding for GATE_LOCK_MAX (10800) s, main not protected on GitHub, a second ERROR in a row.
# State, reports: $GATE_ROOT (/mnt/data/forgeaip-play/ops/gate): state.json, last.json, cannot.json (the last reason it could not run), progress.json (the check that runs now), runs/<time>-<sha8>.{log,json},
# repo/ (own clone), wt/ (the worktree), nm/<lock hash>/ (node_modules per package-lock.json), simci/ (the gate's own simulated-CI history), simci-repo/ (ci.sh's clone).
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
URL=https://github.com/I-yuki-0424/ALUMINUM.git
GH_REPO=I-yuki-0424/ALUMINUM
CONTEXT=aip-gate
NPM_IMG=node:20-slim
ROOT=${GATE_ROOT:-/mnt/data/forgeaip-play/ops/gate}
MIN_FREE_GB=${GATE_MIN_FREE_GB:-60}
LOCK_MAX=${GATE_LOCK_MAX:-10800}
TARGETS=/mnt/data/forgeaip-play/aip/target      # the build caches of scripts/pc/rust.sh, one folder per name
SEEDS=5                                         # seeds per test in the simulated CI (baseline.json lists them)
export GIT_LFS_SKIP_SMUDGE=1 XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/1000} DOCKER_HOST=${DOCKER_HOST:-unix:///run/user/1000/docker.sock}

say() { echo "[gate $(date '+%F %T')] $*"; }
die() { echo "gate: $*" >&2; exit 2; }
valid_root() { [[ $1 =~ ^/[A-Za-z0-9._/-]+$ && $1 != *..* ]]; }
is_sha() { [[ $1 =~ ^[0-9a-f]{40}$ ]]; }

# ---- decision logic (pure: used by the run and by --selftest) -------------------------------------------------------------------------------
free_gb() { df -BG --output=avail "$1" 2>/dev/null | tail -1 | tr -dc 0-9; }
disk_ok() { [[ ${1:-} =~ ^[0-9]+$ ]] && [ "$1" -ge "$2" ]; }                       # disk_ok FREE_GB MIN_GB
judged() { [ -f "$1" ] && jq -e --arg s "$2" '.judged[$s] // empty' "$1" >/dev/null 2>&1; }   # judged STATE SHA
# decide REPO S M STATE -> one word: judge | notbased | publish | none:<why>
decide() {
  local repo=$1 s=$2 m=$3 st=$4
  [ -n "$s" ] || { echo none:no-main-stage; return; }
  [ -n "$m" ] || { echo none:no-main; return; }
  [ "$s" = "$m" ] && { echo none:equal; return; }
  if judged "$st" "$s"; then
    [ "$(jq -r --arg s "$s" '.judged[$s].published' "$st")" = false ] && { echo publish; return; }
    echo none:judged; return
  fi
  git -C "$repo" merge-base --is-ancestor "$s" "$m" 2>/dev/null && { echo none:in-main; return; }
  git -C "$repo" merge-base --is-ancestor "$m" "$s" 2>/dev/null || { echo notbased; return; }
  echo judge
}
# protection_state JSON: what `GET branches/main/protection` answered -> ok | missing:<what> | unreadable
protection_state() {
  jq -er 'if .message? == "Branch not protected" then "missing:main is not protected"
    elif (.url? // "" | endswith("/protection")) | not then "unreadable"
    elif ([.required_status_checks.contexts[]?] | index("aip-gate")) == null then "missing:the aip-gate check is not required"
    elif .enforce_admins.enabled != true then "missing:admins are not bound"
    elif .allow_force_pushes.enabled != false then "missing:force pushes are allowed"
    elif .allow_deletions.enabled != false then "missing:deletion is allowed"
    else "ok" end' <<< "$1" 2>/dev/null || echo unreadable
}
# cache_in_use DIR: a process of ours names the folder (CARGO_TARGET_DIR, an argument) or has its working directory in it, or a container mounts it
cache_in_use() {
  local d=$1 p m
  grep -lsaF -f <(printf '%s' "$d") /proc/[0-9]*/environ /proc/[0-9]*/cmdline 2>/dev/null | grep -q . && return 0      # (the pattern by file: grep must not find itself)
  for p in /proc/[0-9]*/cwd; do case "$(readlink "$p" 2>/dev/null)/" in "$d"/*) return 0;; esac; done
  m=$(docker ps -q | xargs -r docker inspect --format '{{range .Mounts}}{{println .Source}}{{end}}') || return 0         # no answer from docker: not known to be free
  while read -r p; do case "$p/" in "$d"/*) return 0;; esac; done <<< "$m"
  return 1
}
# prune_caches DIR: deletes the build caches in DIR that nothing wrote to for 3 days; never gate, main-merge, a link, or one in use
prune_caches() {
  local d n
  [ -d "$1" ] || return 0
  for d in "$1"/*; do
    n=${d##*/}
    [ -d "$d" ] && [ ! -L "$d" ] && [[ $n =~ ^[A-Za-z0-9._-]+$ ]] || continue
    case $n in gate|main-merge) continue;; esac
    [ -z "$(find "$d" -maxdepth 4 -mmin -4320 -print -quit 2>&1)" ] || continue
    cache_in_use "$d" && { say "cache $n: in use, kept"; continue; }
    say "disk low: deleting the build cache $n ($(du -sh "$d" 2>/dev/null | cut -f1), unused for 3 days)"
    rm -rf -- "$d"
  done
}
# held_for FILE: seconds since the lock holder wrote FILE (its start); a holder that wrote none counts from the first time it is seen
held_for() { local t; t=$(cat "$1" 2>/dev/null); [[ $t =~ ^[0-9]+$ ]] || { t=$(date +%s); echo "$t" > "$1"; }; echo $(( $(date +%s) - t )); }
# validate_ok LOG: the last non-empty line is exactly `VERDICT: OK`
validate_ok() { [ "$(grep -v '^[[:space:]]*$' "$1" 2>/dev/null | tail -1)" = "VERDICT: OK" ]; }
# audit_count JSON_FILE: high + critical advisories of `npm audit --json`, or nothing when the file is not an audit report (ERROR)
audit_count() { jq -er '.metadata.vulnerabilities | ((.high // 0) + (.critical // 0))' "$1" 2>/dev/null; }
short() { local x=${1//$'\n'/ }; printf '%s' "${x:0:140}"; }

# ---- state ----------------------------------------------------------------------------------------------------------------------------------
st_init() { [ -f "$STATE" ] || echo '{"judged":{},"errors":0}' > "$STATE"; }
st_jq() { local t; t=$(mktemp "$ROOT/.state.XXXXXX") && jq "$@" "$STATE" > "$t" && mv -f "$t" "$STATE" || { rm -f "$t"; say "state.json not updated"; return 1; }; }
st_judge() {   # st_judge SHA VERDICT DESC PUBLISHED REPORT
  st_jq --arg s "$1" --arg v "$2" --arg d "$3" --argjson p "$4" --arg r "$5" --argjson t "$(date +%s)" \
    '.judged[$s] = {verdict: $v, desc: $d, published: $p, report: $r, at: $t} | .judged |= (to_entries | sort_by(.value.at) | .[-300:] | from_entries)'
}

gh_status() {  # gh_status SHA STATE DESC
  [ "$DRY" = 1 ] && { say "dry-run: would set status $2 on ${1:0:8}: $3"; return 0; }
  gh api -X POST "repos/$GH_REPO/statuses/$1" -f state="$2" -f context="$CONTEXT" -f description="$(short "$3")" >/dev/null
}
gh_protection() { gh api "repos/$GH_REPO/branches/main/protection" 2>/dev/null; }
# cannot KEY REASON: the gate cannot judge S: status `error` on it, once per commit and KEY (the timer comes back every 5 min)
cannot() {
  say "CANNOT RUN: $2"
  [ "$DRY" = 1 ] && { say "dry-run: would set status error on ${S:0:8}: $2"; return 0; }
  [ -n "$S" ] && [ "$(jq -r '"\(.sha) \(.key)"' "$ROOT/cannot.json" 2>/dev/null)" != "$S $1" ] || return 0
  gh_status "$S" error "aip-gate cannot run: $2" || { say "error status not set"; return 0; }
  jq -n --arg s "$S" --arg k "$1" --arg r "$2" --argjson t "$(date +%s)" '{sha: $s, key: $k, reason: $r, at: $t}' > "$ROOT/cannot.json"
}
# one_error REASON: counts the ERRORs in a row (a verdict sets 0); from the second on the commit says so
one_error() {
  st_jq '.errors = ((.errors // 0) + 1)'
  local n; n=$(jq -r '.errors // 0' "$STATE" 2>/dev/null)
  [ "${n:-0}" -ge 2 ] && cannot error "error $n times in a row: $1"
  return 0
}
gitc() { git -C "$REPO" -c credential.helper= -c "credential.helper=!gh auth git-credential" "$@" 9>&-; }       # (a gc git leaves in the background must not hold the lock)

# node_modules for a commit's package-lock.json: $ROOT/nm/<hash>/node_modules (npm ci in docker, once per lock); prints the dir holding node_modules
ensure_nm() {
  local sha=$1 h d
  h=$(git -C "$REPO" show "$sha:package-lock.json" 2>/dev/null | sha256sum | cut -c1-16) || return 1
  d=$ROOT/nm/$h
  if [ ! -f "$d/.ok" ]; then
    rm -rf "$d" "$d.tmp"; mkdir -p "$d.tmp" || return 1
    git -C "$REPO" show "$sha:package.json" > "$d.tmp/package.json" && git -C "$REPO" show "$sha:package-lock.json" > "$d.tmp/package-lock.json" || return 1
    nice -n 10 timeout 20m docker run --rm --name "aip-gate-npmci-$$" -v "$d.tmp":/w -w /w "$NPM_IMG" npm ci --no-audit --no-fund >&2 || { docker kill "aip-gate-npmci-$$" >/dev/null 2>&1; return 1; }
    touch "$d.tmp/.ok" && mv "$d.tmp" "$d" || return 1
    # keep the four newest
    ls -1dt "$ROOT"/nm/*/ 2>/dev/null | tail -n +5 | while read -r o; do [[ $o == "$ROOT"/nm/* ]] && rm -rf "$o"; done
  fi
  echo "$d"
}

# the simulated CI of one sha, into the gate's own history: prints the path of its record; 75 when the CI lock stayed held for LOCK_MAX, 1 when there is no result
sim_ci() {   # sim_ci SHA NM_DIR
  local rc id n0 t0 h=$ROOT/simci/history.jsonl
  t0=$(date +%s); n0=$(wc -l < "$h" 2>/dev/null || echo 0)
  while :; do
    (cd "$WT" && SEEDS=$SEEDS RERUN=1 JOBS=6 REF=$1 LABEL=gate WHY=commit NAME="gate ${1:0:8}" CI_HOME="$ROOT/simci" CI_SRC="$ROOT/simci-repo" NODE_MODULES="$2/node_modules" \
       nice -n 10 timeout 4h scripts/sim/ci.sh) >&2; rc=$?
    [ "$rc" = 75 ] || break
    [ $(( $(date +%s) - t0 )) -lt "$LOCK_MAX" ] || return 75
    sleep 60
  done
  id=$(tail -n +$((n0 + 1)) "$h" 2>/dev/null | jq -r --arg s "$1" 'select(.sha == $s) | .id' | tail -1)      # only a record this run appended
  [[ $id =~ ^[A-Za-z0-9-]+$ ]] && [ -f "$ROOT/simci/runs/$id.json" ] || { say "simulated CI of ${1:0:8} gave no result (exit $rc)" >&2; return 1; }
  echo "$ROOT/simci/runs/$id.json"
}

# step N NAME: which of the 5 checks runs since when (progress.json, removed at the end); the Update page reads it from the summary
step() { jq -n --arg s "$S" --argjson n "$1" --arg name "$2" --argjson t0 "$T0" --argjson t "$(date +%s)" '{sha: $s, step: $n, of: 5, name: $name, started: $t0, at: $t}' > "$ROOT/.progress.$$" && mv -f "$ROOT/.progress.$$" "$ROOT/progress.json"; summary; }
summary() { "$HERE/scripts/ops/update-request.sh" --summary "$(dirname "$ROOT")" >/dev/null 2>&1 9>&-; return 0; }

# ---- one run --------------------------------------------------------------------------------------------------------------------------------
CHECKS='[]'; SIM=null
check_done() { CHECKS=$(jq -c --arg n "$1" --arg r "$2" --argjson s "$3" --arg d "${4:-}" '. + [{name: $n, result: $r, sec: $s, detail: $d}]' <<< "$CHECKS"); }

finish() {    # finish VERDICT DESC  (PASS | FAIL | ERROR)
  local v=$1 d=$2 pub=false
  local rep="$ROOT/runs/$TAG.json"
  jq -n --arg sha "$S" --arg main "$M" --arg v "$v" --arg d "$d" --argjson c "$CHECKS" --argjson t0 "$T0" --argjson t1 "$(date +%s)" --arg log "$LOG" --argjson sim "$SIM" \
    '{sha: $sha, main: $main, verdict: $v, description: $d, checks: $c, started: $t0, ended: $t1, seconds: ($t1 - $t0), log: $log, sim: $sim}' > "$rep"
  cp -f "$rep" "$ROOT/last.json"
  say "VERDICT $v ${S:0:8}: $d"
  case $v in
    ERROR) one_error "$d"; return 0;;
    FAIL) st_jq '.errors = 0'; gh_status "$S" failure "aip-gate: $d" && pub=true; st_judge "$S" FAIL "$d" "$pub" "$rep";;
    PASS) st_jq '.errors = 0'; st_judge "$S" PASS "$d" false "$rep"; publish_pass;;
  esac
}

# Success on S, then main fast-forwards to S. A commit main has moved away from never gets (or keeps) the success: with it, GitHub would let its pull request into main unjudged.
publish_pass() {
  local m d; d=$(jq -r --arg s "$S" '.judged[$s].desc' "$STATE")
  gitc fetch -q origin '+refs/heads/main:refs/remotes/origin/main' || { say "fetch failed: publishing again next run"; return 0; }
  m=$(git -C "$REPO" rev-parse -q --verify 'origin/main^{commit}')
  if [ "$m" != "$S" ] && ! git -C "$REPO" merge-base --is-ancestor "$m" "$S"; then
    say "main moved to ${m:0:8} during the run: S is no longer a fast-forward; not pushed (rebase main-stage on main)"
    gh_status "$S" failure "aip-gate: checks passed, but main moved to ${m:0:8}: rebase main-stage on main" || { say "status not set: again next run"; return 0; }
    st_jq --arg s "$S" '.judged[$s].published = true | .judged[$s].note = "passed, but main moved: not pushed"'; return 0
  fi
  gh_status "$S" success "aip-gate: $d" || { say "status not set: publishing again next run"; return 0; }
  if [ "$m" != "$S" ]; then
    gitc push -q origin "$S:refs/heads/main" || { say "push failed: publishing again next run"; return 0; }
    say "main -> ${S:0:8}"
  fi
  st_jq --arg s "$S" '.judged[$s].published = true'
}

# main's protection is what makes the PASS binding: without it nothing is judged or published
check_protection() {
  local p; p=$(protection_state "$(gh_protection)")
  case $p in
    ok) return 0;;
    missing:*) cannot protection "branch protection of main: ${p#missing:}"; return 1;;
    *) say "branch protection of main not readable: next time"; one_error "branch protection of main not readable"; return 1;;
  esac
}

# (e) the simulated CI on SEEDS seeds per test against the limits of S's own baseline.json (scripts/ci/judge.py of THIS release)
check_sim() {   # check_sim NM_DIR
  local t rc rec j why loose
  t=$(date +%s); step 5 "simulated CI"; say "(e) SEEDS=$SEEDS RERUN=1 REF=${S:0:8} scripts/sim/ci.sh"
  rec=$(sim_ci "$S" "$1"); rc=$?
  [ "$rc" = 75 ] && { check_done sim-ci error $(( $(date +%s) - t )) "lock held"; cannot cilock "the simulated CI's lock was held for over $((LOCK_MAX / 60)) min"; finish ERROR "simulated CI lock held"; return 1; }
  [ "$rc" = 0 ] || { check_done sim-ci fail $(( $(date +%s) - t )) "no result"; finish FAIL "simulated CI gave no result (build failed?)"; return 1; }
  git -C "$REPO" show "$M:scripts/ci/baseline.json" > "$ROOT/runs/$TAG.main-baseline.json" 2>/dev/null || rm -f "$ROOT/runs/$TAG.main-baseline.json"
  j=$(python3 -I "$HERE/scripts/ci/judge.py" judge "$rec" "$WT/scripts/ci/baseline.json" "$ROOT/runs/$TAG.main-baseline.json") && jq -e 'has("ok")' <<< "$j" >/dev/null \
    || { check_done sim-ci fail $(( $(date +%s) - t )) "baseline.json not usable"; finish FAIL "scripts/ci/baseline.json is missing or not usable"; return 1; }
  SIM=$j; say "simulated CI: $(jq -c '{score, fails, loosened}' <<< "$j")"; jq -c '.tests[]' <<< "$j"
  SCORE=$(jq -r .score <<< "$j"); loose=$(jq -r '.loosened | join(", ")' <<< "$j")
  if [ "$(jq -r .ok <<< "$j")" != true ]; then
    why=$(jq -r '.fails | join("; ")' <<< "$j"); check_done sim-ci fail $(( $(date +%s) - t )) "$why"; finish FAIL "simulated CI: $why"; return 1
  fi
  [ -z "$loose" ] || SCORE="$SCORE; limits loosened: $loose"
  check_done sim-ci ok $(( $(date +%s) - t )) "$SCORE"
}

run_checks() {
  checks_ad || return
  check_sim "$NMD" || return
  finish PASS "$SCORE"
}

checks_ad() {   # the worktree at S and the checks (a) to (d); sets NMD
  local t nmd rc out n
  # the worktree at S (one fixed path, reset every run)
  git -C "$REPO" worktree prune
  if [ -e "$WT/.git" ]; then git -C "$WT" checkout -q --detach --force "$S" && git -C "$WT" clean -qfdx || { finish ERROR "worktree at S not made"; return 1; }
  else rm -rf "$WT"; git -C "$REPO" worktree add -q -f --detach "$WT" "$S" || { finish ERROR "worktree at S not made"; return 1; }; fi
  nmd=$(ensure_nm "$S") || { finish ERROR "npm ci failed"; return 1; }; NMD=$nmd

  # (a) npm test
  t=$(date +%s); step 1 "npm test"; say "(a) npm test"
  nice -n 10 timeout 45m docker run --rm --name "aip-gate-npmtest-$$" --network none -v "$WT":/w -v "$nmd/node_modules":/w/node_modules:ro -w /w "$NPM_IMG" npm test > "$ROOT/runs/$TAG.npmtest.log" 2>&1; rc=$?
  docker kill "aip-gate-npmtest-$$" >/dev/null 2>&1; tail -5 "$ROOT/runs/$TAG.npmtest.log"
  [ "$rc" = 0 ] || { check_done npm-test fail $(( $(date +%s) - t )) "exit $rc"; finish FAIL "npm test failed (exit $rc)"; return 1; }
  check_done npm-test ok $(( $(date +%s) - t ))

  # (b) npm audit
  t=$(date +%s); step 2 "npm audit"; say "(b) npm audit --omit=dev"
  timeout 10m docker run --rm --name "aip-gate-audit-$$" -v "$nmd":/w:ro -w /w "$NPM_IMG" npm audit --omit=dev --audit-level=high --json > "$ROOT/runs/$TAG.audit.json" 2>/dev/null
  docker kill "aip-gate-audit-$$" >/dev/null 2>&1
  n=$(audit_count "$ROOT/runs/$TAG.audit.json") || { check_done npm-audit error $(( $(date +%s) - t )) "no report"; finish ERROR "npm audit gave no report"; return 1; }
  jq -c '.metadata.vulnerabilities' "$ROOT/runs/$TAG.audit.json"
  [ "$n" = 0 ] || { check_done npm-audit fail $(( $(date +%s) - t )) "$n high/critical"; finish FAIL "npm audit: $n high/critical advisories"; return 1; }
  check_done npm-audit ok $(( $(date +%s) - t )) "$(jq -c '.metadata.vulnerabilities' "$ROOT/runs/$TAG.audit.json")"

  # (c) the bot host's checks
  t=$(date +%s); step 3 "bot host tests"; say "(c) scripts/bot/test.sh"
  (cd "$WT" && nice -n 10 timeout 3h scripts/bot/test.sh) > "$ROOT/runs/$TAG.bottest.log" 2>&1; rc=$?
  tail -8 "$ROOT/runs/$TAG.bottest.log"
  [ "$rc" = 0 ] || { check_done bot-test fail $(( $(date +%s) - t )) "exit $rc"; finish FAIL "scripts/bot/test.sh failed (exit $rc)"; return 1; }
  check_done bot-test ok $(( $(date +%s) - t ))

  # (d) the merge gate of the Rust server
  t=$(date +%s); step 4 "Rust server checks"; say "(d) NAME=gate scripts/pc/validate.sh fast 14"
  (cd "$WT" && NAME=gate nice -n 10 timeout 5h scripts/pc/validate.sh fast 14) > "$ROOT/runs/$TAG.validate.log" 2>&1
  tail -12 "$ROOT/runs/$TAG.validate.log"
  out=$(grep -v '^[[:space:]]*$' "$ROOT/runs/$TAG.validate.log" | tail -1)
  validate_ok "$ROOT/runs/$TAG.validate.log" || { check_done validate fail $(( $(date +%s) - t )) "$out"; finish FAIL "validate.sh: ${out:-no verdict (timeout?)}"; return 1; }
  check_done validate ok $(( $(date +%s) - t ))
}

main() {
  valid_root "$ROOT" || die "bad GATE_ROOT"
  [[ $MIN_FREE_GB =~ ^[0-9]{1,4}$ ]] || die "bad GATE_MIN_FREE_GB"
  mkdir -p "$ROOT/runs" || die "cannot make $ROOT"
  REPO=$ROOT/repo; WT=$ROOT/wt; STATE=$ROOT/state.json
  st_init
  exec 9>"$ROOT/lock"
  if ! flock -n 9; then
    local h; h=$(held_for "$ROOT/lock.since"); say "another gate run holds the lock (for $((h / 60)) min): next time"
    [ "$h" -ge "$LOCK_MAX" ] || exit 0
    S=$(gitc ls-remote origin refs/heads/main-stage | cut -f1); M=$(gitc ls-remote origin refs/heads/main | cut -f1)      # (the holder uses the clone: nothing is fetched into it)
    is_sha "$S" && [ "$S" != "$M" ] && ! judged "$STATE" "$S" && cannot lock "another gate run has held the lock for over $((LOCK_MAX / 60)) min"
    exit 1
  fi
  date +%s > "$ROOT/lock.since"
  [ "$DRY" = 1 ] || { rm -f "$ROOT/progress.json"; trap 'rm -f "$ROOT/progress.json"; summary' EXIT; }
  find "$ROOT/runs" -type f -mtime +90 -delete 2>/dev/null
  [ -d "$REPO/.git" ] || git clone -q --no-checkout "$URL" "$REPO" || die "clone failed"
  local fetched=1 d free
  gitc fetch -q --prune origin '+refs/heads/*:refs/remotes/origin/*' || fetched=0
  S=$(git -C "$REPO" rev-parse -q --verify 'origin/main-stage^{commit}' || true)
  M=$(git -C "$REPO" rev-parse -q --verify 'origin/main^{commit}' || true)
  d=$(decide "$REPO" "$S" "$M" "$STATE")
  if [ "$fetched" = 0 ]; then
    say "fetch failed: next time"; [ "$DRY" = 1 ] && exit 1
    [ "$d" = judge ] && one_error "git fetch failed"; exit 1
  fi
  [ "$DRY" = 1 ] || echo "$(date +%s) $d ${S:0:8} ${M:0:8}" > "$ROOT/last-poll"
  if [ "$DRY" = 1 ]; then
    say "main-stage ${S:-none} main ${M:-none}: $d"
    case $d in
      judge) say "would run in $WT at ${S:0:8}: protection of main ($(protection_state "$(gh_protection)")), npm test, npm audit, scripts/bot/test.sh, validate.sh fast 14, simulated CI on $SEEDS seeds; on PASS: status success + push ${S:0:8} to main"
             disk_ok "$(free_gb /)" "$MIN_FREE_GB" || say "would first delete stale build caches: only $(free_gb /) GB free (< $MIN_FREE_GB)";;
      notbased) say "would set status failure on ${S:0:8}: not based on main";;
      publish) say "would publish the earlier PASS of ${S:0:8} (status + push)";;
    esac
    exit 0
  fi
  case $d in none:*) exit 0;; esac
  free=$(free_gb /)
  if [ "$d" = judge ] && ! disk_ok "$free" "$MIN_FREE_GB"; then
    prune_caches "$TARGETS"; free=$(free_gb /)
    disk_ok "$free" "$MIN_FREE_GB" || { cannot disk "only ${free:-?} GB free on the disk, needs $MIN_FREE_GB"; exit 1; }
  fi
  is_sha "$S" && is_sha "$M" || die "bad refs"
  [ "$d" = notbased ] || check_protection || exit 1
  T0=$(date +%s); TAG=$(date +%Y%m%d-%H%M%S)-${S:0:8}; LOG=$ROOT/runs/$TAG.log
  exec >>"$LOG" 2>&1
  say "main-stage ${S:0:8} main ${M:0:8}: $d (free / ${free} GB)"
  case $d in
    publish) if [ "$(jq -r --arg s "$S" '.judged[$s].verdict' "$STATE")" = PASS ]; then publish_pass
             else gh_status "$S" failure "aip-gate: $(jq -r --arg s "$S" '.judged[$s].desc' "$STATE")" && st_jq --arg s "$S" '.judged[$s].published = true'; fi;;
    notbased) check_done ancestor fail 0 "main ${M:0:8} is not an ancestor"; finish FAIL "not based on main (rebase main-stage on main ${M:0:8})";;
    judge) check_done protection ok 0
           # after an ERROR the commit keeps what it says until there is a verdict (a retry every 5 min must not fill the commit with statuses)
           [ "$(jq -r '.errors // 0' "$STATE")" = 0 ] && { rm -f "$ROOT/cannot.json"; gh_status "$S" pending "aip-gate: checks running" || say "pending status not set"; }
           run_checks;;
  esac
}

# ---- selftest, part 2: the rules of 2026-12-16 (judge.py on a made-up run, the protection's answers, the caches, and whole runs of main() against a local GitHub stand-in)
selftest_rules() {
  local tmp=$1 J=$HERE/scripts/ci/judge.py
  # a run of three seeds: good passes 3/3, weak is a known failure (wrong 100, 90, 110; containers 5)
  python3 -I - "$tmp" <<'PY'
import json, sys
d = sys.argv[1]
seeds = ['7', '8', '9']
def T(name, v, wrong=None, cw=None, det=('aa' * 8, 'aa' * 8)):
    out = [{'name': name, 'kind': k, 'seed': s, 'verdict': x, 'k': int(x == 'pass'), 'n': 1, 'sec': 10 + i, 'wrong': wrong[i] if wrong else None, 'cwrong': cw[i] if cw else None, 'det': det[0] if k == 'fixed' else 'bb' * 8}
           for i, (k, s, x) in enumerate(zip(('fixed', 's1', 's2'), seeds, v))]
    return out + [{**out[0], 'kind': 'rerun', 'det': det[1]}]
P, F = 'pass', 'fail'
good, weak = T('good', [P, P, P]), T('weak', [F, F, F], [100, 90, 110], [5, 5, 5])
def run(name, tests): json.dump({'id': 'r', 'sha': 'x', 'tests': tests}, open(f'{d}/run-{name}.json', 'w'))
run('ok', good + weak)
run('one', T('good', [P, F, P]) + weak)
run('two', T('good', [F, F, P]) + weak)
run('invalid', T('good', ['no_result', 'invalid', P]) + weak)
run('wrong', good + T('weak', [F, F, F], [100, 90, 121], [5, 5, 5]))
run('median', good + T('weak', [F, F, F], [111, 112, 113], [5, 5, 5]))
run('cont', good + T('weak', [F, F, F], [100, 90, 110], [5, 7, 5]))
run('crash', good + T('weak', [F, 'no_result', F], [100, None, 110], [5, None, 5]))
run('unjudged', good + T('weak', [F, F, F], [100, None, 110], [5, 5, 5]))
run('fixed', good + T('weak', [P, P, F], [0, 0, 110], [0, 0, 5]))
run('det', T('good', [P, P, P], det=('aa' * 8, 'cc' * 8)) + weak)
run('nodet', [t for t in good if t['kind'] != 'rerun'] + weak)
run('fewer', [t for t in good if t['kind'] != 's2'] + weak)
run('gone', weak)
run('new', good + weak + T('other', [P, P, P]))
b = {'tests': {'good': {'seeds': seeds, 'require': {'pass': 2, 'of': 3}},
               'weak': {'seeds': seeds, 'require': {'pass': 2, 'of': 3}, 'known_failure': {'reason': 'r', 'issue': 'i', 'max_wrong': 120, 'max_containers_wrong': 6}}}}
def base(name, f):
    c = json.loads(json.dumps(b)); f(c['tests']); json.dump(c, open(f'{d}/base-{name}.json', 'w'))
base('ok', lambda t: None)
base('loose', lambda t: t['weak']['known_failure'].update(max_wrong=500))
base('strict', lambda t: t['weak']['known_failure'].update(max_wrong=500, max_containers_wrong=9))
base('median', lambda t: t['weak']['known_failure'].update(max_median_wrong=105))
base('noissue', lambda t: t['weak']['known_failure'].pop('issue'))
base('nolimit', lambda t: [t['weak']['known_failure'].pop(k) for k in ('max_wrong', 'max_containers_wrong')])
base('seeds2', lambda t: t['good'].update(seeds=['7', '8'], require={'pass': 2, 'of': 2}))
PY
  jd() { python3 -I "$J" judge "$tmp/run-$1.json" "$tmp/base-${2:-ok}.json" ${3:+"$tmp/base-$3.json"} 2>/dev/null; }
  is() { jd "$1" | jq -e --arg w "$2" '.ok == false and (.fails | length == 1) and (.fails[0] | contains($w))' >/dev/null; }     # exactly this one complaint
  t "known failure within limits = ok, and the score says so" '[ "$(jd ok | jq -r "[.ok, .score] | join(\" \")")" = "true 1/2 pass, 1 known failure within limits" ]'
  t "known failures are listed"            'jd ok | jq -e ".known == [{test: \"weak\", within: true, pass: 0, of: 3, wrong: [100,90,110], containers_wrong: [5,5,5], limits: {max_wrong: 120, max_containers_wrong: 6}, reason: \"r\", issue: \"i\"}]" >/dev/null'
  t "one seed below 3/3 is allowed"        '[ "$(jd one | jq -r .ok)" = true ]'
  t "too few seeds pass = FAIL"            'is two "good: 1/3 pass, needs 2"'
  t "crash and INVALID are no pass"        'is invalid "good: 1/3 pass, needs 2"'
  t "known failure with more wrong cells"  'is wrong "weak: wrong 121 > 120"'
  t "known failure with a worse median"    'jd ok median | jq -e .ok >/dev/null && jd median | jq -e .ok >/dev/null && jd median median | jq -e ".fails == [\"weak: median wrong 112 > 105\"]" >/dev/null'
  t "known failure, more wrong containers" 'is cont "weak: containers wrong 7 > 6"'
  t "known failure that crashes"           'is crash "weak: no result: s1"'
  t "known failure without its number"     'is unjudged "weak: wrong: not judged on every seed"'
  t "known failure that passes = off the list" 'is fixed "weak: known failure passes now (2/3)"'
  t "two hashes on one seed = FAIL"        'is det "good: [det] differs on one seed"'
  t "no second run of the seed = FAIL"     'is nodet "good: no [det] hash pair"'
  t "a seed not run = FAIL"                'is fewer "good: s2 not run"'
  t "a test not run = FAIL"                'jd gone | jq -e ".ok == false and (.fails[0] | startswith(\"good: fixed not run\"))" >/dev/null'
  t "a test without a baseline = FAIL"     'is new "other: no entry in baseline.json"'
  t "unusable baselines are refused"       '! jd ok noissue && ! jd ok nolimit && ! jd ok seeds2 && ! jd ok none'
  t "loosened limits are named"            '[ "$(jd ok loose ok | jq -c .loosened)" = "[\"weak max_wrong\"]" ] && [ "$(jd ok ok strict | jq -c .loosened)" = "[]" ]'
  # the protection's answers
  local u='"url":"https://api.github.com/repos/x/y/branches/main/protection"' c='"required_status_checks":{"strict":false,"contexts":["aip-gate"]}' n='"allow_force_pushes":{"enabled":false},"allow_deletions":{"enabled":false}'
  t "protection ok"                        '[ "$(protection_state "{$u,$c,\"enforce_admins\":{\"enabled\":true},$n}")" = ok ]'
  t "protection absent"                    '[ "$(protection_state "{\"message\":\"Branch not protected\",\"status\":\"404\"}")" = "missing:main is not protected" ]'
  t "protection without the check"         '[[ $(protection_state "{$u,\"enforce_admins\":{\"enabled\":true},$n}") == missing:*aip-gate* ]]'
  t "protection without the admins"        '[[ $(protection_state "{$u,$c,\"enforce_admins\":{\"enabled\":false},$n}") == missing:*admins* ]]'
  t "protection not readable"              '[ "$(protection_state "")" = unreadable ] && [ "$(protection_state "{\"message\":\"Server Error\"}")" = unreadable ]'
  # the build caches: old ones go; gate, main-merge, a recent one and one in use stay
  local x=$tmp/target k; for k in old gate main-merge recent deep busy; do mkdir -p "$x/$k/host/release"; touch "$x/$k/host/release/f"; done
  find "$x" -mindepth 1 -exec touch -d '4 days ago' {} +; touch "$x/recent/.used" "$x/deep/host/release/f"; ln -s "$x/old" "$x/link"
  ( cd "$x/busy" && exec sleep 60 ) & local sl=$!; sleep 0.2
  prune_caches "$x" > "$tmp/prune.log"; kill "$sl" 2>/dev/null
  t "only the stale cache is deleted"      '[ "$(ls "$x" | tr "\n" " ")" = "busy deep gate link main-merge recent " ]'
  # whole runs of main(): a bare repository stands in for GitHub, gh and the long checks are stubs; $tmp/st = the statuses set
  git init -q --bare "$tmp/hub.git"; git -C "$tmp/r" push -q "$tmp/hub.git" "$A:refs/heads/main" "$B:refs/heads/main-stage"
  gate() {   # gate ROOT [STUB ...]: one run of main() in a subshell
    ( ROOT=$tmp/$1; URL=$tmp/hub.git; DRY=0; TARGETS=$tmp/none; shift
      gh_status() { echo "$2 ${1:0:8} $3" >> "$tmp/st"; }; gh_protection() { echo "{$u,$c,\"enforce_admins\":{\"enabled\":true},$n}"; }; free_gb() { echo 100; }; summary() { cp "$ROOT/progress.json" "$ROOT/progress.seen" 2>/dev/null; }
      checks_ad() { mkdir -p "$WT/scripts/ci"; cp "$tmp/base-ok.json" "$WT/scripts/ci/baseline.json"; NMD=x; }; sim_ci() { echo "$tmp/run-ok.json"; }
      local e; for e in "$@"; do eval "$e"; done; main ) >> "$tmp/gate.log" 2>&1; }
  hub() { git -C "$tmp/hub.git" rev-parse "$1"; }
  local b8=${B:0:8}
  : > "$tmp/st"; gate g1 'free_gb() { echo 59; }'; gate g1 'free_gb() { echo 59; }'
  t "low disk: status error, once"         '[ "$(cat "$tmp/st")" = "error $b8 aip-gate cannot run: only 59 GB free on the disk, needs 60" ]'
  : > "$tmp/st"; gate g1 'free_gb() { [ -e "$tmp/freed" ] && echo 70 || echo 59; }' 'prune_caches() { touch "$tmp/freed"; }' 'run_checks() { echo ran >> "$tmp/st"; }'
  t "low disk: caches go first, then it runs" '[ "$(tail -1 "$tmp/st")" = ran ]'
  : > "$tmp/st"; gate g2 'gh_protection() { echo "{\"message\":\"Branch not protected\"}"; }'
  t "main unprotected: status error, main stays" '[ "$(cat "$tmp/st")" = "error $b8 aip-gate cannot run: branch protection of main: main is not protected" ] && [ "$(hub main)" = "$A" ]'
  mkdir -p "$tmp/g3"; ( flock 9; exec sleep 60 ) 9>"$tmp/g3/lock" & sl=$!; sleep 0.2
  git clone -q --no-checkout "$tmp/hub.git" "$tmp/g3/repo"
  : > "$tmp/st"; echo $(( $(date +%s) - 10000 )) > "$tmp/g3/lock.since"; gate g3; cp "$tmp/st" "$tmp/st.young"
  echo $(( $(date +%s) - 10900 )) > "$tmp/g3/lock.since"; gate g3; gate g3; kill "$sl" 2>/dev/null
  t "lock held over 3 h: status error, not before" '[ ! -s "$tmp/st.young" ] && [ "$(cat "$tmp/st")" = "error $b8 aip-gate cannot run: another gate run has held the lock for over 180 min" ]'
  : > "$tmp/st"; gate g4 'checks_ad() { finish ERROR "npm ci failed"; return 1; }'; cp "$tmp/st" "$tmp/st.first"; gate g4 'checks_ad() { finish ERROR "npm ci failed"; return 1; }'; gate g4 'checks_ad() { finish ERROR "npm ci failed"; return 1; }'
  t "one ERROR stays pending"              '[ "$(cat "$tmp/st.first")" = "pending $b8 aip-gate: checks running" ]'
  t "ERROR twice in a row: status error, once" '[ "$(tail -n +2 "$tmp/st")" = "error $b8 aip-gate cannot run: error 2 times in a row: npm ci failed" ]'
  : > "$tmp/st"; gate g5 'LOCK_MAX=0' 'sim_ci() { return 75; }'
  t "CI lock held: status error"           'grep -q "^error $b8 aip-gate cannot run: the simulated CI.s lock" "$tmp/st"'
  : > "$tmp/st"; gate g6 'sim_ci() { echo "$tmp/run-wrong.json"; }'
  t "worse known failure: FAIL, main stays" '[ "$(tail -1 "$tmp/st")" = "failure $b8 aip-gate: simulated CI: weak: wrong 121 > 120" ] && [ "$(hub main)" = "$A" ] && [ "$(jq -r .verdict "$tmp/g6/last.json")" = FAIL ]'
  : > "$tmp/st"; gate g7 'checks_ad() { mkdir -p "$WT"; NMD=x; }'
  t "no baseline.json in the commit: FAIL" 'grep -q "^failure $b8 aip-gate: scripts/ci/baseline.json is missing" "$tmp/st" && [ "$(hub main)" = "$A" ]'
  : > "$tmp/st"; gate g8 'run_checks() { git -C "$tmp/r" push -q "$tmp/hub.git" "$C:refs/heads/main"; SCORE=x; finish PASS x; }'
  t "main moved during the run: no success" '! grep -q ^success "$tmp/st" && grep -q "^failure $b8 aip-gate: checks passed, but main moved" "$tmp/st" && [ "$(hub main)" = "$C" ]'
  git -C "$tmp/r" push -q -f "$tmp/hub.git" "$A:refs/heads/main"
  : > "$tmp/st"; gate g9
  t "PASS names the score, main = S"       '[ "$(tail -1 "$tmp/st")" = "success $b8 aip-gate: 1/2 pass, 1 known failure within limits" ] && [ "$(hub main)" = "$B" ]'
  t "last.json lists the known failures"   '[ "$(jq -r "[.verdict, (.sim.known | length), .sim.known[0].test, .description] | join(\" \")" "$tmp/g9/last.json")" = "PASS 1 weak 1/2 pass, 1 known failure within limits" ]'
  t "the running check is named, then gone" '[ "$(jq -r "[.sha[0:8], .step, .of, .name] | join(\" \")" "$tmp/g9/progress.seen")" = "$b8 5 5 simulated CI" ] && [ ! -e "$tmp/g9/progress.json" ]'
  t "no baseline is recorded from main"    '! grep -q "\"baseline\"" "$tmp/g9/state.json"'
}

# ---- selftest: the decision logic on fixtures in a temp dir, offline ------------------------------------------------------------------------
selftest() {
  local tmp ok=0 bad=0; tmp=$(mktemp -d) || exit 1; trap "rm -rf '$tmp'" EXIT
  t() { if eval "$2"; then ok=$((ok + 1)); else bad=$((bad + 1)); echo "FAIL: $1" >&2; fi; }
  local g="git -C $tmp/r -c user.name=t -c user.email=t@t -c commit.gpgsign=false"
  git init -q "$tmp/r" && $g commit -q --allow-empty -m A && local A; A=$($g rev-parse HEAD)
  $g commit -q --allow-empty -m B; local B; B=$($g rev-parse HEAD)
  $g checkout -q --detach "$A"; $g commit -q --allow-empty -m C; local C; C=$($g rev-parse HEAD)
  local st=$tmp/state.json; echo '{"judged":{},"baseline":null}' > "$st"
  t "stage ahead of main = judge"      '[ "$(decide "$tmp/r" "$B" "$A" "$st")" = judge ]'
  t "stage == main = none"             '[ "$(decide "$tmp/r" "$A" "$A" "$st")" = none:equal ]'
  t "stage behind main = none"         '[ "$(decide "$tmp/r" "$A" "$B" "$st")" = none:in-main ]'
  t "diverged = notbased"              '[ "$(decide "$tmp/r" "$C" "$B" "$st")" = notbased ]'
  t "no main-stage = none"             '[ "$(decide "$tmp/r" "" "$A" "$st")" = none:no-main-stage ]'
  jq --arg s "$B" '.judged[$s] = {verdict: "FAIL", published: true}' "$st" > "$st.1" && mv "$st.1" "$st"
  t "already judged = none"            '[ "$(decide "$tmp/r" "$B" "$A" "$st")" = none:judged ]'
  jq --arg s "$B" '.judged[$s] = {verdict: "PASS", published: false}' "$st" > "$st.1" && mv "$st.1" "$st"
  t "unpublished pass = publish"       '[ "$(decide "$tmp/r" "$B" "$A" "$st")" = publish ]'
  jq --arg s "$B" '.judged[$s] = {verdict: "FAIL", published: false}' "$st" > "$st.1" && mv "$st.1" "$st"
  t "unposted fail = publish"          '[ "$(decide "$tmp/r" "$B" "$A" "$st")" = publish ]'
  t "disk below floor"                 '! disk_ok 59 60'
  t "disk at floor"                    'disk_ok 60 60'
  t "disk unreadable"                  '! disk_ok "" 60'
  t "free_gb gives a number"           '[[ $(free_gb "$tmp") =~ ^[0-9]+$ ]]'
  printf 'x\nVERDICT: OK\n\n' > "$tmp/v1"; printf 'VERDICT: OK\nVERDICT: FAIL gate\n' > "$tmp/v2"; printf 'VERDICT: OK extra\n' > "$tmp/v3"
  t "validate OK"                      'validate_ok "$tmp/v1"'
  t "validate FAIL"                    '! validate_ok "$tmp/v2" && ! validate_ok "$tmp/v3" && ! validate_ok "$tmp/none"'
  echo '{"metadata":{"vulnerabilities":{"low":2,"moderate":1,"high":1,"critical":0}}}' > "$tmp/a1"; echo '{"metadata":{"vulnerabilities":{"low":3}}}' > "$tmp/a2"; echo 'npm ERR! network' > "$tmp/a3"
  t "audit high counted"               '[ "$(audit_count "$tmp/a1")" = 1 ]'
  t "audit clean"                      '[ "$(audit_count "$tmp/a2")" = 0 ]'
  t "audit no report = error"          '! audit_count "$tmp/a3" >/dev/null'
  t "description cut to 140"           '[ "$(short "$(printf "%0200d" 0)" | wc -c)" = 140 ]'
  t "root paths validated"             'valid_root /mnt/data/x && ! valid_root "rel/x" && ! valid_root "/a/../b" && ! valid_root "/a b"'
  selftest_rules "$tmp"
  echo "gate selftest: $ok ok, $bad failed"; [ "$bad" = 0 ]
}

DRY=0
case ${1:-} in
  --selftest) selftest; exit;;
  --dry-run) DRY=1; main;;
  "") main;;
  *) sed -n 2,14p "$0"; exit 2;;
esac
