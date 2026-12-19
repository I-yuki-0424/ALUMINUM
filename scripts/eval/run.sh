#!/usr/bin/env bash
# scripts/eval/run.sh PLAN [--label NAME] [--dry-run]   one command: runs an evaluation plan (scripts/eval/plans/*.txt: `condition | tool | arguments | seeds or worlds | n`) on the
# VPS and the owner's PC in parallel and writes one report that concludes with numbers or says INCONCLUSIVE (scripts/eval/report.py; docs/implemented/EVALUATION-v1.md).
# Running it again with the same label goes on: a valid run is never repeated, an INVALID one is run again at most twice. `msbench` runs take their host from scripts/pc/host.sh
# (the PC only inside its 50 % share) with at most EVAL_VPS_MAX=2 bench runs on the VPS; `suite` runs are scripts/t26/suite.sh on real test worlds, one condition at a time, 3
# worlds in parallel. Each msbench run has a bench clone of its tree (MS_OWN_SRC). State and report: $AIP_DATA/t26/out/eval/<label>/{plan.json, runs/, report.md}. Do not edit the tree while it runs (a condition with two commits is refused).
# Env: the variables the plan names (blueprint paths: files of the owner's, never in the repository), EVAL_PAR=8 (msbench runs at once at most), EVAL_VPS_MAX=2,
# EVAL_FIRST_WORLD=1 (the first test world of the suite runs), MSBENCH_ON=vps|pc pins a host, EVAL_PC_SHARE (PC_SHARE for this run's PC jobs; unset = 50),
# EVAL_ONLY="a d/old" (start only these conditions or groups; the report covers the whole plan). Test only: EVAL_HOME, EVAL_HOST=none (no host pick), EVAL_MSBENCH, EVAL_SUITE,
# EVAL_T26_OUT, EVAL_TICK. Exit: report.py's (0 every conclusion has its numbers, 3 not), 2 bad plan or setup, 130 stopped.
set -uo pipefail

one() {   # one DIR: take a host (waiting for one), then the bench itself; DIR gets host, stdout, err
  local d=$1 script=${EVAL_MSBENCH:-$HERE/scripts/sim/msbench.sh}
  if [ "${EVAL_HOST:-}" = none ]; then echo local > "$d/host"; exec bash "$script" > "$d/stdout" 2> "$d/err"; fi
  . "$HERE/scripts/t26/profile.sh"   # DOCKER_HOST
  . "$HERE/scripts/pc/host.sh"
  local max=${EVAL_VPS_MAX:-2} bots=${BOTS:-12} el vf i rc
  [[ $max =~ ^[012]$ ]] || max=2
  # the VPS counts as full for this runner when `max` bench runs are on it: ours (their eval-vps locks) or anybody's (ci.sh's bench containers)
  vps_busy() {
    local held=0 f n
    for f in "$VPS_LOCKS"/eval-vps*; do [ -e "$f" ] || continue; ( flock -n 9 ) 9<"$f" 2>/dev/null || held=$((held + 1)); done
    n=$(docker ps --format '{{.Names}}' 2>/dev/null | grep -c -- '-msbb'); [ "${n:-0}" -gt "$held" ] && held=$n
    [ "$held" -ge "$max" ]
  }
  eval "base_$(declare -f vps_state)"
  vps_state() { if vps_busy; then echo "0 0 0"; else base_vps_state "$@"; fi; }
  HEAVY_CLASS=bench; HEAVY_THREADS=${CI_CPUS:-2}; HEAVY_MEM_GB=$(( 4 + bots / 4 + 1 )); [[ ${CI_MEM:-} =~ ^([0-9]+)g$ ]] && HEAVY_MEM_GB=${BASH_REMATCH[1]}
  mkdir -p "$VPS_LOCKS"
  while :; do
    exec {el}>>"$VPS_LOCKS/eval-pick.lock"; flock "$el"   # one pick at a time, so the cap holds between runners
    PICK_WAIT=0 pc_pick "${MSBENCH_ON:-auto}" 2>> "$d/pick.log"; rc=$?
    if [ $rc = 0 ] && [ "$PICK" = vps ]; then
      rc=75
      if ! vps_busy; then for i in $(seq 1 "$max"); do exec {vf}>>"$VPS_LOCKS/eval-vps$i"; if flock -n "$vf"; then rc=0; break; fi; exec {vf}>&-; done; fi
      [ $rc = 0 ] || [ -z "${VPS_FD:-}" ] || { exec {VPS_FD}>&-; VPS_FD=; }
    fi
    exec {el}>&-
    [ $rc = 0 ] && break
    [ $rc = 75 ] || exit $rc
    sleep "${EVAL_POLL:-30}"
  done
  echo "$PICK" > "$d/host"
  MSBENCH_ON=$PICK exec bash "$script" > "$d/stdout" 2> "$d/err"
}

