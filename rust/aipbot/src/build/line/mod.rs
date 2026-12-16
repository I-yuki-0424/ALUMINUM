//! The line executor (TASK-20261212-097, docs/proposed/build-order/unit-line.md): the owner's pipeline of 2026-12-12. The order planner
//! (`build/sequence`) cuts the blueprint into one area per bot and orders every step before work starts; each bot takes its area, fetches
//! its kit in the order the items are first built, then works its queue: stand where the next blocks are in reach, look, click, read the
//! block back, next step. No claims, parks, tours or pool; one shared progress counter per area (the seam waits read it), no job-wide lock
//! on the placing path (the job's stats are flushed every few seconds).
//!
//! Selected by `BUILD_PLAN`: a plan file (`aipbot sequence static <bp> --areas N --out plan.txt`, AIPORDER 1 or 2), or `auto` (the host
//! runs the planner on the job's .litematic at the start, one area per crew member). Unset: the old drive (`build/drive`) runs unchanged.
//!
//! - `plan`: the reader (versions 1 and 2), `kit`: the kit's item list (pure), `exec`: one bot's drive.

pub mod exec;
pub mod kit;
pub mod plan;

use crate::build::drive::Crew;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// `BUILD_PLAN` (empty or `0`: not selected).
pub fn selected() -> Option<String> {
    std::env::var("BUILD_PLAN")
        .ok()
        .filter(|v| !v.is_empty() && v != "0")
}

/// The crew's counters (read by the flush into the job's stats).
#[derive(Default)]
pub struct Stats {
    pub placed: AtomicU64,
    /// the cell already held the wanted block
    pub already: AtomicU64,
    pub removed: AtomicU64,
    /// temporary blocks and rails set
    pub temps: AtomicU64,
    /// skipped: no stock, no way to place it, kinds not done yet (bucket, fill)
    pub no_stock: AtomicU64,
    pub no_way: AtomicU64,
    pub not_done: AtomicU64,
    pub seam_waits: AtomicU64,
    pub stances: AtomicU64,
    pub trips: AtomicU64,
    /// lazy temporaries never needed (their removal step came first)
    pub lazy_dropped: AtomicU64,
    /// skip lines logged
    pub logged: AtomicU64,
    /// walks that failed in strict travel and went on with the mover's own pillars, bridges and digs of non-plan blocks; and the
    /// plan's T steps placed by a jump from the cell itself
    pub free_walks: AtomicU64,
    pub jumps: AtomicU64,
    /// skipped steps done by a later pass / failed tries of those passes
    pub retried: AtomicU64,
    /// blocks given back to the chests after a trip (more than the rest of the area uses)
    pub returned: AtomicU64,
    pub retry_failed: AtomicU64,
    /// stances checked with the mover's own search (strict travel) before a walk; the ones it found no route to; steps where a later
    /// candidate than the best-scored one was taken because the better ones are unreachable (re-picks); steps skipped because no
    /// candidate with a face in sight is reachable (no walk made)
    pub reach_checks: AtomicU64,
    pub unreachable: AtomicU64,
    pub repicks: AtomicU64,
    pub no_reach: AtomicU64,
}

/// One build's plan and its shared progress.
pub struct Line {
    pub plan: plan::Plan,
    /// world cell of blueprint cell (0, 0, 0)
    pub off: [i32; 3],
    /// per area: how many of its steps are handled (done or recorded and skipped), in queue order
    pub done: Vec<AtomicU32>,
    /// per area: taken by a bot
    pub taken: Vec<AtomicBool>,
    pub members: Vec<String>,
    pub stats: Stats,
    /// a bot reads the supply now
    pub reading: AtomicBool,
    /// one bot at a time at the materials (BUILD_LINE_TRIPS=par lets them in together: the old behaviour)
    pub at_chest: AtomicBool,
    /// the items any place step of the plan puts (what a surplus return may give back; the tools and the rest of the pack stay)
    pub plan_items: std::sync::OnceLock<std::collections::HashSet<String>>,
    /// every skipped or failed step by reason (the table printed with the stats; no silent skip)
    pub reasons: Mutex<BTreeMap<String, u64>>,
    /// the reason of the latest skip (the step trace of BUILD_LINE_TRACE=1)
    pub last_why: Mutex<std::collections::HashMap<String, String>>,
    /// the bot clock (ms) of the last table line
    pub printed: AtomicU64,
}

