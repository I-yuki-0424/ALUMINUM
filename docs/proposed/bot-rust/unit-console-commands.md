# Unit console-commands: one command list served by the Rust host, `go` for every walk

Since TASK-20261213-098 (t3), the Rust host serves the console's command list (method `catalog`, `rust/aipbot/src/host/service/catalog.rs`). One operator command, `go`, replaces come, move_to, journey and expert_walk on the console, and it handles far targets and other dimensions.
The JS service's list (`src/work/operator/catalog.js`) is frozen and stays the BOT_RUNTIME=js list.

## The list (22 commands, sorted by group then name)

| Group | Commands |
|---|---|
| Movement | go, surface (shown as "get out to the surface"), stop |
| Blocks | mine, place, pour, activate, build_bridge |
| Items | obtain, craft, smelt, deposit, withdraw, set_contents, equip, eat, toss, pickup |
| Combat | attack |
| Chat | say |
| Operator | teleport, set_spawn |

The JSON has the same shape as catalog.js `catalog()`:
- An action-layer command is `{name, group, doc, args: [{name, type, optional, hint}], oneOf, allOrNone}`. Its arguments come from the schema in `crate::skills` (`skills::schema`); place's work-layer arguments `recipe` and `block` are hidden, as in catalog.js.
- An operator command is `{name, group, meta: true, doc, args, rcon?, allOrNone?, label?}`.
- `label` is new and optional: it is the text the dropdown shows in place of the name (`public/work/cmd.js`: `x.label || name`). Only surface has one.

The doc texts are catalog.js's. `remote.js` `catalog()` is `this._call('catalog', {})`.

## Old name -> new

| Sent | Runs | Listed | Notes |
|---|---|---|---|
| `come {player?}` | `go {player?}` | no | hidden alias. Its arguments are checked under the old name, and the mirror's `cmd.name` keeps the name that was sent |
| `expert_walk {x, y, z}` | `go {x, y, z}` | no | hidden alias. It now walks like move_to (legs, then climb.js) instead of using the movement expert |
| `expert_escape {x?, y?, z?}` | `surface` | no | hidden alias. The cell is dropped: surface finds the nearest open sky |
| `move_to` | `move_to` | no | accepted, behaviour unchanged. Its cell walk is factored into `brain::walk_to`, which `go` shares |
| `journey`, `gather`, `bridge`, `look_at`, `tunnel` | the same | no | accepted as before (the harness scripts send journey, tunnel and move_to) |
| `trades`, `trade`, `break_bedrock` | refused | no | removed. They were 501 on Rust and were never ported. The answer is `invalid` (400), with the reason, naming this page |
| `set_spawn`, `teleport`, `say`, ... | the same | yes | |

`proto.rs` `CATALOG` is the accepted set: the 22 listed names plus the 9 hidden ones (31 in total).

## `go`

- **Arguments.** `x, y, z` (all or none, integers within ±29,999,000), `player` (optional, a player name), and `dim` (optional; only together with x, y, z, and checked against the dimension's height). A player and coordinates together are refused. The checks are in `operator::check_args`.
- **Coordinates.** In the bot's dimension (or with no `dim`), the bot walks like the operator's move_to: legs past `TRAVEL_FAR` (56) through env.travel, then the last step by climb.js. In another dimension it goes through `journey::journey` with x, y, z, dim, which uses a tagged gate and never a server move.
- **Player.** The target is the named player, else the only player on the server who is neither this bot nor another bot of the host (several: refused with their names, since 2026-12-16). The host reads RCON `list`, then `data get entity NAME Pos` and `Dimension`. If the player is in another dimension, the bot takes a journey into it.
  - **Arrival.** The command ends ok when the bot is within 3 blocks horizontally and 2 vertically of the player's current position.
  - **Following.** After each walk the host reads the player's position again. If the player moved more than 4 blocks (or changed dimension), the bot walks again, up to 5 rounds. After that the command ends with the measured distance (`detail.dist`, `rounds`, `why`).
- **Errors name the cause.** Examples: `player X is not online`, `no player is online who is not a bot`, `X is in the_nether and no tagged gate leads there (journey's text)`, and `go needs RCON (the players' positions): ...`.
- **Pure decisions** (tested without a server):
  - `go::decide(args, bot_dim, me, bots, list_reply, replies)` chooses between the coordinates, a player, and another dimension (journey).
  - `go::next(feet, bot_dim, now, went, rounds)` decides each round: Done, Again or Stop.

## Console

`public/work/cmd.js`: the 'Come to me' button sends `{command: 'go', args: {}}` to the selected bots, or `come` when the list has no `go` (the JS service). The `player` argument uses the existing player select. When `move_to` is not listed, the default command is `go`.

## Checks

`scripts/bot/test.sh console_cmds` runs these tests:
- the catalog lists exactly the 22 names with their groups;
- the aliases map as stated and the removed names are refused;
- go's argument checks;
- go's target choice and rounds over fake RCON replies;
- the same over the host's socket (`tests/host_scripts_a3d.rs`).

The a3d tests, `host_service.rs` and `tests/test_work_remote_pure.js` now expect the removed names to be refused with code `invalid`, where they used to expect 501. No real-server run is part of this unit (owner: at most one real run per large task).
