'use strict';
// The chests a construct job cannot use (TASK-20261216-101), as plain text for the Jobs page (shown with textContent).
/** One line per chest left out: its cell, what is wrong, the nearest cell a bot got to, how often it was tried. `list`: the job's `chests` or `chests_out`. */
function chestLines(list) {
    return (Array.isArray(list) ? list : []).filter((c) => c && c.state !== 'read' && c.state !== 'not read yet').map((c) => {
        const at = (v) => (Array.isArray(v) ? v.join(',') : v ? `${v.x},${v.y},${v.z}` : '?');
        return `chest ${at(c.at)} ${c.state}: ${c.why || 'no reason given'}${c.nearest ? `; nearest cell ${at(c.nearest)}` : ''}${c.tries ? ` (tried ${c.tries} time${c.tries === 1 ? '' : 's'}, last by ${c.by})` : ''}`;
    });
}
if (typeof module !== 'undefined') module.exports = { chestLines };
