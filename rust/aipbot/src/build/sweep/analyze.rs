//! Features and repetition (steps 1 and 2 of the sweep planner): the blueprint read into straight periodic lanes, the lanes into bundles, the
//! lanes' cross-sections into named features with their groups. Pure and deterministic; docs/proposed/build-order/unit-sweep-analyze.md.
//!
//! Conventions the other stages rely on:
//! - `Bundle.cells` is indexed by the ABSOLUTE coordinate along the axis modulo the period (`pos.rem_euclid(period)`), as `Click.phase`.
//! - `Bundle.states` have bare names and only the properties a placement decides: what the world sets is left out (`key_state`), `waterlogged`
//!   included: the water of a waterlogged block is a bucket step, read it from the blueprint.
//! - `Lane.state` is the lane's commonest state (with period 1: its only one).
//! - Cells only the world makes (piston heads, flowing fluids, bubble columns) are in no bundle and not in `rest`.
//! - Every other cell is in exactly one lane or in `rest`.

use super::types::{Axis, Bundle, Feature, Features, Group, Lane};
use crate::build::state::{self as S, St};
use crate::circuits::rules;
use crate::work::jobs::blueprint::{Blueprint, PState};
use crate::work::nbtfile::{js_string, list};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};

pub type Cell = [i32; 3];

pub const MAX_PERIOD: usize = 16;
/// A stretch stands on its own from this many cells (and three periods).
pub const LONG: usize = 24;
/// A shorter one needs company: see `shorts`.
pub const SHORT: usize = 4;
/// A bundle with few lanes whose ends lie at most this far outside a much larger bundle's is cut to that one's.
const SNAP: i32 = 4;
/// A cell no lane covers (`Lanes::owner`).
pub const NONE: u32 = u32::MAX;
/// A cell that already belongs to a lane, while stretches are searched.
const TAKEN: u16 = u16::MAX;

// ------------------------------------------------------------------------------------------------ the grid

/// The blueprint as dense state ids (0: nothing to place here, k: `states[k - 1]`).
pub struct Grid {
    pub size: [i32; 3],
    pub ids: Vec<u16>,
    pub states: Vec<St>,
    /// cells only the world makes
    pub derived: usize,
    /// cells to place
    pub cells: usize,
}

/// The state as the analysis compares it; None for air and for what only the world makes.
pub fn key_state(p: &PState) -> Option<St> {
    let n = S::bare(&p.name);
    let flows = S::is_fluid(n)
        && S::bare(&p.name) == n
        && p.props.iter().any(|(k, v)| k == "level" && v != "0");
    if S::is_air(n) || n == "piston_head" || n == "moving_piston" || n == "bubble_column" || flows {
        return None;
    }
    let mut props = S::decided_props(n, &p.props);
    props.retain(|(k, _)| k != "lit" && k != "waterlogged");
    props.sort();
    Some(St::new(n, props))
}

impl Grid {
    pub fn new(bp: &Blueprint) -> Grid {
        let mut size = bp.size;
        for b in &bp.blocks {
            for (s, v) in size.iter_mut().zip([b.x, b.y, b.z]) {
                *s = (*s).max(v + 1);
            }
        }
        let mut states: Vec<St> = Vec::new();
        let mut at: HashMap<St, u16> = HashMap::new();
        let pal: Vec<Option<u16>> = bp
            .palette
            .iter()
            .map(|p| {
                key_state(p).map(|s| {
                    *at.entry(s).or_insert_with_key(|s| {
                        states.push(s.clone());
                        states.len() as u16
                    })
                })
            })
            .collect();
        let mut g = Grid {
            size,
            ids: vec![0; size.iter().map(|v| *v as usize).product()],
            states,
            derived: 0,
            cells: 0,
        };
        for b in &bp.blocks {
            let Some(k) = g.index([b.x, b.y, b.z]) else {
                continue;
            };
            match pal.get(b.s as usize).copied().flatten() {
                Some(id) => {
                    g.cells += usize::from(g.ids[k] == 0);
                    g.ids[k] = id;
                }
                None => {
                    let n = bp
                        .palette
                        .get(b.s as usize)
                        .map_or("air", |p| S::bare(&p.name));
                    g.derived += usize::from(!S::is_air(n));
                }
            }
        }
        g
    }

    pub fn index(&self, c: Cell) -> Option<usize> {
        let s = self.size;
        let inside = (0..3).all(|k| c[k] >= 0 && c[k] < s[k]);
        inside.then(|| {
            (c[1] as usize * s[2] as usize + c[2] as usize) * s[0] as usize + c[0] as usize
        })
    }

    /// The state id of a cell (0 outside).
    pub fn at(&self, c: Cell) -> u16 {
        self.index(c).map_or(0, |k| self.ids[k])
    }
}

/// The cell at `pos` along the axis in the line (y, c).
pub fn cell(axis: Axis, pos: i32, y: i32, c: i32) -> Cell {
    match axis {
        Axis::X => [pos, y, c],
        Axis::Z => [c, y, pos],
    }
}

/// (position along the axis, cross coordinate) of a cell.
pub fn along(axis: Axis, c: Cell) -> (i32, i32) {
    match axis {
        Axis::X => (c[0], c[2]),
        Axis::Z => (c[2], c[0]),
    }
}

fn other(a: Axis) -> Axis {
    match a {
        Axis::X => Axis::Z,
        Axis::Z => Axis::X,
    }
}

const AXES: [Axis; 2] = [Axis::X, Axis::Z];

fn ord(a: Axis) -> u8 {
    match a {
        Axis::X => 0,
        Axis::Z => 1,
    }
}

// ------------------------------------------------------------------------------------------------ stretches

/// A periodic stretch of one line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    axis: Axis,
    y: i32,
    c: i32,
    from: i32,
    to: i32,
    p: i32,
}

type Key = (u8, i32, i32);

impl Run {
    fn key(&self) -> Key {
        (ord(self.axis), self.from, self.to)
    }
    fn cell(&self, pos: i32) -> Cell {
        cell(self.axis, pos, self.y, self.c)
    }
}

