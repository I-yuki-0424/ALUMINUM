//! The crew's chest list (TASK-20261216-101, t11; docs/proposed/sim-real/unit-101-chests.md): what became of every chest of the supply. A
//! chest that cannot be read (no way to it, a block on its lid, its chunk not loaded) is said once, stays in the job's list with the reason,
//! and is tried again ([`due`]): when the blocks round it change, by another bot, and at the latest after [`RETRY_MS`]. What only such a chest
//! holds is `unreachable stock` (job/stage.rs `no_item_why`), never out of stock. A crew that read every chest does nothing here.

use super::trips::goto_from;
use super::{Crew, Dx};
use crate::build::drive::hooks::DriveHooks;
use crate::build::ledger::Cell;
use crate::build::mover::Mover;
use crate::build::supply::{self, Reach, SupplyRead, Walked};
use crate::nav::env::Step;
use crate::proto::json::Json;
use crate::skills::runner::j;

/// A chest left out is tried again at the latest after this long (ms).
pub const RETRY_MS: f64 = 120_000.0;
/// The first new try is another bot's, this long after the first.
const OTHER_MS: f64 = 20_000.0;
/// At the earliest this long after the last try when the blocks round the chest changed.
const CHANGED_MS: f64 = 5_000.0;
/// The last part of [`RETRY_MS`] that only another bot than the last one may use.
const OWN_LAST_MS: f64 = 15_000.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    /// nobody has tried yet
    #[default]
    Unread,
    Read,
    /// no way to a cell it can be opened from; the nearest cell the search reached
    Unreachable(Option<[i32; 3]>),
    /// reached, but it does not open
    Blocked,
    NotLoaded,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chest {
    pub at: [i32; 3],
    pub state: State,
    pub why: String,
    pub tries: u32,
    /// the last try: when, by whom
    pub tried_at: f64,
    pub by: String,
    /// where the bots stood that could not open it: the next try comes from another cell
    pub from: Vec<Cell>,
    /// the blocks round it at the last try
    pub round: u64,
    looked: f64,
    /// the bots whose trips to it failed since the last read
    lost: Vec<String>,
}
impl Chest {
    /// Tried and not readable now.
    pub fn out(&self) -> bool {
        !matches!(self.state, State::Unread | State::Read)
    }
    pub fn state_name(&self) -> &'static str {
        match self.state {
            State::Unread => "not read yet",
            State::Read => "read",
            State::Unreachable(_) => "unreachable",
            State::Blocked => "blocked",
            State::NotLoaded => "not loaded",
        }
    }
}

/// May bot `me` try a chest again that was last tried `age` ms ago, as try number `tries`, by `by`?
pub fn due(me: &str, by: &str, tries: u32, age: f64, changed: bool, alone: bool) -> bool {
    let other = me != by || alone;
    (changed && age >= CHANGED_MS)
        || (tries == 1 && me != by && age >= OTHER_MS)
        || age
            >= if other {
                RETRY_MS - OWN_LAST_MS
            } else {
                RETRY_MS
            }
}

/// The cell nearest to the goal a failed search names (`closest x,y,z` of the mover's reason).
fn closest(why: &str) -> Option<[i32; 3]> {
    let s = why.split("closest ").nth(1)?;
    let n: Vec<i32> = s
        .split([',', ' '])
        .take(3)
        .filter_map(|v| v.parse().ok())
        .collect();
    (n.len() == 3).then(|| [n[0], n[1], n[2]])
}

/// What `why` (a [`supply::Failed`]'s reason) means for the chest at `at`.
fn judge(dx: &Dx, at: [i32; 3], why: &str) -> (State, String) {
    let Some((name, _)) = dx.hands.block_at(at) else {
        return (State::NotLoaded, "its chunk is not loaded".into());
    };
    if !crate::build::facts::container(&name) {
        return (State::Blocked, format!("no container there but {name}"));
    }
    if why == supply::NOT_OPEN {
        let cover = |c: [i32; 3]| {
            let b = super::bot::block_at(&dx.io.bot(), (c[0], c[1] + 1, c[2]))?;
            (b.shapes.len() == 1 && b.shapes[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]).then_some(b.name)
        };
        let half = super::bot::seen(&dx.io.bot(), (at[0], at[1], at[2]))
            .and_then(|s| other_half(s.prop("type")?, s.prop("facing")?, at));
        let why = match cover(at).or_else(|| half.and_then(cover)) {
            Some(b) => format!("{b} on its lid"),
            None => supply::NOT_OPEN.to_string(),
        };
        return (State::Blocked, why);
    }
    let near = closest(why).or_else(|| {
        let f = super::bot::feet(&dx.io.bot());
        Some([f.0, f.1, f.2])
    });
    // (the mover's "no plan (no more cells, 412 cells from ...)": its first words say it)
    let short = match why.split_once("no plan (") {
        Some((_, r)) if r.starts_with("no more cells") => "no way to it".into(),
        Some((_, r)) => format!(
            "no way found to it (the search stopped at its limit of {})",
            r.split(',').next().unwrap_or("")
        ),
        None => why.chars().take(80).collect(),
    };
    (State::Unreachable(near), short)
}
/// The other half of a double chest (ChestBlock.getConnectedDirection).
fn other_half(kind: &str, facing: &str, at: [i32; 3]) -> Option<[i32; 3]> {
    let (dx, dz) = match facing {
        "north" => (1, 0),
        "south" => (-1, 0),
        "east" => (0, 1),
        _ => (0, -1),
    };
    let s = match kind {
        "left" => 1,
        "right" => -1,
        _ => return None,
    };
    Some([at[0] + s * dx, at[1], at[2] + s * dz])
}

