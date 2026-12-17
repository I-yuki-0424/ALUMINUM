#!/usr/bin/env python3
"""scripts/flows/check.py [--strict [PREFIX...]] [--add-pending] [--coverage FILE]

The flow diagrams' check (docs/flows/README.md). Standard library only, no network, no docker. Exit 0 = ok, 1 = problems (one per line on stderr), 2 = usage.
  inventory  read from the tree: every directory (recursive) and top-level file of SOURCES, every file of scripts/, the units of deploy/systemd,
             every service of docker's compose files (`docker/tw/compose.yaml#mc`), every directory of tools/
  coverage   docs/flows/coverage.tsv: item <TAB> diagrams (comma-separated, relative to docs/flows) | pending | excluded <TAB> note. Every item has one row, every row
             an item; an excluded row says `frozen: ...` or `discarded: ...` and names the file that decides it; a diagram given for an item must name that item
  diagrams   docs/flows/**/*.mmd: a node that names a function names its file before it (`serve/mod.rs tick(), join()`), relative to a `%% root: DIR` line, to the
             repository or to the directory of the file named before it;
             the file exists and defines the function; no line numbers; at most MAX_NODES nodes; the README shows the diagram and its .svg
--strict       pending rows fail too (only those whose item starts with a PREFIX, when given)
--add-pending  append a `pending` row for every item that has none, and sort the file (run it after adding a file)
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FLOWS = 'docs/flows'
SOURCES = ['tools/sim/src', 'rust/aipbot/src', 'rust/aipcore/src', 'rust/aipserver/src', 'src/work']
SKIP = {'__pycache__', 'node_modules', 'target', '.git'}
MAX_NODES = 45
HEADER = '# item\tdiagrams | pending | excluded\tnote (scripts/flows/check.py; docs/flows/README.md)\n'
EXT = r'(?:rs|js|mjs|py|sh|ps1|java|yaml|yml|json|txt|toml|service|timer|bin)'
TOKEN = re.compile(r'(?P<file>[\w.\-/]*\w\.' + EXT + r')(?![\w.(])(?P<line>:\d+)?|(?P<fn>\w+)\(\)')
NODE = re.compile(r'(?<![\w"])([A-Za-z_]\w*)(?:\[\[|\[\(|\[/|\[|\(\[|\(\(|\(|\{\{|\{|>)"([^"]*)"')
DEF = {
    'rs': r'\bfn\s+{0}\b',
    'py': r'\bdef\s+{0}\b',
    'sh': r'(?m)^\s*(?:function\s+{0}\b|{0}\s*\(\))',
    'js': r'\bfunction\s*\*?\s+{0}\b|\b{0}\s*[=:]\s*(?:async\b|function\b|\(|\w+\s*=>)|(?m:^\s*(?:(?:static|async|get|set)\s+)*\*?{0}\s*\([^;]*\)\s*\{{)',
    'java': r'\b{0}\s*\([^;{{]*\)\s*(?:throws [\w., ]+)?\{{',
}
DEF['mjs'] = DEF['js']


def read(rel):
    with open(os.path.join(ROOT, rel), encoding='utf-8', errors='replace') as f:
        return f.read()


def walk(rel):
    """Directories and files under rel, relative to the repository, sorted."""
    dirs, files = [], []
    for d, ds, fs in os.walk(os.path.join(ROOT, rel)):
        ds[:] = sorted(x for x in ds if x not in SKIP)
        r = os.path.relpath(d, ROOT).replace(os.sep, '/')
        dirs += [f'{r}/{x}' for x in ds]
        files += [f'{r}/{x}' for x in sorted(fs) if not x.endswith('.pyc')]
    return dirs, files


def services(text):
    """The service names of a compose file: the keys one level under a top-level `services:`."""
    out, inside, indent = [], False, None
    for line in text.split('\n'):
        if not line.strip() or line.lstrip().startswith('#'):
            continue
        pad = len(line) - len(line.lstrip())
        if pad == 0:
            inside, indent = line.startswith('services:'), None
            continue
        if not inside:
            continue
        indent = pad if indent is None else indent
        m = re.match(r'\s+["\']?([\w.\-]+)["\']?:', line)
        if pad == indent and m:
            out.append(m.group(1))
    return out


def inventory():
    items = []
    for s in SOURCES:
        dirs, files = walk(s)
        items += [d + '/' for d in dirs]
        items += [f for f in files if f.count('/') == s.count('/') + 1 and not f.endswith('.md')]
    items += walk('scripts')[1]
    items += walk('deploy/systemd')[1]
    for f in walk('docker')[1]:
        if f.endswith(('.yaml', '.yml')):
            items += [f'{f}#{s}' for s in services(read(f))]
    items += [f'tools/{d}/' for d in sorted(os.listdir(os.path.join(ROOT, 'tools'))) if os.path.isdir(os.path.join(ROOT, 'tools', d)) and d not in SKIP]
    return items


def load_coverage(path, err):
    rows = {}
    with open(path, encoding='utf-8') as f:
        for n, line in enumerate(f, 1):
            line = line.rstrip('\n')
            if not line or line.startswith('#'):
                continue
            c = line.split('\t')
            if len(c) not in (2, 3) or not c[0] or not c[1]:
                err(f'coverage line {n}: want item<TAB>state[<TAB>note]: {line!r}')
            elif c[0] in rows:
                err(f'coverage line {n}: second row for {c[0]}')
            else:
                rows[c[0]] = (c[1], c[2] if len(c) == 3 else '')
    return rows


def check_diagram(rel, err):
    """Checks one .mmd; returns (the repository files its nodes name, its text)."""
    text = read(f'{FLOWS}/{rel}')
    roots = re.findall(r'(?m)^%%\s*root:\s*(\S+)\s*$', text)
    if not roots:
        err(f'{rel}: no `%% root: DIR` line')
    body = re.sub(r'(?m)^\s*%%.*$', '', text)
    nodes, named, checked = {}, set(), 0
    for m in NODE.finditer(body):
        nodes[m.group(1)] = m.group(2)
    for node, label in nodes.items():
        cur = None
        for t in TOKEN.finditer(label):
            if t.group('file'):
                if t.group('line'):
                    err(f'{rel}: node {node}: a line number goes stale: {t.group(0)}')
                cands = [p for p in (f'{r}/{t.group("file")}' for r in roots + ['.'] + ([os.path.dirname(cur)] if cur else [])) if os.path.isfile(os.path.join(ROOT, p))]
                cur = os.path.normpath(cands[0]) if cands else False
                if cands:
                    named.add(cur)
                else:
                    err(f'{rel}: node {node}: no file {t.group("file")} under {", ".join(roots) or "the repository"}')
            elif cur is None:
                err(f'{rel}: node {node}: {t.group("fn")}() without a file before it')
            elif cur:
                pat = DEF.get(cur.rsplit('.', 1)[-1])
                checked += 1
                if not pat or not re.search(pat.format(re.escape(t.group('fn'))), read(cur)):
                    err(f'{rel}: node {node}: {cur} has no function {t.group("fn")}')
    if not nodes:
        err(f'{rel}: no node with a quoted label')
    elif not checked and not re.search(r'(?m)^%%\s*no functions:\s*\S', text):
        err(f'{rel}: no node names a function (say why in a `%% no functions: ...` line if there is none to name)')
    if len(nodes) > MAX_NODES:
        err(f'{rel}: {len(nodes)} nodes, at most {MAX_NODES}: split it')
    return named, text


def names_item(item, named, text):
    """Whether a diagram that names the files `named` shows the inventory item."""
    if item.startswith(tuple(s + '/' for s in SOURCES)):
        return any(f.startswith(item) for f in named) if item.endswith('/') else item in named
    key = item.rstrip('/').split('#')[-1].rsplit('/', 1)[-1]
    return any(f == item or f.startswith(item) for f in named if item.endswith('/') or f == item) or re.search(r'(?<![\w.\-])' + re.escape(key) + r'(?![\w\-])', text) is not None


def main(argv):
    strict, prefixes, add, cov = False, [], False, os.path.join(ROOT, FLOWS, 'coverage.tsv')
    i = 0
    while i < len(argv):
        a = argv[i]
        if a == '--strict':
            strict = True
            while i + 1 < len(argv) and not argv[i + 1].startswith('--'):
                i += 1
                prefixes.append(argv[i])
        elif a == '--add-pending':
            add = True
        elif a == '--coverage' and i + 1 < len(argv):
            i += 1
            cov = argv[i]
        else:
            print(__doc__, file=sys.stderr)
            return 2
        i += 1
    errors = []
    err = errors.append
    inv = inventory()
    known = set(inv)
    rows = load_coverage(cov, err)
    if add and not errors:
        new = [x for x in inv if x not in rows]
        rows.update({x: ('pending', '') for x in new})
        with open(cov, 'w', encoding='utf-8') as f:
            f.write(HEADER)
            for k in sorted(rows):
                f.write('\t'.join(x for x in (k, *rows[k]) if x) + '\n')
        print(f'{len(new)} pending row(s) added')
    missing = [x for x in inv if x not in rows]
    for x in missing:
        err(f'no coverage row for {x}')
    if missing:
        err('  (draw it, or add the rows as pending: python3 scripts/flows/check.py --add-pending)')
    diagrams = {}
    for f in walk(FLOWS)[1]:
        if f.endswith('.mmd'):
            rel = f[len(FLOWS) + 1:]
            diagrams[rel] = check_diagram(rel, err)
    readme = read(f'{FLOWS}/README.md')
    for rel in diagrams:
        svg = rel[:-4] + '.svg'
        if not os.path.isfile(os.path.join(ROOT, FLOWS, svg)):
            err(f'{rel}: not rendered (scripts/flows/render.sh)')
        if f']({rel})' not in readme or f']({svg})' not in readme:
            err(f'README.md does not link {rel} and show {svg}')
    count = {'drawn': 0, 'pending': 0, 'excluded': 0}
    for item, (state, note) in rows.items():
        if item not in known:
            err(f'coverage row without an item in the tree: {item}')
        if state == 'pending':
            count['pending'] += 1
            if strict and (not prefixes or item.startswith(tuple(prefixes))):
                err(f'pending: {item}')
        elif state == 'excluded':
            count['excluded'] += 1
            where = re.findall(r'[\w./\-]+\.(?:md|xml)', note)
            if not re.match(r'(frozen|discarded): \S', note) or not any(os.path.isfile(os.path.join(ROOT, w)) for w in where):
                err(f'{item}: excluded needs `frozen: ...` or `discarded: ...` and the document that decides it')
        else:
            count['drawn'] += 1
            for d in state.split(','):
                if d not in diagrams:
                    err(f'{item}: no diagram {d}')
                elif item in known and not names_item(item, *diagrams[d]):
                    err(f'{item}: {d} does not name it')
    for e in errors:
        print(e, file=sys.stderr)
    print(f'flows: {len(diagrams)} diagrams, {len(inv)} items: {count["drawn"]} drawn, {count["excluded"]} excluded, {count["pending"]} pending; ' + (f'{len(errors)} problem(s)' if errors else 'ok'))
    return 1 if errors else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
