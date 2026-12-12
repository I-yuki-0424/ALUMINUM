//! Stances (the owner's pipeline, 2026-12-12; plan file version 2): for every step of an area the feet cell the bot stands in when it
//! does the step, chosen before work starts so that the bot moves as little as possible.
//!
//! Per area, the steps run as a list schedule over the area's queue (the global order restricted to the area, `areas::queues`): the
//! queue's first undone step (the head) may always go, and any other step of the area may go early when every predecessor it has in
//! the graph is done and it waits for no other area (its seam list is empty). Such a pull cannot deadlock the seams: everything it
//! depends on is already done, so any prefix another area waits for still holds only steps that come before it in a linear extension
//! (the seams are recomputed from the new positions by `areas::seams`). Among the steps that may go, the one with the lowest queue index
//! that is legal from the current stance goes. When none is, the bot moves: the candidate stances are the feet cells that reach the
//! head, the ready steps nearest the bot and the lowest ready steps, standable now; each scores the steps it covers (legal from it, up to
//! `COVER_CAP`) less `W_DIST` per block walked and `W_MID` per block away from the area's middle (so the sweep ends toward the middle;
//! the bot starts at the area's farthest column from it). When no standable cell covers anything, a pillar of temporary blocks is raised
//! in a column the area owns (`areas::Split`), and taken down from the top before the bot leaves the column.
//!
//! Legal from stance `f` for a step on cell `c` (`legal`): the feet and head cells are free (or passable: wire, rails, torches ...) and
//! are not `c`; the bot stands on the ground (feet y 0: flat ground at y -1) or on a standing block of its own area that has a top to
//! stand on; the clicked point (the face between `c` and its click neighbour, or `c`'s centre) is within `REACH` of the eye, on `c`'s
//! side of the face, and no standing block lies on the line between them; a block placed beside the bot leaves it a way out. Another
//! area's blocks: never stood on, never a feet or head cell (it may come later), opaque from their place in the global order on.

use super::areas::{seams, Areas, Split};
use super::edges::{add, Cell, Graph, Model, Step, FACES};
use super::planfile::{AreaStats, FStep};
use super::static_order::{Click, Order};
use super::difficulty::{DIG, PLACE, WALK};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Eye to clicked point (build/place.rs, build/job.rs: the client picks up to 4.5 from the eye).
pub const REACH: f64 = 4.4;
pub const EYE: f64 = 1.62;
/// Sneaking at the edge of the feet cell toward a free neighbour: the eye moves this far toward it (the body keeps 0.1 on the block)
/// and drops to the sneaking height.
pub const EDGE: f64 = 0.7;
pub const SNEAK_EYE: f64 = 1.27;
/// Ready steps within this many blocks of the bot are scored when it moves.
const NEAR: i32 = 12;
const COVER_CAP: usize = 64;
/// Seconds a step covered from a stance is worth when the next stance is scored (a covered step saves a later move).
const V_COVER: f64 = 0.8;
/// Seconds per block a stance is pulled toward the area's middle (the sweep ends there).
const W_MID: f64 = 0.03;
/// An access temporary costs its place and its dig.
const TEMP_S: f64 = PLACE + DIG;
/// The walk search goes on this many seconds past the first stance it finds, and pops at most BUDGET nodes (BUDGET_FAR when the
/// first search finds none).
const SLACK: f64 = 4.0;
const BUDGET: usize = 4_000;
const BUDGET_FAR: usize = 150_000;

const FLOOR: u8 = 1;
const PASS: u8 = 2;
const SEE: u8 = 4;

fn fluid(n: &str) -> bool {
    n == "water" || n == "lava" || n == "bubble_column"
}

/// The body may stand in a cell holding this block.
pub fn passable(n: &str) -> bool {
    n == "air"
        || n == "light"
        || n == "redstone_wire"
        || n == "tripwire"
        || n == "tripwire_hook"
        || n == "lever"
        || n == "ladder"
        || n == "vine"
        || n.ends_with("torch")
        || n.ends_with("rail")
        || n.ends_with("_button")
        || n.ends_with("_pressure_plate")
        || n.ends_with("_sign")
        || n.ends_with("_banner")
        || n.ends_with("carpet")
}

/// A bot can stand on top of this block.
pub fn floor(n: &str) -> bool {
    !(passable(n)
        || fluid(n)
        || n.contains("fence")
        || n.ends_with("_wall")
        || n.contains("pane")
        || n == "iron_bars"
        || n == "chain"
        || n == "end_rod"
        || n.contains("door")
        || n == "lightning_rod"
        || n == "pointed_dripstone"
        || n.contains("bamboo")
        || n == "cactus"
        || n.contains("campfire")
        || n.ends_with("_head")
        || n.ends_with("skull")
        || n.contains("candle")
        || n.contains("flower_pot")
        || n.contains("lantern")
        || n == "powder_snow"
        || n == "cobweb")
}

/// A line of sight passes through this block (flat or not solid).
pub fn see_through(n: &str) -> bool {
    fluid(n)
        || n == "air"
        || n == "light"
        || n == "redstone_wire"
        || n == "tripwire"
        || n.ends_with("rail")
        || n.ends_with("carpet")
        || n.ends_with("_pressure_plate")
}

fn class(n: &str) -> u8 {
    (if floor(n) { FLOOR } else { 0 })
        | (if passable(n) { PASS } else { 0 })
        | (if see_through(n) { SEE } else { 0 })
}

fn eye(f: Cell) -> [f64; 3] {
    [f[0] as f64 + 0.5, f[1] as f64 + EYE, f[2] as f64 + 0.5]
}

/// The eye of a bot sneaking at the edge of feet cell f toward the horizontal direction d.
pub fn edge_eye(f: Cell, d: Cell) -> [f64; 3] {
    [
        f[0] as f64 + 0.5 + EDGE * d[0] as f64,
        f[1] as f64 + SNEAK_EYE,
        f[2] as f64 + 0.5 + EDGE * d[2] as f64,
    ]
}