/// The blocks within four cells of the chest as one number (an unloaded cell counts as one kind).
fn round(dx: &Dx, at: [i32; 3]) -> u64 {
    let bot = dx.io.bot();
    let mut w = crate::skills::world::Wv::of(&bot, &dx.rules);
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for x in -4..=4 {
        for y in -3..=3 {
            for z in -4..=4 {
                let s = w.sid(at[0] + x, at[1] + y, at[2] + z);
                h = (h ^ s.map_or(u64::MAX, u64::from)).wrapping_mul(0x100_0000_01b3);
            }
        }
    }
    h
}

/// The list as the job's sites are (called before anything is noted).
fn init(dx: &Dx) {
    let mut ds = dx.crew.ds();
    if ds.chests.len() != ds.sites.len() {
        ds.chests = ds
            .sites
            .iter()
            .map(|s| Chest {
                at: s.cell(),
                ..Chest::default()
            })
            .collect();
    }
}
/// The job's word for what the chests left out hold.
fn tell_job(dx: &Dx) {
    let b = behind(&dx.crew);
    dx.crew.job().behind = b;
}
fn behind(crew: &Crew) -> Option<crate::build::job::Behind> {
    let ds = crew.ds();
    let mut b: Option<crate::build::job::Behind> = None;
    for c in ds.chests.iter().filter(|c| c.out()) {
        let b = b.get_or_insert_with(Default::default);
        let held = ds.sites.iter().find(|s| s.cell() == c.at);
        match held.and_then(|s| s.holds_all.as_ref()) {
            Some(h) => b
                .items
                .extend(h.iter().filter(|e| e.1 > 0.0).map(|e| e.0.clone())),
            None => b.unread = true,
        }
    }
    b
}

/// Chest `at` is left out for `why`: one line when that is new.
fn fail(dx: &Dx, at: [i32; 3], why: &str) {
    let (state, why) = judge(dx, at, why);
    let r = round(dx, at);
    let f = super::bot::feet(&dx.io.bot());
    let now = dx.now();
    let said = {
        let mut ds = dx.crew.ds();
        let Some(c) = ds.chests.iter_mut().find(|c| c.at == at) else {
            return;
        };
        let new = std::mem::discriminant(&c.state) != std::mem::discriminant(&state);
        c.tries += 1;
        c.tried_at = now;
        c.by = dx.name.clone();
        c.round = r;
        if state == State::Blocked && !c.from.contains(&f) {
            c.from.push(f);
        }
        c.state = state;
        c.why = why;
        new.then(|| line(c))
    };
    if let Some(l) = said {
        dx.say(&format!("{l} (tried by {})", dx.name));
    }
}
/// `supply: chest 1,2,3 unreachable: no way to it (no more cells); nearest cell 4,5,6`
pub fn line(c: &Chest) -> String {
    format!(
        "supply: chest {},{},{} {}: {}{}",
        c.at[0],
        c.at[1],
        c.at[2],
        c.state_name(),
        c.why,
        match c.state {
            State::Unreachable(Some(n)) => format!("; nearest cell {},{},{}", n[0], n[1], n[2]),
            _ => String::new(),
        }
    )
}

