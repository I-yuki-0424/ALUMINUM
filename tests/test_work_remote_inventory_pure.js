'use strict';
// Inventories, Ender Storage and the kit on BOT_RUNTIME=rust (src/work/service/remote_inventory.js, host inventory.rs) against a FAKE host on a unix socket:
// the five members forward their arguments to the host's methods and give its answers back unchanged (the JS shapes), and the host's refusals keep
// their statuses (400 bad target, 409 an Ender Storage chest, 503 without RCON, 404 no bot).
const assert = require('assert');
const fs = require('fs'), os = require('os'), path = require('path'), net = require('net');
const { RemoteWorkService } = require('../src/work/service/remote');

setTimeout(() => { console.error('test watchdog: still running after 30 s'); process.exit(2); }, 30000).unref();

const ENDER = 'an Ender Storage chest cannot be filled or emptied from the console (its items belong to its colours): use a bot, deposit / withdraw on the Commands page';
const PLAYER = { kind: 'player', size: 36, slots: [{ slot: 0, id: 'minecraft:iron_pickaxe', count: 1, label: 'Fast', damage: 12, max: 250, enchanted: true, nbt: '{}', name: 'Iron Pickaxe', left: 238 }] };
const FREQS = { colours: ['white', 'red'], available: true, savedAt: 1700000000000, frequencies: [{ key: 'left=red,middle=blue,right=lime,type=item', type: 'item', left: 'red', middle: 'blue', right: 'lime', size: 27, used: 1, items: [{ item: 'minecraft:stone', count: 3 }], slots: [], label: 'red / blue / lime', sites: [{ name: 'vault', purpose: 'any', x: 1, y: 2, z: 3 }] }] };

function fakeHost(sock, dataDir) {
    const H = { seen: [] };
    H.server = net.createServer((c) => {
        let buf = '';
        c.on('data', (d) => {
            buf += d; let k;
            while ((k = buf.indexOf('\n')) >= 0) {
                const q = JSON.parse(buf.slice(0, k)); buf = buf.slice(k + 1); H.seen.push(q);
                const ok = (r) => c.write(JSON.stringify({ id: q.id, ok: true, r }) + '\n');
                const no = (code, msg, status) => c.write(JSON.stringify({ id: q.id, ok: false, err: { code, msg, status } }) + '\n');
                const a = q.a || {};
                if (q.m === 'hello') ok({ v: 1, runtime: 'rust', settings: {}, sites: [], dataDir });
                else if (q.m === 'inventory') {
                    if (!a.target || a.target.type === 'mob') no('invalid', 'target must be {type:"entity",name} or {type:"block",x,y,z}', 400);
                    else if (a.target.type === 'block') no('unavailable', 'RCON is not configured: only bots can be read (no stack details)', 503);
                    else ok(PLAYER);
                } else if (q.m === 'move_stack') {
                    if (a.src && a.src.type === 'block') no('conflict', ENDER, 409);
                    else ok({ moved: { id: 'minecraft:stone', count: 5 }, from: a.srcSlot, to: a.dstSlot === null ? 1 : a.dstSlot });
                } else if (q.m === 'move_all_stacks') ok({ moved: [{ id: 'minecraft:stone', count: 5 }, { id: 'minecraft:glass', count: 2 }], stopped: 'no free slot in the destination' });
                else if (q.m === 'ender_storage') ok(FREQS);
                else if (q.m === 'kit_bot') { if (a.name === 'Nobody') no('not_found', 'no bot Nobody', 404); else ok({ given: ['cobblestone x64', 'bread x16'] }); }
                else if (q.m === 'temps') ok({ size: 0, converted: 0, list: [] });
                else if (q.m === 'stop') ok({ ok: true });
                else no('not_ported', `${q.m} not in the fake`, 501);
            }
        });
    });
    return H;
}

(async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'reminv-')), sock = path.join(dir, 'h.sock'), dataDir = path.join(dir, 'data');
    const H = fakeHost(sock, dataDir);
    await new Promise((r) => H.server.listen(sock, r));
    const svc = new RemoteWorkService({ dataDir, socket: sock });
    await svc.ready;
    const last = () => H.seen[H.seen.length - 1];

    // the five members exist and are the host's now (no 501 of the scaffold)
    for (const m of ['inventory', 'moveStack', 'moveAllStacks', 'enderStorage', 'kitBot']) assert.strictEqual(typeof RemoteWorkService.prototype[m], 'function', m);

    // inventory: the target goes to the host as sent, the answer comes back unchanged
    const player = { type: 'entity', name: 'Bot_1' };
    assert.deepStrictEqual(await svc.inventory(player), PLAYER);
    assert.strictEqual(last().m, 'inventory'); assert.deepStrictEqual(last().a, { target: player });
    await assert.rejects(svc.inventory({ type: 'mob', name: 'x' }), (e) => e.status === 400 && /target must be/.test(e.message));
    await assert.rejects(svc.inventory(), (e) => e.status === 400);
    await assert.rejects(svc.inventory({ type: 'block', x: 1, y: 2, z: 3 }), (e) => e.status === 503 && /RCON is not configured/.test(e.message));

    // moveStack: all four arguments, dstSlot null = first free slot; an Ender Storage chest is 409 with the JS words
    const block = { type: 'block', x: 1, y: 2, z: 3 };
    assert.deepStrictEqual(await svc.moveStack({ src: player, srcSlot: 0, dst: { type: 'entity', name: 'Bot_2' } }), { moved: { id: 'minecraft:stone', count: 5 }, from: 0, to: 1 });
    assert.deepStrictEqual(last().a, { src: player, srcSlot: 0, dst: { type: 'entity', name: 'Bot_2' }, dstSlot: null });
    assert.strictEqual((await svc.moveStack({ src: player, srcSlot: 0, dst: { type: 'entity', name: 'Bot_2' }, dstSlot: 7 })).to, 7);
    await assert.rejects(svc.moveStack({ src: block, srcSlot: 0, dst: player }), (e) => e.status === 409 && e.message === ENDER);

    // moveAllStacks: what moved and why it stopped
    const all = await svc.moveAllStacks({ src: player, dst: block });
    assert.deepStrictEqual(all, { moved: [{ id: 'minecraft:stone', count: 5 }, { id: 'minecraft:glass', count: 2 }], stopped: 'no free slot in the destination' });
    assert.deepStrictEqual(last().a, { src: player, dst: block });

    // the Ender Storage view and the kit
    assert.deepStrictEqual(await svc.enderStorage(), FREQS); assert.deepStrictEqual(last().a, {});
    assert.deepStrictEqual(await svc.kitBot('Bot_1'), { given: ['cobblestone x64', 'bread x16'] }); assert.deepStrictEqual(last().a, { name: 'Bot_1' });
    await assert.rejects(svc.kitBot('Nobody'), (e) => e.status === 404);
    await assert.doesNotReject(svc.kitBot('Bot_1', { quiet: true }));

    await svc.stop();
    H.server.close();
    fs.rmSync(dir, { recursive: true, force: true });
    console.log('ok test_work_remote_inventory_pure');
    process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
