'use strict';
// The console port scaffold (docs/proposed/bot-rust/service.md section 6): RemoteWorkService has these members.
const assert = require('assert');
const { RemoteWorkService } = require('../src/work/service/remote');

for (const m of ["catalog", "runCommand"]) assert.strictEqual(typeof RemoteWorkService.prototype[m], 'function', m);
// unit console-commands: the command list is the host's (method catalog, rust/aipbot/src/host/service/catalog.rs), not the JS service's
(async () => {
    const r = await RemoteWorkService.prototype.catalog.call({ _call: async (m, a) => ({ m, a }) });
    assert.deepStrictEqual(r, { m: 'catalog', a: {} });
    console.log('ok test_work_remote_commands_pure');
})().catch((e) => { console.error(e); process.exit(1); });