/// What a supply read found goes into the list: every failed chest with its reason, every chest read as `read`.
pub fn note(dx: &Dx, s: &SupplyRead) {
    if dx.is(&dx.cancel) && s.read.is_empty() {
        return;
    }
    init(dx);
    {
        let mut ds = dx.crew.ds();
        for at in &s.read {
            if let Some(c) = ds.chests.iter_mut().find(|c| c.at == *at) {
                *c = Chest {
                    at: *at,
                    state: State::Read,
                    tries: c.tries,
                    ..Chest::default()
                };
            }
        }
    }
    for f in &s.failed {
        match f.why.as_deref() {
            // (the walk was called off, or nobody came to it yet: nothing is known about the chest)
            None | Some("cancelled" | supply::NOT_READ) => {}
            Some(_) if dx.is(&dx.cancel) => {}
            Some(w) => fail(dx, f.at, w),
        }
    }
    tell_job(dx);
}

/// A trip could not get to a chest. One bot in a hole of its own says nothing about the chest: it is left out when two bots in a row (or the
/// only one) failed, or when nobody has ever read it.
pub fn trip_lost(dx: &Dx, at: Cell, why: &str) {
    init(dx);
    let at = [at.0, at.1, at.2];
    let alone = dx.crew.job().bots.len() < 2;
    let out = {
        let mut ds = dx.crew.ds();
        let Some(c) = ds.chests.iter_mut().find(|c| c.at == at) else {
            return;
        };
        if !c.lost.contains(&dx.name) {
            c.lost.push(dx.name.clone());
        }
        c.state != State::Read || alone || c.lost.len() >= 2
    };
    if out {
        fail(dx, at, why);
        tell_job(dx);
    }
}
/// A bot stands at the chest.
pub fn trip_there(dx: &Dx, at: Cell) {
    let mut ds = dx.crew.ds();
    let at = [at.0, at.1, at.2];
    if let Some(c) = ds.chests.iter_mut().find(|c| c.at == at) {
        c.lost.clear();
    }
}

/// The chests left out now.
pub fn out(dx: &Dx) -> Vec<Cell> {
    let ds = dx.crew.ds();
    let l = ds.chests.iter().filter(|c| c.out());
    l.map(|c| (c.at[0], c.at[1], c.at[2])).collect()
}

struct Again<'a> {
    mv: &'a mut Mover<DriveHooks>,
    cancel: super::Tok,
    not: Vec<Cell>,
}
impl Reach for Again<'_> {
    fn reach<'a>(&'a mut self, c: [i32; 3]) -> Step<'a, Walked> {
        Box::pin(async move {
            let c = (c[0], c[1], c[2]);
            let mut r = goto_from(self.mv, c, &self.cancel, &self.not).await;
            if !r.ok && !self.not.is_empty() && !self.cancel.c.is_set() {
                // (no other side: the same one again)
                r = goto_from(self.mv, c, &self.cancel, &[]).await;
            }
            Walked {
                ok: r.ok,
                why: r.why,
            }
        })
    }
}

/// The chest this bot should try again now, taken for it.
fn take(dx: &Dx) -> Option<([i32; 3], Vec<Cell>)> {
    let now = dx.now();
    let look: Vec<[i32; 3]> = {
        let mut ds = dx.crew.ds();
        let l = ds.chests.iter_mut();
        l.filter(|c| c.out() && now - c.looked >= 2000.0)
            .map(|c| {
                c.looked = now;
                c.at
            })
            .collect()
    };
    if look.is_empty() {
        return None;
    }
    let alone = dx.crew.job().bots.len() < 2;
    for at in look {
        let r = round(dx, at);
        let mut ds = dx.crew.ds();
        let Some(c) = ds.chests.iter_mut().find(|c| c.at == at) else {
            continue;
        };
        if due(
            &dx.name,
            &c.by,
            c.tries,
            now - c.tried_at,
            r != c.round,
            alone,
        ) {
            // (nobody else goes meanwhile)
            c.tried_at = now;
            c.by = dx.name.clone();
            c.round = r;
            return Some((at, c.from.clone()));
        }
    }
    None
}

