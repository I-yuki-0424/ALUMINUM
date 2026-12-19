#!/usr/bin/env bash
# scripts/ops/gate.sh [--dry-run|--selftest]   the merge gate of main (owner 2026-12-11, docs/implemented/OPS-GATE-DEPLOY-v1.md): every change reaches main
# through the branch main-stage. A user timer (deploy/systemd/aip-gate.timer, every 5 min) runs this; one run judges the NEWEST main-stage commit S
# against main M and, only when every check passes, sets the GitHub commit status `aip-gate` = success on S and fast-forwards main to S (never a force push).
#   nothing to do   main-stage missing, S == M, S already in main, or S already judged (state.json)
#   FAIL at once    M is not an ancestor of S ("not based on main")
#   checks          in a detached worktree at S, stopping at the first failure: (s) static: cargo fmt --check AND clippy -D warnings of rust/aipbot, both always run, first locations of both in the FAIL (plan 104 t3); (a) npm test (node:20-slim, no network); (b) npm audit --omit=dev
#                   (high/critical = FAIL); (c) every test of rust/aipbot (fmt and clippy ran in (s)) through scripts/pc/rust.sh (the gate's persistent target, incremental; the VPS or the PC); (d) NAME=gate scripts/pc/validate.sh fast 14 (last line `VERDICT: OK`);
#                   (e) the simulated CI on several seeds (SEEDS=5 RERUN=1 REF=<sha> scripts/sim/ci.sh), judged by scripts/ci/judge.py against the limits that S
#                   carries in scripts/ci/baseline.json: absolute numbers, never main's last result.
#   docs only       (plan 105) when EVERY file of `git diff --name-only --no-renames M S` is under docs/ or ends in .md and none is in DOCS_READ (documents that code or tests
#                   read): no disk plan, no (s)-(e); in the worktree at S only `python3 scripts/flows/check.py --strict` (docs-check) and `scripts/flows/render.sh --check`
#                   (docs-render), after the protection check. PASS publishes and fast-forwards main as usual. An empty diff, a failed diff or any other file = the full path.
# Three outcomes: PASS (the status names the score, e.g. `9/11 pass, 2 known failures within limits`), FAIL (status failure, <= 140 characters naming the check; S is
# never judged again) and ERROR (something outside the commit failed: npm ci, the audit service, GitHub): not judged, the next run tries again. A PASS whose status or push
# failed is kept as "unpublished" and only published again; success is set only on a commit that main can still fast-forward to.
# Disk (plan 103, 2026-12-19): the gate never stops for disk space it could make itself. Before every run it deletes every build cache that nothing uses, whatever its age (scripts/ops/prune.sh:
# aip/target/*, aip/src/*, tmp/aipbot-*, dangling docker images; the gate's own target last). Its floor is what the run needs on the VPS: GATE_BASE_GB (npm, simulated CI) plus GATE_RUST_GB for the
# Rust target while Rust runs there. Short of the full floor with the PC reachable, the Rust checks (c) and (d) are pinned to the PC (RUST_ON=pc). `cannot disk` (status `error`) remains only for
# the PC away or out of disk AND the VPS below the floor after pruning; a low disk is never a FAIL. A gate that CANNOT run says so on the commit (status `error` with the reason): that,
# another gate run or the simulated CI's lock holding for GATE_LOCK_MAX (10800) s, main not protected on GitHub, a second ERROR in a row. rust.sh exit 75 (both machines full) is an ERROR, not a FAIL.
# State, reports: $GATE_ROOT (/mnt/data/forgeaip-play/ops/gate): state.json, last.json, cannot.json (the last reason it could not run), progress.json (the check that runs now), runs/<time>-<sha8>.{log,json},
# repo/ (own clone), wt/ (the worktree), nm/<lock hash>/ (node_modules per package-lock.json), simci/ (the gate's own simulated-CI history), simci-repo/ (ci.sh's clone).
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
URL=https://github.com/I-yuki-0424/ALUMINUM.git
GH_REPO=I-yuki-0424/ALUMINUM
CONTEXT=aip-gate
NPM_IMG=node:20-slim
ROOT=${GATE_ROOT:-/mnt/data/forgeaip-play/ops/gate}
LOCK_MAX=${GATE_LOCK_MAX:-10800}
SEEDS=5                                         # seeds per test in the simulated CI (baseline.json lists them)
# Documents that code or tests read: a diff touching one takes the full path even when it is docs only. Found on 2026-12-19 by grepping tests/ scripts/ src/ rust/ tools/
# public/ deploy/ docker/ rl3/ moe/ modpack/ aux_console/ .github/ for readFileSync, path.join, open(), read_to_string, include_str!/include_bytes!, cat/grep/sed of paths under
# docs/ and of *.md (root files too). An entry ending in / is a prefix. Everything else check.py reads under docs/flows is judged by the docs path's own check.
DOCS_READ=(
  docs/flows/TEST-COVERAGE.md            # tests/test_flows_pure.js: a row per gate check and per line of scripts/ci/plan.txt
  docs/flows/coverage.tsv                # tests/test_flows_pure.js, scripts/flows/check.py
  docs/flows/README.md                   # scripts/flows/check.py (the diagram list)
  docs/core/MASTER_GUIDANCE.xml          # scripts/tk_start_claude.sh (--append-system-prompt-file)
  docs/implemented/COMMAND-STACK-v1.md   # named by tests/test_stack_pure.js and tests/test_route_pure.js as their specification
  docs/proposed/RL-TRAINING-v2.md        # named by tests/test_rl_v2_pure.js
  docs/proposed/bot-rust/service.md      # named by tests/test_work_remote_pure.js and tests/test_work_remote_commands_pure.js
  data/wiki/                             # src/wiki_rag.js reads every data/wiki/*.md; src/web_ui_server.js and scripts/crawl_wiki_sources.py crawl4ai_status.md
)
export GIT_LFS_SKIP_SMUDGE=1 XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/1000} DOCKER_HOST=${DOCKER_HOST:-unix:///run/user/1000/docker.sock}

. "$HERE/scripts/ops/prune.sh"      # free_gb, cache_in_use, prune_for, GATE_BASE_GB, GATE_RUST_GB
. "$HERE/scripts/pc/host.sh"         # pc_up (is the PC there, has it disk)
say() { echo "[gate $(date '+%F %T')] $*"; }
die() { echo "gate: $*" >&2; exit 2; }
valid_root() { [[ $1 =~ ^/[A-Za-z0-9._/-]+$ && $1 != *..* ]]; }
is_sha() { [[ $1 =~ ^[0-9a-f]{40}$ ]]; }

# ---- decision logic (pure: used by the run and by --selftest) -------------------------------------------------------------------------------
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
# held_for FILE: seconds since the lock holder wrote FILE (its start); a holder that wrote none counts from the first time it is seen
held_for() { local t; t=$(cat "$1" 2>/dev/null); [[ $t =~ ^[0-9]+$ ]] || { t=$(date +%s); echo "$t" > "$1"; }; echo $(( $(date +%s) - t )); }
# validate_ok LOG: the last non-empty line is exactly `VERDICT: OK`
validate_ok() { [ "$(grep -v '^[[:space:]]*$' "$1" 2>/dev/null | tail -1)" = "VERDICT: OK" ]; }
# audit_count JSON_FILE: high + critical advisories of `npm audit --json`, or nothing when the file is not an audit report (ERROR)
audit_count() { jq -er '.metadata.vulnerabilities | ((.high // 0) + (.critical // 0))' "$1" 2>/dev/null; }
# static_where LOG: the first error locations of cargo fmt --check and clippy in LOG -> `fmt a.rs:12 | clippy claim.rs:807` (file base names; what is missing is left out)
static_where() {
  local f c
  f=$(grep -o 'Diff in [^ ]*' "$1" 2>/dev/null | sed 's/^Diff in //; s/:$//; s#.*/##; s/\(:[0-9]*\):[0-9]*$/\1/' | head -2 | tr '\n' ' ')
  c=$(grep -o -- '--> [^ ]*:[0-9]*' "$1" 2>/dev/null | sed 's/^--> //; s#.*/##; s/\(:[0-9]*\):[0-9]*$/\1/' | head -2 | tr '\n' ' ')
  printf '%s' "${f:+fmt ${f% }}${f:+${c:+ | }}${c:+clippy ${c% }}"
}
# docs_only: the NUL-separated names of `git diff -z --name-only` on stdin -> true when there is at least one, every one is under docs/ or ends in .md, none is in DOCS_READ
docs_only() {
  local f x n=0
  while IFS= read -r -d '' f; do
    n=$((n + 1))
    [[ $f == docs/* || $f == *.md ]] || return 1
    for x in "${DOCS_READ[@]}"; do [[ $f == "$x" || ( $x == */ && $f == "$x"* ) ]] && return 1; done
  done
  [ "$n" -gt 0 ]
}
# docs_diff REPO M S: true when the change from M to S is docs only (pipefail: a failed diff is not)
docs_diff() { git -C "$1" diff -z --name-only --no-renames "$2" "$3" -- 2>/dev/null | docs_only; }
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

