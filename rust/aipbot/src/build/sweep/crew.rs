//! The crew's board: which stroke is free, taken or done, who waits for whom, and how far every body has come. Handing strokes out takes a
//! lock; while placing there is none: a running body writes its own position and reads the one in front of it (atomics).

use super::exec::{run_stroke, Ran, Stop};
use super::types::{Plan, Stroke};
use crate::build::mover::{Mover, MoverHooks};
use crate::skills::exec::NextTick;
use crate::skills::runner::Cancel;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering::Relaxed};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};

/// No body has been on the stroke yet.
const NOT_STARTED: i32 = i32::MIN;
/// Runs that end at the same place without getting on before the stroke's open cells go to the rest.
const TRIES: u32 = 3;
/// Cells a start in the direction the bot ran last counts as farther away (it comes back along the next lane).
const SAME_DIR: f64 = 12.0;
/// Cells a stroke must be able to go on by behind one that nobody runs.
const WORTH: i32 = 8;
/// How the reason of a stroke begins that is given up because no way leads to it ([`Board::give_up`]).
pub const NO_WAY: &str = "no way: ";

pub(crate) fn add(a: &AtomicU64, n: u64) {
    a.fetch_add(n, Relaxed);
}

/// A time without a new cell that the log names (ms).
pub const STALL_MS: f64 = 60000.0;

/// When the crew last got a new cell right, and the longest time it did not (ms of the bots' clock).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flow {
    cells: u64,
    /// the last new cell (0: none yet)
    pub at: f64,
    pub longest: f64,
    /// the last stretch over [`STALL_MS`] that ended
    pub ended: (f64, f64),
}
impl Flow {
    /// `cells` are right at `ms`.
    fn see(&mut self, cells: u64, ms: f64) {
        if self.at > 0.0 {
            self.longest = self.longest.max(ms - self.at);
        }
        if cells > self.cells {
            if self.at > 0.0 && ms - self.at > STALL_MS {
                self.ended = (self.at, ms);
            }
            self.cells = cells;
            self.at = ms;
        }
    }
}

/// The job's counters (cells, ticks of all bots together).
#[derive(Debug)]
pub struct Stats {
    /// cells right after a click of ours
    pub placed: AtomicU64,
    /// cells that held the wanted state before a click
    pub already: AtomicU64,
    /// cells left over by a first pass (the return pass runs over them)
    pub missed: AtomicU64,
    /// clicks repeated because the server's state was not right
    pub again: AtomicU64,
    /// uses picked that the lane motor did not send
    pub dropped: AtomicU64,
    pub refills: AtomicU64,
    /// strokes finished
    pub strokes: AtomicU64,
    /// ticks in a stroke
    pub run_ticks: AtomicU64,
    /// ticks standing: no stroke free, or the gap to the body in front
    pub wait_ticks: AtomicU64,
    /// ticks from getting a stroke to its first step (eating, the way to the start)
    pub between_ticks: AtomicU64,
    /// the bots' wall clock (ms) of the first and the last click
    pub first_ms: AtomicU64,
    pub last_ms: AtomicU64,
    /// cells the ordinary builder placed meanwhile
    pub other: AtomicU64,
    flow: Mutex<Flow>,
}

impl Default for Stats {
    fn default() -> Stats {
        let z = AtomicU64::default;
        Stats {
            placed: z(),
            already: z(),
            missed: z(),
            again: z(),
            dropped: z(),
            refills: z(),
            strokes: z(),
            run_ticks: z(),
            wait_ticks: z(),
            between_ticks: z(),
            first_ms: AtomicU64::new(u64::MAX),
            last_ms: z(),
            other: z(),
            flow: Mutex::default(),
        }
    }
}