/// The clicked point of a step on `c`: the centre of the face toward its click neighbour, or `c`'s centre.
pub fn point(c: Cell, face: Option<u8>) -> [f64; 3] {
    let mut p = [c[0] as f64 + 0.5, c[1] as f64 + 0.5, c[2] as f64 + 0.5];
    if let Some(f) = face {
        let d = FACES[f as usize];
        for k in 0..3 {
            p[k] += 0.5 * d[k] as f64;
        }
    }
    p
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

pub fn cdist(a: Cell, b: Cell) -> f64 {
    (((a[0] - b[0]).pow(2) + (a[1] - b[1]).pow(2) + (a[2] - b[2]).pow(2)) as f64).sqrt()
}

/// Reach, side and line of sight from feet cell `f` to the step on `c` (`face`); `blocked(v)`: a standing opaque block in v.
pub fn sight(f: Cell, c: Cell, face: Option<u8>, blocked: &dyn Fn(Cell) -> bool) -> bool {
    sight_from(eye(f), c, face, blocked)
}

/// As `sight`, from the eye point e.
pub fn sight_from(e: [f64; 3], c: Cell, face: Option<u8>, blocked: &dyn Fn(Cell) -> bool) -> bool {
    let p = point(c, face);
    if dist(e, p) > REACH {
        return false;
    }
    if let Some(fc) = face {
        let d = FACES[fc as usize];
        let s: f64 = (0..3).map(|k| (e[k] - p[k]) * d[k] as f64).sum();
        if s > -0.01 {
            return false;
        }
    }
    // voxel walk (Amanatides-Woo) from the eye's cell to the point: the line enters `c` before the face, or ends in it
    let mut v = [
        e[0].floor() as i32,
        e[1].floor() as i32,
        e[2].floor() as i32,
    ];
    let dvec = [p[0] - e[0], p[1] - e[1], p[2] - e[2]];
    let mut step = [0i32; 3];
    let mut tmax = [f64::INFINITY; 3];
    let mut tdelta = [f64::INFINITY; 3];
    for k in 0..3 {
        if dvec[k] > 0.0 {
            step[k] = 1;
            tmax[k] = ((v[k] + 1) as f64 - e[k]) / dvec[k];
            tdelta[k] = 1.0 / dvec[k];
        } else if dvec[k] < 0.0 {
            step[k] = -1;
            tmax[k] = (v[k] as f64 - e[k]) / dvec[k];
            tdelta[k] = -1.0 / dvec[k];
        }
    }
    for _ in 0..64 {
        if v == c {
            return true;
        }
        let k = if tmax[0] <= tmax[1] && tmax[0] <= tmax[2] {
            0
        } else if tmax[1] <= tmax[2] {
            1
        } else {
            2
        };
        if tmax[k] >= 1.0 - 1e-9 {
            return true;
        }
        v[k] += step[k];
        tmax[k] += tdelta[k];
        if v != c && blocked(v) {
            return false;
        }
    }
    true
}

/// Who holds a cell over the global order: a blueprint cell or a temporary block of the static order.
#[derive(Clone, Copy)]
struct Occ {
    area: u16,
    on: u32,
    off: u32,
    cls: u8,
    temp: bool,
}

/// A dense grid over the box plus a margin: the occupant of every cell.
struct World {
    lo: Cell,
    dim: [i32; 3],
    grid: Vec<u32>,
    occ: Vec<Occ>,
}

const MARGIN: i32 = 10;

impl World {
    fn new(m: &Model, g: &Graph, o: &Order, rank: &[u32], area: &[u16], ar: &Areas) -> World {
        let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
        for c in &m.cells {
            for k in 0..3 {
                lo[k] = lo[k].min(c[k]);
                hi[k] = hi[k].max(c[k]);
            }
        }
        if m.cells.is_empty() {
            (lo, hi) = ([0; 3], [0; 3]);
        }
        let lo = [lo[0] - MARGIN, 0, lo[2] - MARGIN];
        let dim = [
            hi[0] + MARGIN + 1 - lo[0],
            hi[1] + MARGIN + 1,
            hi[2] + MARGIN + 1 - lo[2],
        ];
        let mut w = World {
            lo,
            dim,
            grid: vec![u32::MAX; (dim[0] as usize) * (dim[1] as usize) * (dim[2] as usize)],
            occ: Vec::with_capacity(m.cells.len()),
        };
        for (i, c) in m.cells.iter().enumerate() {
            let on = rank[g.place[i] as usize];
            w.occ.push(Occ {
                area: area[i],
                on,
                off: u32::MAX,
                cls: class(m.name(i as u32)),
                temp: false,
            });
            if let Some(s) = w.slot(*c) {
                w.grid[s] = i as u32;
            }
        }
        for &n in &o.seq {
            match g.nodes[n as usize] {
                Step::Temp(c, rail) => {
                    let Some(s) = w.slot(c) else { continue };
                    // the area whose queue holds the temporary (a pillar or bridge of the static order has no cell of its own)
                    let a = match ar.pos.get(n as usize) {
                        Some(&(a, _)) if a != u16::MAX => a,
                        _ => g.cell_of(n).map_or(u16::MAX, |i| area[i as usize]),
                    };
                    if w.grid[s] == u32::MAX {
                        w.grid[s] = w.occ.len() as u32;
                        w.occ.push(Occ {
                            area: a,
                            on: rank[n as usize],
                            off: u32::MAX,
                            cls: class(if rail { "rail" } else { "stone" }),
                            temp: true,
                        });
                    }
                }
                Step::Untemp(c, _) => {
                    if let Some(s) = w.slot(c) {
                        let id = w.grid[s];
                        if id != u32::MAX && w.occ[id as usize].temp {
                            let oc = &mut w.occ[id as usize];
                            oc.off = if oc.off == u32::MAX {
                                rank[n as usize]
                            } else {
                                oc.off.max(rank[n as usize])
                            };
                        }
                    }
                }
                _ => {}
            }
        }
        w
    }

    fn slot(&self, c: Cell) -> Option<usize> {
        let (x, y, z) = (c[0] - self.lo[0], c[1] - self.lo[1], c[2] - self.lo[2]);
        if x < 0 || y < 0 || z < 0 || x >= self.dim[0] || y >= self.dim[1] || z >= self.dim[2] {
            return None;
        }
        Some(((x as usize * self.dim[1] as usize) + y as usize) * self.dim[2] as usize + z as usize)
    }

    fn at(&self, c: Cell) -> Option<u32> {
        self.slot(c)
            .map(|s| self.grid[s])
            .filter(|&v| v != u32::MAX)
    }
}

/// What an item of an area's new sequence is: a graph node, an access temporary of the stance plan (T on, U off, with its click face),
/// or a walk waypoint (W: the bot passes this feet cell; emitted where its route turns, so the stances' straight-line distances add up
/// to the route walked).
#[derive(Clone, Copy, Debug)]
enum Item {
    Node(u32),
    Access(char, Cell, Option<u8>),
    Walk,
}

/// A step's action as the stance plan sees it.
#[derive(Clone, Copy)]
struct Task {
    kind: char,
    c: Cell,
    face: Option<u8>,
}

impl Task {
    fn places(&self) -> bool {
        matches!(self.kind, 'P' | 'B' | 'T' | 'R')
    }
}

fn task_of(m: &Model, g: &Graph, o: &Order, n: u32) -> Task {
    let (kind, c) = match g.nodes[n as usize] {
        Step::Place(i) => ('P', m.cells[i as usize]),
        Step::Bucket(i) => ('B', m.cells[i as usize]),
        Step::Fill(i) => ('F', m.cells[i as usize]),
        Step::Temp(c, rail) => (if rail { 'R' } else { 'T' }, c),
        Step::Untemp(c, rail) => (if rail { 'Q' } else { 'U' }, c),
        Step::Gate => ('G', [0, 0, 0]),
    };
    let face = match o.click.get(n as usize) {
        Some(Click::Face(f)) if matches!(kind, 'P' | 'B' | 'T' | 'R') => Some(*f),
        _ => None,
    };
    Task { kind, c, face }
}

/// Read-only context shared by the area threads.
struct Ctx<'a> {
    m: &'a Model,
    g: &'a Graph,
    o: &'a Order,
    w: World,
    rank: Vec<u32>,
    succ: Vec<Vec<u32>>,
    unmet0: Vec<u32>,
    /// gates with no predecessor: done from the start
    free_gates: Vec<u32>,
    ar: &'a Areas,
    split: &'a Split,
    /// cells an access temporary may never take (`banned`)
    ban: HashSet<Cell>,
}

