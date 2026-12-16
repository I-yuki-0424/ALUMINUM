#!/usr/bin/env bash
# scripts/ops/update-e2e.sh   the Update page end to end on a stand-in (docs/implemented/OPS-GATE-DEPLOY-v1.md section 6), by hand where docker and a systemd user session are (the VPS).
# Real: the hub of this commit in a container, its HTTP, the request file, a systemd path unit, update-request.sh, deploy.sh with its checks and its way back. Made up: a git remote with a few
# versions, two worlds that only answer "up", the gate, GitHub. Own names (aipe2e<pid>-*), own folder, one loopback port: the live containers, units and folders are not touched; everything is
# removed at the end (KEEP=1 leaves it and prints how to remove it). NODE_MODULES=<dir> names the modules of package-lock.json. Last line: `update e2e: N ok, M failed`.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
NM=${NODE_MODULES:-/mnt/data/forgeaip-play/ops/gate/nm/$(sha256sum < "$HERE/package-lock.json" | cut -c1-16)/node_modules}
[ -d "$NM" ] || { echo "no node_modules in $NM (NODE_MODULES=...)" >&2; exit 2; }
P=aipe2e$$; T=$(mktemp -d "${E2E_DIR:-/mnt/data/forgeaip-play}/$P.XXXXXX") || exit 2
PORT=39$(( RANDOM % 900 + 100 )); ss -ltnH | grep -q ":$PORT " && { echo "port $PORT is in use, start again" >&2; exit 2; }
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)} DOCKER_HOST=${DOCKER_HOST:-unix:///run/user/$(id -u)/docker.sock}
U="http://127.0.0.1:$PORT"; ok=0; bad=0
cleanup() {
  systemctl --user stop "$P.path" "$P.service" >/dev/null 2>&1; systemctl --user reset-failed "$P.service" >/dev/null 2>&1
  docker rm -f "$P-console" "$P-console-creative" "$P-console-survival-hard" >/dev/null 2>&1; docker network rm "$P" >/dev/null 2>&1; rm -rf "${T:?}"
}
trap '[ -n "${KEEP:-}" ] && echo "kept: $T, $U; remove: systemctl --user stop $P.path; docker rm -f $P-console $P-console-creative $P-console-survival-hard; docker network rm $P; rm -r $T" || cleanup' EXIT
t() { if eval "$2"; then ok=$((ok + 1)); echo "ok   $1"; else bad=$((bad + 1)); echo "FAIL $1"; fi; }

# ---- the remote: version 1 = this commit with made-up restart scripts; later versions on top of it
git clone -q --no-checkout "$HERE" "$T/src" && git -C "$T/src" checkout -q -B main "$(git -C "$HERE" rev-parse HEAD)" || exit 2
g() { git -C "$T/src" -c user.name=e2e -c user.email=e2e@localhost -c commit.gpgsign=false "$@"; }
printf '#!/bin/sh\nexit 0\n' > "$T/src/scripts/bot/ensure.sh"
cat > "$T/src/scripts/ops/e2e-world.js" <<'JS'
require('http').createServer((q, r) => { const j = (o, h = {}) => { r.writeHead(200, { 'Content-Type': 'application/json', ...h }); r.end(JSON.stringify(o)); };
    if (q.url === '/api/session') return j({ csrf: 'x' }, { 'Set-Cookie': 's=1' });
    if (q.url === '/api/metrics') return j({ bots: 2, online: 1, jobsRunning: 1 });
    return j({ now: 1, server: { host: 'e2e', port: 1 }, rcon: false, settings: {}, bots: [{ name: 'Work1', state: 'online' }, { name: 'Work2', state: 'offline' }], jobs: [{ id: 'j1', name: 'a pit', kind: 'pit', state: 'running', bots: ['Work1'], progress: { done: 1, total: 2 } }] });
}).listen(3020);
JS
cat > "$T/src/scripts/t26/creative.sh" <<'SH'
#!/usr/bin/env bash
set -eu
n=$E2E-console-creative; [ "$(basename "$0")" = creative.sh ] || n=$E2E-console-survival-hard
docker rm -f "$n" >/dev/null 2>&1 || true
docker run -d --name "$n" --network "$E2E" --memory 128m -v "$AIP_REPO":/app:ro node:20-slim node /app/scripts/ops/e2e-world.js
SH
cp "$T/src/scripts/t26/creative.sh" "$T/src/scripts/t26/survival.sh"
cat > "$T/src/scripts/t26/console.sh" <<'SH'
#!/usr/bin/env bash
set -eu
docker rm -f "$E2E-console" >/dev/null 2>&1 || true
docker run -d --name "$E2E-console" --network "$E2E" --memory 256m -p "127.0.0.1:$E2E_PORT:3020" -v "$AIP_REPO":/app:ro -v "$E2E_DIR/worlds":/worlds:ro -v "$E2E_DIR/ops/requests":/requests -v "$E2E_DIR/ops/public":/ops:ro \
  -e HUB_REGISTRY=/worlds -e WORK_BIND=0.0.0.0 -e WORK_PORT=3020 -e WORK_REQUESTS_DIR=/requests -e WORK_OPS_DIR=/ops -w /app node:20-slim node src/work/hub.js
SH
version() { g add -A && g commit -q -m "$1" && g rev-parse HEAD; }        # version TITLE -> its sha
V1=$(version "version 1")
mkdir -p "$T"/{deploy/releases,worlds,bin,ops/{deploy,gate,requests,public}}; DR=$T/deploy
git clone -q --no-checkout "$T/src" "$DR/repo"; git clone -q --no-checkout "$T/src" "$T/ops/gate/repo"
git -C "$DR/repo" worktree add -q --detach "$DR/releases/$V1" "$V1"; cp -al "$NM" "$DR/releases/$V1/node_modules" 2>/dev/null || { rm -rf "${DR:?}/releases/$V1/node_modules"; cp -a "$NM" "$DR/releases/$V1/node_modules"; }
date +%s > "$DR/releases/$V1/.ready"; ln -s "$DR/releases/$V1" "$DR/current"
gated() { jq -n '{judged: ($ARGS.positional | map({key: ., value: {verdict: "PASS", published: true}}) | from_entries)}' --args "$@" > "$T/ops/gate/state.json"; }
gated "$V1"
for w in creative survival; do n=$P-console-$w; [ $w = creative ] || n=$n-hard; echo "{\"id\":\"$w\",\"kind\":\"$w\",\"label\":\"$w\",\"console\":{\"url\":\"http://$n:3020\"}}" > "$T/worlds/$w.json"; done
printf '#!/bin/sh\nexit 1\n' > "$T/bin/gh"          # GitHub does not answer: the gate's own record counts
cat > "$T/bin/units" <<SH
#!/usr/bin/env bash
# systemctl of the stand-in: the gate's unit is a check that runs for 8 s; everything else is only written down
echo "\$*" >> "$T/units.log"
[ "\$*" = "start --no-block aip-gate.service" ] || exit 0
setsid bash -c 'exec 9>"$T/ops/gate/lock"; flock 9; echo "{\"sha\":\"$V1\",\"step\":1,\"of\":5,\"name\":\"npm test\",\"started\":\$(date +%s),\"at\":\$(date +%s)}" > "$T/ops/gate/progress.json"; sleep 8; rm "$T/ops/gate/progress.json"' >/dev/null 2>&1 &
SH
chmod +x "$T"/bin/*
# ---- the environment of the stand-in: every place of its own (deploy.sh refuses a stand-in that leaves one at the live default)
E=(E2E="$P" E2E_PORT="$PORT" E2E_DIR="$T" UPDATE_OPS="$T/ops" UPDATE_SYSTEMCTL="$T/bin/units" UPDATE_UNIT_DIR="$T/units" DEPLOY_PREFIX="$P" DEPLOY_HUB="$U" DEPLOY_LOOP="$U" DEPLOY_DATA="$T/data" DEPLOY_URL="$T/src"
   DEPLOY_DEV="$DR/releases/$V1" DEPLOY_ROOT="$DR" DEPLOY_OPS="$T/ops/deploy" GATE_ROOT="$T/ops/gate" PATH="$T/bin:$PATH" XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" DOCKER_HOST="$DOCKER_HOST")
docker network create "$P" >/dev/null || exit 2
for s in creative survival; do env "${E[@]}" AIP_REPO="$DR/releases/$V1" "$DR/releases/$V1/scripts/t26/$s.sh" restart-console >/dev/null || exit 2; done
env "${E[@]}" AIP_REPO="$DR/releases/$V1" "$DR/releases/$V1/scripts/t26/console.sh" hub >/dev/null || exit 2
t "dry run names the stand-in only" 'env "${E[@]}" "$DR/current/scripts/ops/deploy.sh" --dry-run > "$T/dry" 2>&1; ! grep -E "fabric121|:3034|:3020|projects/" "$T/dry"'
tick() { env "${E[@]}" "$DR/current/scripts/ops/deploy.sh"; }                    # what the timer does every 5 min
tick
t "the timer's run installs the units" 'grep -q "enable --now aip-update.path" "$T/units.log" && [ -f "$T/units/aip-update.service" ]'
# the path unit, like deploy/systemd/aip-update.path, with the stand-in's places and a name of its own
SE=(); for e in "${E[@]}"; do SE+=(--setenv="$e"); done
systemd-run --user -q --unit="$P" --path-property=PathExists="$T/ops/requests/check.json" --path-property=PathExists="$T/ops/requests/update.json" -p Type=oneshot -p StartLimitIntervalSec=0 \
  "${SE[@]}" "$DR/current/scripts/ops/update-request.sh" || exit 2
for _ in $(seq 1 30); do curl -sf "$U/api/update" >/dev/null && break; sleep 1; done

on() { local s; s=$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/app"}}{{.Source}}{{end}}{{end}}' "$P-console$1"); echo "${s##*/}"; }
get() { curl -s --max-time 5 "$U/api/update" | jq -r "$1" 2>/dev/null; }
post() { curl -s -o "$T/body" -w '%{http_code}' --max-time 10 -X POST "$@"; }
J=(-H 'X-Work: 1' -H 'Content-Type: application/json')
ask() {   # ask PATH [BODY]: sends it (waiting out the 30 s between requests), then waits for this request's result -> `<result> <why>`
  local c id i; for i in $(seq 1 40); do c=$(post "${J[@]}" ${2:+-d "$2"} "$U/api/update/$1"); [ "$c" = 429 ] || break; sleep 1; done
  [ "$c" = 200 ] || { echo "HTTP $c $(cat "$T/body")"; return; }
  id=$(jq -r .id "$T/body"); GONE=0
  for i in $(seq 1 400); do [ "$(get "select(.summary.request.id == \"$id\" and .summary.request.state == \"done\") | 1")" = 1 ] && { get '.summary.request | "\(.result) \(.why)"'; return; }; sleep 0.5; done; echo "no result"
}
echo "--- the door"
t "GET with curl: 200 (control)"             '[ "$(curl -s -o /dev/null -w "%{http_code}" "$U/api/update")" = 200 ]'
t "POST without X-Work: 403"                 '[ "$(post -H "Content-Type: application/json" -d "{\"service\":\"hub\"}" "$U/api/update/run")" = 403 ]'
t "POST with a proxy header, no assertion: 403" '[ "$(post "${J[@]}" -H "X-Forwarded-For: 203.0.113.7" -d "{\"service\":\"hub\"}" "$U/api/update/run")" = 403 ] && [ "$(post "${J[@]}" -H "Cf-Connecting-Ip: 203.0.113.7" -H "Cf-Access-Jwt-Assertion: x.y.z" -d "{\"service\":\"hub\"}" "$U/api/update/run")" = 403 ]'
t "POST from another origin: 403"            '[ "$(post "${J[@]}" -H "Origin: http://evil.example" -d "{\"service\":\"hub\"}" "$U/api/update/run")" = 403 ]'
t "POST of another service: 400"             '[ "$(post "${J[@]}" -d "{\"service\":\"test1\"}" "$U/api/update/run")" = 400 ] && [ -z "$(ls -A "$T/ops/requests")" ]'
t "everything up to date"                    '[ "$(get "[.summary.services[].behind] | join(\" \")")" = "0 0 0" ]'

echo "--- an update"
echo '/* e2e version 2 */' >> "$T/src/public/work/work.css"; V2=$(version "version 2 <img src=x>")
tick
t "version 2 without the gate: not offered"  '[ "$(get "[.summary.services[].behind] | join(\" \")")" = "0 0 0" ] && [ "$(get .summary.main_unchecked)" = true ]'
t "Update now installs no unchecked version" 'r=$(ask run "{\"service\":\"all\"}"); echo "     $r"; [[ $r == nothing* ]] && [ "$(on "") $(on -creative)" = "$V1 $V1" ]'
gated "$V1" "$V2"; page=$(get .page)
t "Update now, Creative"                     'r=$(ask run "{\"service\":\"creative\"}"); echo "     $r"; [ "$r" = "ok creative on ${V2:0:8}" ] && [ "$(on -creative) $(on -survival-hard) $(on "")" = "$V2 $V1 $V1" ]'
t "the page knows: 0, 1, 1 behind, with titles" '[ "$(get "[.summary.services[].behind] | join(\" \")")" = "0 1 1" ] && [ "$(get ".summary.services[2].changes[0].title")" = "version 2 <img src=x>" ] && [ "$(get .summary.target.smoke.result)" = untested ]'
( while [ ! -e "$T/stop" ]; do curl -s -o /dev/null --max-time 1 "$U/api/update" || echo down; sleep 0.3; done > "$T/down" ) & w=$!
t "Update now, everything: the hub restarts itself" 'r=$(ask run "{\"service\":\"all\"}"); echo "     $r"; [[ $r == "ok survival hub on ${V2:0:8}"* ]] && [ "$(on -creative) $(on -survival-hard) $(on "")" = "$V2 $V2 $V2" ]'
touch "$T/stop"; wait "$w"
t "the page was away for a moment and has new files" 'grep -q down "$T/down" && [ "$(get .page)" != "$page" ]'

echo "--- a check"
t "Check now starts the gate and says the step" 'r=$(ask check); echo "     $r"; [[ $r == "ok started: check 1 of 5 (npm test), since "* ]] && [ "$(get .summary.waiting.state)" = checking ]'

echo "--- a version that fails its checks"
sed -i "s/^const PROXY_HEADERS = .*/const PROXY_HEADERS = [];/" "$T/src/src/work/hub/server.js"; V3=$(version "version 3: the hub lets proxied requests in"); gated "$V1" "$V2" "$V3"
t "Update now, hub: back on version 2, with the reason" 'r=$(ask run "{\"service\":\"hub\"}"); echo "     $r"; [[ $r == "rollback hub went back to its version before: a proxy header without an Access assertion is not refused"* ]] && [ "$(on "")" = "$V2" ]'
t "the door is closed again"                 '[ "$(curl -s -o /dev/null -w "%{http_code}" -H "X-Forwarded-For: 203.0.113.7" "$U/api/update")" = 403 ]'
t "history: rollback, ok x3, newest first"   'r=$(get "[.summary.updates[] | \"\(.service) \(.result)\"] | join(\", \")"); echo "     $r"; [ "$r" = "hub rollback, hub ok, survival ok, creative ok" ]'
tick >/dev/null 2>&1
t "the timer does not try it again on the hub" '[ "$(on "")" = "$V2" ] && [ "$(get ".summary.services[2].failed" | head -c 14)" = "a proxy header" ]'
t "no path, name or log in what the page reads" '! grep -Eo "/mnt/[^ \"]*|/home/[^ \"]*|/tmp/[^ \"]*" "$T/ops/public/summary.json"'
t "the request folder is empty, the log has the kinds" '[ -z "$(ls -A "$T/ops/requests")" ] && grep -q " update hub by the network" "$T/ops/update/requests.log"'
t "the only listener is the loopback port"   '[ "$(docker ps --filter "name=^$P-" --format "{{.Ports}}" | grep -v "^$" | grep -c .)" = 1 ] && ss -ltnH | grep ":$PORT " | grep -q "127.0.0.1:$PORT"'
[ "$bad" = 0 ] || { tail -20 "$T/ops/update/requests.log"; journalctl --user -u "$P.service" -n 30 --no-pager 2>/dev/null; }
echo "update e2e: $ok ok, $bad failed"; [ "$bad" = 0 ]
