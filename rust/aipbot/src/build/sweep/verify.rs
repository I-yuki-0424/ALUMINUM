//! Verify: proves that a plan can be run. Three readings of it:
//!
//! 1. [`check`] walks the strokes in the plan's order at their nominal times (a click is due when the body enters the cell `lead` cells before
//!    its own) and asks of every click: is it in reach, does the server make the wanted state of it, does it touch something, is it clear of the
//!    body, does everything stand that must stand before it; of every step of the body: floor and headroom; of every cell: placed once, or
//!    left to the rest. What another stroke has to have done counts only if the `After` rules guarantee it ([`Rules`]).
//! 2. [`race`] runs the plan on the crew's own board with bodies of uneven speed and looks at the cells themselves: what does not stand when it
//!    is needed is a fault, whatever the rules say. With even bodies the same run gives the plan's shortest time.
//! 3. [`dry`] places samples of the cross-sections (the first and the last four slices of every zone) in the in-memory server in the order of
//!    such a run: blocks that fire, pop or move are faults.
//!
//! The cells of `rest` count as placed after every stroke. A cell that needs a second click (a repeater's delay, a note) is placed by its stroke
//! in the state one click gives and stands in `rest` too.

use super::crew::{Board, Take};
use super::exec::{Ran, Stop};
use super::order::click::{self, Aim, Near};
use super::order::world::{span, World, SAFE};
use super::types::{Axis, Click, Floor, Plan, Stroke, Touch};
use crate::build::sequence::dry::{Dry, Fault as DryFault};
use crate::build::sequence::edges::{add, Cell, FACES};
use crate::build::state::{self as S, St};
use crate::work::jobs::blueprint::Blueprint;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Head yaws a slice may alternate between.
pub const YAWS: usize = 4;

/// One reason why the plan does not work.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    /// Floor, Headroom, Reach, Body, Dep, Touch, State, Twice, Order, Missing, Stroke, Temp, Race, Dry
    pub kind: &'static str,
    pub stroke: u32,
    /// the blueprint cell it is about
    pub cell: Cell,
    pub note: String,
}

/// What a check found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// faults
    pub wrong: usize,
    pub notes: Vec<String>,
    pub faults: Vec<Fault>,
    /// cells a build places
    pub cells: usize,
    /// cells the strokes place
    pub in_strokes: usize,
    /// cells no stroke places
    pub rest: usize,
    /// cells a stroke places that need another click later
    pub later: usize,
    pub temps: usize,
    /// what the bodies run in strokes
    pub metres: i64,
    /// the shortest time of the plan's crew (no supply, no misses)
    pub ideal_min: f64,
}

impl Report {
    fn fault(&mut self, kind: &'static str, stroke: u32, cell: Cell, note: String) {
        self.faults.push(Fault {
            kind,
            stroke,
            cell,
            note,
        });
        self.wrong = self.faults.len();
    }
    /// Faults per kind.
    pub fn kinds(&self) -> BTreeMap<&'static str, usize> {
        let mut m = BTreeMap::new();
        for f in &self.faults {
            *m.entry(f.kind).or_default() += 1;
        }
        m
    }
}

/// The cell at `p` along the stroke's axis.
pub fn at(axis: Axis, p: i32, y: i32, c: i32) -> Cell {
    super::analyze::cell(axis, p, y, c)
}

/// The steps of a stroke.
pub fn steps(s: &Stroke) -> i32 {
    (s.to - s.from) * i32::from(s.dir) + 1
}

/// The clicks in the order the executor has them due: (body's step, the cell's step, click).
pub fn timeline(s: &Stroke) -> Vec<(i32, i32, usize)> {
    let len = steps(s);
    let mut v = Vec::new();
    for k in 0..len {
        let p = s.from + k * i32::from(s.dir);
        let ph = p.rem_euclid(i32::from(s.period));
        for (i, c) in s.clicks.iter().enumerate() {
            if i32::from(c.phase) == ph {
                v.push(((k - i32::from(c.lead)).clamp(-1, len - 1), k, i));
            }
        }
    }
    v.sort_unstable();
    v
}

/// What the `After` rules guarantee.
pub struct Rules {
    /// per stroke: the strokes finished before it starts (bits)
    done: Vec<Vec<u64>>,
    /// per stroke: how many cells its body stays behind another one's while that one runs
    lag: Vec<HashMap<u32, i32>>,
}

/// What the rules of one stroke give, rule by rule.
#[derive(Clone)]
pub struct Given {
    done: Vec<u64>,
    lag: HashMap<u32, i32>,
}