/// Cells an access temporary may not take: the static order's no-temp cells (an observer's watched cell, beside redstone, beside
/// scaffolding), derived and free cells, every face neighbour of a rail, a fluid, a waterlogged block or a redstone part (a dirt block
/// there conducts power or changes a rail's shape), and the cell under a gravity block.
fn banned(m: &Model, g: &Graph) -> HashSet<Cell> {
    let mut b: HashSet<Cell> = g.no_temp.iter().chain(g.soft_no_temp.iter()).copied().collect();
    b.extend(m.derived.keys().copied());
    b.extend(m.free.iter().copied());
    for (i, c) in m.cells.iter().enumerate() {
        let n = m.name(i as u32);
        if super::plan::redstone(n)
            || n.ends_with("rail")
            || fluid(n)
            || n == "scaffolding"
            || m.source(i as u32)
            || m.logged(i as u32)
        {
            for d in FACES {
                b.insert(add(*c, d));
            }
        }
        if n.ends_with("sand")
            || n == "gravel"
            || n.ends_with("concrete_powder")
            || n.ends_with("anvil")
        {
            b.insert(add(*c, [0, -1, 0]));
        }
    }
    b
}

/// The per-area state of the stance plan.
struct Run<'c, 'a> {
    x: &'c Ctx<'a>,
    a: u16,
    /// per occupant id: 0 not yet, 1 standing, 2 removed (own area only)
    st: Vec<u8>,
    /// the access temporaries standing, in the order they were placed (taken down last in, first out at the area's end)
    access: Vec<Cell>,
    access_set: HashSet<Cell>,
}

const H4: [Cell; 4] = [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];

/// The FACES index of direction d.
fn face_of(d: Cell) -> u8 {
    FACES.iter().position(|f| *f == d).unwrap_or(0) as u8
}

impl Run<'_, '_> {
    fn standing(&self, id: u32, r: u32) -> bool {
        let oc = &self.x.w.occ[id as usize];
        if oc.area == self.a {
            self.st[id as usize] == 1
        } else {
            oc.on < r && r < oc.off
        }
    }

    fn opaque(&self, v: Cell, r: u32) -> bool {
        if v[1] < 0 || self.access_set.contains(&v) {
            return true;
        }
        match self.x.w.at(v) {
            Some(id) => self.x.w.occ[id as usize].cls & SEE == 0 && self.standing(id, r),
            None => false,
        }
    }

    /// The body may be in v now (and v is not another area's blueprint cell).
    fn free(&self, v: Cell, r: u32) -> bool {
        if v[1] < 0 || self.access_set.contains(&v) {
            return false;
        }
        match self.x.w.at(v) {
            None => true,
            Some(id) => {
                let oc = &self.x.w.occ[id as usize];
                if oc.area != self.a && !oc.temp {
                    return false;
                }
                !self.standing(id, r) || oc.cls & PASS != 0
            }
        }
    }

    fn floor_under(&self, f: Cell, r: u32) -> bool {
        if f[1] == 0 {
            return true;
        }
        let b = add(f, [0, -1, 0]);
        if self.access_set.contains(&b) {
            return true;
        }
        match self.x.w.at(b) {
            Some(id) => {
                let oc = &self.x.w.occ[id as usize];
                oc.area == self.a && oc.cls & FLOOR != 0 && self.standing(id, r)
            }
            None => false,
        }
    }

    fn standable(&self, f: Cell, r: u32) -> bool {
        f[1] >= 0 && self.free(f, r) && self.free(add(f, [0, 1, 0]), r) && self.floor_under(f, r)
    }

    /// An access temporary may take c: a cell no blueprint block and no temporary of the static order ever holds, nor the two cells
    /// above it (the walk on it stays open for the whole build), in a column of this area, not `banned`.
    fn allowed(&self, c: Cell) -> bool {
        let w = &self.x.w;
        c[1] >= 0
            && w.at(c).is_none()
            && w.at(add(c, [0, 1, 0])).is_none()
            && w.at(add(c, [0, 2, 0])).is_none()
            && !self.access_set.contains(&c)
            && self.x.split.at(c[0], c[2]) == self.a
            && !self.x.ban.contains(&c)
    }

    /// Legal from f for the task t (at global rank r), standability of f checked by the caller: from the eye over the feet cell's
    /// centre, or sneaking at the edge toward a free neighbour (`edge_eye`: the body overhangs that neighbour).
    fn reaches(&self, f: Cell, t: &Task, r: u32) -> bool {
        let head = add(f, [0, 1, 0]);
        if t.places() && (t.c == f || t.c == head) {
            return false;
        }
        let p = point(t.c, t.face);
        if dist(eye(f), p) > REACH + EDGE + 0.01 {
            return false;
        }
        let blocked = |v: Cell| self.opaque(v, r);
        let mut ok = sight(f, t.c, t.face, &blocked);
        if !ok {
            for d in H4 {
                let n = add(f, d);
                let nh = add(n, [0, 1, 0]);
                if n == t.c || nh == t.c || !self.free(n, r) || !self.free(nh, r) {
                    continue;
                }
                if sight_from(edge_eye(f, d), t.c, t.face, &blocked) {
                    ok = true;
                    break;
                }
            }
        }
        if !ok {
            return false;
        }
        // a block placed beside the body must leave a way out
        if t.places()
            && (t.c[1] == f[1] || t.c[1] == f[1] + 1)
            && (t.c[0] - f[0]).abs() + (t.c[2] - f[2]).abs() == 1
        {
            let out = H4.iter().any(|d| {
                let n = add(f, *d);
                let nh = add(n, [0, 1, 0]);
                n != t.c && nh != t.c && self.free(n, r) && self.free(nh, r)
            });
            if !out {
                return false;
            }
        }
        true
    }

    fn apply(&mut self, t: &Task) {
        if let Some(id) = self.x.w.at(t.c) {
            if self.x.w.occ[id as usize].area == self.a {
                match t.kind {
                    'P' | 'B' | 'T' | 'R' => {
                        if self.st[id as usize] == 0 {
                            self.st[id as usize] = 1;
                        }
                    }
                    'U' | 'Q' => self.st[id as usize] = 2,
                    _ => {}
                }
            }
        }
    }
}

/// A node of the walk search: a feet cell, the seconds to get there, and the access blocks placed on the way in (at most two: a stair
/// step over open air needs the block under it first).
struct SNode {
    c: Cell,
    cost: f64,
    parent: u32,
    built: [Option<(Cell, u8)>; 2],
    /// the nearest ancestor (or self) that placed blocks
    vlink: u32,
}

const NONE: u32 = u32::MAX;

fn vhas(nodes: &[SNode], i: u32, c: Cell) -> bool {
    let mut j = if nodes[i as usize].built[0].is_some() {
        i
    } else {
        nodes[i as usize].vlink
    };
    while j != NONE {
        let n = &nodes[j as usize];
        if n.built.iter().flatten().any(|b| b.0 == c) {
            return true;
        }
        j = n.vlink;
    }
    false
}

