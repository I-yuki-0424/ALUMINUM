#!/usr/bin/env python3
"""scripts/sim/msb_regions.py BLUEPRINT.litematic [--json] [BOX ...] [name=BOX ...]: what a box of the owner's main storage blueprint holds (TASK-20261212-097,
docs/proposed/sim-real/unit-msbench.md, the comparison targets of scripts/sim/msbench-set.sh). BOX = x0,y0,z0,x1,y1,z1 in blueprint cells (inclusive, from the enclosing
box's minimum corner: msbench.sh's REGION). Prints one line per box: non-air blocks, the hard kinds (rails by kind and shape, parallel rail pairs, hoppers, comparators,
repeaters, chests and the chests that hold items, pistons, observers, slime and honey, water cells, waterlogged cells), the cells with nothing under them
(`unsup`: y > 0 and no block of the blueprint below) and the `high` ones (the open air under them down to the lowest layer is 29..40 cells; the lowest layer is the ground). Offline analysis only: the blueprint is the
owner's and is read from the path given (never copied into the repository, which is public). No dependency but the standard library (the NBT reader is the one of the design tools)."""
import collections, gzip, json, struct, sys

def read_nbt(b):
    p = [0]
    def u(fmt, n):
        v = struct.unpack_from(fmt, b, p[0]); p[0] += n; return v[0]
    def s():
        n = u('>H', 2); v = b[p[0]:p[0] + n].decode('utf8', 'replace'); p[0] += n; return v
    def pay(t):
        if t == 1: return u('>b', 1)
        if t == 2: return u('>h', 2)
        if t == 3: return u('>i', 4)
        if t == 4: return u('>q', 8)
        if t == 5: return u('>f', 4)
        if t == 6: return u('>d', 8)
        if t == 7: n = u('>i', 4); v = b[p[0]:p[0] + n]; p[0] += n; return v
        if t == 8: return s()
        if t == 9:
            et = u('>b', 1); n = u('>i', 4); return [pay(et) for _ in range(n)]
        if t == 10:
            d = {}
            while True:
                tt = u('>b', 1)
                if tt == 0: return d
                k = s(); d[k] = pay(tt)
        if t == 11: n = u('>i', 4); v = struct.unpack_from('>%di' % n, b, p[0]); p[0] += 4 * n; return v
        if t == 12: n = u('>i', 4); v = struct.unpack_from('>%dq' % n, b, p[0]); p[0] += 8 * n; return v
        raise ValueError(t)
    t = u('>b', 1); s(); return pay(t)

AIR = ('air', 'cave_air', 'void_air')