impl Given {
    fn has(&self, t: usize) -> bool {
        self.done[t / 64] >> (t % 64) & 1 == 1
    }
    /// Is stroke `t` finished before this one starts, or always `gap` cells in front of it (None: only finished will do)?
    pub fn holds(&self, t: usize, gap: Option<i32>) -> bool {
        self.has(t) || gap.is_some_and(|g| self.lag.get(&(t as u32)).is_some_and(|l| *l >= g))
    }
}

impl Rules {
    /// No stroke yet, of `n`.
    pub fn empty(n: usize) -> Rules {
        Rules {
            done: Vec::with_capacity(n),
            lag: Vec::with_capacity(n),
        }
    }
    /// The next stroke without a rule.
    pub fn blank(&self, n: usize) -> Given {
        Given {
            done: vec![0; n.div_ceil(64)],
            lag: HashMap::new(),
        }
    }
    /// Stroke `i` (the next one) also starts after `t`.
    pub fn add(&self, g: &mut Given, strokes: &[Stroke], i: usize, t: usize, gap: Option<u16>) {
        for (a, b) in g.done.iter_mut().zip(&self.done[t]) {
            *a |= b;
        }
        let along = strokes[t].axis == strokes[i].axis && strokes[t].dir == strokes[i].dir;
        match gap {
            Some(n) if along => {
                let n = i32::from(n);
                let e = g.lag.entry(t as u32).or_insert(n);
                *e = (*e).max(n);
                for (u, h) in &self.lag[t] {
                    let e = g.lag.entry(*u).or_insert(n + h);
                    *e = (*e).max(n + h);
                }
            }
            _ => {
                g.done[t / 64] |= 1 << (t % 64);
                for u in self.lag[t].keys() {
                    g.done[*u as usize / 64] |= 1 << (u % 64);
                }
            }
        }
    }
    pub fn push(&mut self, g: Given) {
        self.done.push(g.done);
        self.lag.push(g.lag);
    }
    /// `after` per stroke, as indices into the plan; every index must be smaller than the stroke's own.
    pub fn new(strokes: &[Stroke], after: &[Vec<(usize, Option<u16>)>]) -> Rules {
        let mut r = Rules::empty(strokes.len());
        for (i, rules) in after.iter().enumerate() {
            let mut g = r.blank(strokes.len());
            for &(t, gap) in rules.iter().filter(|(t, _)| *t < i) {
                r.add(&mut g, strokes, i, t, gap);
            }
            r.push(g);
        }
        r
    }
    /// [`Given::holds`] of stroke `s`.
    pub fn holds(&self, s: usize, t: usize, gap: Option<i32>) -> bool {
        self.done[s][t / 64] >> (t % 64) & 1 == 1
            || gap.is_some_and(|g| self.lag[s].get(&(t as u32)).is_some_and(|l| *l >= g))
    }
}

/// Stroke `s` needs stroke `t`: finished (None), or so many cells in front.
pub type Need = (usize, usize, Option<i32>);

#[derive(Clone, Copy)]
struct Stands {
    /// index of the stroke, `NONE` for what stands from the beginning
    s: u32,
    /// the body's step of the click
    t: i32,
    info: u16,
}
const NONE: u32 = u32::MAX;
const TEMP: u16 = u16::MAX;

/// The walk of reading 1. Needs between strokes go to `need` with the cell they are about.
struct Walk<'a> {
    w: &'a World,
    p: &'a Plan,
    stands: HashMap<Cell, Stands>,
    /// cells bodies run through: the strokes
    lanes: HashMap<Cell, Vec<u32>>,
    r: Report,
    needs: Vec<(Need, Cell, &'static str)>,
}