/// Best-first search over the bot's cell graph from `from` (walk: a neighbour on the same level, one up with the head clear, a drop
/// of up to 3; with `build`, also a bridge block under a level neighbour, placed from the edge, and a stair block, the cell under it
/// first when that is air). Every node popped goes to `eval` (Some(score): a stance); the search ends `SLACK` seconds after the first
/// stance, or after `budget` nodes. Returns the nodes and the best stance's index.
fn search(
    run: &Run,
    from: Cell,
    r: u32,
    build: bool,
    budget: usize,
    eval: &mut dyn FnMut(Cell, f64) -> Option<f64>,
) -> Option<(Vec<SNode>, u32)> {
    let mut nodes = vec![SNode {
        c: from,
        cost: 0.0,
        parent: NONE,
        built: [None, None],
        vlink: NONE,
    }];
    let mut best_at: HashMap<Cell, f64> = HashMap::new();
    best_at.insert(from, 0.0);
    let mut closed: HashSet<Cell> = HashSet::new();
    let mut heap: BinaryHeap<Reverse<(u64, u32)>> = BinaryHeap::new();
    heap.push(Reverse((0, 0)));
    let mut best: Option<(f64, u32)> = None;
    let mut first: Option<f64> = None;
    let mut pops = 0usize;
    let up = [0, 1, 0];
    let down = [0, -1, 0];
    while let Some(Reverse((_, i))) = heap.pop() {
        let (f, cost) = (nodes[i as usize].c, nodes[i as usize].cost);
        if !closed.insert(f) {
            continue;
        }
        pops += 1;
        if pops > budget || first.is_some_and(|c| cost > c + SLACK) {
            break;
        }
        if let Some(s) = eval(f, cost) {
            first.get_or_insert(cost);
            if best.is_none_or(|b| s > b.0) {
                best = Some((s, i));
            }
        }
        let mut next: Vec<(Cell, f64, [Option<(Cell, u8)>; 2])> = Vec::new();
        {
            let vh = |c: Cell| vhas(&nodes, i, c);
            let free = |c: Cell| run.free(c, r) && !vh(c);
            let floor = |c: Cell| run.floor_under(c, r) || vh(add(c, down));
            let head_clear = free(add(f, [0, 2, 0]));
            for d in H4 {
                let n = add(f, d);
                let n1 = add(n, up);
                if free(n) && free(n1) {
                    if floor(n) {
                        next.push((n, WALK, [None, None]));
                        continue;
                    }
                    let mut dropped = false;
                    for k in 1..=3 {
                        let m = [n[0], n[1] - k, n[2]];
                        if m[1] < 0 || !free(m) {
                            break;
                        }
                        if floor(m) {
                            next.push((m, WALK + 0.05 * k as f64, [None, None]));
                            dropped = true;
                            break;
                        }
                    }
                    if !dropped && build && f[1] > 0 {
                        let b = add(n, down);
                        if run.allowed(b) && !vh(b) {
                            next.push((
                                n,
                                WALK + TEMP_S,
                                [Some((b, face_of([-d[0], 0, -d[2]]))), None],
                            ));
                        }
                    }
                }
                if head_clear {
                    let u2 = add(n1, up);
                    if free(n1) && free(u2) {
                        if floor(n1) {
                            next.push((n1, WALK * 1.5, [None, None]));
                        } else if build && free(n) && run.allowed(n) && !vh(n) {
                            let nb = add(n, down);
                            if floor(n) {
                                next.push((n1, WALK * 1.5 + TEMP_S, [Some((n, 0)), None]));
                            } else if f[1] > 0 && run.allowed(nb) && !vh(nb) {
                                next.push((
                                    n1,
                                    WALK * 1.5 + 2.0 * TEMP_S,
                                    [Some((nb, face_of([-d[0], 0, -d[2]]))), Some((n, 0))],
                                ));
                            }
                        }
                    }
                }
            }
        }
        let vl = if nodes[i as usize].built[0].is_some() {
            i
        } else {
            nodes[i as usize].vlink
        };
        for (c2, dc, built) in next {
            if closed.contains(&c2) {
                continue;
            }
            let nc = cost + dc;
            if best_at.get(&c2).is_some_and(|&b| b <= nc) {
                continue;
            }
            best_at.insert(c2, nc);
            let k = nodes.len() as u32;
            nodes.push(SNode {
                c: c2,
                cost: nc,
                parent: i,
                built,
                vlink: vl,
            });
            heap.push(Reverse(((nc * 1000.0) as u64, k)));
        }
    }
    best.map(|(_, i)| (nodes, i))
}

/// Walk the found route: its access blocks become T steps (stance: the cell the bot stands in when it places them), its turns W steps.
fn commit(run: &mut Run, out: &mut AreaOut, nodes: &[SNode], i: u32) -> Cell {
    let mut path = Vec::new();
    let mut j = i;
    while j != NONE {
        path.push(j as usize);
        j = nodes[j as usize].parent;
    }
    path.reverse();
    let sub = |a: Cell, b: Cell| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    for w in 1..path.len() {
        let (p, u) = (&nodes[path[w - 1]], &nodes[path[w]]);
        for b in u.built.iter().flatten() {
            out.items.push((Item::Access('T', b.0, Some(b.1)), p.c));
            run.access.push(b.0);
            run.access_set.insert(b.0);
            out.access += 1;
        }
        if w + 1 < path.len() {
            let nx = &nodes[path[w + 1]];
            if nx.built[0].is_none() && sub(u.c, p.c) != sub(nx.c, u.c) {
                out.items.push((Item::Walk, u.c));
                out.waypoints += 1;
            }
        }
    }
    nodes[i as usize].c
}

/// The stance plan of every area: the new per-area sequences with a stance per step, the seams recomputed, the stats.
pub struct Stances {
    pub areas: Areas,
    pub steps: Vec<Vec<FStep>>,
    pub stats: Vec<AreaStats>,
    /// per area, per step: the graph node (None: an access temporary or a waypoint of the stance plan)
    pub nodes: Vec<Vec<Option<u32>>>,
    /// steps no stance reachable by walking was found for (given the nearest cell in reach)
    pub forced: usize,
    /// access temporaries placed (each also taken down: as many U steps)
    pub pillars: usize,
    /// W steps
    pub waypoints: usize,
    /// the static order's temporaries (T and R steps)
    pub order_temps: usize,
}

struct AreaOut {
    items: Vec<(Item, Cell)>,
    forced: usize,
    access: usize,
    waypoints: usize,
}

