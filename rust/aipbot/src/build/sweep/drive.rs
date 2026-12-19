//! The sweep builder inside a build job (the default; BUILD_SWEEP=0 = the old builder alone): the plan made once off the game loop, the strokes run by the whole crew, the cells
//! outside them left to the ordinary builder. The ordinary drive (`build/drive/run.rs`) calls [`Sweep::turn`] once per round of its loop: a turn
//! runs one stroke (true) or has nothing for this bot (false), and the drive goes on with what [`Hold`] lets it have. With BUILD_SWEEP=0 (or BUILD_PLAN) a
//! crew has no [`Sweep`] and the drive never asks. Overview: docs/proposed/build-order/unit-sweep.md.

use super::crew::{Board, Take, NO_WAY, STALL_MS};
use super::exec::{run_stroke, Ran, Stop};
use super::kit::{self, Body, Boxes, SharedStock, Source, Stock};
use super::types::{Axis, Click, Plan, Stroke};
use super::{analyze, cli, levels, order, scaffold, text, verify};
use crate::build::drive::hooks::DriveHooks;
use crate::build::drive::work::{dbot, pool_names};
use crate::build::drive::{lk, progress_now, stat_add, stat_set, Crew, Dx};
use crate::build::job::ground::strips;
use crate::build::job::{JobBot, PIT_ROUNDS};
use crate::build::ledger::{Cell, Mark, TempLedger};
use crate::build::mover::{block_at, DigTool, GoalCx, GotoOpts, GotoResult, Mover, ViewMemo};
use crate::build::state as S;
use crate::build::supply;
use crate::build::target::Target;
use crate::build::task::{Kind, Stage, Task};
use crate::proto::json::Json;
use crate::work::jobs::blueprint::{Blueprint, BpBlock, PState};
use crate::work::ordmap::{bump, Counts};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

/// The owner of the plan's temporary blocks in the job's ledger (no bot's name: a `*` is not allowed in one).
const OWNER: &str = "*sweep";
/// Cells not loaded keep the strokes back this long after the last look found no work (ms).
const UNKNOWN_MS: f64 = 20000.0;
/// Between two looks whether the site is clear (ms).
const LOOK_MS: f64 = 5000.0;
/// A bot with nothing to run waits this long for a stroke before it turns to the rest (ms).
const WAIT_MS: f64 = 5000.0;
/// A bot whose stroke lacked items or food leaves the strokes for this long (ms).
const AWAY_MS: f64 = 10000.0;
/// A stroke to which no way was found is left alone this long, and goes to the rest after so many tries in so long (ms).
const PARK_MS: f64 = 8000.0;
const WAY_TRIES: u32 = 20;
const WAY_MS: f64 = 240000.0;
/// A bot that found no way to a container leaves them alone this long while there are strokes (ms).
const FILL_MS: f64 = 15000.0;
/// Fetches in a row without an item before the strokes that need it go to the rest.
const SHORTS: u32 = 3;
/// How the runner's reason for a cell begins that holds another block.
const WRONG: &str = "wrong block";
/// Cells behind the body of a run that a click still reaches.
const BEHIND: i32 = 6;
/// A stroke whose items did not come is left alone this long: another one first (ms).
const SHORT_MS: f64 = 15000.0;
/// Items that go in no box ([`kit::unpackable`]) a stroke may need; with more of them it could never be carried whole.
const SINGLES: usize = 8;
/// The temporary blocks carried to climb to a lane, and to come down from it (TASK-102: the walks keep the way down, [`Mover::walk_temps`]).
const CLIMB: i32 = 128;

/// Is the sweep builder chosen? BUILD_PLAN goes before it; BUILD_SWEEP=0 turns it off (TASK-20261219-104: the default, as eval-102 decided).
pub fn selected() -> bool {
    crate::build::line::selected().is_none()
        && !std::env::var("BUILD_SWEEP").is_ok_and(|v| v == "0")
}

// ---- what the strokes keep from the rest of the crew's work -------------------------------------------------------------------------------

const CLEARING: u8 = 0;
const STROKES: u8 = 1;
const OFF: u8 = 2;

/// What the ordinary builder leaves alone while strokes are not finished: their cells, their lanes, the plan's temporary blocks. Read under
/// the job's lock and in the mover's searches; it takes no lock itself. Cells are world cells.
#[derive(Debug)]
pub struct Hold {
    board: Arc<Board>,
    mode: AtomicU8,
    cells: HashMap<Cell, Vec<u32>>,
    /// (along x, y of the feet, cross coordinate) -> the strokes on that lane
    lanes: HashMap<(bool, i32, i32), Vec<u32>>,
    temps: HashSet<Cell>,
    /// plan temporary -> what hangs together with it, and per such group the strokes that stand on it: (stroke, y of the floor)
    group: HashMap<Cell, u32>,
    users: Vec<Vec<(u32, i32)>>,
    temp: String,
    /// bots on the way to the start of their stroke, and what their climbing blocks may stand in ([`Climb`])
    climbs: RwLock<Vec<(String, Climb)>>,
    /// bot -> the stroke it goes on with half way: what is not built of it yet is the only free side of its lane ([`Hold::keeps_from`])
    runs: RwLock<HashMap<String, usize>>,
}

/// Where a bot that has a stroke to run may put the blocks it climbs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Climb {
    /// in lanes nobody runs on
    Lanes,
    /// in cells of strokes nobody runs, too: there is no other way to the start
    Cells,
}

/// The columns a stroke needs clear (blueprint, both corners): its cells and its lane with the run-up.
fn footprint(s: &Stroke) -> [i32; 4] {
    let (a, b) = (s.from.min(s.to) - 1, s.from.max(s.to) + 1);
    let mut r = match s.axis {
        Axis::X => [a, b, s.feet[1], s.feet[1]],
        Axis::Z => [s.feet[1], s.feet[1], a, b],
    };
    for (c, _) in cells_of(s) {
        r = [
            r[0].min(c[0]),
            r[1].max(c[0]),
            r[2].min(c[2]),
            r[3].max(c[2]),
        ];
    }
    r
}

/// The unfinished strokes that reach into a part of the site that is not clear.
fn undug(
    board: &Board,
    g: &crate::build::job::ground::Ground,
) -> std::collections::BTreeSet<usize> {
    let o = board.off;
    let strokes = board.plan.strokes.iter().enumerate();
    strokes
        .filter(|(i, s)| {
            let r = footprint(s);
            !board.is_done(*i) && !g.open_box([r[0] + o[0], r[1] + o[0], r[2] + o[2], r[3] + o[2]])
        })
        .map(|(i, _)| i)
        .collect()
}

/// Which way to cut the site so that more strokes (by their cells) lie in one part.
fn cut_across_x(board: &Board, (x, z): ((i32, i32), (i32, i32))) -> bool {
    let o = board.off;
    let whole = |across: bool| -> usize {
        let parts = strips(x, z, across);
        let strokes = board.plan.strokes.iter();
        strokes
            .filter(|s| {
                let r = footprint(s);
                let (a, b) = if across {
                    (r[0] + o[0], r[1] + o[0])
                } else {
                    (r[2] + o[2], r[3] + o[2])
                };
                let of = |v: i32| {
                    parts.iter().position(|p| {
                        let (lo, hi) = if across { (p.x0, p.x1) } else { (p.z0, p.z1) };
                        (lo..=hi).contains(&v)
                    })
                };
                of(a) == of(b)
            })
            .map(|s| cells_of(s).count())
            .sum()
    };
    let (ax, az) = (whole(true), whole(false));
    ax > az || ax == az && x.1 - x.0 >= z.1 - z.0
}