impl Walk<'_> {
    fn solid(&self, c: Cell, face: usize) -> bool {
        if c[1] < 0 {
            return true;
        }
        self.stands.get(&c).is_some_and(|s| {
            s.info == TEMP || self.w.info[usize::from(s.info)].sturdy >> face & 1 == 1
        })
    }
    fn walkable(&self, c: Cell) -> bool {
        if c[1] < 0 {
            return true;
        }
        self.stands
            .get(&c)
            .is_some_and(|s| s.info == TEMP || self.w.info[usize::from(s.info)].walk)
    }
    /// The gap that puts `t`'s click at step `tt` before `s`'s body reaches step `ts`, and with it a need.
    fn need(&mut self, s: usize, ts: i32, st: Stands, c: Cell, what: &'static str) {
        if st.s == NONE || st.s as usize == s {
            return;
        }
        let (a, b) = (&self.p.strokes[s], &self.p.strokes[st.s as usize]);
        let gap = (a.axis == b.axis && a.dir == b.dir).then(|| {
            let d = i32::from(a.dir);
            ((b.from + st.t * d) - (a.from + ts * d)) * d + SAFE
        });
        self.needs.push(((s, st.s as usize, gap), c, what));
    }

    fn stroke(&mut self, i: usize) {
        let (w, p) = (self.w, self.p);
        let s = &p.strokes[i];
        let len = steps(s);
        if len < 1 || s.period == 0 || s.items.len() > 9 {
            self.r
                .fault("Stroke", s.id, [0; 3], "range, period or items".into());
            return;
        }
        let d = i32::from(s.dir);
        let lane = |k: i32, y: i32| at(s.axis, s.from + k * d, s.feet[0] + y, s.feet[1]);
        let first = if s.floor == Floor::Own { -1 } else { 0 };
        for k in first..len {
            for y in 0..2 {
                let c = lane(k, y);
                if c[1] < 0 {
                    self.r.fault("Headroom", s.id, c, "in the ground".into());
                }
                if let Some(o) = self.stands.get(&c) {
                    if o.info == TEMP || !w.info[usize::from(o.info)].pass {
                        self.r
                            .fault("Headroom", s.id, c, "a block in the lane".into());
                    }
                }
            }
        }
        let slice_yaws: HashSet<u32> = s
            .clicks
            .iter()
            .filter(|c| c.head)
            .map(|c| c.yaw.to_bits())
            .collect();
        if slice_yaws.len() > YAWS {
            self.r.fault(
                "Stroke",
                s.id,
                [0; 3],
                format!("{} head yaws", slice_yaws.len()),
            );
        }
        let line = timeline(s);
        let mut next = 0;
        for body in -1..len {
            while next < line.len() && line[next].0 == body {
                let (_, k, ci) = line[next];
                next += 1;
                self.click(i, s, &s.clicks[ci], body, k);
            }
            // the floor of the cell after next must be there by now, and what stands may not be gone later
            let ahead = if body < 0 { 0..1 } else { body + 1..body + 2 };
            for k in ahead
                .filter(|k| *k < len)
                .chain((body == first).then_some(first))
            {
                let f = lane(k, -1);
                if !self.walkable(f) {
                    self.r.fault("Floor", s.id, f, format!("step {k}"));
                } else if let Some(st) = self.stands.get(&f).copied() {
                    self.need(i, k - 1, st, f, "floor");
                }
            }
        }
        for k in first..len {
            for y in 0..2 {
                self.lanes.entry(lane(k, y)).or_default().push(i as u32);
            }
        }
    }

    fn click(&mut self, i: usize, s: &Stroke, c: &Click, body: i32, k: i32) {
        let (w, p) = (self.w, self.p);
        let d = i32::from(s.dir);
        let cell = at(s.axis, s.from + k * d, c.y, c.c);
        let Some(st) = s.states.get(usize::from(c.state)) else {
            self.r.fault("Stroke", s.id, cell, "no such state".into());
            return;
        };
        let item = s
            .items
            .get(usize::from(c.item))
            .and_then(|n| S::item_of(n, &[]));
        // what the blueprint wants here
        let key = w.g.index(cell).filter(|k| w.g.ids[*k] != 0);
        let (info, want) = match key.and_then(|k| w.of(k)) {
            Some(info) => {
                if *st != info.st || item != info.item || info.item.is_none() {
                    self.r.fault(
                        "State",
                        s.id,
                        cell,
                        format!("clicks {st:?} with {item:?}, wanted {:?}", info.st),
                    );
                    return;
                }
                (w.g.ids[key.unwrap_or(0)] - 1, info.st.clone())
            }
            None => {
                if st.name != p.temp_block || !p.temps.contains(&cell) {
                    self.r
                        .fault("Temp", s.id, cell, "outside the blueprint".into());
                    return;
                }
                (TEMP, st.clone())
            }
        };
        if self.stands.contains_key(&cell) {
            self.r.fault("Twice", s.id, cell, st.name.clone());
            return;
        }
        let solid = info == TEMP || !w.info[usize::from(info)].pass;
        if solid && under(s, c, body, k) {
            return;
        }
        // reach, all the way through the body's cell
        let dy = f64::from(c.y - s.feet[0]) + f64::from(c.cursor[1]);
        if span(dy, c.c - s.feet[1], s.jump).is_none_or(|m| (k - body).abs() > m) {
            self.r
                .fault("Reach", s.id, cell, format!("lead {}", k - body));
        }
        let high = c.y - s.feet[0];
        if solid && c.c == s.feet[1] && (0..2).contains(&high) && k - body > -2 {
            self.r
                .fault("Body", s.id, cell, format!("lead {}", k - body));
        }
        // the state the click gives among what stands now
        let near_at = |x: i32, y: i32, z: i32| -> Option<St> {
            let q = add(cell, [x, y, z]);
            let o = self.stands.get(&q)?;
            (o.info != TEMP).then(|| {
                let st = &w.info[usize::from(o.info)].st;
                click::now(st, &|d| self.stands.contains_key(&add(q, d)))
            })
        };
        let near_solid = |x: i32, y: i32, z: i32| {
            let o = [x, y, z];
            let f = FACES.iter().position(|f| [-f[0], -f[1], -f[2]] == o);
            f.is_some_and(|f| self.solid(add(cell, o), f))
        };
        let aim = Aim {
            face: c.face,
            cursor: c.cursor,
            yaw: c.yaw,
            pitch: c.pitch,
        };
        let near = Near {
            at: &near_at,
            solid: &near_solid,
        };
        let head = info != TEMP && w.info[usize::from(info)].head;
        if !click::gives(&want, item.as_deref().unwrap_or(""), &aim, &near) {
            self.r.fault(
                "State",
                s.id,
                cell,
                format!("the click does not give {want:?}"),
            );
        }
        if head && !c.head {
            self.r.fault("State", s.id, cell, "head yaw not set".into());
        }
        // what has to stand before it
        if let Some(key) = key {
            for &q in w.before(key) {
                let q = w.cell(q as usize);
                match self.stands.get(&q).copied() {
                    Some(o) => self.need(i, body, o, q, "dependency"),
                    None => self
                        .r
                        .fault("Dep", s.id, cell, format!("{} before {q:?}", want.name)),
                }
            }
        }
        // something beside it
        let touch = match c.touch {
            Touch::Face(f) => Some(add(cell, f)),
            Touch::Edge => {
                let mut best: Option<(i32, Cell)> = None;
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            let q = add(cell, [dx, dy, dz]);
                            if q == cell {
                                continue;
                            }
                            let rank = if q[1] < 0 {
                                0
                            } else {
                                match self.stands.get(&q) {
                                    None => continue,
                                    Some(o) if o.s == NONE || o.s as usize == i => 1,
                                    Some(o) => 2 + o.s as i32,
                                }
                            };
                            if best.is_none_or(|b| rank < b.0) {
                                best = Some((rank, q));
                            }
                        }
                    }
                }
                best.map(|b| b.1)
            }
        };
        match touch {
            Some(q) if q[1] < 0 => {}
            Some(q) if self.stands.contains_key(&q) => {
                let o = self.stands[&q];
                self.need(i, body, o, q, "touch");
            }
            _ => self.r.fault("Touch", s.id, cell, format!("{:?}", c.touch)),
        }
        // the lanes of other bodies it closes
        if solid {
            for t in self.lanes.get(&cell).cloned().unwrap_or_default() {
                let o = &p.strokes[t as usize];
                let pos = s.from + k * d;
                let past = (pos - o.from) * i32::from(o.dir) + 2;
                let st = Stands {
                    s: t,
                    t: past,
                    info: 0,
                };
                self.need(i, body, st, cell, "lane");
            }
        }
        self.stands.insert(
            cell,
            Stands {
                s: i as u32,
                t: body,
                info,
            },
        );
        // the click on a door's lower half makes the upper one
        let up = add(cell, [0, 1, 0]);
        if let Some(u) =
            w.g.index(up)
                .filter(|u| w.made_by(*u) == key && key.is_some())
        {
            let info = w.g.ids[u] - 1;
            self.stands.insert(
                up,
                Stands {
                    s: i as u32,
                    t: body,
                    info,
                },
            );
        }
    }
}