/// Plan the stances of every area (`threads` areas at a time).
pub fn sequence(
    m: &Model,
    g: &Graph,
    o: &Order,
    area: &[u16],
    ar: &Areas,
    split: &Split,
    threads: usize,
) -> Stances {
    let nn = g.nodes.len();
    let mut rank = vec![u32::MAX; nn];
    for (k, &s) in o.seq.iter().enumerate() {
        rank[s as usize] = k as u32;
    }
    let mut succ: Vec<Vec<u32>> = vec![Vec::new(); nn];
    let mut unmet0 = vec![0u32; nn];
    for (b, ps) in g.preds.iter().enumerate() {
        for (a, _) in ps {
            if rank[*a as usize] < rank[b] {
                succ[*a as usize].push(b as u32);
                unmet0[b] += 1;
            }
        }
    }
    let w = World::new(m, g, o, &rank, area, ar);
    let free_gates: Vec<u32> = (0..nn as u32)
        .filter(|&k| g.nodes[k as usize] == Step::Gate && unmet0[k as usize] == 0)
        .collect();
    let x = Ctx {
        m,
        g,
        o,
        w,
        rank,
        succ,
        unmet0,
        free_gates,
        ar,
        split,
        ban: banned(m, g),
    };
    let n = ar.queues.len();
    let next = AtomicUsize::new(0);
    let outs: Mutex<Vec<Option<AreaOut>>> = Mutex::new((0..n).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..threads.max(1).min(n.max(1)) {
            s.spawn(|| loop {
                let a = next.fetch_add(1, Ordering::Relaxed);
                if a >= n {
                    break;
                }
                let r = plan_area(&x, a as u16);
                if let Ok(mut o) = outs.lock() {
                    o[a] = Some(r);
                }
            });
        }
    });
    let outs: Vec<AreaOut> = outs
        .into_inner()
        .unwrap_or_default()
        .into_iter()
        .map(|o| {
            o.unwrap_or(AreaOut {
                items: Vec::new(),
                forced: 0,
                access: 0,
                waypoints: 0,
            })
        })
        .collect();
    // the seams of the new positions
    let mut pos = vec![(u16::MAX, 0u32); nn];
    let mut q: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (a, out) in outs.iter().enumerate() {
        for (k, (it, _)) in out.items.iter().enumerate() {
            if let Item::Node(nd) = it {
                pos[*nd as usize] = (a as u16, k as u32);
                q[a].push(*nd);
            }
        }
    }
    let areas = seams(g, o, q, pos);
    let mut steps = Vec::with_capacity(n);
    let mut stats = Vec::with_capacity(n);
    let mut nodes = Vec::with_capacity(n);
    let (mut forced, mut pillars, mut waypoints, mut order_temps) = (0, 0, 0, 0);
    for out in &outs {
        let mut v = Vec::with_capacity(out.items.len());
        nodes.push(
            out.items
                .iter()
                .map(|(it, _)| {
                    if let Item::Node(nd) = it {
                        Some(*nd)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>(),
        );
        let (mut walk, mut stances) = (0.0, 0);
        let mut last: Option<Cell> = None;
        let mut last_work: Option<Cell> = None;
        for (it, f) in &out.items {
            let st = match it {
                Item::Node(nd) => {
                    let t = task_of(m, g, o, *nd);
                    if matches!(t.kind, 'T' | 'R') {
                        order_temps += 1;
                    }
                    FStep {
                        kind: t.kind,
                        c: t.c,
                        face: t.face,
                        deps: areas.deps[*nd as usize].clone(),
                        stance: Some(*f),
                    }
                }
                Item::Access(k, c, face) => FStep {
                    kind: *k,
                    c: *c,
                    face: *face,
                    deps: Vec::new(),
                    stance: Some(*f),
                },
                Item::Walk => FStep {
                    kind: 'W',
                    c: *f,
                    face: None,
                    deps: Vec::new(),
                    stance: Some(*f),
                },
            };
            if let Some(l) = last {
                walk += cdist(l, *f);
            }
            last = Some(*f);
            // a stance = a run of work steps from one feet cell (waypoints are not stances)
            if st.kind != 'W' && last_work != Some(*f) {
                stances += 1;
                last_work = Some(*f);
            }
            if st.kind == 'W' {
                last_work = None;
            }
            v.push(st);
        }
        let difficulty = super::schedule::durations(m, &v).iter().sum();
        stats.push(AreaStats {
            steps: v.len(),
            stances,
            walk,
            difficulty,
        });
        steps.push(v);
        forced += out.forced;
        pillars += out.access;
        waypoints += out.waypoints;
    }
    Stances {
        areas,
        steps,
        stats,
        nodes,
        forced,
        pillars,
        waypoints,
        order_temps,
    }
}

fn bucket(c: Cell) -> (i32, i32, i32) {
    (c[0] >> 3, c[1] >> 3, c[2] >> 3)
}

fn plan_area(x: &Ctx, a: u16) -> AreaOut {
    let q = &x.ar.queues[a as usize];
    let tasks: Vec<Task> = q.iter().map(|&n| task_of(x.m, x.g, x.o, n)).collect();
    let mut out = AreaOut {
        items: Vec::with_capacity(q.len() + 16),
        forced: 0,
        access: 0,
        waypoints: 0,
    };
    if q.is_empty() {
        return out;
    }
    let mut run = Run {
        x,
        a,
        st: vec![0; x.w.occ.len()],
        access: Vec::new(),
        access_set: HashSet::new(),
    };
    let mut local: HashMap<u32, u32> = HashMap::with_capacity(q.len());
    for (k, &n) in q.iter().enumerate() {
        local.insert(n, k as u32);
    }
    // the area's middle (x, z) and the start: its column farthest from the middle, on the ground
    let (mut sx, mut sz) = (0.0, 0.0);
    for t in &tasks {
        sx += t.c[0] as f64;
        sz += t.c[2] as f64;
    }
    let mid = [sx / tasks.len() as f64, sz / tasks.len() as f64];
    let dmid = |f: Cell| {
        ((f[0] as f64 + 0.5 - mid[0]).powi(2) + (f[2] as f64 + 0.5 - mid[1]).powi(2)).sqrt()
    };
    let start = tasks
        .iter()
        .map(|t| [t.c[0], 0, t.c[2]])
        .max_by(|p, q| dmid(*p).total_cmp(&dmid(*q)))
        .unwrap_or([0, 0, 0]);
    // readiness: per node its unmet predecessors (only this area's steps and gates ever complete here)
    let mut unmet: HashMap<u32, u32> = HashMap::new();
    let pullable = |k: usize| x.ar.deps[q[k] as usize].is_empty();
    let mut done = vec![false; q.len()];
    let mut ready: BTreeSet<u32> = BTreeSet::new();
    let mut grid: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
    for k in 0..q.len() {
        if x.unmet0[q[k] as usize] == 0 && pullable(k) {
            ready.insert(k as u32);
            grid.entry(bucket(tasks[k].c)).or_default().push(k as u32);
        }
    }
    let mut head = 0usize;
    let mut cur: Cell = start;
    let mut left = q.len();
    // gates with no predecessors complete at once
    let mut gate_stack: Vec<u32> = x.free_gates.clone();
    drain(
        x,
        &mut gate_stack,
        &mut unmet,
        &local,
        &done,
        &mut ready,
        &mut grid,
        &tasks,
        &pullable,
    );
    while left > 0 {
        while head < q.len() && done[head] {
            head += 1;
        }
        // from where the bot stands: the lowest legal step among the head and the ready steps near it
        let r_head = x.rank[q[head] as usize];
        let mut pick: Option<usize> = None;
        if run.standable(cur, r_head) {
            let f = cur;
            let mut best = usize::MAX;
            let consider = |k: usize, best: &mut usize| {
                if k < *best && !done[k] && run.reaches(f, &tasks[k], x.rank[q[k] as usize]) {
                    *best = k;
                }
            };
            consider(head, &mut best);
            let b = bucket(f);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(v) = grid.get(&(b.0 + dx, b.1 + dy, b.2 + dz)) {
                            for &k in v {
                                consider(k as usize, &mut best);
                            }
                        }
                    }
                }
            }
            if best != usize::MAX {
                pick = Some(best);
            }
        }
        let k = match pick {
            Some(k) => k,
            None => match move_to(
                &mut run, &mut out, &tasks, q, head, &ready, &grid, &done, &mut cur, &dmid,
            ) {
                Some(k) => k,
                None => {
                    // nothing legal anywhere the bot can get to: the head from the nearest cell in reach
                    let t = tasks[head];
                    cur = forced_stance(&t, cur);
                    out.forced += 1;
                    head
                }
            },
        };
        out.items.push((Item::Node(q[k]), cur));
        run.apply(&tasks[k]);
        done[k] = true;
        left -= 1;
        if ready.remove(&(k as u32)) {
            if let Some(v) = grid.get_mut(&bucket(tasks[k].c)) {
                v.retain(|&j| j != k as u32);
            }
        }
        gate_stack.push(q[k]);
        drain(
            x,
            &mut gate_stack,
            &mut unmet,
            &local,
            &done,
            &mut ready,
            &mut grid,
            &tasks,
            &pullable,
        );
    }
    // the access temporaries come down last in, first out: the route back is the way up
    let r_end = u32::MAX - 1;
    while let Some(&t) = run.access.last() {
        let task = Task {
            kind: 'U',
            c: t,
            face: None,
        };
        let on_top = add(t, [0, 1, 0]);
        let mut eval = |f: Cell, cost: f64| -> Option<f64> {
            (f != on_top && run.standable(f, r_end) && run.reaches(f, &task, r_end)).then_some(-cost)
        };
        let found = search(&run, cur, r_end, false, BUDGET_FAR, &mut eval);
        match found {
            Some((nodes, i)) => {
                cur = commit(&mut run, &mut out, &nodes, i);
            }
            None => {
                cur = forced_stance(&task, cur);
                out.forced += 1;
            }
        }
        out.items.push((Item::Access('U', t, None), cur));
        run.access.pop();
        run.access_set.remove(&t);
    }
    out
}

