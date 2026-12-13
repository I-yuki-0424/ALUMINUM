'use strict';
// The console port's reads on BOT_RUNTIME=rust (src/work/service/remote_reads.js) against a fake host: what is sent, what is refused before it is sent,
// the synchronous bot range, Leave waiting for its command, and the one RCON command.
const assert = require('assert');
const { RemoteWorkService } = require('../src/work/service/remote');

const P = RemoteWorkService.prototype;
for (const m of ['nearbyEntities', 'containersNear', 'survey', 'checkRange', 'dimensionsList', 'botsInRange', 'leavePit', 'rcon']) assert.strictEqual(typeof P[m], 'function', m);

/** A RemoteWorkService without its socket: `_call` is the fake host (it records the calls and answers from `answers`). */
function fake(answers = {}) {
    const s = Object.create(P);
    s.calls = []; s.bots = new Map(); s.ready = Promise.resolve(); s._closed = false; s._leavePollMs = 5;
    s._call = (m, a) => { s.calls.push([m, a]); const r = answers[m]; if (r instanceof Error) return Promise.reject(r); return Promise.resolve(typeof r === 'function' ? r(a, s) : r); };
    return s;
}
const addBot = (s, name, extra = {}) => { s.bots.set(name, { name, removed: false, state: 'online', cmd: null, ...extra }); };