/// The maximal periodic stretches (from, to, period) of a line without `TAKEN` cells, each with its smallest period, from block to block (air may
/// lie inside), at least `min` cells and three periods long.
fn stretches(line: &[u16], min: usize, out: &mut Vec<(usize, usize, usize)>) {
    out.clear();
    let n = line.len();
    for p in 1..=MAX_PERIOD.min(n / 3) {
        let need = min.max(3 * p);
        let mut i = 0;
        while i + need <= n {
            let mut j = i;
            while j + p < n && line[j] == line[j + p] {
                j += 1;
            }
            let (mut a, mut b) = (i, j + p - 1);
            if b + 1 - a >= need {
                while a <= b && line[a] == 0 {
                    a += 1;
                }
                while b > a && line[b] == 0 {
                    b -= 1;
                }
                let smaller =
                    |o: &(usize, usize, usize)| p.is_multiple_of(o.2) && o.0 <= a && o.1 >= b;
                if a <= b && b + 1 - a >= need && !out.iter().any(smaller) {
                    out.push((a, b, p));
                }
            }
            i = j + 1;
        }
    }
}

struct Search<'a> {
    g: &'a Grid,
    taken: Vec<bool>,
}

impl Search<'_> {
    fn id(&self, c: Cell) -> u16 {
        match self.g.index(c) {
            Some(k) if self.taken[k] => TAKEN,
            Some(k) => self.g.ids[k],
            None => 0,
        }
    }

    /// Stretches in the free parts of one line between `from` and `to`.
    #[allow(clippy::too_many_arguments)]
    fn line(
        &self,
        axis: Axis,
        y: i32,
        c: i32,
        from: i32,
        to: i32,
        min: usize,
        buf: &mut Buf,
        out: &mut Vec<Run>,
    ) {
        buf.line.clear();
        buf.line
            .extend((from..=to).map(|pos| self.id(cell(axis, pos, y, c))));
        let mut a = 0;
        while a < buf.line.len() {
            if buf.line[a] == 0 || buf.line[a] == TAKEN {
                a += 1;
                continue;
            }
            let b = (a..buf.line.len())
                .find(|&k| buf.line[k] == TAKEN)
                .unwrap_or(buf.line.len());
            stretches(&buf.line[a..b], min, &mut buf.found);
            let o = from + a as i32;
            out.extend(buf.found.iter().map(|&(f, t, p)| Run {
                axis,
                y,
                c,
                from: o + f as i32,
                to: o + t as i32,
                p: p as i32,
            }));
            a = b;
        }
    }

    fn all(&self, min: usize) -> Vec<Run> {
        let mut buf = Buf::default();
        let mut out = Vec::new();
        let s = self.g.size;
        for axis in AXES {
            let (n, w) = match axis {
                Axis::X => (s[0], s[2]),
                Axis::Z => (s[2], s[0]),
            };
            for y in 0..s[1] {
                for c in 0..w {
                    self.line(axis, y, c, 0, n - 1, min, &mut buf, &mut out);
                }
            }
        }
        out
    }

    fn blocks(&self, r: &Run) -> usize {
        (r.from..=r.to)
            .filter(|&p| self.g.at(r.cell(p)) != 0)
            .count()
    }

    fn free(&self, r: &Run) -> bool {
        (r.from..=r.to).all(|p| self.id(r.cell(p)) != TAKEN)
    }

    fn take(&mut self, r: &Run) {
        self.mark(r, true);
    }

    /// Marks the run's blocks (its air stays free for others).
    fn mark(&mut self, r: &Run, v: bool) {
        for p in r.from..=r.to {
            if let Some(k) = self.g.index(r.cell(p)).filter(|&k| self.g.ids[k] != 0) {
                self.taken[k] = v;
            }
        }
    }

    /// Step 1a: the long stretches, the one with the most blocks first; one that lost cells to another is cut into what is left of it.
    fn longs(&mut self) -> Vec<Run> {
        let cand = self.all(LONG);
        let mut support: HashMap<Key, u32> = HashMap::new();
        for r in &cand {
            *support.entry(r.key()).or_default() += 1;
        }
        // ties: the ends more lines share, the smaller period, then the position
        type Item = (usize, u32, std::cmp::Reverse<(i32, u8, i32, i32, i32, i32)>);
        let item = |s: &Self, r: &Run| -> Item {
            (
                s.blocks(r),
                support.get(&r.key()).copied().unwrap_or(0),
                std::cmp::Reverse((r.p, ord(r.axis), r.y, r.c, r.from, r.to)),
            )
        };
        let mut heap: BinaryHeap<Item> = cand.iter().map(|r| item(self, r)).collect();
        let mut out = Vec::new();
        let mut buf = Buf::default();
        let mut again = Vec::new();
        while let Some((_, _, std::cmp::Reverse((p, a, y, c, from, to)))) = heap.pop() {
            let r = Run {
                axis: AXES[a as usize],
                y,
                c,
                from,
                to,
                p,
            };
            if self.free(&r) {
                self.take(&r);
                out.push(r);
                continue;
            }
            again.clear();
            self.line(r.axis, y, c, from, to, LONG, &mut buf, &mut again);
            heap.extend(again.iter().map(|r| item(self, r)));
        }
        out
    }

    /// Step 1b: few lanes that end a little outside a much larger bundle are cut to its ends (the cut cells are free again).
    fn snap(&mut self, runs: &mut [Run]) {
        let mut n: BTreeMap<Key, usize> = BTreeMap::new();
        for r in runs.iter() {
            *n.entry(r.key()).or_default() += 1;
        }
        let mut anchors: Vec<(Key, usize)> = n.iter().map(|(k, v)| (*k, *v)).collect();
        anchors.sort_by_key(|(k, v)| (std::cmp::Reverse(*v), *k));
        for r in runs.iter_mut() {
            let (a, from, to) = r.key();
            let mine = n[&(a, from, to)];
            let hit = anchors
                .iter()
                .take_while(|(_, v)| *v > 4 * mine)
                .find(|((b, f, t), _)| {
                    *b == a
                        && *f >= from
                        && *t <= to
                        && f - from <= SNAP
                        && to - t <= SNAP
                        && (t - f + 1) >= 3 * r.p
                });
            if let Some(&((_, f, t), _)) = hit {
                self.mark(r, false);
                (r.from, r.to) = (f, t);
                self.mark(r, true);
            }
        }
    }

    /// Step 1c: stretches of `SHORT` cells or more in what is left, taken when they have company:
    /// - they share an end with a lane beside them (same axis, at most one cell away in y and c), or
    /// - they go on, in the same state, where a lane of the other axis ends, or
    /// - lanes side by side share both ends and hold `LONG` blocks together.
    ///
    /// Repeated until nothing is added: an accepted one is company for the next.
    fn shorts(&mut self, runs: &mut Vec<Run>) {
        for _ in 0..16 {
            let mut groups: BTreeMap<Key, Vec<Run>> = BTreeMap::new();
            for r in self.all(SHORT) {
                groups.entry(r.key()).or_default().push(r);
            }
            // (axis, the end's position, y, c) of every lane, for "shares an end"; the end cells for "goes on"
            let mut ends: HashSet<(u8, i32, i32, i32)> = HashSet::new();
            let mut tips: HashMap<(u8, Cell), u16> = HashMap::new();
            for r in runs.iter() {
                for e in [r.from, r.to] {
                    ends.insert((ord(r.axis), e, r.y, r.c));
                    tips.insert((ord(r.axis), r.cell(e)), self.g.at(r.cell(e)));
                }
            }
            let mut sets: Vec<(usize, Key, Vec<Run>)> = Vec::new();
            for (k, v) in groups {
                let pos: Vec<(i32, i32)> = v.iter().map(|r| (r.y, r.c)).collect();
                for comp in components(&pos, |a, b| {
                    (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1
                }) {
                    let set: Vec<Run> = comp.iter().map(|&i| v[i]).collect();
                    let lanes: BTreeSet<(i32, i32)> = set.iter().map(|r| (r.y, r.c)).collect();
                    let blocks: usize = set.iter().map(|r| self.blocks(r)).sum();
                    if lanes.len() >= 2 && blocks >= LONG {
                        sets.push((blocks, k, set));
                        continue;
                    }
                    for r in set {
                        let beside = [r.from, r.to].iter().any(|&e| {
                            (-1..=1).any(|dy| {
                                (-1..=1).any(|dc| ends.contains(&(k.0, e, r.y + dy, r.c + dc)))
                            })
                        });
                        let o = ord(other(r.axis));
                        let goes_on =
                            [(r.from, r.from - 1), (r.to, r.to + 1)]
                                .iter()
                                .any(|&(e, next)| {
                                    let (a, b) = (r.cell(e), r.cell(next));
                                    let same = |t: &u16| self.name(*t) == self.name(self.g.at(a));
                                    // the corner cell is the other line's last one, or the line runs past its end
                                    let side = (-1..=1).map(|d| match r.axis {
                                        Axis::X => [a[0], a[1], a[2] + d],
                                        Axis::Z => [a[0] + d, a[1], a[2]],
                                    });
                                    std::iter::once(b)
                                        .chain(side)
                                        .any(|c| tips.get(&(o, c)).is_some_and(same))
                                });
                        if beside || goes_on {
                            sets.push((self.blocks(&r), k, vec![r]));
                        }
                    }
                }
            }
            sets.sort_by_key(|(n, k, v)| (std::cmp::Reverse(*n), *k, v[0].y, v[0].c, v[0].p));
            let before = runs.len();
            for (n, _, set) in sets {
                let left: Vec<Run> = set.iter().copied().filter(|r| self.free(r)).collect();
                // a set that lost lanes to a larger one is judged again in the next round
                if set.len() > 1 && left.iter().map(|r| self.blocks(r)).sum::<usize>() < LONG.min(n)
                {
                    continue;
                }
                for r in left {
                    // two periods over the same ends of one line: the first
                    if self.free(&r) {
                        self.take(&r);
                        runs.push(r);
                    }
                }
            }
            if runs.len() == before {
                break;
            }
        }
    }

    fn name(&self, id: u16) -> &str {
        if id == 0 {
            return "";
        }
        self.g
            .states
            .get(id as usize - 1)
            .map_or("", |s| s.name.as_str())
    }
}