# step N NAME [OF]: which of the OF (6; 2 on the docs path) checks runs since when (progress.json, removed at the end); the Update page reads it from the summary
step() { jq -n --arg s "$S" --argjson n "$1" --arg name "$2" --argjson of "${3:-6}" --argjson t0 "$T0" --argjson t "$(date +%s)" '{sha: $s, step: $n, of: $of, name: $name, started: $t0, at: $t}' > "$ROOT/.progress.$$" && mv -f "$ROOT/.progress.$$" "$ROOT/progress.json"; summary; }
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
  t=$(date +%s); step 6 "simulated CI"; say "(e) SEEDS=$SEEDS RERUN=1 REF=${S:0:8} scripts/sim/ci.sh"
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
  [ "$DOCS" = 1 ] && { run_docs; return; }
  checks_ad || return
  check_sim "$NMD" || return
  finish PASS "$SCORE"
}

# make_wt: the worktree at S (one fixed path, reset every run)
make_wt() {
  git -C "$REPO" worktree prune
  if [ -e "$WT/.git" ]; then git -C "$WT" checkout -q --detach --force "$S" && git -C "$WT" clean -qfdx || { finish ERROR "worktree at S not made"; return 1; }
  else rm -rf "$WT"; git -C "$REPO" worktree add -q -f --detach "$WT" "$S" || { finish ERROR "worktree at S not made"; return 1; }; fi
}

