'use strict';
// Players and maps on BOT_RUNTIME=rust (src/work/service/remote_where.js; host: players.rs, world_view.rs; docs/proposed/bot-rust/unit-console-where.md)
// against a FAKE host on a unix socket: the requests carry the closed keys, the replies keep the JS service's shapes, the harness's bots are flagged,
// the map's base64 comes back as Buffers and the route encodes them as before, refusals keep their status.
const assert = require('assert');
const fs = require('fs'), os = require('os'), path = require('path'), net = require('net');
const { RemoteWorkService } = require('../src/work/service/remote');

setTimeout(() => { console.error('test watchdog: still running after 20 s'); process.exit(2); }, 20000).unref();

const IDX = Buffer.alloc(512 * 512, 3), H8 = Buffer.alloc(512 * 512, 70);
// one full region's reply over the socket (about 700 kB: larger than the socket's request bound MAX_LINE, which bounds requests only)
const REGION = { rx: 0, rz: -1, mtime: 1765600000000, chunks: 1024, names: ['minecraft:stone', null], idx: IDX.toString('base64'), h: H8.toString('base64') };

function fakeHost(sock) {
    const seen = [], maxOpen = { v: 0 }; let open = 0;
    const server = net.createServer((c) => {
        let buf = '';
        c.on('data', (d) => {
            buf += d; let k;
            while ((k = buf.indexOf('\n')) >= 0) {
                const q = JSON.parse(buf.slice(0, k)); buf = buf.slice(k + 1); seen.push(q);
                const ok = (r) => c.write(JSON.stringify({ id: q.id, ok: true, r }) + '\n');
                const no = (code, msg, status) => c.write(JSON.stringify({ id: q.id, ok: false, err: { code, msg, status } }) + '\n');
                const a = q.a || {};
                if (q.m === 'hello') ok({ v: 1, runtime: 'rust', settings: {}, sites: [] });
                else if (q.m === 'players') ok([
                    { name: 'Seia_Y', bot: false, pos: { x: 1, y: 64, z: -2 }, dimension: 'minecraft:overworld' },
                    { name: 'Rem_1', bot: true, pos: null, dimension: null },
                    { name: 'Har_1', bot: false, pos: { x: 0, y: 70, z: 0 }, dimension: 'minecraft:the_nether' },
                ]);
                else if (q.m === 'surface') { if (!Number.isInteger(a.x)) no('invalid', 'x must be an integer -29999000..29999000', 400); else ok({ y: 62, block: 'stone', from: 'Rem_1' }); }
                else if (q.m === 'map_index') ok({ dim: a.dim, regions: [{ rx: 0, rz: -1, bytes: 90112, mtime: 1765600000000 }] });
                else if (q.m === 'map_region') {
                    open++; maxOpen.v = Math.max(maxOpen.v, open);
                    setTimeout(() => { open--; if (a.rx === 9) ok({ rx: 9, rz: 9, mtime: 0, chunks: 0, names: [], idx: null, h: null }); else ok({ ...REGION, rx: a.rx, rz: a.rz }); }, 15);
                }
                else if (q.m === 'map_refresh') no('unavailable', 'refreshing the map needs RCON (save-all)', 503);
                else if (q.m === 'stop') ok({ ok: true });
                else no('bad_request', `unknown method ${q.m}`, 400);
            }
        });
    });
    return new Promise((r) => server.listen(sock, () => r({ server, seen, get maxOpen() { return maxOpen.v; } })));
}

