'use strict';
// PIT F (TASK-20261214-099 unit pit-works, docs/proposed/sim-real/unit-099-pit.md): the owner's creative-world pit j4 as a Rust-server reproduction.
// A W x W box (default 112) on natural forest terrain, its top = the highest block of the box INCLUDING trees (what the console's map selection gives),
// DEPTH layers deep (default 160), BOTS bots (default 4) with the best tools and NO blocks, a tools chest and an empty store chest beside the box (no container
// holds cobblestone). Measures, every 2 game minutes and at the end: the box's cells left per layer, the layers fully clear from the top, how deep that is
// under the ground (the median terrain top of the box's columns, trees not counted), the blocks dug by kind, the parked/stuck units.
//   scripts/t26/run.sh N pit_f.js [BOX=x0,z0 (default: the spawn - W/2)] [W=112] [DEPTH=160] [BOTS=4] [LIMIT_MIN=30] [BLOCKS=0] [METHOD=expert|sweep]
// Pass (the unit's bar): >= 3 full layers under the median ground at the end and no bot waiting for cobblestone (the host's 'waiting for' notes, counted by the reader).
const T = require('./lib');
const LIMIT_MIN = Number(process.env.LIMIT_MIN || 30), W = Number(process.env.W || 112), DEPTH = Number(process.env.DEPTH || 160), NB = Number(process.env.BOTS || 4);
const names = Array.from({ length: NB }, (_, i) => `Pf${i + 1}w${T.WORLD}`);
const TREE = /(_leaves|_log|_wood|_vines?|^vine|^bamboo|^mangrove_roots|mushroom_block|^mushroom_stem)$/;
const AIR = (n) => !n || n === 'air' || n === 'cave_air' || n === 'void_air';
const SOFT = /^(short_grass|tall_grass|grass|fern|large_fern|dead_bush|.*_flower|dandelion|poppy|.*tulip|allium|azure_bluet|oxeye_daisy|cornflower|lily_of_the_valley|.*_bush|snow|.*_sapling|.*carpet|pink_petals|seagrass|tall_seagrass|kelp|kelp_plant|water|lava|bubble_column)$/;