/// Count down the successors of the done nodes on the stack (gates that complete go on the stack); steps that become ready and wait
/// for no other area join the ready set.
#[allow(clippy::too_many_arguments)]
fn drain(
    x: &Ctx,
    stack: &mut Vec<u32>,
    unmet: &mut HashMap<u32, u32>,
    local: &HashMap<u32, u32>,
    done: &[bool],
    ready: &mut BTreeSet<u32>,
    grid: &mut HashMap<(i32, i32, i32), Vec<u32>>,
    tasks: &[Task],
    pullable: &dyn Fn(usize) -> bool,
) {
    while let Some(nd) = stack.pop() {
        for &s in &x.succ[nd as usize] {
            let u = unmet.entry(s).or_insert(x.unmet0[s as usize]);
            *u = u.saturating_sub(1);
            if *u == 0 {
                if x.g.nodes[s as usize] == Step::Gate {
                    stack.push(s);
                } else if let Some(&j) = local.get(&s) {
                    if !done[j as usize] && pullable(j as usize) && ready.insert(j) {
                        grid.entry(bucket(tasks[j as usize].c)).or_default().push(j);
                    }
                }
            }
        }
    }
}

/// The nearest feet cell whose eye reaches the task's point (any standability, any route): a forced stance.
fn forced_stance(t: &Task, from: Cell) -> Cell {
    let p = point(t.c, t.face);
    let mut best: Option<(f64, Cell)> = None;
    for dx in -4..=4 {
        for dy in -6..=3 {
            for dz in -4..=4 {
                let f = [
                    p[0].floor() as i32 + dx,
                    (p[1] - EYE).floor() as i32 + dy,
                    p[2].floor() as i32 + dz,
                ];
                if f[1] < 0 || f == t.c || add(f, [0, 1, 0]) == t.c || dist(eye(f), p) > REACH {
                    continue;
                }
                let d = cdist(f, from);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, f));
                }
            }
        }
    }
    best.map_or(t.c, |b| b.1)
}

