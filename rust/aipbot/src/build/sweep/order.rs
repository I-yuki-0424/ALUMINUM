//! Order (step 5 of the sweep planner): features into strokes and a plan for `bots` bodies.
//!
//! Lanes with the same ends form a group; a stroke runs over a group's whole range and places whole lanes of it. The state of a cross-section
//! is the set of lanes placed. A pass is a running lane (feet y, c) with a floor and headroom, and the set of lanes it can place:
//!
//! - every lane is in reach all the way through the body's cell at its lead (`world::span`), out of the body's own cells, and touches something;
//! - what must stand before it (the planner's hard edges over the whole blueprint) stands already, or goes out earlier in the same pass: the
//!   leads solve `lead(a) >= lead(b) + offset` (`leads`);
//! - at most nine items, and a click that gives the state (`click::aims`).
//!
//! The pass with the most cells per metre is taken, lanes that other lanes wait for or that carry a body counting more. A pass may not close the
//! last running lane an open lane can be placed from; when nothing else is left, the one that costs least is taken and the lanes it closes off
//! go to the rest.
//!
//! The plan is then checked (`verify`): a lane with a fault goes to the rest, with all that waits for it, and the plan is made again.

pub mod click;
#[cfg(test)]
mod tests;
pub mod world;

use super::analyze::{self as A, Lanes};
use super::types::{After, Axis, Click, Features, Floor, Plan, Stroke, Touch};
use super::verify::{self, Report};
use crate::build::sequence::edges::{add, Cell, FACES};
use crate::build::state::St;
use crate::work::jobs::blueprint::Blueprint;
use click::{Aim, Near};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use world::{span, World};

/// Across and above / below the feet: how far a hit point can be at all.
const SIDE: i32 = 4;
const BELOW: i32 = -2;
const ABOVE: i32 = 5;
/// Metres a stroke costs beyond its length (the way to its start, the hotbar).
const FIXED: f64 = 12.0;
/// What a temporary block costs, in placed cells: as long as anything else can be done, and when nothing else is left.
const TEMP_COST: [f64; 3] = [16.0, 2.0, 0.5];
/// The longest period of a stroke.
const PERIOD: i32 = 36;
/// Plans made at most while the check finds faults.
const ROUNDS: usize = 14;
/// Passes looked at in full per choice.
const LOOK: usize = 6;

/// A lane as the order stage sees it.
struct L {
    axis: Axis,
    from: i32,
    to: i32,
    y: i32,
    c: i32,
    period: i32,
    bundle: u32,
    level: u16,
    group: usize,
    /// per phase: the state (index into `World::info`)
    cells: Vec<Option<u16>>,
    blocks: usize,
    /// a body runs on it / through it, at every position
    walk: bool,
    pass: bool,
    head: bool,
    /// lanes of the group it waits for: (lane, own phase, the other's offset along the axis)
    near: Vec<(u32, i32, i32)>,
    /// the lanes of `near`, each once, itself left out
    pre: Vec<u32>,
    /// other lanes it waits for, whole
    far: Vec<u32>,
    /// other lanes wait for it
    wanted: usize,
    /// the lanes it waited for at first, and how many open ones wait for it
    all: Vec<u32>,
    users: usize,
}

impl L {
    /// Is the lane where a body on `run` is itself? Then it is filled behind the body.
    fn behind(&self, run: Run) -> bool {
        !self.pass && self.c == run.1 && (0..2).contains(&(self.y - run.0))
    }
    /// Nothing waits for the lane: its last two cells, under the body at the end of the run, may be left to the rest.
    fn last(&self) -> bool {
        self.users == 0 && self.to - self.from >= 12
    }
}

/// What was found out about a line of cells, and when ([`Vers::tick`]).
type Known<K, V> = Mutex<HashMap<K, (u32, V)>>;

/// When the cells of every line of the grid last changed, in pieces of [`SEG`] cells: what was found out along a line holds until then.
struct Vers {
    size: [i32; 3],
    tick: u32,
    /// per axis: (y, cross, piece)
    at: [Vec<u32>; 2],
    /// the last change of a cell too far off the grid to have a line
    far: u32,
}
const SEG: i32 = 16;
/// Cells around the grid that have lines, too.
const PAD: i32 = 8;

impl Vers {
    fn new(size: [i32; 3]) -> Vers {
        let n = |a: usize, c: usize| {
            ((size[1] + 2 * PAD) * (size[c] + 2 * PAD) * ((size[a] + 2 * PAD) / SEG + 1)) as usize
        };
        Vers {
            size,
            tick: 0,
            at: [vec![0; n(0, 2)], vec![0; n(2, 0)]],
            far: 0,
        }
    }
    fn slot(&self, axis: Axis, p: i32, y: i32, c: i32) -> Option<usize> {
        let (a, k) = if axis == Axis::X { (0, 2) } else { (2, 0) };
        let (p, y, c) = (p + PAD, y + PAD, c + PAD);
        let (np, ny, nc) = (
            self.size[a] + 2 * PAD,
            self.size[1] + 2 * PAD,
            self.size[k] + 2 * PAD,
        );
        ((0..np).contains(&p) && (0..ny).contains(&y) && (0..nc).contains(&c))
            .then(|| ((y * nc + c) * (np / SEG + 1) + p / SEG) as usize)
    }
    fn changed(&mut self, c: Cell) {
        let t = self.tick;
        for (i, axis, p, q) in [(0, Axis::X, c[0], c[2]), (1, Axis::Z, c[2], c[0])] {
            match self.slot(axis, p, c[1], q) {
                Some(k) => self.at[i][k] = t,
                None => self.far = t,
            }
        }
    }
    /// The last change on these lines from `from` to `to`.
    fn last(&self, axis: Axis, from: i32, to: i32, ys: [i32; 2], cs: [i32; 2]) -> u32 {
        let v = &self.at[usize::from(axis == Axis::Z)];
        let mut out = self.far;
        for y in ys[0]..=ys[1] {
            for c in cs[0]..=cs[1] {
                let a = if axis == Axis::X { 0 } else { 2 };
                let hi = self.size[a] + PAD - 1;
                let (f, t) = (from.clamp(-PAD, hi), to.clamp(-PAD, hi));
                // (a line off the grid: its changes are in `far`)
                if let (Some(f), Some(t)) = (self.slot(axis, f, y, c), self.slot(axis, t, y, c)) {
                    out = v[f..=t].iter().fold(out, |m, x| m.max(*x));
                }
            }
        }
        out
    }
}

struct G {
    /// found out earlier, per running lane: nothing in the way, what is under it, could a floor be there, the strip it needs
    alive: Known<Run, bool>,
    floor: Known<Run, Option<Floor>>,
    ever: Known<Run, bool>,
    strips: Known<Run, Option<Vec<bool>>>,
    axis: Axis,
    from: i32,
    to: i32,
    lanes: Vec<u32>,
    /// the lanes at (y, c)
    at: HashMap<(i32, i32), u32>,
    wave: usize,
}

/// A running lane of a group.
type Run = (i32, i32);

/// A pass before it is worked out: upper bound of its worth, running lane, floor, direction, lanes, access column, strip.
type Idea = (f64, Run, Floor, i32, Vec<u32>, Vec<Cell>, Vec<bool>);

#[derive(Clone)]
struct Pass {
    group: usize,
    feet: Run,
    dir: i32,
    floor: Floor,
    jump: bool,
    /// temporaries: the strip under the body, and what its start stands on
    strip: Vec<bool>,
    column: Vec<Cell>,
    period: i32,
    /// (lane, phase, lead, aim, touch), in the order within a slice
    clicks: Vec<(u32, i32, i32, Aim, Touch)>,
    lanes: Vec<u32>,
    score: f64,
}

/// [`Planner::touches`] of one lane in one direction, and the tick it was found at.
type Found = Mutex<(u32, Vec<Option<Touch>>)>;

struct Planner<'a> {
    w: &'a World,
    ls: Vec<L>,
    gs: Vec<G>,
    temp: String,
    /// how many threads look at the groups ([`Planner::look_all`])
    threads: usize,
    /// per grid cell: placed
    placed: Vec<bool>,
    /// per grid cell: a temporary block; `temps` has all of them
    tmp: Vec<bool>,
    temps: BTreeSet<Cell>,
    /// cells bodies ran through so far: no column may stand there
    ran: std::collections::HashSet<Cell>,
    done: Vec<bool>,
    ban: Vec<bool>,
    /// is `best` what the group has now?
    seen: Vec<bool>,
    best: Vec<Option<Pass>>,
    /// the same for the later stages (1: temporaries cheap; 2: other lanes may be closed off too): what the groups would do, until something changes near them
    late: [Vec<Option<Option<Pass>>>; 2],
    boxes: Vec<([i32; 2], [i32; 2], [i32; 2])>,
    vers: Vers,
    /// per (lane, direction): [`Planner::touches`] as found last
    touch: Vec<[Found; 2]>,
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
/// What `m` knows of `k` if nothing has changed since (`last`), else `f` again.
fn known<V: Clone>(m: &Known<Run, V>, k: Run, last: u32, tick: u32, f: impl FnOnce() -> V) -> V {
    if let Some((t, v)) = lk(m).get(&k) {
        if *t >= last {
            return v.clone();
        }
    }
    let v = f();
    lk(m).insert(k, (tick, v.clone()));
    v
}

fn lcm(a: i32, b: i32) -> i32 {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    a / x * b
}

