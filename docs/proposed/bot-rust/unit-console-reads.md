# Unit console-reads: bot reads, range and dimension helpers, Leave and the tick line on the Rust host (console port, TASK:20261213-098)

The Rust host (`aipbot serve`) answers the console's read methods that the scaffold left as `not_ported`: `nearby_entities`, `containers_near`,
`survey`, `dimensions_list`, `check_range`, `bots_in_range`, `leave_pit` and `tick_query`. `src/work/service/remote_reads.js` calls them.
With them the Commands page's entity list and Find preview, the containers list, the Jobs page's range picker / range check / dimension list,
range-based assign / unassign, the Bots page's Leave button and the Brain page's tick line work on `BOT_RUNTIME=rust`.

## Where

| Host method | JS member (remote_reads.js) | JS reference | Rust (`host/service/reads.rs`) |
|---|---|---|---|
| `nearby_entities {name, radius?}` | `nearbyEntities(name, radius = 32)` | commands.js `nearbyEntities` | `entity_list` over the bot's `st.entities()` |
| `containers_near {name, radius?}` | `containersNear(name, radius = 24)` | commands.js `containersNear` | `find_states` + `container_name` (inventory.js CONTAINER) |
| `survey {name, target, radius?}` | `survey(name, target, radius = 32)` | commands.js `survey` | `work::jobs::gather::survey` over a work env |
| `dimensions_list {}` | `dimensionsList()` | jobs.js `dimensionsList` | `dimension_list` |
| `check_range {range}` | `checkRange(spec)` | jobs.js `checkRange` | `range_check` over `work::world::dimensions` |
| `bots_in_range {from, to}` | `botsInRange(from, to)` (sync) and `botsInRangeHost` | jobs.js `botsInRange` | `range_names` |
| `leave_pit {name}` | `leavePit(name)` | commands.js `leavePit` | an order on the bot, `exit::leave_pit(env, box, 40)` |
| `tick_query {}` | `rcon('tick query')` | routes/brain.js `serverTick` | the host's RCON link |

## Replies (the JS shapes)

