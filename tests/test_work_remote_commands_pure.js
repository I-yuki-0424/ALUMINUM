'use strict';
// The console port scaffold (docs/proposed/bot-rust/service.md section 6): RemoteWorkService has these members.
const assert = require('assert');
const { RemoteWorkService } = require('../src/work/service/remote');

for (const m of ["catalog", "runCommand"]) assert.strictEqual(typeof RemoteWorkService.prototype[m], 'function', m);
console.log('ok test_work_remote_commands_pure');