(async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'remote-where-')), sock = path.join(dir, 'h.sock');
    const H = await fakeHost(sock);
    const harness = { bots: () => [{ name: 'Har_1', run: 'mine_a#3' }] };
    const svc = new RemoteWorkService({ dataDir: path.join(dir, 'data'), socket: sock, harness });
    await svc.ready;
    const last = (m) => H.seen.filter((q) => q.m === m).pop();

    // players: the host's list, the harness's bot flagged as operator.js does
    const pl = await svc.players();
    assert.deepStrictEqual(last('players').a, {});
    assert.deepStrictEqual(pl, [
        { name: 'Seia_Y', bot: false, pos: { x: 1, y: 64, z: -2 }, dimension: 'minecraft:overworld' },
        { name: 'Rem_1', bot: true, pos: null, dimension: null },
        { name: 'Har_1', bot: true, pos: { x: 0, y: 70, z: 0 }, dimension: 'minecraft:the_nether', harness: 'mine_a#3' },
    ]);

    // surface: the route's arguments as they are (NaN goes as null and the host refuses it)
    assert.deepStrictEqual(await svc.surface(5, -7, 'nether'), { y: 62, block: 'stone', from: 'Rem_1' });
    assert.deepStrictEqual(last('surface').a, { x: 5, z: -7, dim: 'nether' });
    await assert.rejects(svc.surface(NaN, 0), (e) => e.status === 400 && /integer/.test(e.message));
    assert.deepStrictEqual(last('surface').a, { x: null, z: 0, dim: 'overworld' });

    // the map: index, region (Buffers again, the route's base64 as before), a missing region, refresh refused without RCON
    assert.deepStrictEqual(await svc.mapIndex('overworld'), { dim: 'overworld', regions: [{ rx: 0, rz: -1, bytes: 90112, mtime: 1765600000000 }] });
    const r = await svc.mapRegion('overworld', 0, -1, null);
    assert.deepStrictEqual(last('map_region').a, { dim: 'overworld', rx: 0, rz: -1 }, 'no top when there is none');
    assert.ok(Buffer.isBuffer(r.idx) && r.idx.equals(IDX) && Buffer.isBuffer(r.h) && r.h.equals(H8));
    await svc.mapRegion('end', 1, 2, 40); assert.deepStrictEqual(last('map_region').a, { dim: 'end', rx: 1, rz: 2, top: 40 });
    const route = require('../src/work/web/routes/inventory')(svc);
    const out = await route(null, new URL('http://x/api/map/region?dim=overworld&rx=0&rz=-1'), 'GET', '/api/map/region');
    assert.deepStrictEqual(out, { rx: 0, rz: -1, mtime: REGION.mtime, chunks: 1024, names: ['minecraft:stone', null], idx: REGION.idx, h: REGION.h });
    const miss = await route(null, new URL('http://x/api/map/region?rx=9&rz=9'), 'GET', '/api/map/region');
    assert.deepStrictEqual(miss, { rx: 9, rz: 9, mtime: 0, chunks: 0, names: [], idx: null, h: null });
    await assert.rejects(svc.mapRegion('overworld', 0, 0, NaN), (e) => e.status === 400 && /top/.test(e.message));
    // regions are asked one after another: three at once reach the host in order, one at a time
    const n0 = H.seen.length, three = await Promise.all([3, 4, 5].map((rx) => svc.mapRegion('overworld', rx, 0)));
    assert.deepStrictEqual(three.map((x) => x.rx), [3, 4, 5]); assert.deepStrictEqual(H.seen.slice(n0).map((q) => q.a.rx), [3, 4, 5]);
    assert.ok(H.maxOpen === 1, `at most one map_region in flight (saw ${H.maxOpen})`);
    await assert.rejects(svc.mapRefresh(), (e) => e.status === 503 && /save-all/.test(e.message));

    // status(): the world folder is readable (asked in the background), a construct job gets its box, a job without progress gets an empty one
    svc.jobs.set('j1', { id: 'j1', kind: 'construct', state: 'running', spec: { origin: { x: 10, y: 64, z: -20 } }, summary: { size: [3, 4, 5] }, progress: { total: 1, done: 0 } });
    svc.jobs.set('j2', { id: 'j2', kind: 'build', state: 'paused', spec: null });
    const st = svc.status(); assert.strictEqual(st.map, true); assert.strictEqual(st.mapWhy, null);
    assert.deepStrictEqual(st.jobs[0].box, { x0: 10, x1: 12, z0: -20, z1: -16, y0: 64, y1: 67 });
    assert.strictEqual(st.jobs[1].box, null); assert.deepStrictEqual(st.jobs[1].progress, { total: 0, done: 0, stuck: 0 });
    // somebody looks at a map: one save (without flush) in 30 s, the refusal is told and not repeated at once
    const n1 = H.seen.filter((q) => q.m === 'map_refresh').length, two = await Promise.all([route({}, new URL('http://x/'), 'POST', '/api/map/watch'), svc.mapWatch()]);
    assert.strictEqual(H.seen.filter((q) => q.m === 'map_refresh').length, n1 + 1); assert.deepStrictEqual(last('map_refresh').a, { flush: false });
    assert.strictEqual(two[0].saved, false); assert.match(two[0].why, /RCON/); assert.ok(two[1].nextMs > 25000 && two[1].nextMs <= 30000);

    await svc.stop();
    H.server.close();
    fs.rmSync(dir, { recursive: true, force: true });
    console.log('ok test_work_remote_where_pure');
})().catch((e) => { console.error(e); process.exit(1); });
