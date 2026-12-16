#!/usr/bin/env python3
"""scripts/sim/natural-world.py SEED...   make $AIP_DATA/sim/worlds/<SEED>/ for msbench.sh's MS_SEED from the seed alone (TASK-20261216-101).

The Rust server generates the terrain and computes the spawn itself (meta.json spawn "auto"), so no region files of a real server are needed
(scripts/sim/regions.sh makes those, for parity work). An existing world is left as it is. scripts/eval/run.sh calls it for its world seeds;
seeds and their ground: scripts/sim/natural-seeds.txt.
"""
import json, os, re, subprocess, sys


def main():
    root = os.path.join(os.environ.get('AIP_DATA', '/mnt/data/forgeaip-play'), 'sim', 'worlds')
    seeds = sys.argv[1:]
    if not seeds or not all(re.fullmatch(r'-?[0-9]{1,19}', s) for s in seeds):
        sys.exit(__doc__)
    for s in seeds:
        d = os.path.join(root, s)
        if os.path.exists(os.path.join(d, 'level.dat')) and os.path.exists(os.path.join(d, 'meta.json')):
            print(f'{d}: there already')
            continue
        subprocess.run([sys.executable, '-I', os.path.join(os.path.dirname(os.path.abspath(__file__)), 'mkworld.py'), d, s], check=True)
        with open(os.path.join(d, 'meta.json'), 'w') as f:
            json.dump({'seed': int(s), 'spawn': ['auto'], 'r': 16, 'version': '1.21.1', 'made': 'natural-world.py'}, f)
        print(f'{d}: made')


main()