/// The temporaries the strokes lay themselves; the others (access columns) stand before the first stroke.
fn laid(p: &Plan) -> HashSet<Cell> {
    let mut v = HashSet::new();
    for s in &p.strokes {
        for c in &s.clicks {
            if s.states
                .get(usize::from(c.state))
                .is_some_and(|t| t.name == p.temp_block)
            {
                for q in s.from.min(s.to)..=s.from.max(s.to) {
                    if q.rem_euclid(i32::from(s.period.max(1))) == i32::from(c.phase) {
                        v.insert(at(s.axis, q, c.y, c.c));
                    }
                }
            }
        }
    }
    v
}

/// Reading 1 without the rules: the faults, and what every stroke needs of the earlier ones.
pub fn walk(w: &World, p: &Plan) -> (Report, Vec<(Need, Cell, &'static str)>) {
    let mut x = Walk {
        w,
        p,
        stands: HashMap::new(),
        lanes: HashMap::new(),
        r: Report::default(),
        needs: Vec::new(),
    };
    let laid = laid(p);
    for t in &p.temps {
        if w.g.at(*t) != 0 {
            x.r.fault("Temp", 0, *t, "in a cell of the blueprint".into());
        }
        if !laid.contains(t) {
            x.stands.insert(
                *t,
                Stands {
                    s: NONE,
                    t: 0,
                    info: TEMP,
                },
            );
        }
    }
    for i in 0..p.strokes.len() {
        x.stroke(i);
    }
    // every cell once, or in the rest
    let rest: HashSet<Cell> = p.rest.iter().copied().collect();
    x.r.cells = w.g.cells;
    x.r.temps = p.temps.len();
    x.r.metres = p.strokes.iter().map(|s| i64::from(steps(s))).sum();
    for k in 0..w.g.ids.len() {
        let Some(info) = w.of(k) else { continue };
        let c = w.cell(k);
        let (stands, left) = (x.stands.contains_key(&c), rest.contains(&c));
        let open = info.later || w.logged[k];
        match (stands, left) {
            (true, l) => {
                x.r.in_strokes += 1;
                x.r.later += usize::from(open);
                if l != open {
                    let n = if l {
                        "placed and in the rest"
                    } else {
                        "needs a later click"
                    };
                    x.r.fault("Missing", 0, c, n.into());
                }
            }
            (false, true) => x.r.rest += 1,
            (false, false) => {
                x.r.fault("Missing", 0, c, format!("{} nowhere", info.st.name))
            }
        }
    }
    (x.r, x.needs)
}

/// The end of a lane the body fills behind itself: the last two cells are under the body when the run ends. They are never clicked and
/// belong in the rest.
fn under(s: &Stroke, c: &Click, body: i32, k: i32) -> bool {
    c.lead <= -2 && c.c == s.feet[1] && (0..2).contains(&(c.y - s.feet[0])) && k - body > -2
}

/// The `After` rules of the plan as indices; a rule on an unknown or a later stroke is a fault.
fn rules_of(p: &Plan, r: &mut Report) -> Vec<Vec<(usize, Option<u16>)>> {
    let pos: HashMap<u32, usize> = p
        .strokes
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id, i))
        .collect();
    let mut out = Vec::new();
    for (i, s) in p.strokes.iter().enumerate() {
        let mut v = Vec::new();
        for a in &s.after {
            match pos.get(&a.stroke) {
                Some(&t) if t < i => v.push((t, a.gap)),
                _ => r.fault(
                    "Order",
                    s.id,
                    [0; 3],
                    format!("after {}, which comes later or never", a.stroke),
                ),
            }
        }
        out.push(v);
    }
    if pos.len() != p.strokes.len() {
        r.fault("Stroke", 0, [0; 3], "an id twice".into());
    }
    out
}

