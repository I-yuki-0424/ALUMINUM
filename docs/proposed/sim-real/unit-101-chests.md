# unit-101-chests: chests the crew cannot use are judged, tried again and reported

A supply chest the crew could not read was left out without a word as soon as one other chest was read, and its items counted as missing (HANDOFF 2026-12-15, "a tagged chest the bots cannot reach
is dropped"). TASK-20261216-101, t11.

## Who was at fault

`rust/aipbot/tests/build_chests_sim.rs`: one bot on the Rust server, a chest of stone it can use and a second chest with a gold block. A flood fill written in the test (steps, jumps of one, falls of three) says whether
the second one can be walked to; the obstacles are bedrock and the pack is empty, so the search has the same moves.

| Case | Flood fill | Old code | Now |
| :-- | :-- | :-- | :-- |
| (a) behind a wall two high, a way round | reachable | read | read |
| (b) on a ledge three high | not reachable | not read, **no message**, gold block `missing_item` | `unreachable`, said, `unreachable stock` |
| (c) a block on its lid | reachable | does not open, **no message** | `blocked`, said, `unreachable stock` |
| (d) walled in on every side | not reachable | **read through the wall** | `unreachable`, said, `unreachable stock` |
| (e) two double chests, one aisle cell (the harness's layout) | reachable | read | read |
| (f) as (d), the wall opened during the build | not, then reachable | read through the wall | tried again, read, gold block placed |

So the placement was at fault in (b) and (c), and the search's **goal** in (d): any cell within two blocks counted as "at the chest", a wall between or not. The goal now also needs the chest in sight
(`mover/sight.rs sees()`: no whole block between the eyes and the chest; `trips.rs at_container()`, `sweep/kit.rs go()`). The search itself and its limits are unchanged; `mover/plan.rs` only lets a goal read the world.

## The chest list (`rust/aipbot/src/build/drive/chests.rs`)

- States: `read`, `unreachable` (reason, nearest cell), `blocked` (what lies on it), `not loaded`, `not read yet`. All three builders feed it (old, sweep, line).
- Tried again: 5 s after the blocks within four cells of it changed; by another bot after 20 s; then at the latest every 2 minutes (the last bot only in the last 15 s of them). From another cell than the ones it did not open from
  (the sweep builder: from wherever its walk ends). The line builder reports, but does not try again.
- A bot tries between two pieces of work, so a long trip or stroke can delay a try. A build whose other work is done ends without waiting for the next try.
- A chest that was read and is lost later is left out when two bots in a row (or the only one) find no way to it. A bot that cannot move at all says nothing about the chest.
- Cells that need an item of such a chest are parked as `unreachable stock: <item>`; with `(or none: a chest is unread)` when nobody has ever seen inside.
- Reported: one log line per chest and state, `chests` in the job's detail, `chests_out` in its view (pushed when it changes), a problem entry (`/api/problems`), a line per chest on the Jobs page.

With every chest read, nothing of this runs.

## The harness (`scripts/t26/reach.js`)

`build_t.js` checks a chest place before it sets anything: with the stock standing there, the same kind of flood fill must lead from the top of chest 0 to every chest and from each chest to the site; else the next place is
taken (at most 40 refused). Before the clock starts the real world is checked again (`validity.js checkStart`, `walk`): `INVALID precondition: bad_placement: chest x,y,z`, exit 2. Water counts as a wall. Ways through cells that are not
loaded are said and not judged.