#[derive(Default)]
struct Buf {
    line: Vec<u16>,
    found: Vec<(usize, usize, usize)>,
}

/// Connected components of points (indices, ascending; components by their first index). `near` needs only hold within two cells in y and c.
fn components(
    pos: &[(i32, i32)],
    near: impl Fn((i32, i32), (i32, i32)) -> bool,
) -> Vec<Vec<usize>> {
    let mut at: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, p) in pos.iter().enumerate() {
        at.entry(*p).or_default().push(i);
    }
    let mut seen = vec![false; pos.len()];
    let mut out = Vec::new();
    for s in 0..pos.len() {
        if seen[s] {
            continue;
        }
        seen[s] = true;
        let mut comp = vec![s];
        let mut k = 0;
        while k < comp.len() {
            let a = pos[comp[k]];
            k += 1;
            for dy in -2..=2 {
                for dc in -2..=2 {
                    let b = (a.0 + dy, a.1 + dc);
                    if !near(a, b) {
                        continue;
                    }
                    for &j in at.get(&b).into_iter().flatten() {
                        if !seen[j] {
                            seen[j] = true;
                            comp.push(j);
                        }
                    }
                }
            }
        }
        comp.sort_unstable();
        out.push(comp);
    }
    out
}

fn gcd(a: i32, b: i32) -> i32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// Lanes with the same ends whose common period stays within bounds, as one bundle.
fn bundles(g: &Grid, runs: &[Run]) -> Vec<Bundle> {
    let mut by: BTreeMap<Key, Vec<Run>> = BTreeMap::new();
    for r in runs {
        by.entry(r.key()).or_default().push(*r);
    }
    let mut out = Vec::new();
    for ((a, from, to), mut v) in by {
        let cap = (MAX_PERIOD as i32).min((to - from + 1) / 2);
        v.sort_by_key(|r| (r.y, r.c));
        let mut ps: Vec<i32> = v.iter().map(|r| r.p).collect();
        ps.sort_unstable_by_key(|p| std::cmp::Reverse(*p));
        ps.dedup();
        // periods, large first, each into the first pack whose common period stays within the cap
        let mut packs: Vec<(i32, Vec<i32>)> = Vec::new();
        for p in ps {
            let l = |q: i32| q / gcd(q, p) * p;
            match packs.iter_mut().find(|(q, _)| l(*q) <= cap.max(*q)) {
                Some(k) => {
                    k.0 = l(k.0);
                    k.1.push(p);
                }
                None => packs.push((p, vec![p])),
            }
        }
        for (period, ps) in packs {
            let lanes: Vec<&Run> = v.iter().filter(|r| ps.contains(&r.p)).collect();
            out.push(bundle(g, AXES[a as usize], from, to, period, &lanes));
        }
    }
    number(&mut out);
    out
}