/// (after a restart) The columns where strokes have been run or begun.
fn begun_columns(board: &Board) -> Vec<(i32, i32)> {
    let o = board.off;
    let mut v = Vec::new();
    for (i, s) in board.plan.strokes.iter().enumerate() {
        if board.is_done(i) || board.begun(i) {
            v.extend(cells_of(s).map(|(c, _)| (c[0] + o[0], c[2] + o[2])));
        }
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// A stroke's clicked cells (blueprint).
fn cells_of(s: &Stroke) -> impl Iterator<Item = ([i32; 3], &Click)> {
    let per = i32::from(s.period.max(1));
    (s.from.min(s.to)..=s.from.max(s.to)).flat_map(move |p| {
        s.clicks
            .iter()
            .filter(move |k| p.rem_euclid(per) == i32::from(k.phase))
            .map(move |k| match s.axis {
                Axis::X => ([p, k.y, k.c], k),
                Axis::Z => ([k.c, k.y, p], k),
            })
    })
}

impl Hold {
    fn new(board: Arc<Board>) -> Hold {
        let o = board.off;
        let w = |c: [i32; 3]| (c[0] + o[0], c[1] + o[1], c[2] + o[2]);
        let mut cells: HashMap<Cell, Vec<u32>> = HashMap::new();
        let mut lanes: HashMap<(bool, i32, i32), Vec<u32>> = HashMap::new();
        for (i, s) in board.plan.strokes.iter().enumerate() {
            for (c, _) in cells_of(s) {
                let v = cells.entry(w(c)).or_default();
                if v.last() != Some(&(i as u32)) {
                    v.push(i as u32);
                }
            }
            let x = s.axis == Axis::X;
            lanes
                .entry((x, s.feet[0] + o[1], s.feet[1] + if x { o[2] } else { o[0] }))
                .or_default()
                .push(i as u32);
        }
        let temps: HashSet<Cell> = board.plan.temps.iter().map(|c| w(*c)).collect();
        let group = groups(&temps);
        let mut users = vec![Vec::new(); group.values().max().map_or(0, |n| *n as usize + 1)];
        for (i, s) in board.plan.strokes.iter().enumerate() {
            let mut seen = HashSet::new();
            for p in s.from.min(s.to) - 1..=s.from.max(s.to) + 1 {
                let y = s.feet[0] - 1;
                let c = match s.axis {
                    Axis::X => [p, y, s.feet[1]],
                    Axis::Z => [s.feet[1], y, p],
                };
                if let Some(&g) = group.get(&w(c)) {
                    if seen.insert(g) {
                        users[g as usize].push((i as u32, y + o[1]));
                    }
                }
            }
        }
        Hold {
            temps,
            group,
            users,
            temp: S::bare(&board.plan.temp_block).to_string(),
            mode: AtomicU8::new(CLEARING),
            climbs: RwLock::default(),
            runs: RwLock::default(),
            board,
            cells,
            lanes,
        }
    }
    /// Are there strokes left to run?
    pub fn on(&self) -> bool {
        self.mode.load(SeqCst) != OFF
    }
    fn open_cell(&self, c: Cell) -> bool {
        self.cells
            .get(&c)
            .is_some_and(|v| v.iter().any(|&i| !self.board.is_done(i as usize)))
    }
    /// Is the cell on the lane of an unfinished stroke, `lo`..=`hi` over its feet?
    fn open_lane(&self, c: Cell, lo: i32, hi: i32) -> bool {
        self.lane(c, lo, hi, &|i| !self.board.is_done(i))
    }
    fn lane(&self, c: Cell, lo: i32, hi: i32, is: &dyn Fn(usize) -> bool) -> bool {
        let o = self.board.off;
        (lo..=hi).any(|d| {
            [(true, c.2, c.0 - o[0]), (false, c.0, c.2 - o[2])]
                .iter()
                .any(|&(x, cross, along)| {
                    self.lanes.get(&(x, c.1 - d, cross)).is_some_and(|v| {
                        v.iter().any(|&i| {
                            let s = &self.board.plan.strokes[i as usize];
                            is(i as usize) && (s.from.min(s.to)..=s.from.max(s.to)).contains(&along)
                        })
                    })
                })
        })
    }
    /// No other bot puts a block of its own here: a cell or the lane of an unfinished stroke.
    pub fn keeps(&self, c: Cell) -> bool {
        self.mode.load(SeqCst) == STROKES
            // the plan's access columns are the bots' to set
            && !self.temps.contains(&c)
            && (self.open_cell(c) || self.open_lane(c, -1, 2))
    }
    /// [`Hold::keeps`] for the climbing blocks of one bot: the start of a stroke is often in the middle of lanes and cells of later ones. What
    /// is left there is dug by the bot that runs them ([`Sweep::clear_start`], [`Sweep::free_lane`]). A lane left half way has walls on both
    /// sides and often the stroke's own blocks behind it: the way in and out is what the stroke has not built yet, and nobody else's work
    /// is there (`run_stroke` digs what stands in it before it goes on).
    pub fn keeps_from(&self, bot: &str, c: Cell) -> bool {
        let climb = {
            let v = self.climbs.read().unwrap_or_else(|e| e.into_inner());
            v.iter().find(|e| e.0 == bot).map(|e| e.1)
        };
        let Some(climb) = climb else {
            return self.keeps(c);
        };
        if self.mode.load(SeqCst) != STROKES || self.temps.contains(&c) {
            return false;
        }
        let own = {
            let v = self.runs.read().unwrap_or_else(|e| e.into_inner());
            v.get(bot).copied()
        };
        let cells = self.cells.get(&c).is_some_and(|v| {
            v.iter().any(|&i| {
                !self.board.is_done(i as usize)
                    && own != Some(i as usize)
                    && (climb == Climb::Lanes || self.board.is_taken(i as usize))
            })
        });
        cells || self.lane(c, -1, 2, &|i| own != Some(i) && self.board.is_taken(i))
    }
    /// The bot goes on with stroke `i` half way (None: it has none).
    fn runs(&self, bot: &str, i: Option<usize>) {
        let mut v = self.runs.write().unwrap_or_else(|e| e.into_inner());
        match i {
            Some(i) => v.insert(bot.to_string(), i),
            None => v.remove(bot),
        };
    }
    fn climb(&self, bot: &str, how: Option<Climb>) {
        let mut v = self.climbs.write().unwrap_or_else(|e| e.into_inner());
        v.retain(|e| e.0 != bot);
        v.extend(how.map(|h| (bot.to_string(), h)));
    }
    /// Is it a temporary block of the plan that an unfinished stroke stands on (at its height or over it)?
    pub fn in_use(&self, c: Cell) -> bool {
        self.group.get(&c).is_some_and(|&g| {
            self.users[g as usize]
                .iter()
                .any(|&(i, y)| y >= c.1 && !self.board.is_done(i as usize))
        })
    }
    /// The plan's temporary blocks that no stroke needs any more become the crew's to take away. How many.
    fn give_back(&self, l: &mut TempLedger, at: f64) -> usize {
        let mut n = 0;
        for c in &self.temps {
            if self.in_use(*c) {
                continue;
            }
            if let Some(e) = l
                .map
                .get_mut(c)
                .filter(|e| &*e.by == OWNER && e.orphan.is_none())
            {
                let why = Some(Mark {
                    at,
                    why: Arc::from("the strokes on it are done"),
                });
                e.how = Arc::from("temp");
                e.orphan.clone_from(&why);
                e.released = e.released.take().or(why);
                n += 1;
            }
        }
        n
    }
    /// Is it a temporary block that is not the plan's, or not any more?
    pub fn loose_temp(&self, c: Cell, name: &str) -> bool {
        S::bare(name) == self.temp && !self.in_use(c)
    }
    /// The mover never digs here: a cell of an unfinished stroke (it may be right already, or be about to be), the floor of its lane.
    pub fn no_dig(&self, c: Cell) -> bool {
        self.mode.load(SeqCst) == STROKES && (self.open_cell(c) || self.open_lane(c, -1, -1))
    }
    /// May the job not have this task now? While the site is cleared only clearing is work.
    pub fn refuses(&self, kind: Kind, c: Cell) -> bool {
        match self.mode.load(SeqCst) {
            CLEARING => kind != Kind::Untemp && kind.stage() != Stage::Prepare,
            STROKES => {
                kind != Kind::Untemp
                    && (kind.stage() == Stage::Late
                        || self.temps.contains(&c)
                        || self.open_cell(c)
                        || kind.stage() == Stage::Place && self.open_lane(c, -1, 2))
            }
            _ => false,
        }
    }
    /// A survey's tasks without those the strokes keep. While the site is cleared a wrong block where the build wants another is dug as well.
    pub fn filter(
        &self,
        tasks: Vec<Task>,
        seen: &mut dyn FnMut(Cell) -> Option<String>,
    ) -> Vec<Task> {
        let clearing = self.mode.load(SeqCst) == CLEARING;
        tasks
            .into_iter()
            .filter_map(|tk| {
                let c = (tk.x, tk.y, tk.z);
                if tk.kind == Kind::Clear
                    && self.in_use(c)
                    && seen(c).as_deref() == Some(&self.temp)
                {
                    return None;
                }
                if clearing && tk.kind == Kind::Place && tk.wrong {
                    return Some(Task::at(Kind::Clear, tk.i, [tk.x, tk.y, tk.z]));
                }
                (!self.refuses(tk.kind, c)).then_some(tk)
            })
            .collect()
    }
    /// The world shows `name` in a cell: a temporary block of the plan goes into the ledger as the plan's.
    pub fn seen_temp(&self, l: &mut TempLedger, c: Cell, name: &str) {
        if self.on()
            && self.in_use(c)
            && S::bare(name) == self.temp
            && l.get(c).is_none_or(|e| &*e.by != OWNER)
        {
            l.intend(c, &self.temp, "plan", OWNER);
            l.observe(c, name);
        }
    }
}

/// Cells that hang together face to face -> the number of their group.
fn groups(cells: &HashSet<Cell>) -> HashMap<Cell, u32> {
    let mut out: HashMap<Cell, u32> = HashMap::new();
    let mut all: Vec<Cell> = cells.iter().copied().collect();
    all.sort_unstable();
    let mut n = 0;
    for c in all {
        if out.contains_key(&c) {
            continue;
        }
        let mut q = vec![c];
        out.insert(c, n);
        while let Some((x, y, z)) = q.pop() {
            for d in [
                (x - 1, y, z),
                (x + 1, y, z),
                (x, y - 1, z),
                (x, y + 1, z),
                (x, y, z - 1),
                (x, y, z + 1),
            ] {
                if cells.contains(&d) && !out.contains_key(&d) {
                    out.insert(d, n);
                    q.push(d);
                }
            }
        }
        n += 1;
    }
    out
}

// ---- the plan -----------------------------------------------------------------------------------------------------------------------------

/// The job's target as a blueprint (already turned and mirrored; contents are the ordinary builder's).
pub fn blueprint_of(t: &Target) -> Blueprint {
    Blueprint {
        size: t.size,
        palette: t
            .palette
            .iter()
            .map(|s| PState {
                name: s.name.clone(),
                props: s.props.clone(),
            })
            .collect(),
        blocks: t
            .t
            .iter()
            .enumerate()
            .filter(|(_, s)| **s != 0)
            .map(|(i, s)| {
                let c = t.cell(i);
                BpBlock {
                    x: c[0] - t.bx[0],
                    y: c[1] - t.bx[1],
                    z: c[2] - t.bx[2],
                    s: u32::from(*s),
                    nbt: None,
                }
            })
            .collect(),
        entities: Vec::new(),
        data_version: 0,
        offset: None,
    }
}

/// What is wrong with a stroke, if anything: a clicked cell the target wants otherwise (a temporary block of the plan may stand anywhere the
/// target wants nothing or gets its own block later).
/// A cell that is in the plan's rest as well gets a second click later (repeater delay, comparator mode): only its block counts here.
fn fault(
    t: &Target,
    p: &Plan,
    temps: &HashSet<[i32; 3]>,
    later: &HashSet<[i32; 3]>,
    s: &Stroke,
) -> Option<String> {
    for (c, k) in cells_of(s) {
        let Some(st) = s.states.get(usize::from(k.state)) else {
            return Some(format!("no state {}", k.state));
        };
        if usize::from(k.item) >= s.items.len() {
            return Some(format!("no item {}", k.item));
        }
        if temps.contains(&c) && S::bare(&st.name) == S::bare(&p.temp_block) {
            continue;
        }
        let want = t.at(c[0] + t.bx[0], c[1] + t.bx[1], c[2] + t.bx[2]);
        let same = want.is_some_and(|w| {
            S::bare(&w.name) == S::bare(&st.name)
                && (later.contains(&c)
                    || st
                        .props
                        .iter()
                        .all(|(k, v)| w.prop(k).is_none_or(|x| x == v.as_str())))
        });
        if !same {
            return Some(format!(
                "{},{},{}: {} where the blueprint has {}",
                c[0],
                c[1],
                c[2],
                st.name,
                want.map_or("nothing", |w| &w.name)
            ));
        }
    }
    None
}

/// The plan of a build without its faulty strokes, from a file or the planner, and the lines for the log.
fn make(
    t: &Target,
    bots: usize,
    temp: &str,
    file: Option<PathBuf>,
) -> Result<(Plan, Vec<String>), String> {
    let bp = blueprint_of(t);
    let mut log = Vec::new();
    let given = file.is_some();
    let mut checked = None;
    let mut p = match file {
        Some(f) => {
            let s = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            text::read(&s)?
        }
        None => {
            let mut f = analyze::features(&bp);
            let n = f.bundles.len();
            levels::assign(&bp, &mut f);
            scaffold::mark(&bp, &mut f);
            let g = analyze::Grid::new(&bp);
            let s = cli::summary(&f, g.cells, g.derived, n, 12);
            log.extend(s.lines().map(str::to_string));
            let made = order::planned(&bp, &f, bots, temp)?;
            checked = Some(made.report);
            made.plan
        }
    };
    if p.size != t.size {
        return Err(format!(
            "a plan of {:?} for a build of {:?}",
            p.size, t.size
        ));
    }
    if S::bare(&p.temp_block).is_empty() {
        return Err("no temporary block".into());
    }
    // (the planner has checked its own; a big plan's dry build takes minutes)
    let rep =
        checked.unwrap_or_else(|| verify::check_of(&order::world::World::new(&bp), &p, false));
    log.push(format!("check: {} cells wrong", rep.wrong));
    log.extend(rep.notes.iter().take(40).map(|n| format!("check: {n}")));
    // a check that found faults names its strokes (`stroke <id>`)
    let mut bad: HashMap<u32, String> = HashMap::new();
    if rep.wrong > 0 {
        for n in &rep.notes {
            let mut w = n.split(|c: char| !c.is_ascii_alphanumeric());
            while let Some(x) = w.next() {
                if x == "stroke" {
                    if let Some(id) = w.next().and_then(|v| v.parse().ok()) {
                        bad.entry(id).or_insert_with(|| n.clone());
                    }
                }
            }
        }
    }
    // (a plan given as a file is the caller's own: its findings are in the log)
    if rep.wrong > 0 && bad.is_empty() && !given {
        return Err(format!(
            "the check counts {} wrong cells and names no stroke",
            rep.wrong
        ));
    }
    let temps: HashSet<[i32; 3]> = p.temps.iter().copied().collect();
    let later: HashSet<[i32; 3]> = p.rest.iter().copied().collect();
    let lanes: HashSet<(Axis, i32, i32)> = p
        .strokes
        .iter()
        .map(|s| (s.axis, s.feet[0] - 1, s.feet[1]))
        .collect();
    for s in &mut p.strokes {
        with_taps(t, s);
        pulled_last(t, s, &lanes);
    }
    for s in &p.strokes {
        if let Some(w) = fault(t, &p, &temps, &later, s) {
            bad.insert(s.id, w);
        }
    }
    for s in &p.strokes {
        log.push(match bad.get(&s.id) {
            Some(w) => format!("{} NOT RUN: {w}", cli::describe(s)),
            None => cli::describe(s),
        });
    }
    p.strokes.retain(|s| !bad.contains_key(&s.id));
    for s in &mut p.strokes {
        let (n, cells) = without_singles(s, &lanes);
        if n > 0 {
            log.push(format!(
                "stroke {}: {n} cells go to the rest: one item to a pack slot ({})",
                s.id,
                cells.join(", ")
            ));
        }
    }
    p.strokes.retain(|s| !s.clicks.is_empty());
    for s in &mut p.strokes {
        as_items(s);
    }
    if p.strokes.is_empty() {
        return Err("no stroke to run".into());
    }
    Ok((p, log))
}

/// A stroke's clicks with items that go in no shulker box taken out of it when it has more than [`SINGLES`] of them: such a stroke waited for 80
/// boxes in 36 slots, and all that stands on it waited with it. Not those the lanes run on. How many cells, and the items.
fn without_singles(s: &mut Stroke, lanes: &HashSet<(Axis, i32, i32)>) -> (usize, Vec<String>) {
    let single = |k: &Click| {
        s.items
            .get(usize::from(k.item))
            .is_some_and(|i| kit::unpackable(i))
            && !lanes.contains(&(s.axis, k.y, k.c))
    };
    let (out, keep): (Vec<Click>, Vec<Click>) = s.clicks.iter().cloned().partition(single);
    let of = Stroke {
        clicks: out,
        ..s.clone()
    };
    let n = cells_of(&of).count();
    if n <= SINGLES {
        return (0, Vec::new());
    }
    let items = exact(&of).into_iter().map(|e| e.0).collect();
    s.clicks = keep;
    (n, items)
}

/// A repeater's delay is set by uses of the standing block: where all the cells of a click want the same one, the stroke sets it as it passes
/// (`exec::Run::uses_left`), else it is left to the rest.
fn with_taps(t: &Target, s: &mut Stroke) {
    let all = s.clone();
    for (n, k) in s.clicks.iter_mut().enumerate() {
        let Some(st) = s.states.get(usize::from(k.state)) else {
            continue;
        };
        if !st.name.ends_with("repeater") {
            continue;
        }
        let one = Stroke {
            clicks: vec![all.clicks[n].clone()],
            ..all.clone()
        };
        let mut d: Vec<Option<String>> = cells_of(&one)
            .map(|(c, _)| {
                t.at(c[0] + t.bx[0], c[1] + t.bx[1], c[2] + t.bx[2])
                    .and_then(|w| w.prop("delay").map(str::to_string))
            })
            .collect();
        d.dedup();
        if let [Some(d)] = &d[..] {
            let mut st = st.clone();
            if let Some(p) = st.props.iter_mut().find(|(k, _)| k == "delay") {
                p.1.clone_from(d);
            }
            let i = s.states.iter().position(|x| *x == st).unwrap_or_else(|| {
                s.states.push(st);
                s.states.len() - 1
            });
            k.state = i as u16;
        }
    }
}

/// A block with one cell of air between it and the face of a sticky piston is pulled away when that piston fires once, and what the stroke
/// places beside it fires it (an observer's pulse: 4 ticks). Such a block comes some cells behind the body, when the slice is quiet again.
fn pulled_last(t: &Target, s: &mut Stroke, lanes: &HashSet<(Axis, i32, i32)>) {
    const BEHIND: i16 = -2;
    let all = s.clone();
    for (n, k) in s.clicks.iter_mut().enumerate() {
        // the floor of a lane (`lanes`: axis, y, c) must lie before the body comes
        if lanes.contains(&(all.axis, k.y, k.c)) {
            continue;
        }
        let one = Stroke {
            clicks: vec![all.clicks[n].clone()],
            ..all.clone()
        };
        let pulled = cells_of(&one).any(|(c, _)| {
            ["up", "down", "north", "south", "west", "east"]
                .iter()
                .any(|f| {
                    let d = crate::build::mover::sight::vec_of(f);
                    let at = |n: i32| {
                        let v = [0, 1, 2].map(|a| c[a] + t.bx[a] - n * d[a]);
                        t.at(v[0], v[1], v[2])
                    };
                    at(1).is_none_or(|w| S::is_air(S::bare(&w.name)))
                        && at(2).is_some_and(|w| {
                            S::bare(&w.name) == "sticky_piston" && w.prop("facing") == Some(f)
                        })
                })
        });
        if pulled {
            k.lead = k.lead.min(BEHIND);
        }
    }
}

/// The planner names blocks, the pack holds items (redstone_wire is placed with redstone): the stroke's slots by item, each once.
fn as_items(s: &mut Stroke) {
    let mut items: Vec<String> = Vec::new();
    let slot: Vec<u8> = s
        .items
        .iter()
        .map(|b| {
            let it = S::item_of(b, &[]).unwrap_or_else(|| b.clone());
            let i = items.iter().position(|x| *x == it).unwrap_or_else(|| {
                items.push(it);
                items.len() - 1
            });
            i as u8
        })
        .collect();
    for k in &mut s.clicks {
        if let Some(i) = slot.get(usize::from(k.item)) {
            k.item = *i;
        }
    }
    s.items = items;
}

/// The name of a plan at a place (FNV-1a of its text): a saved progress counts only for the same one.
fn name_of(p: &Plan, off: [i32; 3]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in format!("{off:?}{}", text::write(p)).bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

// ---- the crew's sweep ---------------------------------------------------------------------------------------------------------------------

/// Makes a bot's source of items when it is not the supply (the given kit).
pub type KitFn = Arc<dyn Fn() -> Box<dyn Source> + Send + Sync>;

struct Setup {
    bots: usize,
    kit: Option<KitFn>,
    file: Option<PathBuf>,
    /// the server's clock is stepped by this process (the simulated server): planning costs a fixed game time ([`PLAN_MS`])
    paced: bool,
}

/// (simulated server) game ms the planning takes per cell of the blueprint: the main storage, 300,650 cells, is planned in about 100 s on 8
/// threads. From the input alone, never from how long it took here: equal runs get the plan at the same tick on any number of cpus.
const PLAN_MS: f64 = 100_000.0 / 300_650.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    New,
    Planning,
    Clearing,
    Strokes,
    Closed,
}

#[derive(Default)]
struct BotSt {
    src: Option<Box<dyn Source>>,
    /// nothing from the strokes before this time
    away: f64,
    /// how long it has waited for a stroke
    waited: f64,
    /// when its last turn ended without a stroke (the time since is the rest's)
    left_at: Option<f64>,
    /// it has been to the chests for strokes since it last put everything away
    laden: bool,
    /// the containers' goals it has fetched items for: these are no leftovers until the goal is done
    cont: BTreeSet<usize>,
    /// it found no way to a container: strokes come first until then
    no_fill: f64,
    /// what it does and since when, for the log
    doing: (String, f64),
    kit: kit::Stats,
}

type Made = Result<(Plan, Vec<String>), String>;

struct State {
    phase: Phase,
    made: Arc<Mutex<Option<Made>>>,
    /// saved progress, until the plan is there
    saved: Option<Json>,
    board: Option<Arc<Board>>,
    hold: Option<Arc<Hold>>,
    plan: String,
    stock: Option<SharedStock>,
    bots: HashMap<String, BotSt>,
    look_at: f64,
    /// the survey with a part of the site ready that was looked at last
    look_gen: Option<u64>,
    /// (simulated server) the game time from which the crew has the plan
    due: f64,
    /// when the strokes began
    began: f64,
    open_since: Option<f64>,
    /// item -> fetches in a row that did not bring it
    shorts: HashMap<String, u32>,
    /// items the index had in no chest, for which the chests were looked into once more before a stroke was given up
    looked: HashSet<String>,
    /// trips after which a stroke not begun still lacked an item
    short_all: HashMap<(usize, String), u32>,
    /// the cells a run of a stroke left open: its next run needs the items of these, not of the whole stroke again
    left: HashMap<usize, HashSet<[i32; 3]>>,
    /// strokes without a way: tries, when the first one was, until when it is parked
    noway: HashMap<usize, (u32, f64, f64)>,
    /// strokes parked because their ground is not clear yet
    undug: std::collections::BTreeSet<usize>,
    /// the containers' goals bots are on their way to fill: goal -> bot
    filling: HashMap<usize, String>,
    /// the board's placed cells already in the job's stats
    flushed: u64,
    /// the board's given up strokes already in the log and the job's stats
    given: usize,
    /// ms of all bots: fetch, refill, waiting for a stroke, the rest's work
    fetch: f64,
    refill: f64,
    wait: f64,
    rest: f64,
    saved_at: f64,
    /// when the job asked for its plan: the log's game seconds count from here
    born: f64,
    /// the stretch without a new cell already said: its beginning, and up to when
    said: (f64, f64),
}

/// One build's sweep, shared by its crew.
pub struct Sweep {
    setup: OnceLock<Setup>,
    st: Mutex<State>,
    rev: AtomicU64,
    saved_rev: AtomicU64,
    closing: AtomicBool,
}

impl Default for Sweep {
    fn default() -> Sweep {
        Sweep {
            setup: OnceLock::new(),
            st: Mutex::new(State {
                phase: Phase::New,
                made: Arc::default(),
                saved: None,
                board: None,
                hold: None,
                plan: String::new(),
                stock: None,
                bots: HashMap::new(),
                look_at: 0.0,
                look_gen: None,
                due: 0.0,
                began: 0.0,
                open_since: None,
                shorts: HashMap::new(),
                looked: HashSet::new(),
                short_all: HashMap::new(),
                left: HashMap::new(),
                noway: HashMap::new(),
                undug: std::collections::BTreeSet::new(),
                filling: HashMap::new(),
                flushed: 0,
                given: 0,
                fetch: 0.0,
                refill: 0.0,
                wait: 0.0,
                rest: 0.0,
                saved_at: 0.0,
                born: 0.0,
                said: (0.0, 0.0),
            }),
            rev: AtomicU64::new(0),
            saved_rev: AtomicU64::new(0),
            closing: AtomicBool::new(false),
        }
    }
}

/// The sweep of a crew, set up once (construct.rs, before a bot's drive starts). `file`: an AIPSWEEP plan instead of the planner's.
/// `paced`: the simulated server.
pub fn prepare(
    crew: &Crew,
    bots: usize,
    kit: Option<KitFn>,
    file: Option<PathBuf>,
    paced: bool,
) -> Arc<Sweep> {
    let sw = crew.sweep.get_or_init(Arc::default).clone();
    crew.job().ground.sweep = true;
    sw.setup.get_or_init(|| Setup {
        bots: bots.max(1),
        kit,
        file,
        paced,
    });
    sw
}

/// The progress of a job saved before a restart ([`Sweep::saved`]), for the crew that goes on.
pub fn restore(crew: &Crew, saved: &Json) {
    if matches!(saved, Json::Obj(_)) {
        let sw = crew.sweep.get_or_init(Arc::default);
        lk(&sw.st).saved = Some(saved.clone());
    }
}

/// A bot's goals in [`State::filling`], given back at the end of its turn or when the drive's future is dropped on the way.
struct Filling<'a>(&'a Sweep, &'a str);
impl Drop for Filling<'_> {
    fn drop(&mut self) {
        lk(&self.0.st).filling.retain(|_, b| b != self.1);
    }
}

/// A stroke handed out: given back when the drive's future is dropped on the way.
struct Taken<'a> {
    board: &'a Board,
    name: &'a str,
    on: bool,
}
impl Taken<'_> {
    fn ended(&mut self, i: usize, r: &Ran) {
        self.board.ended(i, r);
        self.on = false;
    }
}
impl Drop for Taken<'_> {
    fn drop(&mut self) {
        if self.on {
            self.board.leave(self.name);
        }
    }
}