# the docs path (plan 105): S's own flows check and render check, in the worktree at S (never the running release's copies)
docs_check() { (cd "$WT" && timeout 10m python3 -I scripts/flows/check.py --strict); }
docs_render() { (cd "$WT" && timeout 10m bash scripts/flows/render.sh --check); }
run_docs() {
  local t rc out
  make_wt || return 1
  t=$(date +%s); step 1 "docs: flows check" 2; say "(docs) python3 scripts/flows/check.py --strict"
  docs_check > "$ROOT/runs/$TAG.docs.log" 2>&1; rc=$?; tail -5 "$ROOT/runs/$TAG.docs.log"
  [ "$rc" != 127 ] || { check_done docs-check error $(( $(date +%s) - t )) "python3 missing"; finish ERROR "docs: python3 not found"; return 1; }
  out=$(grep -v '^[[:space:]]*$' "$ROOT/runs/$TAG.docs.log" | head -1)
  [ "$rc" = 0 ] || { check_done docs-check fail $(( $(date +%s) - t )) "exit $rc: $out"; finish FAIL "docs only: flows/check.py --strict: ${out:-exit $rc}"; return 1; }
  check_done docs-check ok $(( $(date +%s) - t ))
  t=$(date +%s); step 2 "docs: render check" 2; say "(docs) scripts/flows/render.sh --check"
  docs_render > "$ROOT/runs/$TAG.render.log" 2>&1; rc=$?; tail -5 "$ROOT/runs/$TAG.render.log"
  out=$(grep -v '^[[:space:]]*$' "$ROOT/runs/$TAG.render.log" | head -1)
  [ "$rc" = 0 ] || { check_done docs-render fail $(( $(date +%s) - t )) "exit $rc: $out"; finish FAIL "docs only: flows/render.sh --check: ${out:-exit $rc}"; return 1; }
  check_done docs-render ok $(( $(date +%s) - t ))
  SCORE="docs only: flows check and render check ok"
  finish PASS "$SCORE"
}

