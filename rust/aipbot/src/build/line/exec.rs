//! One bot of the line executor: its area's queue, step by step. The crew's mover walks (travel only), the drive's pump feeds the bot's
//! events, supply's trip fetches the kit; the rest is here.
//!
//! Per step: the seam waits (other areas' progress), then P/T/R: the wanted block in hand, a click from where the bot stands if a face is in
//! sight, else a walk to the stance that reaches this step and most of the next ones (the plan's own stance first, toward the area's middle
//! on ties), the click, the block read back. U/Q: the temporary block broken. A step that cannot be done is retried once from another
//! stance, then recorded and skipped: never parked on a timer. B and F are recorded as not done (not ported yet).

use super::kit;
use super::plan::Step;
use super::Line;
use crate::build::drive::bot as B;
use crate::build::drive::feed::{FeedState, Pump, Pumped};
use crate::build::drive::hooks::{hands_of, Bw, DriveHooks};
use crate::build::drive::trips::supply_trip;
use crate::build::drive::{lk, stat_set, time_add, Crew, Dx, Tok};
use crate::build::mover::{bot_world, DigTool, GotoOpts, Mover, PathNode, ViewMemo};
use crate::build::place::{self, Station, WaysOpts};
use crate::build::state::{item_of, St};
use crate::build::supply::{self, Reach, Site, Walked};
use crate::nav::env::Step as NStep;
use crate::proto::json::Json;
use crate::skills::exec::Io;
use crate::skills::options::Rules;
use crate::skills::runner::Cancel;
use crate::work::ordmap::Counts;
use aipcore::crew::Move;
use std::future::Future;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// Eye reach for a click (survival 4.5, a little margin).
const REACH: f64 = 4.4;
/// The next steps a stance is scored on.
const AHEAD: usize = 8;
/// The candidate stances checked for a route (the mover's search) before a step is skipped as unreachable.
const REACH_TRIES: usize = 4;
/// A seam wait longer than this goes on (logged): another area's bot may be gone.
const SEAM_MS: f64 = 90_000.0;
/// The steps the kit list is made of (first-use order).
const KIT_SPAN: usize = 6000;

/// Bot-seconds by kind, flushed into the job's `time` table.
#[derive(Default)]
struct Tm {
    walk: f64,
    walk_up: f64,
    walk_down: f64,
    place: f64,
    trip: f64,
    dig: f64,
    /// waits for another area's steps
    seam: f64,
    /// time of steps that ended skipped, less the walks / trips / seam waits inside them
    failed: f64,
    /// time of steps that ended well, less the named parts: nothing names it (the target is under 5 % of all bot time)
    other: f64,
    /// bot time inside steps (all) and what the last flush has sent of every figure, by name
    in_steps: f64,
    sent: Vec<(&'static str, f64)>,
    /// the current step ended skipped
    failed_now: bool,
    at: f64,
    start: f64,
    /// items a kit trip did not bring, with the bot's time it may try again (no trip per step for an item the stock lacks)
    missing: Vec<(String, f64)>,
}

impl Tm {
    /// every named part (what the steps spent)
    fn named(&self) -> f64 {
        self.walk + self.walk_up + self.walk_down + self.place + self.trip + self.dig + self.seam
    }
}

/// Passes over the skipped steps at the end of an area.
const RETRY_PASSES: usize = 4;

/// How long an item a trip did not bring is not fetched again.
const MISSING_MS: f64 = 120_000.0;

/// `drive`'s twin for the line executor: the future (with the pump) of one bot. Output: how it ended.
pub fn drive(
    crew: Arc<Crew>,
    name: &str,
    io: Arc<Io>,
    rules: Arc<Rules>,
    sites: Vec<Site>,
    spec: String,
    cancel: Cancel,
) -> Pumped<impl Future<Output = String> + Send> {
    let hands = hands_of(&crew, name, &io, rules.clone());
    let toks: crate::build::drive::Toks = Arc::new(Mutex::new(Vec::new()));
    crew.ds().toks.set(name.to_string(), toks.clone());
    let dx = Dx {
        name: name.to_string(),
        io,
        crew,
        rules,
        hands,
        cancel: Tok::of(&cancel),
        toks,
        fs: Arc::new(Mutex::new(FeedState::default())),
    };
    let pump = Pump { dx: dx.clone() };
    Pumped {
        inner: Box::pin(async move {
            if let Some(p) = &dx.crew.pauses {
                lk(p).attach(&dx.name);
            }
            let r = run(&dx, sites, &spec).await;
            if let Some(p) = &dx.crew.pauses {
                lk(p).detach(&dx.name);
            }
            dx.crew.ds().toks.delete(&dx.name);
            dx.crew.job().leave(&dx.name);
            let mut bot = dx.io.bot();
            for k in crate::act::physics::KEYS {
                bot.set_control(k, false);
            }
            r
        }),
        pump,
    }
}

struct ReachMv<'a> {
    mv: &'a mut Mover<DriveHooks>,
    cancel: Tok,
}
impl Reach for ReachMv<'_> {
    fn reach<'a>(&'a mut self, c: [i32; 3]) -> NStep<'a, Walked> {
        Box::pin(async move {
            let r =
                crate::build::drive::trips::goto_near(self.mv, (c[0], c[1], c[2]), &self.cancel)
                    .await;
            Walked {
                ok: r.ok,
                why: r.why,
            }
        })
    }
}