impl Sweep {
    /// The finished strokes and the positions reached, for state.json (None: nothing to save).
    pub fn saved(&self) -> Option<Json> {
        let st = lk(&self.st);
        let Some(b) = &st.board else {
            return st.saved.clone();
        };
        let (done, at) = b.progress();
        let n = |v: f64| Json::Num(v);
        Some(Json::Obj(vec![
            ("plan".into(), Json::Str(st.plan.clone())),
            (
                "done".into(),
                Json::Arr(done.iter().map(|i| n(f64::from(*i))).collect()),
            ),
            (
                "at".into(),
                Json::Arr(
                    at.iter()
                        .map(|(i, p)| Json::Arr(vec![n(f64::from(*i)), n(f64::from(*p))]))
                        .collect(),
                ),
            ),
        ]))
    }
    /// Is there progress to save? A finished stroke at once, positions every 10 s.
    pub fn to_save(&self, now: f64) -> bool {
        let rev = self.rev.load(Relaxed);
        let mut st = lk(&self.st);
        let due = self.saved_rev.swap(rev, Relaxed) != rev
            || st.phase == Phase::Strokes && now - st.saved_at > 10000.0;
        if due {
            st.saved_at = now;
        }
        due
    }

    /// Does the crew read the chests together (the supply is the sweep's source)?
    pub fn reads(&self) -> bool {
        self.setup.get().is_some_and(|s| s.kit.is_none())
    }
    /// The crew's stock index, made once.
    pub fn stock(&self, dx: &Dx) -> SharedStock {
        let sites: Vec<[i32; 3]> = {
            let ds = dx.crew.ds();
            ds.sites.iter().map(|s| [s.x, s.y, s.z]).collect()
        };
        lk(&self.st)
            .stock
            .get_or_insert_with(|| Stock::shared(&sites))
            .clone()
    }
    /// The drive's supply read, shared out among the crew; the planning goes on meanwhile.
    pub async fn read_supply(
        &self,
        dx: &Dx,
        mv: &mut Mover<DriveHooks>,
    ) -> crate::build::supply::SupplyRead {
        if let Some(setup) = self.setup.get() {
            self.plan(dx, setup);
        }
        let stock = self.stock(dx);
        let b = Boxes::new(stock.clone(), &dx.name);
        let mut body = Body {
            hands: &dx.hands,
            mover: &mut *mv,
            cancel: dx.cancel_fn(&dx.cancel),
            log: &*dx.crew.log,
            temp: None,
        };
        b.read_all(&mut body).await;
        let r = stock.lock().unwrap_or_else(|e| e.into_inner()).as_read();
        r
    }

    /// One round of a bot's drive. True: the round was the sweep's; false: nothing for this bot now.
    pub async fn turn(self: &Arc<Self>, dx: &Dx, mv: &mut Mover<DriveHooks>) -> bool {
        let Some(setup) = self.setup.get() else {
            return false;
        };
        // (TASK-102) the walks keep enough temporary blocks to come down from the lanes
        mv.ground_y = Some(dx.crew.job().f.t.bx[1]);
        let now = dx.now();
        let phase = {
            let mut st = lk(&self.st);
            let b = st.bots.entry(dx.name.clone()).or_default();
            if let Some(t) = b.left_at.take() {
                st.rest += now - t;
            }
            st.phase
        };
        if phase != Phase::Closed && dx.crew.job().wrapping {
            self.close(dx, "the job is wrapping up");
        }
        let r = match phase {
            Phase::New => {
                self.plan(dx, setup);
                true
            }
            Phase::Planning => {
                if setup.paced {
                    let left = lk(&self.st).due - now;
                    if left > 0.0 {
                        dx.sleep(left.min(250.0), "wait: the sweep's plan").await;
                        return true;
                    }
                    self.hold_game();
                }
                if !self.planned(dx, mv) {
                    dx.sleep(250.0, "wait: the sweep's plan").await;
                }
                true
            }
            Phase::Clearing => self.look(dx, mv),
            Phase::Strokes => self.work(dx, mv, setup).await,
            Phase::Closed => false,
        };
        self.stats(dx);
        if !r && matches!(phase, Phase::Strokes | Phase::Closed) {
            let now = dx.now();
            self.does(dx, "the rest");
            if let Some(b) = lk(&self.st).bots.get_mut(&dx.name) {
                b.left_at = Some(now);
            }
        }
        r
    }

