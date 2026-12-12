'use strict';
// Helper chests (owner 2026-12-12): for capturing build and mining footage, the console places a chest with a blueprint's materials, a mining kit or a travel kit, tagged and labelled.
// Only where the world's "debug cheats" box is ticked AND the helper switch is on (both off by default, kept in <dataDir>/helper.json: per world, the same on both runtimes).
// Server commands only (RCON), no bot action: a part of WorkService and of RemoteWorkService (remote.js copies these methods). Closed validation of every parameter; the only text that goes
// into a command is the kit/blueprint item names (vanilla registry, minecraft-data), integers, and a label cut down to [A-Za-z0-9 _.:()/-].
const fs = require('fs');
const path = require('path');
const { Problem, need, int, BOT_NAME, MIN_Y, MAX_Y } = require('./common');
const SK = require('../operator/stock');
const KITS = require('../operator/kits');

const KINDS = Object.freeze(['materials', 'mining', 'travel', 'clear']);
const BODY_KEYS = new Set(['kind', 'placement', 'bot', 'x', 'y', 'z', 'bots']);
const DIM = 'minecraft:overworld';
const MAX_CHESTS = 150, RADIUS = 32, STEP = 4, MAX_SPOTS = 60, MAX_PLACED = 20;
const CONTAINERS = ['minecraft:chest', 'minecraft:trapped_chest', 'minecraft:barrel', '#minecraft:shulker_boxes'];
const isInt = Number.isInteger;
/** An entry of helper.json's `placed` list: only integers may later go into a command. */
const goodEntry = (e) => !!e && typeof e === 'object' && typeof e.key === 'string' && typeof e.kind === 'string' && Array.isArray(e.sites) && e.sites.every((n) => typeof n === 'string')
    && Array.isArray(e.chests) && e.chests.every((c) => c && isInt(c.x) && isInt(c.y) && isInt(c.z)) && !!e.rect && ['x0', 'x1', 'z0', 'z1'].every((k) => isInt(e.rect[k])) && isInt(e.y);