impl Line {
    pub fn new(plan: plan::Plan, off: [i32; 3], members: Vec<String>) -> Line {
        let n = plan.areas.len();
        Line {
            done: (0..n).map(|_| AtomicU32::new(0)).collect(),
            taken: (0..n).map(|_| AtomicBool::new(false)).collect(),
            plan,
            off,
            members,
            stats: Stats::default(),
            reading: AtomicBool::new(false),
            at_chest: AtomicBool::new(false),
            plan_items: std::sync::OnceLock::new(),
            reasons: Mutex::new(BTreeMap::new()),
            last_why: Mutex::new(Default::default()),
            printed: AtomicU64::new(0),
        }
    }
    /// Count one skipped / failed step (or failed walk) under its reason.
    pub fn why(&self, bot: &str, why: &str) {
        crate::build::drive::lk(&self.last_why).insert(bot.to_string(), why.to_string());
        *crate::build::drive::lk(&self.reasons)
            .entry(why.to_string())
            .or_insert(0) += 1;
    }
    /// The reason table, largest first: `n x reason; ...`.
    pub fn table(&self) -> String {
        let mut v: Vec<(String, u64)> = crate::build::drive::lk(&self.reasons)
            .iter()
            .map(|(k, n)| (k.clone(), *n))
            .collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.iter()
            .map(|(k, n)| format!("{n} x {k}"))
            .collect::<Vec<_>>()
            .join("; ")
    }
    /// The area this bot works next: its own (its place among the members), then any area nobody took.
    pub fn take_area(&self, name: &str) -> Option<usize> {
        let own = self.members.iter().position(|m| m == name);
        let free = |a: usize| {
            self.taken[a]
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        };
        if let Some(a) = own.filter(|&a| a < self.taken.len()) {
            if free(a) {
                return Some(a);
            }
        }
        let start = self.members.len().min(self.taken.len());
        (start..self.taken.len()).chain(0..start).find(|&a| {
            (self.done[a].load(Ordering::SeqCst) as usize) < self.plan.areas[a].steps.len()
                && free(a)
        })
    }
    /// Area `b` has handled its steps 0..=i.
    pub fn reached(&self, b: u16, i: u32) -> bool {
        self.done
            .get(b as usize)
            .is_none_or(|d| d.load(Ordering::SeqCst) > i)
    }
    /// The world cell of a blueprint cell.
    pub fn world(&self, c: [i32; 3]) -> [i32; 3] {
        [c[0] + self.off[0], c[1] + self.off[1], c[2] + self.off[2]]
    }
}

struct Prep {
    crew: usize,
    members: Vec<String>,
    file: PathBuf,
    line: Option<Result<Arc<Line>, String>>,
}

fn reg() -> &'static Mutex<Vec<Prep>> {
    static R: OnceLock<Mutex<Vec<Prep>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Vec::new()))
}

fn key(crew: &Arc<Crew>) -> usize {
    Arc::as_ptr(&crew.job) as *const () as usize
}

/// The host's order of a drive (construct.rs `order_drive`): the crew's members and its .litematic, before the bots' drives start.
pub fn prepare(crew: &Arc<Crew>, members: &[String], file: PathBuf) {
    let k = key(crew);
    let mut r = crate::build::drive::lk(reg());
    match r.iter_mut().find(|p| p.crew == k) {
        Some(p) => {
            if p.line.is_none() {
                p.members = members.to_vec();
            }
        }
        None => r.push(Prep {
            crew: k,
            members: members.to_vec(),
            file,
            line: None,
        }),
    }
}

/// The crew's line, made once (the plan read or planned, the cells checked against the job's target).
pub fn line_of(crew: &Arc<Crew>, spec: &str) -> Result<Arc<Line>, String> {
    let k = key(crew);
    let mut r = crate::build::drive::lk(reg());
    let Some(p) = r.iter_mut().find(|p| p.crew == k) else {
        return Err("no plan prepared for this crew".into());
    };
    if p.line.is_none() {
        p.line = Some(make(crew, spec, &p.file, &p.members).map(Arc::new));
    }
    p.line.clone().unwrap_or_else(|| Err("no plan".into()))
}

/// A line over an already made plan (tests, and callers that hold the plan themselves).
pub fn install(crew: &Arc<Crew>, line: Line) -> Arc<Line> {
    let k = key(crew);
    let l = Arc::new(line);
    let mut r = crate::build::drive::lk(reg());
    r.retain(|p| p.crew != k);
    r.push(Prep {
        crew: k,
        members: l.members.clone(),
        file: PathBuf::new(),
        line: Some(Ok(l.clone())),
    });
    l
}

fn make(crew: &Arc<Crew>, spec: &str, file: &PathBuf, members: &[String]) -> Result<Line, String> {
    let temp = crew
        .temp_only
        .first()
        .cloned()
        .unwrap_or_else(|| "dirt".into());
    let plan = if spec == "auto" {
        let buf = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let bp = crate::work::jobs::litematic::read(&buf, false)
            .map_err(|e| format!("{}: {e:?}", file.display()))?;
        let m = crate::build::sequence::make(&bp, members.len().max(1), &temp);
        crew.say(&format!(
            "line: planned {} ({} areas for {} bots)",
            m.file.summary,
            m.file.areas.len(),
            members.len()
        ));
        plan::of_file(&m.file)
    } else {
        let text = std::fs::read_to_string(spec).map_err(|e| format!("{spec}: {e}"))?;
        plan::read(&text)?
    };
    let off = crew.job().t.bx;
    // the plan's cells are the target's: every place step on a cell the target fills
    let (mut n, mut bad) = (0usize, 0usize);
    {
        let job = crew.job();
        for s in plan
            .areas
            .iter()
            .flat_map(|a| &a.steps)
            .filter(|s| s.kind == b'P')
        {
            n += 1;
            let w = [s.c[0] + off[0], s.c[1] + off[1], s.c[2] + off[2]];
            if job
                .t
                .at(w[0], w[1], w[2])
                .is_none_or(|st| st.name.ends_with("air"))
            {
                bad += 1;
            }
        }
    }
    crew.say(&format!(
        "line: plan v{} with {} areas, {n} place steps, {bad} off the target, box at {},{},{}",
        plan.version,
        plan.areas.len(),
        off[0],
        off[1],
        off[2]
    ));
    if bad * 20 > n {
        return Err(format!(
            "the plan does not match the blueprint: {bad} of {n} place steps on no target cell"
        ));
    }
    Ok(Line::new(plan, off, members.to_vec()))
}
