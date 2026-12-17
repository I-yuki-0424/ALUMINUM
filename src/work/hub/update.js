'use strict';
// The Update page's data and its two buttons (docs/implemented/OPS-GATE-DEPLOY-v1.md section 6). The hub has no docker, git or shell: it reads one summary the host wrote (WORK_OPS_DIR/summary.json, mounted
// read-only) and writes one small request file (WORK_REQUESTS_DIR/check.json or update.json), which scripts/ops/update-request.sh on the host takes away, checks again and answers in the summary.
//   GET  /api/update                  {summary, request (written, not yet taken), page (a hash of the page's own files: the page reloads when it changes), now}
//   POST /api/update/check            have the newest waiting change checked now
//   POST /api/update/run {service}    install the newest checked version: creative | survival | hub | all
// Nothing is remembered here that the page depends on: an update of the hub restarts this process. X-Work, Origin, Host and Access are checked by server.js before this is called.
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { Problem } = require('../service');
const { readBody } = require('../web/http');

const SERVICES = ['creative', 'survival', 'hub', 'all'], KINDS = ['check', 'update'];
const MAX_REQUEST = 1024, MAX_SUMMARY = 512 * 1024, EXPIRES_S = 600, GAP_S = 30;

/** A regular file of at most `max` bytes as JSON, never through a link; null otherwise. */
function readJson(file, max) {
    let fd = null;
    try {
        fd = fs.openSync(file, fs.constants.O_RDONLY | fs.constants.O_NOFOLLOW | fs.constants.O_NONBLOCK);
        const st = fs.fstatSync(fd); if (!st.isFile() || st.size > max) return null;
        const v = JSON.parse(fs.readFileSync(fd, 'utf8')); return v && typeof v === 'object' && !Array.isArray(v) ? v : null;
    } catch (_) { return null; } finally { if (fd !== null) fs.closeSync(fd); }
}

/** The body of a request against the closed list: {kind, service?}; a Problem for anything else. */
function requestOf(p, type, buf) {
    if (buf.length > MAX_REQUEST) throw new Problem('request too large', 413);
    let body = {};
    if (buf.length) {
        if (String(type || '').split(';')[0].trim().toLowerCase() !== 'application/json') throw new Problem('content-type must be application/json', 415);
        try { body = JSON.parse(buf.toString('utf8')); } catch (_) { throw new Problem('invalid JSON'); }
        if (!body || typeof body !== 'object' || Array.isArray(body)) throw new Problem('invalid JSON');
    }
    const keys = Object.keys(body);
    if (p === '/api/update/check') { if (keys.length) throw new Problem('check takes no argument'); return { kind: 'check' }; }
    if (p === '/api/update/run') { if (keys.length !== 1 || !SERVICES.includes(body.service)) throw new Problem(`service must be one of ${SERVICES.join(', ')}`); return { kind: 'update', service: body.service }; }
    throw new Problem('not found', 404);
}

/** A hash of the page's files: another value = the open page is an old one. */
function pageHash(dir) {
    const h = crypto.createHash('sha256');
    for (const f of fs.readdirSync(dir).filter((n) => /\.(js|css|html)$/.test(n)).sort()) h.update(f).update('\0').update(fs.readFileSync(path.join(dir, f)));
    return h.digest('hex').slice(0, 16);
}

function createUpdate({ requestsDir = null, opsDir = null, pageDir, now = Date.now, log = console.log }) {
    const page = pageHash(pageDir), sec = () => Math.floor(now() / 1000);
    let lastWrite = -1e9;
    /** The request that lies there for the host, if any: {kind, service, at, id}. */
    function pending() {
        if (!requestsDir) return null;
        for (const kind of KINDS) {
            let st; try { st = fs.lstatSync(path.join(requestsDir, `${kind}.json`)); } catch (_) { continue; }
            const r = st.isFile() ? readJson(path.join(requestsDir, `${kind}.json`), MAX_REQUEST) : null, at = r && Number.isFinite(r.at) ? r.at : Math.floor(st.mtimeMs / 1000);
            return { kind, service: r && SERVICES.includes(r.service) ? r.service : null, id: r && /^[0-9a-f]{16}$/.test(r.id) ? r.id : null, at };
        }
        return null;
    }
    const summary = () => { const s = opsDir ? readJson(path.join(opsDir, 'summary.json'), MAX_SUMMARY) : null; return s && s.v === 1 ? s : null; };

    function write(req, user) {
        if (!requestsDir || !fs.existsSync(requestsDir)) throw new Problem('updates from this page are not set up on the host', 503);
        const t = sec(), p = pending(), s = summary();
        if (p && t - p.at <= EXPIRES_S) throw new Problem(`one request at a time: ${p.kind}${p.service ? ` ${p.service}` : ''} is still waiting for the host`, 409);
        if (s && s.request && s.request.state === 'running') throw new Problem(`one request at a time: ${s.request.kind}${s.request.service ? ` ${s.request.service}` : ''} is being done`, 409);
        const last = Math.max(lastWrite, s && s.request && Number(s.request.picked) || 0);
        if (t - last < GAP_S) throw new Problem(`at most one request in ${GAP_S} s: try again in ${GAP_S - (t - last)} s`, 429);
        const id = crypto.randomBytes(8).toString('hex'), file = path.join(requestsDir, `${req.kind}.json`), tmp = path.join(requestsDir, `.${req.kind}.tmp`);
        const who = user && /^[A-Za-z0-9._%+@-]{1,100}$/.test(String(user.email || '')) ? { user: user.email } : {};
        // an expired request of either kind goes; unlink and rename never follow a link
        for (const k of KINDS) fs.rmSync(path.join(requestsDir, `${k}.json`), { force: true, recursive: true });
        fs.rmSync(tmp, { force: true, recursive: true });
        fs.writeFileSync(tmp, JSON.stringify({ v: 1, ...req, at: t, id, ...who }), { flag: 'wx', mode: 0o600 });
        fs.renameSync(tmp, file);
        lastWrite = t; log(`[hub] ${new Date(now()).toISOString()} update page: ${req.kind}${req.service ? ` ${req.service}` : ''} by ${who.user || 'the network'}`);
        return { id, at: t };
    }

    return async function handle(req, m, p, user) {
        if (m === 'GET' && p === '/api/update') return { now: sec(), page, enabled: !!requestsDir && fs.existsSync(requestsDir), summary: summary(), request: pending() };
        if (p === '/api/update') throw new Problem('read only', 405);
        if (m !== 'POST') throw new Problem('not found', 404);
        return write(requestOf(p, req.headers['content-type'], await readBody(req, MAX_REQUEST)), user);
    };
}

module.exports = { createUpdate, requestOf, pageHash, SERVICES };
