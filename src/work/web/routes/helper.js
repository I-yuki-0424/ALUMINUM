'use strict';
// Routes: the helper chests (service/helper.js, owner 2026-12-12). Behind the same session, CSRF, Origin, Host and proxy checks as every route (web/server.js); the service validates and refuses
// while the world's debug cheats or the helper switch is off.
//   GET  /api/helper         { cheats, enabled, active, busy, last, kinds }
//   POST /api/helper/config  { cheats?, enabled? }
//   POST /api/helper/place   { kind: materials | mining | travel, placement?, bot?, x?, y?, z?, bots? }
const { json } = require('../http');

module.exports = (service) => async (req, url, m, p) => {
    if (m === 'GET' && p === '/api/helper') return service.helperState();
    if (m === 'POST' && p === '/api/helper/config') return service.helperConfig(await json(req));
    if (m === 'POST' && p === '/api/helper/place') return service.helperPlace(await json(req));
};