checks_ad() {   # the worktree at S and the checks (a) to (d); sets NMD
  local t nmd rc out n
  make_wt || return 1
  nmd=$(ensure_nm "$S") || { finish ERROR "npm ci failed"; return 1; }; NMD=$nmd

  # (s) static: fmt AND clippy, both always run (a fault in one never hides the other), before the long checks; the same rust.sh, target and RUST_ON as (c)
  t=$(date +%s); step 1 "static (fmt, clippy)"; say "(s) NAME=gate scripts/pc/rust.sh run 'cargo fmt --check; cargo clippy -D warnings' of rust/aipbot (RUST_ON=$GATE_RUST_ON)"
  (cd "$WT" && NAME=gate RUST_ON=$GATE_RUST_ON FX_CHECK=1 nice -n 10 timeout 1h scripts/pc/rust.sh run 'f=0; cd rust/aipbot && { cargo +1.99.1 fmt --check || f=1; cargo +1.99.1 clippy -q --all-targets -- -D warnings || f=1; [ $f = 0 ]; }') > "$ROOT/runs/$TAG.static.log" 2>&1; rc=$?
  tail -8 "$ROOT/runs/$TAG.static.log"
  [ "$rc" != 75 ] || { check_done static error $(( $(date +%s) - t )) "rust.sh busy"; finish ERROR "Rust static checks: both machines busy (rust.sh exit 75)"; return 1; }
  if [ "$rc" != 0 ]; then
    out=$(static_where "$ROOT/runs/$TAG.static.log"); check_done static fail $(( $(date +%s) - t )) "exit $rc: ${out:-no location in the log}"
    finish FAIL "static (fmt/clippy) failed: ${out:-exit $rc}"; return 1
  fi
  check_done static ok $(( $(date +%s) - t ))

  # (a) npm test
  t=$(date +%s); step 2 "npm test"; say "(a) npm test"
  nice -n 10 timeout 45m docker run --rm --name "aip-gate-npmtest-$$" --network none -v "$WT":/w -v "$nmd/node_modules":/w/node_modules:ro -w /w "$NPM_IMG" npm test > "$ROOT/runs/$TAG.npmtest.log" 2>&1; rc=$?
  docker kill "aip-gate-npmtest-$$" >/dev/null 2>&1; tail -5 "$ROOT/runs/$TAG.npmtest.log"
  [ "$rc" = 0 ] || { check_done npm-test fail $(( $(date +%s) - t )) "exit $rc"; finish FAIL "npm test failed (exit $rc)"; return 1; }
  check_done npm-test ok $(( $(date +%s) - t ))

  # (b) npm audit
  t=$(date +%s); step 3 "npm audit"; say "(b) npm audit --omit=dev"
  timeout 10m docker run --rm --name "aip-gate-audit-$$" -v "$nmd":/w:ro -w /w "$NPM_IMG" npm audit --omit=dev --audit-level=high --json > "$ROOT/runs/$TAG.audit.json" 2>/dev/null
  docker kill "aip-gate-audit-$$" >/dev/null 2>&1
  n=$(audit_count "$ROOT/runs/$TAG.audit.json") || { check_done npm-audit error $(( $(date +%s) - t )) "no report"; finish ERROR "npm audit gave no report"; return 1; }
  jq -c '.metadata.vulnerabilities' "$ROOT/runs/$TAG.audit.json"
  [ "$n" = 0 ] || { check_done npm-audit fail $(( $(date +%s) - t )) "$n high/critical"; finish FAIL "npm audit: $n high/critical advisories"; return 1; }
  check_done npm-audit ok $(( $(date +%s) - t )) "$(jq -c '.metadata.vulnerabilities' "$ROOT/runs/$TAG.audit.json")"

  # (c) the bot host's checks, through rust.sh: the gate's persistent target (incremental), the cached corpus, world and capture of the parity and host_sim tests (FX_CHECK=1 refreshes the PC's copies)
  t=$(date +%s); step 4 "bot host tests"; say "(c) NAME=gate scripts/pc/rust.sh run 'cargo test' of rust/aipbot (RUST_ON=$GATE_RUST_ON)"
  (cd "$WT" && NAME=gate RUST_ON=$GATE_RUST_ON FX_CHECK=1 nice -n 10 timeout 3h scripts/pc/rust.sh run 'cd rust/aipbot && cargo +1.99.1 test -q') > "$ROOT/runs/$TAG.bottest.log" 2>&1; rc=$?
  tail -8 "$ROOT/runs/$TAG.bottest.log"
  [ "$rc" != 75 ] || { check_done bot-test error $(( $(date +%s) - t )) "rust.sh busy"; finish ERROR "Rust checks: both machines busy (rust.sh exit 75)"; return 1; }
  [ "$rc" = 0 ] || { check_done bot-test fail $(( $(date +%s) - t )) "exit $rc"; finish FAIL "rust/aipbot tests failed (exit $rc)"; return 1; }
  check_done bot-test ok $(( $(date +%s) - t ))

  # (d) the merge gate of the Rust server
  t=$(date +%s); step 5 "Rust server checks"; say "(d) NAME=gate scripts/pc/validate.sh fast 14"
  (cd "$WT" && NAME=gate RUST_ON=$GATE_RUST_ON nice -n 10 timeout 5h scripts/pc/validate.sh fast 14) > "$ROOT/runs/$TAG.validate.log" 2>&1
  tail -12 "$ROOT/runs/$TAG.validate.log"
  out=$(grep -v '^[[:space:]]*$' "$ROOT/runs/$TAG.validate.log" | tail -1)
  validate_ok "$ROOT/runs/$TAG.validate.log" || ! grep -q 'no free slot on either machine\|pc busy: no room' "$ROOT/runs/$TAG.validate.log" || { check_done validate error $(( $(date +%s) - t )) "rust.sh busy"; finish ERROR "Rust server checks: both machines busy (rust.sh exit 75)"; return 1; }
  validate_ok "$ROOT/runs/$TAG.validate.log" || { check_done validate fail $(( $(date +%s) - t )) "$out"; finish FAIL "validate.sh: ${out:-no verdict (timeout?)}"; return 1; }
  check_done validate ok $(( $(date +%s) - t ))
}

