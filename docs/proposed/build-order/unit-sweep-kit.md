# Unit sweep-kit: material kits per group of strokes, carried in shulker boxes (TASK-20261215-100)

A bot of the sweep builder works out exactly what its next strokes need, fetches it as full shulker boxes in one trip, and unpacks one stroke's stacks at a time at the lane's end.
Code: `rust/aipbot/src/build/sweep/kit.rs`, the given kit `rust/aipbot/src/host/service/kit_given.rs`, test `rust/aipbot/tests/sweep_kit_sim.rs`. The old builder's trips
(`build/supply.rs`) are unchanged; only `win_slot` became public. The build job calls it (`build/sweep/drive.rs`, `unit-sweep.md`).

Why: a pack of 36 stacks is 2,304 blocks, one or two minutes of sweeping; one box holds 1,728. In the old builder 82-89 % of the trips at 24 and 48 bots came back empty
(`../sim-real/unit-099-result.md` section 2).

## In a build job: the shelf (2026-12-16)

A build job's bots do not carry most boxes off: they set them down once on a shelf beside the chests (`Shelf`, `shelf_trip`; the old builder's depot, so it finds them again and puts them away), and everybody takes
loose stacks out of them. Only what does not fit loose (`split`) goes along in closed boxes, four stacks of the kind loose. Leftovers go back into a chest when their slots are needed.
What follows describes the kit without a shelf (`Boxes.shelf` = None, the test below). Rates: `unit-sweep.md`.

## How it works

- **`need(strokes)`**: per item, its clicks x the slices (length / period, a begun period counts whole), summed over the strokes, plus 2 %, rounded up once.
- **Stock index** (`Stock`, one per crew): one entry per chest slot with the box's contents. `read_supply` gives totals per chest only, so the kit reads the windows itself; the crew's
  bots share out the first read. A chest that cannot be read is logged and left out.
- **Reservation before walking** (`Stock::reserve`): the fewest whole boxes that cover the need. No reservation, no walk. No chest lock: each bot takes only its own slots and
  compares the live slot first.
- **Small needs** (at most 4 stacks): loose stacks if there are enough, else a box is *lent*: set down beside the chest, the need taken out, the box put back. Others who need it wait up to 30 s.
- **Pack**: a trip leaves one slot per kind for the working stack and two more. With too little room every kind gets its first box before any gets its second.
- **`refill(next, later, off)`**: for each kind short, the box goes down on a free cell beside the bot, never a cell of `next` or `later` (clicks, lane, head room; the whole run), is opened,
  emptied up to the need, broken and picked up. Then `items[i]` of `next[0]` goes into hotbar slot i. If slots are short, loose stacks the stroke does not need go into the open box.
- **Back with the next trip**: empty boxes, and boxes whose kinds the next strokes do not need.
- **Every kit**: 16 food (topped up below 8) and two pickaxes (the one in use and a spare), taken along when the chests have them; they never cause a trip alone.

## The given kit (`BUILD_KIT=given`)

Measures placement alone: `refill` gives the missing stacks by RCON (`give <bot> minecraft:<item> <1..2304>`, its own closed form `rcon_link::give_allowed`, not in the work env's list).
Each gift is logged as `[kit] given: ...`. It is refused unless the server is the in-process simulator, or the server host is `mc`, `T26_WORLD` is 1..9 and `TW_PROFILE` is set (what
`scripts/t26/profile.sh` gives a harness; `T26_WORLD` alone also marks standing worlds in `f26.sh`). The console of a test world does not set them, so it is refused there too.

## Check

`RUST_JOBS=4 DIRTY=1 scripts/pc/rust.sh run 'cd rust/aipbot && cargo +1.99.1 test --test sweep_kit_sim -- --nocapture --test-threads=1'`

Lockstep simulator, one run. Two double chests with exactly the eight full boxes (four kinds) two bots need for 4,000 blocks each, loose food, one box of pickaxes. Both fetch at once, walk about 20 cells off
and refill before each of three strokes; the server's pack counts are compared with the need after each refill, then the stroke's blocks are taken away by `clear` (nothing is placed).

```
SWEEP-KIT bots=2 trips=2 empty=0 refills=6 items_ok=yes
```

Only the pack counts come from the server; `trips`, `empty` and `refills` are the kit's own counters. A trip is one fetch that walked, however many chests it opened.
Each refill opened four boxes for about 1,360 blocks and took about 183 game ticks (9 s).

## Limits

- Whole boxes go to the first bot that asks. If a kind has fewer boxes than bots that need a lot of it, the later ones get a short list back until the rest is returned on a next trip.
- The lane's end needs a free cell with a floor beside the bot, level with its feet; otherwise `refill` returns an error.
- Not tried on the simulator: the return of empty boxes on a second trip, a full pack (stowing into the open box), a mixed box, a real server.