async function main() {
    // ---- the lists: the host's answer is returned unchanged, the arguments go out closed
    {
        const s = fake({ nearby_entities: [{ id: 3, type: 'zombie' }], containers_near: [{ x: 1, y: 2, z: 3, block: 'chest', site: null }], dimensions_list: { dimensions: [] }, check_range: { range: { dim: 'overworld' } } });
        assert.deepStrictEqual(await s.nearbyEntities('Work3'), [{ id: 3, type: 'zombie' }]);
        assert.deepStrictEqual(s.calls.pop(), ['nearby_entities', { name: 'Work3', radius: 32 }]);
        await s.nearbyEntities('Work3', 10); assert.deepStrictEqual(s.calls.pop(), ['nearby_entities', { name: 'Work3', radius: 10 }]);
        assert.strictEqual((await s.containersNear('Work3'))[0].block, 'chest');
        assert.deepStrictEqual(s.calls.pop(), ['containers_near', { name: 'Work3', radius: 24 }]);
        assert.deepStrictEqual(await s.dimensionsList(), { dimensions: [] });
        assert.deepStrictEqual(await s.checkRange({ dim: 'overworld', x0: 0, x1: 4, z0: 0, z1: 4 }), { range: { dim: 'overworld' } });
        assert.deepStrictEqual(s.calls.pop(), ['check_range', { range: { dim: 'overworld', x0: 0, x1: 4, z0: 0, z1: 4 } }]);
        s.calls.length = 0;
        for (const bad of [null, undefined, 5, 'x', []]) await assert.rejects(() => s.checkRange(bad), (e) => e.status === 400, String(bad));
        for (const bad of ['', 'ab', 'a/b', '../x', 'x'.repeat(17)]) await assert.rejects(() => s.nearbyEntities(bad), (e) => e.status === 400, bad);
        await assert.rejects(() => s.containersNear(5), (e) => e.status === 400);
        assert.strictEqual(s.calls.length, 0, 'refused before they are sent');
    }
    // a refusal of the host reaches the caller with its status
    {
        const e = Object.assign(new Error('bot Work3 is offline'), { status: 409 });
        const s = fake({ nearby_entities: e });
        await assert.rejects(() => s.nearbyEntities('Work3'), (x) => x.status === 409);
    }
    // ---- survey: checked here first as commands.js did
    {
        const s = fake({ survey: { ok: true, total: 3 } });
        assert.deepStrictEqual(await s.survey('Work3', 'iron_ore', 40), { ok: true, total: 3 });
        assert.deepStrictEqual(s.calls.pop(), ['survey', { name: 'Work3', target: 'iron_ore', radius: 40 }]);
        await s.survey('Work3', 'minecraft:oak_log'); assert.strictEqual(s.calls.pop()[1].radius, 32);
        for (const [t, r] of [['Iron Ore', 32], ['', 32], [5, 32], ['iron_ore', 3], ['iron_ore', 65], ['iron_ore', 4.5]]) await assert.rejects(() => s.survey('Work3', t, r), (e) => e.status === 400, `${t} ${r}`);
        assert.strictEqual(s.calls.length, 0);
    }
    // ---- botsInRange: synchronous, from the mirror's roster
    {
        const s = fake({ bots_in_range: ['Work2', 'Work3'] });
        for (const n of ['Work3', 'Work10', 'Work2', 'Bob', 'Zed2']) addBot(s, n);
        addBot(s, 'Work4', { removed: true });
        assert.deepStrictEqual(s.botsInRange(2, 3), ['Work2', 'Zed2', 'Work3']);
        assert.deepStrictEqual(s.botsInRange(10, 3), ['Work3', 'Work10']);
        assert.throws(() => s.botsInRange(40, 50), (e) => e.status === 404 && /no bot is numbered 40\.\.50/.test(e.message));
        assert.throws(() => s.botsInRange(1.5, 2), (e) => e.status === 400);
        assert.throws(() => s.botsInRange('1', 2), (e) => e.status === 400);
        assert.deepStrictEqual(await s.botsInRangeHost(2, 3), ['Work2', 'Work3']);
        assert.deepStrictEqual(s.calls.pop(), ['bots_in_range', { from: 2, to: 3 }]);
    }
    // ---- rcon: only `tick query`
    {
        const s = fake({ tick_query: { text: 'Average time per tick: 3.2ms' } });
        assert.strictEqual(await s.rcon('tick query'), 'Average time per tick: 3.2ms');
        assert.deepStrictEqual(s.calls.pop(), ['tick_query', {}]);
        for (const c of ['say hi', 'tick query ', 'tick freeze', '', undefined]) await assert.rejects(() => s.rcon(c), (e) => e.status === 400, String(c));
        assert.strictEqual(s.calls.length, 0);
    }
    // ---- leavePit: the host starts the command, the result comes with its end in the mirror
    {
        const s = fake({ leave_pit: (a, svc) => { setTimeout(() => svc._cmd(svc.bots.get(a.name), { id: 9, name: 'leave_pit', status: 'ok', since: 1, result: { ok: true, reason: null, detail: '{"how":"pillar","levels":7,"dug":2}', ms: 1000 } }), 30); return { id: 9, cmd: { id: 9, name: 'leave_pit', status: 'running', since: 1, result: null, progress: null } }; } });
        addBot(s, 'Work3');
        assert.deepStrictEqual(await s.leavePit('Work3'), { ok: true, how: 'pillar', levels: 7, dug: 2 });
        assert.deepStrictEqual(s.calls[0], ['leave_pit', { name: 'Work3' }]);
    }
    {   // a stale view clears the mirror's command before the end arrives: the end is still found
        const s = fake({ leave_pit: (a, svc) => { setTimeout(() => svc._cmd(svc.bots.get(a.name), null), 15); setTimeout(() => svc._cmd(svc.bots.get(a.name), { id: 8, name: 'leave_pit', status: 'ok', since: 1, result: { ok: true, reason: null, detail: '{"how":"walked"}', ms: 5 } }), 40); return { id: 8, cmd: { id: 8, name: 'leave_pit', status: 'running', since: 1, result: null } }; } });
        addBot(s, 'Work3');
        assert.deepStrictEqual(await s.leavePit('Work3'), { ok: true, how: 'walked' });
    }
    {   // another command took its place
        const s = fake({ leave_pit: (a, svc) => { setTimeout(() => svc._cmd(svc.bots.get(a.name), { id: 12, name: 'mine', status: 'running', since: 1, result: null }), 15); return { id: 11, cmd: { id: 11, name: 'leave_pit', status: 'running', since: 1, result: null } }; } });
        addBot(s, 'Work3');
        assert.deepStrictEqual(await s.leavePit('Work3'), { ok: false, reason: 'replaced' });
    }
    {   // a failure keeps its reason and detail
        const s = fake({ leave_pit: (a, svc) => { setTimeout(() => svc._cmd(svc.bots.get(a.name), { id: 4, name: 'leave_pit', status: 'failed', since: 1, result: { ok: false, reason: 'unreachable', detail: '{"why":"no ground"}', ms: 5 } }), 20); return { id: 4, cmd: { id: 4, name: 'leave_pit', status: 'running', since: 1, result: null } }; } });
        addBot(s, 'Work3');
        assert.deepStrictEqual(await s.leavePit('Work3'), { ok: false, reason: 'unreachable', detail: { why: 'no ground' } });
    }
    {   // Stop (cancel) ends it: the command is cancelled
        const s = fake({ leave_pit: (a, svc) => { setTimeout(() => svc._cmd(svc.bots.get(a.name), { id: 5, name: 'leave_pit', status: 'cancelled', since: 1, result: { ok: false, reason: 'cancelled', detail: null, ms: 5 } }), 20); return { id: 5, cmd: { id: 5, name: 'leave_pit', status: 'running', since: 1, result: null } }; } });
        addBot(s, 'Work3');
        assert.deepStrictEqual(await s.leavePit('Work3'), { ok: false, reason: 'cancelled' });
    }
    {   // never ends: a timeout cancels it on the host
        const s = fake({ leave_pit: { id: 6, cmd: { id: 6, name: 'leave_pit', status: 'running', since: 1, result: null } }, cancel: {} });
        s._leaveMaxMs = 40; addBot(s, 'Work3');
        assert.deepStrictEqual(await s.leavePit('Work3'), { ok: false, reason: 'timeout' });
        assert.deepStrictEqual(s.calls.pop(), ['cancel', { name: 'Work3', id: 6 }]);
    }
    {   // the host refuses (no pit job): the refusal is the caller's
        const s = fake({ leave_pit: Object.assign(new Error('Work3 has no pit job'), { status: 409 }) });
        addBot(s, 'Work3');
        await assert.rejects(() => s.leavePit('Work3'), (e) => e.status === 409);
        await assert.rejects(() => s.leavePit('x'), (e) => e.status === 400);
    }
    console.log('ok test_work_remote_reads_pure');
}
main().catch((e) => { console.error(e); process.exit(1); });
