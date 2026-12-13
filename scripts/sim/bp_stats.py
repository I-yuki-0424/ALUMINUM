#!/usr/bin/env python3
"""scripts/sim/bp_stats.py FILE.litematic   load statistics of one Litematica blueprint, as ONE JSON line (TASK-20261214-098, docs/proposed/build-order/unit-bp-survey.md).

Used by scripts/sim/bpsurvey.sh. Standard library only (gzip + a small NBT reader); the file is untrusted data (run with python3 -I).
Fields: regions, box [x, y, z] (the enclosing box of all regions; a region's Size may be negative on an axis, Litematica then extends it from Position
towards smaller coordinates: its minimum corner is Position + Size + 1), neg_regions (regions with a negative axis), blocks (non-air cells), kinds
(block names), containers (tile entities with at least one item), items (stacks in them), renamed (stacks with a custom name), rails, redstone
(pistons, observers, dust, repeaters, comparators, droppers/dispensers, hoppers ...), pistons, observers, water (water cells + waterlogged=true),
lava, entities. On a read error: {"error": "..."}.
"""
import gzip
import json
import re
import struct
import sys

AIR = {'minecraft:air', 'minecraft:cave_air', 'minecraft:void_air'}
REDSTONE = re.compile(r'minecraft:(sticky_piston|piston|observer|redstone_wire|repeater|comparator|dropper|dispenser|hopper|redstone_torch|redstone_wall_torch|'
                      r'redstone_block|lever|.*_button|.*_pressure_plate|target|daylight_detector|note_block|tripwire_hook|redstone_lamp|crafter)$')


class R:
    def __init__(self, b):
        self.b, self.i = b, 0

    def take(self, n):
        if self.i + n > len(self.b):
            raise ValueError('truncated NBT')
        v = self.b[self.i:self.i + n]
        self.i += n
        return v

    def u(self, fmt):
        return struct.unpack('>' + fmt, self.take(struct.calcsize(fmt)))[0]

    def s(self):
        return self.take(self.u('H')).decode('utf-8', 'replace')

    def payload(self, t, depth=0):
        if depth > 64:
            raise ValueError('NBT too deep')
        if t == 1: return self.u('b')
        if t == 2: return self.u('h')
        if t == 3: return self.u('i')
        if t == 4: return self.u('q')
        if t == 5: return self.u('f')
        if t == 6: return self.u('d')
        if t == 7: return self.take(self.u('i'))
        if t == 8: return self.s()
        if t == 9:
            et, n = self.u('b'), self.u('i')
            return [self.payload(et, depth + 1) for _ in range(n)]
        if t == 10:
            d = {}
            while True:
                ct = self.u('b')
                if ct == 0:
                    return d
                k = self.s()
                d[k] = self.payload(ct, depth + 1)
        if t == 11:
            n = self.u('i'); return list(struct.unpack('>%di' % n, self.take(4 * n)))
        if t == 12:
            n = self.u('i'); return list(struct.unpack('>%dq' % n, self.take(8 * n)))
        raise ValueError('bad NBT tag %d' % t)


def vec(d):
    return [int(d['x']), int(d['y']), int(d['z'])]


def items_of(te):
    out = list(te.get('Items') or [])
    return out


def main(path):
    raw = gzip.open(path).read()
    r = R(raw)
    if r.u('b') != 10:
        raise ValueError('not a compound')
    r.s()
    root = r.payload(10)
    regs = root.get('Regions') or {}
    if not regs:
        raise ValueError('no regions')
    st = dict(regions=len(regs), neg_regions=0, blocks=0, kinds=set(), containers=0, items=0, renamed=0, rails=0, redstone=0, pistons=0, observers=0, water=0, lava=0, entities=0)
    lo, hi = [1 << 30] * 3, [-(1 << 30)] * 3
    for name, rg in regs.items():
        pos, size = vec(rg['Position']), vec(rg['Size'])
        if any(s < 0 for s in size):
            st['neg_regions'] += 1
        a = [abs(s) for s in size]
        if 0 in a:
            raise ValueError('region %r: zero size' % name)
        mn = [pos[k] + (size[k] + 1 if size[k] < 0 else 0) for k in range(3)]
        for k in range(3):
            lo[k] = min(lo[k], mn[k]); hi[k] = max(hi[k], mn[k] + a[k])
        pal = rg['BlockStatePalette']
        names = [p['Name'] for p in pal]
        props = [p.get('Properties') or {} for p in pal]
        bits = max(2, (len(pal) - 1).bit_length())
        vol = a[0] * a[1] * a[2]
        longs = rg['BlockStates']
        if len(longs) * 64 < vol * bits:
            raise ValueError('region %r: BlockStates too short' % name)
        u = [v & 0xFFFFFFFFFFFFFFFF for v in longs] + [0]
        mask = (1 << bits) - 1
        counts = [0] * len(pal)
        for i in range(vol):
            b = i * bits; w, o = b >> 6, b & 63
            s = ((u[w] >> o) | (u[w + 1] << (64 - o))) & mask
            if s >= len(pal):
                raise ValueError('region %r: palette index %d out of range' % (name, s))
            counts[s] += 1
        for s, n in enumerate(counts):
            if not n or names[s] in AIR:
                continue
            nm = names[s]
            st['blocks'] += n; st['kinds'].add(nm)
            if nm.endswith('rail'): st['rails'] += n
            if REDSTONE.match(nm): st['redstone'] += n
            if nm in ('minecraft:piston', 'minecraft:sticky_piston'): st['pistons'] += n
            if nm == 'minecraft:observer': st['observers'] += n
            if nm in ('minecraft:water', 'minecraft:bubble_column') or props[s].get('waterlogged') == 'true': st['water'] += n
            if nm == 'minecraft:lava': st['lava'] += n
        for te in rg.get('TileEntities') or []:
            its = items_of(te)
            if its:
                st['containers'] += 1; st['items'] += len(its)
                for it in its:
                    comp = it.get('components') or {}
                    if 'minecraft:custom_name' in comp or 'display' in (it.get('tag') or {}):
                        st['renamed'] += 1
        st['entities'] += len(rg.get('Entities') or [])
    st['box'] = [hi[k] - lo[k] for k in range(3)]
    st['kinds'] = len(st['kinds'])
    return st


if __name__ == '__main__':
    try:
        print(json.dumps(main(sys.argv[1]), sort_keys=True))
    except Exception as e:  # noqa: BLE001 (any malformed file is a load_error line, not a crash)
        print(json.dumps({'error': str(e)[:200]}))