- `nearby_entities`: `[{id, type, kind, username, item, dist, pos: {x, y, z}}]`, the bot itself left out, within `radius`, nearest first (by the
  distance rounded to a tenth, ties in the entities' order), at most 40. `type` is `name || type`, `kind` is `type`, `item` the dropped item's name.
- `containers_near`: `[{x, y, z, block, site}]`, at most 60, nearest first, `site` the tagged block's name or null.
- `survey`: gather.js `survey`'s `{ok, blocks, item, total, wet, exposed, inReach, nearest}` or `{ok: false, why}`.
- `dimensions_list`: `{dimensions: [{name, bots, sites, known, minY, maxY, voidBelow, scale}]}`: the three vanilla ones, then every dimension an
  online bot is in or a tagged site stands in (a dimension's limits come from the first online bot in it).
- `check_range`: `{range: {dim, x0, z0, x1, z1, y0, y1, warnings}, limits: {minY, maxY, known, learned, voidBelow}, centre: {dim, x, y, z}, twin}`
  with `twin` = `{x, y, z, dim, exact}` in the other of overworld / nether, else null. The dimension functions are the existing port of
  dimensions.js (`work/world/dimensions.rs`: `designate`, `profile`, `centre`, `convert`); nothing was added there.
- `bots_in_range`: the roster's names, in number order. `tick_query`: `{text}` as the server wrote it (the page's regexes read the numbers).
- `leave_pit`: `{id, cmd}` at once (see below).

## Closed validation

`name` = a bot name (`bot_name_ok`) of the roster: unknown 404, not online 409. `radius` = a whole number 1..64 (survey 4..64 as commands.js),
default 32 (containers 24). `target` = `operator::item_ok`. `from` / `to` = whole numbers (400), no bot in the range 404. `range` = an object with
the keys `dim, x0, z0, x1, z1, y0, y1` only; a number that is not a whole number, a missing `x0..z1`, a dimension that is none, a y outside the
dimension, a side of 1600 or more: 400 with the JS sentence. Extra keys in any request: 400 (the protocol's closed keys, `proto::CONSOLE`).
`rcon(cmd)` in remote_reads.js accepts `tick query` only; anything else is refused 400 before it is sent, and the host's RCON link
(`rcon_link::allowed`) lets exactly that one new form pass.

## How a read reaches the bot

A bot's entities, its world with the planner's rules and its pack live on its own thread. Reads queue a `brain::Probe` on the bot's `Ctl`
(new: `Ctl::probe`, drained in `SvcBrain::after` next to the orders) and wait up to 5 s for the answer (the bot's next pass, 50 ms): the
read runs beside the bot's task and never cancels it, so the Commands page can poll the entity list while the bot mines. `survey` needs a work
env (`BotEnv`): the probe builds a second `Task` over the bot (the way `brain.rs` builds an env for an order, `WorkCtx::env`) and runs it to its
end at once (the survey never waits). `dimensions_list`, `check_range` and `bots_in_range` read the roster's snapshots and the sites and wait for
nothing.

## Leave

`leave_pit` is an order on the bot, a `Kind::Job` recorded as the bot's command `leave_pit` (so the view shows it, a second command is refused
`busy`, and **Stop cancels it**). Refused 409 when the bot has no pit job, or works (a pit worker, a script or a command). The order sets
`env.within` to the pit job's box and runs `exit::leave_pit(env, box, 40)`; the host notes the result as the JS did (`<bot> leave pit: <how>`).
The host cannot hold the request open (Stop travels on the same socket), so it answers `{id, cmd}` and `leavePit(name)` in remote_reads.js waits in
the mirror for that command's end (up to 20 min, then it cancels it and answers `{ok: false, reason: 'timeout'}`). The reply is the JS one:
`{ok: true, how, levels?, dug?}` (the command's result detail, parsed) or `{ok: false, reason, detail?}`; a Stop gives `{ok: false, reason: 'cancelled'}`.

## `botsInRange` stays synchronous

routes/jobs.js line 33-35 and `_withRange` (jobs.js, copied onto the remote service) call `service.botsInRange(...)` without awaiting. It therefore
answers from the JS mirror's roster (the pure rule of jobs.js line 20, `this.bots` without the removed). The host's `bots_in_range` is served for
parity (`botsInRangeHost`, and a Rust test that holds the same rule); the two rosters are the same bots (the mirror is filled from the host's views).

## Changes outside reads.rs / remote_reads.js (needed, small)

The brief named `reads.rs`, `remote_reads.js`, its test file, this page and `work/world/dimensions.rs`. Three more files had to change:

- `brain.rs` (additive): `Probe`, `Ctl::probe` and its drain in `SvcBrain::after`. A bot's entities and world live on its own thread, and an order would
  have replaced the task the bot runs, so a read needed a queue of its own.
- `rcon_link.rs`: `tick query` is an allowed form (the link's list of forms is closed), and its test.
- `tests/test_work_remote_pure.js`: it asserted that `checkRange` answers 501 (the scaffold's stub); the line now lists the members that still do.

`work/world/dimensions.rs` needed nothing: `designate`, `profile`, `centre` and `convert` were already ported.

## Left undone

- The Bots page shows **Leave pit** only when the bot's view has `inPit` (public/work/page_bots.js line 45); the host's `view()` (mod.rs) reports `inPit: false`
  for every bot, so the endpoint works but the button does not appear on the Rust runtime until `inPit` is computed there.
- `createPit` with `spec.range` is still refused by remote.js (line 387): the range pick for a new pit is the jobs unit's.
- The probe path (entities, containers, survey) and Leave were not run with a bot online in a world (see Tests).

## Tests

`scripts/bot/test.sh console_reads` (fmt, clippy, the `console_reads_*` tests of `reads.rs`: the entity rows and their order and cut, the container
name rule, the number range, the dimension list, the range check and its refusals, the exit outcome, every method over a service without a game
server). JS: `tests/test_work_remote_reads_pure.js` (in `npm test`; a fake host: the arguments sent, the refusals before sending, the synchronous bot range, Leave
waiting for its command, also through a stale view and a replaced command, and the one RCON command).
Not run on a live server in this unit: the probe path (entities, containers, survey) and Leave need a bot online in a world; they follow the same
route as the other orders, and the first live check is the Commands page on a console with `BOT_RUNTIME=rust`.