(async () => {
    const rep = T.reporter('pit_f');
    const { S, svc, seed, watch: V } = await T.open(names, {}, 'peaceful', { subject: 'work', test: 'pit_f' });
    const p0 = await T.posOf(S, names[0]);
    let x0, z0;
    if (process.env.BOX) [x0, z0] = process.env.BOX.split(',').map(Number); else { x0 = Math.floor(p0.x) - (W >> 1); z0 = Math.floor(p0.z) - (W >> 1); }
    const x1 = x0 + W - 1, z1 = z0 + W - 1;
    await S.must(`forceload add ${x0} ${z0} ${x1} ${z1}`);
    // the bots stand at the box's west side, on the surface (as the owner's crew stood beside its selection)
    for (let i = 0; i < names.length; i++) { await T.onSurface(S, names[i], x0 - 3, z0 + 8 + 4 * i); await T.kit(S, names[i], { blocks: Number(process.env.BLOCKS || 0), best: true }); }
    const colBox = { x0, x1, z0, z1, y0: -64, y1: 319 };
    // every column loaded (the box chunks are forceloaded; the bots' view decides what the host has)
    let reg = null, top = -64, ground = [];
    for (let tries = 0; tries < 60; tries++) {
        await T.sleep(2000); reg = await T.region(svc, colBox, { bot: names[0] }); let missing = 0;
        for (let x = x0; x <= x1; x += 4) for (let z = z0; z <= z1; z += 4) { let seen = false; for (let y = 319; y >= -64 && !seen; y -= 8) if (reg.at(x, y, z)) seen = true; if (!seen) missing++; }
        if (!missing) break;
    }
    const tops = [];
    for (let x = x0; x <= x1; x++) for (let z = z0; z <= z1; z++) {
        let t = null, g = null;
        for (let y = 319; y >= -64; y--) { const b = reg.at(x, y, z); if (!b || AIR(b.name)) continue; if (t === null) t = y; if (!TREE.test(b.name) && !SOFT.test(b.name)) { g = y; break; } }
        if (t !== null) top = Math.max(top, t); if (g !== null) { ground.push(g); tops.push(t); }
    }
    ground.sort((a, b) => a - b);
    const gMed = ground[ground.length >> 1], gMin = ground[0], gMax = ground[ground.length - 1];
    const bottom = Math.max(-59, top - DEPTH + 1);
    const box = { x0, z0, x1, z1, top, bottom };
    const yLo = Math.max(bottom, gMin - 12);                       // the measure's floor (the reproduction is about the first layers)
    console.log(`[pit_f] box ${JSON.stringify(box)} ground min ${gMin} median ${gMed} max ${gMax} (columns ${ground.length}); measured y ${yLo}..${top}`);
    // a tools chest and an empty store chest beside the start: no container holds cobblestone (the owner's world)
    let toolChest = null;
    { const p = await T.posOf(S, names[0]), cx = Math.floor(p.x) - 2, cy = Math.floor(p.y), cz = Math.floor(p.z);
      await S.must(`setblock ${cx} ${cy} ${cz} minecraft:chest replace`); await S.must(`setblock ${cx} ${cy} ${cz + 2} minecraft:chest replace`);
      const spare = T.toolItems ? T.toolItems(true) : [];
      for (const [j, it] of [...spare, ...spare].entries()) await S.must(`item replace block ${cx} ${cy} ${cz} container.${j} with ${it}`);
      await S.must(`item replace block ${cx} ${cy} ${cz} container.20 with minecraft:cooked_beef 32`);
      for (let i = 0; i < 50 && !/chest/.test((await svc.blockAt(cx, cy, cz + 2, { bot: names[0] })) || ''); i++) await T.sleep(200);
      svc.addSite({ name: 'tools', x: cx, y: cy, z: cz, purpose: 'tools' });
      svc.addSite({ name: 'store', x: cx, y: cy, z: cz + 2, purpose: 'materials' });
      toolChest = { x: cx, y: cy, z: cz, items: Object.fromEntries(T.validity.kitList([...spare, ...spare, 'cooked_beef 32'])) };
      for (const n of names) await S.must(`spawnpoint ${n} ${Math.floor(p.x)} ${Math.floor(p.y)} ${Math.floor(p.z)}`); }
    // the box before: names of every measured cell
    const before = new Map();
    reg = await T.region(svc, { x0, x1, z0, z1, y0: yLo, y1: top }, { bot: names[0] });
    for (let y = yLo; y <= top; y++) for (let x = x0; x <= x1; x++) for (let z = z0; z <= z1; z++) { const b = reg.at(x, y, z); if (b && !AIR(b.name)) before.set(`${x},${y},${z}`, b.name); }
    const measure = async () => {
        const r = await T.region(svc, { x0, x1, z0, z1, y0: yLo, y1: top }, { bot: names[0] });
        const perLayer = {}, dug = {}; let left = 0, fluid = 0;
        for (let y = yLo; y <= top; y++) { let n = 0; for (let x = x0; x <= x1; x++) for (let z = z0; z <= z1; z++) { const b = r.at(x, y, z); if (b && !AIR(b.name)) { n++; if (/water|lava/.test(b.name)) fluid++; } } perLayer[y] = n; left += n; }
        for (const [k, nm] of before) { const [x, y, z] = k.split(',').map(Number); const b = r.at(x, y, z); if (b && AIR(b.name)) dug[nm] = (dug[nm] || 0) + 1; }   // an unloaded cell (null) is unknown, not dug
        let clearTo = top + 1; for (let y = top; y >= yLo; y--) { if (perLayer[y] === 0) clearTo = y; else break; }
        // a layer counts as clear with at most 1 % of its cells left (fluids the pit seals, fixtures): the bar's 'full layer'
        let nearTo = top + 1; for (let y = top; y >= yLo; y--) { if (perLayer[y] <= W * W / 100) nearTo = y; else break; }
        const nd = Object.values(dug).reduce((a, b) => a + b, 0);
        return { left, fluid, clearTo, nearTo, underGround: gMed - nearTo + 1, dug: nd, dugKinds: Object.fromEntries(Object.entries(dug).sort((a, b) => b[1] - a[1]).slice(0, 14)), layers: Object.fromEntries(Object.entries(perLayer).filter(([y]) => Number(y) >= gMin - 6 && Number(y) <= gMax + 1)) };
    };
    await T.say(S, `pit_f: ${NB} bots dig ${JSON.stringify(box)}`);
    await V.start({ bots: Object.fromEntries(names.map((n, i) => [n, { at: { x: x0 - 3, z: z0 + 8 + 4 * i }, tol: 8, kit: T.kitOf({ blocks: Number(process.env.BLOCKS || 0), best: true }) }])), chests: [toolChest], toolChests: [toolChest] });
    const t0 = T.clock.now();
    const pit = await svc.createPit({ box, bots: names, start: true, plants: true, ...(process.env.METHOD ? { method: process.env.METHOD } : {}) });
    let state = 'timeout', lastM = 0, m = null;
    for (const limit = T.budget(() => (svc.bots.get(names[0]) || {}).bot, LIMIT_MIN); !limit.over();) {
        const j = svc.jobs.get(pit.id); if (!j || j.state === 'finished' || j.state === 'cancelled') { state = j ? j.state : 'gone'; break; }
        if (T.clock.now() - lastM >= 120000) {
            lastM = T.clock.now();
            try { m = await measure(); } catch (e) { console.log(`[pit_f] measure: ${e.message}`); }
            const pg = svc._jobView(j).progress || {};
            if (m) console.log(`[pit_f] ${Math.round((T.clock.now() - t0) / 60000)} game min: dug ${m.dug} left ${m.left} clear to y ${m.clearTo} (99 % to ${m.nearTo}, ${m.underGround} under the median ground) progress ${JSON.stringify(pg).slice(0, 300)} kinds ${JSON.stringify(m.dugKinds)}`);
        }
        await T.clock.sleep(3000);
    }
    const min = (T.clock.now() - t0) / 60000;
    if (state === 'timeout' && svc.pauseJob) try { svc.pauseJob(pit.id); } catch (_) { /* best effort */ }
    await V.end();
    await T.clock.sleep(3000);
    m = await measure();
    let det = null; try { det = await svc.jobDetail(pit.id); } catch (_) { /* informational */ }
    console.log(`[pit_f] end ${min.toFixed(1)} game min: ${JSON.stringify({ ...m, layers: undefined })}`);
    console.log(`[pit_f] layers ${JSON.stringify(m.layers)}`);
    if (det) console.log(`[pit_f] detail ${JSON.stringify({ progress: det.progress, stuck: det.stuck, blocked: det.blocked, report: det.report }).slice(0, 4000)}`);
    const ok = m.underGround >= 3 && !V.ownDeath();
    rep.trial(names[0], ok, { box, ground: { min: gMin, median: gMed, max: gMax }, state, min: Math.round(min), perBotMin: Math.round(m.dug / Math.max(1e-9, min * NB) * 10) / 10, ...m });
    const k = rep.write({ seed });
    await svc.stop(); process.exit(k ? 0 : 1);
})().catch((e) => { console.error(e); process.exit(2); });