/// Reading 1: every fault of the plan on paper.
pub fn paper(w: &World, p: &Plan) -> Report {
    let (mut r, needs) = walk(w, p);
    let after = rules_of(p, &mut r);
    let rules = Rules::new(&p.strokes, &after);
    let mut seen: HashSet<Need> = HashSet::new();
    for ((s, t, gap), c, what) in needs {
        if !rules.holds(s, t, gap) && seen.insert((s, t, gap)) {
            r.fault(
                "Order",
                p.strokes[s].id,
                c,
                format!("{what}: not after {} (gap {gap:?})", p.strokes[t].id),
            );
        }
    }
    r
}

/// xorshift64*
struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// What a run of the plan on the board gave.
pub struct Race {
    pub minutes: f64,
    pub faults: Vec<Fault>,
    /// the cells in the order of their clicks
    pub order: Vec<Cell>,
    /// the share of the bots' time in strokes
    pub busy: f64,
}

/// Blocks per tick: sprinting, sprint-jumping, on the way to a start.
const RUN: f64 = 0.28;
const LEAP: f64 = 0.355;
const WALK: f64 = 0.2;
/// Ticks between two strokes at least (the hotbar, the first steps).
const BETWEEN: f64 = 30.0;

/// Reading 2: the plan on the crew's board. `seed` 0: even bodies, the shortest time; else every body has its own changing speed.
pub fn race(w: &World, p: &Plan, bots: usize, seed: u64) -> Race {
    struct Body {
        name: String,
        pos: [f64; 3],
        /// ticks until it is at the start
        wait: f64,
        /// stroke, step with fraction, steps done, next entry of the timeline
        run: Option<(usize, f64, i32, usize)>,
        pace: f64,
        done: bool,
        /// not before this tick to the board again
        ask: u64,
    }
    let names: Vec<String> = (0..bots.max(1)).map(|i| format!("b{i}")).collect();
    let board = Board::new(p.clone(), [0; 3], names.clone());
    let lines: Vec<Vec<(i32, i32, usize)>> = p.strokes.iter().map(timeline).collect();
    let mut stands: HashSet<Cell> = HashSet::new();
    let mut solid: HashSet<Cell> = HashSet::new();
    let laid = laid(p);
    stands.extend(p.temps.iter().filter(|t| !laid.contains(*t)));
    solid.extend(stands.iter().copied());
    let mut out = Race {
        minutes: 0.0,
        faults: Vec::new(),
        order: Vec::new(),
        busy: 0.0,
    };
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mid = |s: &Stroke, p: i32| at(s.axis, p, s.feet[0], s.feet[1]).map(|v| f64::from(v) + 0.5);
    let mut crew: Vec<Body> = names
        .into_iter()
        .map(|name| Body {
            name,
            pos: [w.g.size[0] as f64 / 2.0, 0.0, w.g.size[2] as f64 / 2.0],
            wait: 0.0,
            run: None,
            pace: 1.0,
            done: false,
            ask: 0,
        })
        .collect();
    let (mut tick, mut busy) = (0u64, 0u64);
    let mut idle = 0u32;
    while crew.iter().any(|b| !b.done) {
        tick += 1;
        let mut moved = false;
        for b in &mut crew {
            if b.done {
                continue;
            }
            if seed != 0 && rng.unit() < 0.05 {
                // a new pace, now and then none at all
                let r = rng.unit();
                b.pace = if r < 0.2 { 0.0 } else { r };
            }
            if b.wait > 0.0 {
                b.wait -= 1.0;
                moved = true;
                continue;
            }
            let Some((i, mut at_, mut k, mut next)) = b.run else {
                if tick < b.ask || !(tick + b.name.len() as u64).is_multiple_of(5) {
                    continue;
                }
                match board.take(&b.name, b.pos) {
                    Take::Run { i, .. } => {
                        let to = mid(&p.strokes[i], p.strokes[i].from);
                        let way: f64 = (0..3).map(|a| (to[a] - b.pos[a]).abs()).sum();
                        b.wait = BETWEEN + way / WALK;
                        b.run = Some((i, -1.0, -2, 0));
                        moved = true;
                    }
                    Take::Done => b.done = true,
                    // (asking looks at every stroke: a big plan with many bodies waiting took minutes to check)
                    Take::Wait => b.ask = tick + 60,
                    Take::Stuck => {
                        out.faults.push(Fault {
                            kind: "Race",
                            stroke: 0,
                            cell: [0; 3],
                            note: "the board is stuck".into(),
                        });
                        return out;
                    }
                }
                continue;
            };
            busy += 1;
            let s = &p.strokes[i];
            let len = steps(s);
            let lim = board.limit(i).map_or(len - 1, |l| l.min(len - 1));
            let was = at_;
            at_ += if s.jump { LEAP } else { RUN } * if seed == 0 { 1.0 } else { b.pace };
            at_ = at_.min(f64::from(lim) + 0.9).max(was);
            moved |= at_ > was || b.pace == 0.0;
            let mut bad = |cell: Cell, note: String| {
                out.faults.push(Fault {
                    kind: "Race",
                    stroke: s.id,
                    cell,
                    note,
                });
            };
            while k < at_.floor() as i32 || k == -2 {
                k += 1;
                board.moved(i, k.clamp(0, len - 1), len);
                let lane = |k: i32, y: i32| {
                    at(
                        s.axis,
                        s.from + k * i32::from(s.dir),
                        s.feet[0] + y,
                        s.feet[1],
                    )
                };
                if k >= 0 {
                    let f = lane(k, -1);
                    if f[1] >= 0 && !solid.contains(&f) {
                        bad(f, "no floor".into());
                    }
                    for y in 0..2 {
                        if solid.contains(&lane(k, y)) {
                            bad(lane(k, y), "the lane is closed".into());
                        }
                    }
                }
                while next < lines[i].len() && lines[i][next].0 <= k {
                    let (_, step, ci) = lines[i][next];
                    next += 1;
                    let c = &s.clicks[ci];
                    let cell = at(s.axis, s.from + step * i32::from(s.dir), c.y, c.c);
                    let pass =
                        w.g.index(cell)
                            .and_then(|k| w.of(k))
                            .is_some_and(|i| i.pass);
                    if !pass && under(s, c, k, step) {
                        continue;
                    }
                    if let Some(key) = w.g.index(cell) {
                        for &q in w.before(key) {
                            let q = w.cell(q as usize);
                            if !stands.contains(&q) {
                                bad(cell, format!("{q:?} does not stand yet"));
                            }
                        }
                        let up = add(cell, [0, 1, 0]);
                        if w.g.index(up).is_some_and(|u| w.made_by(u) == Some(key)) {
                            stands.insert(up);
                            solid.insert(up);
                        }
                    }
                    if let Touch::Face(f) = c.touch {
                        let q = add(cell, f);
                        if q[1] >= 0 && !stands.contains(&q) {
                            bad(cell, format!("nothing at {q:?} yet"));
                        }
                    }
                    stands.insert(cell);
                    if !pass {
                        solid.insert(cell);
                    }
                    out.order.push(cell);
                }
            }
            if k >= len - 1 && lim == len - 1 {
                b.pos = mid(s, s.to);
                board.ended(
                    i,
                    &Ran {
                        stop: Stop::Done,
                        at: s.to,
                        left: Vec::new(),
                    },
                );
                b.run = None;
                moved = true;
            } else {
                b.run = Some((i, at_, k, next));
            }
        }
        idle = if moved { 0 } else { idle + 1 };
        if idle > 400 {
            out.faults.push(Fault {
                kind: "Race",
                stroke: 0,
                cell: [0; 3],
                note: "nobody can go on".into(),
            });
            return out;
        }
    }
    out.minutes = tick as f64 / 1200.0;
    out.busy = busy as f64 / (tick.max(1) * bots.max(1) as u64) as f64;
    out
}

