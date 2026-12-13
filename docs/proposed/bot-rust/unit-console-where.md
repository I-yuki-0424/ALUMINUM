# Unit console-where: operator positions, surface heights and the map served by the Rust host

The console's player list, the "operator" and "map" coordinate buttons, the Map page and the inventory page's operator list now work on
`BOT_RUNTIME=rust`: the host answers `players`, `surface`, `map_index`, `map_region` and `map_refresh` with the JS service's shapes (task
TASK:20261213-098 t2; scaffold: service.md section 6).

## What answers what

| Host method | Host code | JS original | Reply |
|---|---|---|---|
| `players` | `host/service/players.rs` | operator.js `players()` | `[{name, bot, pos: {x,y,z} \| null, dimension \| null}]` |
| `surface {x, z, dim?}` | `host/service/world_view.rs` | operator.js `surface()` | `{y, block, from}` or `{y: null, why}` |
| `map_index {dim?}` | `world_view.rs` over `work/world/maps.rs` | world.js `mapIndex` | `{dim, regions: [{rx, rz, bytes, mtime}]}` |
| `map_region {dim?, rx, rz, top?}` | `world_view.rs` over `maps.rs` / `mca.rs` | world.js `mapRegion` | `{rx, rz, mtime, chunks, names, idx, h}`, idx and h base64 (null: no file) |
| `map_refresh` | `world_view.rs` | world.js `mapRefresh` | `{ok: true}` after RCON `save-all flush`, the region cache cleared |

- **players:** RCON `list`, then per name `data get entity <name> Pos` and `... Dimension` (the full id, `minecraft:the_nether`, as the JS regex reads it).
  `bot` = the host has a bot of that name. `src/work/service/remote_where.js` flags the harness's bots (`this.harnessBots()`: `bot: true`, `harness: <run>`)
  as operator.js does. Names come only from the `list` reply and pass `operator::player_ok`; the RCON link (`rcon_link::allowed`) accepts only
  `list`, `data get entity <name> Pos|Dimension` and `save-all flush` among the new forms, so nothing else reaches the server.
- **surface:** the first online bot in that dimension whose world store has the chunk decides (the top `solid` cell from y 319 down that is not
  leaves, `_log` or `_wood`; `from` = the bot); else the saved region file (`mca::top_at` with `ground`, `from: 'saved world'`); else `{y: null, why}`.
- **maps:** `MapStore` (maps.rs, cache 48 as maps.js) over `aipbot serve --world <dir>`; without a mounted world `map_index` / `map_region` answer
  503 `no world folder is mounted (--world)`. remote_where.js turns idx and h back into Buffers, so `web/routes/inventory.js` stays unchanged.

## Argument checks (closed)

`x`, `z`: integers within ±29,999,000. `rx`, `rz`: integers within ±58,600 (the world border's last region). `dim`: overworld, nether, end or a namespaced id
through `work::world::dimensions::canon` (absent: overworld; `..` and empty segments refused). `top`: absent or an integer within the dimension's build
limits plus one (overworld -64..320, nether and end 0..256; other dimensions -64..320 as maps.js). Unknown keys are refused by the protocol (CONSOLE keys).
No RCON: `players` and `map_refresh` answer 503.

## Off the socket's reader thread

`players` (N+1 RCON round trips, up to 15 s each), `map_index`, `map_region` (a region decode: tens to hundreds of ms) and `map_refresh` (`save-all flush`
waits for the disk) run on a worker thread of their own, as the Litematica preview does (`socket.rs`: at most 4 at once, more answer `unavailable`), so the
console's other requests on the same connection (metrics, views) are not held behind them. `surface` stays inline: one chunk read.
remote_where.js asks `map_region` one at a time (a promise tail, as maps.js queued its worker decodes), so the Map page's three parallel tile loads
never use more than one of those slots; a `top` that is no integer (the route's `Number('abc')`) is refused there with 400 as maps.js refused it.

## Reply size of one region

One full region is 512 x 512 bytes of `idx` and of `h`: 2 x 349,528 base64 characters plus the palette, about 700 kB per reply line (measured in
`console_where_map_index_and_region_shapes`: between 600 and 800 kB for the fixture `r.0.0.mca`). The socket's `MAX_LINE` (64 kB) bounds requests only; the
host's writer queues whole lines. The JS reader (`remote.js` `_data`) appends to a string buffer and splits on newlines, so a 700 kB line arrives in a
few dozen `data` chunks and is parsed once; `tests/test_work_remote_where_pure.js` sends a full 512 x 512 region through it.

## Deployment

`docker/tw/creative.yaml` and `docker/tw/survival.yaml` mount the world volume read-only into the host container (`creative_data` / `survival_data` at
`/world`) and pass `--world /world/world`; `scripts/t26/console.sh test N` gives the test-world host the same (`$TW_VOL` at `/world`). The running
containers are not recreated by this change: it applies at the next console deploy.

## Tests

- Rust (`scripts/bot/test.sh console_where`): fake RCON replies -> the player list (`players.rs`), the dimension regex, surface over a small fake world
  and over the region fixture `rust/aipbot/tests/fixtures/mca`, the index and region shapes (base64 lengths, missing file), argument refusals, the 503s
  without `--world` or RCON, the new RCON forms and their refusals (`rcon_link.rs`).
- JS: `tests/test_work_remote_where_pure.js` against a fake host (request keys, harness flag, Buffers, the route's base64, refusals).