impl<'a> Planner<'a> {
    fn new(
        w: &'a World,
        f: &Features,
        lanes: &Lanes,
        temp: &str,
        ban: &[bool],
        threads: usize,
    ) -> Planner<'a> {
        let mut ls: Vec<L> = Vec::new();
        let mut gs: Vec<G> = Vec::new();
        let mut index: BTreeMap<(u8, i32, i32), usize> = BTreeMap::new();
        for (id, &(bi, l)) in lanes.list.iter().enumerate() {
            let b = &f.bundles[bi as usize];
            let lane = &b.lanes[l as usize];
            let key = (u8::from(b.axis == Axis::Z), b.from, b.to);
            let group = *index.entry(key).or_insert_with(|| {
                gs.push(G {
                    axis: b.axis,
                    from: b.from,
                    to: b.to,
                    lanes: Vec::new(),
                    at: HashMap::new(),
                    wave: 0,
                    alive: Mutex::default(),
                    floor: Mutex::default(),
                    ever: Mutex::default(),
                    strips: Mutex::default(),
                });
                gs.len() - 1
            });
            gs[group].lanes.push(id as u32);
            gs[group].at.insert((lane.y, lane.c), id as u32);
            let per = i32::from(b.period);
            let cells: Vec<Option<u16>> = (0..per)
                .map(|ph| {
                    let p = b.from + (ph - b.from).rem_euclid(per);
                    // a block in a gap of the pattern is another lane's
                    A::state_at(b, l as usize, p)?;
                    w.g.at(A::cell(b.axis, p, lane.y, lane.c)).checked_sub(1)
                })
                .collect();
            let of = |f: &dyn Fn(&world::Info) -> bool, none: bool| {
                cells
                    .iter()
                    .all(|s| s.map_or(none, |s| f(&w.info[s as usize])))
            };
            ls.push(L {
                axis: b.axis,
                from: b.from,
                to: b.to,
                y: lane.y,
                c: lane.c,
                period: per,
                bundle: b.id,
                level: b.level,
                group,
                blocks: A::lane_blocks(b, l as usize),
                walk: of(&|i| i.walk, false),
                pass: of(&|i| i.pass, true),
                head: cells.iter().flatten().any(|s| w.info[*s as usize].head),
                cells,
                near: Vec::new(),
                pre: Vec::new(),
                far: Vec::new(),
                wanted: 0,
                all: Vec::new(),
                users: 0,
            });
        }
        let mut ban = ban.to_vec();
        // what waits for what
        for id in 0..ls.len() {
            let (mut near, mut far) = (BTreeSet::new(), BTreeSet::new());
            let l = &ls[id];
            for p in l.from..=l.to {
                if l.cells[p.rem_euclid(l.period) as usize].is_none() {
                    continue;
                }
                let Some(k) = w.g.index(A::cell(l.axis, p, l.y, l.c)) else {
                    continue;
                };
                // water is a bucket's work, an upper door half the lower one's
                let i = w.of(k);
                if w.logged[k] || i.is_none_or(|i| i.item.is_none()) && w.made_by(k).is_none() {
                    ban[id] = true;
                }
                if let Some(low) = w.made_by(k) {
                    match lanes.owner[low] {
                        A::NONE => ban[id] = true,
                        o => {
                            far.insert(o);
                        }
                    }
                }
                for &q in w.before(k) {
                    let o = lanes.owner[q as usize];
                    if o == A::NONE {
                        ban[id] = true;
                        continue;
                    }
                    if ls[o as usize].group == l.group {
                        let off = A::along(l.axis, w.cell(q as usize)).0 - p;
                        near.insert((o, p.rem_euclid(l.period), off));
                    } else {
                        far.insert(o);
                    }
                }
            }
            let mut pre: Vec<u32> = near
                .iter()
                .map(|n| n.0)
                .filter(|o| *o != id as u32)
                .collect();
            pre.dedup();
            ls[id].pre = pre;
            ls[id].near = near.into_iter().collect();
            ls[id].far = far.into_iter().collect();
        }
        for id in 0..ls.len() {
            let mut on: BTreeSet<u32> = ls[id].near.iter().map(|n| n.0).collect();
            on.extend(&ls[id].far);
            on.remove(&(id as u32));
            for o in on {
                ls[o as usize].wanted += 1;
                ls[id].all.push(o);
            }
        }
        let boxes = gs
            .iter()
            .map(|g| {
                let (mut y, mut c) = ([i32::MAX, i32::MIN], [i32::MAX, i32::MIN]);
                for &l in &g.lanes {
                    let l = &ls[l as usize];
                    y = [y[0].min(l.y), y[1].max(l.y)];
                    c = [c[0].min(l.c), c[1].max(l.c)];
                }
                (y, c, [g.from, g.to])
            })
            .collect();
        let n = gs.len();
        let mut p = Planner {
            w,
            done: vec![false; ls.len()],
            ls,
            gs,
            temp: temp.to_string(),
            threads,
            placed: vec![false; w.g.ids.len()],
            tmp: vec![false; w.g.ids.len()],
            temps: BTreeSet::new(),
            ran: Default::default(),
            ban,
            seen: vec![false; n],
            best: (0..n).map(|_| None).collect(),
            late: [
                (0..n).map(|_| None).collect(),
                (0..n).map(|_| None).collect(),
            ],
            boxes,
            vers: Vers::new(w.g.size),
            touch: Vec::new(),
        };
        p.touch = p.ls.iter().map(|_| Default::default()).collect();
        p.spread();
        for id in (0..p.ls.len()).filter(|id| !p.ban[*id]) {
            for o in p.ls[id].all.clone() {
                p.ls[o as usize].users += 1;
            }
        }
        p
    }

    /// What waits for a lane in the rest goes to the rest.
    fn spread(&mut self) {
        loop {
            let mut more = false;
            for i in 0..self.ls.len() {
                if self.ban[i] || self.done[i] {
                    continue;
                }
                let l = &self.ls[i];
                let gone = |o: u32| self.ban[o as usize] && !self.done[o as usize];
                if l.pre.iter().any(|o| gone(*o)) || l.far.iter().any(|o| gone(*o)) {
                    self.ban[i] = true;
                    more = true;
                }
            }
            if !more {
                return;
            }
        }
    }

    fn open(&self, l: u32) -> bool {
        !self.done[l as usize] && !self.ban[l as usize]
    }
    fn put_temp(&mut self, c: Cell) {
        if let Some(k) = self.w.g.index(c) {
            self.tmp[k] = true;
        }
        self.vers.changed(c);
        self.temps.insert(c);
    }
    /// Something stands in the cell (the ground counts).
    fn stands(&self, c: Cell) -> bool {
        c[1] < 0
            || match self.w.g.index(c) {
                Some(k) => self.placed[k] || self.tmp[k],
                None => self.temps.contains(&c),
            }
    }
    fn sturdy(&self, c: Cell, face: usize) -> bool {
        c[1] < 0
            || match self.w.g.index(c) {
                Some(k) => {
                    self.tmp[k]
                        || self.placed[k] && self.w.of(k).is_some_and(|i| i.sturdy >> face & 1 == 1)
                }
                None => self.temps.contains(&c),
            }
    }
    fn walkable(&self, c: Cell) -> bool {
        c[1] < 0
            || match self.w.g.index(c) {
                Some(k) => self.tmp[k] || self.placed[k] && self.w.of(k).is_some_and(|i| i.walk),
                None => self.temps.contains(&c),
            }
    }
    /// A body passes: nothing there now, or something it runs through.
    fn clear(&self, c: Cell) -> bool {
        c[1] >= 0
            && match self.w.g.index(c) {
                Some(k) => {
                    !self.tmp[k] && (!self.placed[k] || self.w.of(k).is_some_and(|i| i.pass))
                }
                None => !self.temps.contains(&c),
            }
    }

    /// Is the running lane (y, c) open over the group's whole range?
    fn alive(&self, g: &G, (y, c): Run) -> bool {
        let last = self.vers.last(g.axis, g.from, g.to, [y, y + 1], [c, c]);
        known(&g.alive, (y, c), last, self.vers.tick, || {
            (g.from..=g.to).all(|p| (0..2).all(|h| self.clear(A::cell(g.axis, p, y + h, c))))
        })
    }

    /// What a body would stand on along (y, c): now, or None.
    fn floor_now(&self, g: &G, (y, c): Run) -> Option<Floor> {
        if y == 0 {
            return Some(Floor::Ground);
        }
        let last = self.vers.last(g.axis, g.from, g.to, [y - 1, y - 1], [c, c]);
        known(&g.floor, (y, c), last, self.vers.tick, || {
            (g.from..=g.to)
                .all(|p| self.walkable(A::cell(g.axis, p, y - 1, c)))
                .then_some(Floor::Built)
        })
    }
    /// Could a floor ever be there: blocks of the blueprint, or room for a temporary strip?
    fn floor_ever(&self, g: &G, (y, c): Run) -> bool {
        y == 0
            || known(&g.ever, (y, c), 0, 0, || {
                (g.from..=g.to).all(|p| {
                    let q = A::cell(g.axis, p, y - 1, c);
                    match self.w.g.index(q) {
                        Some(k) => match self.w.of(k) {
                            Some(i) => i.walk,
                            None => !self.w.no_temp[k],
                        },
                        None => true,
                    }
                })
            })
    }
    /// A strip under the running lane: per phase of its own period, is a temporary needed? None: it cannot be laid, or nothing is missing.
    fn strip(&self, g: &G, (y, c): Run) -> Option<Vec<bool>> {
        if y == 0 {
            return None;
        }
        let last = self.vers.last(g.axis, g.from, g.to, [y - 1, y - 1], [c, c]);
        known(&g.strips, (y, c), last, self.vers.tick, || {
            self.strip_now(g, (y, c))
        })
    }
    fn strip_now(&self, g: &G, (y, c): Run) -> Option<Vec<bool>> {
        let mut v = Vec::new();
        for p in g.from..=g.to {
            let q = A::cell(g.axis, p, y - 1, c);
            let stands = self.walkable(q);
            if !stands && (self.stands(q) || self.w.g.index(q).is_some_and(|k| self.w.no_temp[k])) {
                return None;
            }
            v.push(!stands);
        }
        let n = v.len();
        let per = (1..=n.min(PERIOD as usize))
            .find(|k| (*k..n).all(|i| v[i] == v[i - k]))
            .filter(|_| v.contains(&true))?;
        Some(
            (0..per as i32)
                .map(|ph| v[(ph - g.from).rem_euclid(per as i32) as usize])
                .collect(),
        )
    }
    /// Temporaries for a start at `c` (the cell under the feet) in the air: down to the ground, to a block, or from the side.
    fn column(&self, c: Cell) -> Option<Vec<Cell>> {
        if self.walkable(c) {
            return Some(Vec::new());
        }
        let free = |c: Cell| {
            !self.ran.contains(&c) && self.w.g.index(c).is_none_or(|k| !self.w.no_temp[k])
        };
        if !free(c) {
            return None;
        }
        // the shortest chain sideways (at most three blocks off) and down to something that carries it
        let mut from: HashMap<Cell, Cell> = HashMap::from([(c, c)]);
        let mut q = std::collections::VecDeque::from([c]);
        while let Some(x) = q.pop_front() {
            let on = self.stands(add(x, [0, -1, 0]))
                || FACES[2..].iter().any(|d| {
                    let n = add(x, *d);
                    x[1] == c[1] && self.walkable(n) && self.clear(add(n, [0, 1, 0]))
                });
            if on {
                let mut v = vec![x];
                let mut x = x;
                while x != c {
                    x = from[&x];
                    v.push(x);
                }
                v.reverse();
                return Some(v);
            }
            for d in [[0, -1, 0], FACES[2], FACES[3], FACES[4], FACES[5]] {
                let n = add(x, d);
                let off = (n[0] - c[0]).abs() + (n[2] - c[2]).abs();
                if off <= 3 && n[1] >= 0 && free(n) && !self.stands(n) && !from.contains_key(&n) {
                    from.insert(n, x);
                    q.push_back(n);
                }
            }
        }
        None
    }

    /// The running lanes from which `l` is in reach.
    fn runs_for(&self, l: &L) -> Vec<Run> {
        let mut v = Vec::new();
        for y in (l.y - ABOVE).max(0)..=l.y - BELOW {
            for c in l.c - SIDE..=l.c + SIDE {
                let own = l.behind((y, c));
                if own && !l.last() {
                    continue;
                }
                if span(f64::from(l.y - y) + 0.5, l.c - c, false)
                    .is_some_and(|m| m >= i32::from(l.head) + i32::from(own))
                {
                    v.push((y, c));
                }
            }
        }
        v
    }

    /// A click option per lane among what stands: for every phase a face that stands at every position, or an edge; None: nothing.
    fn touches(&self, i: u32, dir: i32) -> Vec<Option<Touch>> {
        let l = &self.ls[i as usize];
        let near = |v: i32| [v - 1, v + 1];
        let last = self
            .vers
            .last(l.axis, l.from - 1, l.to + 1, near(l.y), near(l.c));
        let mut m = lk(&self.touch[i as usize][usize::from(dir > 0)]);
        // (0: never)
        if m.0 == 0 || m.0 <= last {
            *m = (self.vers.tick + 1, self.touches_now(l, dir));
        }
        m.1.clone()
    }
    fn touches_now(&self, l: &L, dir: i32) -> Vec<Option<Touch>> {
        (0..l.period)
            .map(|ph| {
                l.cells[ph as usize]?;
                let first = l.from + (ph - l.from).rem_euclid(l.period);
                let all = |f: &dyn Fn(Cell) -> bool| {
                    let mut p = first;
                    while p <= l.to {
                        if !f(A::cell(l.axis, p, l.y, l.c)) {
                            return false;
                        }
                        p += l.period;
                    }
                    true
                };
                for k in [0usize, 2, 3, 4, 5, 1] {
                    if all(&|c| self.stands(add(c, FACES[k]))) {
                        return Some(Touch::Face(FACES[k]));
                    }
                }
                // the block before it in the same lane, where the lane begins at something
                let back = A::cell(l.axis, -dir, 0, 0);
                let start = if dir > 0 { l.from } else { l.to };
                let full = l.cells.iter().all(Option::is_some);
                if full && self.stands(add(A::cell(l.axis, start, l.y, l.c), back)) {
                    return Some(Touch::Face(back));
                }
                let edge = |c: Cell| {
                    (0..27).any(|i| {
                        i != 13 && self.stands(add(c, [i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1]))
                    })
                };
                if all(&edge) || (full && edge(A::cell(l.axis, start, l.y, l.c))) {
                    return Some(Touch::Edge);
                }
                None
            })
            .collect()
    }

    /// The lanes a pass along `run` can place, before leads, items and clicks: what is in reach, has its predecessors, and touches something.
    fn reachable(
        &self,
        gi: usize,
        run: Run,
        cand: &mut Vec<u32>,
        stand: &HashMap<u32, Vec<Option<Touch>>>,
    ) {
        let g = &self.gs[gi];
        loop {
            let n = cand.len();
            let mut set = vec![false; self.ls.len()];
            for &i in cand.iter() {
                set[i as usize] = true;
            }
            cand.retain(|&i| {
                self.ls[i as usize]
                    .pre
                    .iter()
                    .all(|a| self.done[*a as usize] || set[*a as usize])
            });
            // touching: from what stands outwards
            let mut on = vec![false; self.ls.len()];
            loop {
                let mut more = false;
                for &i in cand.iter() {
                    if on[i as usize] {
                        continue;
                    }
                    let l = &self.ls[i as usize];
                    let st = &stand[&i];
                    let ok = (0..l.period).all(|ph| {
                        l.cells[ph as usize].is_none()
                            || st[ph as usize].is_some()
                            || self.beside(g, run, l, ph, &on).is_some()
                    });
                    if ok {
                        on[i as usize] = true;
                        more = true;
                    }
                }
                if !more {
                    break;
                }
            }
            cand.retain(|i| on[*i as usize]);
            if cand.len() == n {
                break;
            }
        }
    }

    /// A lane of `on` beside (or at an edge of) lane `l` that has a block at every position of the phase.
    fn beside(&self, g: &G, run: Run, l: &L, ph: i32, on: &[bool]) -> Option<(u32, Touch)> {
        const AROUND: [(i32, i32); 8] = [
            (-1, 0),
            (0, -1),
            (0, 1),
            (1, 0),
            (-1, -1),
            (-1, 1),
            (1, -1),
            (1, 1),
        ];
        AROUND.iter().find_map(|&(dy, dc)| {
            let o = *g
                .at
                .get(&(l.y + dy, l.c + dc))
                .filter(|o| on[**o as usize])?;
            let b = &self.ls[o as usize];
            // the lane behind the body ends two cells early
            if b.behind(run) {
                return None;
            }
            let per = lcm(l.period, b.period);
            let mut p = ph;
            while p < per {
                b.cells[(p % b.period) as usize]?;
                p += l.period;
            }
            let t = if dy == 0 || dc == 0 {
                Touch::Face(A::cell(l.axis, 0, dy, dc))
            } else {
                Touch::Edge
            };
            Some((o, t))
        })
    }

    /// Looks at a group again: the best pass from what stands now.
    fn look(&self, gi: usize, stage: usize) -> Option<Pass> {
        let kill = stage == 2;
        let cost = TEMP_COST[stage];
        let g = &self.gs[gi];
        let open: Vec<u32> = g
            .lanes
            .iter()
            .copied()
            .filter(|&l| {
                self.open(l)
                    && self.ls[l as usize]
                        .cells
                        .iter()
                        .flatten()
                        .all(|s| self.w.info[*s as usize].item.is_some())
                    && self.ls[l as usize]
                        .far
                        .iter()
                        .all(|o| self.done[*o as usize])
            })
            .collect();
        if open.is_empty() {
            return None;
        }
        // lanes that have a running lane with a floor already: no strip is laid for them
        let mut served = vec![false; self.ls.len()];
        if stage > 0 {
            let mut known: HashMap<Run, bool> = HashMap::new();
            for &l in g.lanes.iter().filter(|l| self.open(**l)) {
                served[l as usize] = self.runs_for(&self.ls[l as usize]).into_iter().any(|r| {
                    *known
                        .entry(r)
                        .or_insert_with(|| self.floor_now(g, r).is_some() && self.alive(g, r))
                });
            }
        }
        // the bodies of a wave run one way, the next wave comes back
        let want = if (g.wave / 3).is_multiple_of(2) {
            1
        } else {
            -1
        };
        let mut runs: BTreeSet<Run> = BTreeSet::new();
        for &l in &open {
            runs.extend(self.runs_for(&self.ls[l as usize]));
        }
        let temps_of = |strip: &[bool]| -> usize {
            (g.from..=g.to)
                .filter(|p| !strip.is_empty() && strip[p.rem_euclid(strip.len() as i32) as usize])
                .count()
        };
        let mut v: Vec<Idea> = Vec::new();
        let len = f64::from(g.to - g.from + 1);
        let both = [want, -want].map(|dir| {
            open.iter()
                .map(|&l| (l, self.touches(l, dir)))
                .collect::<HashMap<u32, Vec<Option<Touch>>>>()
        });
        for (dir, stand) in [want, -want].into_iter().zip(&both) {
            for &run in &runs {
                if !self.alive(g, run) {
                    continue;
                }
                let start = if dir > 0 { g.from } else { g.to };
                let mut need = None;
                let (floor, mut column, strip) = match self.floor_now(g, run) {
                    Some(f) => (f, Vec::new(), Vec::new()),
                    None => {
                        let under = A::cell(g.axis, start - dir, run.0 - 1, run.1);
                        let head = (1..3).all(|h| self.clear(add(under, [0, h, 0])));
                        let own =
                            g.at.get(&(run.0 - 1, run.1))
                                .is_some_and(|l| open.contains(l) && self.ls[*l as usize].walk);
                        let (f, strip) = if own {
                            (Floor::Own, Vec::new())
                        } else if let Some(s) = self.strip(g, run) {
                            (Floor::Temp, s)
                        } else {
                            continue;
                        };
                        if !head {
                            continue;
                        }
                        need = Some(under);
                        (f, Vec::new(), strip)
                    }
                };
                let mut cand: Vec<u32> = Vec::new();
                for &l in &open {
                    let x = &self.ls[l as usize];
                    let (dy, dc) = (x.y - run.0, x.c - run.1);
                    if dc.abs() > SIDE || !(BELOW..=ABOVE).contains(&dy) {
                        continue;
                    }
                    if x.behind(run) && (!x.last() || stage == 0 && x.walk) {
                        continue;
                    }
                    if span(f64::from(dy) + 0.5, dc, false).is_some_and(|m| m >= i32::from(x.head))
                    {
                        cand.push(l);
                    }
                }
                if cand.is_empty() {
                    continue;
                }
                // a strip serves all that can be placed from it later, too
                let more = if floor == Floor::Temp && stage > 0 {
                    self.promise(g, run, &served)
                } else {
                    0.0
                };
                if let Some(under) = need {
                    // the column takes long to find: only where the pass can be worth its temporaries
                    if self.value(&cand, &run) + more - cost * temps_of(&strip) as f64 <= 0.0 {
                        continue;
                    }
                    let Some(col) = self.column(under) else {
                        continue;
                    };
                    column = col;
                }
                let mut stand2: HashMap<u32, Vec<Option<Touch>>>;
                let stand = if floor == Floor::Temp || !column.is_empty() {
                    // the strip and the column are something to click on
                    stand2 = cand.iter().map(|&l| (l, stand[&l].clone())).collect();
                    for &l in &cand {
                        let x = &self.ls[l as usize];
                        let (dy, dc) = (x.y - run.0 + 1, x.c - run.1);
                        let strip = floor == Floor::Temp && dy.abs() <= 1 && dc.abs() <= 1;
                        let own = floor == Floor::Own && (dy, dc) == (0, 0);
                        if strip || own {
                            let t = if own {
                                Touch::Face(A::cell(g.axis, -dir, 0, 0))
                            } else {
                                Touch::Edge
                            };
                            for s in stand2.get_mut(&l).into_iter().flatten() {
                                s.get_or_insert(t);
                            }
                        }
                    }
                    &stand2
                } else {
                    stand
                };
                self.reachable(gi, run, &mut cand, stand);
                let temps = column.len() + temps_of(&strip);
                let ub = self.value(&cand, &run) + more - cost * temps as f64;
                if !cand.is_empty() && ub > 0.0 {
                    v.push((ub, run, floor, dir, cand, column, strip));
                }
            }
            if !v.is_empty() && !kill {
                break;
            }
        }
        v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(b.3.cmp(&a.3)));
        if v.is_empty() {
            return None;
        }
        let ways = if kill { HashMap::new() } else { self.ways(gi) };
        let mut best: Option<Pass> = None;
        for (full, (ub, run, floor, dir, cand, column, strip)) in v.into_iter().enumerate() {
            if best.as_ref().is_some_and(|b| ub / (len + FIXED) <= b.score)
                || full >= LOOK && best.is_some()
            {
                break;
            }
            let temps = column.len() + temps_of(&strip);
            let more = if floor == Floor::Temp && stage > 0 {
                self.promise(g, run, &served)
            } else {
                0.0
            };
            let stand = &both[usize::from(dir != want)];
            let p = self.pass(
                gi,
                run,
                floor,
                dir,
                cand,
                column,
                strip,
                &ways,
                stand,
                more - cost * temps as f64,
            );
            if let Some(p) = p {
                if p.score > best.as_ref().map_or(0.0, |b| b.score) {
                    best = Some(p);
                }
            }
        }
        best
    }

    /// What placing the lanes is worth, in cells.
    fn value(&self, lanes: &[u32], run: &Run) -> f64 {
        lanes
            .iter()
            .map(|&l| {
                let x = &self.ls[l as usize];
                let w = 1.0
                    + 0.04 * (x.wanted.min(8) as f64)
                    + if x.walk { 0.1 } else { 0.0 }
                    // bottom up
                    - 0.01 * f64::from((x.y - run.0 + 1).clamp(0, 5));
                x.blocks as f64 * w
            })
            .sum()
    }

    /// What else could be placed from this running lane some time, in cells.
    fn promise(&self, g: &G, run: Run, served: &[bool]) -> f64 {
        g.lanes
            .iter()
            .filter(|l| self.open(**l) && !served[**l as usize])
            .map(|l| &self.ls[*l as usize])
            .filter(|l| {
                (l.y, l.c) != run
                    && (l.y, l.c) != (run.0 + 1, run.1)
                    && span(f64::from(l.y - run.0) + 0.5, l.c - run.1, false).is_some()
            })
            .map(|l| l.blocks as f64)
            .sum()
    }

    /// For the open lanes of the groups near `gi`: the running lanes each can still be placed from.
    fn ways(&self, gi: usize) -> HashMap<u32, Vec<Run>> {
        let mut out = HashMap::new();
        let (y, c, r) = self.boxes[gi];
        for (k, g) in self.gs.iter().enumerate() {
            let (oy, oc, or) = self.boxes[k];
            let near = k == gi
                || (g.axis == self.gs[gi].axis
                    && or[0] <= r[1]
                    && r[0] <= or[1]
                    && oy[0] <= y[1] + ABOVE
                    && y[0] <= oy[1] + ABOVE
                    && oc[0] <= c[1] + SIDE
                    && c[0] <= oc[1] + SIDE);
            if !near {
                continue;
            }
            let mut known: HashMap<Run, bool> = HashMap::new();
            for &l in g.lanes.iter().filter(|l| self.open(**l)) {
                let mut v = self.runs_for(&self.ls[l as usize]);
                v.retain(|run| {
                    *known
                        .entry(*run)
                        .or_insert_with(|| self.alive(g, *run) && self.floor_ever(g, *run))
                });
                out.insert(l, v);
            }
        }
        out
    }

    /// Works a pass out: items, what it closes off, leads, clicks. None: nothing is left of it.
    #[allow(clippy::too_many_arguments)]
    fn pass(
        &self,
        gi: usize,
        run: Run,
        floor: Floor,
        dir: i32,
        mut cand: Vec<u32>,
        column: Vec<Cell>,
        strip: Vec<bool>,
        ways: &HashMap<u32, Vec<Run>>,
        stand: &HashMap<u32, Vec<Option<Touch>>>,
        // the promise of the strip less the cost of the temporaries
        bonus: f64,
    ) -> Option<Pass> {
        let g = &self.gs[gi];
        let len = g.to - g.from + 1;
        let mut stand: HashMap<u32, Vec<Option<Touch>>> =
            cand.iter().map(|&l| (l, stand[&l].clone())).collect();
        let temp = floor == Floor::Temp;
        for &l in &cand {
            let x = &self.ls[l as usize];
            let (dy, dc) = (x.y - run.0 + 1, x.c - run.1);
            let t = if floor == Floor::Own && (dy, dc) == (0, 0) {
                Touch::Face(A::cell(g.axis, -dir, 0, 0))
            } else if temp && dy.abs() <= 1 && dc.abs() <= 1 {
                Touch::Edge
            } else {
                continue;
            };
            for s in stand.get_mut(&l).into_iter().flatten() {
                s.get_or_insert(t);
            }
        }
        let must = if floor == Floor::Own {
            Some(*g.at.get(&(run.0 - 1, run.1))?)
        } else {
            None
        };
        let slots = 9 - usize::from(temp);
        for _ in 0..60 {
            self.reachable(gi, run, &mut cand, &stand);
            if cand.is_empty() || must.is_some_and(|m| !cand.contains(&m)) {
                return None;
            }
            // one period for all
            let mut per = strip.len().max(1) as i32;
            let mut by: Vec<u32> = cand.clone();
            by.sort_by_key(|l| std::cmp::Reverse(self.ls[*l as usize].blocks));
            let mut drop: Vec<u32> = Vec::new();
            for l in by {
                let n = lcm(per, self.ls[l as usize].period);
                if n > PERIOD.min(len.max(1)) && n > per {
                    drop.push(l);
                } else {
                    per = n;
                }
            }
            if !drop.is_empty() {
                cand.retain(|l| !drop.contains(l));
                continue;
            }
            // nine items
            let items = |l: u32| {
                self.ls[l as usize]
                    .cells
                    .iter()
                    .flatten()
                    .filter_map(|s| self.w.info[*s as usize].item.as_deref())
            };
            let mut count: BTreeMap<&str, usize> = BTreeMap::new();
            for &l in &cand {
                let of: BTreeSet<&str> = items(l).collect();
                for i in of {
                    *count.entry(i).or_default() += self.ls[l as usize].blocks;
                }
            }
            if count.len() > slots {
                let keep: BTreeSet<&str> = must.map(|m| items(m).collect()).unwrap_or_default();
                let least = count
                    .iter()
                    .filter(|(i, _)| !keep.contains(*i))
                    .min_by_key(|(i, n)| (**n, **i))
                    .map(|(i, _)| *i)?;
                cand.retain(|&l| !items(l).any(|i| i == least));
                continue;
            }
            // no open lane may lose its last running lane
            let out = self.closes(g, &cand, must, ways);
            if !out.is_empty() {
                cand.retain(|l| !out.contains(l));
                continue;
            }
            match self.leads(gi, run, floor, dir, per, &cand, &stand) {
                Err(l) => {
                    if Some(l) == must {
                        return None;
                    }
                    cand.retain(|o| *o != l);
                }
                Ok((clicks, jump)) => {
                    let mut score = self.value(&cand, &run) + bonus;
                    if jump {
                        score *= 1.05;
                    }
                    return Some(Pass {
                        group: gi,
                        feet: run,
                        dir,
                        floor,
                        jump,
                        strip,
                        column,
                        period: per,
                        clicks,
                        lanes: cand,
                        score: score / (f64::from(len) + FIXED),
                    });
                }
            }
        }
        None
    }

    /// The lanes of `set` to leave out, because with them another open lane could not be placed any more.
    fn closes(
        &self,
        g: &G,
        set: &[u32],
        must: Option<u32>,
        ways: &HashMap<u32, Vec<Run>>,
    ) -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        let mut block: HashMap<(i32, i32), u32> = set
            .iter()
            .filter(|l| !self.ls[**l as usize].pass)
            .map(|&l| ((self.ls[l as usize].y, self.ls[l as usize].c), l))
            .collect();
        let mut keys: Vec<&u32> = ways.keys().collect();
        keys.sort_unstable();
        for k in keys {
            let v = &ways[k];
            if v.is_empty() || set.contains(k) {
                continue;
            }
            let o = &self.gs[self.ls[*k as usize].group];
            if o.to < g.from || g.to < o.from {
                continue;
            }
            let by = |r: &Run| [(r.0, r.1), (r.0 + 1, r.1)].map(|x| block.get(&x).copied());
            if v.iter().any(|r| by(r) == [None, None]) {
                continue;
            }
            // the running lane that costs least to keep
            let keep = v
                .iter()
                .filter(|r| !by(r).iter().flatten().any(|l| Some(*l) == must))
                .min_by_key(|r| {
                    by(r)
                        .iter()
                        .flatten()
                        .map(|l| self.ls[*l as usize].blocks)
                        .sum::<usize>()
                });
            for l in keep.into_iter().flat_map(by).flatten() {
                out.insert(l);
            }
            for l in &out {
                let x = &self.ls[*l as usize];
                block.remove(&(x.y, x.c));
            }
        }
        out
    }

    /// Is the lane's block in this phase a straight rail across the lane?
    fn across(&self, l: &L, ph: i32) -> bool {
        let want = if l.axis == Axis::X {
            "north_south"
        } else {
            "east_west"
        };
        l.cells[(ph % l.period) as usize].is_some_and(|s| {
            let st = &self.w.info[s as usize].st;
            st.name.ends_with("rail") && st.prop("shape") == Some(want)
        })
    }

    /// The lead of every click, its aim and its touch. Err: the lane to leave out.
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn leads(
        &self,
        gi: usize,
        run: Run,
        floor: Floor,
        dir: i32,
        per: i32,
        set: &[u32],
        stand: &HashMap<u32, Vec<Option<Touch>>>,
    ) -> Result<(Vec<(u32, i32, i32, Aim, Touch)>, bool), u32> {
        struct N {
            lane: u32,
            ph: i32,
            lo: i32,
            hi: i32,
            lead: i32,
            rank: i32,
            touch: Touch,
            head: bool,
        }
        let g = &self.gs[gi];
        let mut ns: Vec<N> = Vec::new();
        let mut at: HashMap<(u32, i32), usize> = HashMap::new();
        for &l in set {
            let x = &self.ls[l as usize];
            let (dy, dc) = (x.y - run.0, x.c - run.1);
            let Some(m) = span(f64::from(dy) + 0.5, dc, false) else {
                return Err(l);
            };
            let mine = floor == Floor::Own && (dy, dc) == (-1, 0);
            for ph in 0..per {
                let Some(s) = x.cells[(ph % x.period) as usize] else {
                    continue;
                };
                at.insert((l, ph), ns.len());
                let (lo, hi) = if mine {
                    (2, m)
                } else if x.behind(run) {
                    (-m, -2)
                } else {
                    (-m, m)
                };
                if lo > hi {
                    return Err(l);
                }
                ns.push(N {
                    lane: l,
                    ph,
                    lo,
                    hi,
                    lead: lo.max(1.min(hi)),
                    rank: 0,
                    touch: Touch::Edge,
                    head: self.w.info[s as usize].head,
                });
            }
        }
        let yaws = ns.iter().any(|n| n.head);
        // (before, after, offset of the first along the running direction)
        let mut es: BTreeSet<(usize, usize, i32)> = BTreeSet::new();
        for (k, n) in ns.iter().enumerate() {
            let (x, ph) = (&self.ls[n.lane as usize], n.ph);
            for &(a, pb, off) in &x.near {
                if pb != ph.rem_euclid(x.period) || self.done[a as usize] {
                    continue;
                }
                if let Some(&q) = at.get(&(a, (ph + off).rem_euclid(per))) {
                    es.insert((q, k, off * dir));
                }
            }
        }
        // touches: a predecessor beside it, what stands, or a lane of the pass that touches something itself
        let mut on = vec![false; self.ls.len()];
        loop {
            let mut more = false;
            for &l in set {
                if on[l as usize] {
                    continue;
                }
                let x = &self.ls[l as usize];
                let mut found: Vec<(usize, Touch, Option<u32>)> = Vec::new();
                let mut ok = true;
                for ph in 0..per {
                    let Some(&k) = at.get(&(l, ph)) else { continue };
                    let own = ph % x.period;
                    if let Some(t) = stand[&l][own as usize] {
                        found.push((k, t, None));
                    } else if let Some((o, t)) = self.beside(g, run, x, own, &on) {
                        found.push((k, t, Some(o)));
                    } else {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                for (k, t, o) in found {
                    ns[k].touch = t;
                    if let Some(q) = o.and_then(|o| at.get(&(o, ns[k].ph))) {
                        es.insert((*q, k, 0));
                    } else if let Touch::Face(d) = t {
                        let off = A::along(g.axis, d).0;
                        if off != 0 {
                            if let Some(&q) = at.get(&(l, (ns[k].ph + off).rem_euclid(per))) {
                                es.insert((q, k, off * dir));
                            }
                        }
                    }
                }
                on[l as usize] = true;
                more = true;
            }
            if !more {
                break;
            }
        }
        if let Some(&l) = set.iter().find(|l| !on[**l as usize]) {
            return Err(l);
        }
        // a predecessor beside the cell is the better touch: the executor waits for it
        for &(q, k, off) in &es {
            let (a, b) = (&self.ls[ns[q].lane as usize], &self.ls[ns[k].lane as usize]);
            let d = [off * dir, a.y - b.y, a.c - b.c];
            // at the end of the lane the predecessor is not there: something else has to stand
            let ph = ns[k].ph;
            let ends = [
                g.from + (ph - g.from).rem_euclid(per),
                g.to - (g.to - ph).rem_euclid(per),
            ];
            let there = d[0] == 0
                || ends.iter().all(|p| {
                    (g.from..=g.to).contains(&(p + d[0]))
                        || self.stands(A::cell(g.axis, p + d[0], b.y, b.c))
                });
            if d.iter().map(|v| v.abs()).sum::<i32>() == 1 && there {
                ns[k].touch = Touch::Face(A::cell(g.axis, d[0], d[1], d[2]));
            }
        }
        // rails across the lane: a track's inner rails first, and slice by slice, else a rail turns to the one beside it in the last slice
        for &l in set {
            let x = &self.ls[l as usize];
            let side = |d: i32| {
                g.at.get(&(x.y, x.c + d))
                    .copied()
                    .filter(|o| set.contains(o))
            };
            for ph in 0..per {
                let Some(&k) = at.get(&(l, ph)) else { continue };
                if !self.across(x, ph) {
                    continue;
                }
                let run = |d: i32| {
                    let mut n = 0;
                    while g
                        .at
                        .get(&(x.y, x.c + d * (n + 1)))
                        .is_some_and(|o| self.across(&self.ls[*o as usize], ph))
                    {
                        n += 1;
                    }
                    n
                };
                let (a, b) = (run(-1), run(1));
                for d in [-1, 1] {
                    let Some(&q) = side(d).and_then(|o| at.get(&(o, ph))) else {
                        continue;
                    };
                    if !self.across(&self.ls[ns[q].lane as usize], ph) {
                        continue;
                    }
                    // the neighbour's place in the track: is it nearer the middle?
                    let (na, nb) = (a + d, b - d);
                    if na.min(nb) > a.min(b) || (na.min(nb) == a.min(b) && d < 0) {
                        es.insert((q, k, 0));
                        es.insert((k, q, -1));
                    }
                }
            }
        }
        // what comes from farther ahead is clicked before the body, what follows it not before the body is there: due times end at the first
        // and the last cell of the run, and there the order is by cell
        for &(q, k, off) in &es {
            if off > 0 {
                ns[q].lo = ns[q].lo.max(1);
                ns[k].hi = ns[k].hi.min(0);
            }
        }
        for n in &mut ns {
            if n.lo > n.hi {
                return Err(n.lane);
            }
            n.lead = n.lead.clamp(n.lo, n.hi);
        }
        let gap = |q: &N, k: &N, off: i32, wide: bool| {
            off + i32::from(off > 0) + i32::from(wide && q.head && !k.head && yaws)
        };
        let solve = |ns: &mut Vec<N>, wide: bool| -> Result<(), u32> {
            for _ in 0..200 {
                let mut more = false;
                for &(q, k, off) in &es {
                    if q == k {
                        if off >= 0 {
                            return Err(ns[k].lane);
                        }
                        continue;
                    }
                    let want = ns[k].lead + gap(&ns[q], &ns[k], off, wide);
                    if ns[q].lead < want {
                        if want > ns[q].hi {
                            return Err(ns[k].lane);
                        }
                        ns[q].lead = want;
                        more = true;
                    }
                }
                if !more {
                    return Ok(());
                }
            }
            Err(ns[0].lane)
        };
        let mut res = solve(&mut ns, true);
        for wide in [true, false] {
            if res.is_ok() {
                break;
            }
            // everything as late as it goes
            for n in &mut ns {
                n.lead = n.lo;
            }
            res = solve(&mut ns, wide);
        }
        if let Err(l) = res {
            // of the lanes in the knot the own floor stays
            let own = floor == Floor::Own
                && (self.ls[l as usize].y, self.ls[l as usize].c) == (run.0 - 1, run.1);
            let other = es
                .iter()
                .filter(|(q, k, _)| ns[*k].lane == l && ns[*q].lane != l)
                .map(|(q, ..)| ns[*q].lane)
                .next();
            return Err(if own { other.unwrap_or(l) } else { l });
        }
        // the order within a slice: the larger lead first, then what waits for nothing
        for _ in 0..ns.len() {
            let mut more = false;
            for &(q, k, off) in &es {
                if off == 0 && ns[q].lead == ns[k].lead && ns[k].rank <= ns[q].rank {
                    ns[k].rank = ns[q].rank + 1;
                    more = true;
                }
            }
            if !more {
                break;
            }
        }
        let mut order: Vec<usize> = (0..ns.len()).collect();
        order.sort_by_key(|&k| (-ns[k].lead, ns[k].rank, ns[k].lane, ns[k].ph));
        if order.windows(2).any(|w| ns[w[1]].rank as usize > ns.len()) {
            return Err(ns[order[0]].lane);
        }
        // the clicks, with what stands then: the pass itself up to here, at a position in its middle
        let middle = g.from + (g.to - g.from + 1) / 2;
        let base = middle - middle.rem_euclid(per);
        let pos = |ph: i32| {
            let mut p = base + ph;
            if p < g.from {
                p += per;
            } else if p > g.to {
                p -= per;
            }
            p
        };
        let mut place = vec![0usize; ns.len()];
        for (i, &k) in order.iter().enumerate() {
            place[k] = i;
        }
        let mut when: HashMap<(i32, i32), u32> = HashMap::new();
        for &l in set {
            when.insert((self.ls[l as usize].y, self.ls[l as usize].c), l);
        }
        let mut yaw = if floor == Floor::Temp { 0.0 } else { -90.0f32 };
        if let Some(x) = g.lanes.first().map(|l| &self.ls[*l as usize]) {
            if x.axis == Axis::Z {
                yaw = 0.0;
            }
        }
        let mut out = Vec::new();
        for &k in &order {
            let n = &ns[k];
            let x = &self.ls[n.lane as usize];
            let Some(s) = x.cells[(n.ph % x.period) as usize] else {
                continue;
            };
            let info = &self.w.info[s as usize];
            let first = g.from + (n.ph - g.from).rem_euclid(per);
            let last = g.to - (g.to - n.ph).rem_euclid(per);
            let up = |me: Cell, d: Cell| -> bool {
                let c = add(me, d);
                if self.stands(c) {
                    return true;
                }
                let (p, o) = A::along(g.axis, c);
                let Some(&q) = when
                    .get(&(c[1], o))
                    .filter(|_| (g.from..=g.to).contains(&p))
                    .and_then(|l| at.get(&(*l, p.rem_euclid(per))))
                else {
                    return false;
                };
                let off = A::along(g.axis, d).0 * dir;
                let end = if dir > 0 { g.to - p } else { p - g.from };
                if end < 2 && self.ls[ns[q].lane as usize].behind(run) {
                    return false;
                }
                // due earlier: its body step against this one's
                (off - ns[q].lead, off, place[q]) < (-n.lead, 0, place[k])
            };
            let good = |me: Cell, a: &Aim| {
                let near_at = |a: i32, b: i32, c: i32| -> Option<St> {
                    let i = self.w.of(self.w.g.index(add(me, [a, b, c]))?)?;
                    up(me, [a, b, c]).then(|| {
                        click::now(&i.st, &|d| {
                            let d = add([a, b, c], d);
                            d != [0; 3] && up(me, d)
                        })
                    })
                };
                let near_solid = |a: i32, b: i32, c: i32| -> bool {
                    let o = add(me, [a, b, c]);
                    let Some(f) = FACES
                        .iter()
                        .position(|f| [-f[0], -f[1], -f[2]] == [a, b, c])
                    else {
                        return false;
                    };
                    self.sturdy(o, f)
                        || up(me, [a, b, c])
                            && self
                                .w
                                .g
                                .index(o)
                                .and_then(|k| self.w.of(k))
                                .is_some_and(|i| i.sturdy >> f & 1 == 1)
                };
                let near = Near {
                    at: &near_at,
                    solid: &near_solid,
                };
                click::gives(&info.st, info.item.as_deref().unwrap_or(""), a, &near)
            };
            // the same click has to do in the middle and at both ends
            let spots = [pos(n.ph), first, last].map(|p| A::cell(g.axis, p, x.y, x.c));
            let Some(a) = click::aims(&info.st, yaw, &|a| spots.iter().all(|s| good(*s, a))) else {
                return Err(n.lane);
            };
            let dy = f64::from(x.y - run.0) + f64::from(a.cursor[1]);
            if span(dy, x.c - run.1, false).is_none_or(|m| m < n.lead.abs()) {
                return Err(n.lane);
            }
            if info.head {
                yaw = a.yaw;
            }
            out.push((n.lane, n.ph, n.lead, a, n.touch));
        }
        // jumping: three cells free, and everything in reach from up there too
        let free = (g.from..=g.to).all(|p| self.clear(A::cell(g.axis, p, run.0 + 2, run.1)));
        let jump = free
            && g.to - g.from >= 12
            && out.iter().all(|(l, _, lead, a, _)| {
                let x = &self.ls[*l as usize];
                (x.pass || (x.y, x.c) != (run.0 + 2, run.1))
                    && span(
                        f64::from(x.y - run.0) + f64::from(a.cursor[1]),
                        x.c - run.1,
                        true,
                    )
                    .is_some_and(|m| m >= lead.abs())
            });
        Ok((out, jump))
    }

    /// Takes a pass: the cells stand, the stroke is written down.
    fn take(&mut self, p: Pass, id: u32) -> Stroke {
        self.vers.tick += 1;
        let (w, g) = (self.w, &mut self.gs[p.group]);
        g.wave += 1;
        let (from, to) = if p.dir > 0 {
            (g.from, g.to)
        } else {
            (g.to, g.from)
        };
        let axis = g.axis;
        let mut items: Vec<String> = Vec::new();
        let mut kinds: Vec<String> = Vec::new();
        let mut states: Vec<St> = Vec::new();
        let mut clicks: Vec<Click> = Vec::new();
        if !p.strip.is_empty() {
            items.push(self.temp.clone());
            kinds.push(self.temp.clone());
            states.push(St::new(&self.temp, Vec::new()));
            for ph in (0..p.period).filter(|ph| p.strip[*ph as usize % p.strip.len()]) {
                clicks.push(Click {
                    phase: ph as u16,
                    lead: 2,
                    y: p.feet.0 - 1,
                    c: p.feet.1,
                    item: 0,
                    state: 0,
                    face: 1,
                    cursor: [0.5; 3],
                    yaw: 0.0,
                    pitch: 0.0,
                    head: false,
                    touch: Touch::Face(A::cell(axis, -p.dir, 0, 0)),
                });
            }
        }
        for (l, ph, lead, a, touch) in &p.clicks {
            let x = &self.ls[*l as usize];
            let Some(s) = x.cells[(ph % x.period) as usize] else {
                continue;
            };
            let i = &w.info[s as usize];
            let item = i.item.clone().unwrap_or_default();
            let slot = kinds.iter().position(|k| *k == item).unwrap_or_else(|| {
                kinds.push(item);
                items.push(i.st.name.clone());
                kinds.len() - 1
            });
            let state = states.iter().position(|k| *k == i.st).unwrap_or_else(|| {
                states.push(i.st.clone());
                states.len() - 1
            });
            clicks.push(Click {
                phase: *ph as u16,
                lead: *lead as i16,
                y: x.y,
                c: x.c,
                item: slot as u8,
                state: state as u16,
                face: a.face,
                cursor: a.cursor,
                yaw: a.yaw,
                pitch: a.pitch,
                head: i.head,
                touch: *touch,
            });
        }
        let mut per: BTreeMap<u32, usize> = BTreeMap::new();
        for &l in &p.lanes {
            *per.entry(self.ls[l as usize].bundle).or_default() += self.ls[l as usize].blocks;
        }
        let bundle = per
            .iter()
            .max_by_key(|(b, n)| (**n, std::cmp::Reverse(**b)))
            .map_or(0, |(b, _)| *b);
        let level = p
            .lanes
            .iter()
            .map(|l| self.ls[*l as usize].level)
            .max()
            .unwrap_or(0);
        for &l in &p.lanes {
            self.stand_lane(l as usize);
            let x = &self.ls[l as usize];
            if x.behind(p.feet) {
                for q in [to, to - p.dir] {
                    if let Some(k) = self.w.g.index(A::cell(axis, q, x.y, x.c)) {
                        if self.w.of(k).is_some_and(|i| !i.pass) {
                            self.placed[k] = false;
                            self.vers.changed(self.w.cell(k));
                        }
                    }
                }
            }
        }
        for q in from.min(to) - 1..=from.max(to) + 1 {
            for h in 0..2 {
                self.ran.insert(A::cell(axis, q, p.feet.0 + h, p.feet.1));
            }
        }
        for q in p.column {
            self.put_temp(q);
        }
        if !p.strip.is_empty() {
            for q in from.min(to)..=from.max(to) {
                if p.strip[q.rem_euclid(p.strip.len() as i32) as usize] {
                    self.put_temp(A::cell(axis, q, p.feet.0 - 1, p.feet.1));
                }
            }
        }
        // the groups around look again
        for k in self.around(p.group) {
            self.seen[k] = false;
            self.best[k] = None;
            self.late[0][k] = None;
            self.late[1][k] = None;
        }
        Stroke {
            id,
            bundle,
            level,
            axis,
            dir: p.dir as i8,
            from,
            to,
            feet: [p.feet.0, p.feet.1],
            jump: p.jump,
            period: p.period as u16,
            items,
            states,
            clicks,
            floor: p.floor,
            after: Vec::new(),
        }
    }

    /// The groups whose cross-sections come close to this one's (itself too).
    fn around(&self, gi: usize) -> Vec<usize> {
        let axis = self.gs[gi].axis;
        let (y, c, r) = self.boxes[gi];
        (0..self.gs.len())
            .filter(|&k| {
                let (oy, oc, or) = self.boxes[k];
                let (qx, qc) = if self.gs[k].axis == axis {
                    (or, oc)
                } else {
                    (oc, or)
                };
                let near = |a: [i32; 2], b: [i32; 2]| a[0] <= b[1] + 6 && b[0] <= a[1] + 6;
                near(y, oy) && near(r, qx) && near(c, qc)
            })
            .collect()
    }

    fn stand_lane(&mut self, l: usize) {
        self.done[l] = true;
        for o in std::mem::take(&mut self.ls[l].all) {
            self.ls[o as usize].users -= 1;
        }
        for k in self.gs[self.ls[l].group].lanes.clone() {
            let o = &mut self.ls[k as usize];
            if o.pre.contains(&(l as u32)) {
                o.pre.retain(|a| *a as usize != l);
                o.near.retain(|n| n.0 as usize != l);
            }
        }
        let x = &self.ls[l];
        for q in x.from..=x.to {
            if x.cells[q.rem_euclid(x.period) as usize].is_some() {
                if let Some(k) = self.w.g.index(A::cell(x.axis, q, x.y, x.c)) {
                    self.placed[k] = true;
                    self.vers.changed(A::cell(x.axis, q, x.y, x.c));
                }
            }
        }
        // the upper door halves its clicks make
        for o in 0..self.ls.len() {
            let u = &self.ls[o];
            let here = (u.axis, u.from, u.to, u.y, u.c) == (x.axis, x.from, x.to, x.y + 1, x.c);
            if here && !self.done[o] && !self.ban[o] {
                let made = u.cells.iter().flatten().all(|s| {
                    let i = &self.w.info[*s as usize];
                    i.item.is_none() && i.st.prop("half") == Some("upper")
                });
                if made {
                    self.stand_lane(o);
                    return;
                }
            }
        }
    }

    /// Strokes until nothing more can be placed, and the passes they were made of. `before`: the passes of a plan with fewer lanes left out;
    /// they are taken again up to the first with a lane that is out now.
    fn run(&mut self, before: Vec<Pass>) -> (Vec<Stroke>, Vec<Pass>) {
        let mut out: Vec<Stroke> = Vec::new();
        let mut passes: Vec<Pass> = Vec::new();
        for p in before {
            if p.lanes.iter().any(|l| !self.open(*l)) {
                break;
            }
            passes.push(p.clone());
            let s = self.take(p, out.len() as u32 + 1);
            out.push(s);
        }
        loop {
            let todo: Vec<usize> = (0..self.gs.len()).filter(|k| !self.seen[*k]).collect();
            for (k, b) in self.look_all(&todo, 0) {
                self.best[k] = b;
                self.seen[k] = true;
            }
            let mut v: Vec<(f64, usize)> = (0..self.gs.len())
                .filter_map(|k| self.best[k].as_ref().map(|b| (b.score, k)))
                .collect();
            for stage in 1..=2 {
                if !v.is_empty() {
                    break;
                }
                // the one pass that costs least, then back to the first stage
                let todo: Vec<usize> = (0..self.gs.len())
                    .filter(|k| self.late[stage - 1][*k].is_none())
                    .collect();
                for (k, b) in self.look_all(&todo, stage) {
                    self.late[stage - 1][k] = Some(b);
                }
                let best = (0..self.gs.len())
                    .filter_map(|k| {
                        let p = self.late[stage - 1][k].as_ref()?.as_ref()?;
                        (p.score > 0.0).then_some((p.score, k))
                    })
                    .fold(None, |a: Option<(f64, usize)>, b| match a {
                        Some(a) if a.0 >= b.0 => Some(a),
                        _ => Some(b),
                    });
                if let Some((score, k)) = best {
                    self.best[k] = self.late[stage - 1][k].take().flatten();
                    v.push((score, k));
                }
            }
            if v.is_empty() {
                return (out, passes);
            }
            v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            for (_, k) in v {
                if let Some(p) = self.best[k].take() {
                    let id = out.len() as u32 + 1;
                    passes.push(p.clone());
                    let s = self.take(p, id);
                    out.push(s);
                }
            }
        }
    }

    /// [`Planner::look`] at several groups, on several threads; the result does not depend on their number.
    fn look_all(&self, todo: &[usize], stage: usize) -> Vec<(usize, Option<Pass>)> {
        let n = self.threads.max(1);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let me: &Planner = self;
        let mut out: Vec<(usize, Option<Pass>)> = std::thread::scope(|s| {
            let hands: Vec<_> = (0..n.min(todo.len()))
                .map(|_| {
                    s.spawn(|| {
                        let mut v = Vec::new();
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(&k) = todo.get(i) else { return v };
                            v.push((k, me.look(k, stage)));
                        }
                    })
                })
                .collect();
            hands
                .into_iter()
                // (a panic is the whole plan's: which groups this thread had depends on the others)
                .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        });
        out.sort_by_key(|x| x.0);
        out
    }

    /// Why an open lane was not placed; None: it waits for another open lane.
    fn why(&self, i: usize) -> Option<&'static str> {
        let l = &self.ls[i];
        let g = &self.gs[l.group];
        if self.ban[i] {
            return Some("needs a cell of the rest, or had a fault");
        }
        if l.pre.iter().chain(&l.far).any(|o| !self.done[*o as usize]) {
            return None;
        }
        let mut runs = self.runs_for(l);
        runs.retain(|r| self.alive(g, *r));
        Some(if runs.is_empty() {
            "no running lane is open"
        } else if !runs.iter().any(|r| self.floor_now(g, *r).is_some()) {
            "no floor"
        } else if self
            .touches(i as u32, 1)
            .iter()
            .zip(&l.cells)
            .any(|(t, c)| t.is_none() && c.is_some())
        {
            "nothing beside it"
        } else {
            "no click or lead"
        })
    }

    /// The lanes left: a line per reason and block, with all the blocks that wait for such a lane (for the largest one, if for several).
    fn left(&self) -> Vec<String> {
        let mut m: BTreeMap<(&'static str, String), [usize; 2]> = BTreeMap::new();
        for i in (0..self.ls.len()).filter(|i| !self.done[*i]) {
            let (mut seen, mut todo) = (BTreeSet::from([i]), vec![i]);
            let mut root: Option<(usize, &'static str)> = None;
            while let Some(x) = todo.pop() {
                match self.why(x) {
                    Some(w) if root.is_none_or(|r| self.ls[r.0].blocks < self.ls[x].blocks) => {
                        root = Some((x, w));
                    }
                    Some(_) => {}
                    None => {
                        let l = &self.ls[x];
                        let on = l.pre.iter().chain(&l.far).map(|o| *o as usize);
                        todo.extend(on.filter(|o| !self.done[*o] && seen.insert(*o)));
                    }
                }
                if x == i && root.is_some() {
                    break;
                }
            }
            let k = match root {
                Some((r, w)) => {
                    let s = self.ls[r].cells.iter().flatten().next();
                    let n = s.map_or("", |s| self.w.info[*s as usize].st.name.as_str());
                    (w, n.to_string())
                }
                None => ("lanes of several groups wait for each other", String::new()),
            };
            let e = m.entry(k).or_default();
            *e = [e[0] + 1, e[1] + self.ls[i].blocks];
        }
        let mut sum: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
        for ((w, _), n) in &m {
            let e = sum.entry(w).or_default();
            *e = [e[0] + n[0], e[1] + n[1]];
        }
        let mut sum: Vec<_> = sum.into_iter().collect();
        sum.sort_by_key(|x| std::cmp::Reverse(x.1[1]));
        sum.into_iter()
            .map(|(w, n)| {
                let mut of: Vec<_> = m.iter().filter(|(k, _)| k.0 == w).collect();
                of.sort_by_key(|x| std::cmp::Reverse(x.1[1]));
                let of: Vec<String> = of
                    .iter()
                    .take(5)
                    .map(|(k, n)| format!("{} {}", k.1, n[1]))
                    .collect();
                format!(
                    "left: {w}: {} lanes, {} blocks ({})",
                    n[0],
                    n[1],
                    of.join(", ")
                )
            })
            .collect()
    }
}

/// The longest patch.
const PATCH: i32 = 10;

/// The cells no lane covers as short bundles of their own: boxes of at most [`PATCH`] cells along the axis of the lanes around them, the period as
/// long as the box, so that every cell is its own click. Without them everything that waits for such a cell would be left to the rest.
fn with_patches(bp: &Blueprint, w: &World, f: &Features) -> Features {
    let lanes = Lanes::new(bp, &w.g, &f.bundles);
    let mut out = f.clone();
    // a pattern with gaps ends at its last block: with the gap after it, it has the ends of the lanes around it, and one stroke takes both
    let mut ends: BTreeMap<(u8, i32, i32), usize> = BTreeMap::new();
    for b in &f.bundles {
        *ends
            .entry((u8::from(b.axis == Axis::Z), b.from, b.to))
            .or_default() += b.lanes.len();
    }
    for b in &mut out.bundles {
        let z = u8::from(b.axis == Axis::Z);
        let fits = |from: i32, to: i32| {
            from <= b.from
                && b.to <= to
                && (from..b.from)
                    .chain(b.to + 1..=to)
                    .all(|p| (0..b.lanes.len()).all(|l| A::state_at(b, l, p).is_none()))
        };
        let mine = ends[&(z, b.from, b.to)];
        let best = ends
            .iter()
            .filter(|((a, from, to), n)| *a == z && **n > mine && fits(*from, *to))
            .max_by_key(|(_, n)| **n);
        if let Some((&(_, from, to), _)) = best {
            (b.from, b.to) = (from, to);
        }
    }
    let mut by: BTreeMap<(u8, i32), Vec<(i32, Cell)>> = BTreeMap::new();
    let last = f.bundles.iter().map(|b| b.level).max().unwrap_or(0);
    for &c in &f.rest {
        // the axis most blocks around go along; the zone across it in strips the reach covers
        let mut votes = [0usize; 2];
        for i in 0..125 {
            let n = add(c, [i % 5 - 2, i / 5 % 5 - 2, i / 25 - 2]);
            if let Some(l) = lanes.of(&w.g, n) {
                let b = &f.bundles[lanes.list[l as usize].0 as usize];
                votes[usize::from(b.axis == Axis::Z)] += 1;
            }
        }
        let z = u8::from(votes[1] > votes[0]);
        let axis = if z == 1 { Axis::Z } else { Axis::X };
        let (p, o) = A::along(axis, c);
        by.entry((z, o.div_euclid(12))).or_default().push((p, c));
    }
    for ((z, _), mut v) in by {
        let axis = if z == 1 { Axis::Z } else { Axis::X };
        v.sort_unstable();
        let mut i = 0;
        while i < v.len() {
            let from = v[i].0;
            let mut j = i;
            while j < v.len() && v[j].0 < from + PATCH && (j == i || v[j].0 - v[j - 1].0 <= 3) {
                j += 1;
            }
            let to = v[j - 1].0;
            let per = to - from + 1;
            let mut lines: BTreeMap<(i32, i32), Vec<Option<u16>>> = BTreeMap::new();
            for (p, c) in &v[i..j] {
                let o = A::along(axis, *c).1;
                let row = lines
                    .entry((c[1], o))
                    .or_insert_with(|| vec![None; per as usize]);
                row[p.rem_euclid(per) as usize] = w.g.at(*c).checked_sub(1);
            }
            let rows: Vec<_> = lines.values().collect();
            out.bundles.push(super::types::Bundle {
                id: out.bundles.len() as u32,
                axis,
                from,
                to,
                period: per as u16,
                lanes: lines
                    .iter()
                    .map(|((y, c), r)| super::types::Lane {
                        y: *y,
                        c: *c,
                        state: r.iter().flatten().next().copied().unwrap_or(0),
                    })
                    .collect(),
                states: w.g.states.clone(),
                level: last,
                scaffold: Vec::new(),
                targets: Vec::new(),
                cells: (0..per as usize)
                    .map(|ph| rows.iter().map(|r| r[ph]).collect())
                    .collect(),
            });
            i = j;
        }
    }
    out.rest.clear();
    out
}

/// The `After` rules: what every stroke needs of the earlier ones, without what follows from other rules.
fn link(w: &World, p: &mut Plan) {
    let (_, needs) = verify::walk(w, p);
    let mut by: Vec<BTreeMap<usize, Option<i32>>> = vec![BTreeMap::new(); p.strokes.len()];
    for ((s, t, gap), ..) in needs {
        let len = verify::steps(&p.strokes[t]);
        // a gap as long as the lane is the same as waiting for its end; behind a body means at least the jump's length
        let gap = gap.map(|g| g.max(6)).filter(|g| *g < len / 2);
        let e = by[s].entry(t).or_insert(gap);
        *e = match (*e, gap) {
            (Some(a), Some(b)) => Some(a.max(b)),
            _ => None,
        };
    }
    let n = p.strokes.len();
    let mut rules = verify::Rules::empty(n);
    let mut after: Vec<Vec<(usize, Option<u16>)>> = Vec::new();
    for (s, need) in by.iter().enumerate() {
        let mut mine: Vec<(usize, Option<u16>)> = Vec::new();
        let mut given = rules.blank(n);
        // from the latest back: what the rules so far give already is left out
        for (&t, gap) in need.iter().rev() {
            if !given.holds(t, *gap) {
                let gap = gap.map(|g| g as u16);
                rules.add(&mut given, &p.strokes, s, t, gap);
                mine.push((t, gap));
            }
        }
        rules.push(given);
        after.push(mine);
    }
    let ids: Vec<u32> = p.strokes.iter().map(|s| s.id).collect();
    for (s, v) in p.strokes.iter_mut().zip(after) {
        s.after = v
            .into_iter()
            .map(|(t, gap)| After {
                stroke: ids[t],
                gap,
            })
            .collect();
    }
}

/// A plan with what the check found in it.
pub struct Planned {
    pub plan: Plan,
    pub report: Report,
    /// plans made until the check found nothing
    pub rounds: usize,
}

/// [`planned_on`] as many threads as there are cpus, 8 at most.
pub fn planned(bp: &Blueprint, f: &Features, bots: usize, temp: &str) -> Result<Planned, String> {
    let n = std::thread::available_parallelism().map_or(1, |n| n.get());
    planned_on(bp, f, bots, temp, n.min(8))
}

/// Plans and checks; a lane with a fault goes to the rest, and the plan is made again. The plan does not depend on `threads`.
pub fn planned_on(
    bp: &Blueprint,
    f: &Features,
    bots: usize,
    temp: &str,
    threads: usize,
) -> Result<Planned, String> {
    if f.bundles.is_empty() {
        return Err("no lanes".into());
    }
    let w = World::new(bp);
    let f = &with_patches(bp, &w, f);
    let lanes = Lanes::new(bp, &w.g, &f.bundles);
    let mut ban = vec![false; lanes.list.len()];
    let mut before: Vec<Pass> = Vec::new();
    for round in 1.. {
        let t = std::time::Instant::now();
        let mut pl = Planner::new(&w, f, &lanes, temp, &ban, threads);
        let strokes;
        (strokes, before) = pl.run(std::mem::take(&mut before));
        let ran = t.elapsed().as_secs_f64();
        let mut rest: Vec<Cell> = Vec::new();
        for k in 0..w.g.ids.len() {
            let on = pl.placed[k] || w.made_by(k).is_some_and(|low| pl.placed[low]);
            if w.of(k).is_some_and(|i| !on || i.later) {
                rest.push(w.cell(k));
            }
        }
        let mut plan = Plan {
            size: w.g.size,
            bots,
            temp_block: temp.to_string(),
            strokes,
            temps: pl.temps.iter().copied().collect(),
            rest,
        };
        link(&w, &mut plan);
        let mut report = verify::check_of(&w, &plan, false);
        report.notes.extend(pl.left());
        let mut new = 0;
        for x in &report.faults {
            let l = w.g.index(x.cell).map_or(A::NONE, |k| lanes.owner[k]);
            if l != A::NONE && !ban[l as usize] {
                ban[l as usize] = true;
                new += 1;
            }
        }
        if std::env::var_os("SWEEP_TIMES").is_some() {
            eprintln!(
                "sweep plan round {round}: {} groups, {} strokes in {ran:.1} s, checked at {:.1} s: {} wrong, {new} lanes banned",
                pl.gs.len(),
                plan.strokes.len(),
                t.elapsed().as_secs_f64(),
                report.wrong
            );
        }
        if report.wrong == 0 || new == 0 || round >= ROUNDS {
            return Ok(Planned {
                plan,
                report,
                rounds: round,
            });
        }
    }
    Err("no plan".into())
}

/// The plan for `bots` bodies.
pub fn plan(bp: &Blueprint, f: &Features, bots: usize, temp: &str) -> Result<Plan, String> {
    planned(bp, f, bots, temp).map(|p| p.plan)
}
