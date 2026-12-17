"""scripts/sim/mkworld.py WORLD_DIR SEED [flat]: a world the Rust server generates itself (as scripts/sim/sweep_line.sh's): a level.dat with the seed and an empty region
folder. `flat` = the superflat overworld of scripts/sim/regions.sh's FLAT=1 worlds (bedrock, 2 dirt, grass; plains; no structures). Standard library only, python3 -I."""
import gzip, os, struct, sys

w, seed, flat = sys.argv[1], int(sys.argv[2]), sys.argv[3:] == ['flat']
if sys.argv[3:] not in ([], ['flat']):
    raise SystemExit(__doc__)


def tag(t, name, payload):
    return bytes([t]) + struct.pack('>H', len(name)) + name.encode() + payload


def comp(*kids):
    return b''.join(kids) + b'\0'


def text(name, v):
    return tag(8, name, struct.pack('>H', len(v)) + v.encode())


def layer(block, height):
    return comp(text('block', block), tag(3, 'height', struct.pack('>i', height)))


s = [tag(4, 'seed', struct.pack('>q', seed)), tag(1, 'generate_features', b'\0' if flat else b'\x01')]
if flat:
    layers = [layer('minecraft:bedrock', 1), layer('minecraft:dirt', 2), layer('minecraft:grass_block', 1)]
    sets = comp(tag(1, 'features', b'\0'), tag(1, 'lakes', b'\0'), tag(9, 'layers', b'\x0a' + struct.pack('>i', len(layers)) + b''.join(layers)), text('biome', 'minecraft:plains'))
    gen = comp(text('type', 'minecraft:flat'), tag(10, 'settings', sets))
    s.append(tag(10, 'dimensions', comp(tag(10, 'minecraft:overworld', comp(text('type', 'minecraft:overworld'), tag(10, 'generator', gen))))))
os.makedirs(f'{w}/region', exist_ok=True)
with open(f'{w}/level.dat', 'wb') as f:
    f.write(gzip.compress(tag(10, '', comp(tag(10, 'Data', comp(tag(10, 'WorldGenSettings', comp(*s)))))), mtime=0))
