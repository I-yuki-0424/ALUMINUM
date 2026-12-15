"""Catalogue 5: placing while running (task t100, docs/proposed/fabric-engine/dt.md "Catalogue 5"). Called by catalogue.py; every id starts with n5_.
The moving player `dtp` of catalogue 3 whose `move` entries carry `uses`: [{"slot", "pos", "face", "cursor", "yaw", "pitch"}, ...]: for each, before
the entry's own move packet, a look packet, a held-slot packet and a use packet. The clicked position is the replaceable target cell itself. The
server still holds the position of the entry before, so reach and the body are judged from there."""
import math

EAST, SOUTH, WEST, NORTH = -90, 0, 90, 180


def add(sc, T, R):
    def J(x, y, z, yaw=EAST, pitch=0): return {"join": {"pos": [x, y, z], "yaw": yaw, "pitch": pitch}}
    def hot(*items): return {"run": [f"item replace entity dtp hotbar.{i} with minecraft:{n} {c}" for i, (n, c) in enumerate(items)]}
    def E(p, uses=(), yaw=None, pitch=None, ground=True, cmd=None, **k):
        e = {"pos": [round(v, 6) for v in p], "ground": ground, **k}
        if yaw is not None: e["yaw"] = yaw
        if pitch is not None: e["pitch"] = pitch
        if cmd: e["cmd"] = cmd
        if uses: e["uses"] = list(uses)
        return e
    def M(*entries): return {"move": list(entries)}
    def each(entries): return [M(e) for e in entries]      # a dump after every tick
    def U(slot, pos, face="up", cursor=(0.5, 0.5, 0.5), yaw=EAST, pitch=30): return {"slot": slot, "pos": list(pos), "face": face, "cursor": list(cursor), "yaw": yaw, "pitch": pitch}
    def aim(p, slot, cell, face="up"):
        """A use with the look from the eye of a player at p to the cell's centre."""
        d = [cell[0] + 0.5 - p[0], cell[1] + 0.5 - (p[1] + 1.62), cell[2] + 0.5 - p[2]]
        return U(slot, cell, face, yaw=round(math.degrees(math.atan2(-d[0], d[2])), 2), pitch=round(-math.degrees(math.atan2(d[1], math.hypot(d[0], d[2]))), 2))
    RUN = 0.2806   # a sprinting player's blocks a tick
    def settle(p, **k): return M(E(p, **k), E(p, **k), E(p, **k))

    # ---------------- 1: the floor ahead, five clicks a tick ----------------
    LANE = [0, -5, 0, 15, 4, 6]
    GAP = ["fill 4 -5 0 15 -1 6 minecraft:air"]
    def floor_run(rows_per_tick):
        p, done, out = [1.5, 0, 3.5], set(), []
        for t in range(37):
            uses = []
            want = [(r, z) for r in range(4, 14) for z in ((5, 1, 3) if r % 2 == 0 else (4, 2))] + [(r, z) for r in range(4, 14) for z in ((4, 2) if r % 2 == 0 else (5, 1, 3))]
            want.sort(key=lambda c: c[0] + (1 if (c[0] % 2 == 0) == (c[1] % 2 == 0) else 0))
            for r, z in want:
                if len(uses) < rows_per_tick and (r, z) not in done and r + 0.5 - p[0] < 4.2: done.add((r, z)); uses.append(aim(p, 0, (r, -1, z)))
            q = [p[0] + RUN, 0, 3.5]
            out.append(E(q, uses, cmd=["start_sprinting"] if t == 0 else None)); p = q
        return out
    f = floor_run(5)
    sc("n5_floor_run", "A sprinting player lays a floor 5 wide and 10 long over a pit ahead of itself, up to five clicks a tick in a checkerboard order: "
       "most cells have only an edge neighbour when clicked.", LANE, GAP,
       [J(1.5, 0, 3.5), hot(("stone", 64)), settle((1.5, 0, 3.5))] + [M(*f[i:i + 4]) for i in range(0, len(f), 4)] + [T(5)])
    def tunnel():
        p, out = [1.5, 0, 3.5], []
        seen = {}
        for t in range(30):
            c = int(p[0]) + 3; k = seen.get(c, 0); seen[c] = k + 1
            uses = [aim(p, k % 2, (c, (-1, 3, 4, 3)[k], z)) for z in (1, 5, 2, 4, 3)] if c >= 4 else []
            q = [p[0] + RUN, 0, 3.5]
            out.append(E(q, uses, cmd=["start_sprinting"] if t == 0 else None)); p = q
        return out
    f = tunnel()
    sc("n5_every_tick", "A creative player sprinting 8 blocks with five clicks in every tick: the floor ahead, then two ceiling rows per column, two slots by turns; "
       "a fourth tick in a column clicks cells that are already full.", LANE, GAP,
       [J(1.5, 0, 3.5), R("gamemode creative dtp"), hot(("stone", 64), ("oak_planks", 64)), settle((1.5, 0, 3.5))] + [M(*f[i:i + 3]) for i in range(0, len(f), 3)] + [T(5)])
    W = [0, -1, 0, 11, 5, 7]
    p0, p1, p2 = (2.5, 0, 3.5), (2.5 + RUN, 0, 3.5), (2.5 + 2 * RUN, 0, 3.5)
    sc("n5_twenty", "Twenty clicks in one tick (a wall 5 wide and 4 high in the air), then twenty more in the next, while sprinting.", W, [],
       [J(*p0), hot(("stone", 64)), settle(p0), M(E(p1, [aim(p0, 0, (6, y, z)) for y in (3, 0, 2, 1) for z in range(1, 6)], cmd=["start_sprinting"])),
        M(E(p2, [aim(p1, 0, (5, y, z), "west") for y in (3, 0, 2, 1) for z in range(1, 6)])), M(E(p2), E(p2)), T(3)])
    sc("n5_neighbours", "Clicks into air cells with no neighbour at all, with only an edge neighbour and with only a corner neighbour, in one tick.", W, ["setblock 5 2 3 minecraft:stone"],
       [J(*p0), hot(("cobblestone", 16)), settle(p0), M(E(p1, [U(0, (6, 3, 3)), U(0, (6, 1, 4), "west"), U(0, (4, 3, 2), "down"), U(0, (5, 4, 6), "north"), U(0, (4, 1, 4), "south")])), M(E(p2)), T(2)])

    # ---------------- 2: slots ----------------
    abcd = [("stone", 8), ("oak_planks", 8), ("glass", 8), ("cobblestone", 8)]
    def line(p, x0, z=5): return [aim(p, i, (x0 + i, 0, z)) for i in range(4)]
    s0, s1, s2, s3 = [(3.5 + k * RUN, 0, 3.5) for k in range(4)]
    sc("n5_slots", "Four hotbar slots switched inside one tick, A B C D, three ticks in a row: twelve cells, each stack 3 shorter, the last slot held.", W, [],
       [J(*s0), hot(*abcd), settle(s0)] + each([E(s1, line(s0, 0), cmd=["start_sprinting"]), E(s2, line(s1, 4)), E(s3, [aim(s2, i, (i + 4, 1, 5)) for i in range(4)]), E(s3)]))
    sc("n5_slot_runs_out", "A slot with one block clicked twice in one tick, an empty slot and a slot with a tool among full ones: only what is there is placed.", W, [],
       [J(*s0), hot(("stone", 1), ("iron_pickaxe", 1), ("glass", 2)), settle(s0)]
       + each([E(s1, [aim(s0, 0, (3, 0, 5)), aim(s0, 0, (4, 0, 5)), aim(s0, 1, (5, 0, 5)), aim(s0, 7, (6, 0, 5)), aim(s0, 2, (7, 0, 5))]), E(s2, [aim(s1, 2, (6, 0, 5)), aim(s1, 2, (5, 0, 5))]), E(s2)]))

    # ---------------- 3: the head yaw ----------------
    P = (5.5, 0, 3.5)
    ITEMS = [("observer", 16), ("piston", 16), ("dropper", 16), ("oak_stairs", 16)]
    def trio(y, z, yaw, pitch=0): return [U(i, (2 + 2 * i, y, z), "up", yaw=yaw, pitch=pitch) for i in range(4)]
    sc("n5_head_before", "Observer, piston, dropper and stairs clicked with the yaw the move packet of the tick before already reported (west, then north).", W, [],
       [J(*P, yaw=SOUTH), hot(*ITEMS), settle(P)] + each([E(P, yaw=WEST), E(P, trio(0, 1, WEST), yaw=NORTH), E(P, trio(0, 6, NORTH)), E(P)]) + [T(6)])
    sc("n5_head_same_tick", "The same with the new yaw only in the click's own look packet: the head still has the yaw of the last tick.", W, [],
       [J(*P, yaw=SOUTH), hot(*ITEMS), settle(P)] + each([E(P, trio(0, 1, WEST)), E(P, trio(0, 6, NORTH)), E(P)]) + [T(6)])
    sc("n5_head_restored", "A click's look whose tick ends with the move packet turning back: the next tick's click with that look still finds the head at the move packet's yaw; "
       "an entry without a move packet leaves the click's look for the head.", W, [],
       [J(*P, yaw=SOUTH), hot(*ITEMS), settle(P)]
       + each([E(P, [U(0, (2, 3, 1), yaw=WEST, pitch=0)]), E(P, trio(0, 1, WEST)), {"still": True, "uses": [U(0, (4, 3, 1), yaw=WEST, pitch=0)]}, E(P, trio(0, 6, WEST)), E(P)]) + [T(6)])
    sc("n5_head_pitch", "The pitch counts at once: observer, piston, dropper clicked looking steeply down and up in the click's own look packet.", W, [],
       [J(*P, yaw=SOUTH), hot(*ITEMS), settle(P)] + each([E(P, trio(0, 1, SOUTH, 80)), E(P, trio(0, 6, WEST, -80)), E(P)]) + [T(6)])

    # ---------------- 4: states from the face, the cursor and the yaw ----------------
    F = ["up", "down", "north", "south", "west", "east"]
    Q = (5.5, 0, 3.5); Q1 = (5.7, 0, 3.5)
    sc("n5_hoppers", "Hoppers clicked into air cells by each of the six faces: the outlet points against a side face, else down.", W, [],
       [J(*Q), hot(("hopper", 16)), settle(Q), M(E(Q1, [U(0, (2 + i, 1, 1), f) for i, f in enumerate(F)])), M(E(Q1, [U(0, (2 + i, 0, 6), f) for i, f in enumerate(F)])), M(E(Q1)), T(9)])
    yaws = [SOUTH, WEST, NORTH, EAST]
    sc("n5_stairs", "Stairs by four yaws and the cursor height (a side face low and high, the top and the bottom face), then two beside each other that make a corner.", W, [],
       [J(*Q), hot(("oak_stairs", 32)), settle(Q),
        M(E(Q1, [U(0, (1 + 2 * i, 0, 1), "north", (0.5, 0.25, 0.5), y) for i, y in enumerate(yaws)] + [U(0, (1 + 2 * i, 2, 1), "west", (0.5, 0.75, 0.5), y) for i, y in enumerate(yaws)])),
        M(E(Q1, [U(0, (1 + 2 * i, 0, 6), "up", (0.5, 0.75, 0.5), y) for i, y in enumerate(yaws)] + [U(0, (1 + 2 * i, 2, 6), "down", (0.5, 0.25, 0.5), y) for i, y in enumerate(yaws)])),
        M(E(Q1, [U(0, (9, 0, 3), "up", yaw=EAST), U(0, (8, 0, 3), "up", yaw=SOUTH), U(0, (9, 2, 4), "down", yaw=EAST), U(0, (10, 2, 4), "down", yaw=NORTH)])), M(E(Q1)), T(2)])
    sc("n5_slabs", "Slabs by face and cursor height, and second clicks on the slab's own cell that make it double (side face, top face) or go to the next cell.", W, [],
       [J(*Q), hot(("stone_slab", 32)), settle(Q),
        M(E(Q1, [U(0, (2, 0, 1), "up"), U(0, (3, 0, 1), "down"), U(0, (4, 0, 1), "north", (0.5, 0.25, 0.5)), U(0, (5, 0, 1), "north", (0.5, 0.75, 0.5)), U(0, (6, 0, 1), "south", (0.5, 0.5, 0.5)), U(0, (8, 0, 1), "up")])),
        M(E(Q1, [U(0, (2, 0, 1), "up", (0.5, 0.5, 0.5)), U(0, (3, 0, 1), "down", (0.5, 0.5, 0.5)), U(0, (4, 0, 1), "south", (0.5, 0.75, 1.0)), U(0, (8, 0, 1), "south", (0.5, 0.25, 1.0))])),
        M(E(Q1, [U(0, (3, 2, 6), "west", (0.5, 0.25, 0.5)), U(0, (3, 2, 6), "west", (0.5, 0.75, 0.5))])), M(E(Q1)), T(2)])
    sc("n5_diodes", "Repeaters and comparators by four yaws in the click's own look packet on the floor; two into the air, which are refused and cost nothing.", W, [],
       [J(*Q), hot(("repeater", 8), ("comparator", 8), ("redstone", 8)), settle(Q),
        M(E(Q1, [U(0, (1 + 2 * i, 0, 1), "up", yaw=y) for i, y in enumerate(yaws)] + [U(0, (2, 2, 1), "up")])),
        M(E(Q1, [U(1, (1 + 2 * i, 0, 6), "north", yaw=y) for i, y in enumerate(yaws)] + [U(1, (2, 2, 6), "north")])),
        M(E(Q1, [U(2, (2 + 2 * i, 0, 1), "up") for i in range(3)] + [U(2, (3, 2, 4), "up")])), M(E(Q1)), T(6)])
    # (region A1 of the main storage: comparators on composters fell when a block beside them was dug)
    sc("n5_diodes_rim", "Comparators and repeaters on composters (a rigid rim, no full top) and on a hopper: placed by a click, they stand when a block beside them is dug.", W, [],
       [J(*Q), hot(("comparator", 8), ("repeater", 8)),
        R("fill 1 0 1 5 0 1 minecraft:composter", "setblock 9 0 1 minecraft:hopper", "setblock 3 1 1 minecraft:packed_mud", "setblock 2 1 2 minecraft:packed_mud"), settle(Q),
        M(E(Q1, [U(0, (2, 1, 1), yaw=SOUTH), U(1, (4, 1, 1), yaw=SOUTH), U(0, (5, 1, 1), yaw=EAST), U(1, (9, 1, 1), yaw=SOUTH)])), M(E(Q1)), T(4),
        {"break": {"pos": [3, 1, 1], "player": [3.5, 0, 3.5]}}, T(4), {"break": {"pos": [2, 1, 2], "player": [3.5, 0, 3.5]}}, T(4)])
    C = [("chest", 32), ("trapped_chest", 8)]
    sc("n5_chests", "Chests beside each other: the same yaw in one tick and over two ticks pairs, a third stays single, another yaw stays single, a trapped chest does not pair with a chest.", W, [],
       [J(*Q), hot(*C), settle(Q),
        M(E(Q1, [U(0, (1, 0, 1), yaw=SOUTH), U(0, (2, 0, 1), yaw=SOUTH), U(0, (3, 0, 1), yaw=SOUTH), U(0, (6, 0, 1), yaw=SOUTH), U(0, (7, 0, 1), yaw=WEST), U(0, (9, 0, 1), yaw=NORTH)])),
        M(E(Q1, [U(0, (8, 0, 1), yaw=NORTH), U(0, (2, 0, 5), yaw=EAST), U(0, (2, 0, 6), yaw=EAST), U(0, (4, 0, 6), yaw=EAST), U(1, (4, 0, 5), yaw=EAST), U(1, (9, 0, 6), yaw=NORTH), U(1, (8, 0, 6), yaw=NORTH)])),
        M(E(Q1)), T(3)])
    sc("n5_chests_sneak", "Sneaking, chests beside each other stay single; a side click on the cell in front of a chest joins it only where the chest lies against the clicked face.", W, [],
       [J(*Q), hot(*C), settle(Q), M(E(Q, cmd=["press_shift_key"]), E(Q)),
        M(E(Q, [U(0, (1, 0, 1), yaw=SOUTH), U(0, (2, 0, 1), yaw=SOUTH), U(0, (5, 0, 1), yaw=SOUTH), U(0, (6, 0, 1), "east", yaw=SOUTH), U(0, (8, 0, 1), yaw=SOUTH), U(0, (9, 0, 1), "west", yaw=SOUTH)])),
        M(E(Q, cmd=["release_shift_key"]), E(Q)), M(E(Q, [U(0, (3, 0, 1), yaw=SOUTH)])), M(E(Q)), T(3)])

    # ---------------- 5: reach ----------------
    def at(x): return (x, 0, 3.5)
    def far(cells): return [U(0, (c, 1, 3), "west", yaw=EAST, pitch=0) for c in cells]
    REACH = "the eye is at y 1.62 and z 3.5, so the distance to a cell (x, 1, 3) is along x alone."
    sc("n5_reach", "Clicks at 4.4, 5.4 and 5.6 blocks from the eye in survival; " + REACH, W, [],
       [J(*at(0.6), yaw=EAST), hot(("stone", 16)), settle(at(0.6))] + each([E(at(0.6), far([5])), E(at(0.6), [U(0, (6, 1, 2), "west", pitch=0), U(0, (6, 1, 3), "west", pitch=0)]), E(at(0.6), [U(0, (7, 1, 3), "west", pitch=0)]), E(at(0.6))])
       + [R("setblock 6 1 3 minecraft:air")] + each([E(at(0.4)), E(at(0.4), far([6])), E(at(0.6), far([6])), E(at(0.6), far([6])), E(at(0.6))]))
    sc("n5_reach_creative", "Clicks at 5.4, 5.6, 5.9 and 6.1 blocks from the eye in creative (half a block more than survival); " + REACH, W, [],
       [J(*at(0.6), yaw=EAST), R("gamemode creative dtp"), hot(("stone", 16)), settle(at(0.6))]
       + each([E(at(0.6), far([6])), E(at(0.4))]) + [R("setblock 6 1 3 minecraft:air")] + each([E(at(0.4), far([6])), E(at(0.1))]) + [R("setblock 6 1 3 minecraft:air")]
       + each([E(at(0.1), far([6])), E(at(0.9)), E(at(0.9), far([7])), E(at(0.9))]))

    # ---------------- 6: the body ----------------
    B6 = [("stone", 32), ("redstone", 8), ("stone_slab", 8)]
    z = 3
    def body(x): return (x, 0, 3.5)
    sc("n5_body", "Clicks into the cells the body is in (refused; a block without collision goes in), half out of (refused), touches (the half width is 0.3 as a float) and has left.", W, [],
       [J(*body(2.5)), hot(*B6), settle(body(2.5))] + each([
           E(body(2.5), [U(0, (2, 0, z)), U(0, (2, 1, z)), U(2, (2, 0, z)), U(0, (2, 2, z))]),
           E(body(3.1), [U(1, (2, 0, z))]),
           E(body(3.29), [U(0, (2, 1, z))]), E(body(3.3), [U(0, (2, 1, z))]), E(body(3.4), [U(0, (2, 1, z))]), E(body(3.6), [U(0, (2, 1, z))]), E(body(3.6))]))
    def trail():
        x, out = 3.5, []
        for k in range(18):
            out.append(E(body(x + RUN), [U(0, (int(x), 0, z)), U(0, (int(x) - 1, 0, z)), U(0, (int(x) - 1, 1, z))], cmd=["start_sprinting"] if k == 0 else None)); x += RUN
        return out + [E(body(x))]
    sc("n5_body_trail", "A sprinting player clicks its own cell and the one behind in every tick: each is filled in the first tick after the body's position has left it.", W, [],
       [J(*body(3.5)), hot(*B6), settle(body(3.5))] + each(trail()))
    sc("n5_body_ahead", "A click into the cell the same tick's move packet enters: the block is placed (the body is not there yet), the move is refused with a teleport; a click while the teleport "
       "is not confirmed does nothing, after it one is placed.", W, [],
       [J(*body(3.5)), hot(*B6), settle(body(3.5))] + each([E(body(3.9), [U(0, (4, 0, z))]), E(body(3.5), [U(0, (5, 0, z))], noconfirm=True), E(body(3.5), [U(0, (5, 0, 5))]), E(body(3.5))]))
    ys, v, y = [], 0.42, 0.0
    while True:
        y += v; v = (v - 0.08) * 0.98
        if y <= 1 and v < 0: ys.append(1.0); break
        ys.append(y)
    sc("n5_body_jump", "A jumping player clicks the cell under itself in every tick: it is filled in the first tick after the feet were reported at or above its top, and the player lands on it.", W, [],
       [J(*body(3.5)), hot(*B6), settle(body(3.5))] + each([E((3.5, h, 3.5), [U(0, (3, 0, z), pitch=90)], ground=h == 1.0) for h in ys] + [E((3.5, 1, 3.5)), E((3.5, 1, 3.5))]))