/// Slices at each end of a zone that are placed in the dry world.
const SLICES: i32 = 4;
/// Faults this close to the cut through a zone come from the cut.
const CUT: i32 = 6;

/// The server's 1.21.1 tables: SIM_DATA, the checkout this was built in, or the current directory.
fn sim_data() -> Result<forgeaip_sim::data::Data, String> {
    const FILE: &str = "tools/sim/data/data-1.21.1.json";
    let built = format!("{}/../../{FILE}", env!("CARGO_MANIFEST_DIR"));
    let path = std::env::var("SIM_DATA").unwrap_or_else(|_| {
        if std::path::Path::new(&built).exists() {
            built
        } else {
            FILE.into()
        }
    });
    forgeaip_sim::data::Data::from_file(&path)
}

/// Reading 3: samples of the cross-sections in the in-memory server, the cells in the order `order`.
pub fn dry(w: &World, p: &Plan, order: &[Cell]) -> Vec<Fault> {
    // zones: the strokes' long ranges, the ones that differ by a few cells together
    let mut zones: Vec<(Axis, i32, i32, i32, usize)> = Vec::new();
    let mut by: Vec<&Stroke> = p.strokes.iter().collect();
    by.sort_by_key(|s| std::cmp::Reverse(s.clicks.len()));
    let mut boxes: Vec<(Cell, Cell)> = Vec::new();
    for s in by {
        let (a, b) = (s.from.min(s.to), s.from.max(s.to));
        let (lo, hi) = s.clicks.iter().fold((s.feet, s.feet), |(l, h), c| {
            (
                [l[0].min(c.y), l[1].min(c.c)],
                [h[0].max(c.y), h[1].max(c.c)],
            )
        });
        let hit = zones.iter().zip(&boxes).position(|(z, (zl, zh))| {
            let (ol, oh) = (
                super::analyze::along(z.0, *zl).1,
                super::analyze::along(z.0, *zh).1,
            );
            z.0 == s.axis && a + 8 >= z.1 && b <= z.2 + 8 && lo[1] <= oh + 8 && hi[1] + 8 >= ol
        });
        let (l, h) = (at(s.axis, a, lo[0], lo[1]), at(s.axis, b, hi[0], hi[1]));
        match hit {
            Some(z) => {
                for k in 0..3 {
                    boxes[z].0[k] = boxes[z].0[k].min(l[k]);
                    boxes[z].1[k] = boxes[z].1[k].max(h[k]);
                }
            }
            None if b - a >= 12 => {
                zones.push((
                    s.axis,
                    a,
                    b,
                    i32::from(s.period).clamp(4, 16),
                    s.clicks.len(),
                ));
                boxes.push((l, h));
            }
            None => {}
        }
    }
    let data = match sim_data() {
        Ok(d) => std::rc::Rc::new(d),
        Err(e) => {
            return vec![Fault {
                kind: "Dry",
                stroke: 0,
                cell: [0; 3],
                note: format!("not run: {e}"),
            }]
        }
    };
    let mut out = Vec::new();
    let mut seen: HashSet<Cell> = HashSet::new();
    for (z, (lo, hi)) in zones.iter().zip(&boxes) {
        let (axis, a, b, per, _) = *z;
        let n = SLICES * per + CUT;
        let windows = if b - a < 2 * n {
            vec![(a - CUT, b + CUT, a - CUT, b + CUT)]
        } else {
            vec![
                (a - CUT, a + n, a - CUT, a + n - CUT),
                (b - n, b + CUT, b - n + CUT, b + CUT),
            ]
        };
        for (from, to, good0, good1) in windows {
            let inside = |c: Cell| {
                let (p, o) = super::analyze::along(axis, c);
                let (ol, oh) = (
                    super::analyze::along(axis, *lo).1,
                    super::analyze::along(axis, *hi).1,
                );
                (from..=to).contains(&p) && (ol - 2..=oh + 2).contains(&o)
            };
            let m = &w.model;
            let here: Vec<Cell> = order.iter().copied().filter(|c| inside(*c)).collect();
            let mut want = HashMap::new();
            for c in &here {
                for q in [*c, add(*c, [0, 1, 0])] {
                    if q != *c && w.g.index(q).and_then(|k| w.made_by(k)) != w.g.index(*c) {
                        continue;
                    }
                    if let Some(i) = m.at(q) {
                        want.insert(q, m.want[i as usize].clone());
                    }
                }
            }
            let mut d = Dry::with(data.clone(), w.g.size, want, m.free.clone());
            d.derived = m.derived.keys().copied().collect();
            let temp = format!("minecraft:{}", p.temp_block);
            let mut steps_: Vec<Cell> = Vec::new();
            for t in p.temps.iter().filter(|t| inside(**t) && !here.contains(t)) {
                d.temp(*t, Some(&temp));
                steps_.push(*t);
            }
            for c in &here {
                for q in [*c, add(*c, [0, 1, 0])] {
                    if q != *c && w.g.index(q).and_then(|k| w.made_by(k)) != w.g.index(*c) {
                        continue;
                    }
                    match m.at(q) {
                        Some(i) => {
                            let nm = m.name(i);
                            d.min_ticks = if nm == "observer"
                                || nm.contains("torch")
                                || nm == "redstone_block"
                            {
                                6
                            } else {
                                0
                            };
                            d.place_as(q, &m.place_spec[i as usize], true);
                        }
                        None => {
                            d.temp(q, Some(&temp));
                        }
                    }
                    steps_.push(*c);
                }
            }
            d.finish();
            let faults = std::mem::take(&mut d.faults);
            for (step, c, f) in faults {
                let p = super::analyze::along(axis, c).0;
                let edge = p < good0 || p > good1;
                let known = m.idx.contains_key(&c) || m.derived.contains_key(&c);
                if edge || (f == DryFault::Outside && known) || !seen.insert(c) {
                    continue;
                }
                let by = steps_.get(step.wrapping_sub(1)).copied();
                let name = |c: Cell| m.at(c).map_or("-", |i| m.name(i));
                out.push(Fault {
                    kind: "Dry",
                    stroke: 0,
                    cell: c,
                    note: format!(
                        "{f:?} {} -> {} after {} {by:?}",
                        d.want.get(&c).map_or("-", |w| w.name.as_str()),
                        d.state_at(c).split('[').next().unwrap_or(""),
                        by.map_or("-", name)
                    ),
                });
            }
        }
    }
    out
}