fn bundle(g: &Grid, axis: Axis, from: i32, to: i32, period: i32, runs: &[&Run]) -> Bundle {
    let mut states: Vec<St> = Vec::new();
    let mut ix: HashMap<u16, u16> = HashMap::new();
    let mut cells = vec![vec![None; runs.len()]; period as usize];
    let mut lanes = Vec::with_capacity(runs.len());
    for (l, r) in runs.iter().enumerate() {
        let mut count: BTreeMap<u16, usize> = BTreeMap::new();
        for pos in from..(from + period).min(to + 1) {
            let id = g.at(r.cell(pos));
            if id == 0 {
                continue;
            }
            let k = *ix.entry(id).or_insert_with(|| {
                states.push(g.states[id as usize - 1].clone());
                states.len() as u16 - 1
            });
            cells[pos.rem_euclid(period) as usize][l] = Some(k);
            *count.entry(k).or_default() += 1;
        }
        let state = count
            .iter()
            .max_by_key(|(k, n)| (**n, std::cmp::Reverse(**k)))
            .map_or(0, |(k, _)| *k);
        lanes.push(Lane {
            y: r.y,
            c: r.c,
            state,
        });
    }
    Bundle {
        id: 0,
        axis,
        from,
        to,
        period: period as u16,
        lanes,
        states,
        level: 0,
        scaffold: Vec::new(),
        targets: Vec::new(),
        cells,
    }
}

/// Orders bundles (level, then the most blocks first) and numbers them.
pub fn number(v: &mut [Bundle]) {
    v.sort_by_cached_key(|b| {
        let l = b.lanes.first().map_or((0, 0), |l| (l.y, l.c));
        (
            b.level,
            std::cmp::Reverse(blocks(b)),
            ord(b.axis),
            b.from,
            b.to,
            l,
            b.period,
        )
    });
    for (i, b) in v.iter_mut().enumerate() {
        b.id = i as u32;
    }
}

/// The state index of lane `l` at `pos`.
pub fn state_at(b: &Bundle, l: usize, pos: i32) -> Option<u16> {
    b.cells[pos.rem_euclid(i32::from(b.period)) as usize][l]
}

/// Blocks of one lane.
pub fn lane_blocks(b: &Bundle, l: usize) -> usize {
    (b.from..=b.to)
        .filter(|&p| state_at(b, l, p).is_some())
        .count()
}

/// Blocks of a bundle.
pub fn blocks(b: &Bundle) -> usize {
    (0..b.lanes.len()).map(|l| lane_blocks(b, l)).sum()
}

// ------------------------------------------------------------------------------------------------ what a lane is

/// What a lane is part of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// a machine: the lanes of one cross-section component share the number
    Machine(u32),
    Loader,
    /// droppers or hoppers feeding each other along the lane
    Transport,
    Water,
    Ice,
    Rail,
    Slab,
    /// anything else, under this name
    Plain(String),
}

/// Every lane of the bundles, numbered through, and which one holds each cell.
pub struct Lanes {
    /// (bundle index, lane index)
    pub list: Vec<(u32, u32)>,
    /// per cell of the grid: index into `list`, or `NONE`
    pub owner: Vec<u32>,
    pub kind: Vec<Kind>,
    pub sorters: Vec<rules::Sorter>,
    /// shulker boxes a piston or dispenser stands at, and dispensers loaded with shulker boxes
    pub loaders: BTreeSet<Cell>,
}

fn facing(s: &St) -> Option<Cell> {
    Some(match s.prop("facing")? {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        "east" => [1, 0, 0],
        "up" => [0, 1, 0],
        "down" => [0, -1, 0],
        _ => return None,
    })
}