/// Choose the next stance: the best-scoring cell the bot can walk to (building access blocks on the way where it must), scored by the
/// ready steps it covers less the seconds of the route; returns the step to do from it, or None (cur unchanged).
#[allow(clippy::too_many_arguments)]
fn move_to(
    run: &mut Run,
    out: &mut AreaOut,
    tasks: &[Task],
    q: &[u32],
    head: usize,
    ready: &BTreeSet<u32>,
    grid: &HashMap<(i32, i32, i32), Vec<u32>>,
    done: &[bool],
    cur: &mut Cell,
    dmid: &dyn Fn(Cell) -> f64,
) -> Option<usize> {
    let x = run.x;
    let from = *cur;
    let r = x.rank[q[head] as usize];
    // the steps scored: the head, the ready steps near the bot (nearest 256), the 16 lowest ready steps
    let mut near: Vec<(f64, usize)> = Vec::new();
    let b = bucket(from);
    let rb = NEAR >> 3;
    for dx in -rb..=rb {
        for dy in -rb..=rb {
            for dz in -rb..=rb {
                if let Some(v) = grid.get(&(b.0 + dx, b.1 + dy, b.2 + dz)) {
                    for &k in v {
                        if !done[k as usize] && k as usize != head {
                            near.push((cdist(tasks[k as usize].c, from), k as usize));
                        }
                    }
                }
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(256);
    let mut scored: Vec<usize> = vec![head];
    scored.extend(near.iter().map(|p| p.1));
    let low: Vec<usize> = ready
        .iter()
        .filter(|&&k| k as usize != head)
        .take(16)
        .map(|&k| k as usize)
        .collect();
    for &k in &low {
        if !scored.contains(&k) {
            scored.push(k);
        }
    }
    let mut targets: Vec<usize> = vec![head];
    targets.extend(near.iter().take(8).map(|p| p.1));
    targets.extend(low.iter().take(4));
    // candidate feet cells around the targets
    let mut cands: HashSet<Cell> = HashSet::new();
    for &k in &targets {
        let t = &tasks[k];
        let p = point(t.c, t.face);
        let (y0, y1) = (
            (p[1] - EYE - REACH).floor() as i32,
            (p[1] - EYE + REACH).ceil() as i32,
        );
        for dx in -5..=5 {
            for dz in -5..=5 {
                for y in y0.max(0)..=y1 {
                    let f = [p[0].floor() as i32 + dx, y, p[2].floor() as i32 + dz];
                    if dist(eye(f), p) <= REACH + EDGE {
                        cands.insert(f);
                    }
                }
            }
        }
    }
    let mut firsts: HashMap<Cell, usize> = HashMap::new();
    let found = {
        let run_ro: &Run = run;
        let mut eval = |f: Cell, cost: f64| -> Option<f64> {
            if !cands.contains(&f) {
                return None;
            }
            let e = eye(f);
            let mut n = 0;
            let mut first: Option<usize> = None;
            for &k in &scored {
                let t = &tasks[k];
                if dist(e, point(t.c, t.face)) > REACH + EDGE {
                    continue;
                }
                if run_ro.reaches(f, t, x.rank[q[k] as usize]) {
                    n += 1;
                    if first.is_none_or(|j| k < j) {
                        first = Some(k);
                    }
                    if n >= COVER_CAP {
                        break;
                    }
                }
            }
            let k = first?;
            firsts.insert(f, k);
            Some(n as f64 * V_COVER - cost - W_MID * dmid(f))
        };
        match search(run_ro, from, r, true, BUDGET, &mut eval) {
            Some(v) => Some(v),
            None => search(run_ro, from, r, true, BUDGET_FAR, &mut eval),
        }
    };
    let (nodes, i) = found?;
    let f = commit(run, out, &nodes, i);
    *cur = f;
    firsts.get(&f).copied()
}

/// The independent check of a version 2 plan: per area, its own steps replayed in order with their own standing set (other areas'
/// blocks are not modelled: the planner is stricter there). Every stance must be standable, reach its step (from the eye over the
/// feet cell, or sneaking at an edge over a free neighbour), and be reachable by walking from the stance before it (`walkable`: one
/// up with the head clear, drops of up to 3, over the ground and the area's standing blocks). Returns one line per bad step.
pub fn check(m: &Model, areas: &[Vec<FStep>]) -> Vec<String> {
    let mut bad = Vec::new();
    for (a, q) in areas.iter().enumerate() {
        let own: HashSet<Cell> = q
            .iter()
            .filter(|s| matches!(s.kind, 'P' | 'B'))
            .map(|s| s.c)
            .collect();
        // standing: cell -> class
        let mut st: HashMap<Cell, u8> = HashMap::new();
        let mut prev: Option<Cell> = None;
        for (k, s) in q.iter().enumerate() {
            let Some(f) = s.stance else {
                bad.push(format!("area {a} step {k}: no stance"));
                continue;
            };
            let places = matches!(s.kind, 'P' | 'B' | 'T' | 'R');
            let head = add(f, [0, 1, 0]);
            let body_ok = |v: Cell| v[1] >= 0 && st.get(&v).is_none_or(|c| c & PASS != 0);
            let mut why = Vec::new();
            if f[1] < 0 {
                why.push("feet under the ground");
            }
            if places && (f == s.c || head == s.c) {
                why.push("in the body");
            }
            if !body_ok(f) || !body_ok(head) {
                why.push("feet or head blocked");
            }
            let floor = |v: Cell| v[1] == 0 || st.get(&add(v, [0, -1, 0])).is_some_and(|c| c & FLOOR != 0);
            if !floor(f) {
                why.push("nothing to stand on");
            }
            if let Some(p) = prev {
                if p != f && !walkable(p, f, &body_ok, &floor) {
                    why.push("no walk from the stance before");
                }
            }
            prev = Some(f);
            if s.kind != 'W' {
                let face = if places { s.face } else { None };
                let blocked = |v: Cell| v[1] < 0 || st.get(&v).is_some_and(|c| c & SEE == 0);
                let seen = sight(f, s.c, face, &blocked)
                    || H4.iter().any(|d| {
                        let n = add(f, *d);
                        let nh = add(n, [0, 1, 0]);
                        n != s.c
                            && nh != s.c
                            && body_ok(n)
                            && body_ok(nh)
                            && sight_from(edge_eye(f, *d), s.c, face, &blocked)
                    });
                if !seen {
                    why.push("out of reach or sight");
                }
                if let Some(fc) = face {
                    let k2 = add(s.c, FACES[fc as usize]);
                    if own.contains(&k2) && !st.contains_key(&k2) {
                        why.push("click neighbour not standing");
                    }
                }
            }
            if !why.is_empty() {
                bad.push(format!(
                    "area {a} step {k} {} {:?} stance {f:?}: {}",
                    s.kind,
                    s.c,
                    why.join(", ")
                ));
            }
            match s.kind {
                'P' | 'B' => {
                    let cl = m.at(s.c).map_or(class("stone"), |i| class(m.name(i)));
                    st.entry(s.c).or_insert(cl);
                }
                'T' | 'R' => {
                    st.insert(
                        s.c,
                        if s.kind == 'R' {
                            class("rail")
                        } else {
                            class("stone")
                        },
                    );
                }
                'U' | 'Q' => {
                    st.remove(&s.c);
                }
                _ => {}
            }
        }
    }
    bad
}

/// A walk from feet cell `p` to `f` (breadth first, up to 20,000 cells): level, one up with the head clear, drops of up to 3.
fn walkable(p: Cell, f: Cell, body_ok: &dyn Fn(Cell) -> bool, floor: &dyn Fn(Cell) -> bool) -> bool {
    let mut seen: HashSet<Cell> = HashSet::new();
    let mut q = std::collections::VecDeque::new();
    seen.insert(p);
    q.push_back(p);
    while let Some(c) = q.pop_front() {
        if c == f {
            return true;
        }
        if seen.len() > 20_000 {
            return false;
        }
        let up = [0, 1, 0];
        let head_clear = body_ok(add(c, [0, 2, 0]));
        for d in H4 {
            let n = add(c, d);
            let n1 = add(n, up);
            let mut nexts: Vec<Cell> = Vec::new();
            if body_ok(n) && body_ok(n1) {
                if floor(n) {
                    nexts.push(n);
                } else {
                    for k in 1..=3 {
                        let m = [n[0], n[1] - k, n[2]];
                        if !body_ok(m) {
                            break;
                        }
                        if floor(m) {
                            nexts.push(m);
                            break;
                        }
                    }
                }
            } else if head_clear && body_ok(n1) && body_ok(add(n1, up)) && floor(n1) {
                nexts.push(n1);
            }
            for v in nexts {
                if seen.insert(v) {
                    q.push_back(v);
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_plan2_reach_and_sight() {
        let none = |_: Cell| false;
        // a block two cells in front on the ground, clicked on the ground: in reach from beside it
        assert!(sight([0, 0, 0], [2, 0, 0], Some(0), &none));
        // too far
        assert!(!sight([0, 0, 0], [6, 0, 0], Some(0), &none));
        // the face looks away: clicking the east face of [1,0,0]'s west neighbour... a cell east of the bot clicked on its east side
        assert!(sight([0, 0, 0], [2, 0, 0], Some(5), &none));
        assert!(!sight([5, 0, 0], [2, 0, 0], Some(5), &none));
        // a wall between eye and point
        let wall = |v: Cell| v[0] == 1;
        assert!(!sight([0, 0, 0], [3, 0, 0], Some(0), &wall));
        // removal of a block (its centre): the cell itself is not in the way
        let it = |v: Cell| v == [2, 1, 0];
        assert!(sight([0, 0, 0], [2, 1, 0], None, &it));
    }

    #[test]
    fn order_plan2_name_classes() {
        assert!(floor("stone") && !passable("stone") && !see_through("stone"));
        assert!(
            passable("redstone_wire") && !floor("redstone_wire") && see_through("redstone_wire")
        );
        assert!(passable("wall_torch") && !floor("oak_fence") && !floor("water"));
        assert!(floor("hopper") && floor("oak_slab"));
    }

    use super::super::edges::tests::bp;
    use super::super::{areas, make2, planfile};

    fn ok_plan(mk: &super::super::Made2) {
        ok_plan_forced(mk, 0.0);
    }

    /// `forced`: the share of steps that may go without a legal stance (each one is also an illegal stance for `check`, and the steps
    /// done from it before the bot moves on may be too)
    fn ok_plan_forced(mk: &super::super::Made2, forced: f64) {
        let bad = check(&mk.model, &mk.file.areas);
        let steps: usize = mk.file.areas.iter().map(Vec::len).sum();
        assert!(
            mk.stances.forced as f64 <= forced * steps as f64,
            "{}",
            mk.line
        );
        assert!(
            bad.len() <= mk.stances.forced * 11 / 10 + mk.stances.forced.min(1) * 10,
            "{} illegal stances, {} forced: {:?}",
            bad.len(),
            mk.stances.forced,
            &bad[..bad.len().min(10)]
        );
        let text = planfile::write(&mk.file);
        let p = planfile::read(&text).unwrap();
        assert_eq!(p.version, 2);
        assert_eq!(p.areas, mk.file.areas, "the file reads back as written");
        // the executor's own reader (build/line/plan.rs) takes the file: bots, steps, stances
        let e = crate::build::line::plan::read(&text).unwrap();
        assert_eq!(
            (e.version, e.bots, e.areas.len()),
            (2, mk.file.bots, mk.file.areas.len())
        );
        for (ea, q) in e.areas.iter().zip(&mk.file.areas) {
            assert_eq!(ea.steps.len(), q.len());
            for (es, s) in ea.steps.iter().zip(q) {
                assert_eq!(
                    (es.c, es.stance, &es.deps),
                    (s.c, Some(s.stance.unwrap_or(s.c)), &s.deps)
                );
            }
        }
        assert_eq!(p.stats.len(), mk.file.stats.len());
        for (a, b) in p.stats.iter().zip(&mk.file.stats) {
            assert!(
                a.steps == b.steps && a.stances == b.stances && (a.walk - b.walk).abs() <= 0.051,
                "{a:?} {b:?}"
            );
        }
        for seed in 0..4 {
            super::super::verify::interleave(
                &p,
                seed,
                (seed > 0).then_some((seed % p.areas.len() as u64) as u16),
            )
            .unwrap();
        }
    }

    #[test]
    fn order_plan2_equal_split_by_cells_not_box() {
        // a heavy tower in one corner and a thin floor: the box would give the tower one area
        let mut cells: Vec<([i32; 3], &str, &[(&str, &str)])> = Vec::new();
        for x in 0..12 {
            for z in 0..12 {
                cells.push(([x, 0, z], "stone", &[]));
            }
        }
        for y in 1..8 {
            for x in 0..4 {
                for z in 0..4 {
                    cells.push(([x, y, z], "stone", &[]));
                }
            }
        }
        let m = Model::new(&bp(&cells));
        for n in [2usize, 3, 4] {
            let (area, sp) = areas::equal(&m, n);
            let mut per = vec![0usize; n];
            for (i, a) in area.iter().enumerate() {
                per[*a as usize] += 1;
                assert_eq!(
                    sp.at(m.cells[i][0], m.cells[i][2]),
                    *a,
                    "a column is in one area"
                );
            }
            let mean = m.cells.len() as f64 / n as f64;
            for p in &per {
                assert!((*p as f64 - mean).abs() / mean <= 0.30, "{n}: {per:?}");
            }
        }
    }

    #[test]
    fn order_plan2_v1_still_reads() {
        let t = "AIPORDER 1\nsize 1 1 1\nsummary x\ntemp_block dirt\narea 0 1 0 0 0 0\nP 0 0 0 0\nend\n";
        let p = planfile::read(t).unwrap();
        assert_eq!((p.version, p.areas[0][0].stance), (1, None));
        let t2 = "AIPORDER 2\nsize 1 1 1\nbots 1\nsummary x\ntemp_block dirt\narea 0 1 0 0 0 0\nP 0 0 0 0 1 0 0 0:3\nstats steps=1 stances=1 walk=0.0 difficulty=0.0\nend\n";
        let p = planfile::read(t2).unwrap();
        assert_eq!(
            (
                p.version,
                p.bots,
                p.areas[0][0].stance,
                p.areas[0][0].deps.clone()
            ),
            (2, 1, Some([1, 0, 0]), vec![(0, 3)])
        );
        // written back with the trailer as a comment (the executor's reader skips it); the bare old form above still reads
        let t3 = t2.replace("\nstats ", "\n# stats ");
        assert_eq!(planfile::write(&p), t3);
        assert_eq!(planfile::read(&t3).unwrap().stats.len(), 1);
        assert!(crate::build::line::plan::read(&t3).is_ok());
        assert!(planfile::read("AIPORDER 3\n").is_err());
    }

    #[test]
    fn order_plan2_walls_and_floor_get_legal_stances() {
        // a 6 x 6 floor with 3-high walls: every step has a standable stance in reach and sight
        let mut cells: Vec<([i32; 3], &str, &[(&str, &str)])> = Vec::new();
        for x in 0..6 {
            for z in 0..6 {
                cells.push(([x, 0, z], "stone", &[]));
                if x == 0 || z == 0 || x == 5 || z == 5 {
                    for y in 1..4 {
                        cells.push(([x, y, z], "oak_planks", &[]));
                    }
                }
            }
        }
        let mk = make2(&bp(&cells), 2, "dirt", 2);
        ok_plan(&mk);
        assert!(
            mk.stances.stats.iter().all(|s| s.stances * 2 <= s.steps),
            "{}",
            mk.line
        );
    }

    #[test]
    fn order_plan2_a_high_block_gets_a_pillar_taken_down_after() {
        // a block at y 7 on a stone column: the bot cannot reach its top from the ground
        let cells: Vec<([i32; 3], &str, &[(&str, &str)])> =
            (0..8).map(|y| ([5, y, 5], "stone", &[][..])).collect();
        let mk = make2(&bp(&cells), 1, "dirt", 1);
        ok_plan(&mk);
        let q = &mk.file.areas[0];
        let t = q
            .iter()
            .filter(|s| s.kind == 'T' && s.stance == Some(s.c))
            .count();
        let u = q
            .iter()
            .filter(|s| s.kind == 'U' && s.stance == Some(add(s.c, [0, 1, 0])))
            .count();
        assert!(t > 0 && t == u, "pillar up {t}, down {u}");
    }

    /// CI-build (tests/fixtures/CI-build.litematic) for 4 bots, areas by dependency depth: a legal stance for every step (`check`),
    /// the file round trip, interleavings without deadlock, a schedule with no stuck step and finite numbers. The main storage targets
    /// (spread 10 %, blocked 2 %) are measured in docs/proposed/build-order/unit-plan.md, not asserted here: CI-build is one tall machine.
    #[test]
    fn order_plan2_ci_build() {
        let buf = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/CI-build.litematic"
        ))
        .unwrap();
        let b = crate::work::jobs::litematic::read(&buf, false).unwrap();
        let mk = make2(&b, 4, "dirt", 4);
        eprintln!("PLAN2 {}", mk.line);
        assert_eq!(mk.file.areas.len(), 4);
        assert!(mk.area.iter().all(|&a| a < 4));
        assert!(super::super::static_order::honours(&mk.graph, &mk.order).is_empty());
        assert_eq!(mk.sched.stuck, 0, "{}", mk.line);
        assert!(mk.sched.finish_s.is_finite() && mk.sched.finish_s > 0.0);
        assert!(
            mk.difficulty.iter().all(|d| *d > 0.0),
            "{:?}",
            mk.difficulty
        );
        // CI-build's flying machine hangs 40 blocks up on temporaries: a few steps get no legal stance (forced, reported)
        ok_plan_forced(&mk, 0.03);
        // the equal split stays available as the baseline
        let eq = super::super::make2_with(
            &b,
            4,
            "dirt",
            4,
            super::super::Opts2 {
                equal: true,
                ..Default::default()
            },
        );
        eprintln!("PLAN2 {}", eq.line);
        ok_plan_forced(&eq, 0.03);
    }
}
