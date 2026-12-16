#!/usr/bin/env bash
# scripts/ops/status.sh [--json | --write FILE]   what every standing container runs (docs/implemented/OPS-GATE-DEPLOY-v1.md section 3): one line per running
# fabric121-*, forgeaip-w*-* and aipsim-human container: name, commit (or its source), commits behind the gated main, age (since start), reason.
# BEHIND counts against the deploy target of scripts/ops/deploy.sh (the newest commit of main with aip-gate = success, else the current release). Read only.
# Exit 1 when a managed service (creative, survival, hub) has been behind it for over 1 h. deploy.sh writes --write ops/deploy/status.json every run.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/deploy.sh"
LATE_AFTER=3600

age() { local s=$1; if [ "$s" -ge 172800 ]; then echo "$((s / 86400))d"; elif [ "$s" -ge 3600 ]; then echo "$((s / 3600))h"; else echo "$((s / 60))m"; fi; }
at() { date -d "@$1" '+%m-%d %H:%M'; }
# commit_of APP_SOURCE: a release names its commit; a checkout has a HEAD; a copy or a removed directory has neither (nothing printed)
commit_of() {
  [[ $1 =~ /releases/([0-9a-f]{40})$ ]] && { echo "${BASH_REMATCH[1]}"; return; }
  [ -e "$1/.git" ] && git -C "$1" rev-parse -q --verify HEAD 2>/dev/null
}
# behind_of COMMIT SOURCE: how many commits of the gated main COMMIT lacks (0 = has all, also when it is ahead), "?" when neither repository knows both
behind_of() {
  local r
  [ -n "$1" ] && is_sha "$TARGET" || { echo "?"; return; }
  for r in "$REPO" "$2"; do git -C "$r" rev-list --count "$1..$TARGET" 2>/dev/null && return; done
  echo "?"
}
managed_service() {   # managed_service CONTAINER -> creative | survival | hub, or nothing
  local w; for w in creative survival hub; do
    [ "$1" = "$(console_of "$w")" ] || [ "$1" = "$(bothost_of "$w")" ] && { echo "$w"; return; }
  done
}
reason_of() {   # reason_of CONTAINER SERVICE
  local c=$1 w=$2 n rec use since
  if [ -n "$w" ]; then
    [ "$w" = hub ] && { echo "idle (no jobs)"; return; }
    rec=${WATCH[$w]:-}
    [ -n "$rec" ] || { echo "idle (console not running)"; return; }
    if [ "$(jq -r .busy <<< "$rec")" = 1 ]; then echo "busy since $(at "$(jq -r .since <<< "$rec")") ($(jq -r .why <<< "$rec"))"
    else echo "idle$(jq -r '.why | if . == "" then "" else " (" + . + ": not holding)" end' <<< "$rec")"; fi
  elif [ "$c" = aipsim-human ]; then
    echo "not managed: the owner's play server; its world is not saved (regions read-only, data inside the container), human.sh down/up would lose it"
  elif [[ $c =~ ^(forgeaip-w[0-9]+(-dev)?|fabric121-(console|aipbot)-test)-([1-9])$ ]]; then
    n=${BASH_REMATCH[4]}
    use=${USE[$n]-}; [ -n "${USE[$n]+x}" ] || { use=$(test_use "$n"); USE[$n]=$use; }
    since=$(jq -r --arg n "$n" '.test[$n].since // empty' "$STATE" 2>/dev/null)
    if [ -n "$use" ]; then echo "not managed: test world $n in use ($use)"
    else echo "not managed: test world $n unused${since:+ since $(at "$since")}, deploy stops it after $((TEST_IDLE / 3600)) h unused"; fi
  else echo "not managed: game server (runs its image)"; fi
}