# disk_plan: frees the VPS disk and decides where Rust runs: sets GATE_RUST_ON (auto | pc) and returns 0, or returns 1 with DISK_WHY (the one case of `cannot disk`)
#   1. prune every unused build cache (any age; the gate's own target kept) down to the full floor GATE_BASE_GB + GATE_RUST_GB: Rust runs wherever host.sh picks;
#   2. short, PC up: prune to the base floor alone (the gate's target too, if that is the only way) and pin Rust to the PC;
#   3. short, PC away or out of disk: prune once more, the gate's own target included; below the full floor still: cannot.
disk_plan() {
  local full=$((GATE_BASE_GB + GATE_RUST_GB)) f
  GATE_RUST_ON=auto
  PRUNE_KEEP_GATE=1 prune_for "$full"; f=$(free_gb /); disk_ok "$f" "$full" && return 0
  if pc_up; then
    prune_for "$GATE_BASE_GB"; f=$(free_gb /)
    disk_ok "$f" "$GATE_BASE_GB" && { GATE_RUST_ON=pc; say "disk: ${f} GB free (< $full): the Rust checks run on the PC"; return 0; }
    DISK_WHY="only ${f:-?} GB free on the VPS after deleting every unused build cache, the base floor is $GATE_BASE_GB GB (PC is up)"; return 1
  fi
  prune_for "$full"; f=$(free_gb /); disk_ok "$f" "$full" && return 0
  DISK_WHY="only ${f:-?} GB free on the VPS after deleting every unused build cache (needs $full), and the PC is not usable: ${PC_WHY:-no answer}"; return 1
}