impl Stats {
    pub(crate) fn clicked(&self, ms: f64) {
        self.first_ms.fetch_min(ms as u64, Relaxed);
        self.last_ms.fetch_max(ms as u64, Relaxed);
        self.flow(ms);
    }
    /// The longest time without a new cell so far (ms).
    pub fn longest(&self) -> f64 {
        self.flow.lock().unwrap_or_else(|e| e.into_inner()).longest
    }
    /// The crew's flow of new cells, as of `ms`.
    pub fn flow(&self, ms: f64) -> Flow {
        let cells = self.placed.load(Relaxed) + self.other.load(Relaxed);
        let mut f = self.flow.lock().unwrap_or_else(|e| e.into_inner());
        f.see(cells, ms);
        *f
    }
    /// For the job's stats: (name, value).
    pub fn all(&self) -> Vec<(&'static str, u64)> {
        [
            ("placed", &self.placed),
            ("already", &self.already),
            ("missed", &self.missed),
            ("again", &self.again),
            ("dropped", &self.dropped),
            ("refills", &self.refills),
            ("strokes", &self.strokes),
            ("runTicks", &self.run_ticks),
            ("waitTicks", &self.wait_ticks),
            ("betweenTicks", &self.between_ticks),
        ]
        .into_iter()
        .map(|(k, v)| (k, v.load(Relaxed)))
        .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Hold {
    Open,
    Taken(String),
    Done,
}

#[derive(Debug)]
struct Inner {
    hold: Vec<Hold>,
    /// where the next run of a stroke begins (blueprint, along the axis)
    from: Vec<i32>,
    /// failed runs in a row that ended at `from`
    fails: Vec<u32>,
    /// what a bot ran last: (bundle, dir)
    last: HashMap<String, (u32, i8)>,
    /// cells given up, with the reason (blueprint)
    rest: Vec<([i32; 3], String)>,
    /// strokes given up with open cells: what stands on them comes last
    gone: Vec<bool>,
    /// not handed out for now (no way to it was found)
    parked: Vec<bool>,
    /// the strokes a bot's last trip was for
    kits: HashMap<String, Vec<usize>>,
    /// strokes given back because the body in front did not come on: the step they could go to then
    behind: Vec<Option<i32>>,
    given: Vec<Given>,
}

/// A stroke that was closed with cells left to the ordinary builder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub stroke: u32,
    /// `noWay`, `noItem`, `blocked`, `fell`, `plan`, or `closed` (the strokes were over)
    pub class: &'static str,
    pub why: String,
    /// how many cells, and the corners of the box around them (blueprint)
    pub cells: usize,
    pub lo: [i32; 3],
    pub hi: [i32; 3],
}
impl Given {
    fn new(stroke: u32, class: &'static str, why: &str, left: &[([i32; 3], String)]) -> Given {
        let end = |f: fn(i32, i32) -> i32| {
            let all = left.iter().map(|c| c.0);
            all.reduce(|a, b| [0, 1, 2].map(|k| f(a[k], b[k])))
                .unwrap_or_default()
        };
        Given {
            stroke,
            class,
            why: why.to_string(),
            cells: left.len(),
            lo: end(i32::min),
            hi: end(i32::max),
        }
    }
}

/// What [`Board::take`] gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Take {
    /// run stroke `i` (index into the plan) from `from`
    Run { i: usize, from: i32 },
    /// nothing is free now; others are still at work
    Wait,
    /// every stroke is done
    Done,
    /// strokes are left whose `After` rules can never hold
    Stuck,
}

/// The strokes of a plan and who runs which.
#[derive(Debug)]
pub struct Board {
    pub plan: Plan,
    /// blueprint minimum corner in the world
    pub off: [i32; 3],
    pub members: Vec<String>,
    pub stats: Stats,
    /// per stroke: the body's position along the axis (blueprint), never going back
    pos: Vec<AtomicI32>,
    done: Vec<AtomicBool>,
    redone: Vec<AtomicBool>,
    /// per stroke: how many bodies run on its lane (itself not counted)
    beside: Vec<AtomicU32>,
    /// per stroke: is it handed out?
    taken: Vec<AtomicBool>,
    /// per stroke: ticks its last runner took to its start
    way: Vec<AtomicU64>,
    /// per stroke its `After` rules: (index, gap); an unknown stroke counts as finished
    after: Vec<Vec<(usize, Option<u16>)>>,
    /// the cells under the lanes (blueprint)
    floors: HashSet<[i32; 3]>,
    inner: Mutex<Inner>,
}

/// Do two strokes run along the same lane somewhere (their bodies would meet)?
fn same_lane(a: &Stroke, b: &Stroke) -> bool {
    let (a0, a1) = (a.from.min(a.to), a.from.max(a.to));
    let (b0, b1) = (b.from.min(b.to), b.from.max(b.to));
    a.axis == b.axis
        && a.feet[1] == b.feet[1]
        && (a.feet[0] - b.feet[0]).abs() < 2
        && a0 <= b1
        && b0 <= a1
}