    /// Starts the planning on a thread of its own (a big blueprint takes seconds; the game loop must not stand).
    fn plan(&self, dx: &Dx, setup: &Setup) {
        let (t, temp) = {
            let job = dx.crew.job();
            (job.f.t.clone(), job.temp_item.clone())
        };
        let cells = t.t.iter().filter(|s| **s != 0).count();
        let temp = temp
            // (not known before the chests are read: one the blueprint does not use, put right in `planned`)
            .or_else(|| {
                let l = dx.crew.temp_kinds();
                l.into_iter().find(|k| !dx.crew.items.contains(k))
            })
            .unwrap_or_else(|| "dirt".into());
        let out = {
            let mut st = lk(&self.st);
            if st.phase != Phase::New {
                return;
            }
            st.phase = Phase::Planning;
            st.born = dx.now();
            if setup.paced {
                st.due = dx.now() + (cells as f64 * PLAN_MS).ceil();
            }
            st.made.clone()
        };
        let (bots, file) = (setup.bots, setup.file.clone());
        dx.say("sweep: planning");
        std::thread::spawn(move || {
            // (a panic of a planner stage must not leave the crew waiting)
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                make(&t, bots, &temp, file)
            }))
            .unwrap_or_else(|_| Err("the planner failed".into()));
            *lk(&out) = Some(r);
        });
    }

    /// (simulated server) The plan is due: the game stands still in wall time until the planning thread is done (it always answers, a panic too).
    fn hold_game(&self) {
        loop {
            {
                let st = lk(&self.st);
                if st.phase != Phase::Planning || lk(&st.made).is_some() {
                    return;
                }
            }
            // wall: the game stands still meanwhile; what a tick does never reads it
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Takes the finished plan over; false while there is none.
    fn planned(&self, dx: &Dx, mv: &mut Mover<DriveHooks>) -> bool {
        let mut st = lk(&self.st);
        if st.phase != Phase::Planning {
            return true;
        }
        let Some(made) = lk(&st.made).take() else {
            return false;
        };
        let (plan, log) = match made {
            Ok((mut p, log)) => {
                // planned before the chests were read: the crew may climb with another block (neither is the blueprint's)
                let temp = dx.crew.job().temp_item.clone();
                if let Some(t) = temp.filter(|t| *t != p.temp_block) {
                    let old = std::mem::replace(&mut p.temp_block, t.clone());
                    for s in &mut p.strokes {
                        let i = s.items.iter_mut().filter(|i| **i == old);
                        i.for_each(|i| i.clone_from(&t));
                        let k = s.states.iter_mut().filter(|k| k.name == old);
                        k.for_each(|k| k.name.clone_from(&t));
                    }
                }
                (p, log)
            }
            Err(e) => {
                st.phase = Phase::Closed;
                drop(st);
                dx.say(&format!("sweep: no plan ({e}): the builder does it all"));
                return true;
            }
        };
        let (off, n) = {
            let t = &dx.crew.job().f.t;
            let air: Vec<bool> = t
                .palette
                .iter()
                .map(|s| S::is_air(S::bare(&s.name)))
                .collect();
            let n = t.t.iter().filter(|c| !air[usize::from(**c)]).count();
            (t.bx, n)
        };
        for l in &log {
            dx.say(&format!("sweep: {l}"));
        }
        let temps: HashSet<[i32; 3]> = plan.temps.iter().copied().collect();
        let name = name_of(&plan, off);
        let board = Arc::new(Board::new(plan, off, Vec::new()));
        let cells = {
            let mut c: HashSet<[i32; 3]> = HashSet::new();
            for s in &board.plan.strokes {
                for (p, k) in cells_of(s) {
                    if !(temps.contains(&p)
                        && S::bare(&s.states[usize::from(k.state)].name)
                            == S::bare(&board.plan.temp_block))
                    {
                        c.insert(p);
                    }
                }
            }
            c.len()
        };
        if std::env::var("BUILD_SWEEP_CELLS").is_ok_and(|v| v == "1") {
            for l in stroke_cells(&board.plan, &temps) {
                dx.say(&format!("sweep: cells {l}"));
            }
        }
        let mut again = false;
        if let Some(s) = st.saved.take() {
            if s.get("plan").str() == Some(&name) {
                let id = |j: &Json| j.num().filter(|v| v.fract() == 0.0);
                let done: Vec<u32> = s
                    .get("done")
                    .items()
                    .iter()
                    .filter_map(|j| id(j).map(|v| v as u32))
                    .collect();
                let at: Vec<(u32, i32)> = s
                    .get("at")
                    .items()
                    .iter()
                    .filter_map(|j| Some((id(j.at(0))? as u32, id(j.at(1))? as i32)))
                    .collect();
                board.restore(&done, &at);
                let left = board.unfinished().len();
                again = !done.is_empty() || !at.is_empty();
                dx.say(&format!(
                    "sweep: goes on after a restart: {} of {} strokes finished, {} begun",
                    board.plan.strokes.len() - left,
                    board.plan.strokes.len(),
                    at.len()
                ));
            } else {
                dx.say("sweep: the saved progress is of another plan: from the start (what stands right is kept)");
            }
        }
        let across_x = cut_across_x(&board, dx.crew.job().site_xz());
        let built = if again {
            begun_columns(&board)
        } else {
            Vec::new()
        };
        let hold = Arc::new(Hold::new(board.clone()));
        st.plan = name;
        st.board = Some(board);
        st.hold = Some(hold.clone());
        st.phase = Phase::Clearing;
        drop(st);
        {
            let mut job = dx.crew.job();
            job.f.hold = Some(hold.clone());
            job.ground.across_x = Some(across_x);
            job.ground.built = built;
            if again {
                // the site was cleared before: no pit through what the crew has built (blocks of its own it left are taken away)
                job.pit_rounds = PIT_ROUNDS;
            }
            stat_set(&mut job, "sweepCells", Json::Num(cells as f64));
            stat_set(
                &mut job,
                "restCells",
                Json::Num(n.saturating_sub(cells) as f64),
            );
        }
        self.temps_standing(dx, mv, &hold);
        true
    }

    /// The plan's temporary blocks that stand already (after a restart) into the ledger.
    fn temps_standing(&self, dx: &Dx, mv: &Mover<DriveHooks>, hold: &Hold) {
        let pn = pool_names(dx);
        let mine: HashSet<Cell> = mv.mine.keys().copied().collect();
        let bot = dx.io.bot();
        let mut job = dx.crew.job();
        let mut b = dbot(dx, &bot, &job, pn, &mv.facts, &mine);
        // (the ledger keeps the order they come in)
        let mut temps: Vec<Cell> = hold.temps.iter().copied().collect();
        temps.sort_unstable();
        for c in &temps {
            if let Some(h) = b.seen(c.0, c.1, c.2) {
                hold.seen_temp(&mut job.f.ledger, *c, &h.name);
            }
        }
    }

    /// Is the site clear? Then the strokes begin; else the ordinary builder clears it first (its pit included). True: just
    /// begun.
    fn look(&self, dx: &Dx, mv: &Mover<DriveHooks>) -> bool {
        let now = dx.now();
        let hold = {
            // (a part of the site just got ready: looked at once, before the crew goes digging in the next one)
            let part = {
                let job = dx.crew.job();
                job.ground.mixed().then_some(job.gen)
            };
            let mut st = lk(&self.st);
            if now - st.look_at < LOOK_MS && (part.is_none() || part == st.look_gen) {
                return false;
            }
            st.look_at = now;
            st.look_gen = part;
            st.hold.clone()
        };
        let Some(hold) = hold else { return false };
        let (blocked, unknown) = {
            let pn = pool_names(dx);
            let mine: HashSet<Cell> = mv.mine.keys().copied().collect();
            let bot = dx.io.bot();
            let job = dx.crew.job();
            let t = job.f.t.clone();
            let mut b = dbot(dx, &bot, &job, pn, &mv.facts, &mine);
            let sv = b.survey(&t);
            let left = hold.filter(sv.tasks, &mut |c| {
                b.seen(c.0, c.1, c.2).map(|s| S::bare(&s.name).to_string())
            });
            // (parts of the site that are clear already: only they count, if a stroke lies in them)
            let mixed = job.ground.mixed();
            let n = left
                .iter()
                .filter(|t| !job.parked.has(&t.k) && (!mixed || job.ground.open(t.x, t.z)))
                .count();
            let pit = job.pit_phase.as_ref().is_some_and(|p| !p.done) || job.ground.partial();
            let shut = if mixed {
                undug(&hold.board, &job.ground)
            } else {
                Default::default()
            };
            let some = mixed
                && (0..hold.board.plan.strokes.len())
                    .any(|i| !hold.board.is_done(i) && !shut.contains(&i));
            if n == 0 && some {
                for i in &shut {
                    hold.board.park(*i, true);
                }
                lk(&self.st).undug = shut;
            }
            (n > 0 || pit && !some, sv.unknown)
        };
        {
            let mut st = lk(&self.st);
            if blocked {
                st.open_since = None;
                return false;
            }
            let since = *st.open_since.get_or_insert(now);
            if unknown > 0 && now - since < UNKNOWN_MS {
                return false;
            }
            if st.phase != Phase::Clearing {
                return false;
            }
            st.phase = Phase::Strokes;
            st.began = now;
        }
        self.temps_standing(dx, mv, &hold);
        hold.mode.store(STROKES, SeqCst);
        {
            let mut job = dx.crew.job();
            job.stage = Stage::Survey;
            job.ok_at = job.ms();
        }
        dx.say(&format!(
            "sweep: the site is clear ({unknown} cells not loaded): {} strokes to run",
            hold.board.unfinished().len()
        ));
        true
    }

    /// One stroke for this bot, or a short wait for one.
    async fn work(&self, dx: &Dx, mv: &mut Mover<DriveHooks>, setup: &Setup) -> bool {
        let now = dx.now();
        let (board, away, began) = {
            let st = lk(&self.st);
            let Some(b) = st.board.clone() else {
                return false;
            };
            let away = st.bots.get(&dx.name).map_or(0.0, |b| b.away);
            (b, away, st.began)
        };
        let shut = {
            // the cells the strokes keep are no reason for the quiet rule to park the rest
            let mut job = dx.crew.job();
            job.ok_at = job.ms();
            let waits = !lk(&self.st).undug.is_empty();
            waits.then(|| undug(&board, &job.ground))
        };
        if let Some(shut) = shut {
            // another part of the site is dug: its strokes can run
            let mut st = lk(&self.st);
            let free: Vec<usize> = st.undug.difference(&shut).copied().collect();
            for i in &free {
                board.park(*i, false);
                st.undug.remove(i);
            }
            drop(st);
            if !free.is_empty() {
                dx.say(&format!(
                    "sweep: {} more strokes have clear ground",
                    free.len()
                ));
            }
        }
        if away > now {
            return false;
        }
        lk(&self.st).noway.iter_mut().for_each(|(i, e)| {
            if e.2 > 0.0 && e.2 <= now {
                e.2 = 0.0;
                board.park(*i, false);
            }
        });
        if !board.holds(&dx.name) && self.fill(dx, mv, setup).await {
            return true;
        }
        let o = board.off.map(f64::from);
        let p = crate::build::drive::bot::pos(&dx.io.bot());
        match board.take(&dx.name, [p[0] - o[0], p[1] - o[1], p[2] - o[2]]) {
            Take::Done | Take::Stuck => {
                self.close(dx, "no stroke is left");
                true
            }
            Take::Wait => {
                let (waited, laden) = {
                    let st = lk(&self.st);
                    let b = st.bots.get(&dx.name);
                    b.map_or((0.0, false), |b| (b.waited, b.laden))
                };
                if waited >= WAIT_MS || board.open().is_empty() {
                    // what it carries is no use to the rest, and the others' strokes may want it
                    if laden {
                        board.fetched(&dx.name, Vec::new());
                        self.stow(dx, mv, &kit::Short::new()).await;
                        return true;
                    }
                    return false;
                }
                self.does(dx, "waits for a stroke");
                dx.sleep(250.0, "wait: a stroke").await;
                let d = dx.now() - now;
                let mut st = lk(&self.st);
                st.wait += d;
                if let Some(b) = st.bots.get_mut(&dx.name) {
                    b.waited += d;
                }
                true
            }
            Take::Run { i, from } => {
                let mut tk = Taken {
                    board: &board,
                    name: &dx.name,
                    on: true,
                };
                let hold = lk(&self.st).hold.clone();
                if let Some(h) = &hold {
                    h.runs(&dx.name, (from != board.plan.strokes[i].from).then_some(i));
                }
                if !self.supply(dx, mv, setup, &board, i, from).await {
                    let r = Ran {
                        stop: if dx.is(&dx.cancel) {
                            Stop::Cancelled
                        } else {
                            Stop::Missing("items".into())
                        },
                        at: from,
                        left: Vec::new(),
                    };
                    tk.ended(i, &r);
                    return true;
                }
                let t1 = dx.now();
                let id = board.plan.strokes[i].id;
                self.does(dx, &format!("runs stroke {id}, or is on its way to it"));
                let cleared = self.clear_start(dx, mv, i, from).await;
                if cleared > 0 {
                    dx.say(&format!(
                        "sweep: {} took {cleared} blocks from the start of a lane at {from}",
                        dx.name
                    ));
                }
                let mut r = Ran {
                    stop: Stop::Cancelled,
                    at: from,
                    left: Vec::new(),
                };
                for how in [Climb::Lanes, Climb::Cells] {
                    if let Some(h) = &hold {
                        h.climb(&dx.name, Some(how));
                    }
                    let _off = Climbing(hold.as_deref(), &dx.name);
                    r = run_stroke(mv, &board, i, from, &dx.cancel.c).await;
                    if !matches!(&r.stop, Stop::NoWay(w) if w.contains("no plan")) {
                        break;
                    }
                }
                if let (Stop::NoWay(_), Some(h)) = (&r.stop, &hold) {
                    dx.say(&format!(
                        "sweep: {}: {}",
                        dx.name,
                        around(h, &dx.io.bot(), i, from)
                    ));
                }
                if matches!(r.stop, Stop::Blocked(_)) {
                    let n = self.free_lane(dx, mv, i, r.at).await;
                    if n > 0 {
                        dx.say(&format!(
                            "sweep: {} took {n} blocks out of a lane at {}",
                            dx.name, r.at
                        ));
                        // the lane is free now: no fault of the stroke
                        r.stop = Stop::Cancelled;
                    }
                }
                if matches!(&r.stop, Stop::Missing(w) if w == "a second run") && hopeless(&r.left) {
                    r.stop = Stop::Done;
                }
                let (way, all) = (board.way(i) as f64 / 20.0, (dx.now() - t1) / 1000.0);
                if let (Stop::NoWay(w), true) = (&r.stop, r.at == from) {
                    // as often the moment's or the runner's fault as the stroke's: later, perhaps by another bot
                    let now = dx.now();
                    let over = {
                        let mut st = lk(&self.st);
                        let e = st.noway.entry(i).or_insert((0, now, 0.0));
                        e.0 += 1;
                        e.2 = now + PARK_MS;
                        e.0 >= WAY_TRIES && now - e.1 > WAY_MS
                    };
                    if over {
                        board.give_up(i, &format!("{NO_WAY}{w}"));
                    } else {
                        board.park(i, true);
                    }
                    let mut r = r.clone();
                    r.stop = Stop::Cancelled;
                    tk.ended(i, &r);
                } else {
                    lk(&self.st).noway.remove(&i);
                    tk.ended(i, &r);
                }
                if let Some(h) = hold.as_ref().filter(|_| board.is_done(i)) {
                    let mut job = dx.crew.job();
                    let now = job.ms();
                    if h.give_back(&mut job.f.ledger, now) > 0 {
                        job.offer_temps(now, true);
                    }
                }
                if let Stop::Missing(it) = &r.stop {
                    let pack = dx.hands.pack();
                    let (l, a) = (
                        get(&kit::loose(&pack), it),
                        get(&kit::carried_all(&pack), it),
                    );
                    let mut left = board.plan.strokes[i].clone();
                    left.from = r.at;
                    dx.say(&format!(
                        "sweep: {} wants {it}: {l} loose, {a} with boxes, {} needed from {}",
                        dx.name,
                        get(&exact(&left), it),
                        r.at
                    ));
                }
                if !r.left.is_empty() {
                    let cells = r.left.iter().filter(|c| !c.1.starts_with(WRONG));
                    let cells = cells.map(|c| c.0).collect();
                    lk(&self.st).left.insert(i, cells);
                }
                progress_now(dx);
                self.rev.fetch_add(1, Relaxed);
                dx.say(&format!(
                    "sweep: {} stroke {id} from {from}: {:?} at {}, {} cells left; t {:.0} s: items {:.1}, way {way:.1}, all {all:.1}{}",
                    dx.name,
                    r.stop,
                    r.at,
                    r.left.len(),
                    (now - began) / 1000.0,
                    (t1 - now) / 1000.0,
                    r.left
                        .iter()
                        .take(3)
                        .map(|(c, w)| format!("; {},{},{} {w}", c[0], c[1], c[2]))
                        .collect::<String>()
                ));
                // nothing to eat: the drive's own supply brings it; no way: the next stroke is as far for this bot
                let food = r.stop == Stop::Food && r.at == from;
                if let Some(b) = lk(&self.st).bots.get_mut(&dx.name) {
                    // (who found no way waits until its stroke is free again, if nothing else is: a trip for the rest keeps it away for a minute)
                    b.waited = if board.is_parked(i) { -PARK_MS } else { 0.0 };
                    if food {
                        b.away = dx.now() + AWAY_MS;
                    }
                }
                if r.stop != Stop::Done && r.at == from {
                    dx.sleep(250.0, "retry: the stroke did not begin").await;
                }
                true
            }
        }
    }

    /// The goals of containers that can be filled now, nearest to `me` first: they stand, no unfinished stroke has their cell, and their
    /// items would stay in them.
    fn fillable(&self, dx: &Dx, me: [f64; 3]) -> Vec<usize> {
        let hold = lk(&self.st).hold.clone();
        let Some(hold) = hold else { return Vec::new() };
        let bot = dx.io.bot();
        let job = dx.crew.job();
        let now = job.ms();
        let mut out: Vec<(f64, usize)> = Vec::new();
        for (gi, g) in job.t.contents.iter().enumerate() {
            let c = (g.x, g.y, g.z);
            let seen = |c: Cell| crate::build::drive::bot::seen(&bot, c);
            if job.contents_done.contains(&g.k)
                || job.parked.has(&g.k)
                || job.cool.get(&g.k).copied().unwrap_or(0.0) > now
                || job.available.as_ref().is_some_and(|a| !a.has(&g.item))
                || hold.open_cell(c)
                || !seen(c).is_some_and(|h| S::matches(job.t.state_of(g.i), &h))
                || !job.contents_first_open(gi, &|_| false).is_empty()
                || job.contents_wait(gi, &mut |c| seen(c)).is_some()
            {
                continue;
            }
            let d = [f64::from(g.x), f64::from(g.y), f64::from(g.z)];
            let d: f64 = (0..3).map(|a| (d[a] + 0.5 - me[a]).powi(2)).sum();
            out.push((d, gi));
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out.into_iter().map(|e| e.1).collect()
    }

    /// The items of goals `gis` as a stroke's need (its cells are those of `like`), as many as fit into `room` pack slots.
    fn items_for(&self, dx: &Dx, like: &Stroke, gis: &[usize], room: f64) -> Option<Stroke> {
        let k = like.clicks.first()?;
        let mut want: BTreeMap<String, f64> = BTreeMap::new();
        {
            let bot = dx.io.bot();
            let job = dx.crew.job();
            for &gi in gis {
                let g = &job.t.contents[gi];
                let old = want.clone();
                *want.entry(g.item.clone()).or_default() += g.count;
                let slots: f64 = want
                    .iter()
                    .map(|(k, n)| (n / supply::stack_of_bot(&bot, k).max(1.0)).ceil())
                    .sum();
                if slots > room {
                    want = old;
                    break;
                }
            }
        }
        if want.is_empty() {
            return None;
        }
        let mut s = like.clone();
        (s.to, s.period) = (s.from, 1);
        s.items = want.keys().cloned().collect();
        s.clicks = Vec::new();
        for (i, n) in want.values().enumerate() {
            let c = Click {
                item: i as u8,
                phase: 0,
                ..k.clone()
            };
            s.clicks.extend((0..*n as usize).map(|_| c.clone()));
        }
        Some(s)
    }

    /// Fills the nearest container whose items this bot carries, and those beside it; none carried: one bot of the crew fetches them.
    /// False: there is none for this bot.
    async fn fill(&self, dx: &Dx, mv: &mut Mover<DriveHooks>, setup: &Setup) -> bool {
        /// The eye comes this close to a container (the server allows more).
        const REACH: f64 = 4.0;
        /// Pack slots a trip for containers fills at most.
        const SLOTS: f64 = 18.0;
        if dx.crew.job().t.contents.is_empty() {
            return false;
        }
        let me = crate::build::drive::bot::pos(&dx.io.bot());
        let can = self.fillable(dx, me);
        let mine: Vec<usize> = {
            let st = lk(&self.st);
            // (while strokes are free one bot of the crew fills; three of four at it held five of them up)
            let strokes = st.board.as_ref().is_some_and(|b| !b.open().is_empty());
            let others = st.filling.values().any(|b| *b != dx.name);
            let no = st.bots.get(&dx.name).map_or(0.0, |b| b.no_fill);
            if strokes && (others || no > dx.now()) {
                return false;
            }
            can.into_iter()
                .filter(|g| !st.filling.contains_key(g))
                .collect()
        };
        if mine.is_empty() {
            return false;
        }
        let carried = |dx: &Dx, gi: usize| {
            let have = dx.hands.carried();
            let job = dx.crew.job();
            let g = &job.t.contents[gi];
            get(&have, &g.item) >= g.count
        };
        let _off = Filling(self, &dx.name);
        let Some(&first) = mine.iter().find(|g| carried(dx, **g)) else {
            // one trip for all of them
            if setup.kit.is_some() || lk(&self.st).filling.len() >= 60 {
                return false;
            }
            let like = lk(&self.st).board.as_ref().and_then(|b| {
                b.plan
                    .strokes
                    .iter()
                    .find(|s| !s.clicks.is_empty())
                    .cloned()
            });
            let Some(want) = like.and_then(|s| self.items_for(dx, &s, &mine, SLOTS)) else {
                return false;
            };
            self.claim_fill(dx, &mine);
            let src = lk(&self.st)
                .bots
                .get_mut(&dx.name)
                .and_then(|b| b.src.take());
            // (the first stroke makes the source)
            let Some(mut src) = src else { return false };
            self.does(dx, "gets what goes into containers");
            let t0 = dx.now();
            self.tell(dx, &mut *src);
            self.fetches(dx, &mine);
            self.down(dx, mv).await;
            let temp = dx.crew.job().temp_item.clone();
            let r = {
                let mut body = Body {
                    hands: &dx.hands,
                    mover: &mut *mv,
                    cancel: dx.cancel_fn(&dx.cancel),
                    log: &*dx.crew.log,
                    temp,
                };
                src.fetch(&mut body, &[&want]).await
            };
            let t1 = dx.now();
            {
                let mut st = lk(&self.st);
                st.fetch += t1 - t0;
                if let Some(b) = st.bots.get_mut(&dx.name) {
                    b.src = Some(src);
                }
            }
            let got = mine.iter().filter(|g| carried(dx, **g)).count();
            dx.say(&format!(
                "sweep: {} fetched the items of {got} of {} containers' goals{}",
                dx.name,
                mine.len(),
                r.err().map_or(String::new(), |e| format!(": {e}"))
            ));
            let have = dx.hands.carried();
            let mut job = dx.crew.job();
            let until = job.ms() + 60000.0;
            for gi in mine {
                let g = &job.t.contents[gi];
                let (k, has) = (g.k.clone(), get(&have, &g.item) >= g.count);
                if !has {
                    job.cool.set(k, until);
                }
            }
            return true;
        };
        self.claim_fill(dx, &[first]);
        self.does(dx, "fills containers");
        let task = dx.crew.job().contents_task(first);
        let c = (task.x, task.y, task.z);
        let near = move |x: i32, y: i32, z: i32| {
            let eye = [f64::from(x) + 0.5, f64::from(y) + 1.62, f64::from(z) + 0.5];
            crate::build::facts::box_dist(eye, c) <= REACH
                && !(x == c.0 && z == c.2 && (y == c.1 || y + 1 == c.1))
        };
        let f = [0, 1, 2].map(|a| me[a].floor() as i32);
        if !near(f[0], f[1], f[2]) {
            let mut g = Box::new(move |_: &mut GoalCx<'_>, x: i32, y: i32, z: i32| near(x, y, z));
            let r = mv
                .goto(
                    [c.0, c.1, c.2],
                    GotoOpts {
                        goal: Some(&mut *g),
                        cancel: dx.cancel.c.clone(),
                        tries: 1,
                        max_nodes: 40000.0,
                        ..GotoOpts::default()
                    },
                )
                .await;
            if !r.ok {
                let mut job = dx.crew.job();
                let n = job.fails.get(&task.k).copied().unwrap_or(0.0) + 1.0;
                job.fails.set(task.k.clone(), n);
                // (TASK-102) no growing wait: tried again on the next tick a block near the container changes, else after the
                // path fallback (build/retry.rs)
                let now = job.ms();
                job.retry_at(
                    &task.k,
                    (task.x, task.y, task.z),
                    "no way",
                    &dx.name,
                    now,
                    crate::build::retry::PATH_FALLBACK_TICKS,
                );
                drop(job);
                if let Some(b) = lk(&self.st).bots.get_mut(&dx.name) {
                    b.no_fill = dx.now() + FILL_MS;
                }
                if n <= 3.0 {
                    dx.say(&format!(
                        "sweep: {} finds no way to fill {}: {}",
                        dx.name,
                        task.k,
                        r.why.unwrap_or_default()
                    ));
                }
                return true;
            }
        }
        // what is in reach from here
        let me = crate::build::drive::bot::pos(&dx.io.bot());
        let eye = [me[0], me[1] + 1.62, me[2]];
        let mut n = 0;
        for gi in self.fillable(dx, me) {
            if dx.is(&dx.cancel) {
                break;
            }
            let tk = dx.crew.job().contents_task(gi);
            let other = lk(&self.st).filling.get(&gi).is_some_and(|b| *b != dx.name);
            if other
                || crate::build::facts::box_dist(eye, (tk.x, tk.y, tk.z)) > REACH + 0.2
                || !carried(dx, gi)
            {
                continue;
            }
            self.claim_fill(dx, &[gi]);
            let done = crate::build::drive::work::set_contents(dx, mv, &tk).await;
            n += usize::from(done.ok);
            let mut job = dx.crew.job();
            let now = job.ms();
            job.report(&dx.name, &[done], now);
        }
        if n > 0 {
            stat_add(&mut dx.crew.job(), "contentsInSweep", n as f64);
        }
        true
    }
    fn claim_fill(&self, dx: &Dx, gis: &[usize]) {
        let mut st = lk(&self.st);
        for g in gis {
            st.filling.insert(*g, dx.name.clone());
        }
    }

    /// The blocks others climbed on that stand in the first cells of stroke `i` from `from` and in its lane there, taken away. How many.
    async fn clear_start(&self, dx: &Dx, mv: &mut Mover<DriveHooks>, i: usize, from: i32) -> usize {
        const STEPS: i32 = 8;
        let Some(hold) = lk(&self.st).hold.clone() else {
            return 0;
        };
        let s = &hold.board.plan.strokes[i];
        let o = hold.board.off;
        let dir = i32::from(s.dir);
        let near = |p: i32| (0..STEPS).contains(&((p - from) * dir));
        let along = |c: [i32; 3]| if s.axis == Axis::X { c[0] } else { c[2] };
        let mut cells: Vec<[i32; 3]> = cells_of(s)
            .map(|(c, _)| c)
            .filter(|c| near(along(*c)))
            .collect();
        // the body's space, from the cell before the start on: there an access column of a higher stroke may stand
        let mut body: HashSet<[i32; 3]> = HashSet::new();
        for k in -1..STEPS {
            let p = from + k * dir;
            if k > 0 && !(s.from.min(s.to)..=s.from.max(s.to)).contains(&p) {
                break;
            }
            for dy in 0..3 {
                let (y, c) = (s.feet[0] + dy, s.feet[1]);
                body.insert(match s.axis {
                    Axis::X => [p, y, c],
                    Axis::Z => [c, y, p],
                });
            }
        }
        cells.extend(&body);
        cells.sort_unstable_by_key(|c| (std::cmp::Reverse(c[1]), c[0], c[2]));
        cells.dedup();
        let mut n = 0;
        for c in cells {
            let inside = body.contains(&c);
            let c = [c[0] + o[0], c[1] + o[1], c[2] + o[2]];
            let loose = |dx: &Dx| {
                let want = dx
                    .crew
                    .job()
                    .f
                    .t
                    .at(c[0], c[1], c[2])
                    .map(|w| S::bare(&w.name).to_string());
                block_at(&dx.io.bot(), c[0], c[1], c[2]).is_some_and(|b| {
                    (hold.loose_temp((c[0], c[1], c[2]), &b.name)
                        || inside && S::bare(&b.name) == hold.temp)
                        && want.as_deref() != Some(S::bare(&b.name))
                })
            };
            if dx.is(&dx.cancel) || !loose(dx) {
                continue;
            }
            let reach = move |x: i32, y: i32, z: i32| {
                let d = [x - c[0], y - c[1], z - c[2]];
                let eye = [0, 1, 2].map(|a| f64::from(d[a]) + if a == 1 { 1.12 } else { 0.0 });
                eye.iter().map(|v| v * v).sum::<f64>() <= 14.0
                    // not on it, not in it
                    && !(d[0] == 0 && d[2] == 0 && (-1..=1).contains(&d[1]))
            };
            let mut g = Box::new(move |_: &mut GoalCx<'_>, x: i32, y: i32, z: i32| reach(x, y, z));
            let r = mv
                .goto(
                    c,
                    GotoOpts {
                        goal: Some(&mut *g),
                        cancel: dx.cancel.c.clone(),
                        tries: 1,
                        max_nodes: 10000.0,
                        ..GotoOpts::default()
                    },
                )
                .await;
            if r.ok && loose(dx) && mv.dig(c, DigTool::Auto).await {
                n += 1;
            }
        }
        n
    }

    /// The crew's own temporary blocks and wrong ones in the way of stroke `i` before and beside the body at `at`, taken away. How many.
    async fn free_lane(&self, dx: &Dx, mv: &mut Mover<DriveHooks>, i: usize, at: i32) -> usize {
        let Some(hold) = lk(&self.st).hold.clone() else {
            return 0;
        };
        let s = &hold.board.plan.strokes[i];
        let o = hold.board.off;
        let mut n = 0;
        for k in 0..4 {
            for dy in [1, 0, 2] {
                let (p, y) = (at + k * i32::from(s.dir), s.feet[0] + dy);
                let c = match s.axis {
                    Axis::X => [o[0] + p, o[1] + y, o[2] + s.feet[1]],
                    Axis::Z => [o[0] + s.feet[1], o[1] + y, o[2] + p],
                };
                let b = block_at(&dx.io.bot(), c[0], c[1], c[2]);
                // a wrong block in a cell of the build that the body runs through (a click that went out with the stack before)
                let wrong = |b: &str| {
                    let job = dx.crew.job();
                    let w = job.f.t.at(c[0], c[1], c[2]).map(|w| S::bare(&w.name));
                    // where the blueprint wants nothing it is a click that went one cell too far: the site was clear
                    !S::is_air(S::bare(b))
                        && (hold.open_cell((c[0], c[1], c[2]))
                            && w.is_some_and(|w| w != S::bare(b))
                            || w.is_none_or(S::is_air) && !hold.temps.contains(&(c[0], c[1], c[2])))
                };
                if b.is_some_and(|b| hold.loose_temp((c[0], c[1], c[2]), &b.name) || wrong(&b.name))
                    && mv.dig(c, DigTool::Auto).await
                {
                    n += 1;
                }
            }
        }
        n
    }

    /// The items of stroke `i` from `from` into the hotbar and the pack: what is carried first, then a trip for this and the next strokes.
    /// False: they are not there (a stroke whose item no trip brings goes to the rest).
    async fn supply(
        &self,
        dx: &Dx,
        mv: &mut Mover<DriveHooks>,
        setup: &Setup,
        board: &Board,
        i: usize,
        from: i32,
    ) -> bool {
        let mut src = self.source(dx, setup);
        let spared = self.tell(dx, &mut *src);
        self.does(
            dx,
            &format!("gets the items of stroke {}", board.plan.strokes[i].id),
        );
        // what is left of it
        let mut all_s = board.plan.strokes[i].clone();
        all_s.from = from;
        let left = lk(&self.st).left.get(&i).cloned();
        if left.is_some() {
            step_back(&mut all_s, &board.plan.strokes[i]);
        }
        let open = |s: Stroke| match &left {
            Some(l) => only(&s, l),
            None => s,
        };
        let temp = dx.crew.job().temp_item.clone();
        let room = {
            // a slot for the box on the ground or a rest, two for food and tools
            33.0 - kit::own_slots(&dx.hands.pack(), temp.as_deref()) as f64 - spared
        };
        let now_s = {
            let b = dx.io.bot();
            open(part(&all_s, room, &|k| supply::stack_of_bot(&b, k)))
        };
        let unfinished = board.unfinished();
        let later: Vec<&Stroke> = unfinished
            .iter()
            // (its own cells are in `now_s`: behind the body a box may stand for a moment)
            .filter(|k| setup.kit.is_some() || **k != i)
            .map(|&k| &board.plan.strokes[k])
            .collect();
        let next = open(part(&all_s, 0.0, &|_| 64.0));
        // with the supply the whole stroke is carried, part of it in boxes: the way back into a lane once begun is often closed
        let whole = setup.kit.is_none();
        let few = {
            let mut s = all_s.clone();
            let per = i32::from(s.period.max(1));
            // (the rest of a kind may be in a closed box: it is opened on the lane)
            let n = (2 * per).max(2 * BEHIND);
            if (s.to - s.from).abs() >= n {
                s.to = s.from + i32::from(s.dir.signum()) * (n - 1);
            }
            open(s)
        };
        let all_s = open(all_s);
        let begun = from != board.plan.strokes[i].from;
        let ready = |dx: &Dx| {
            let all = kit::carried_all(&dx.hands.pack());
            enough(&few, &dx.hands.carried()) && enough(&all_s, &all)
        };
        let mut ok = false;
        for round in 0..2 {
            let t0 = dx.now();
            let here = whole && !begun && round == 0;
            if here && !ready(dx) {
                // nothing to unpack here: to the chests
            } else {
                let ask = if whole && (here || round == 1) {
                    &next
                } else {
                    &now_s
                };
                let mut body = Body {
                    hands: &dx.hands,
                    mover: &mut *mv,
                    cancel: dx.cancel_fn(&dx.cancel),
                    log: &*dx.crew.log,
                    temp: temp.clone(),
                };
                let r = src.refill(&mut body, &[ask], &later, board.off).await;
                if let Err(e) = &r {
                    dx.say(&format!("sweep: {} refill: {e}", dx.name));
                }
                ok = if whole && !begun {
                    ready(dx)
                } else {
                    enough(&now_s, &dx.hands.carried())
                        || whole && enough(&few, &dx.hands.carried())
                };
            }
            let t1 = dx.now();
            lk(&self.st).refill += t1 - t0;
            if ok || round == 1 || dx.is(&dx.cancel) {
                break;
            }
            let group = if whole && lk(&self.st).short_all.keys().any(|k| k.0 == i) {
                // it came back short once: nothing else takes its slots this time
                vec![all_s.clone()]
            } else {
                self.group(dx, board, if whole { &all_s } else { &now_s }, room)
            };
            let list: Vec<&Stroke> = group.iter().collect();
            if whole {
                let ids: HashSet<u32> = group.iter().map(|s| s.id).collect();
                let of = |k: &usize| ids.contains(&board.plan.strokes[*k].id);
                board.fetched(
                    &dx.name,
                    board.unfinished().into_iter().filter(of).collect(),
                );
                if let Some(b) = lk(&self.st).bots.get_mut(&dx.name) {
                    b.laden = true;
                }
                self.down(dx, mv).await;
            }
            let r = {
                let mut body = Body {
                    hands: &dx.hands,
                    mover: &mut *mv,
                    cancel: dx.cancel_fn(&dx.cancel),
                    log: &*dx.crew.log,
                    temp: temp.clone(),
                };
                src.fetch(&mut body, &list).await
            };
            self.share(dx);
            let t2 = dx.now();
            lk(&self.st).fetch += t2 - t1;
            progress_now(dx);
            if let Err(e) = &r {
                dx.say(&format!("sweep: {} fetch: {e}", dx.name));
            }
        }
        let mut give = None;
        // not all of it to be had: what is there is placed as long as the next slice can be
        // (a lane not begun yet waits for all of it: who leaves it half way seldom gets back in; after some trips in vain it begins anyway)
        let tried = {
            let all = kit::carried_all(&dx.hands.pack());
            let mut st = lk(&self.st);
            let need = exact(&all_s);
            let mut t = 0;
            for (it, n) in &need {
                if whole && !begun && !ok && get(&all, it) < *n && !dx.is(&dx.cancel) {
                    let k = st.short_all.entry((i, it.clone())).or_default();
                    *k += 1;
                    t = t.max(*k);
                    if *k == 1 {
                        dx.say(&format!(
                            "sweep: {} stroke {}: {} of {n} {it}",
                            dx.name,
                            now_s.id,
                            get(&all, it)
                        ));
                    }
                }
            }
            t
        };
        ok = ok
            || (!whole || begun || tried == 0 || tried >= 2 * SHORTS)
                && enough(&next, &dx.hands.carried());
        let begins_short = ok && tried >= SHORTS;
        // an item that is somewhere in the stock, or in another bot's pack, is only slow to come
        let crew = crate::build::drive::ground::carried(dx);
        let there = |it: &str| {
            if get(&crew, it) > 0.0 {
                return true;
            }
            let d = dx.crew.depot.lock().unwrap_or_else(|e| e.into_inner());
            let on = |b: &crate::build::supply::BoxRef| {
                let b = b.lock().unwrap_or_else(|e| e.into_inner());
                b.holds.as_ref().is_some_and(|h| get(h, it) > 0.0)
            };
            d.iter().any(on)
        };
        {
            let have = dx.hands.carried();
            let now = dx.now();
            let mut st = lk(&self.st);
            let need = exact(&next);
            for (it, n) in &need {
                if get(&have, it) >= *n {
                    st.shorts.remove(it);
                } else if !ok && !dx.is(&dx.cancel) {
                    let k = st.shorts.entry(it.clone()).or_default();
                    *k += 1;
                    let n_short = *k;
                    let stock = st.stock.as_ref();
                    let has = there(it)
                        || stock
                            .is_some_and(|s| s.lock().unwrap_or_else(|e| e.into_inner()).has(it));
                    if n_short >= if has { 5 * SHORTS } else { SHORTS } {
                        if !has && setup.kit.is_none() && st.looked.insert(it.clone()) {
                            // somebody may have filled a chest since it was read
                            st.shorts.remove(it);
                            if let Some(s) = &st.stock {
                                s.lock().unwrap_or_else(|e| e.into_inner()).doubt();
                            }
                        } else {
                            give = Some(it.clone());
                        }
                    }
                }
            }
            if let Some(b) = st.bots.get_mut(&dx.name) {
                b.kit = src.stats();
                b.src = Some(src);
            }
            if !ok && give.is_none() && !dx.is(&dx.cancel) {
                // another stroke first: this one kept the whole crew walking for it, one bot after the other
                st.noway.entry(i).or_insert((0, now, 0.0)).2 = now + SHORT_MS;
                board.park(i, true);
            }
        }
        if begins_short {
            dx.say(&format!(
                "sweep: {} stroke {} begins without all of its items",
                dx.name, now_s.id
            ));
        }
        if let Some(it) = give {
            dx.say(&format!(
                "sweep: stroke {} goes to the rest: no {it} to be had",
                now_s.id
            ));
            board.give_up(i, &format!("no {it}"));
            self.rev.fetch_add(1, Relaxed);
        }
        ok
    }

    /// This bot's source of items, the one it has or a new one.
    fn source(&self, dx: &Dx, setup: &Setup) -> Box<dyn Source> {
        let src = lk(&self.st)
            .bots
            .get_mut(&dx.name)
            .and_then(|b| b.src.take());
        src.unwrap_or_else(|| match &setup.kit {
            Some(f) => f(),
            None => {
                let stock = self.stock(dx);
                let mut b = Boxes::new(stock, &dx.name);
                let job = dx.crew.job();
                let t = &job.f.t;
                b.shelf = Some(kit::Shelf {
                    depot: dx.crew.depot.clone(),
                    lo: t.bx,
                    hi: [0, 1, 2].map(|k| t.bx[k] + t.size[k] - 1),
                });
                Box::new(b)
            }
        })
    }
    fn does(&self, dx: &Dx, what: &str) {
        let now = dx.now();
        if let Some(b) = lk(&self.st).bots.get_mut(&dx.name) {
            if b.doing.0 != what {
                b.doing = (what.to_string(), now);
            }
        }
    }
    /// What strokes left over in this bot's pack, all but `want`, back into the stock: wherever there is room.
    pub async fn stow(&self, dx: &Dx, mv: &mut Mover<DriveHooks>, want: &kit::Short) {
        let Some(setup) = self.setup.get() else {
            return;
        };
        self.does(dx, "puts leftovers away");
        let t0 = dx.now();
        let mut src = self.source(dx, setup);
        self.tell(dx, &mut *src);
        self.down(dx, mv).await;
        {
            let mut body = Body {
                hands: &dx.hands,
                mover: &mut *mv,
                cancel: dx.cancel_fn(&dx.cancel),
                log: &*dx.crew.log,
                temp: dx.crew.job().temp_item.clone(),
            };
            src.stow(&mut body, want).await;
        }
        self.share(dx);
        let t1 = dx.now();
        let mut st = lk(&self.st);
        st.fetch += t1 - t0;
        if let Some(b) = st.bots.get_mut(&dx.name) {
            b.laden = false;
            b.kit = src.stats();
            b.src = Some(src);
        }
    }
    /// What `src` must know before it puts leftovers away: the chests the crew cannot use, and the items in the pack this bot still has to put
    /// into containers (some slots of them, so that a container out of reach does not take the strokes' room). The slots of those.
    fn tell(&self, dx: &Dx, src: &mut dyn Source) -> f64 {
        const SLOTS: f64 = 6.0;
        let out: Vec<[i32; 3]> = {
            let l = crate::build::drive::chests::out(dx);
            l.into_iter().map(|c| [c.0, c.1, c.2]).collect()
        };
        if let Some(s) = &lk(&self.st).stock {
            s.lock().unwrap_or_else(|e| e.into_inner()).shut(&out);
        }
        let mut goals = lk(&self.st)
            .bots
            .get(&dx.name)
            .map_or_else(BTreeSet::new, |b| b.cont.clone());
        let have = dx.hands.carried();
        let (mut keep, mut slots) = (Counts::new(), 0.0);
        {
            let bot = dx.io.bot();
            let job = dx.crew.job();
            goals.retain(|&g| {
                let g = &job.t.contents[g];
                !job.contents_done.contains(&g.k) && !job.parked.has(&g.k)
            });
            for &g in &goals {
                let g = &job.t.contents[g];
                if get(&have, &g.item) < get(&keep, &g.item) + g.count {
                    continue;
                }
                let mut more = keep.clone();
                bump(&mut more, &g.item, g.count);
                let n: f64 = more
                    .iter()
                    .map(|(k, n)| (n / supply::stack_of_bot(&bot, k).max(1.0)).ceil())
                    .sum();
                if n <= SLOTS {
                    (keep, slots) = (more, n);
                }
            }
        }
        if let Some(b) = lk(&self.st).bots.get_mut(&dx.name) {
            b.cont = goals;
        }
        src.spare(keep);
        slots
    }
    /// This bot's trip brings the items of containers' goals `gis`.
    fn fetches(&self, dx: &Dx, gis: &[usize]) {
        if let Some(b) = lk(&self.st).bots.get_mut(&dx.name) {
            b.cont.extend(gis);
        }
    }
    /// The ordinary builder has changed the chest at `c`: the strokes' index of it is old.
    pub fn touched(&self, c: Cell) {
        if let Some(s) = &lk(&self.st).stock {
            let mut s = s.lock().unwrap_or_else(|e| e.into_inner());
            s.touched([c.0, c.1, c.2]);
        }
    }
    /// What the strokes' trips saw in the chests into the ordinary builder's index: two indexes that do not know of each other each call
    /// missing what the other has put away.
    fn share(&self, dx: &Dx) {
        let Some(stock) = lk(&self.st).stock.clone() else {
            return;
        };
        let holds = stock.lock().unwrap_or_else(|e| e.into_inner()).holds();
        let mut ds = dx.crew.ds();
        for (at, h, seen) in holds {
            if let Some(x) = ds.sites.iter_mut().find(|x| x.cell() == at) {
                if seen > x.holds_at {
                    x.holds_all = Some(h);
                    x.holds_at = seen;
                }
            }
        }
    }

    /// From a lane high up down to open ground first: the search of the whole way to the chests runs out of cells up there.
    async fn down(&self, dx: &Dx, mv: &mut Mover<DriveHooks>) {
        const FAR: i32 = 60;
        let ground = dx.crew.job().f.t.bx[1];
        let p = crate::build::drive::bot::pos(&dx.io.bot());
        let f = [p[0], p[1], p[2]].map(|v| v.floor() as i32);
        if f[1] <= ground + 3 {
            return;
        }
        // out of a lane half done the blocks to stand on go into what is not built yet
        let hold = lk(&self.st).hold.clone();
        if let Some(h) = hold.as_ref().filter(|h| !h.board.holds(&dx.name)) {
            // (the stroke it had is somebody else's by now)
            h.runs(&dx.name, None);
        }
        let _off = Climbing(hold.as_deref(), &dx.name);
        let mut ok = GotoResult::default();
        for how in [Climb::Lanes, Climb::Cells] {
            if let Some(h) = &hold {
                h.climb(&dx.name, Some(how));
            }
            let mut g = Box::new(move |cx: &mut GoalCx<'_>, x: i32, y: i32, z: i32| {
                // (nothing over it: the way off is not through what is being built)
                y == ground && {
                    let mut memo = ViewMemo::default();
                    let mut v = cx.view(&mut memo);
                    (2..30).step_by(3).all(|h| v.free(x, y + h, z))
                }
            });
            let drop = if dx.io.bot().session.state.health.unwrap_or(0.0) >= 18.0 {
                12.0
            } else {
                6.0
            };
            let bx = [
                f[0] - FAR,
                ground - 1,
                f[2] - FAR,
                f[0] + FAR,
                f[1] + 6,
                f[2] + FAR,
            ]
            .map(f64::from);
            mv.purpose = "down";
            ok = mv
                .goto(
                    [f[0], ground, f[2]],
                    GotoOpts {
                        goal: Some(&mut *g),
                        cancel: dx.cancel.c.clone(),
                        tries: 2,
                        max_nodes: 120_000.0,
                        max_drop: Some(drop),
                        bx: Some(bx),
                        ..GotoOpts::default()
                    },
                )
                .await;
            if ok.ok || !ok.why.as_deref().is_some_and(|w| w.contains("no plan")) {
                break;
            }
        }
        if !ok.ok {
            dx.say(&format!(
                "sweep: {} finds no way down from {f:?}: {}",
                dx.name,
                ok.why.unwrap_or_default()
            ));
        }
    }

    /// The strokes a trip is for: this one and the free ones after it, as many as `room` pack slots hold loose and this bot's share, and
    /// blocks to climb with.
    fn group(&self, dx: &Dx, board: &Board, first: &Stroke, room: f64) -> Vec<Stroke> {
        let mut out = vec![first.clone()];
        // in the order the board hands them out to a bot at the end of this one
        let cell = |s: &Stroke, p: i32| match s.axis {
            Axis::X => [p, s.feet[0], s.feet[1]],
            Axis::Z => [s.feet[1], s.feet[0], p],
        };
        let end = cell(first, first.to);
        let slots_of = |l: &[Stroke]| -> f64 {
            let b = dx.io.bot();
            let w = kit::wants(&l.iter().collect::<Vec<_>>());
            w.iter()
                .map(|(k, n)| (n / supply::stack_of_bot(&b, k).max(1.0)).ceil())
                .sum()
        };
        let mut open: Vec<((u16, bool, i32), usize)> = board
            .open()
            .into_iter()
            .filter(|&k| board.plan.strokes[k].id != first.id)
            .map(|k| {
                let s = &board.plan.strokes[k];
                let c = cell(s, s.from);
                let d = (0..3).map(|a| (c[a] - end[a]).abs()).sum();
                ((s.level, s.bundle != first.bundle, d), k)
            })
            .collect();
        open.sort_unstable();
        for (_, k) in open.into_iter().take(16) {
            let s = &board.plan.strokes[k];
            let left = lk(&self.st).left.get(&k).map(|l| only(s, l));
            out.push(left.unwrap_or_else(|| s.clone()));
            if slots_of(&out) > room {
                out.pop();
                break;
            }
        }
        // what the containers of these strokes hold, if it can be put in as soon as they stand
        let goals: Vec<usize> = {
            let job = dx.crew.job();
            if job.t.contents_at.is_empty() {
                Vec::new()
            } else {
                let o = board.off;
                let mut v: Vec<usize> = out
                    .iter()
                    .flat_map(cells_of)
                    .filter_map(|(c, _)| {
                        job.t
                            .contents_at
                            .get(&(c[0] + o[0], c[1] + o[1], c[2] + o[2]))
                    })
                    .flatten()
                    .copied()
                    .filter(|&g| {
                        !job.contents_done.contains(&job.t.contents[g].k)
                            && job.contents_wait(g, &mut |_| None).is_none()
                    })
                    .collect();
                v.sort_unstable();
                v.dedup();
                v
            }
        };
        // (only into slots the strokes leave free: a lane does not begin before all of its items are there)
        let free = (room - slots_of(&out)).min(4.0);
        if let Some(s) = self.items_for(dx, first, &goals, free) {
            self.fetches(dx, &goals);
            out.push(s);
        }
        if let (Some(t), Some(k)) = (dx.crew.job().temp_item.clone(), first.clicks.first()) {
            let mut s = first.clone();
            (s.from, s.to, s.period) = (0, CLIMB - 1, 1);
            s.items = vec![t];
            s.clicks = vec![Click {
                item: 0,
                phase: 0,
                ..k.clone()
            }];
            out.push(s);
        }
        out
    }

    /// The strokes are over: what they left is the ordinary builder's, the plan's temporary blocks are taken away like any other.
    fn close(&self, dx: &Dx, why: &str) {
        if self.closing.swap(true, SeqCst) {
            return;
        }
        let (board, hold) = {
            let mut st = lk(&self.st);
            st.phase = Phase::Closed;
            (st.board.clone(), st.hold.clone())
        };
        self.rev.fetch_add(1, Relaxed);
        if let Some(h) = &hold {
            h.mode.store(OFF, SeqCst);
        }
        if let Some(b) = &board {
            let total = b.plan.strokes.len();
            let left = b.unfinished();
            for i in &left {
                b.give_up(*i, why);
            }
            let rest = b.rest();
            let ex: Vec<String> = rest
                .iter()
                .take(8)
                .map(|(c, w)| format!("{},{},{} {w}", c[0], c[1], c[2]))
                .collect();
            dx.say(&format!(
                "sweep: {why}: {} of {total} strokes run, {} of their cells go to the rest{}{}",
                total - left.len(),
                rest.len(),
                if ex.is_empty() { "" } else { ": " },
                ex.join("; ")
            ));
        }
        let mut job = dx.crew.job();
        job.f.hold = None;
        for (_, e) in job.f.ledger.map.iter_mut() {
            if &*e.by == OWNER {
                e.how = Arc::from("temp");
            }
        }
        job.orphan_of(OWNER, "has run its strokes");
        job.far_temps = true;
        job.ok_at = job.ms();
        job.stage = Stage::Survey;
    }

    /// Says a stretch without a new cell: once a minute while it lasts, and its end.
    fn flow(&self, dx: &Dx, st: &mut State, b: &Board) {
        let now = dx.now();
        let f = b.stats.flow(now);
        if f.at <= 0.0 {
            return;
        }
        let game = |t: f64| (t - st.born) / 1000.0;
        let line = |from: f64, to: f64, what: &str| {
            dx.say(&format!(
                "[no new cell] {:.0} s, game {:.0} to {:.0} s: {what}",
                (to - from) / 1000.0,
                game(from),
                game(to)
            ));
        };
        let (from, to) = f.ended;
        if to - from > STALL_MS && (st.said.0 < from || st.said.0 == from && st.said.1 < to) {
            line(from, to, "over");
            st.said = (from, to);
        }
        let since = if st.said.0 == f.at { st.said.1 } else { f.at };
        if now - since > STALL_MS {
            let mut who: Vec<(&String, &BotSt)> = st.bots.iter().collect();
            who.sort_by_key(|e| e.0);
            let who: Vec<String> = who
                .iter()
                .map(|(n, s)| format!("{n} {} ({:.0} s)", s.doing.0, (now - s.doing.1) / 1000.0))
                .collect();
            line(f.at, now, &format!("{}; {}", who.join(", "), b.waiting()));
            st.said = (f.at, now);
        }
    }

    /// The job's stats and time table.
    fn stats(&self, dx: &Dx) {
        let mut st = lk(&self.st);
        let Some(b) = st.board.clone() else { return };
        let v = |a: &AtomicU64| a.load(Relaxed);
        let placed = v(&b.stats.placed);
        let new = placed - st.flushed;
        st.flushed = placed;
        if st.phase == Phase::Strokes {
            let other = (dx.crew.job().stat("placed") + new as f64 - placed as f64).max(0.0);
            b.stats.other.store(other as u64, Relaxed);
            self.flow(dx, &mut st, &b);
        }
        let longest = b.stats.longest();
        let mut kits = kit::Stats::default().all();
        for k in st.bots.values() {
            for (sum, one) in kits.iter_mut().zip(k.kit.all()) {
                sum.1 += one.1;
            }
        }
        let given = b.given(st.given);
        st.given += given.len();
        let gaps = v(&b.stats.wait_ticks) as f64 * 50.0;
        let times = [
            ("sweepRun", v(&b.stats.run_ticks) as f64 * 50.0 - gaps),
            ("sweepWait", gaps + st.wait),
            ("sweepFetch", st.fetch),
            ("sweepRefill", st.refill),
            ("sweepBetween", v(&b.stats.between_ticks) as f64 * 50.0),
            ("sweepRest", st.rest),
        ];
        drop(st);
        for g in given.iter().filter(|g| g.class != "closed") {
            dx.say(&format!(
                "sweep: stroke {} given up ({}), {} cells in {:?}..{:?} go to the rest: {}",
                g.stroke, g.class, g.cells, g.lo, g.hi, g.why
            ));
        }
        let total = b.plan.strokes.len();
        let done = total - b.unfinished().len();
        let mut job = dx.crew.job();
        if new > 0 {
            stat_add(&mut job, "placed", new as f64);
        }
        for g in &given {
            let mut v = match job.stats.get(&"sweepGivenUp".to_string()) {
                Some(Json::Obj(v)) => v.clone(),
                _ => Vec::new(),
            };
            match v.iter_mut().find(|e| e.0 == g.class) {
                Some((_, Json::Num(n))) => *n += 1.0,
                _ => v.push((g.class.into(), Json::Num(1.0))),
            }
            stat_set(&mut job, "sweepGivenUp", Json::Obj(v));
        }
        let rest = (job.stat("placed") - placed as f64).max(0.0);
        stat_set(&mut job, "sweepPlaced", Json::Num(placed as f64));
        stat_set(&mut job, "restPlaced", Json::Num(rest));
        stat_set(
            &mut job,
            "sweepStrokes",
            Json::Str(format!("{done}/{total}")),
        );
        stat_set(
            &mut job,
            "longestStallS",
            Json::Num((longest / 1000.0).round()),
        );
        for (k, n) in b.stats.all() {
            // (these two are there already, the builder's and as done/total)
            if k != "placed" && k != "strokes" {
                let k = format!("sweep{}{}", k[..1].to_uppercase(), &k[1..]);
                stat_set(&mut job, &k, Json::Num(n as f64));
            }
        }
        for (k, n) in kits {
            stat_set(&mut job, k, Json::Num(f64::from(n)));
        }
        for (k, ms) in times {
            job.time.set(k.to_string(), ms.max(0.0));
        }
    }
}

/// A bot on its way to a stroke: its leave to climb ends with the run.
struct Climbing<'a>(Option<&'a Hold>, &'a str);
impl Drop for Climbing<'_> {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            h.climb(self.1, None);
        }
    }
}