pub fn add(a: Cell, b: Cell) -> Cell {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

const FACES: [Cell; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

fn circuit(n: &str) -> bool {
    crate::build::sequence::difficulty::circuit(n) || crate::build::machine::is_part(n)
}

/// The shulker boxes pistons and dispensers work on, and the dispensers that place shulker boxes (they hold some).
fn loaders(bp: &Blueprint, g: &Grid) -> (BTreeSet<Cell>, HashSet<Cell>) {
    let (mut found, mut parts) = (BTreeSet::new(), HashSet::new());
    let shulker = |c: Cell| match g.at(c) {
        0 => false,
        k => g.states[k as usize - 1].name.ends_with("shulker_box"),
    };
    for b in &bp.blocks {
        let n = bp
            .palette
            .get(b.s as usize)
            .map_or("", |p| S::bare(&p.name));
        if !matches!(n, "dispenser" | "piston" | "sticky_piston") {
            continue;
        }
        let c = [b.x, b.y, b.z];
        let near: Vec<Cell> = FACES
            .iter()
            .map(|d| add(c, *d))
            .filter(|n| shulker(*n))
            .collect();
        let holds = n == "dispenser"
            && b.nbt
                .as_ref()
                .and_then(|n| n.get("Items"))
                .is_some_and(|l| {
                    list(l).iter().any(|i| {
                        i.get("id")
                            .is_some_and(|v| js_string(v).ends_with("shulker_box"))
                    })
                });
        if near.is_empty() && !holds {
            continue;
        }
        parts.insert(c);
        parts.extend(near.iter().copied());
        if near.is_empty() {
            found.insert(c);
        }
        found.extend(near);
    }
    (found, parts)
}

impl Lanes {
    pub fn new(bp: &Blueprint, g: &Grid, bundles: &[Bundle]) -> Lanes {
        let mut list = Vec::new();
        let mut owner = vec![NONE; g.ids.len()];
        for (bi, b) in bundles.iter().enumerate() {
            for (l, lane) in b.lanes.iter().enumerate() {
                let id = list.len() as u32;
                list.push((bi as u32, l as u32));
                for p in b.from..=b.to {
                    if state_at(b, l, p).is_some() {
                        if let Some(k) = g.index(cell(b.axis, p, lane.y, lane.c)) {
                            owner[k] = id;
                        }
                    }
                }
            }
        }
        let sorters = rules::detect(bp);
        let (found, parts) = loaders(bp, g);
        let of = |c: Cell| g.index(c).map(|k| owner[k]).filter(|o| *o != NONE);
        let in_sorter: HashSet<u32> = sorters
            .iter()
            .flat_map(|s| [s.upper, s.lower, s.comparator])
            .filter_map(of)
            .collect();
        let in_loader: HashSet<u32> = parts.iter().filter_map(|c| of(*c)).collect();
        // the kind a lane has by itself; a circuit lane is a machine's (numbered below)
        let mut kind: Vec<Kind> = Vec::with_capacity(list.len());
        let mut machine: Vec<bool> = vec![false; list.len()];
        for (i, &(bi, l)) in list.iter().enumerate() {
            let b = &bundles[bi as usize];
            let mut names: BTreeMap<&str, usize> = BTreeMap::new();
            for row in &b.cells {
                if let Some(s) = row[l as usize] {
                    *names.entry(b.states[s as usize].name.as_str()).or_default() += 1;
                }
            }
            let id = i as u32;
            let st = &b.states[b.lanes[l as usize].state as usize];
            let n = st.name.as_str();
            let feeds = facing(st).is_some_and(|f| along(b.axis, f).0 != 0);
            kind.push(if in_loader.contains(&id) {
                Kind::Loader
            } else if in_sorter.contains(&id) {
                machine[i] = true;
                Kind::Machine(0)
            } else if (n == "dropper" || n == "hopper") && feeds {
                Kind::Transport
            } else if n == "water" {
                Kind::Water
            } else if n.ends_with("ice") {
                Kind::Ice
            } else if n.ends_with("rail") {
                Kind::Rail
            } else if n.ends_with("_slab") {
                Kind::Slab
            } else if names.keys().any(|n| circuit(n)) {
                machine[i] = true;
                Kind::Machine(0)
            } else {
                Kind::Plain(content(&names))
            });
        }
        // machines: circuit lanes of one bundle side by side (diagonals count: dust climbs), or with one lane between them (power and
        // comparators go through a block)
        let mut next = 0u32;
        let mut first = 0usize;
        for b in bundles {
            let n = b.lanes.len();
            let idx: Vec<usize> = (first..first + n).filter(|&i| machine[i]).collect();
            let lanes: HashSet<(i32, i32)> = b.lanes.iter().map(|l| (l.y, l.c)).collect();
            let pos: Vec<(i32, i32)> = idx
                .iter()
                .map(|&i| (b.lanes[i - first].y, b.lanes[i - first].c))
                .collect();
            let near = |a: (i32, i32), z: (i32, i32)| {
                let (dy, dc) = (z.0 - a.0, z.1 - a.1);
                let straight =
                    (dy == 0 || dc == 0) && lanes.contains(&(a.0 + dy / 2, a.1 + dc / 2));
                (dy.abs() <= 1 && dc.abs() <= 1) || straight
            };
            for comp in components(&pos, near) {
                for k in comp {
                    kind[idx[k]] = Kind::Machine(next);
                }
                next += 1;
            }
            first += n;
        }
        Lanes {
            list,
            owner,
            kind,
            sorters,
            loaders: found,
        }
    }

    pub fn of(&self, g: &Grid, c: Cell) -> Option<u32> {
        g.index(c).map(|k| self.owner[k]).filter(|o| *o != NONE)
    }
}

/// The block that makes up half of a pattern or more, else all its names.
fn content(names: &BTreeMap<&str, usize>) -> String {
    let all: usize = names.values().sum();
    let mut v: Vec<(&str, usize)> = names.iter().map(|(k, n)| (*k, *n)).collect();
    v.sort_by_key(|(k, n)| (std::cmp::Reverse(*n), *k));
    match v.first() {
        Some((k, n)) if 2 * n > all || v.len() == 1 => (*k).to_string(),
        _ => format!(
            "pattern {}",
            v.iter()
                .take(6)
                .map(|(k, _)| *k)
                .collect::<Vec<_>>()
                .join("+")
        ),
    }
}

// ------------------------------------------------------------------------------------------------ features

/// The side of the box a line lies on: outside the middle third on either horizontal axis.
fn place(size: [i32; 3], x2: i32, z2: i32) -> String {
    // x2, z2: twice the middle of the line
    let side = |v2: i32, n: i32, lo: &'static str, hi: &'static str| {
        if 3 * v2 < 2 * (n - 1) {
            lo
        } else if 3 * v2 > 4 * (n - 1) {
            hi
        } else {
            ""
        }
    };
    let (ns, ew) = (
        side(z2, size[2], "north", "south"),
        side(x2, size[0], "west", "east"),
    );
    match (ns, ew) {
        ("", "") => "middle".into(),
        ("", e) => e.into(),
        (n, "") => n.into(),
        (n, e) => format!("{n}-{e}"),
    }
}

#[derive(Default)]
struct Acc {
    count: usize,
    lanes: Vec<u32>,
    lo: Option<Cell>,
    hi: Cell,
}

impl Acc {
    fn cover(&mut self, a: Cell, b: Cell) {
        let lo = self.lo.get_or_insert(a);
        for k in 0..3 {
            lo[k] = lo[k].min(a[k]).min(b[k]);
        }
        for k in 0..3 {
            self.hi[k] = self.hi[k].max(a[k]).max(b[k]);
        }
    }
}

/// A group: the same feature on the same side of the box, along the same axis, with the same ends.
type GKey = (String, Option<u8>, i32, i32);

fn name_features(g: &Grid, bundles: &[Bundle], ls: &Lanes) -> Vec<Feature> {
    let mut acc: BTreeMap<String, BTreeMap<GKey, Acc>> = BTreeMap::new();
    let ends = |i: u32| {
        let (bi, l) = ls.list[i as usize];
        let (b, lane) = (
            &bundles[bi as usize],
            &bundles[bi as usize].lanes[l as usize],
        );
        (
            b,
            l as usize,
            cell(b.axis, b.from, lane.y, lane.c),
            cell(b.axis, b.to, lane.y, lane.c),
        )
    };
    let gkey = |i: u32| -> GKey {
        let (b, _, a, z) = ends(i);
        (
            place(g.size, a[0] + z[0], a[2] + z[2]),
            Some(ord(b.axis)),
            b.from,
            b.to,
        )
    };
    let loose = |c: Cell| -> GKey { (place(g.size, 2 * c[0], 2 * c[2]), None, 0, 0) };
    // machines: by their component
    let mut comps: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut plain: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for (i, k) in ls.kind.iter().enumerate() {
        let name = match k {
            Kind::Machine(m) => {
                comps.entry(*m).or_default().push(i as u32);
                continue;
            }
            // counted by shulker box below
            Kind::Loader => continue,
            Kind::Transport => "item transport line".to_string(),
            Kind::Water => "water channel".into(),
            Kind::Ice => "ice lane".into(),
            Kind::Rail => "rail line".into(),
            Kind::Slab => "slab floor".into(),
            Kind::Plain(n) => n.clone(),
        };
        plain.entry(name).or_default().push(i as u32);
    }
    for (name, v) in plain {
        for i in v {
            let (b, l, a, z) = ends(i);
            let e = acc
                .entry(name.clone())
                .or_default()
                .entry(gkey(i))
                .or_default();
            e.count += lane_blocks(b, l);
            e.lanes.push(i);
            e.cover(a, z);
        }
    }
    let mut sorts: HashSet<u32> = HashSet::new();
    let machine = |c: Cell| match ls.of(g, c).map(|o| &ls.kind[o as usize]) {
        Some(Kind::Machine(m)) => Some(*m),
        _ => None,
    };
    for s in &ls.sorters {
        sorts.extend(
            [s.upper, s.lower, s.comparator]
                .iter()
                .filter_map(|c| machine(*c)),
        );
        let e = acc.entry("sorter".into()).or_default();
        let e = e
            .entry(ls.of(g, s.upper).map_or_else(|| loose(s.upper), gkey))
            .or_default();
        e.count += 1;
        e.cover(s.upper, s.lower);
        e.cover(s.comparator, s.comparator);
        if let Some(i) = ls.of(g, s.upper).filter(|i| !e.lanes.contains(i)) {
            e.lanes.push(i);
        }
    }
    for c in &ls.loaders {
        let e = acc.entry("shulker loader".into()).or_default();
        let e = e
            .entry(ls.of(g, *c).map_or_else(|| loose(*c), gkey))
            .or_default();
        e.count += 1;
        e.cover(*c, *c);
        if let Some(i) = ls.of(g, *c).filter(|i| !e.lanes.contains(i)) {
            e.lanes.push(i);
        }
    }
    for (m, v) in comps {
        if sorts.contains(&m) {
            continue;
        }
        let mut names: BTreeMap<&str, usize> = BTreeMap::new();
        for &i in &v {
            let (b, l, ..) = ends(i);
            for row in &b.cells {
                if let Some(s) = row[l] {
                    let n = b.states[s as usize].name.as_str();
                    if circuit(n) {
                        *names.entry(n).or_default() += 1;
                    }
                }
            }
        }
        let mut top: Vec<(&str, usize)> = names.into_iter().collect();
        top.sort_by_key(|(k, n)| (std::cmp::Reverse(*n), *k));
        let mut top: Vec<&str> = top.iter().take(3).map(|(k, _)| *k).collect();
        top.sort_unstable();
        let name = format!("machine {}", top.join("+"));
        let e = acc.entry(name).or_default().entry(gkey(v[0])).or_default();
        let b = ends(v[0]).0;
        // one machine per period
        e.count += ((b.to - b.from + 1) / i32::from(b.period)) as usize;
        for &i in &v {
            let (_, _, a, z) = ends(i);
            e.cover(a, z);
        }
        e.lanes.extend(v);
    }
    let mut out: Vec<Feature> = acc
        .into_iter()
        .map(|(name, m)| {
            let mut v: Vec<(GKey, Acc)> = m.into_iter().collect();
            v.sort_by(|a, b| (b.1.count, &a.0).cmp(&(a.1.count, &b.0)));
            let next = continues(g, bundles, ls, &v);
            let groups: Vec<Group> = v
                .iter()
                .zip(next)
                .map(|((k, a), continues)| Group {
                    place: k.0.clone(),
                    axis: k.1.map(|a| AXES[a as usize]),
                    count: a.count,
                    from: a.lo.unwrap_or_default(),
                    to: a.hi,
                    continues,
                })
                .collect();
            Feature {
                count: groups.iter().map(|g| g.count).sum(),
                name,
                groups,
            }
        })
        .collect();
    out.sort_by(|a, b| (b.count, &a.name).cmp(&(a.count, &b.name)));
    out
}

/// For every group the one it goes on from: a lane ends where a lane of the other group begins, on the other axis. Which of the two comes first:
/// the one whose blocks face the joint (items flow that way), else the larger one.
fn continues(g: &Grid, bundles: &[Bundle], ls: &Lanes, v: &[(GKey, Acc)]) -> Vec<Option<usize>> {
    // (cell, axis) -> (group, the lane's blocks face this end)
    let mut tips: BTreeMap<(Cell, u8), (usize, bool)> = BTreeMap::new();
    for (k, (_, a)) in v.iter().enumerate() {
        for &i in &a.lanes {
            let (bi, l) = ls.list[i as usize];
            let b = &bundles[bi as usize];
            let lane = &b.lanes[l as usize];
            for (pos, out) in [(b.from, -1), (b.to, 1)] {
                let c = cell(b.axis, pos, lane.y, lane.c);
                let toward = match g.at(c) {
                    0 => false,
                    s => {
                        facing(&g.states[s as usize - 1]).is_some_and(|f| along(b.axis, f).0 == out)
                    }
                };
                tips.insert((c, ord(b.axis)), (k, toward));
            }
        }
    }
    let mut votes: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for ((c, a), (k, toward)) in tips.iter().filter(|((_, a), _)| *a == 0) {
        let _ = a;
        for dx in -1..=1 {
            for dz in -1..=1 {
                let Some((m, t)) = tips.get(&(add(*c, [dx, 0, dz]), 1)) else {
                    continue;
                };
                if m == k {
                    continue;
                }
                // (the one that goes on, the one before it)
                let pair = match (toward, t) {
                    (true, false) => (*m, *k),
                    (false, true) => (*k, *m),
                    _ => (*k.max(m), *k.min(m)),
                };
                *votes.entry(pair).or_default() += 1;
            }
        }
    }
    let mut best: Vec<Option<(usize, usize)>> = vec![None; v.len()];
    for ((next, prev), n) in votes {
        if best[next].is_none_or(|(_, m)| n > m) {
            best[next] = Some((prev, n));
        }
    }
    best.into_iter().map(|b| b.map(|(p, _)| p)).collect()
}

/// Steps 1 and 2: bundles, named features, and the cells no lane covers. Levels and scaffold are still empty (`levels::assign`, then `scaffold::mark`).
pub fn features(bp: &Blueprint) -> Features {
    let g = Grid::new(bp);
    let mut s = Search {
        g: &g,
        taken: vec![false; g.ids.len()],
    };
    let mut runs = s.longs();
    s.snap(&mut runs);
    s.shorts(&mut runs);
    let mut rest = Vec::new();
    for y in 0..g.size[1] {
        for z in 0..g.size[2] {
            for x in 0..g.size[0] {
                if !matches!(s.id([x, y, z]), 0 | TAKEN) {
                    rest.push([x, y, z]);
                }
            }
        }
    }
    let bundles = bundles(&g, &runs);
    let ls = Lanes::new(bp, &g, &bundles);
    Features {
        features: name_features(&g, &bundles, &ls),
        bundles,
        rest,
    }
}

/// The whole analysis: features, then levels, then scaffold and targets.
pub fn all(bp: &Blueprint) -> Features {
    let mut f = features(bp);
    super::levels::assign(bp, &mut f);
    super::scaffold::mark(bp, &mut f);
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::nbt::Nbt;
    use crate::work::jobs::blueprint::BpBlock;
    use std::sync::Arc;

    type P<'a> = &'a [(&'a str, &'a str)];

    struct B(Blueprint);

    impl B {
        fn new(size: [i32; 3]) -> B {
            B(Blueprint {
                size,
                palette: Vec::new(),
                blocks: Vec::new(),
                entities: Vec::new(),
                data_version: 3955,
                offset: None,
            })
        }
        fn put(&mut self, at: Cell, n: &str, p: P, nbt: Option<Arc<Nbt>>) {
            let s = PState {
                name: format!("minecraft:{n}"),
                props: p
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            };
            let k = self
                .0
                .palette
                .iter()
                .position(|o| *o == s)
                .unwrap_or_else(|| {
                    self.0.palette.push(s);
                    self.0.palette.len() - 1
                });
            assert!(
                !self.0.blocks.iter().any(|b| [b.x, b.y, b.z] == at),
                "{at:?} twice"
            );
            self.0.blocks.push(BpBlock {
                x: at[0],
                y: at[1],
                z: at[2],
                s: k as u32,
                nbt,
            });
        }
        /// A sorter slice at x: the filter over the locked hopper (its exit `out`), a comparator south of the filter on a stone.
        fn sorter(&mut self, x: i32, y: i32, z: i32, out: &str) {
            // the world decides `powered`: it differs from slice to slice
            let on = if x % 3 == 0 { "true" } else { "false" };
            self.put(
                [x, y, z],
                "hopper",
                &[("facing", out), ("enabled", "false")],
                None,
            );
            self.put(
                [x, y + 1, z],
                "hopper",
                &[("facing", "down"), ("enabled", "true")],
                Some(filter()),
            );
            self.put([x, y, z + 1], "stone", &[], None);
            let p = [("facing", "north"), ("mode", "compare"), ("powered", on)];
            self.put([x, y + 1, z + 1], "comparator", &p, None);
        }
    }

    /// A hopper's contents: one item and a renamed one.
    fn filter() -> Arc<Nbt> {
        let item = |slot: i8, named: bool| {
            let mut c = vec![
                (
                    "id".to_string(),
                    Nbt::String("minecraft:cobblestone".into()),
                ),
                ("Slot".to_string(), Nbt::Byte(slot)),
                ("count".to_string(), Nbt::Int(1)),
            ];
            if named {
                let name = (
                    "minecraft:custom_name".to_string(),
                    Nbt::String("\"x\"".into()),
                );
                c.push(("components".to_string(), Nbt::Compound(vec![name])));
            }
            Nbt::Compound(c)
        };
        Arc::new(Nbt::Compound(vec![(
            "Items".into(),
            Nbt::List(10, vec![item(0, false), item(1, true)]),
        )]))
    }

    /// Every block is in exactly one lane, with its state, or in `rest`.
    fn exact(bp: &Blueprint, f: &Features) {
        let g = Grid::new(bp);
        let mut seen: BTreeMap<Cell, St> = BTreeMap::new();
        for b in &f.bundles {
            assert_eq!(b.cells.len(), b.period as usize);
            for (l, lane) in b.lanes.iter().enumerate() {
                for p in b.from..=b.to {
                    if let Some(s) = state_at(b, l, p) {
                        let c = cell(b.axis, p, lane.y, lane.c);
                        assert!(
                            seen.insert(c, b.states[s as usize].clone()).is_none(),
                            "{c:?} twice"
                        );
                    }
                }
            }
        }
        for c in &f.rest {
            let s = g.states[g.at(*c) as usize - 1].clone();
            assert!(seen.insert(*c, s).is_none(), "{c:?} twice");
        }
        assert_eq!(seen.len(), g.cells);
        for (c, s) in &seen {
            assert_eq!(*s, g.states[g.at(*c) as usize - 1], "{c:?}");
        }
    }

    fn feature<'a>(f: &'a Features, n: &str) -> &'a Feature {
        f.features
            .iter()
            .find(|x| x.name == n)
            .unwrap_or_else(|| panic!("no {n}: {:?}", f.features))
    }

    /// place, axis, count, from, to, continues
    type G<'a> = (&'a str, Option<Axis>, usize, Cell, Cell, Option<usize>);
    fn groups(f: &Feature) -> Vec<G<'_>> {
        f.groups
            .iter()
            .map(|g| (g.place.as_str(), g.axis, g.count, g.from, g.to, g.continues))
            .collect()
    }

    /// The bundle that has the lane.
    fn with(f: &Features, axis: Axis, y: i32, c: i32, pos: i32) -> &Bundle {
        f.bundles
            .iter()
            .find(|b| {
                b.axis == axis
                    && b.from <= pos
                    && pos <= b.to
                    && b.lanes.iter().any(|l| (l.y, l.c) == (y, c))
            })
            .unwrap_or_else(|| panic!("no lane {axis:?} y{y} c{c}"))
    }

    const X: Option<Axis> = Some(Axis::X);
    const Z: Option<Axis> = Some(Axis::Z);

    #[test]
    fn sweep_analyze_features_of_a_synthetic_hall() {
        let mut b = B::new([80, 12, 80]);
        for x in 30..50 {
            b.sorter(x, 1, 6, "down");
            b.sorter(x, 1, 70, "down");
        }
        // 30 droppers north, then 20 east; a dispenser row diagonally above the first leg
        for z in 21..51 {
            b.put(
                [60, 1, z],
                "dropper",
                &[("facing", "north"), ("triggered", "false")],
                None,
            );
            b.put(
                [61, 2, z],
                "dispenser",
                &[("facing", "west"), ("triggered", "false")],
                None,
            );
        }
        for x in 60..80 {
            b.put(
                [x, 1, 20],
                "dropper",
                &[("facing", "east"), ("triggered", "false")],
                None,
            );
        }
        for x in 2..28 {
            for z in 30..46 {
                b.put(
                    [x, 0, z],
                    "smooth_stone_slab",
                    &[("type", "bottom"), ("waterlogged", "false")],
                    None,
                );
            }
        }
        let abcd = ["diamond_block", "emerald_block", "gold_block", "iron_block"];
        for x in 2..34 {
            b.put([x, 5, 60], abcd[x as usize % 4], &[], None);
        }
        // pistons under observers, on their power source
        for x in 30..58 {
            b.put([x, 0, 55], "redstone_block", &[], None);
            b.put(
                [x, 1, 55],
                "piston",
                &[("extended", "false"), ("facing", "up")],
                None,
            );
            b.put(
                [x, 2, 55],
                "observer",
                &[("facing", "down"), ("powered", "false")],
                None,
            );
        }
        let mut noise = Vec::new();
        for i in 0..40 {
            let c = [(i * 37) % 78, 8 + i % 3, (i * 23 + 5) % 79];
            b.put(
                c,
                ["oak_planks", "bricks", "glass", "tuff", "calcite"][i as usize * 7 % 5],
                &[],
                None,
            );
            noise.push(c);
        }
        noise.sort_by_key(|c| (c[1], c[2], c[0]));
        let f = all(&b.0);
        exact(&b.0, &f);
        assert_eq!(f, all(&b.0), "deterministic");
        assert_eq!(f.rest, noise);

        let s = feature(&f, "sorter");
        assert_eq!(s.count, 40);
        let want: Vec<G> = vec![
            ("north", X, 20, [30, 1, 6], [49, 2, 7], None),
            ("south", X, 20, [30, 1, 70], [49, 2, 71], None),
        ];
        assert_eq!(groups(s), want);
        let d = feature(&f, "item transport line");
        assert_eq!(d.count, 50);
        let want: Vec<G> = vec![
            ("east", Z, 30, [60, 1, 21], [60, 1, 50], None),
            ("north-east", X, 20, [60, 1, 20], [79, 1, 20], Some(0)),
        ];
        assert_eq!(groups(d), want);
        assert_eq!(
            groups(feature(&f, "slab floor")),
            vec![("west", X, 416, [2, 0, 30], [27, 0, 45], None)]
        );
        let p = feature(
            &f,
            "pattern diamond_block+emerald_block+gold_block+iron_block",
        );
        assert_eq!(
            groups(p),
            vec![("south-west", X, 32, [2, 5, 60], [33, 5, 60], None)]
        );
        let m = feature(&f, "machine observer+piston+redstone_block");
        assert_eq!(
            groups(m),
            vec![("south", X, 28, [30, 0, 55], [57, 2, 55], None)]
        );
        assert_eq!(feature(&f, "machine dispenser").count, 30);
        assert_eq!(feature(&f, "stone").count, 40);
        assert_eq!(f.features.len(), 7);

        // periods: a whole sorter is one slice; the pattern repeats every four
        let so = with(&f, Axis::X, 2, 6, 40);
        assert_eq!(
            (so.from, so.to, so.period, so.level, so.lanes.len()),
            (30, 49, 1, 0, 8)
        );
        let ab = with(&f, Axis::X, 5, 60, 10);
        assert_eq!((ab.from, ab.to, ab.period), (2, 33, 4));
        let at = |pos: i32| {
            ab.states[ab.cells[pos as usize % 4][0].unwrap() as usize]
                .name
                .as_str()
        };
        assert_eq!([at(0), at(1), at(2), at(3)], abcd);

        // levels: the power source after the machine it would trigger, everything else first
        let pi = with(&f, Axis::X, 1, 55, 40);
        let src = with(&f, Axis::X, 0, 55, 40);
        assert_eq!((pi.level, src.level, src.lanes.len()), (0, 1, 1));
        assert!(f
            .bundles
            .iter()
            .all(|b| b.level == u16::from(b.id == src.id)));

        // scaffold and targets
        let floor = with(&f, Axis::X, 0, 30, 10);
        assert_eq!(floor.scaffold, (30..46).map(|z| [0, z]).collect::<Vec<_>>());
        let line = with(&f, Axis::Z, 1, 60, 30);
        assert!(
            line.scaffold.contains(&[1, 60]),
            "run on the droppers to place the dispensers above and beside"
        );
        assert!(
            pi.targets.contains(&[1, 55]),
            "the observers are clicked on the pistons"
        );
        // hoppers and comparators are no floor, and nothing stands free over the stones once their comparators (same level) wait
        assert_eq!(so.scaffold, vec![[1, 7], [1, 71]]);
        assert_eq!(ab.targets, Vec::<[i32; 2]>::new());
    }

    #[test]
    fn sweep_analyze_sorters_wait_for_the_loaders_they_feed() {
        let mut b = B::new([40, 6, 12]);
        for x in 5..33 {
            // the sorter's exit runs into a shulker box on a piston
            b.sorter(x, 2, 6, "north");
            b.put([x, 2, 5], "shulker_box", &[("facing", "up")], None);
            b.put(
                [x, 1, 5],
                "piston",
                &[("extended", "false"), ("facing", "up")],
                None,
            );
            // a floor with nothing to wait for
            b.put([x, 0, 1], "quartz_slab", &[("type", "top")], None);
        }
        let f = all(&b.0);
        exact(&b.0, &f);
        assert_eq!(
            (
                feature(&f, "sorter").count,
                feature(&f, "shulker loader").count
            ),
            (28, 28)
        );
        let level = |y, c| with(&f, Axis::X, y, c, 10).level;
        assert_eq!(
            (
                level(3, 6),
                level(2, 6),
                level(2, 5),
                level(1, 5),
                level(0, 1)
            ),
            (1, 1, 0, 0, 0)
        );
    }

    #[test]
    fn sweep_analyze_periods_and_cuts() {
        let mut out = Vec::new();
        // a a a a ... then a pattern of three with a gap
        let mut line = vec![7u16; 30];
        line.extend([0, 0]);
        line.extend([1u16, 2, 0].repeat(9));
        stretches(&line, LONG, &mut out);
        assert_eq!(out, vec![(0, 29, 1), (32, 57, 3)]);
        // the longer line keeps the crossing cell, the other one is cut there
        let mut b = B::new([70, 1, 60]);
        for x in 0..70 {
            b.put([x, 0, 30], "stone", &[], None);
        }
        for z in (0..60).filter(|z| *z != 30) {
            b.put([35, 0, z], "stone", &[], None);
        }
        let f = features(&b.0);
        exact(&b.0, &f);
        let v: Vec<_> = f.bundles.iter().map(|b| (b.axis, b.from, b.to)).collect();
        assert_eq!(
            v,
            vec![(Axis::X, 0, 69), (Axis::Z, 0, 29), (Axis::Z, 31, 59)]
        );
    }
}