impl Board {
    pub fn new(plan: Plan, off: [i32; 3], members: Vec<String>) -> Board {
        let n = plan.strokes.len();
        let at: HashMap<u32, usize> = plan
            .strokes
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id, i))
            .collect();
        let after = plan
            .strokes
            .iter()
            .map(|s| {
                s.after
                    .iter()
                    .filter_map(|a| Some((*at.get(&a.stroke)?, a.gap)))
                    .collect()
            })
            .collect();
        Board {
            stats: Stats::default(),
            pos: (0..n).map(|_| AtomicI32::new(NOT_STARTED)).collect(),
            done: (0..n).map(|_| AtomicBool::new(false)).collect(),
            redone: (0..n).map(|_| AtomicBool::new(false)).collect(),
            beside: (0..n).map(|_| AtomicU32::new(0)).collect(),
            taken: (0..n).map(|_| AtomicBool::new(false)).collect(),
            way: (0..n).map(|_| AtomicU64::new(0)).collect(),
            after,
            floors: plan
                .strokes
                .iter()
                .flat_map(|s| {
                    (s.from.min(s.to)..=s.from.max(s.to)).map(|p| match s.axis {
                        super::types::Axis::X => [p, s.feet[0] - 1, s.feet[1]],
                        super::types::Axis::Z => [s.feet[1], s.feet[0] - 1, p],
                    })
                })
                .collect(),
            inner: Mutex::new(Inner {
                hold: vec![Hold::Open; n],
                from: plan.strokes.iter().map(|s| s.from).collect(),
                fails: vec![0; n],
                last: HashMap::new(),
                rest: Vec::new(),
                gone: vec![false; n],
                parked: vec![false; n],
                kits: HashMap::new(),
                behind: vec![None; n],
                given: Vec::new(),
            }),
            plan,
            off,
            members,
        }
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---- while running (no lock)

    /// The body on stroke `i` is at step `k` of `len`.
    pub(crate) fn moved(&self, i: usize, k: i32, len: i32) {
        let s = &self.plan.strokes[i];
        let d = i32::from(s.dir);
        let was = self.pos[i].load(Relaxed);
        if was == NOT_STARTED || (was - s.from) * d < k.min(len - 1) {
            self.pos[i].store(s.from + k * d, Relaxed);
        }
    }
    /// A body is at the start of stroke `i` after `ticks`.
    pub(crate) fn came(&self, i: usize, ticks: u64) {
        add(&self.stats.between_ticks, ticks);
        self.way[i].store(ticks, Relaxed);
    }
    /// The ticks of [`Board::came`], once.
    pub(crate) fn way(&self, i: usize) -> u64 {
        self.way[i].swap(0, Relaxed)
    }
    /// Where the body of stroke `i` is (blueprint, along the axis); None: it has not started.
    pub fn at(&self, i: usize) -> Option<i32> {
        Some(self.pos[i].load(Relaxed)).filter(|p| *p != NOT_STARTED)
    }
    /// The farthest step the body of stroke `i` may go to now (None: no limit): `gap` cells behind the bodies in front of it.
    pub(crate) fn limit(&self, i: usize) -> Option<i32> {
        let s = &self.plan.strokes[i];
        let d = i32::from(s.dir);
        self.after[i]
            .iter()
            .filter(|(o, _)| !self.done[*o].load(SeqCst))
            .filter(|&&(o, _gap)| self.plan.strokes[o].dir == s.dir)
            .map(|&(o, gap)| {
                self.at(o)
                    .map_or(-1, |p| (p - s.from) * d - i32::from(gap.unwrap_or(0)))
            })
            .min()
    }
    /// May stroke `i` be run a second time for the cells it missed? Once.
    pub(crate) fn again(&self, i: usize) -> bool {
        !self.redone[i].swap(true, SeqCst)
    }
    /// Does a lane run over this cell?
    pub(crate) fn is_floor(&self, c: [i32; 3]) -> bool {
        self.floors.contains(&c)
    }
    /// Is another body on the lane of stroke `i`?
    pub(crate) fn lane_shared(&self, i: usize) -> bool {
        self.beside[i].load(SeqCst) > 0
    }

    // ---- handing out

    /// May stroke `i` start at `from` now?
    fn ready(&self, h: &Inner, i: usize) -> bool {
        let s = &self.plan.strokes[i];
        // this one was given back behind a body in front that has not moved since: whoever took it would stand there again, perhaps on the very
        // lane that the stroke in front needs for its second run
        let stood = h.behind[i].is_some_and(|l| self.limit(i) == Some(l));
        let rules = self.after[i].iter().all(|&(o, gap)| {
            if h.hold[o] == Hold::Done {
                return true;
            }
            let other = &self.plan.strokes[o];
            match (gap, self.at(o)) {
                (Some(g), Some(p)) if other.axis == s.axis => {
                    // nobody runs the one in front: it does not come on, and whoever is at the gap behind it stands there until he gives up
                    // (nor does it while the bot that has it is still on its way to the place where the last one stopped)
                    let idle = stood || !matches!(h.hold[o], Hold::Taken(_)) || p == h.from[o];
                    (p - h.from[i]) * i32::from(other.dir)
                        >= i32::from(g) + if idle { WORTH } else { 0 }
                }
                _ => false,
            }
        });
        // two bodies on one lane: only one behind the other with a gap between them
        let behind = |a: usize, b: usize| self.after[a].iter().any(|r| r.0 == b && r.1.is_some());
        rules
            && (0..h.hold.len()).all(|o| {
                let t = &self.plan.strokes[o];
                !matches!(h.hold[o], Hold::Taken(_))
                    || !same_lane(s, t)
                    || (s.dir == t.dir && behind(i, o))
            })
    }

    /// The next stroke for `name`, whose body is at `pos` (blueprint): of the free ones the lowest level, then the bundle it is in, then the
    /// nearest start (one that runs on in the last direction counts as farther: the next lane is run back).
    pub fn take(&self, name: &str, pos: [f64; 3]) -> Take {
        let mut h = self.lock();
        if let Some(i) = h
            .hold
            .iter()
            .position(|x| matches!(x, Hold::Taken(n) if n == name))
        {
            return Take::Run { i, from: h.from[i] };
        }
        let last = h.last.get(name).copied();
        type Key = (bool, bool, u8, u16, bool, f64, u32);
        let mut best: Option<(Key, usize)> = None;
        let waits = self.gone_below(&h);
        for (i, s) in self.plan.strokes.iter().enumerate() {
            if h.hold[i] != Hold::Open || h.parked[i] || !self.ready(&h, i) {
                continue;
            }
            let (a, c) = match s.axis {
                super::types::Axis::X => (pos[0], pos[2]),
                super::types::Axis::Z => (pos[2], pos[0]),
            };
            let d = (a - f64::from(h.from[i]) - 0.5).abs()
                + (c - f64::from(s.feet[1]) - 0.5).abs()
                + (pos[1] - f64::from(s.feet[0])).abs()
                + if last.is_some_and(|l| l.1 == s.dir) {
                    SAME_DIR
                } else {
                    0.0
                };
            // begun ones first: others wait behind them; then what its pack is for, and last what another bot carries the items of
            let key = (
                waits[i],
                h.from[i] == s.from,
                match h.kits.iter().find(|k| k.1.contains(&i)) {
                    _ if h.kits.get(name).is_some_and(|k| k.contains(&i)) => 0,
                    None => 1,
                    Some(_) => 2,
                },
                s.level,
                last.is_some_and(|l| l.0 != s.bundle),
                d,
                s.id,
            );
            if best.as_ref().is_none_or(|b| key < b.0) {
                best = Some((key, i));
            }
        }
        if let Some((_, i)) = best {
            h.hold[i] = Hold::Taken(name.to_string());
            let s = &self.plan.strokes[i];
            h.last.insert(name.to_string(), (s.bundle, s.dir));
            self.count_lanes(&h);
            return Take::Run { i, from: h.from[i] };
        }
        if h.hold.iter().all(|x| *x == Hold::Done) {
            Take::Done
        } else if h.hold.iter().any(|x| matches!(x, Hold::Taken(_))) || h.parked.contains(&true) {
            Take::Wait
        } else {
            Take::Stuck
        }
    }

    /// Per stroke: does it stand, directly or not, on one that was given up?
    fn gone_below(&self, h: &Inner) -> Vec<bool> {
        let mut v = vec![false; h.gone.len()];
        if !h.gone.contains(&true) {
            return v;
        }
        loop {
            let mut more = false;
            for i in 0..v.len() {
                if !v[i] && self.after[i].iter().any(|&(o, _)| h.gone[o] || v[o]) {
                    v[i] = true;
                    more = true;
                }
            }
            if !more {
                return v;
            }
        }
    }

    fn count_lanes(&self, h: &Inner) {
        let on = |i: usize| matches!(h.hold[i], Hold::Taken(_));
        for (i, s) in self.plan.strokes.iter().enumerate() {
            let n = if on(i) {
                (0..h.hold.len())
                    .filter(|&o| o != i && on(o) && same_lane(s, &self.plan.strokes[o]))
                    .count()
            } else {
                0
            };
            self.beside[i].store(n as u32, SeqCst);
            self.taken[i].store(on(i), SeqCst);
        }
    }

    /// The run of stroke `i` ended: done (what is left goes to the rest), or given back from where the body was. A stroke that fails
    /// [`TRIES`] times at the same place is closed with its open cells in the rest.
    pub fn ended(&self, i: usize, r: &Ran) {
        let mut h = self.lock();
        if h.hold[i] == Hold::Done {
            return;
        }
        let failed = match &r.stop {
            Stop::Done => None,
            Stop::Blocked(w) | Stop::NoWay(w) | Stop::Plan(w) => Some(w.clone()),
            Stop::Fell => Some("fell".into()),
            // it got on and wants its next items: the same bot goes on, nobody else is on the lane
            Stop::Missing(_) if r.at != h.from[i] && matches!(h.hold[i], Hold::Taken(_)) => {
                h.from[i] = r.at;
                return;
            }
            // not the stroke's fault: the next run goes on from there
            Stop::Missing(_) | Stop::Food | Stop::Shared | Stop::Died | Stop::Cancelled => {
                let s = &self.plan.strokes[i];
                let step = (r.at - s.from) * i32::from(s.dir);
                h.behind[i] = self
                    .limit(i)
                    .filter(|l| r.stop == Stop::Cancelled && step >= *l);
                h.hold[i] = Hold::Open;
                h.from[i] = r.at;
                self.count_lanes(&h);
                return;
            }
        };
        if let Some(why) = failed {
            h.fails[i] = if r.at == h.from[i] { h.fails[i] + 1 } else { 1 };
            h.from[i] = r.at;
            if h.fails[i] < TRIES {
                h.hold[i] = Hold::Open;
                self.count_lanes(&h);
                return;
            }
            let left = self.open_cells(i, r);
            h.gone[i] = true;
            let class = match &r.stop {
                Stop::NoWay(_) => "noWay",
                Stop::Plan(_) => "plan",
                Stop::Fell => "fell",
                _ => "blocked",
            };
            h.given
                .push(Given::new(self.plan.strokes[i].id, class, &why, &left));
            h.rest
                .extend(left.into_iter().map(|(c, w)| (c, format!("{why}: {w}"))));
        } else {
            h.rest.extend(r.left.iter().cloned());
        }
        h.hold[i] = Hold::Done;
        self.done[i].store(true, SeqCst);
        add(&self.stats.strokes, 1);
        self.count_lanes(&h);
    }

    /// The cells a failed run leaves: its own list, or (it never got to run) every cell of the stroke.
    fn open_cells(&self, i: usize, r: &Ran) -> Vec<([i32; 3], String)> {
        if !r.left.is_empty() {
            return r.left.clone();
        }
        let s = &self.plan.strokes[i];
        let mut out = Vec::new();
        for p in s.from.min(s.to)..=s.from.max(s.to) {
            for k in &s.clicks {
                if p.rem_euclid(i32::from(s.period.max(1))) == i32::from(k.phase) {
                    let c = match s.axis {
                        super::types::Axis::X => [p, k.y, k.c],
                        super::types::Axis::Z => [k.c, k.y, p],
                    };
                    out.push((c, "not run".to_string()));
                }
            }
        }
        out
    }

    /// A bot leaves the crew: its stroke is free again, from where its body was.
    pub fn leave(&self, name: &str) {
        let mut h = self.lock();
        for i in 0..h.hold.len() {
            if matches!(&h.hold[i], Hold::Taken(n) if n == name) {
                h.hold[i] = Hold::Open;
                if let Some(p) = self.at(i) {
                    h.from[i] = p;
                }
            }
        }
        h.last.remove(name);
        h.kits.remove(name);
        self.count_lanes(&h);
    }

    // ---- for the build job (drive.rs)

    /// The last trip of `name` was for these strokes (none: it has put everything away).
    pub fn fetched(&self, name: &str, strokes: Vec<usize>) {
        self.lock().kits.insert(name.to_string(), strokes);
    }
    /// The free strokes and what keeps them, for the log: ids of the strokes each waits for, `parked`, or `ready`.
    pub fn waiting(&self) -> String {
        let h = self.lock();
        let id = |i: usize| self.plan.strokes[i].id;
        let mut out: Vec<String> = Vec::new();
        for i in (0..h.hold.len()).filter(|&i| h.hold[i] == Hold::Open) {
            let on: Vec<String> = self.after[i]
                .iter()
                .filter(|r| h.hold[r.0] != Hold::Done)
                .map(|r| id(r.0).to_string())
                .collect();
            let why = if h.parked[i] {
                "parked".into()
            } else if self.ready(&h, i) {
                "ready".into()
            } else if on.is_empty() {
                "its lane is taken".into()
            } else {
                format!("after {}", on.join("+"))
            };
            out.push(format!("{}: {why}", id(i)));
        }
        let n = out.len();
        out.truncate(12);
        format!("{n} free strokes ({})", out.join(", "))
    }
    /// Stroke `i` is not handed out (`on`), or is again.
    pub fn park(&self, i: usize, on: bool) {
        self.lock().parked[i] = on;
    }
    pub fn is_parked(&self, i: usize) -> bool {
        self.lock().parked[i]
    }
    /// Has `name` a stroke (one it goes on with after a trip)?
    pub fn holds(&self, name: &str) -> bool {
        let h = self.lock();
        h.hold
            .iter()
            .any(|x| matches!(x, Hold::Taken(n) if n == name))
    }
    /// Is stroke `i` handed out to a bot? No lock.
    pub fn is_taken(&self, i: usize) -> bool {
        self.taken[i].load(SeqCst)
    }
    /// Was stroke `i` begun (its next position is not its first)?
    pub fn begun(&self, i: usize) -> bool {
        self.lock().from[i] != self.plan.strokes[i].from
    }
    /// Is stroke `i` finished (or given up)? No lock.
    pub fn is_done(&self, i: usize) -> bool {
        self.done[i].load(SeqCst)
    }
    /// The strokes not finished, in the plan's order.
    pub fn unfinished(&self) -> Vec<usize> {
        (0..self.done.len()).filter(|&i| !self.is_done(i)).collect()
    }
    /// The strokes nobody runs and that are not finished, in the plan's order.
    pub fn open(&self) -> Vec<usize> {
        let h = self.lock();
        (0..h.hold.len())
            .filter(|&i| h.hold[i] == Hold::Open)
            .collect()
    }
    /// Stroke `i` is closed without being run to its end: its cells go to the rest.
    pub fn give_up(&self, i: usize, why: &str) {
        let mut h = self.lock();
        if h.hold[i] == Hold::Done {
            return;
        }
        let r = Ran {
            stop: Stop::Cancelled,
            at: h.from[i],
            left: Vec::new(),
        };
        let left = self.open_cells(i, &r);
        let class = if why.starts_with(NO_WAY) {
            "noWay"
        } else if why.starts_with("no ") && why.split(' ').count() == 2 {
            "noItem"
        } else {
            "closed"
        };
        h.given
            .push(Given::new(self.plan.strokes[i].id, class, why, &left));
        h.rest
            .extend(left.into_iter().map(|(c, _)| (c, why.to_string())));
        h.hold[i] = Hold::Done;
        self.done[i].store(true, SeqCst);
        self.count_lanes(&h);
    }
    /// The strokes given up so far, without the first `n`.
    pub fn given(&self, n: usize) -> Vec<Given> {
        self.lock().given.iter().skip(n).cloned().collect()
    }
    /// What a restart needs: the finished strokes' ids, and (id, position) of those begun.
    pub fn progress(&self) -> (Vec<u32>, Vec<(u32, i32)>) {
        let h = self.lock();
        let (mut done, mut at) = (Vec::new(), Vec::new());
        for (i, s) in self.plan.strokes.iter().enumerate() {
            match &h.hold[i] {
                Hold::Done => done.push(s.id),
                Hold::Taken(_) => at.extend(self.at(i).map(|p| (s.id, p))),
                Hold::Open if h.from[i] != s.from => at.push((s.id, h.from[i])),
                Hold::Open => {}
            }
        }
        (done, at)
    }
    /// [`Board::progress`] of an earlier board of the same plan; unknown strokes and positions outside a stroke are left out.
    pub fn restore(&self, done: &[u32], at: &[(u32, i32)]) {
        let mut h = self.lock();
        for (i, s) in self.plan.strokes.iter().enumerate() {
            if done.contains(&s.id) {
                h.hold[i] = Hold::Done;
                self.done[i].store(true, SeqCst);
            } else if let Some((_, p)) = at.iter().find(|a| a.0 == s.id) {
                if (s.from.min(s.to)..=s.from.max(s.to)).contains(p) {
                    h.from[i] = *p;
                }
            }
        }
    }

    /// The cells given up so far, with the reason (blueprint coordinates); the plan's own `rest` is not in it.
    pub fn rest(&self) -> Vec<([i32; 3], String)> {
        self.lock().rest.clone()
    }
}