main() {
  valid_root "$ROOT" || die "bad GATE_ROOT"
  [[ $GATE_BASE_GB =~ ^[0-9]{1,4}$ && $GATE_RUST_GB =~ ^[0-9]{1,4}$ ]] || die "bad GATE_BASE_GB or GATE_RUST_GB"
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
  DOCS=0; [ "$d" = judge ] && docs_diff "$REPO" "$M" "$S" && DOCS=1
  if [ "$DRY" = 1 ]; then
    say "main-stage ${S:-none} main ${M:-none}: $d"
    case $d in
      judge) [ "$DOCS" = 1 ] && { say "docs only (every changed file under docs/ or *.md, none read by code): would run in $WT at ${S:0:8}: protection of main ($(protection_state "$(gh_protection)")), scripts/flows/check.py --strict, scripts/flows/render.sh --check; no disk plan, no other check; on PASS: status success + push ${S:0:8} to main"; exit 0; }
             say "would run in $WT at ${S:0:8}: protection of main ($(protection_state "$(gh_protection)")), static (fmt + clippy), npm test, npm audit, scripts/bot/test.sh --tests, validate.sh fast 14, simulated CI on $SEEDS seeds; on PASS: status success + push ${S:0:8} to main"
             disk_ok "$(free_gb /)" $((GATE_BASE_GB + GATE_RUST_GB)) || say "would first delete every unused build cache: only $(free_gb /) GB free (< $((GATE_BASE_GB + GATE_RUST_GB))), then pin Rust to the PC if still short";;
      notbased) say "would set status failure on ${S:0:8}: not based on main";;
      publish) say "would publish the earlier PASS of ${S:0:8} (status + push)";;
    esac
    exit 0
  fi
  case $d in none:*) exit 0;; esac
  free=$(free_gb /)
  GATE_RUST_ON=auto
  if [ "$d" = judge ] && [ "$DOCS" = 0 ]; then
    disk_plan || { cannot disk "$DISK_WHY"; exit 1; }
    free=$(free_gb /)
  fi
  is_sha "$S" && is_sha "$M" || die "bad refs"
  [ "$d" = notbased ] || check_protection || exit 1
  T0=$(date +%s); TAG=$(date +%Y%m%d-%H%M%S)-${S:0:8}; LOG=$ROOT/runs/$TAG.log
  exec >>"$LOG" 2>&1
  say "main-stage ${S:0:8} main ${M:0:8}: $d$([ "$DOCS" = 1 ] && echo ' (docs only)') (free / ${free} GB)"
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
  # the build caches (plan 103): the rule ignores age (a 4-day-old and a 1-hour-old cache go), keeps one in use, one written a minute ago, a link, the gate's own target (until it is the only way), and stops once the need is met
  local pb=$tmp/pb k; mkdir -p "$pb/tmp"
  mkprune() { rm -rf "$pb"; for k in old hour gate main-merge recent busy; do mkdir -p "$pb/aip/target/$k/host/release"; touch "$pb/aip/target/$k/host/release/f"; done
              mkdir -p "$pb/aip/src/a" "$pb/aip/src/b" "$pb/tmp/aipbot-x" "$pb/tmp/aipbot-target-y" "$pb/tmp/keep-me"; ln -s "$pb/aip/target/old" "$pb/aip/target/link"
              find "$pb" -mindepth 1 ! -type l -exec touch -d '4 days ago' {} +; find "$pb/aip/target/hour" -exec touch -d '1 hour ago' {} +; touch "$pb/aip/target/recent" "$pb/aip/target/recent/host"; }
  ( cd "$pb" 2>/dev/null; true ); mkprune; mkdir -p "$pb/aip/target/busy"; ( cd "$pb/aip/target/busy" && exec sleep 60 ) & local sl=$!; sleep 0.2
  ( free_gb() { echo 1; }; PRUNE_BASE=$pb PRUNE_DOCKER=0 PRUNE_KEEP_GATE=1 prune_for 9999 ) 2> "$tmp/prune.log"
  t "prune ignores age, keeps in use / recent / a link / the gate" '[ "$(ls "$pb/aip/target" | tr "\n" " ")" = "busy gate link recent " ] && [ -z "$(ls "$pb/aip/src")" ] && [ "$(ls "$pb/tmp" | tr "\n" " ")" = "keep-me " ]'
  t "prune says what it kept"             'grep -q "busy: in use, kept" "$tmp/prune.log"'
  ( free_gb() { echo 1; }; PRUNE_BASE=$pb PRUNE_DOCKER=0 prune_for 9999 ) 2>/dev/null
  t "the gate's own target goes last, when it is the only way" '[ "$(ls "$pb/aip/target" | tr "\n" " ")" = "busy link recent " ]'
  mkprune; mkdir -p "$pb/aip/target/busy"
  ( free_gb() { [ -d "$pb/aip/target/main-merge" ] && echo 10 || echo 50; }; PRUNE_BASE=$pb PRUNE_DOCKER=0 prune_for 40 ) 2>/dev/null
  t "prune stops once the need is met"    '[ -d "$pb/aip/target/old" ] && [ -d "$pb/aip/src/a" ] && [ ! -d "$pb/aip/target/main-merge" ]'
  ( free_gb() { echo 50; }; PRUNE_BASE=$pb PRUNE_DOCKER=0 prune_for 40 ) 2>/dev/null
  t "enough room: nothing is touched"     '[ -d "$pb/aip/target/old" ] && [ -d "$pb/tmp/aipbot-x" ]'
  kill "$sl" 2>/dev/null
  # whole runs of main(): a bare repository stands in for GitHub, gh and the long checks are stubs; $tmp/st = the statuses set
  git init -q --bare "$tmp/hub.git"; git -C "$tmp/r" push -q "$tmp/hub.git" "$A:refs/heads/main" "$B:refs/heads/main-stage"
  gate() {   # gate ROOT [STUB ...]: one run of main() in a subshell
    ( ROOT=$tmp/$1; URL=$tmp/hub.git; DRY=0; shift
      gh_status() { echo "$2 ${1:0:8} $3" >> "$tmp/st"; }; gh_protection() { echo "{$u,$c,\"enforce_admins\":{\"enabled\":true},$n}"; }; free_gb() { echo 100; }; prune_for() { :; }; pc_up() { return 0; }; summary() { cp "$ROOT/progress.json" "$ROOT/progress.seen" 2>/dev/null; }
      checks_ad() { mkdir -p "$WT/scripts/ci"; cp "$tmp/base-ok.json" "$WT/scripts/ci/baseline.json"; NMD=x; }; sim_ci() { echo "$tmp/run-ok.json"; }
      local e; for e in "$@"; do eval "$e"; done; main ) >> "$tmp/gate.log" 2>&1; }
  hub() { git -C "$tmp/hub.git" rev-parse "$1"; }
  local b8=${B:0:8}
  # disk (plan 103): the full floor is GATE_BASE_GB + GATE_RUST_GB (35); below it with the PC up Rust is pinned to the PC; with the PC away it is `cannot`; never a FAIL
  : > "$tmp/st"; gate g1 'free_gb() { echo 25; }' 'pc_up() { return 1; }' 'PC_WHY="PC did not answer within 8 s"'; gate g1 'free_gb() { echo 25; }' 'pc_up() { return 1; }'
  t "low disk, PC away: status error, once" '[ "$(cat "$tmp/st")" = "error $b8 aip-gate cannot run: only 25 GB free on the VPS after deleting every unused build cache (needs 35), and the PC is not usable: PC did not answer within 8 s" ]'
  : > "$tmp/st"; gate g1b 'free_gb() { echo 25; }' 'pc_up() { return 1; }' 'run_checks() { echo "ran $GATE_RUST_ON" >> "$tmp/st"; }'
  t "low disk never produces a FAIL (PC away)" '! grep -q "^failure\|^success\|^ran" "$tmp/st"'
  : > "$tmp/st"; gate g1c 'free_gb() { echo 25; }' 'run_checks() { echo "ran $GATE_RUST_ON" >> "$tmp/st"; }'
  t "low disk, PC up: Rust runs on the PC" '[ "$(tail -1 "$tmp/st")" = "ran pc" ] && ! grep -q "^failure\|^error" "$tmp/st"'
  : > "$tmp/st"; gate g1d 'free_gb() { echo 10; }' 'run_checks() { echo "ran $GATE_RUST_ON" >> "$tmp/st"; }'
  t "below the base floor even with the PC up: cannot, not FAIL" 'grep -q "^error $b8 aip-gate cannot run: only 10 GB free on the VPS after deleting every unused build cache, the base floor is 15 GB" "$tmp/st" && ! grep -q "^failure\|^ran" "$tmp/st"'
  : > "$tmp/st"; gate g1e 'free_gb() { [ -e "$tmp/freed" ] && echo 70 || echo 25; }' 'prune_for() { touch "$tmp/freed"; }' 'run_checks() { echo "ran $GATE_RUST_ON" >> "$tmp/st"; }'
  t "low disk: caches go first, then Rust runs where host.sh picks" '[ "$(tail -1 "$tmp/st")" = "ran auto" ]'
  : > "$tmp/st"; gate g1f 'free_gb() { echo 70; }' 'run_checks() { echo "ran $GATE_RUST_ON" >> "$tmp/st"; }'
  t "enough disk: nothing pinned"         '[ "$(tail -1 "$tmp/st")" = "ran auto" ]'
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
  t "the running check is named, then gone" '[ "$(jq -r "[.sha[0:8], .step, .of, .name] | join(\" \")" "$tmp/g9/progress.seen")" = "$b8 6 6 simulated CI" ] && [ ! -e "$tmp/g9/progress.json" ]'
  t "no baseline is recorded from main"    '! grep -q "\"baseline\"" "$tmp/g9/state.json"'
  # the docs path (plan 105): main A1 carries stand-ins of scripts/flows/check.py (fails while docs/broken.md exists) and render.sh; each main-stage below is one commit on A1
  local w="$g worktree" fx=$tmp/fx; $w add -q --detach "$fx" "$A"
  mkdir -p "$fx/scripts/flows" && printf 'import os, sys\nb = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../docs/broken.md")\nprint("broken: docs/broken.md" if os.path.exists(b) else "ok")\nsys.exit(1 if os.path.exists(b) else 0)\n' > "$fx/scripts/flows/check.py"
  printf 'echo "render --check: 0 diagrams match their sources"\n' > "$fx/scripts/flows/render.sh"
  fxc() { git -C "$fx" -c user.name=t -c user.email=t@t -c commit.gpgsign=false add -A && git -C "$fx" -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q -m "$1" && git -C "$fx" rev-parse HEAD; }
  local A1 D E F G k; A1=$(fxc A1)
  mkone() { git -C "$fx" checkout -q --detach "$A1"; local f; for f in "$@"; do mkdir -p "$fx/$(dirname "$f")"; echo x > "$fx/$f"; done; fxc "$1"; }
  D=$(mkone docs/x.md README.md docs/flows/ops/y.svg); E=$(mkone docs/x.md docs/flows/TEST-COVERAGE.md); F=$(mkone docs/x.md src/z.js); G=$(mkone docs/broken.md)
  git -C "$fx" push -q "$tmp/hub.git" "$D:refs/heads/fx-d" "$E:refs/heads/fx-e" "$F:refs/heads/fx-f" "$G:refs/heads/fx-g" 2>/dev/null
  stage() { git -C "$fx" push -q -f "$tmp/hub.git" "$A1:refs/heads/main" "$1:refs/heads/main-stage"; : > "$tmp/st"; }
  dn() { printf '%s\0' "$@" | docs_only; }
  t "docs only: docs/** and *.md anywhere"  'dn docs/a.md README.md src/work/README.md docs/flows/ops/x.svg'
  t "docs only: an empty diff is not"      '! printf "" | docs_only'
  t "docs only: a listed doc is not"       '! dn docs/a.md docs/flows/TEST-COVERAGE.md && ! dn docs/flows/coverage.tsv && ! dn docs/core/MASTER_GUIDANCE.xml'
  t "docs only: a listed prefix is not"    '! dn data/wiki/combat.md && dn data/other.md'
  t "docs only: one code file is not"      '! dn docs/a.md src/x.js && ! dn scripts/flows/check.py'
  t "docs only: the diff of M..S, not of the head commit" 'docs_diff "$tmp/hub.git" "$A1" "$D" && ! docs_diff "$tmp/hub.git" "$A1" "$F" && ! docs_diff "$tmp/hub.git" "$A1" nosuchref'
  local full="checks_ad() { echo full >> \"\$tmp/st\"; finish ERROR stub; return 1; }"
  stage "$D"; gate g10 'free_gb() { echo 1; }' 'pc_up() { return 1; }' 'prune_for() { echo prune >> "$tmp/st"; }' "$full"
  t "docs only at 1 GB free: docs checks alone, PASS, main = S" '[ "$(tail -1 "$tmp/st")" = "success ${D:0:8} aip-gate: docs only: flows check and render check ok" ] && [ "$(hub main)" = "$D" ] && ! grep -q "^full\|^prune\|^error" "$tmp/st"'
  t "docs only: last.json names the docs checks" '[ "$(jq -r "[.verdict, (.checks[].name)] | join(\" \")" "$tmp/g10/last.json")" = "PASS protection docs-check docs-render" ] && [ "$(jq -r .of "$tmp/g10/progress.seen")" = 2 ]'
  stage "$E"; gate g11 "$full"
  t "a listed doc in the diff: the full path" 'grep -q "^full" "$tmp/st" && [ "$(hub main)" = "$A1" ]'
  stage "$F"; gate g12 "$full"
  t "docs and code: the full path"         'grep -q "^full" "$tmp/st" && [ "$(hub main)" = "$A1" ]'
  stage "$G"; gate g13 "$full"
  t "docs only, check.py fails: FAIL, main stays" '[ "$(tail -1 "$tmp/st")" = "failure ${G:0:8} aip-gate: docs only: flows/check.py --strict: broken: docs/broken.md" ] && [ "$(hub main)" = "$A1" ] && ! grep -q "^full" "$tmp/st"'
  $w remove -f "$fx" 2>/dev/null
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
  printf 'Diff in /root/aip/rust/aipbot/src/a/b.rs:12:\n+x\nerror: needless\n   --> src/build/claim.rs:807:13\n   --> src/x.rs:9:1\n' > "$tmp/sl"
  t "static: locations of fmt and clippy, base names" '[ "$(static_where "$tmp/sl")" = "fmt b.rs:12 | clippy claim.rs:807:13 x.rs:9:1" ] || [ "$(static_where "$tmp/sl")" = "fmt b.rs:12 | clippy claim.rs:807 x.rs:9" ]'
  printf '   --> src/build/claim.rs:807:13\n' > "$tmp/sl"; t "static: clippy alone" '[ "$(static_where "$tmp/sl")" = "clippy claim.rs:807" ]'
  : > "$tmp/sl"; t "static: no location, nothing" '[ -z "$(static_where "$tmp/sl")" ]'
  local body; body=$(declare -f checks_ad)
  t "order: static before npm test, audit, bot tests, validate" '[ "$(grep -o "(s) NAME\|(a) npm test\|(b) npm audit\|(c) NAME\|(d) NAME" <<< "$body" | tr "\n" " ")" = "(s) NAME (a) npm test (b) npm audit (c) NAME (d) NAME " ]'
  t "static runs fmt and clippy both; the test step runs neither" 'grep -q "fmt --check || f=1; cargo +1.99.1 clippy" <<< "$body" && ! grep -q "test -q.*clippy\|clippy.*&& cargo +1.99.1 test" <<< "$body"'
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
