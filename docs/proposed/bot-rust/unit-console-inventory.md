# Unit console-inventory: inventories, Ender Storage and the kit on the Rust bot host

Task t4 of the console port (TASK-20261213-098, 2026-12-13) moves the Inventory page, the Ender Storage view and the Bots page's Kit button from the JS service into the Rust host (`aipbot serve`), so they work on `BOT_RUNTIME=rust` with the JS reply shapes.

## What now works

| Console member | Route | Host method | Reply |
| :-- | :-- | :-- | :-- |
| `inventory(target)` | `POST /api/inventory` | `inventory {target}` | `{kind, id?, size, slots: [{slot, id, count, label, damage, max?, enchanted, nbt, name?, left?}], readOnly?, note?}` |
| `moveStack({src, srcSlot, dst, dstSlot})` | `POST /api/inventory/move` | `move_stack` | `{moved: {id, count}, from, to}` |
| `moveAllStacks({src, dst})` | `POST /api/inventory/moveall` | `move_all_stacks` | `{moved: [{id, count}], stopped: string \| null}` |
| `enderStorage()` | `GET /api/enderstorage` | `ender_storage {}` | `{colours, available, savedAt, frequencies: [{key, type, left, middle, right, owner?, size, used, items, slots, label, sites}]}` |
| `kitBot(name)` | `POST /api/bots/<name>/kit` | `kit_bot {name}` | `{given: ['iron_pickaxe x3', ...]}` |

`src/work/service/remote_inventory.js` only forwards (the arguments are the protocol's closed keys) and gives the answer back unchanged; the rules live in `rust/aipbot/src/host/service/inventory.rs`.

## Where each rule came from

| JS | Rust (`inventory.rs`) |
| :-- | :-- |
| operator/inventory.js `target`, `slotName` | `target`, `slot_name`: closed validation |
| `read`, `view`, `stack`, `textOf` (1.20 `tag` and 1.20.5+ `components`) | `read_target`, `view`, `stack_of`, `text_of` over `work::world::snbt` |
| `move`, `moveAll` (copy with `item replace ... from`, clear the source; never into an occupied slot; first free slot) | `move_one`, `move_all` |
| inventories.js `_botSlots`, `_durability` | `bot_slots`, `durability` (names and maximum durability from the host's item registry) |
| `_enderView`, `_isEnder`, ender.js `enderStorage` | `ender_view`, `is_ender`, `ender_listing` over `work::world::enderstorage` (`read_store`, `--world`) |
| operator.js `kitBot`, common.js `DEFAULT_KIT` | `kit_with`, `kit_plan`, const `DEFAULT_KIT` |
| links.js `_linkTarget` | `linked` over `Sites::through` |

## The rules that are kept

- An Ender Storage chest (a site tagged with `ender` colours, or the mod's block in a bot's chunks) is read from the world's saved storage (a `save-all flush` at most every 8 s of the host clock first) and is never filled or emptied from the console: 409 with the JS sentence.
- Without RCON only bots can be read (503, from the bot's snapshot with the game's slot numbers); moves and the kit need RCON (503). A bad target is 400, the server's own refusal of a read or a move is 409 with its words, a missing bot is 404, a bot that is not online 409.
- Every move is a note in the same words (`moved N item: A[slot] -> B[slot]`, `moved N stacks A -> B (stopped: ...)`, `kit for NAME: ...`), written by the host (it reaches the console's log through the `note` event).
- Linked machines are read and moved through their container; the Ender check is made on the targets as sent, before any link.

## Closed validation

- A target is `{type:'entity', name}` (1-16 letters, digits or `_`: `operator::player_ok`) or `{type:'block', x, y, z}` (integers, x and z within +-29,999,000, y within +-4096); slots are integers in the target's range (player: 0-35, 100-103, -106; container: 0-53).
- The host's RCON takes only the forms of `console_allowed` (`RconLink::command_if`, a pub fn added to `rcon_link.rs`; the work env's `allowed` is unchanged): `data get entity <name> Inventory`, `data get block <x> <y> <z> id|Items|Frequency`, `item replace entity|block ... <slot> from entity|block ... <slot>`, `item replace ... <slot> with minecraft:air`, `give <name> minecraft:<id> <1-2304>`, `save-all flush`. Every word is a validated token, so no NBT text from a reply ever reaches a command. The kit's item ids are constants re-checked with `operator::item_ok`; a stack's id from a reply is only shown, never written into a command (a move copies by slot).

## Differences from the JS service (known)

- `kit_bot` takes only the bot's name (the protocol's closed keys): the kit is `DEFAULT_KIT`, not the service option `kit`; the JS `quiet` flag is not carried (the host always notes).
- Block names from the host's world are vanilla names, so an untagged `enderstorage:ender_chest` in a bot's chunks is not recognised by name (a mod block is not in the vanilla registry); tag it with its colours on the Tags page, as the 409 text says.
- A request waits for each RCON reply on its connection's reader thread (at most 20 s per command); `move_all_stacks` is a few round trips per stack, so the console's other requests on the same connection wait behind it.
- The NBT of an Ender Storage stack is shown through a simplified JSON (a long as `[hi, lo]`), as the JS reader's.

## Tests

`scripts/bot/test.sh console_inv` (Rust, `inventory.rs`: recorded reply strings for reads on both NBT layouts, the move sequences and refusals, the closed command list, the Ender view and listing over a real data file, the kit plan, the 400/409/503/404 statuses) and `tests/test_work_remote_inventory_pure.js` (a fake host: arguments and answers pass through, statuses kept). Not run against a real server (one real run per large task).