async fn run(dx: &Dx, sites: Vec<Site>, spec: &str) -> String {
    let name = dx.name.clone();
    {
        let f = B::feet(&dx.io.bot());
        dx.crew.ds().sites = sites.clone();
        let mut job = dx.crew.job();
        job.f.sites = sites.iter().map(|s| (s.x, s.y, s.z)).collect();
        job.own_block = true;
        if !job.bots.has(&name) {
            job.bot_set(
                &name,
                crate::build::job::BotRec {
                    station: None,
                    pos: Some(f),
                },
            );
        }
        job.mover_rules.insert(name.clone());
    }
    let mut mv = Mover::new(
        dx.io.clone(),
        DriveHooks {
            crew: dx.crew.clone(),
            name: name.clone(),
            hands: dx.hands.clone(),
        },
    );
    mv.trace_sink = Some(lk(&dx.fs).trace.clone());
    crate::build::drive::feed::publish(&dx.crew, &name, &dx.io.bot());
    let line = match super::line_of(&dx.crew, spec) {
        Ok(l) => l,
        Err(e) => {
            dx.say(&format!("line: {name}: {e}"));
            return "no_plan".into();
        }
    };
    if !read_supply(dx, &mut mv, &line, &sites).await {
        return "cancelled".into();
    }
    let mut tm = Tm {
        at: dx.now(),
        start: dx.now(),
        ..Tm::default()
    };
    while let Some(a) = line.take_area(&name) {
        dx.say(&format!(
            "line: {name} takes area {a} ({} steps)",
            line.plan.areas[a].steps.len()
        ));
        if !area(dx, &mut mv, &line, a, &mut tm).await {
            flush(dx, &line, &mut tm);
            report(dx, &line, &tm, true);
            return "cancelled".into();
        }
        dx.say(&format!("line: {name} finished area {a}"));
    }
    flush(dx, &line, &mut tm);
    report(dx, &line, &tm, true);
    "finished".into()
}

/// The stock index, read once for the crew (by the first bot; the others wait for it).
async fn read_supply(dx: &Dx, mv: &mut Mover<DriveHooks>, line: &Line, sites: &[Site]) -> bool {
    loop {
        if dx.is(&dx.cancel) {
            return false;
        }
        if dx.crew.job().available.is_some() || sites.is_empty() {
            return true;
        }
        if line
            .reading
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            dx.sleep(500.0, "wait: another bot reads the supply").await;
            continue;
        }
        let cells: Vec<[i32; 3]> = sites.iter().map(|s| [s.x, s.y, s.z]).collect();
        let log = dx.crew.log.clone();
        let s = {
            let mut rm = ReachMv {
                mv,
                cancel: dx.cancel.clone(),
            };
            supply::read_supply(&dx.hands, &cells, &mut rm, &*log).await
        };
        crate::build::drive::chests::note(dx, &s);
        if !s.read.is_empty() {
            let now = dx.now();
            {
                let mut ds = dx.crew.ds();
                for (c, h) in &s.holds {
                    if let Some(x) = ds.sites.iter_mut().find(|x| x.cell() == *c) {
                        x.holds_all = Some(h.clone());
                        x.holds_at = now;
                    }
                }
            }
            let mut job = dx.crew.job();
            let mut totals = crate::work::ordmap::OrdMap::new();
            let mut av = crate::work::ordmap::OrdMap::new();
            for (k, v) in &s.totals {
                totals.set(k.clone(), *v);
                if *v > 0.0 {
                    av.set(k.clone(), ());
                }
            }
            job.available = Some(av);
            job.temp_item = supply::temp_from(&dx.crew.temp_only, &s.totals, &dx.crew.items);
            job.supply = Some(crate::build::job::SupplyTotals { totals });
            job.say(&format!(
                "supply read by {}: {} item types; temporary block {:?}",
                dx.name,
                s.totals.len(),
                job.temp_item
            ));
        } else {
            dx.say(&format!("line: {} could not read the supply", dx.name));
            dx.sleep(2000.0, "wait: the supply read").await;
        }
        line.reading.store(false, Ordering::SeqCst);
        if dx.crew.job().available.is_some() {
            return true;
        }
    }
}

fn temp_item(dx: &Dx, line: &Line) -> String {
    dx.crew
        .job()
        .temp_item
        .clone()
        .unwrap_or_else(|| line.plan.temp_block.clone())
}

/// The block a P/T/R step puts at its cell, and the item that places it.
fn want_of(dx: &Dx, line: &Line, s: &Step) -> Option<(St, String)> {
    let w = line.world(s.c);
    let st = match s.kind {
        b'P' => dx.crew.job().t.at(w[0], w[1], w[2])?.clone(),
        b'T' => St::new(&temp_item(dx, line), Vec::new()),
        b'R' => St::new("rail", Vec::new()),
        _ => return None,
    };
    let it = item_of(&st.name, &st.props).unwrap_or_else(|| st.name.clone());
    Some((st, it))
}

fn carried(dx: &Dx, it: &str) -> f64 {
    crate::build::mover::count_of(&dx.io.bot(), it)
}