/// Checks a plan in all three ways.
pub fn check(bp: &Blueprint, p: &Plan) -> Report {
    check_in(&World::new(bp), p)
}

/// [`check`] on a world that is read already. The races and the dry build only run when the plan is right on paper.
pub fn check_in(w: &World, p: &Plan) -> Report {
    check_of(w, p, true)
}
/// Cells of strokes over which a build job leaves the dry build out (it takes minutes, the crew would stand).
pub const DRY: usize = 80_000;
/// `all`: the dry build whatever the plan's size.
pub fn check_of(w: &World, p: &Plan, all: bool) -> Report {
    let mut r = paper(w, p);
    if r.wrong == 0 {
        let even = race(w, p, p.bots, 0);
        r.ideal_min = even.minutes;
        r.notes.push(format!(
            "bodies in strokes {:.0} % of the time",
            even.busy * 100.0
        ));
        r.faults.extend(even.faults);
        let uneven = race(w, p, p.bots, 7);
        r.faults.extend(uneven.faults);
        if !all && uneven.order.len() > DRY {
            r.notes
                .push(format!("no dry build: {} cells", uneven.order.len()));
        } else if r.faults.is_empty() {
            r.faults.extend(dry(w, p, &uneven.order));
        }
        r.wrong = r.faults.len();
    }
    r
}