/// One chest left out tried again when it is time. True: the bot walked.
pub async fn retry(dx: &Dx, mv: &mut Mover<DriveHooks>) -> bool {
    if dx.crew.ds().chests.iter().all(|c| !c.out()) {
        return false;
    }
    let sweep = dx.crew.sweep.get().cloned().filter(|s| s.reads());
    if let Some(sw) = &sweep {
        // (a kit's trip may have read it meanwhile)
        let stock = sw.stock(dx);
        // (what was seen of it since the try that failed, not before)
        let late: Option<(SupplyRead, Vec<[i32; 3]>)> = stock.lock().ok().map(|s| {
            let ds = dx.crew.ds();
            let l = s.holds().into_iter().filter(|h| {
                let c = ds.chests.iter().find(|c| c.at == h.0);
                c.is_some_and(|c| c.out() && h.2 > c.tried_at)
            });
            (s.as_read(), l.map(|h| h.0).collect())
        });
        if let Some((mut s, late)) = late {
            s.holds.retain(|h| late.contains(&h.0));
            if !s.holds.is_empty() {
                s.read = s.holds.iter().map(|h| h.0).collect();
                s.failed.clear();
                store(dx, &s);
                note(dx, &s);
            }
        }
    }
    let Some((at, not)) = take(dx) else {
        return false;
    };
    if let Some(sw) = &sweep {
        let stock = sw.stock(dx);
        if let Ok(mut s) = stock.lock() {
            s.again(at);
        }
        let mut s = sw.read_supply(dx, mv).await;
        s.holds.retain(|h| h.0 == at);
        s.read.retain(|c| *c == at);
        s.failed.retain(|f| f.at == at);
        store(dx, &s);
        note(dx, &s);
        return true;
    }
    let log = dx.crew.log.clone();
    let s = {
        let mut rm = Again {
            mv,
            cancel: dx.cancel.clone(),
            not,
        };
        supply::read_supply(&dx.hands, &[at], &mut rm, &*log).await
    };
    store(dx, &s);
    note(dx, &s);
    true
}

/// A chest read late: its stock joins the index, the supply's totals and what the planner may use; its cells come back with the next stock
/// line.
fn store(dx: &Dx, s: &SupplyRead) {
    let now = dx.now();
    for (at, h) in &s.holds {
        let first = {
            let mut ds = dx.crew.ds();
            ds.stock_at = 0.0;
            let Some(x) = ds.sites.iter_mut().find(|x| x.cell() == *at) else {
                continue;
            };
            let first = x.holds_all.is_none();
            x.holds_all = Some(h.clone());
            x.holds_at = now;
            first
        };
        let mut job = dx.crew.job();
        for (k, n) in h.iter().filter(|e| e.1 > 0.0) {
            if let Some(av) = job.available.as_mut() {
                av.set(k.clone(), ());
            }
            if let (true, Some(sup)) = (first, job.supply.as_mut()) {
                let v = sup.totals.get(k).copied().unwrap_or(0.0);
                sup.totals.set(k.clone(), v + n);
            }
        }
        if job.temp_item.is_none() {
            job.temp_item = supply::temp_from(&dx.crew.temp_only, h, &dx.crew.items);
        }
    }
}

/// The list as the job's detail shows it; `only_out`: the chests left out (the job's view).
pub fn json(crew: &Crew, only_out: bool) -> Json {
    let ds = crew.ds();
    let row = |c: &Chest| {
        let mut o = vec![("at", j::cell(c.at)), ("state", j::s(c.state_name()))];
        if c.out() {
            o.push(("why", j::s(&c.why)));
            o.push(("tries", j::i(i64::from(c.tries))));
            o.push(("by", j::s(&c.by)));
            o.push(("t", j::n(c.tried_at)));
        }
        if let State::Unreachable(Some(n)) = c.state {
            o.push(("nearest", j::cell(n)));
        }
        j::o(o)
    };
    let l = ds.chests.iter().filter(|c| !only_out || c.out());
    j::a(l.map(row).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chest_retry_is_another_bots_or_after_a_change_or_two_minutes() {
        let t = |me: &str, tries, age, changed| due(me, "a", tries, age, changed, false);
        assert!(!t("b", 1, 19_000.0, false));
        assert!(t("b", 1, 20_000.0, false), "another bot soon");
        assert!(!t("a", 1, 119_000.0, false));
        assert!(t("a", 1, 120_000.0, false), "at the latest after 2 min");
        assert!(!t("b", 2, 100_000.0, false));
        assert!(t("b", 2, 105_000.0, false), "another bot first");
        assert!(!t("a", 3, 4_000.0, true));
        assert!(t("a", 3, 5_000.0, true), "the site changed");
    }
    #[test]
    fn chest_reason_names_the_nearest_cell() {
        let w = "no plan (no more cells, 412 cells from 1,2,3, closest -4,65,6 (0 temps); 0 null; goal a/b over c)";
        assert_eq!(closest(w), Some([-4, 65, 6]));
        assert_eq!(closest("cancelled"), None);
    }
    #[test]
    fn chest_halves() {
        assert_eq!(other_half("left", "north", [5, 0, 5]), Some([6, 0, 5]));
        assert_eq!(other_half("right", "north", [6, 0, 5]), Some([5, 0, 5]));
        assert_eq!(other_half("single", "north", [6, 0, 5]), None);
    }
}