def load(path):
    """-> (cells {(x,y,z): (name, props tuple)}, filled {(x,y,z)}: block entities holding items), blueprint coordinates from the enclosing box's minimum corner"""
    root = read_nbt(gzip.decompress(open(path, 'rb').read()))
    raw, filled = {}, set(); mn = [10 ** 9] * 3
    for r in root['Regions'].values():
        sz, pos = r['Size'], r['Position']
        o = [pos[a] + min(0, sz[a] + 1) for a in 'xyz']; mn = [min(a, b) for a, b in zip(mn, o)]
        pal = [(e['Name'].replace('minecraft:', ''), tuple(sorted(e.get('Properties', {}).items()))) for e in r['BlockStatePalette']]
        sx, sy, sz_ = abs(sz['x']), abs(sz['y']), abs(sz['z']); bits = max(2, (len(pal) - 1).bit_length()); mask = (1 << bits) - 1
        arr = [x & 0xFFFFFFFFFFFFFFFF for x in r['BlockStates']]
        for i in range(sx * sy * sz_):
            st = i * bits; li = st >> 6; off = st & 63; v = arr[li] >> off
            if off + bits > 64: v |= arr[li + 1] << (64 - off)
            nm = pal[v & mask]
            if nm[0] in AIR: continue
            raw[(o[0] + i % sx, o[1] + i // (sx * sz_), o[2] + (i // sx) % sz_)] = nm
        for te in r.get('TileEntities', []):
            if te.get('Items'): filled.add((o[0] + te['x'], o[1] + te['y'], o[2] + te['z']))
    cells = {(x - mn[0], y - mn[1], z - mn[2]): v for (x, y, z), v in raw.items()}
    filled = {(x - mn[0], y - mn[1], z - mn[2]) for (x, y, z) in filled}
    return cells, filled

def depth_below(cells, k, floor):
    d, y = 0, k[1] - 1
    while y >= floor and (k[0], y, k[2]) not in cells: d += 1; y -= 1
    return d

def stats(cells, filled, box):
    x0, y0, z0, x1, y1, z1 = box
    ks = [k for k in cells if x0 <= k[0] <= x1 and y0 <= k[1] <= y1 and z0 <= k[2] <= z1]
    kinds = collections.Counter(cells[k][0] for k in ks)
    out = {'box': ','.join(map(str, box)), 'blocks': len(ks)}
    rails = [k for k in ks if cells[k][0].endswith('rail')]
    shape = lambda k: dict(cells[k][1]).get('shape', '')
    rs = set(rails)
    out['rails'] = len(rails); out['rail_kinds'] = {n: kinds[n] for n in ('powered_rail', 'activator_rail', 'rail') if kinds[n]}
    out['rail_ascending'] = sum(1 for k in rails if shape(k).startswith('ascending')); out['rail_curves'] = sum(1 for k in rails if shape(k) in ('south_west', 'south_east', 'north_east', 'north_west'))
    # parallel tracks: a rail with another rail of the same axis next to it (side by side)
    par = 0
    for k in rails:
        ns = shape(k).replace('ascending_', '')
        ew = ns in ('east_west', 'east', 'west'); step = (0, 0, 1) if ew else (1, 0, 0)
        if any((k[0] + s * step[0], k[1], k[2] + s * step[2]) in rs for s in (-1, 1)): par += 1
    out['rails_parallel'] = par
    # corners: a curve, or a rail with a rail of the other axis next to it (beside or one up / down) at one end of its own axis
    axis = lambda k: 'ew' if shape(k) in ('east_west', 'ascending_east', 'ascending_west') else 'ns'
    cor = 0
    for k in rails:
        if shape(k) in ('south_west', 'south_east', 'north_east', 'north_west'): cor += 1; continue
        ax = (1, 0, 0) if axis(k) == 'ew' else (0, 0, 1)
        if any((k[0] + s * ax[0], k[1] + dy, k[2] + s * ax[2]) in rs and axis((k[0] + s * ax[0], k[1] + dy, k[2] + s * ax[2])) != axis(k) for s in (-1, 1) for dy in (-1, 0, 1)): cor += 1
    out['rail_corners'] = cor
    for n in ('hopper', 'comparator', 'repeater', 'chest', 'dropper', 'dispenser', 'barrel', 'note_block', 'piston', 'sticky_piston', 'piston_head', 'observer', 'slime_block', 'honey_block', 'water', 'bubble_column', 'redstone_wire', 'redstone_block', 'redstone_wall_torch', 'white_shulker_box'):
        out[n] = kinds[n]
    out['chest_filled'] = sum(1 for k in ks if cells[k][0] in ('chest', 'barrel', 'white_shulker_box', 'hopper', 'dropper', 'dispenser') and k in filled)
    out['waterlogged'] = sum(1 for k in ks if ('waterlogged', 'true') in cells[k][1])
    floor = min(k[1] for k in cells)      # the lowest layer that holds a block stands on the ground (the design tools' y0)
    uns = [k for k in ks if k[1] > floor and (k[0], k[1] - 1, k[2]) not in cells]
    out['unsup'] = len(uns); out['high'] = sum(1 for k in uns if 29 <= depth_below(cells, k, floor) <= 40)
    out['top_kinds'] = dict(kinds.most_common(6))
    return out

if __name__ == '__main__':
    a = sys.argv[1:]; js = '--json' in a; a = [x for x in a if x != '--json']
    if not a: print(__doc__); sys.exit(2)
    cells, filled = load(a[0])
    for spec in a[1:]:
        name, _, b = spec.rpartition('=') if '=' in spec else ('', '', spec)
        s = stats(cells, filled, [int(v) for v in b.split(',')])
        if name: s = {'name': name, **s}
        print(json.dumps(s) if js else ' '.join(f'{k}={v}' for k, v in s.items()))