/// The blueprint's cells the strokes build, one line per stroke and lane (`id along y c: positions`), for scripts/sim/sweep_wrong.py: which
/// of the server's wrong cells are the strokes' and which the rest's.
fn stroke_cells(p: &Plan, temps: &HashSet<[i32; 3]>) -> Vec<String> {
    let mut out = Vec::new();
    for s in &p.strokes {
        let mut lanes: std::collections::BTreeMap<(i32, i32), Vec<i32>> = Default::default();
        for (c, _) in cells_of(s).filter(|(c, _)| !temps.contains(c)) {
            let (a, b) = match s.axis {
                Axis::X => (c[0], c[2]),
                Axis::Z => (c[2], c[0]),
            };
            lanes.entry((c[1], b)).or_default().push(a);
        }
        for ((y, c), at) in lanes {
            let at: Vec<String> = at.iter().map(i32::to_string).collect();
            out.push(format!("{} {:?} {y} {c}: {}", s.id, s.axis, at.join(",")));
        }
    }
    out
}

/// What stands around the start of stroke `i` (for the log when no way leads there): per cell of its first three steps from one behind, the
/// floor level of the lane and one cell to each side: the block, `c` a cell of an open stroke, `C` of one being run, `l` / `L` the same for lanes.
fn around(h: &Hold, bot: &crate::bot::Bot, i: usize, from: i32) -> String {
    let s = &h.board.plan.strokes[i];
    let o = h.board.off;
    let mut out = format!("around the start ({:?}):", s.floor);
    for k in -2..2 {
        for dc in -1..2 {
            let (p, y, c) = (from + k * i32::from(s.dir), s.feet[0] - 1, s.feet[1] + dc);
            let w = match s.axis {
                Axis::X => (o[0] + p, o[1] + y, o[2] + c),
                Axis::Z => (o[0] + c, o[1] + y, o[2] + p),
            };
            let cells = h.cells.get(&w).map_or(&[][..], |v| v);
            out += &format!(
                " {}{}{}{}{}",
                block_at(bot, w.0, w.1, w.2).map_or("?".into(), |b| S::bare(&b.name).to_string()),
                if h.open_cell(w) { ":c" } else { "" },
                if cells.iter().any(|&i| h.board.is_taken(i as usize)) {
                    ":C"
                } else {
                    ""
                },
                if h.open_lane(w, -1, 2) { ":l" } else { "" },
                if h.lane(w, -1, 2, &|i| h.board.is_taken(i)) {
                    ":L"
                } else {
                    ""
                },
            );
        }
        out.push(';');
    }
    out
}