status_main() {
  local mode=${1:-table} out=${2:-} now gated prevj
  REPO=$DROOT/repo; STATE=$OPS/state.json; TIP=; TARGET=; TIP_GATED=0; GATED_FROM=none
  [ -f "$STATE" ] || STATE=/dev/null
  now=$(date +%s)
  gated=$(mktemp) || return 2
  gated_target "$REPO" "$(current_sha)" "$gated" 2>/dev/null
  local newest; newest=$(git -C "$REPO" rev-list --topo-order "$TIP" 2>/dev/null | grep -m1 -Fxf "$gated")
  prevj=$(cat "$OPS/status.json" 2>/dev/null); jq -e . <<< "$prevj" >/dev/null 2>&1 || prevj='{}'
  declare -gA USE=()
  local w; for w in creative survival; do running "$(console_of "$w")" && WATCH[$w]=$(observe "$w" "$STATE"); done

  local rows='[]' c src commit behind since svc started secs g reason
  for c in $(docker ps --format '{{.Names}}' | grep -E '^(fabric121-.*|forgeaip-w[0-9]+-.*|aipsim-human)$' | LC_ALL=C sort); do
    src=$(app_source "$c"); commit=; behind=; since=; g=
    svc=$(managed_service "$c")
    if [ -n "$src" ]; then
      commit=$(commit_of "$src"); behind=$(behind_of "$commit" "$src")
      [ -n "$commit" ] && { g=false; grep -qxF "$commit" "$gated" && g=true; }
    elif [ "$c" = aipsim-human ]; then
      src="binary copied $(date -r "$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/h"}}{{.Source}}{{end}}{{end}}' "$c")/aipbot" '+%F %T' 2>/dev/null || echo '?')"; behind="?"
    else src="image $(docker inspect -f '{{.Config.Image}}' "$c" | sed 's/@sha256.*//')"; fi
    if [ -n "$svc" ] && [ -n "$behind" ] && [ "$behind" != 0 ]; then
      since=$(jq -r --arg w "$svc" '.services[$w].pending_since // empty' "$STATE" 2>/dev/null)
      [ -n "$since" ] || since=$(jq -r --arg c "$c" '.containers[]? | select(.name == $c) | .behind_since // empty' <<< "$prevj")
      [ -n "$since" ] || since=$now
    fi
    started=$(date -d "$(docker inspect -f '{{.State.StartedAt}}' "$c")" +%s 2>/dev/null || echo "$now"); secs=$((now - started))
    reason=$(reason_of "$c" "$svc")
    [ "$g" = false ] && reason="UNGATED commit; $reason"
    rows=$(jq -c --arg n "$c" --arg commit "$commit" --arg src "$src" --arg b "$behind" --arg since "$since" --argjson age "$secs" --arg a "$(age "$secs")" \
      --arg svc "$svc" --arg g "$g" --arg why "$reason" --argjson now "$now" --argjson late "$LATE_AFTER" \
      '. + [{name: $n, commit: (if $commit == "" then null else $commit end), source: $src, behind: (if $b == "" or $b == "?" then null else ($b | tonumber) end),
             behind_shown: (if $b == "" then "-" else $b end), behind_since: (if $since == "" then null else ($since | tonumber) end), age_s: $age, age: $a,
             managed: ($svc != ""), gated: (if $g == "" then null else $g == "true" end), late: ($since != "" and $now - ($since | tonumber) > $late), reason: $why}]' <<< "$rows")
  done
  rm -f "$gated"
  local doc; doc=$(jq -n --argjson at "$now" --arg tip "$TIP" --arg t "$TARGET" --argjson g "$TIP_GATED" --arg f "$GATED_FROM" --arg n "$newest" --argjson c "$rows" \
    '{at: $at, main_tip: $tip, tip_gated: ($g == 1), newest_gated: (if $n == "" then null else $n end), target: $t, gate_from: $f, late: [$c[] | select(.late) | .name], containers: $c}')
  case $mode in
    json) echo "$doc";;
    write) local tmp; tmp=$(mktemp "$(dirname "$out")/.status.XXXXXX") && echo "$doc" > "$tmp" && chmod 644 "$tmp" && mv -f "$tmp" "$out" || { rm -f "${tmp:-}"; echo "status: cannot write $out" >&2; return 2; };;
    *) echo "deploy target ${TARGET:0:8} | newest gated ${newest:0:8} | main tip ${TIP:0:8} $([ "$TIP_GATED" = 1 ] && echo gated || echo 'NOT gated') | gate answered by: $GATED_FROM | $(date '+%F %T')"
       { printf 'NAME\tCOMMIT / SOURCE\tBEHIND\tAGE\tREASON\n'
         jq -r '.containers[] | [.name, (if .commit then .commit[0:8] else .source end), .behind_shown, .age, (if .late then "LATE; " else "" end) + .reason] | @tsv' <<< "$doc"
       } | column -t -s $'\t';;
  esac
  [ "$(jq '.late | length' <<< "$doc")" = 0 ]
}

case ${1:-} in
  "") status_main table;;
  --json) status_main json;;
  --write) status_main write "${2:?--write FILE}";;
  *) sed -n 2,5p "$0"; exit 2;;
esac