fn flush(dx: &Dx, line: &Line, tm: &mut Tm) {
    let s = &line.stats;
    let mut job = dx.crew.job();
    let idle = (dx.now() - tm.start - tm.in_steps).max(0.0);
    let figs: [(&'static str, f64); 10] = [
        ("walk", tm.walk),
        ("walk_up", tm.walk_up),
        ("walk_down", tm.walk_down),
        ("place", tm.place),
        ("trip", tm.trip),
        ("dig", tm.dig),
        ("seam", tm.seam),
        ("failed", tm.failed),
        ("other", tm.other),
        ("idle", idle),
    ];
    for (k, v) in figs {
        let at = tm.sent.iter().position(|e| e.0 == k);
        let before = at.map_or(0.0, |i| tm.sent[i].1);
        if v > before {
            time_add(&mut job, k, v - before);
        }
        match at {
            Some(i) => tm.sent[i].1 = v.max(before),
            None => tm.sent.push((k, v)),
        }
    }
    for (k, a) in [
        ("placed", &s.placed),
        ("lineAlready", &s.already),
        ("lineRemoved", &s.removed),
        ("lineTemps", &s.temps),
        ("lineLazyDropped", &s.lazy_dropped),
        ("lineNoStock", &s.no_stock),
        ("lineNoWay", &s.no_way),
        ("lineNotDone", &s.not_done),
        ("lineSeamWaits", &s.seam_waits),
        ("lineStances", &s.stances),
        ("lineRetried", &s.retried),
        ("lineReturned", &s.returned),
        ("lineRetryFailed", &s.retry_failed),
        ("lineFreeWalks", &s.free_walks),
        ("lineJumps", &s.jumps),
        ("lineReachChecks", &s.reach_checks),
        ("lineUnreachable", &s.unreachable),
        ("lineRepicks", &s.repicks),
        ("lineNoReach", &s.no_reach),
        ("trips", &s.trips),
    ] {
        stat_set(&mut job, k, Json::Num(a.load(Ordering::Relaxed) as f64));
    }
    tm.at = dx.now();
}

/// The reason table and the time shares, once a minute of the first bot to ask, and at every end.
fn report(dx: &Dx, line: &Line, tm: &Tm, force: bool) {
    let now = dx.now() as u64;
    let last = line.printed.load(Ordering::Relaxed);
    if !force && now < last + 60_000 {
        return;
    }
    if line
        .printed
        .compare_exchange(last, now.max(1), Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
        && !force
    {
        return;
    }
    let total = (dx.now() - tm.start).max(1.0);
    let pc = |v: f64| 100.0 * v / total;
    dx.say(&format!(
        "line: {} time of {:.0} s: walk {:.1}% (up {:.1} down {:.1}) place {:.1}% seam {:.1}% trip {:.1}% dig {:.1}% failed {:.1}% other {:.1}% idle {:.1}%",
        dx.name,
        total / 1000.0,
        pc(tm.walk + tm.walk_up + tm.walk_down),
        pc(tm.walk_up),
        pc(tm.walk_down),
        pc(tm.place),
        pc(tm.seam),
        pc(tm.trip),
        pc(tm.dig),
        pc(tm.failed),
        pc(tm.other),
        pc((total - tm.in_steps).max(0.0)),
    ));
    dx.say(&format!("line: reasons {}", line.table()));
}

/// One area's queue from where it stands. False: cancelled.
async fn area(dx: &Dx, mv: &mut Mover<DriveHooks>, line: &Line, a: usize, tm: &mut Tm) -> bool {
    let steps = &line.plan.areas[a].steps;
    let mid = line.plan.areas[a].mid();
    let mid = [
        mid[0] + f64::from(line.off[0]),
        mid[1] + f64::from(line.off[2]),
    ];
    let mut i = line.done[a].load(Ordering::SeqCst) as usize;
    // BUILD_LINE_LAZY=1: the plan's temporary blocks only where a place step needs them (unit-line.md)
    let lazy = std::env::var("BUILD_LINE_LAZY").ok().as_deref() == Some("1");
    let mut pending: Vec<usize> = Vec::new();
    let mut deferred: Vec<usize> = Vec::new();
    // BUILD_LINE_TRACE=1: one log line per step (kind, cell, outcome, the bot's feet)
    let trace = std::env::var("BUILD_LINE_TRACE").ok().as_deref() == Some("1");
    while i < steps.len() {
        if dx.is(&dx.cancel) {
            return false;
        }
        if dx.now() - tm.at > 3000.0 {
            flush(dx, line, tm);
        }
        let s = &steps[i];
        // the seam: this step waits for the other areas' steps it depends on
        let t0 = dx.now();
        let mut waited = false;
        while !s.deps.iter().all(|&(b, j)| line.reached(b, j)) {
            if !waited {
                line.stats.seam_waits.fetch_add(1, Ordering::Relaxed);
                waited = true;
            }
            if dx.now() - t0 > SEAM_MS {
                dx.say(&format!(
                    "line: {} area {a} step {i}: seam wait over {} s, goes on",
                    dx.name,
                    SEAM_MS / 1000.0
                ));
                break;
            }
            if dx.is(&dx.cancel) {
                return false;
            }
            dx.sleep(250.0, "wait: seam").await;
        }
        let sw = dx.now() - t0;
        tm.seam += sw;
        let (st0, nm0) = (t0, tm.named() - sw);
        let snap = [
            line.stats.placed.load(Ordering::Relaxed),
            line.stats.no_way.load(Ordering::Relaxed),
            line.stats.no_stock.load(Ordering::Relaxed),
            line.stats.already.load(Ordering::Relaxed),
            line.stats.temps.load(Ordering::Relaxed),
        ];
        tm.failed_now = false;
        match s.kind {
            // lazy temporaries: set aside until a place step finds no way without them
            b'T' | b'R' if lazy => pending.push(i),
            b'U' | b'Q' if lazy && pending.iter().any(|&p| steps[p].c == s.c) => {
                pending.retain(|&p| steps[p].c != s.c);
                line.stats.lazy_dropped.fetch_add(1, Ordering::Relaxed);
            }
            b'P' if lazy => {
                let w0 = line.stats.no_way.load(Ordering::Relaxed);
                put(dx, mv, line, a, i, mid, tm).await;
                if line.stats.no_way.load(Ordering::Relaxed) > w0 {
                    // the set-aside temporaries near it (its column, or within 4), in queue order, then the step once more
                    let near: Vec<usize> = pending
                        .iter()
                        .copied()
                        .filter(|&p| {
                            let d = [
                                steps[p].c[0] - s.c[0],
                                steps[p].c[1] - s.c[1],
                                steps[p].c[2] - s.c[2],
                            ];
                            (d[0].abs() <= 1 && d[2].abs() <= 1 && d[1] <= 0)
                                || d.iter().all(|v| v.abs() <= 4)
                        })
                        .collect();
                    if !near.is_empty() {
                        pending.retain(|p| !near.contains(p));
                        for p in near {
                            put(dx, mv, line, a, p, mid, tm).await;
                        }
                        let w1 = line.stats.no_way.load(Ordering::Relaxed);
                        put(dx, mv, line, a, i, mid, tm).await;
                        if line.stats.no_way.load(Ordering::Relaxed) == w1 {
                            line.stats.no_way.fetch_sub(1, Ordering::Relaxed);
                        }
                    }
                }
            }
            b'P' | b'T' | b'R' => put(dx, mv, line, a, i, mid, tm).await,
            b'U' | b'Q' => take_away(dx, mv, line, s, mid, tm).await,
            _ => {
                line.stats.not_done.fetch_add(1, Ordering::Relaxed);
                line.why(&dx.name, &format!("not done: {} steps", s.kind as char));
                tm.failed_now = true;
            }
        }
        // the step's time: what it spent in named parts, the rest as failed (a skipped step) or other (nothing names it)
        let el = dx.now() - st0;
        let rest = (el - (tm.named() - nm0)).max(0.0);
        if tm.failed_now {
            tm.failed += rest;
        } else {
            tm.other += rest;
        }
        tm.in_steps += el;
        if trace {
            let st = &line.stats;
            let now = [
                st.placed.load(Ordering::Relaxed),
                st.no_way.load(Ordering::Relaxed),
                st.no_stock.load(Ordering::Relaxed),
                st.already.load(Ordering::Relaxed),
                st.temps.load(Ordering::Relaxed),
            ];
            let res = if now[1] > snap[1] {
                "NOWAY"
            } else if now[2] > snap[2] {
                "NOSTOCK"
            } else if now[0] > snap[0] {
                "placed"
            } else if now[3] > snap[3] {
                "already"
            } else if now[4] > snap[4] {
                "temp"
            } else {
                "-"
            };
            let f = feet(dx);
            dx.say(&format!(
                "line-trace {} a{a} #{i} {} {:?} {:.0}s {res} feet {},{},{} | {} | {}",
                dx.name,
                s.kind as char,
                s.c,
                el / 1000.0,
                f[0],
                f[1],
                f[2],
                want_of(dx, line, s).map_or(String::new(), |w| w.1),
                if res == "NOWAY" || res == "NOSTOCK" {
                    crate::build::drive::lk(&line.last_why)
                        .get(&dx.name)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    String::new()
                }
            ));
        }
        report(dx, line, tm, false);
        if tm.failed_now && matches!(s.kind, b'P' | b'T' | b'R') && !lazy {
            deferred.push(i);
        }
        line.done[a].store(i as u32 + 1, Ordering::SeqCst);
        i += 1;
    }
    // the skipped steps again, in queue order, while a pass places something: a step skipped for stock may find it now (what the others
    // used is gone from the shelves, the next trip brings the rest), and the ones above a skipped support find it in place. The temporary
    // blocks this places are taken away again after the pass, top-down.
    let mut pass = 0;
    while !deferred.is_empty() && pass < RETRY_PASSES {
        pass += 1;
        tm.missing.clear();
        let before = deferred.len();
        let mut back: Vec<usize> = Vec::new();
        let mut still: Vec<usize> = Vec::new();
        for &j in &deferred {
            if dx.is(&dx.cancel) {
                return false;
            }
            if dx.now() - tm.at > 3000.0 {
                flush(dx, line, tm);
            }
            let s = &steps[j];
            let (st0, nm0) = (dx.now(), tm.named());
            tm.failed_now = false;
            let (w0, k0) = (
                line.stats.no_way.load(Ordering::Relaxed),
                line.stats.no_stock.load(Ordering::Relaxed),
            );
            put(dx, mv, line, a, j, mid, tm).await;
            if tm.failed_now {
                // a failed retry is not a new skip: the counters count a step once (the reason table counts every try)
                let (w1, k1) = (
                    line.stats.no_way.load(Ordering::Relaxed),
                    line.stats.no_stock.load(Ordering::Relaxed),
                );
                line.stats
                    .no_way
                    .fetch_sub(w1.saturating_sub(w0), Ordering::Relaxed);
                line.stats
                    .no_stock
                    .fetch_sub(k1.saturating_sub(k0), Ordering::Relaxed);
                line.stats.retry_failed.fetch_add(1, Ordering::Relaxed);
                still.push(j);
            } else {
                line.stats.retried.fetch_add(1, Ordering::Relaxed);
                if matches!(s.kind, b'T' | b'R') {
                    back.push(j);
                }
            }
            let el = dx.now() - st0;
            let rest = (el - (tm.named() - nm0)).max(0.0);
            if tm.failed_now {
                tm.failed += rest;
            } else {
                tm.other += rest;
            }
            tm.in_steps += el;
            if trace && pass == 1 {
                dx.say(&format!(
                    "line-retry {} a{a} #{j} {} {:?} {:.0}s {} | {} | {}",
                    dx.name,
                    s.kind as char,
                    s.c,
                    el / 1000.0,
                    if tm.failed_now { "FAILED" } else { "ok" },
                    want_of(dx, line, s).map_or(String::new(), |w| w.1),
                    crate::build::drive::lk(&line.last_why)
                        .get(&dx.name)
                        .cloned()
                        .unwrap_or_default()
                ));
            }
            report(dx, line, tm, false);
        }
        for &j in back.iter().rev() {
            tm.failed_now = false;
            take_away(dx, mv, line, &steps[j], mid, tm).await;
        }
        deferred = still;
        dx.say(&format!(
            "line: {} area {a} retry pass {pass}: {} of {before} skipped steps done, {} left",
            dx.name,
            before - deferred.len(),
            deferred.len()
        ));
        if deferred.len() == before {
            break;
        }
    }
    true
}

/// A walk with its time by kind (up, down, level).
async fn walk(dx: &Dx, mv: &mut Mover<DriveHooks>, line: &Line, to: [i32; 3], tm: &mut Tm) -> bool {
    let (t0, y0) = (dx.now(), B::feet(&dx.io.bot()).1);
    // travel only: the mover digs nothing and places nothing on the way (drive/hooks.rs `Strict`); a walk that needs either fails, is counted
    // (`why`), and goes on in the mover's free mode only with BUILD_LINE_FREE=1 (its digs and placements of non-plan blocks are counted too)
    let opts = |dx: &Dx| GotoOpts {
        cancel: dx.cancel.c.clone(),
        max_nodes: 20000.0,
        tries: 3,
        ..GotoOpts::default()
    };
    dx.crew.job().strict_travel.insert(dx.name.clone());
    let mut r = mv.goto(to, opts(dx)).await;
    dx.crew.job().strict_travel.remove(&dx.name);
    if !r.ok && !dx.is(&dx.cancel) && std::env::var("BUILD_LINE_FREE").ok().as_deref() == Some("1")
    {
        line.stats.free_walks.fetch_add(1, Ordering::Relaxed);
        dx.crew.job().free_travel.insert(dx.name.clone());
        r = mv.goto(to, opts(dx)).await;
        dx.crew.job().free_travel.remove(&dx.name);
        line.why(
            &dx.name,
            if r.ok {
                "walk: strict failed, free walk ok"
            } else {
                "walk: strict failed, free walk failed"
            },
        );
    }
    let (dt, y1) = (dx.now() - t0, B::feet(&dx.io.bot()).1);
    if y1 > y0 {
        tm.walk_up += dt;
    } else if y1 < y0 {
        tm.walk_down += dt;
    } else {
        tm.walk += dt;
    }
    if !r.ok {
        line.why(
            &dx.name,
            &format!(
                "walk failed: {}",
                r.why
                    .as_deref()
                    .unwrap_or("no reason")
                    .split([',', ':'])
                    .next()
                    .unwrap_or("")
            ),
        );
    }
    r.ok
}

/// Does the mover find a route to stance `st` from where the bot stands, with the walk's own rules (strict travel unless
/// BUILD_LINE_FREE=1: no digs, no placements on the way) and the walk's node limit? The first leg of `walk`'s goto, without moving.
async fn reachable(dx: &Dx, mv: &mut Mover<DriveHooks>, line: &Line, st: [i32; 3]) -> bool {
    if feet(dx) == st {
        return true;
    }
    line.stats.reach_checks.fetch_add(1, Ordering::Relaxed);
    let free = std::env::var("BUILD_LINE_FREE").ok().as_deref() == Some("1");
    if !free {
        dx.crew.job().strict_travel.insert(dx.name.clone());
    }
    let r = mv.can_reach(st, 20000.0, 4000.0).await;
    if !free {
        dx.crew.job().strict_travel.remove(&dx.name);
    }
    if r.is_none() {
        line.stats.unreachable.fetch_add(1, Ordering::Relaxed);
    }
    r.is_some()
}

/// A re-pick: the better candidates `before` are unreachable, `st` is taken (the first 40 of the crew logged).
fn repick(dx: &Dx, line: &Line, s: &Step, i: usize, before: &[[i32; 3]], st: [i32; 3]) {
    let n = line.stats.repicks.fetch_add(1, Ordering::Relaxed);
    if n < 40 {
        let f = feet(dx);
        dx.say(&format!(
            "line: {} re-picks the stance of step {i} {} {},{},{}: {} better unreachable (first {},{},{}{}), takes {},{},{}; feet {},{},{}",
            dx.name,
            s.kind as char,
            s.c[0],
            s.c[1],
            s.c[2],
            before.len(),
            before[0][0],
            before[0][1],
            before[0][2],
            if s.stance.is_some() { ", the plan's" } else { "" },
            st[0],
            st[1],
            st[2],
            f[0],
            f[1],
            f[2]
        ));
    }
}

fn eye(f: [i32; 3]) -> [f64; 3] {
    [
        f64::from(f[0]) + 0.5,
        f64::from(f[1]) + 1.62,
        f64::from(f[2]) + 0.5,
    ]
}
fn dist(a: [f64; 3], c: [i32; 3]) -> f64 {
    let d = [
        a[0] - f64::from(c[0]) - 0.5,
        a[1] - f64::from(c[1]) - 0.5,
        a[2] - f64::from(c[2]) - 0.5,
    ];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}
fn feet(dx: &Dx) -> [i32; 3] {
    let f = B::feet(&dx.io.bot());
    [f.0, f.1, f.2]
}

/// The ways to put `want` at `c` from stance `st` (best: the plan's face).
fn way_from(
    dx: &Dx,
    c: [i32; 3],
    want: &St,
    item: &str,
    st: [i32; 3],
    face: Option<u8>,
) -> Option<place::Way> {
    let bot = dx.io.bot();
    let w = place::BotWorld::new(Bw(bot_world(&bot)), &bot.kit.reg);
    let o = WaysOpts {
        max: 4,
        ..WaysOpts::default()
    };
    let mut r = place::ways(&w, c, want, item, &[Station::at(st)], &o);
    const NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
    let pref = face.and_then(|f| NAMES.get(f as usize).copied());
    let k = r.iter().position(|w| Some(w.face) == pref).unwrap_or(0);
    (!r.is_empty()).then(|| r.swap_remove(k))
}

/// What `stances` is asked for: the world cell, the area's middle (x, z) and the step's kind.
#[derive(Clone, Copy)]
struct StanceFor {
    c: [i32; 3],
    mid: [f64; 2],
    kind: u8,
}

/// Stances that reach world cell `c`, best first: the plan's stance, then standable cells in reach scored by the walk to them, how many
/// of the next steps they reach too, and the pull toward the area's middle.
fn stances(
    dx: &Dx,
    mv: &mut Mover<DriveHooks>,
    line: &Line,
    a: usize,
    i: usize,
    at: &StanceFor,
) -> Vec<[i32; 3]> {
    let StanceFor { c, mid, kind } = *at;
    let me = feet(dx);
    let steps = &line.plan.areas[a].steps;
    let next: Vec<[i32; 3]> = steps[i..]
        .iter()
        .take(AHEAD)
        .map(|s| line.world(s.c))
        .collect();
    let mut cand: Vec<(f64, [i32; 3])> = Vec::new();
    let mut memo = ViewMemo::default();
    let free = std::env::var("BUILD_LINE_FREE").ok().as_deref() == Some("1");
    mv.with_view(&mut memo, |v| {
        for dy in -4..=1 {
            for dz in -3..=3 {
                for dxx in -3..=3 {
                    let s = [c[0] + dxx, c[1] + dy, c[2] + dz];
                    // a T step may be set by a jump from its own cell (the bot's pillar, `jump_place`), with a floor under it
                    let own_cell = kind == b'T' && s == c && v.stands(c[0], c[1] - 1, c[2]);
                    if (s[0] == c[0]
                        && s[2] == c[2]
                        && (s[1] == c[1] || s[1] + 1 == c[1])
                        && !own_cell)
                        || dist(eye(s), c) > REACH
                    {
                        continue;
                    }
                    if !v.fits(s[0], s[1], s[2]) {
                        continue;
                    }
                    // a cell with no floor: only the free walk (BUILD_LINE_FREE=1) pillars or bridges to it, at a cost; a strict walk
                    // never gets there (the plan's own T pillars are reached by `jump_place` from below)
                    let air = if v.stands(s[0], s[1] - 1, s[2]) {
                        0.0
                    } else if free && !own_cell {
                        6.0
                    } else if own_cell {
                        0.0
                    } else {
                        continue;
                    };
                    let walk = (f64::from(s[0] - me[0]).powi(2)
                        + f64::from(s[1] - me[1]).powi(2) * 4.0
                        + f64::from(s[2] - me[2]).powi(2))
                    .sqrt();
                    let covers = next.iter().filter(|n| dist(eye(s), **n) <= REACH).count() as f64;
                    let pull =
                        (f64::from(s[0]) + 0.5 - mid[0]).hypot(f64::from(s[2]) + 0.5 - mid[1]);
                    cand.push((
                        walk * 0.5 - covers * 1.5 + pull * 0.05 + air
                            - if own_cell { 3.0 } else { 0.0 },
                        s,
                    ));
                }
            }
        }
    });
    cand.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out: Vec<[i32; 3]> = steps[i].stance.map(|s| line.world(s)).into_iter().collect();
    for (_, s) in cand {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// How many of the six cells around `w` hold a block (not air, not a fluid).
fn solid_around(dx: &Dx, w: [i32; 3]) -> usize {
    let bot = dx.io.bot();
    [
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
        [-1, 0, 0],
        [1, 0, 0],
    ]
    .iter()
    .filter(|d| {
        B::name_at(&bot, (w[0] + d[0], w[1] + d[1], w[2] + d[2]))
            .is_some_and(|n| !n.ends_with("air") && n != "water" && n != "lava")
    })
    .count()
}

/// A skipped step, logged (the first 40 of the crew).
fn skipped(dx: &Dx, line: &Line, why: &str, s: &Step, item: &str) {
    if line.stats.logged.fetch_add(1, Ordering::Relaxed) < 40 {
        let f = feet(dx);
        let w = line.world(s.c);
        let around: Vec<String> = {
            let bot = dx.io.bot();
            [
                [0, -1, 0],
                [0, 1, 0],
                [0, 0, -1],
                [0, 0, 1],
                [-1, 0, 0],
                [1, 0, 0],
            ]
            .iter()
            .map(|d| {
                B::name_at(&bot, (w[0] + d[0], w[1] + d[1], w[2] + d[2]))
                    .unwrap_or_else(|| "?".into())
            })
            .collect()
        };
        dx.say(&format!(
            "line: {} skips {} {},{},{} ({item}): {why}; feet {},{},{}; around d/u/n/s/w/e {}",
            dx.name,
            s.kind as char,
            s.c[0],
            s.c[1],
            s.c[2],
            f[0],
            f[1],
            f[2],
            around.join(",")
        ));
    }
}

/// A P/T/R step.
async fn put(
    dx: &Dx,
    mv: &mut Mover<DriveHooks>,
    line: &Line,
    a: usize,
    i: usize,
    mid: [f64; 2],
    tm: &mut Tm,
) {
    let s = &line.plan.areas[a].steps[i];
    let c = line.world(s.c);
    let Some((want, item)) = want_of(dx, line, s) else {
        line.stats.no_way.fetch_add(1, Ordering::Relaxed);
        line.why(&dx.name, &format!("{}: no block to put", s.kind as char));
        tm.failed_now = true;
        return;
    };
    if B::name_at(&dx.io.bot(), (c[0], c[1], c[2])).as_deref() == Some(want.name.as_str()) {
        line.stats.already.fetch_add(1, Ordering::Relaxed);
        return;
    }
    if carried(dx, &item) <= 0.0 {
        let now = dx.now();
        tm.missing.retain(|m| m.1 > now);
        if !tm.missing.iter().any(|m| m.0 == item) {
            kit_trip(dx, mv, line, a, i, tm).await;
        }
        if carried(dx, &item) <= 0.0 {
            if !tm.missing.iter().any(|m| m.0 == item) {
                tm.missing.push((item.clone(), dx.now() + MISSING_MS));
                skipped(dx, line, "not in the pack after a kit trip", s, &item);
            }
            line.stats.no_stock.fetch_add(1, Ordering::Relaxed);
            line.why(&dx.name, &format!("no stock: {item}"));
            tm.failed_now = true;
            return;
        }
    }
    let mut tried = 0;
    let mut cands: Option<Vec<[i32; 3]>> = None;
    loop {
        if s.kind == b'T' && feet(dx) == c {
            let t0 = dx.now();
            let ok = jump_place(dx, mv, line, c, &want, &item).await;
            tm.place += dx.now() - t0;
            if ok {
                return;
            }
        }
        if let Some(w) = way_from(dx, c, &want, &item, feet(dx), s.face) {
            let t0 = dx.now();
            if mv.hold(&item).await {
                // a temporary block (rail) is the job's ledger's from the click on (the mover's rules, the feed's watch, the clean-up)
                if s.kind != b'P' {
                    dx.crew
                        .job()
                        .add_temp((c[0], c[1], c[2]), "plan", &dx.name, Some(&item));
                }
                crate::build::drive::work::click(mv, &w).await;
                for _ in 0..8 {
                    if B::name_at(&dx.io.bot(), (c[0], c[1], c[2])).as_deref()
                        == Some(want.name.as_str())
                    {
                        tm.place += dx.now() - t0;
                        if s.kind == b'P' {
                            line.stats.placed.fetch_add(1, Ordering::Relaxed);
                        } else {
                            // a temporary block (rail): the job's ledger knows it (the mover's rules, the end's clean-up)
                            line.stats.temps.fetch_add(1, Ordering::Relaxed);
                        }
                        return;
                    }
                    dx.sleep(50.0, "wait: block update").await;
                }
                if s.kind != b'P' {
                    dx.crew.job().drop_temp((c[0], c[1], c[2]));
                }
            }
            tm.place += dx.now() - t0;
        }
        if tried >= 2 || dx.is(&dx.cancel) {
            line.stats.no_way.fetch_add(1, Ordering::Relaxed);
            line.why(
                &dx.name,
                &format!("{}: no click after the walks", s.kind as char),
            );
            skipped(dx, line, "no click after the walks", s, &item);
            tm.failed_now = true;
            return;
        }
        // to a stance that reaches it (a fresh list on the retry: the world changed)
        let list = match cands.take() {
            Some(l) if tried == 0 => l,
            _ => {
                let at = StanceFor {
                    c,
                    mid,
                    kind: s.kind,
                };
                stances(dx, mv, line, a, i, &at)
            }
        };
        let me = feet(dx);
        // candidates that click it with a face in sight, best first
        let clicks: Vec<[i32; 3]> = list
            .iter()
            .filter(|&&st| st != me)
            // every candidate: the nearest ones are often on the wrong side of the face the click needs
            .filter(|&&st| {
                (s.kind == b'T' && st == c) || way_from(dx, c, &want, &item, st, s.face).is_some()
            })
            .copied()
            .collect();
        // (a) only a stance the mover reaches: the same search and rules as the walk (strict travel), on the first few candidates; a
        // later one taken over an unreachable better one is a re-pick (logged)
        let mut found = None;
        for (k, &st) in clicks.iter().take(REACH_TRIES).enumerate() {
            if reachable(dx, mv, line, st).await {
                if k > 0 {
                    repick(dx, line, s, i, &clicks[..k], st);
                }
                found = Some(st);
                break;
            }
        }
        // none checks out from here: a far bot's view of the place may be stale or partial, so it goes to the nearest reachable stance
        // of the list (no face checked) and looks again from there (once)
        let far = dist(eye(me), c) > 2.0 * REACH;
        if found.is_none() && far && tried == 0 {
            for &st in list.iter().filter(|&&st| st != me).take(REACH_TRIES) {
                if reachable(dx, mv, line, st).await {
                    found = Some(st);
                    break;
                }
            }
        }
        let Some(st) = found else {
            line.stats.no_way.fetch_add(1, Ordering::Relaxed);
            if !clicks.is_empty() {
                // stances with a face in sight exist, but the mover reaches none: no walk is made
                line.stats.no_reach.fetch_add(1, Ordering::Relaxed);
                line.why(
                    &dx.name,
                    &format!("{}: no reachable stance", s.kind as char),
                );
                tm.failed_now = true;
                let why = format!(
                    "{} stances click it, none of the first {} is reachable",
                    clicks.len(),
                    clicks.len().min(REACH_TRIES)
                );
                skipped(dx, line, &why, s, &item);
                return;
            }
            let n = solid_around(dx, c);
            if n == 0 {
                line.why(
                    &dx.name,
                    &format!("{}: nothing around the cell (floating)", s.kind as char),
                );
            } else {
                line.why(
                    &dx.name,
                    &format!(
                        "{}: {n} blocks around, no way ({})",
                        s.kind as char,
                        if s.kind == b'P' { item.as_str() } else { "T" }
                    ),
                );
            }
            tm.failed_now = true;
            let why = format!(
                "no stance of {} reaches it with a face in sight",
                list.len()
            );
            skipped(dx, line, &why, s, &item);
            return;
        };
        line.stats.stances.fetch_add(1, Ordering::Relaxed);
        walk(dx, mv, line, st, tm).await;
        tried += 1;
    }
}

/// A T step whose cell holds the bot's feet: jump, put the block into the cell, land on it (the pillar of a T chain). The block is the
/// ledger's plan temporary from the click on.
async fn jump_place(
    dx: &Dx,
    mv: &mut Mover<DriveHooks>,
    line: &Line,
    c: [i32; 3],
    want: &St,
    item: &str,
) -> bool {
    let stands = {
        let mut memo = ViewMemo::default();
        mv.with_view(&mut memo, |v| v.stands(c[0], c[1] - 1, c[2]))
    };
    if !stands {
        return false;
    }
    dx.crew
        .job()
        .add_temp((c[0], c[1], c[2]), "plan", &dx.name, Some(item));
    let node = PathNode {
        x: c[0],
        y: c[1] + 1,
        z: c[2],
        mv: Move::Pillar,
        dig: None,
        place: None,
        off: false,
        temp_only: true,
        sink: None,
    };
    mv.pillar_with(&node, item, false, false).await;
    for _ in 0..8 {
        if B::name_at(&dx.io.bot(), (c[0], c[1], c[2])).as_deref() == Some(want.name.as_str()) {
            line.stats.temps.fetch_add(1, Ordering::Relaxed);
            line.stats.jumps.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        dx.sleep(50.0, "wait: block update").await;
    }
    dx.crew.job().drop_temp((c[0], c[1], c[2]));
    false
}

/// A U/Q step: the temporary block broken (from where it is in reach).
async fn take_away(
    dx: &Dx,
    mv: &mut Mover<DriveHooks>,
    line: &Line,
    s: &Step,
    mid: [f64; 2],
    tm: &mut Tm,
) {
    let c = line.world(s.c);
    let n = B::name_at(&dx.io.bot(), (c[0], c[1], c[2]));
    if n.as_deref()
        .is_none_or(|n| n.ends_with("air") || n == "water")
    {
        return;
    }
    if dist(eye(feet(dx)), c) > REACH {
        let me = feet(dx);
        let mut best: Option<(f64, [i32; 3])> = None;
        let mut memo = ViewMemo::default();
        mv.with_view(&mut memo, |v| {
            for dy in -3..=1 {
                for dz in -3..=3 {
                    for dxx in -3..=3 {
                        let st = [c[0] + dxx, c[1] + dy, c[2] + dz];
                        if st == c
                            || dist(eye(st), c) > REACH
                            || !(v.fits(st[0], st[1], st[2]) && v.stands(st[0], st[1] - 1, st[2]))
                        {
                            continue;
                        }
                        let d = f64::from(
                            (st[0] - me[0]).abs()
                                + (st[1] - me[1]).abs() * 2
                                + (st[2] - me[2]).abs(),
                        ) + (f64::from(st[0]) - mid[0]).hypot(f64::from(st[2]) - mid[1])
                            * 0.05;
                        if best.is_none_or(|b| d < b.0) {
                            best = Some((d, st));
                        }
                    }
                }
            }
        });
        match best {
            Some((_, st)) => {
                walk(dx, mv, line, st, tm).await;
            }
            None => line.why(&dx.name, "U: no stance in reach of the temporary block"),
        }
    }
    let t0 = dx.now();
    if mv.dig(c, DigTool::Auto).await {
        line.stats.removed.fetch_add(1, Ordering::Relaxed);
        dx.crew.job().drop_temp((c[0], c[1], c[2]));
    } else {
        line.stats.no_way.fetch_add(1, Ordering::Relaxed);
        line.why(&dx.name, &format!("U: dig failed ({})", mv.dig_why));
        tm.failed_now = true;
    }
    tm.dig += dx.now() - t0;
}

/// The kit from step `i` on: the items in first-use order less what the pack holds, as much as the free slots take (the rest is the
/// unsecured list, logged), fetched in one supply trip.
async fn kit_trip(
    dx: &Dx,
    mv: &mut Mover<DriveHooks>,
    line: &Line,
    a: usize,
    i: usize,
    tm: &mut Tm,
) {
    let steps = &line.plan.areas[a].steps;
    let names: Vec<Option<String>> = steps[i..]
        .iter()
        .take(KIT_SPAN)
        .map(|s| want_of(dx, line, s).map(|w| w.1))
        .collect();
    let pack = dx.hands.carried();
    let reg = dx.io.bot().kit.reg.clone();
    let stack = |it: &str| supply::stack_of(reg.item_by_name(it).map(|d| d.stack_size));
    let have = |it: &str| supply::get(&pack, it);
    // a few slots stay free: the pickaxe, the temporary blocks supply adds for the mover's pillars, what a box unpacking drops
    let free = (dx.hands.free_slots() as usize).saturating_sub(6);
    // (b) the window's exact counts: the items of the next steps that fit the free slots, each as many as those steps use, in
    // first-use order; no whole stacks, nothing of kinds outside the window (a crew of 4 took 61 of the 58 note blocks the first trip
    // when trips took whole stacks, and the next bot's steps found no stock)
    let items: Vec<Option<&str>> = names.iter().map(Option::as_deref).collect();
    let (fetch, covered) = kit::window(&items, &have, &stack, free);
    // the rest (unsecured): fetched by a later trip, in first-use order
    let rest = kit::first_use(
        names[covered.min(names.len())..]
            .iter()
            .map(Option::as_deref),
    );
    let k = kit::Kit {
        pack: fetch,
        boxes: Vec::new(),
        unsecured: rest,
    };
    let mut need = Counts::new();
    for (it, n) in k.fetched() {
        crate::build::drive::pure::set_count(&mut need, &it, n);
    }
    if need.is_empty() {
        return;
    }
    let un: f64 = k.unsecured.iter().map(|e| e.1).sum();
    dx.say(&format!(
        "line: {} kit from area {a} step {i}: {} item kinds for {covered} steps, {} unsecured ({} kinds; first {})",
        dx.name,
        need.len(),
        un,
        k.unsecured.len(),
        k.unsecured.first().map_or("-".to_string(), |e| e.0.clone())
    ));
    line.stats.trips.fetch_add(1, Ordering::Relaxed);
    let t0 = dx.now();
    // one bot at a time at the chests: four bots opening boxes in the same aisle took each other's boxes ("did not come out") and came
    // back with a fraction of the kit (CI-build, 4 bots)
    let par = std::env::var("BUILD_LINE_TRIPS").ok().as_deref() == Some("par");
    while !par
        && line
            .at_chest
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
    {
        if dx.is(&dx.cancel) {
            return;
        }
        dx.sleep(500.0, "wait: a turn at the materials").await;
    }
    // one trip visits at most three chests and brings what those hold: go on while it brings something and the kit is not complete
    // the fetch takes exactly the kit's counts (supply::FetchOpts::exact), not whole stacks (BUILD_LINE_STACKS=1: the old whole stacks)
    let exact = std::env::var("BUILD_LINE_STACKS").ok().as_deref() != Some("1");
    if exact {
        dx.crew.job().exact_take.insert(dx.name.clone());
    }
    for _ in 0..8 {
        let got = supply_trip(dx, mv, &need, &dx.cancel).await;
        if !got
            || dx.is(&dx.cancel)
            || crate::build::drive::trips::needs_for(dx, &need).is_empty()
            || dx.hands.free_slots() <= 7.0
        {
            break;
        }
    }
    dx.crew.job().exact_take.remove(&dx.name);
    // what the rest of the area does not use goes back (with exact takes only what a box unpacking or an earlier trip left)
    if std::env::var("BUILD_LINE_KEEP").ok().as_deref() != Some("1") {
        return_surplus(dx, mv, line, &names).await;
    }
    line.at_chest.store(false, Ordering::SeqCst);
    tm.trip += dx.now() - t0;
}

/// Gives back to the nearest chest what the pack holds of plan items beyond what the rest of the area (`names`, one item per step) uses.
async fn return_surplus(
    dx: &Dx,
    mv: &mut Mover<DriveHooks>,
    line: &Line,
    names: &[Option<String>],
) {
    let items = line.plan_items.get_or_init(|| {
        let mut set = std::collections::HashSet::new();
        for ar in &line.plan.areas {
            for s in &ar.steps {
                if let Some((_, it)) = want_of(dx, line, s) {
                    set.insert(it);
                }
            }
        }
        set
    });
    let temp = temp_item(dx, line);
    let pack = dx.hands.carried();
    let uses = kit::first_use(names.iter().map(Option::as_deref));
    let mut give: Vec<(String, i64)> = Vec::new();
    for (it, have) in pack.iter() {
        if !items.contains(it) || *it == temp {
            continue;
        }
        let u = uses.iter().find(|e| &e.0 == it).map_or(0.0, |e| e.1);
        if *have - u >= 1.0 {
            give.push((it.clone(), (*have - u) as i64));
        }
    }
    if give.is_empty() || dx.is(&dx.cancel) {
        return;
    }
    let me = dx.hands.pos();
    let site = {
        let ds = dx.crew.ds();
        ds.sites
            .iter()
            .min_by(|a, b| {
                let d = |s: &Site| {
                    (f64::from(s.x) - me[0]).hypot(f64::from(s.z) - me[2])
                        + (f64::from(s.y) - me[1]).abs()
                };
                d(a).total_cmp(&d(b))
            })
            .cloned()
    };
    let Some(mut site) = site else { return };
    let r = crate::build::drive::trips::goto_near(mv, (site.x, site.y, site.z), &dx.cancel).await;
    if !r.ok {
        line.why(&dx.name, "return: no way to a chest");
        return;
    }
    if supply::open(&dx.hands, site.cell()).await.is_err() {
        line.why(&dx.name, "return: the chest did not open");
        return;
    }
    let mut n = 0.0;
    for (it, k) in &give {
        let id = dx.io.bot().inv.items.id(it);
        let Some(id) = id else { continue };
        let r = dx
            .io
            .bot()
            .inv_op(|inv, out| inv.deposit(id, Some(*k), out));
        if r.is_ok() {
            n += *k as f64;
            dx.hands.sleep_c(250.0).await;
        }
    }
    supply::store_read(&dx.hands, &mut site);
    supply::close_safe(&dx.hands).await;
    dx.hands.sleep_c(250.0).await;
    {
        let mut ds = dx.crew.ds();
        if let Some(x) = ds.sites.iter_mut().find(|x| x.cell() == site.cell()) {
            x.holds_all = site.holds_all.clone();
            x.holds_at = site.holds_at;
        }
    }
    line.stats.returned.fetch_add(n as u64, Ordering::Relaxed);
    dx.say(&format!(
        "line: {} gives back {} blocks of {} kinds (more than the rest of the area uses)",
        dx.name,
        n,
        give.len()
    ));
}