fn get(c: &kit::Short, it: &str) -> f64 {
    c.iter().find(|e| e.0 == it).map_or(0.0, |e| e.1)
}
/// Item and count of a stroke without the kit's spare 2 %.
fn exact(s: &Stroke) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    for (_, k) in cells_of(s) {
        let Some(it) = s.items.get(usize::from(k.item)) else {
            continue;
        };
        match out.iter_mut().find(|e| e.0 == *it) {
            Some(e) => e.1 += 1.0,
            None => out.push((it.clone(), 1.0)),
        }
    }
    out
}
/// The beginning of a stroke: as many whole periods as `slots` pack slots hold the items of (stack size `size`), one period at least.
fn part(s: &Stroke, slots: f64, size: &dyn Fn(&str) -> f64) -> Stroke {
    let mut per_item = vec![0.0; s.items.len()];
    for k in &s.clicks {
        if let Some(n) = per_item.get_mut(usize::from(k.item)) {
            *n += 1.0;
        }
    }
    let sizes: Vec<f64> = s.items.iter().map(|i| size(i).max(1.0)).collect();
    let fits = |n: f64| {
        // the kit's spare 2 %
        let need = per_item.iter().zip(&sizes);
        need.map(|(k, z)| ((k * n * 1.02).ceil() / z).ceil())
            .sum::<f64>()
            <= slots
    };
    let per = i32::from(s.period.max(1));
    let all = ((s.to - s.from).abs() + per) / per;
    let mut n = 1;
    while n < all && fits(f64::from(n + 1)) {
        n += 1;
    }
    let mut o = s.clone();
    if (s.to - s.from).abs() >= n * per {
        o.to = s.from + i32::from(s.dir.signum()) * (n * per - 1);
    }
    o
}
/// Can a second run bring none of the cells the first one left? They want a block beside them that is no cell of the stroke (one that waits for
/// another cell of it has that one in the list, with another reason), or hold a wrong block: the same run of 30 s again, with the same end.
fn hopeless(left: &[([i32; 3], String)]) -> bool {
    left.iter()
        .all(|c| c.1.starts_with("no block beside it") || c.1.starts_with(WRONG))
}
/// `s` with the clicks of the cells `left` only: one period as long as the stroke.
fn only(s: &Stroke, left: &HashSet<[i32; 3]>) -> Stroke {
    let n = (s.to - s.from).abs() + 1;
    let per = u16::try_from(n).unwrap_or(u16::MAX);
    let mut o = s.clone();
    o.clicks = cells_of(s)
        .filter(|(c, _)| left.contains(c))
        .map(|(c, k)| {
            let p = match s.axis {
                Axis::X => c[0],
                Axis::Z => c[2],
            };
            Click {
                phase: p.rem_euclid(i32::from(per)) as u16,
                ..k.clone()
            }
        })
        .collect();
    o.period = per;
    o
}
/// What is left of `s` begins [`BEHIND`] cells earlier, but not before the stroke `all` does.
fn step_back(s: &mut Stroke, all: &Stroke) {
    let d = i32::from(s.dir.signum());
    s.from -= d * ((s.from - all.from) * d).clamp(0, BEHIND);
}
/// Does the pack hold a stroke's items (loose)?
fn enough(s: &Stroke, have: &kit::Short) -> bool {
    exact(s).iter().all(|(it, n)| get(have, it) >= *n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Region A1, first run: strokes asked for `redstone_wire`, which is no item.
    #[test]
    fn strokes_ask_for_items_not_blocks() {
        let mut t = String::from("AIPSWEEP 1\nsize 9 4 9\nbots 1\ntemp dirt\nstroke 1 0 0 X 1 0 8 1 1 0 1 ground 3 3 3 0\nitems redstone_wire redstone_torch redstone_wall_torch\nstate redstone_wire -\nstate redstone_torch -\nstate redstone_wall_torch -\n");
        for k in 0..3 {
            t += &format!("click 0 2 {k} 2 {k} {k} 1 0.5 0 0.5 0 0 0 0,-1,0\n");
        }
        let mut p = text::read(&(t + "end\n")).expect("plan");
        let s = &mut p.strokes[0];
        as_items(s);
        assert_eq!(s.items, ["redstone", "redstone_torch"]);
        let k: Vec<u8> = s.clicks.iter().map(|k| k.item).collect();
        assert_eq!(k, [0, 1, 1]);
    }

    /// Region A1: the access column of a finished stroke closed the end of the lane under it for the rest of the run.
    #[test]
    fn an_access_column_is_free_when_the_strokes_over_it_are_done() {
        let mut t = String::from("AIPSWEEP 1\nsize 9 9 3\nbots 1\ntemp dirt\n");
        for (id, y) in [(1, 6), (2, 3)] {
            t += &format!(
                "stroke {id} 0 0 X 1 1 8 {y} 1 0 1 own 1 1 1 0\nitems stone\nstate stone -\n"
            );
            t += &format!("click 0 1 {} 1 0 0 1 0.5 1 0.5 0 0 0 e\n", y - 1);
        }
        for y in 0..6 {
            t += &format!("temp-cell 0 {y} 1\n");
        }
        let b = Arc::new(Board::new(
            text::read(&(t + "end\n")).expect("plan"),
            [10, 60, 20],
            Vec::new(),
        ));
        let h = Hold::new(b.clone());
        let used = |h: &Hold| (0..6).filter(|y| h.in_use((10, 60 + y, 21))).count();
        assert_eq!(used(&h), 6);
        b.give_up(0, "");
        assert_eq!(used(&h), 3, "what is over the lower lane's floor is free");
        assert!(h.loose_temp((10, 63, 21), "dirt") && !h.loose_temp((10, 62, 21), "dirt"));
        b.give_up(1, "");
        assert_eq!(used(&h), 0);
    }

    /// Region A1, observers one cell too low: the sticky piston under them fired while the slice was built and pulled them down.
    #[test]
    fn what_a_piston_can_pull_comes_late() {
        let st = |n: &str, p: &[(&str, &str)]| PState {
            name: n.into(),
            props: p.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect(),
        };
        let mut blocks = Vec::new();
        for x in 0..6 {
            for (y, s) in [(0, 1), (2, 2)] {
                blocks.push(BpBlock {
                    x,
                    y,
                    z: 0,
                    s,
                    nbt: None,
                });
            }
        }
        let bp = Blueprint {
            size: [6, 4, 2],
            palette: vec![
                st("air", &[]),
                st("sticky_piston", &[("facing", "up"), ("extended", "false")]),
                st("observer", &[("facing", "south"), ("powered", "false")]),
            ],
            blocks,
            entities: Vec::new(),
            data_version: 0,
            offset: None,
        };
        let t = Target::new(&bp, [10, 64, 20]).expect("target");
        let p = text::read(
            "AIPSWEEP 1\nsize 6 4 2\nbots 1\ntemp dirt\nstroke 1 0 0 X 1 0 5 1 1 0 1 ground 2 2 2 0\nitems sticky_piston observer\n\
state sticky_piston facing=up\nstate observer facing=south\nclick 0 1 0 0 0 0 1 0.5 0 0.5 0 0 0 e\nclick 0 1 2 0 1 1 1 0.5 0 0.5 0 0 0 e\nend\n",
        )
        .expect("plan");
        let leads = |floor: (Axis, i32, i32)| -> Vec<i16> {
            let mut s = p.strokes[0].clone();
            pulled_last(&t, &mut s, &HashSet::from([floor]));
            s.clicks.iter().map(|k| k.lead).collect()
        };
        assert_eq!(leads((Axis::X, 0, 1)), [1, -2]);
        // it is the floor of a lane: in time, or the body stands still before it
        assert_eq!(leads((Axis::X, 2, 0)), [1, 1]);
    }

    #[test]
    fn a_long_stroke_is_supplied_in_parts() {
        let mut t = String::from("AIPSWEEP 1\nsize 400 4 9\nbots 1\ntemp dirt\nstroke 1 0 0 X -1 399 0 1 1 1 2 built 1 1 8 0\nitems stone\nstate stone -\n");
        for k in 0..8 {
            t += &format!(
                "click {} 2 {} 2 0 0 1 0.5 0 0.5 0 0 0 0,-1,0\n",
                k % 2,
                k / 2
            );
        }
        let p = text::read(&(t + "end\n")).expect("plan");
        let s = &p.strokes[0];
        let a = part(s, 20.0, &|_| 64.0);
        // 1280 blocks with the spare 2 %
        assert_eq!((a.from, a.to), (399, 88));
        assert_eq!(exact(&a), vec![("stone".to_string(), 1248.0)]);
        // a stack of one (a shulker box) takes a slot each
        assert_eq!(part(s, 20.0, &|_| 1.0).to, 396);
        let b = part(s, 0.0, &|_| 64.0);
        assert_eq!((b.from, b.to), (399, 398));
        let mut c = s.clone();
        c.from = 5;
        assert_eq!(part(&c, 20.0, &|_| 64.0).to, 0);
        let why = |w: &str| ([0, 0, 0], w.to_string());
        let none = [why("no block beside it (air)"), why("wrong block (chest)")];
        assert!(hopeless(&none));
        assert!(!hopeless(&[
            none[0].clone(),
            why("a body in the cell (air)")
        ]));
        // a second run asks for the items of the cells the first one left, not for the whole stroke again
        let all: Vec<[i32; 3]> = cells_of(s).map(|c| c.0).collect();
        let two: HashSet<[i32; 3]> = [all[7], all[900]].into();
        let o = only(s, &two);
        assert_eq!(cells_of(&o).map(|c| c.0).collect::<HashSet<_>>(), two);
        assert_eq!(exact(&o), vec![("stone".to_string(), 2.0)]);
        assert_eq!(kit::need(&[&o]), vec![("stone".to_string(), 3)]);
        // the cells behind the body count, as far as a click reaches and the stroke goes
        step_back(&mut c, s);
        assert_eq!(c.from, 5 + BEHIND);
        c.from = 397;
        step_back(&mut c, s);
        assert_eq!(c.from, 399);
    }
}
