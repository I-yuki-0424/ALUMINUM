#!/usr/bin/env python3
"""scripts/sim/natural-world.py SEED...   make $AIP_DATA/sim/worlds/<SEED>/ for the Rust server from the seed alone (TASK-20261216-101).

The server generates the terrain and computes the spawn itself (meta.json spawn "auto"), so no region files of a real server are needed
(scripts/sim/regions.sh makes those, for parity work). An existing world is left as it is. Seeds and their ground: scripts/sim/natural-seeds.txt.
"""
import gzip, json, os, re, struct, sys


def level_dat(seed):
    def name(s):
        return struct.pack('>H', len(s)) + s.encode()
    wgs = b'\x04' + name('seed') + struct.pack('>q', seed) + b'\x00'
    data = b'\x0a' + name('WorldGenSettings') + wgs + b'\x00'
    return gzip.compress(b'\x0a' + name('') + b'\x0a' + name('Data') + data + b'\x00', mtime=0)


def main():
    root = os.path.join(os.environ.get('AIP_DATA', '/mnt/data/forgeaip-play'), 'sim', 'worlds')
    seeds = sys.argv[1:]
    if not seeds or not all(re.fullmatch(r'-?[0-9]{1,19}', s) for s in seeds):
        sys.exit(__doc__)
    for s in seeds:
        d = os.path.join(root, s)
        if os.path.exists(os.path.join(d, 'level.dat')):
            print(f'{d}: there already')
            continue
        os.makedirs(os.path.join(d, 'region'), exist_ok=True)
        with open(os.path.join(d, 'level.dat'), 'wb') as f:
            f.write(level_dat(int(s)))
        with open(os.path.join(d, 'meta.json'), 'w') as f:
            json.dump({'seed': int(s), 'spawn': ['auto'], 'r': 16, 'version': '1.21.1', 'made': 'natural-world.py'}, f)
        print(f'{d}: made')


main()