/// One bot of the crew: strokes from the board until none is left. Returns how it ended: "finished", "cancelled", "died", "food",
/// "missing <item>" (its stroke is free again, from where it stopped: the caller fetches items and calls again) or "stuck".
pub async fn run<H: MoverHooks>(
    board: &Arc<Board>,
    name: &str,
    mv: &mut Mover<H>,
    cancel: &Cancel,
) -> String {
    let end = loop {
        if cancel.is_set() {
            break "cancelled".to_string();
        }
        let pos = {
            let p = mv.io.bot().act.body.entity.pos;
            [
                p[0] - f64::from(board.off[0]),
                p[1] - f64::from(board.off[1]),
                p[2] - f64::from(board.off[2]),
            ]
        };
        match board.take(name, pos) {
            Take::Done => break "finished".into(),
            Take::Stuck => break "stuck".into(),
            Take::Wait => {
                let after = mv.io.sig().ticks;
                NextTick {
                    io: mv.io.clone(),
                    after,
                }
                .await;
                add(&board.stats.wait_ticks, 1);
            }
            Take::Run { i, from } => {
                let r = run_stroke(mv, board, i, from, cancel).await;
                board.ended(i, &r);
                match r.stop {
                    Stop::Missing(m) => break format!("missing {m}"),
                    // it stopped on the way: the next run begins with a meal; at the start there was nothing to eat
                    Stop::Food if r.at == from => break "food".into(),
                    Stop::Died => break "died".into(),
                    _ => {}
                }
            }
        }
    };
    board.leave(name);
    end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::sweep::text;

    /// strokes as (id, bundle, level, dir, from, to, c, after lines)
    #[allow(clippy::type_complexity)]
    fn board(v: &[(u32, u32, u16, i8, i32, i32, i32, &[&str])]) -> Board {
        let mut t = String::from("AIPSWEEP 1\nsize 64 4 9\nbots 2\ntemp dirt\n");
        for (id, b, l, d, from, to, c, after) in v {
            t += &format!(
                "stroke {id} {b} {l} X {d} {from} {to} 1 {c} 1 1 built 0 0 0 {}\n",
                after.len()
            );
            for a in *after {
                t += &format!("after {a}\n");
            }
        }
        t += "end\n";
        Board::new(text::read(&t).expect("plan"), [0; 3], vec![])
    }
    fn ran(stop: Stop, at: i32) -> Ran {
        Ran {
            stop,
            at,
            left: vec![],
        }
    }
    fn got(t: Take) -> (usize, i32) {
        match t {
            Take::Run { i, from } => (i, from),
            t => panic!("{t:?}"),
        }
    }
    const AT0: [f64; 3] = [0.5, 1.0, 1.5];

    #[test]
    fn gap_and_finished_rules() {
        let b = board(&[
            (10, 0, 0, 1, 0, 63, 1, &[]),
            (11, 0, 1, 1, 0, 63, 1, &["10 8"]),
            (12, 0, 2, -1, 63, 0, 4, &["10 -"]),
        ]);
        assert_eq!(got(b.take("a", AT0)), (0, 0));
        assert_eq!(b.take("b", AT0), Take::Wait);
        b.moved(0, 7, 64);
        assert_eq!(b.take("b", AT0), Take::Wait);
        b.moved(0, 8, 64);
        assert_eq!(got(b.take("b", AT0)), (1, 0));
        assert_eq!(b.limit(1), Some(0));
        b.moved(0, 20, 64);
        // a body never goes back for the others
        b.moved(0, 3, 64);
        assert_eq!(b.limit(1), Some(12));
        assert!(b.lane_shared(0) && b.lane_shared(1));
        assert_eq!(b.take("c", AT0), Take::Wait);
        b.ended(0, &ran(Stop::Done, 63));
        assert_eq!(b.limit(1), None);
        assert!(!b.lane_shared(1));
        assert_eq!(got(b.take("c", AT0)), (2, 63));
    }

    #[test]
    fn never_towards_each_other_on_one_lane() {
        let b = board(&[
            (1, 0, 0, 1, 0, 63, 1, &[]),
            (2, 0, 0, -1, 63, 0, 1, &[]),
            (3, 0, 0, -1, 63, 0, 2, &[]),
        ]);
        assert_eq!(got(b.take("a", AT0)), (0, 0));
        // stroke 2 starts at the same distance as stroke 3 for this body, but its lane is taken
        assert_eq!(got(b.take("b", [63.5, 1.0, 1.5])), (2, 63));
        assert_eq!(b.take("c", AT0), Take::Wait);
    }

    #[test]
    fn runs_back_along_the_next_lane_in_its_bundle() {
        let b = board(&[
            (1, 0, 0, 1, 0, 63, 1, &[]),
            (2, 0, 0, 1, 60, 63, 2, &[]),
            (3, 1, 0, -1, 63, 0, 1, &[]),
            (4, 0, 0, -1, 63, 0, 3, &[]),
            (5, 0, 1, -1, 63, 0, 1, &[]),
        ]);
        assert_eq!(got(b.take("a", AT0)).0, 0);
        b.ended(0, &ran(Stop::Done, 63));
        assert_eq!(got(b.take("a", [63.5, 1.0, 1.5])).0, 3);
    }

    #[test]
    fn a_stroke_comes_back_from_where_its_bot_left() {
        let b = board(&[(1, 0, 0, 1, 0, 63, 1, &[])]);
        assert_eq!(got(b.take("a", AT0)), (0, 0));
        b.moved(0, 30, 64);
        b.leave("a");
        assert_eq!(got(b.take("b", AT0)), (0, 30));
        b.ended(0, &ran(Stop::Missing("stone".into()), 41));
        assert_eq!(got(b.take("b", AT0)), (0, 41));
        // three failures at one place close it
        for k in 0..3 {
            assert_eq!(b.rest().len(), 0, "{k}");
            b.ended(0, &ran(Stop::Blocked("Wall".into()), 41));
            let t = b.take("b", AT0);
            assert_eq!(t == Take::Done, k == 2, "{t:?}");
        }
        assert_eq!(b.stats.strokes.load(Relaxed), 1);
    }

    /// The crew's standstill of 2026-12-16: stroke 10 stood 20 s behind stroke 9, which nobody could get back to, gave up and was handed out again,
    /// for the rest of the run.
    #[test]
    fn nobody_waits_behind_a_stroke_that_nobody_runs() {
        let b = board(&[
            (9, 0, 0, 1, 0, 63, 1, &[]),
            (10, 0, 1, 1, 0, 63, 1, &["9 6"]),
            (11, 1, 2, 1, 0, 63, 5, &[]),
        ]);
        assert_eq!(got(b.take("a", AT0)), (0, 0));
        b.moved(0, 33, 64);
        b.ended(0, &ran(Stop::Missing("hopper".into()), 33));
        b.leave("a");
        b.park(0, true);
        // 27 cells are free behind it: worth a run
        assert_eq!(got(b.take("b", AT0)), (1, 0));
        b.ended(1, &ran(Stop::Cancelled, 27));
        // at the gap: something else instead
        assert_eq!(got(b.take("b", AT0)), (2, 0));
        b.ended(2, &ran(Stop::Done, 63));
        b.park(0, false);
        assert_eq!(got(b.take("a", AT0)), (0, 33));
        // "a" has it but is still on its way to cell 33: the one at the gap would only stand there
        assert_eq!(b.take("b", AT0), Take::Wait);
        b.moved(0, 34, 64);
        assert_eq!(got(b.take("b", AT0)), (1, 27));
    }

    #[test]
    fn a_bot_goes_on_with_what_it_has_fetched() {
        let b = board(&[
            (1, 0, 0, 1, 0, 63, 1, &[]),
            (2, 0, 0, 1, 0, 63, 3, &[]),
            (3, 0, 0, 1, 0, 63, 5, &[]),
        ]);
        b.fetched("a", vec![1]);
        assert_eq!(got(b.take("b", AT0)).0, 0);
        assert_eq!(got(b.take("a", AT0)).0, 1);
    }

    #[test]
    fn the_longest_time_without_a_new_cell() {
        let s = Stats::default();
        s.clicked(1000.0);
        add(&s.placed, 5);
        assert_eq!(s.flow(2000.0).longest, 0.0);
        add(&s.other, 1);
        s.clicked(50000.0);
        // clicks that bring nothing are no progress
        s.clicked(90000.0);
        assert_eq!(s.flow(120000.0).longest, 70000.0);
        add(&s.placed, 1);
        assert_eq!(s.flow(121000.0).ended, (50000.0, 121000.0));
        // the next cells do not hide it from who looks later
        add(&s.placed, 1);
        assert_eq!(s.flow(125000.0).ended, (50000.0, 121000.0));
    }

    /// Stroke 64 of the real run (TASK-20261216-101): it stood 30 times behind stroke 24, whose second run needed the lane it stood on.
    #[test]
    fn a_held_up_stroke_comes_back_when_the_one_in_front_has_moved() {
        let b = board(&[
            (24, 0, 0, -1, 63, 0, 1, &[]),
            (64, 0, 0, -1, 63, 0, 1, &["24 6"]),
        ]);
        assert_eq!(got(b.take("a", AT0)), (0, 63));
        b.moved(0, 63, 64);
        // the other one has come up behind the end of the first, whose body stands there
        {
            let mut h = b.lock();
            h.from[1] = 6;
        }
        assert_eq!(got(b.take("b", AT0)), (1, 6));
        b.ended(1, &ran(Stop::Cancelled, 6));
        assert_eq!(b.take("b", AT0), Take::Wait);
        // the first stroke is to be run again from its start: that comes first, and nobody stands in its lane meanwhile
        b.ended(0, &ran(Stop::Shared, 63));
        assert_eq!(got(b.take("b", AT0)), (0, 63));
        assert_eq!(b.take("a", AT0), Take::Wait);
        b.ended(0, &ran(Stop::Done, 0));
        assert_eq!(got(b.take("a", AT0)), (1, 6));
    }

    #[test]
    fn what_is_given_up_is_listed_with_its_reason() {
        let b = board(&[
            (1, 0, 0, 1, 0, 9, 1, &[]),
            (2, 0, 0, 1, 0, 9, 2, &[]),
            (3, 0, 0, 1, 0, 9, 3, &[]),
            (4, 0, 0, 1, 0, 9, 4, &[]),
        ]);
        b.give_up(0, &format!("{NO_WAY}no plan"));
        b.give_up(1, "no stone");
        b.give_up(2, "no stroke is left");
        for _ in 0..TRIES {
            b.take("a", AT0);
            b.ended(3, &ran(Stop::Fell, 0));
        }
        let v = b.given(0);
        let v: Vec<_> = v.iter().map(|g| (g.stroke, g.class)).collect();
        assert_eq!(v, [(1, "noWay"), (2, "noItem"), (3, "closed"), (4, "fell")]);
        assert_eq!(b.given(3).len(), 1);
    }

    #[test]
    fn rules_that_can_never_hold() {
        let b = board(&[
            (1, 0, 0, 1, 0, 9, 1, &["2 -"]),
            (2, 0, 0, 1, 0, 9, 2, &["1 -"]),
        ]);
        assert_eq!(b.take("a", AT0), Take::Stuck);
    }
}