const sleep = (ms) => new Promise((r) => { const t = setTimeout(r, ms); if (t.unref) t.unref(); });
const clean = (r) => String(r).replace(/\x1b\[[0-9;]*m/g, '');
const passed = (r) => /Test passed/i.test(clean(r));
const bare = (id) => String(id).replace(/^minecraft:/, '');
const kindName = { materials: 'Materials', mining: 'Mining kit', travel: 'Travel kit', clear: 'Site cleared' };

/** The vanilla item registry (minecraft-data of the console's game version): the only source of item names that may go into a command. */
let MCDATA = null;
function itemTable() {
    if (!MCDATA) { try { MCDATA = require('minecraft-data')(process.env.WORK_MC_VERSION || '1.21.1'); } catch (_) { MCDATA = false; } }
    return MCDATA || null;
}

class HelperPart {
    // ---- the two switches ------------------------------------------------------------------------------------------------------------
    _helperCfg() {
        if (!this._hcfg) {
            let d = {}; try { d = JSON.parse(fs.readFileSync(path.join(this.o.dataDir, 'helper.json'), 'utf8')); } catch (_) { /* none yet: both off */ }
            this._hcfg = { cheats: d.cheats === true, enabled: d.cheats === true && d.enabled === true, placed: (Array.isArray(d.placed) ? d.placed : []).filter(goodEntry).slice(-MAX_PLACED), seq: Number.isInteger(d.seq) && d.seq > 0 ? d.seq : 0 };
        }
        return this._hcfg;
    }

    /** helper.json: the two switches and the memory of what the helper placed (`placed`, newest last). */
    _helperSave() {
        const c = this._helperCfg();
        fs.writeFileSync(path.join(this.o.dataDir, 'helper.json'), JSON.stringify({ cheats: c.cheats, enabled: c.enabled, placed: c.placed, seq: c.seq || 0 }), { mode: 0o600 });
    }

    /** { cheats, enabled, active, busy, last, kinds, rcon }: what the Helper page shows. */
    helperState() {
        const c = this._helperCfg();
        return { cheats: c.cheats, enabled: c.enabled, active: c.cheats && c.enabled, busy: !!this._helperBusy, last: this._helperLast || null, kinds: KINDS, rcon: !!this.o.rcon, limits: { chests: MAX_CHESTS, radius: RADIUS } };
    }

    /** { cheats?: bool, enabled?: bool }. Turning the cheats off turns the helper off with them; the helper cannot be turned on without them. */
    helperConfig(b) {
        need(b && typeof b === 'object' && !Array.isArray(b), 'a JSON object: { cheats, enabled }');
        for (const k of Object.keys(b)) need(k === 'cheats' || k === 'enabled', `unknown field ${String(k).slice(0, 20)}`);
        for (const k of ['cheats', 'enabled']) need(b[k] === undefined || typeof b[k] === 'boolean', `${k}: true or false`);
        const c = this._helperCfg(), next = { cheats: b.cheats === undefined ? c.cheats : b.cheats, enabled: b.enabled === undefined ? c.enabled : b.enabled, placed: c.placed, seq: c.seq || 0 };
        if (!next.cheats) next.enabled = false;
        need(!(b.enabled === true && !next.cheats), 'turn on "Debug cheats" for this world first', 409);
        this._hcfg = next;
        this._helperSave();
        this.note('info', `helper: debug cheats ${next.cheats ? 'ON' : 'off'}, helper chests ${next.enabled ? 'ON' : 'off'}`);
        return this.helperState();
    }

    // ---- the action ------------------------------------------------------------------------------------------------------------------
    /**
     * { kind: materials | mining | travel, placement?: a Syncmatica placement id (materials), bot?, x?, y?, z?, bots?: crew size for the tool count }.
     * Validates, then places in the background (the answer is { started, kind, chests }; the progress is in the log and `helperState().last`).
     */
    async helperPlace(b) {
        need(b && typeof b === 'object' && !Array.isArray(b), 'a JSON object: { kind, ... }');
        for (const k of Object.keys(b)) need(BODY_KEYS.has(k), `unknown field ${String(k).slice(0, 20)}`);
        need(KINDS.includes(b.kind), `kind: ${KINDS.join(', ')}`);
        const c = this._helperCfg();
        if (!c.cheats) { this.note('warn', `helper: ${b.kind} refused (debug cheats are off for this world)`); throw new Problem('Debug cheats are off for this world: tick "Debug cheats" on the Helper page first', 403); }
        if (!c.enabled) { this.note('warn', `helper: ${b.kind} refused (the helper switch is off)`); throw new Problem('The helper is switched off: turn on "Helper chests" on the Helper page first', 403); }
        need(this.o.rcon, 'the helper needs RCON (RCON_PASSWORD)', 503);
        need(!this._helperBusy, 'a helper action is still running', 409);
        if (b.bot !== undefined) need(typeof b.bot === 'string' && BOT_NAME.test(b.bot), 'bot: a bot name');
        const given = ['x', 'y', 'z'].filter((k) => b[k] !== undefined);
        if (given.length) { need(b.x !== undefined && b.z !== undefined, 'give x and z (y is optional)'); for (const k of given) int(b[k], k); need(b.y === undefined || (b.y >= MIN_Y && b.y <= MAX_Y), `y: ${MIN_Y}..${MAX_Y}`); }
        if (b.bots !== undefined) need(Number.isInteger(b.bots) && b.bots >= 1 && b.bots <= 64, 'bots: 1..64');
        this._helperBusy = true;
        try {
            if (b.kind === 'clear') {                                            // the blueprint's box emptied (owner 2026-12-13: a site in natural terrain; the bots' own clearing fails there)
                const plan = await this._helperClearPlan(b);
                this._helperLast = { at: Date.now(), kind: 'clear', state: 'running', label: plan.title, chests: 0 };
                this.note('info', `helper: clearing the site of ${plan.title}: ${plan.box.x1 - plan.box.x0 + 1} x ${plan.box.y1 - plan.box.y0 + 1} x ${plan.box.z1 - plan.box.z0 + 1} at ${plan.box.x0} ${plan.box.y0} ${plan.box.z0}`);
                this._helperClearRun(plan).catch((e) => this._helperEnd(plan, { ok: false, error: e.message }));
                return { started: true, kind: 'clear', chests: 0, stacks: 0, skipped: [], box: plan.box };
            }
            const plan = await this._helperPlan(b);
            this._helperLast = { at: Date.now(), kind: b.kind, state: 'running', label: plan.title, chests: plan.nCh };
            this.note('info', `helper: placing ${plan.title}: ${plan.nCh} chest${plan.nCh > 1 ? 's' : ''}, ${plan.stacks} stacks near ${plan.anchor.x} ${plan.anchor.z}`);
            this._helperRun(plan).catch((e) => this._helperEnd(plan, { ok: false, error: e.message }));
            return { started: true, kind: b.kind, chests: plan.nCh, stacks: plan.stacks, skipped: plan.skipped };
        } catch (e) { this._helperBusy = false; if (!(e instanceof Problem)) throw e; this.note('warn', `helper: ${b.kind} refused: ${e.message}`); throw e; }
    }

    _helperEnd(plan, r) {
        this._helperBusy = false;
        this._helperLast = { at: Date.now(), kind: plan.kind, state: r.ok ? 'done' : 'failed', label: plan.title, ...r };
        this.note(r.ok ? 'info' : 'warn', r.ok ? `helper: ${plan.title} placed: ${r.sites.join(', ')} at ${r.pos.x} ${r.pos.y} ${r.pos.z}${r.untagged ? ` (${r.untagged} not tagged: ${r.why})` : ''}${r.replaced ? ` (replaced: ${r.replaced})` : ''}` : `helper: ${plan.title} failed: ${r.error}`);
    }

    /** Everything decided before the first command: the items, the packing, the anchor, the box to keep clear of. */
    /** kind `clear`: the box of a shared placement (its preview's origin and size), in the Overworld. */
    async _helperClearPlan(b) {
        need(typeof b.placement === 'string' && b.placement.length > 0 && b.placement.length <= 120, 'placement: a shared placement of the Litematica page');
        let list = []; try { list = await this.syncPlacements(b.bot || null); } catch (e) { throw new Problem(`the placements cannot be read: ${e.message}`, e.status || 503); }
        const p = (Array.isArray(list) ? list : []).find((q) => q && q.id === b.placement);
        need(p, 'no such placement in the list of the Litematica page', 404);
        const pv = await this.litematicPreview({ placement: p.id }), o = pv && pv.origin, sz = pv && pv.size;
        need(o && Array.isArray(sz) && sz.length === 3 && [o.x, o.y, o.z, ...sz].every(Number.isInteger), 'the placement has no box', 409);
        need(!pv.dim || pv.dim === 'overworld', 'the helper works in the Overworld only', 409);
        need(sz[0] >= 1 && sz[1] >= 1 && sz[2] >= 1 && sz[0] <= 512 && sz[2] <= 512 && sz[1] <= 384, 'the placement is too large to clear (512 x 384 x 512 at most)', 409);
        const box = { x0: o.x, y0: Math.max(MIN_Y, o.y), z0: o.z, x1: o.x + sz[0] - 1, y1: Math.min(MAX_Y, o.y + sz[1] - 1), z1: o.z + sz[2] - 1 };
        return { kind: 'clear', key: `clear:${p.id}`, title: String(p.name || p.fileName || 'blueprint'), nCh: 0, stacks: 0, skipped: [], box };
    }

    /** Every cell of the box becomes air: slabs of 32 x 32 x 32 (the fill limit), the box's chunks force-loaded for the time of the work. */
    async _helperClearRun(plan) {
        const R = (c) => this._hrcon(c), B = plan.box, added = [];
        const cx0 = Math.floor(B.x0 / 16), cx1 = Math.floor(B.x1 / 16), cz0 = Math.floor(B.z0 / 16), cz1 = Math.floor(B.z1 / 16);
        let filled = 0, failed = 0;
        try {
            for (let cx = cx0; cx <= cx1; cx += 16) for (let cz = cz0; cz <= cz1; cz += 16) {            // at most 256 chunks per forceload
                const a = [cx * 16, cz * 16, Math.min(cx1, cx + 15) * 16 + 15, Math.min(cz1, cz + 15) * 16 + 15];
                await R(`forceload add ${a[0]} ${a[1]} ${a[2]} ${a[3]}`); added.push(a);
            }
            for (let i = 0; i < 40 && !passed(await R(`execute if loaded ${B.x1} ${B.y0} ${B.z1}`)); i++) await sleep(500);
            await sleep(2000);
            for (let y = B.y1; y >= B.y0; y -= 32) for (let x = B.x0; x <= B.x1; x += 32) for (let z = B.z0; z <= B.z1; z += 32) {     // top down: nothing falls into a cleared slab
                const o = clean(await R(`fill ${x} ${Math.max(B.y0, y - 31)} ${z} ${Math.min(B.x1, x + 31)} ${y} ${Math.min(B.z1, z + 31)} minecraft:air`));
                const m = /filled (\d+)/i.exec(o); if (m) filled += Number(m[1]); else if (!/No blocks were filled/i.test(o)) failed++;
            }
            await R(`kill @e[type=minecraft:item,x=${B.x0},y=${B.y0},z=${B.z0},dx=${B.x1 - B.x0},dy=${B.y1 - B.y0},dz=${B.z1 - B.z0}]`).catch(() => {});
            this._helperEnd(plan, { ok: failed === 0, sites: [], pos: { x: B.x0, y: B.y0, z: B.z0 }, chests: 0, stacks: 0, cleared: filled, ...(failed ? { error: `${failed} fill commands were refused (chunks not loaded?)` } : {}), skipped: [] });
        } finally {
            for (const a of added) { try { await R(`forceload remove ${a[0]} ${a[1]} ${a[2]} ${a[3]}`); } catch (_) { /* released at the next restart */ } }
        }
    }

    async _helperPlan(b) {
        const stack = (it) => { const t = itemTable(); const d = t && t.itemsByName[it]; return (d && d.stackSize) || SK.STACK(it); };
        let items = new Map(), skipped = [], title, avoid = null, near = null, prio = [], stacks, yHint = null;
        if (b.kind === 'materials') {
            need(typeof b.placement === 'string' && b.placement.length > 0 && b.placement.length <= 120, 'placement: a shared placement of the Litematica page');
            let list = []; try { list = await this.syncPlacements(b.bot || null); } catch (e) { throw new Problem(`the placements cannot be read: ${e.message}`, e.status || 503); }
            const p = (Array.isArray(list) ? list : []).find((q) => q && q.id === b.placement);
            need(p, 'no such placement in the list of the Litematica page', 404);
            const pv = await this.litematicPreview({ placement: p.id });
            need(pv && pv.materials && Object.keys(pv.materials).length, 'the placement has no materials', 409);
            need(!pv.dim || pv.dim === 'overworld', `the placement is in the ${String(pv.dim).slice(0, 20)}: the helper places chests in the Overworld only`, 409);
            for (const [k, n] of Object.entries(pv.materials)) {
                const it = bare(k), t = itemTable();
                if (!(/^[a-z0-9_]{1,64}$/.test(it) && t && t.itemsByName[it] && Number.isFinite(n) && n > 0)) { skipped.push(String(k).slice(0, 40)); continue; }       // not in the vanilla registry: never into a command
                items.set(it, Math.ceil(n * 1.05));
            }
            need(items.size, 'none of the placement\'s materials is in the item registry', 409);
            // the temporary block (the first the operator's list / the defaults offer that the blueprint does not use), tools by the work, beds: as the harness stocks a build (build_t.js)
            const SUP = require('../../build/supply'), own = String(this.settings.tempBlock || '').split(',').map((x) => x.trim().replace(/^minecraft:/, '')).filter((x) => /^[a-z0-9_]{1,40}$/.test(x)), only = own.length ? own : require('../bot/tempblocks').only();
            const tmp = (only.length ? only : SUP.TEMPS).find((n) => !items.has(n) && itemTable() && itemTable().itemsByName[n]) || 'dirt';
            const rest = [...items]; items = new Map([[tmp, 64 * 96], ...rest]);
            const crew = b.bots || Math.max(1, Math.min(64, [...this.bots.values()].filter((r) => r.state === 'online').length || 4)), sz = pv.size || [16, 16, 16], vol = sz[0] * sz[1] * sz[2];
            for (const [tool, n] of [['diamond_pickaxe', crew * 3 + Math.ceil(vol / 1500)], ['diamond_shovel', crew * 2 + Math.ceil(vol / 8000)], ['diamond_axe', crew * 3]]) items.set(tool, n);
            items.set('red_bed', 4);
            prio = [tmp, 'diamond_pickaxe', 'diamond_shovel', 'diamond_axe', 'red_bed'];
            const o = pv.origin; if (o && Number.isInteger(o.y)) yHint = o.y; if (o && sz) { avoid = { x0: o.x - 4, x1: o.x + sz[0] + 3, z0: o.z - 4, z1: o.z + sz[2] + 3 }; near = { x: o.x - 8, z: o.z + Math.floor(sz[2] / 2) }; }
            title = String(p.name || p.fileName || 'blueprint');
        } else {
            for (const [k, n] of KITS.kitItems(b.kind)) { const t = itemTable(); need(t && t.itemsByName[k], `item ${k} is not in the registry`, 503); items.set(k, n); }
            title = kindName[b.kind];
        }
        const packed = SK.pack(items, { prio, perChest: 45, stack });
        let chestSlots = packed.chestSlots; stacks = packed.stacks;
        if (b.kind !== 'materials') {                                         // a kit: loose stacks in ONE single chest (27 slots), no shulker boxes
            const all = []; for (const [k, n] of items) all.push(...SK.stackList(k, n, stack).map((s) => ({ it: s.it, loose: s })));
            need(all.length <= 27, 'the kit does not fit one chest', 500); chestSlots = [all];
        }
        const nCh = chestSlots.length; need(nCh <= MAX_CHESTS, `this blueprint needs ${nCh} double chests (the helper places at most ${MAX_CHESTS}): choose a smaller placement`, 409);
        // where: the named bot, else x z, else the placement's site, else the first bot online
        let anchor = null, y0 = b.y === undefined ? null : b.y;
        if (b.x !== undefined) anchor = { x: b.x, z: b.z };
        else {
            const online = (r) => r.state === 'online' && r.bot && r.bot.entity && r.bot.entity.position;
            const rec = b.bot ? this.bots.get(b.bot) : null;
            if (b.bot) need(rec && online(rec), `bot ${b.bot} is not online`, 409);
            const r = rec || (near ? null : [...this.bots.values()].find(online));
            if (r) { const dim = String((r.bot.game && r.bot.game.dimension) || 'overworld'); need(/overworld/.test(dim), 'the helper places chests in the Overworld only', 409); const p = r.bot.entity.position; anchor = { x: Math.floor(p.x) + 3, z: Math.floor(p.z) }; y0 = Math.floor(p.y); }
            else if (near) anchor = near;
        }
        need(anchor, 'give x and z (or choose a bot that is online)');
        int(anchor.x, 'x'); int(anchor.z, 'z');
        return { kind: b.kind, key: b.kind === 'materials' ? b.placement : b.kind, title, items, chestSlots, nCh, stacks, boxes: packed.boxes.length, anchor, y0, yHint, avoid, skipped, packed };
    }

    // ---- placing ---------------------------------------------------------------------------------------------------------------------
    _hrcon(cmd) {
        if (!this._rconTail) this._rconTail = Promise.resolve();
        const c = String(cmd), full = /^execute /.test(c) ? c.replace(/^execute /, `execute in ${DIM} `) : `execute in ${DIM} run ${c}`;
        return require('./operator').OperatorPart.prototype.rcon.call(this, full);
    }

    async _helperRun(plan) {
        const R = (c) => this._hrcon(c), test = async (x, y, z, what) => passed(await R(`execute if block ${x} ${y} ${z} ${what}`));
        const lay0 = SK.layout(plan.nCh, { x: 0, y: 0, z: 0 }, 's'), fw = lay0.rect.x1 - lay0.rect.x0 + 1, fd = lay0.rect.z1 - lay0.rect.z0 + 1;
        // the chunks of the search area: those not loaded and not force-loaded by anyone are force-loaded for the time of the work and released after
        const added = [];
        const load = async (xa, xb, za, zb) => {                             // force-load the chunks of a box that are not loaded (released in the finally below)
            const n0 = added.length;
            for (let cx = Math.floor(xa / 16); cx <= Math.floor(xb / 16); cx++) for (let cz = Math.floor(za / 16); cz <= Math.floor(zb / 16); cz++) {
                if (added.some((a) => a[0] === cx * 16 + 8 && a[1] === cz * 16 + 8) || passed(await R(`execute if loaded ${cx * 16 + 8} 64 ${cz * 16 + 8}`))) continue;
                await R(`forceload add ${cx * 16 + 8} ${cz * 16 + 8}`); added.push([cx * 16 + 8, cz * 16 + 8]);
            }
            for (let i = 0; i < 20 && added.length > n0 && !passed(await R(`execute if loaded ${added[added.length - 1][0]} 64 ${added[added.length - 1][1]}`)); i++) await sleep(500);
            if (added.length > n0) await sleep(1500);
        };
        try {
            await load(plan.anchor.x - RADIUS - 2, plan.anchor.x + RADIUS + fw + 2, plan.anchor.z - RADIUS - 2, plan.anchor.z + RADIUS + fd + 2);
            const replaced = await this._helperReplace(plan, R, test, load);
            let spot = await this._helperFind(plan, lay0, fw, fd, R, test);
            if (!spot) spot = await this._helperFlatten(plan, lay0, fw, fd, R, test);              // debug cheats are on (the helper runs only then): make the ground instead of giving up
            need(spot, `no free flat ground for ${plan.nCh} chest${plan.nCh > 1 ? 's' : ''} within ${RADIUS} blocks of ${plan.anchor.x} ${plan.anchor.z} (give x, y, z of a clear spot)`);
            const lay = SK.layout(plan.nCh, { x: spot.x, y: spot.y, z: spot.z }, 's'), r = lay.rect;
            // nothing is cleared: the spot was checked (solid floor, the chests' cells free: a plant or a leaf is replaced by the chest itself), the aisles are the terrain as it is
            const mats = plan.kind === 'materials';                           // a kit is ONE single chest, the materials double chests
            for (const c of mats ? SK.chestCommands(lay.chests) : lay.chests.map((ch) => `setblock ${ch.x} ${ch.y} ${ch.z} minecraft:chest[facing=north,type=single] replace`)) await R(c);
            for (const c of SK.slotCommands(lay.chests, plan.chestSlots, { x: spot.x, y: spot.y + 1, z: spot.z })) await R(c);
            // the label the game shows: the chest's custom name, both halves (not fatal: the tag below carries the label too)
            // a site name is never used twice: the bot host removes a site asynchronously, and a new site under the old name kept the OLD cell there (2026-12-13: the job read chests two blocks
            // above the real ones and waited for ever at "the supply read"). The numbering goes on from the highest number ever given (helper.json `seq`).
            if (replaced) await sleep(2500);
            const hc = this._helperCfg(), sites = [], names = new Set(this.sites.list().map((s) => s.name)); let untagged = 0, why = '', n = Number.isInteger(hc.seq) && hc.seq > 0 ? hc.seq : 0;
            for (const nm of names) { const m = /^h[mkt](\d+)$/.exec(nm); if (m) n = Math.max(n, Number(m[1])); }
            for (const [i, ch] of lay.chests.entries()) {
                const label = this._helperLabel(plan, i);
                for (const x of mats ? [ch.x, ch.x + 1] : [ch.x]) { try { await R(`data merge block ${x} ${ch.y} ${ch.z} {CustomName:'{"text":"${label}"}'}`); } catch (_) { /* the name is cosmetic */ } }
                let name; do { n++; name = `h${mats ? 'm' : plan.kind === 'mining' ? 'k' : 't'}${n}`; } while (names.has(name)); names.add(name);
                await sleep(i === 0 ? 1500 : 0);                                     // the bots' view of the new chest (addSite refuses a cell a bot still sees as air)
                const rec = { name, x: ch.x, y: ch.y, z: ch.z, purpose: mats ? 'materials' : 'free', label };
                let ok = false; for (let t = 0; t < 3 && !ok; t++) { try { this.addSite(rec); ok = true; } catch (e) { why = why || e.message; await sleep(1500); } }
                if (ok) sites.push(name); else untagged++;
            }
            const c = this._helperCfg();                                     // remember what was placed: the next run for the same key replaces it
            c.placed = c.placed.filter((e) => e.key !== plan.key);
            c.placed.push({ kind: plan.kind, key: plan.key, sites: [...sites], chests: lay.chests.map((ch) => ({ x: ch.x, y: ch.y, z: ch.z, double: mats })), rect: { x0: r.x0, x1: r.x1, z0: r.z0, z1: r.z1 }, y: spot.y, at: Date.now() });
            c.placed = c.placed.slice(-MAX_PLACED); c.seq = n;
            try { this._helperSave(); } catch (e) { this.note('warn', `helper: the memory of the placed chests was not saved: ${e.message}`); }
            this._helperEnd(plan, { ok: true, sites, untagged, ...(why ? { why } : {}), ...(replaced ? { replaced } : {}), pos: { x: spot.x, y: spot.y, z: spot.z }, chests: plan.nCh, stacks: plan.stacks, skipped: plan.skipped });
        } finally {
            for (const [x, z] of added) { try { await R(`forceload remove ${x} ${z}`); } catch (_) { /* released at the next restart */ } }
        }
    }

    /** The earlier chests of the same key are removed (sites, chests, spilled items); a first materials run after this memory existed has none: the stale sites of earlier runs with this run's label go instead. Returns the number removed. */
    async _helperReplace(plan, R, test, load) {
        const c = this._helperCfg(), old = c.placed.find((e) => e.key === plan.key);
        const dropSite = (name) => { try { this.removeSite(name); return true; } catch (_) { return false; } };
        if (old) {
            const r = old.rect;
            await load(r.x0 - 1, r.x1 + 1, r.z0 - 1, r.z1 + 1);
            let nSites = 0, nCh = 0;
            for (const name of old.sites) if (dropSite(name)) nSites++;
            for (const ch of old.chests) {
                for (const x of ch.double ? [ch.x, ch.x + 1] : [ch.x]) await R(`setblock ${x} ${ch.y} ${ch.z} minecraft:air replace`);
                nCh++;
            }
            await R(`kill @e[type=minecraft:item,x=${r.x0 - 1},y=${old.y - 2},z=${r.z0 - 1},dx=${r.x1 - r.x0 + 2},dy=6,dz=${r.z1 - r.z0 + 2}]`);
            c.placed = c.placed.filter((e) => e !== old);
            try { this._helperSave(); } catch (_) { /* kept in memory */ }
            this.note('info', `helper: removed the earlier chests of ${plan.title} (${nCh} chests, ${nSites} sites)`);
            return nCh;
        }
        if (plan.kind !== 'materials') return 0;
        const heads = new Set(), strip = (l) => l.replace(/ \(\d+\/\d+\)$/, '');
        for (let n = 1; n <= MAX_CHESTS; n++) for (let i = 0; i < n; i++) heads.add(strip(this._helperLabel({ kind: plan.kind, title: plan.title, nCh: n }, i)));
        const stale = this.sites.list().filter((s) => /^h[mkt]\d+$/.test(s.name) && s.purpose === 'materials' && typeof s.label === 'string' && s.label.startsWith('Materials: ') && heads.has(strip(s.label)));
        let gone = 0;
        for (const s of stale) {
            if (![s.x, s.y, s.z].every(isInt)) continue;
            if (!dropSite(s.name)) continue;
            gone++;
            await load(s.x, s.x + 1, s.z, s.z);
            for (const x of [s.x, s.x + 1]) { if (await test(x, s.y, s.z, 'minecraft:chest')) await R(`setblock ${x} ${s.y} ${s.z} minecraft:air replace`); }
        }
        if (gone) this.note('info', `helper: removed ${gone} stale chest site${gone > 1 ? 's' : ''} of an earlier run of ${plan.title}`);
        return gone;
    }

    /** True when the footprint (a rect, grown by `margin`) touches the rect of a remembered helper placement (another key: the same key was removed first). */
    _helperClash(r, margin) {
        return this._helperCfg().placed.some((e) => r.x0 - margin <= e.rect.x1 && r.x1 + margin >= e.rect.x0 && r.z0 - margin <= e.rect.z1 && r.z1 + margin >= e.rect.z0);
    }

    /** The ground height as _helperSurface gives it, but never a container: while the block under it is a chest, barrel or shulker box the ground is read one lower. */
    async _helperGround(R, test, x, z, y0) {
        let y = await this._helperSurface(R, test, x, z, y0);
        for (let i = 0; y !== null && i < 8; i++) {
            let box = false; for (const w of CONTAINERS) if (await test(x, y - 1, z, w)) { box = true; break; }
            if (!box) break;
            y--;
        }
        return y;
    }

    /** The label of chest i: "Materials: <blueprint> (1/3)", "Mining kit", "Travel kit"; the name cut down to a safe alphabet and the whole to 40 characters. */
    _helperLabel(plan, i) {
        if (plan.kind !== 'materials') return kindName[plan.kind];
        const tail = ` (${i + 1}/${plan.nCh})`, head = 'Materials: ', room = 40 - head.length - tail.length;
        const nm = plan.title.replace(/[^A-Za-z0-9 _.-]/g, '').trim().slice(0, Math.max(0, room)).trim();
        return `${head}${nm}${tail}`.replace(/ +/g, ' ');
    }

    /** The ground height at x z: a scan down from y0 when the level is known (the bot's, or the given y: a pit's floor, not the surface above it), else the world's own heightmap through a marker. null: unknown. */
    async _helperSurface(R, test, x, z, y0) {
        if (y0 !== null) {
            for (let y = y0 + 3; y > Math.max(MIN_Y + 1, y0 - 40); y--) if (await test(x, y, z, '#minecraft:replaceable') && !(await test(x, y - 1, z, '#minecraft:replaceable'))) return y;
            return null;
        }
        const tag = 'aipbot_helper';
        try {
            const o = clean(await R(`execute positioned ${x} ${MAX_Y} ${z} positioned over motion_blocking_no_leaves run summon minecraft:marker ~ ~ ~ {Tags:["${tag}"]}`));
            if (!/Failed|Unknown|Incorrect|Expected|Invalid|not loaded/i.test(o)) {
                const m = /\[(-?[\d.]+)d, (-?[\d.]+)d, (-?[\d.]+)d\]/.exec(clean(await R(`data get entity @e[type=minecraft:marker,tag=${tag},limit=1] Pos`)));
                if (m) return Math.floor(Number(m[2]));
            }
        } catch (_) { /* no marker */ } finally { try { await R(`kill @e[type=minecraft:marker,tag=${tag}]`); } catch (_) { /* none */ } }
        return null;
    }

    /** The first spot (a ring search round the anchor) with ground flat under the whole block, nothing solid in the chests' cells, and clear of the blueprint's box: { x, y, z } or null. */
    /** No free flat spot (owner 2026-12-13: "fix it so the placement spot can be forcibly flattened"): the footprint at the anchor, moved west of the blueprint's box if it would
     *  reach into it, is floored with smooth stone one below the chests and cleared four high, one block of margin all round. null when the ground height is unknown. */
    async _helperFlatten(plan, lay0, fw, fd, R, test) {
        let x = plan.anchor.x, z = plan.anchor.z; const a = plan.avoid;
        if (a && x + lay0.rect.x1 + 1 >= a.x0 && x + lay0.rect.x0 - 1 <= a.x1 && z + lay0.rect.z1 + 1 >= a.z0 && z + lay0.rect.z0 - 1 <= a.z1) x = a.x0 - 2 - lay0.rect.x1;
        const rectAt = (px, pz) => ({ x0: px + lay0.rect.x0 - 1, x1: px + lay0.rect.x1 + 1, z0: pz + lay0.rect.z0 - 1, z1: pz + lay0.rect.z1 + 1 });
        const inAvoid = (q) => !!a && q.x1 >= a.x0 && q.x0 <= a.x1 && q.z1 >= a.z0 && q.z0 <= a.z1;
        let tries = 0; while (tries < 6 && (this._helperClash(rectAt(x, z), 0) || (tries > 0 && inAvoid(rectAt(x, z))))) { x -= fw + 2; tries++; }     // never over another helper block: shift west, up to 6 times
        if (this._helperClash(rectAt(x, z), 0)) return null;
        // the ground is read at the footprint's corner (never a container: a chest's top is not ground)
        let y = await this._helperGround(R, test, x + lay0.rect.x0, z + lay0.rect.z0, plan.y0); if (y === null) y = plan.y0; if (y === null) y = plan.yHint;     // unknown ground: the given y, else the blueprint's own lowest layer
        if (y === null || y <= MIN_Y + 2 || y >= MAX_Y - 6) return null;
        const r = rectAt(x, z);
        for (let xa = r.x0; xa <= r.x1; xa += 32) {                          // slabs of at most 32 x 4 x fd cells: under the fill limit of 32768
            const xb = Math.min(r.x1, xa + 31);
            await R(`fill ${xa} ${y - 1} ${r.z0} ${xb} ${y - 1} ${r.z1} minecraft:smooth_stone`);
            await R(`fill ${xa} ${y} ${r.z0} ${xb} ${y + 3} ${r.z1} minecraft:air`);
        }
        this.note('info', `helper: flattened ${r.x1 - r.x0 + 1} x ${r.z1 - r.z0 + 1} at ${x} ${y} ${z} (no free flat ground nearby)`);
        return { x, y, z };
    }

    async _helperFind(plan, lay0, fw, fd, R, test) {
        const spots = [[0, 0]]; for (let r = STEP; r <= RADIUS; r += STEP) for (let d = -r; d <= r; d += STEP) spots.push([d, -r], [d, r], ...(Math.abs(d) === r ? [] : [[-r, d], [r, d]]));
        const hit = (x0, z0) => plan.avoid && x0 - 1 <= plan.avoid.x1 && x0 + fw + 1 >= plan.avoid.x0 && z0 - 1 <= plan.avoid.z1 && z0 + fd + 1 >= plan.avoid.z0;
        let tried = 0;
        for (const [dx, dz] of spots) {
            const x0 = plan.anchor.x + dx, z0 = plan.anchor.z + dz;
            if (hit(x0, z0)) continue;
            const lay = SK.layout(plan.nCh, { x: x0, y: 0, z: z0 }, 's'), r = lay.rect;
            if (this._helperClash(r, 1)) continue;                                      // never on or over another helper block
            if (++tried > MAX_SPOTS) break;
            const pts = [[r.x0, r.z0], [r.x1, r.z0], [r.x0, r.z1], [r.x1, r.z1], [Math.floor((r.x0 + r.x1) / 2), Math.floor((r.z0 + r.z1) / 2)]];
            let y = null, ok = true;
            for (const [px, pz] of pts) { const h = await this._helperSurface(R, test, px, pz, plan.y0); if (h === null || (y !== null && h !== y)) { ok = false; break; } y = h; }
            if (!ok || y === null || y <= MIN_Y + 1 || y > MAX_Y - 5) continue;
            for (const ch of lay.chests) {                                               // both halves: solid ground that is no tree and no water, two free cells over it
                for (const x of [ch.x, ch.x + 1]) {
                    if (await test(x, y - 1, ch.z, '#minecraft:replaceable') || await test(x, y - 1, ch.z, '#minecraft:logs') || await test(x, y - 1, ch.z, '#minecraft:leaves')) { ok = false; break; }
                    for (const dy of [0, 1]) if (!(passed(await R(`execute if block ${x} ${y + dy} ${ch.z} #minecraft:replaceable unless block ${x} ${y + dy} ${ch.z} minecraft:water unless block ${x} ${y + dy} ${ch.z} minecraft:lava`)) || await test(x, y + dy, ch.z, '#minecraft:leaves'))) { ok = false; break; }
                    if (!ok) break;
                }
                if (!ok) break;
            }
            if (ok) return { x: x0, y, z: z0 };
        }
        return null;
    }
}

module.exports = { HelperPart };