main() {
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
if [ "${1:-}" = --one ]; then one "$2"; exit; fi
. "$HERE/scripts/env.sh"
[ $# -ge 1 ] || { sed -n '2,3p' "$HERE/scripts/eval/run.sh" >&2; exit 2; }
# never more than the PC's half (scripts/pc/share.sh's default), unless EVAL_PC_SHARE says so (the owner's leave for one evaluation, e.g. TASK-20261218-102 t6: 100)
if [[ ${EVAL_PC_SHARE:-} =~ ^[0-9]{1,3}$ ]]; then export PC_SHARE=$EVAL_PC_SHARE; else unset PC_SHARE; fi
exec python3 -I - "$HERE" "$AIP_DATA" "$@" <<'PY'
import hashlib, json, os, shutil, signal, subprocess, sys, tempfile, time, fcntl

here, data = sys.argv[1], sys.argv[2]
sys.path.insert(0, f'{here}/scripts/eval')
sys.dont_write_bytecode = True
import report as R


def die(msg):
    print(f'eval: {msg}', file=sys.stderr)
    sys.exit(2)


args, label, dry, plan_path = sys.argv[3:], None, False, None
while args:
    a = args.pop(0)
    if a == '--label' and args:
        label = args.pop(0)
    elif a == '--dry-run':
        dry = True
    elif plan_path is None and not a.startswith('-'):
        plan_path = a
    else:
        die(f'unknown argument {a}')
if not plan_path or not os.path.isfile(plan_path):
    die('no plan file')
label = label or os.path.splitext(os.path.basename(plan_path))[0]
if not R.re.fullmatch(r'[A-Za-z0-9_-]{1,40}', label):
    die('the label is letters, digits, _ and - (at most 40)')

digest = lambda *x: hashlib.sha256('\0'.join(map(str, x)).encode()).hexdigest()
env = {**os.environ, 'REPO': here}
# `world:new`: drawn from the label, so a resumed evaluation keeps them and both arms of a comparison get the same ones
new_seeds = lambda n: [str(int(digest(label, 'world', i)[:15], 16)) for i in range(n)]
try:
    plan = R.parse_plan(open(plan_path, encoding='utf-8').read(), env, new_seeds)
except R.Bad as e:
    die(e)

ev = f'{os.environ.get("EVAL_HOME") or f"{data}/t26/out/eval"}/{label}'
t26out = os.environ.get('EVAL_T26_OUT') or f'{data}/t26/out'
FIRST_WORLD = int(os.environ.get('EVAL_FIRST_WORLD') or 1)
PAR = int(os.environ.get('EVAL_PAR') or 8)
TICK = float(os.environ.get('EVAL_TICK') or 5)
ATTEMPTS = 3          # the first run and at most two repeats of an INVALID one
ONLY = set(os.environ.get('EVAL_ONLY', '').replace(',', ' ').split())          # empty = every condition
safe = lambda s: s.replace('/', '-')

# what the arguments mean is checked before anything runs
for c in plan:
    a = c['args']
    if c['tool'] == 'msbench':
        if not dry and not os.path.isfile(a.get('MS_LITEMATIC', '')):
            die(f'{c["name"]}: MS_LITEMATIC is not a file')
        bots = a.get('BOTS', '12')
        sweep = a.get('BUILD_SWEEP') != '0' and 'BUILD_SWEEP=0' not in a.get('BENCH_ENV', '').split() and not a.get('MS_PLAN')   # the default (TASK-20261219-104)
        if 3 + 1 + len(bots) + (6 if a.get('REGION') else 0) + (2 if sweep else 0) + 6 + (6 if c['kind'] == 'world' else 0) > 24:
            die(f'{c["name"]}: BOTS, REGION, BUILD_SWEEP and a world seed together make ci.sh\'s label too long')
    else:
        if not a.get('BOTS', '').isdigit():
            die(f'{c["name"]}: a suite line needs BOTS=n')
        if len(c['seeds']) > 9 - FIRST_WORLD + 1:
            die(f'{c["name"]}: test worlds are 1..9')
        if not dry and not os.path.isfile(a.get('LITEMATIC', '')) and not a.get('LITEMATIC', '').startswith('/app/'):
            die(f'{c["name"]}: LITEMATIC is not a file')


def commit_now():
    """HEAD, and +<tree> when the working tree differs from it (msbench runs the working tree)."""
    git = lambda *a, **kw: subprocess.run(['git', '-C', here, *a], capture_output=True, text=True, check=True, **kw).stdout.strip()
    head, base = git('rev-parse', '--short=8', 'HEAD'), git('rev-parse', 'HEAD^{tree}')
    with tempfile.TemporaryDirectory() as t:
        e = {**os.environ, 'GIT_INDEX_FILE': f'{t}/idx'}
        git('read-tree', 'HEAD', env=e)
        git('add', '-A', env=e)
        tree = git('write-tree', env=e)
    return head if tree == base else f'{head}+{tree[:8]}'


def records(cond):
    out, d = [], f'{ev}/runs/{safe(cond)}'
    for n in sorted(os.listdir(d)) if os.path.isdir(d) else []:
        try:
            meta = json.load(open(f'{d}/{n}/meta.json', encoding='utf-8'))
        except (OSError, ValueError):
            continue
        if meta.get('rc') is not None:
            out.append(R.classify(f'{d}/{n}', meta))
    return out


def pending(running):
    """The runs still wanted, the ones with the fewest attempts first, so a stopped evaluation has pairs."""
    want = []
    for ci, c in enumerate(plan):
        if ONLY and c['name'] not in ONLY and c['group'] not in ONLY:
            continue
        recs = records(c['name'])
        state = lambda seed, role: [r for r in recs if str(r['seed']) == seed and r['role'] == role]
        for si, seed in enumerate(c['seeds']):
            got = state(seed, 'sample')
            if (c['name'], seed, 'sample') not in running and not any(r['valid'] for r in got) and len(got) < ATTEMPTS:
                want.append((len(got), 0, si, ci, c, seed, 'sample'))
        if c['tool'] == 'msbench':          # one run per condition once more: its [det] hash must be the same
            done = [r for r in recs if r['role'] == 'repro']
            seed = next((s for s in c['seeds'] if any(r['valid'] for r in state(s, 'sample'))), None)
            if seed and not any(r['valid'] for r in done) and len(done) < ATTEMPTS and not any(k[0] == c['name'] and k[2] == 'repro' for k in running):
                want.append((len(done), 1, 0, ci, c, seed, 'repro'))
    return sorted(want, key=lambda w: w[:4])


def bp_for_container(path):
    """A blueprint of the owner's for a suite run: copied under the results folder, which the test container mounts at /out."""
    if path.startswith('/app/'):
        return path
    name = f'eval-bp/{hashlib.sha256(open(path, "rb").read()).hexdigest()[:12]}.litematic'
    os.makedirs(f'{t26out}/eval-bp', exist_ok=True)
    shutil.copyfile(path, f'{t26out}/{name}')
    return f'/out/{name}'


def new_record(c, seed, role, commit):
    base = f'{ev}/runs/{safe(c["name"])}'
    attempt = 1 + sum(1 for r in records(c['name']) if str(r['seed']) == seed and r['role'] == role)
    d = f'{base}/{seed}.{role}.{attempt}'
    shutil.rmtree(d, ignore_errors=True)          # a run that was stopped before its end
    os.makedirs(d)
    a = c['args']
    meta = {'condition': c['name'], 'seed': seed, 'role': role, 'attempt': attempt, 'tool': c['tool'], 'commit': commit, 'bots': a.get('BOTS', '12'),
            'mode': a.get('BENCH_MODE', 'supply'), 'host': None, 'det': None, 'rc': None}
    return d, meta


def save(d, meta):
    with open(f'{d}/meta.json.tmp', 'w', encoding='utf-8') as f:
        json.dump(meta, f, indent=1)
    os.replace(f'{d}/meta.json.tmp', f'{d}/meta.json')


# everything msbench.sh reads: only the plan's values reach it, not the caller's shell
MS_ENV = ('BOTS GAME_MIN REGION CAP CI_CPUS CI_MEM MS_VIEW MS_PLAN BUILD_SWEEP BUILD_KIT BUILD_SWEEP_PLAN EARLY STALL_MIN WARM_MIN MARGIN GOAL_MIN CKPT CKPT_MIN RESUME MS_TAG JUDGE '
          'BENCH_MODE MS_TOOL_VOL NODE_HEAP MS_SEED BENCH_ENV MS_START_SEED MS_SRC MS_LITEMATIC').split()


def msbench_env(c, seed, tag):
    e = {k: v for k, v in os.environ.items() if k not in MS_ENV}
    e.update({'EARLY': '0', 'CKPT': '0'})          # every run goes its full game minutes; the runner resumes by runs, not by checkpoints
    e.update(c['args'])
    e['BENCH_ENV'] = ' '.join(f'{e.get("BENCH_ENV", "")} {c["seed_env"].get(seed, "")} MS_OWN_SRC=1'.split())          # no other tree under a run (msbench.sh)
    e['MS_TAG'] = tag
    e['MS_SEED' if c['kind'] == 'world' else 'MS_START_SEED'] = seed
    return e


def natural_world(seed):
    """msbench.sh reads level.dat and meta.json of a natural world; a seed seen for the first time gets them."""
    if subprocess.run([sys.executable, '-I', f'{here}/scripts/sim/natural-world.py', seed], env={**os.environ, 'AIP_DATA': data}, stdout=sys.stderr).returncode != 0:
        die(f'no world for seed {seed}')


def det_of(d):
    """The [det] hash of an msbench run: tests.txt beside its log (here), or in the folder msbench-pc.sh brought back."""
    err = R.read_text(f'{d}/err')
    where = R.last(r'^msbench-pc: result in (\S+) \(exit', err)
    if not where:
        log = R.last(r'^msbench: log (\S+) \(wall', err)
        where = os.path.dirname(log) if log else d
    for line in R.read_text(f'{where}/tests.txt').splitlines():
        w = line.split()
        if len(w) >= 8 and w[0] == 'ran':
            return w[7]
    return None


class Job:
    def __init__(self, key, proc, parts, tags=()):
        self.keys, self.proc, self.parts, self.tags, self.t0 = key, proc, parts, list(tags), time.time()          # parts: [(dir, meta, world)]

    def starting(self):
        """An msbench run that waits for a host, or is on the PC and has not reported from there yet (its first `msbench-pc: N min:` line): it may still be shipping the tree, and two
        runs that ship the same tree at once fail ("shipping the tree failed")."""
        d, meta, _ = self.parts[0]
        if meta['tool'] != 'msbench' or self.proc.poll() is not None:
            return False
        host = R.read_text(f'{d}/host').strip()
        return not host or (host == 'pc' and not R.re.search(r'^msbench-pc: \d+ min:', R.read_text(f'{d}/err'), R.re.M))


def start_msbench(c, seed, role, lock):
    d, meta = new_record(c, seed, role, commit_now())
    n = int(digest(label, c['name'], seed, role, meta['attempt'])[:12], 16)
    tag = 'e' + ''.join('0123456789abcdefghijklmnopqrstuvwxyz'[n // 36 ** i % 36] for i in range(4))
    if c['kind'] == 'world':
        natural_world(seed)
    meta['tag'] = tag
    save(d, meta)
    p = subprocess.Popen(['bash', f'{here}/scripts/eval/run.sh', '--one', d], env=msbench_env(c, seed, tag), pass_fds=[lock], stdin=subprocess.DEVNULL)
    return Job([(c['name'], seed, role)], p, [(d, meta, None)], [tag])


def suite_batch(c, seeds):
    """The longest run of neighbouring pending seeds, at most 3: seed i of a condition is on world FIRST_WORLD + i (suite.sh takes neighbouring worlds)."""
    idx = sorted(c['seeds'].index(s) for s in seeds)
    batch = [idx[0]]
    for i in idx[1:]:
        if i == batch[-1] + 1 and len(batch) < 3:
            batch.append(i)
    return [(c['seeds'][i], FIRST_WORLD + i) for i in batch]


def suite_command(c, batch, run):
    a = dict(c['args'])
    test = a.pop('TEST', 'build_t')
    e = {**os.environ, 'REPO': here, 'RUN': run, 'FIRST': str(batch[0][1]), 'SEEDS': ' '.join(s for s, _ in batch)}
    for k in ('SPEED', 'MEM', 'WORLD_BOTS'):
        if k in a:
            e[k] = a.pop(k)
    e.pop('KEEP', None)
    if 'LITEMATIC' in a and not dry:
        a['LITEMATIC'] = bp_for_container(a['LITEMATIC'])
    a.update({'MSBENCH': '1', 'REPORT': test})
    script = os.environ.get('EVAL_SUITE') or f'{here}/scripts/t26/suite.sh'
    return test, ['bash', script, test, str(len(batch))] + [f'{k}={v}' for k, v in a.items()], e


def start_suite(c, seeds, lock):
    batch = suite_batch(c, seeds)
    parts, commit = [], commit_now()
    for seed, world in batch:
        d, meta = new_record(c, seed, 'sample', commit)
        meta['host'] = f'vps real world {world}'
        save(d, meta)
        parts.append((d, meta, world))
    run = f'eval-{label}-{safe(c["name"])}-{time.strftime("%m%d-%H%M%S")}'
    test, cmd, e = suite_command(c, batch, run)
    out = open(f'{parts[0][0]}/suite.log', 'w')
    p = subprocess.Popen(cmd, env=e, pass_fds=[lock], stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT)
    j = Job([(c['name'], s, 'sample') for s, _ in batch], p, parts)
    j.run, j.test = run, test
    return j


def finish(j):
    rc = j.proc.returncode
    for d, meta, world in j.parts:
        if meta['tool'] == 'msbench':
            if rc == 75:          # the bench was busy: no run happened
                shutil.rmtree(d, ignore_errors=True)
                continue
            meta['host'] = R.read_text(f'{d}/host').strip() or None
            meta['det'] = det_of(d)
        else:
            for src, dst in ((f'{j.test}-w{world}.json', 'result.json'), (f'{j.test}-w{world}.log', 'world.log')):
                if os.path.isfile(f'{t26out}/{j.run}/{src}'):
                    shutil.copyfile(f'{t26out}/{j.run}/{src}', f'{d}/{dst}')
        meta.update(rc=rc, wall_s=int(time.time() - j.t0))
        save(d, meta)
        r = R.classify(d, meta)
        print(f'eval: {meta["condition"]} seed {meta["seed"]} {meta["role"]} attempt {meta["attempt"]}: ' + (f'valid, {r["rate"]:.1f}' if r['valid'] else f'INVALID {r["why"]}'), flush=True)


def tree(pid):
    kids = subprocess.run(['pgrep', '-P', str(pid)], capture_output=True, text=True).stdout.split()
    return [x for k in kids for x in tree(int(k))] + [pid]


def stop(running):
    for j in running:
        for pid in tree(j.proc.pid):
            try:
                os.kill(pid, signal.SIGTERM)
            except OSError:
                pass
        for tag in j.tags:          # the bench container outlives the shell that started it
            names = subprocess.run('docker ps --format {{.Names}}', shell=True, capture_output=True, text=True).stdout.split()
            for n in [n for n in names if f'-{tag}-' in n]:
                subprocess.run(['docker', 'kill', n], capture_output=True)


if dry:
    for c in plan:
        print(f'{c["name"]}: {c["tool"]}, {len(c["seeds"])} {R.UNIT[c["tool"]]} ({c["kind"]} {" ".join(c["seeds"])})' + (' + 1 repeated run' if c['tool'] == 'msbench' else ''))
        if c['tool'] == 'suite':
            for i in range(0, len(c['seeds']), 3):
                _, cmd, e = suite_command(c, suite_batch(c, c['seeds'][i:i + 3]), 'RUN')
                print(f'  FIRST={e["FIRST"]} SEEDS="{e["SEEDS"]}" {" ".join(cmd[1:])}')
        else:
            e = msbench_env(c, c['seeds'][0], 'TAG')
            print('  ' + ' '.join(f'{k}={e[k]}' for k in MS_ENV if k in e) + ' scripts/sim/msbench.sh')
    sys.exit(0)

os.makedirs(f'{ev}/runs', exist_ok=True)
lock = os.open(f'{ev}/lock', os.O_CREAT | os.O_RDWR, 0o644)
try:
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
except OSError:
    die(f'runs of the label {label} are still going')
try:
    old = {c['name']: c for c in json.load(open(f'{ev}/plan.json', encoding='utf-8'))}
except (OSError, ValueError):
    old = {}
for c in plan:
    o = old.get(c['name'])
    if o and records(c['name']) and (any(o[k] != c[k] for k in ('tool', 'args', 'kind')) or (o.get('seed_env') or {}) != c['seed_env']):
        die(f'{c["name"]} is not the condition its runs in {ev} were made with: take another --label')
with open(f'{ev}/plan.json', 'w', encoding='utf-8') as f:
    json.dump(plan, f, indent=1)

running, busy, not_before = [], 0, 0.0


def on_signal(sig, frame):
    print('eval: stopping (run the same command again to go on)', file=sys.stderr)
    stop(running)
    sys.exit(130)


signal.signal(signal.SIGTERM, on_signal)
signal.signal(signal.SIGINT, on_signal)
signal.signal(signal.SIGHUP, on_signal)
print(f'eval: {label}: {len(plan)} conditions, commit {commit_now()}, state {ev}', flush=True)
while True:
    for j in [j for j in running if j.proc.poll() is not None]:
        running.remove(j)
        if j.proc.returncode == 75:
            busy += 1
            not_before = time.time() + min(60, TICK * 12)
        finish(j)
    if busy > 30:
        die('the bench stayed busy: is another run with the same settings going?')
    want = pending({k for j in running for k in j.keys})
    if not want and not running:
        break
    # one msbench run at a time is starting (only one asks the machines, only one ships to the PC); one suite condition at a time has the real worlds
    if time.time() >= not_before and len(running) < PAR and not any(j.starting() for j in running):
        for w in want:
            c, seed, role = w[4], w[5], w[6]
            if c['tool'] == 'msbench':
                running.append(start_msbench(c, seed, role, lock))
                break
            if not any(j.parts[0][1]['tool'] == 'suite' for j in running):
                running.append(start_suite(c, [x[5] for x in want if x[4] is c], lock))
                break
    time.sleep(TICK)
sys.exit(R.report(ev))
PY
}
main "$@"
