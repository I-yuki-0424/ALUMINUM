//! Kit: the items a group of strokes needs, carried in full shulker boxes and unpacked at the lane's end (docs/proposed/build-order/unit-sweep-kit.md).
//!
//! - [`need`]: exact counts from the clicks and the length, plus 2 %.
//! - [`Stock`]: the crew's stock index, one entry per chest slot. A bot reserves whole boxes and stacks before it walks, so two bots never go
//!   for the same box and nobody walks for nothing.
//! - [`Source`]: `fetch` (the trip to the chests) and `refill` (between two strokes, away from the chests). [`Boxes`] is the survival supply;
//!   the given kit (`BUILD_KIT=given`, placement alone) is `host::service::kit_given`.
//!
//! The windows, the walks and the digging are build/supply.rs's public steps ([`supply::open`], [`supply::take`], ...) over its [`Walker`].

use super::types::{Axis, Stroke};
use crate::build::drive::trips::near_container;
use crate::build::supply::{
    self, get, is_shulker, is_tool, CancelFn, GotoOpts, Hands, Stack, Walker,
};
use crate::build::survey::{replaceable, watery};
use crate::nav::env::Step;
use crate::work::ordmap::{bump, Counts};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

/// What a kit's food can be, best first; [`FOOD_N`] of it, topped up below [`FOOD_LOW`].
pub const FOOD: [&str; 8] = [
    "cooked_beef",
    "cooked_porkchop",
    "golden_carrot",
    "cooked_mutton",
    "cooked_chicken",
    "bread",
    "baked_potato",
    "cooked_cod",
];
const FOOD_N: f64 = 16.0;
const FOOD_LOW: f64 = 8.0;
/// Pickaxes, best first; a kit holds the one in use and one spare.
pub const PICKS: [&str; 4] = [
    "netherite_pickaxe",
    "diamond_pickaxe",
    "iron_pickaxe",
    "stone_pickaxe",
];
const PICK_N: f64 = 2.0;
/// A need of at most this many stacks is small: taken loose, or out of a box that stays the chest's.
const SMALL: f64 = 4.0;
/// Pack slots a trip leaves free beside the working stacks (a picked up box, rubble).
const SPARE: usize = 2;
/// How long the window of another bot may still show what was just taken from a slot (ms).
const GHOST_MS: f64 = 1000.0;
/// How long a bot waits for a box another bot is taking a small need out of (ms).
const LENT_MS: f64 = 30000.0;

// ---- what the strokes need --------------------------------------------------------------------------------------------------------------

/// Food and pickaxes of a kit nobody has to find (the given kit).
pub fn extras() -> Counts {
    vec![
        (FOOD[0].to_string(), FOOD_N),
        (PICKS[2].to_string(), PICK_N),
    ]
}

/// How often a stroke's slice is repeated (a part of a period counts whole).
pub fn slices(s: &Stroke) -> u64 {
    let len = u64::from(s.from.abs_diff(s.to)) + 1;
    len.div_ceil(u64::from(s.period.max(1)))
}

/// Item name and count for these strokes: per item its clicks times the slices, plus 2 % (rounded up), in the order the strokes ask.
pub fn need(strokes: &[&Stroke]) -> Vec<(String, u32)> {
    let mut sum: Vec<(String, u64)> = Vec::new();
    for s in strokes {
        for c in &s.clicks {
            let Some(it) = s.items.get(usize::from(c.item)) else {
                continue;
            };
            match sum.iter_mut().find(|e| e.0 == *it) {
                Some(e) => e.1 += slices(s),
                None => sum.push((it.clone(), slices(s))),
            }
        }
    }
    sum.into_iter()
        .map(|(k, n)| {
            (
                k,
                u32::try_from((n * 102).div_ceil(100)).unwrap_or(u32::MAX),
            )
        })
        .collect()
}

/// [`need`] as supply's counts.
pub fn wants(strokes: &[&Stroke]) -> Counts {
    need(strokes)
        .into_iter()
        .map(|(k, n)| (k, f64::from(n)))
        .collect()
}

/// Whether one of the strokes may use world cell `c` (`off`: the blueprint's corner in the world): a cell its clicks fill, or its lane with the
/// floor, the body and a jump's head room. The whole run counts whatever the phase.
pub fn used_by(strokes: &[&Stroke], off: [i32; 3], c: [i32; 3]) -> bool {
    let p = [c[0] - off[0], c[1] - off[1], c[2] - off[2]];
    strokes.iter().any(|s| {
        let (a, cross) = match s.axis {
            Axis::X => (p[0], p[2]),
            Axis::Z => (p[2], p[0]),
        };
        (s.from.min(s.to)..=s.from.max(s.to)).contains(&a)
            && ((cross == s.feet[1] && (s.feet[0] - 1..=s.feet[0] + 2).contains(&p[1]))
                || s.clicks.iter().any(|k| k.y == p[1] && k.c == cross))
    })
}

// ---- the pack --------------------------------------------------------------------------------------------------------------------------

fn full_box(it: &Stack) -> bool {
    is_shulker(&it.name) && !it.holds.is_empty()
}
/// The pack as it is now: with a window open its player half (the bot's own inventory follows only when the window closes).
fn pack_now(h: &Hands) -> Vec<Stack> {
    let b = h.io.bot();
    let Some(w) = b.inv.current.as_ref() else {
        return supply::pack(&b);
    };
    (w.inventory_start..w.inventory_end)
        .filter_map(|i| {
            Some(supply::stack(
                &b,
                i + 9 - w.inventory_start,
                w.slots.get(i)?.as_ref()?,
            ))
        })
        .collect()
}
/// `n` more of `k` wanted.
pub fn raise(want: &mut Counts, k: &str, n: f64) {
    bump(want, k, n);
}
/// Is the stack the bot's own (food, tools, a bed, its temporary block), whatever the strokes need?
pub fn own(name: &str, temp: Option<&str>) -> bool {
    Some(name) == temp
        || FOOD.contains(&name)
        || matches!(name, "shears" | "bucket" | "flint_and_steel")
        || ["_pickaxe", "_shovel", "_axe", "_hoe", "_sword", "_bed"]
            .iter()
            .any(|e| name.ends_with(e))
}
/// What lies loose in the pack (a box with contents is not an item; an empty one is).
pub fn loose(pack: &[Stack]) -> Counts {
    let mut o = Counts::new();
    for it in pack.iter().filter(|i| !full_box(i)) {
        bump(&mut o, &it.name, it.count);
    }
    o
}
/// What the pack holds, its boxes' contents included.
pub fn carried_all(pack: &[Stack]) -> Counts {
    let mut o = Counts::new();
    supply::container_totals(pack, &mut o);
    o
}
/// How many more of `name` fit, one slot kept free for the box on the ground.
pub fn room(pack: &[Stack], name: &str, stack: f64) -> f64 {
    let part: f64 = pack
        .iter()
        .filter(|i| i.name == name && !full_box(i))
        .map(|i| (stack - i.count).max(0.0))
        .sum();
    part + (supply::free_slots(pack) - 1.0).max(0.0) * stack
}
/// `want` less `have`, what is missing.
pub fn missing(want: &Counts, have: &Counts) -> Counts {
    want.iter()
        .map(|(k, n)| (k.clone(), n - get(have, k)))
        .filter(|e| e.1 > 0.0)
        .collect()
}
/// The pack slots of the boxes a trip brings back: boxes none of whose kinds is short in the loose stacks, and empty boxes over the need.
pub fn returns(pack: &[Stack], need: &Counts) -> Vec<usize> {
    let have = loose(pack);
    let mut spare = have.clone();
    let mut out = Vec::new();
    for it in pack.iter().filter(|i| is_shulker(&i.name)) {
        if full_box(it) {
            if it.holds.iter().all(|(k, _)| get(&have, k) >= get(need, k)) {
                out.push(it.slot);
            }
        } else if get(&spare, &it.name) > get(need, &it.name) {
            bump(&mut spare, &it.name, -it.count);
            out.push(it.slot);
        }
    }
    out
}

/// The hotbar as a stroke names it: a stack of `items[i]` in hotbar slot i (an item the pack lacks is left out).
pub async fn arrange(h: &Hands, items: &[String]) -> Result<(), String> {
    for i in 0..items.len().min(9) {
        if let Some(slot) = to_hand(&h.pack(), items, i) {
            h.click(slot, i as i8, 2)?;
            h.sleep_c(80.0).await;
        }
    }
    Ok(())
}
/// The slot item `i` of `items` comes from when its place in the hotbar holds something else. Also the place of an item before it that the pack
/// has none of: a stroke's second run does not need them all.
fn to_hand(pack: &[Stack], items: &[String], i: usize) -> Option<usize> {
    let is = |s: &Stack, i: usize| s.name == items[i] && !full_box(s);
    if pack.iter().any(|s| s.slot == 36 + i && is(s, i)) {
        return None;
    }
    let from = pack.iter().filter(|s| {
        let placed = (36..36 + i).contains(&s.slot) && is(s, s.slot - 36);
        is(s, i) && s.slot >= 9 && s.slot < 45 && !placed
    });
    from.max_by(|a, b| a.count.total_cmp(&b.count).then(b.slot.cmp(&a.slot)))
        .map(|s| s.slot)
}

// ---- the stock index -------------------------------------------------------------------------------------------------------------------

/// Slots of a double chest.
const CHEST: usize = 54;
/// Temporary blocks a bot keeps to climb with, and the pack slots they take.
const TEMPS: f64 = 128.0;
const TEMP_SLOTS: usize = 2;

/// The pack slots of the bot's own things, its temporary blocks counted as what it keeps of them.
pub fn own_slots(pack: &[Stack], temp: Option<&str>) -> usize {
    let mine = pack.iter().filter(|s| own(&s.name, temp));
    let temps = mine.clone().filter(|s| Some(&*s.name) == temp).count();
    mine.count() - temps + temps.min(TEMP_SLOTS)
}
/// The pack slots that go away before a trip: what `want` does not ask for, whole stacks over it, temporary blocks over [`TEMPS`], and the boxes
/// with contents (unless `boxes`). Never the bot's own things.
pub fn surplus(pack: &[Stack], want: &Counts, temp: Option<&str>, boxes: bool) -> Vec<usize> {
    let mut kept = Counts::new();
    let mut out = Vec::new();
    for it in pack {
        let keep = if full_box(it) {
            boxes
        } else if Some(&*it.name) == temp {
            get(&kept, &it.name) < get(want, &it.name).max(TEMPS)
        } else {
            own(&it.name, temp) || get(&kept, &it.name) < get(want, &it.name)
        };
        if !keep {
            out.push(it.slot);
        } else if !full_box(it) {
            bump(&mut kept, &it.name, it.count);
        }
    }
    out
}
/// Items that go in no shulker box: one to a slot of the pack, however far the lane.
pub fn unpackable(name: &str) -> bool {
    is_shulker(name)
}

/// One slot of a chest.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub name: String,
    pub count: f64,
    /// what a box holds (empty: a loose stack, or an empty box)
    pub holds: Counts,
    /// the bot it is reserved for
    pub by: Option<String>,
    /// reserved only until a small need is taken out of it: the box comes back
    pub lent: bool,
}
/// A (double) chest as it was last seen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chest {
    pub at: [i32; 3],
    pub read: bool,
    pub slots: BTreeMap<usize, Slot>,
    /// slot -> when something was taken out of it
    taken: BTreeMap<usize, f64>,
    /// who reads it, until when
    reader: Option<(String, f64)>,
    /// when its window was last seen
    pub seen: f64,
    /// the ordinary builder has been at it since
    pub stale: bool,
    /// it took nothing more with this many slots used (0: not met yet)
    full_at: usize,
    /// why it could not be read: the reason, by whom, when, how often (tried again as drive/chests.rs `due` says)
    failed: Option<(String, String, f64, u32)>,
    /// the crew's chest list (drive/chests.rs) has it as left out: nothing is put into it
    out: bool,
}
impl Chest {
    fn room(&self) -> usize {
        let cap = if self.full_at > 0 {
            self.full_at
        } else {
            CHEST
        };
        cap.saturating_sub(self.slots.len())
    }
}
/// How a reserved slot is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// the whole box is carried
    Box,
    /// a loose stack
    Loose,
    /// the box is set down beside the chest, the small need taken out, the box put back
    Lend,
}
/// One thing a trip takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub chest: usize,
    pub slot: usize,
    pub item: String,
    pub how: How,
}

/// The crew's stock index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stock {
    pub chests: Vec<Chest>,
    /// lent boxes out of their chest: who has one, what it holds
    loans: Vec<(String, Counts)>,
    /// where each bot opens its lent box just now
    aside: HashMap<String, [i32; 3]>,
}
/// The index as the crew shares it.
pub type SharedStock = Arc<Mutex<Stock>>;

fn lk(s: &SharedStock) -> MutexGuard<'_, Stock> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl Stock {
    pub fn new(sites: &[[i32; 3]]) -> Stock {
        Stock {
            chests: sites
                .iter()
                .map(|at| Chest {
                    at: *at,
                    ..Chest::default()
                })
                .collect(),
            loans: Vec::new(),
            aside: HashMap::new(),
        }
    }
    /// The index as `sites` for the crew.
    pub fn shared(sites: &[[i32; 3]]) -> SharedStock {
        Arc::new(Mutex::new(Stock::new(sites)))
    }
    /// The next chest nobody has read or is reading, now read by `me`: the crew's bots share the first read.
    fn claim_read(
        &mut self,
        me: &str,
        p: [f64; 3],
        now: f64,
        not: &HashSet<usize>,
    ) -> Option<usize> {
        let free = self.chests.iter().enumerate().filter(|(i, c)| {
            !c.read
                && !not.contains(i)
                && c.reader.as_ref().is_none_or(|r| r.0 == me || r.1 < now)
                && c.failed.as_ref().is_none_or(|(_, by, at, n)| {
                    crate::build::drive::chests::due(me, by, *n, now - at, false, false)
                })
        });
        // (the nearest one, the first of these)
        let far =
            |c: &Chest| (f64::from(c.at[0]) - p[0]).abs() + 2.0 * (f64::from(c.at[2]) - p[2]).abs();
        let i = free.min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?.0;
        self.chests[i].reader = Some((me.to_string(), now + 60000.0));
        Some(i)
    }
    /// Whether another bot is reading a chest right now.
    fn being_read(&self, me: &str, now: f64) -> bool {
        self.chests
            .iter()
            .any(|c| !c.read && c.reader.as_ref().is_some_and(|r| r.0 != me && r.1 >= now))
    }
    /// What chest `i`'s window shows now. A reservation stays on a slot whose contents did not change; a stack taken a moment ago that the
    /// window still shows is left out.
    pub fn refresh(&mut self, i: usize, items: &[Stack], now: f64) {
        let Some(c) = self.chests.get_mut(i) else {
            return;
        };
        c.taken.retain(|_, at| now - *at < GHOST_MS);
        let mut slots = BTreeMap::new();
        for it in items.iter().filter(|it| !c.taken.contains_key(&it.slot)) {
            let mut s = Slot {
                name: it.name.clone(),
                count: it.count,
                holds: if is_shulker(&it.name) {
                    it.holds.clone()
                } else {
                    Counts::new()
                },
                by: None,
                lent: false,
            };
            if let Some(o) = c.slots.get(&it.slot) {
                if o.name == s.name && o.count == s.count && o.holds == s.holds {
                    s.by.clone_from(&o.by);
                    s.lent = o.lent;
                }
            }
            slots.insert(it.slot, s);
        }
        c.slots = slots;
        c.read = true;
        c.seen = now;
        c.stale = false;
        c.reader = None;
        c.failed = None;
    }
    /// Chest `i` could not be read.
    fn fail(&mut self, i: usize, me: &str, why: &str, now: f64) {
        if let Some(c) = self.chests.get_mut(i) {
            let n = c.failed.as_ref().map_or(0, |f| f.3) + 1;
            c.reader = None;
            c.failed = Some((why.to_string(), me.to_string(), now, n));
        }
    }
    /// The chest at `at` is to be read again at once.
    pub fn again(&mut self, at: [i32; 3]) {
        if let Some(c) = self.chests.iter_mut().find(|c| c.at == at) {
            c.failed = None;
            c.read = false;
        }
    }
    /// The chests the crew's list has as left out now: exactly these.
    pub fn shut(&mut self, out: &[[i32; 3]]) {
        for c in &mut self.chests {
            c.out = out.contains(&c.at);
        }
    }
    /// The ordinary builder took from or put into the chest at `at`: what the index says of it is old.
    pub fn touched(&mut self, at: [i32; 3]) {
        for c in self.chests.iter_mut().filter(|c| c.at == at && c.read) {
            c.stale = true;
        }
    }
    /// What the index says of every chest is in doubt: the next trip that lacks something looks into them again.
    pub fn doubt(&mut self) {
        for c in self.chests.iter_mut().filter(|c| c.read) {
            c.stale = true;
        }
    }
    /// What each chest read so far holds, with the time it was seen.
    pub fn holds(&self) -> Vec<([i32; 3], Counts, f64)> {
        let seen = self.chests.iter().filter(|c| c.read);
        seen.map(|c| {
            let mut here = Counts::new();
            for s in c.slots.values() {
                if s.holds.is_empty() {
                    bump(&mut here, &s.name, s.count);
                }
                for (k, n) in &s.holds {
                    bump(&mut here, k, *n);
                }
            }
            (c.at, here, c.seen)
        })
        .collect()
    }
    /// The nearest chest to `p` with room for more, not one of `not` nor one that cannot be used.
    fn roomy(&self, p: [f64; 3], not: &HashSet<usize>) -> Option<usize> {
        let d = |c: &Chest| (f64::from(c.at[0]) - p[0]).abs() + (f64::from(c.at[2]) - p[2]).abs();
        (0..self.chests.len())
            .filter(|i| {
                let c = &self.chests[*i];
                !not.contains(i) && !c.out && c.failed.is_none() && c.room() > 0
            })
            .min_by(|x, y| d(&self.chests[*x]).total_cmp(&d(&self.chests[*y])))
    }
    /// What the chests read so far hold, as the old builder's supply read gives it.
    pub fn as_read(&self) -> supply::SupplyRead {
        let mut out = supply::SupplyRead {
            totals: Counts::new(),
            holds: Vec::new(),
            read: Vec::new(),
            failed: Vec::new(),
        };
        for c in &self.chests {
            if !c.read {
                out.failed.push(supply::Failed {
                    at: c.at,
                    why: Some(match &c.failed {
                        Some(f) => f.0.clone(),
                        None => supply::NOT_READ.into(),
                    }),
                });
                continue;
            }
            let mut here = Counts::new();
            for s in c.slots.values() {
                if s.holds.is_empty() {
                    bump(&mut here, &s.name, s.count);
                }
                for (k, n) in &s.holds {
                    bump(&mut here, k, *n);
                }
            }
            for (k, n) in &here {
                bump(&mut out.totals, k, *n);
            }
            out.holds.push((c.at, here));
            out.read.push(c.at);
        }
        out
    }
    /// The slot's contents left the chest.
    pub fn took(&mut self, p: &Pick, now: f64) {
        if let Some(c) = self.chests.get_mut(p.chest) {
            if let Some(Slot {
                by: Some(me),
                holds,
                lent: true,
                ..
            }) = c.slots.remove(&p.slot)
            {
                self.loans.push((me, holds));
            }
            c.taken.insert(p.slot, now);
        }
    }
    /// Nothing is reserved for (or being read by) `me` any more.
    pub fn release(&mut self, me: &str) {
        self.loans.retain(|l| l.0 != me);
        self.aside.remove(me);
        for c in &mut self.chests {
            if c.reader.as_ref().is_some_and(|r| r.0 == me) {
                c.reader = None;
            }
            for s in c.slots.values_mut().filter(|s| s.by.as_deref() == Some(me)) {
                s.by = None;
                s.lent = false;
            }
        }
    }
    /// The first of `names` the chests hold unreserved, loose or in a box; a box on loan counts (it comes back).
    fn first_of(&self, names: &[&str]) -> Option<String> {
        let here = |n: &str| {
            let mut slots = self.chests.iter().flat_map(|c| c.slots.values());
            slots.any(|s| (s.by.is_none() || s.lent) && (s.name == n || get(&s.holds, n) > 0.0))
                || self.loans.iter().any(|l| get(&l.1, n) > 0.0)
        };
        names.iter().find(|n| here(n)).map(|n| n.to_string())
    }
    /// Reserve for `me` what covers `miss` (in its order, every item its first pick before any its second) within `slots` free pack slots,
    /// not from the chests `not`. Whole boxes, the fewest; a small need loose, else out of a lent box. Empty: there is nothing to walk for.
    pub fn reserve(
        &mut self,
        me: &str,
        miss: &Counts,
        stack: &dyn Fn(&str) -> f64,
        slots: usize,
        not: &HashSet<usize>,
    ) -> Vec<Pick> {
        // (slot, amount of the item), most first
        type At = ((usize, usize), f64);
        // the fewest entries that cover n: the smallest that covers the rest, else the largest
        fn cover(mut l: Vec<At>, n: &mut f64) -> Vec<(usize, usize)> {
            let mut out = Vec::new();
            while *n > 0.0 && !l.is_empty() {
                let i = l.iter().rposition(|e| e.1 >= *n).unwrap_or(0);
                let e = l.remove(i);
                *n -= e.1;
                out.push(e.0);
            }
            out
        }
        let mut used: HashSet<(usize, usize)> = HashSet::new();
        let mut lists: Vec<(f64, Vec<Pick>)> = Vec::new();
        for (name, n) in miss {
            let free = || {
                self.chests
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !not.contains(i))
                    .flat_map(|(i, c)| c.slots.iter().map(move |(k, s)| ((i, *k), s)))
                    .filter(|(_, s)| s.by.is_none())
            };
            let sorted = |mut l: Vec<At>| {
                l.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
                l
            };
            // (a mixed box already picked for another item brings this one too)
            let mut n = n - free()
                .filter(|e| used.contains(&e.0))
                .map(|e| get(&e.1.holds, name))
                .sum::<f64>();
            if n <= 0.0 {
                continue;
            }
            let stacks = (n / stack(name)).ceil();
            let piles = sorted(
                free()
                    .filter(|e| !used.contains(&e.0) && e.1.holds.is_empty() && e.1.name == *name)
                    .map(|e| (e.0, e.1.count))
                    .collect(),
            );
            let boxes = sorted(
                free()
                    .filter(|e| !used.contains(&e.0) && get(&e.1.holds, name) > 0.0)
                    .map(|e| (e.0, get(&e.1.holds, name)))
                    .collect(),
            );
            let mut list = Vec::new();
            let mut add = |l: Vec<(usize, usize)>, how: How| {
                for (chest, slot) in l {
                    used.insert((chest, slot));
                    list.push(Pick {
                        chest,
                        slot,
                        item: name.clone(),
                        how,
                    });
                }
            };
            let mut cost = 1.0;
            if stacks <= SMALL && piles.iter().map(|e| e.1).sum::<f64>() >= n {
                add(cover(piles, &mut n), How::Loose);
            } else if let Some(b) = boxes.iter().rfind(|e| stacks <= SMALL && e.1 > 2.0 * n) {
                cost = stacks + 1.0;
                add(vec![b.0], How::Lend);
            } else {
                add(cover(boxes, &mut n), How::Box);
                add(cover(piles, &mut n), How::Loose);
            }
            lists.push((cost, list));
        }
        let mut left = slots as f64;
        let mut out = Vec::new();
        for round in 0..lists.iter().map(|l| l.1.len()).max().unwrap_or(0) {
            for (cost, l) in &lists {
                if let Some(p) = l.get(round).filter(|_| *cost <= left) {
                    left -= cost;
                    out.push(p.clone());
                }
            }
        }
        for p in &out {
            if let Some(s) = self.chests[p.chest].slots.get_mut(&p.slot) {
                s.by = Some(me.to_string());
                s.lent = p.how == How::Lend;
            }
        }
        out
    }
    /// For the shelf: per kind of `miss` its loose stacks if they cover it, else one box, the one with the most; `n` picks at most, all marked
    /// as on loan (others wait until they are set down).
    pub fn for_shelf(
        &mut self,
        me: &str,
        miss: &Counts,
        n: usize,
        not: &HashSet<usize>,
    ) -> Vec<Pick> {
        let mut out: Vec<Pick> = Vec::new();
        for (name, need) in miss {
            if out.len() >= n {
                break;
            }
            let free = || {
                let c = self.chests.iter().enumerate();
                c.filter(|(i, _)| !not.contains(i))
                    .flat_map(|(i, c)| c.slots.iter().map(move |(k, s)| ((i, *k), s)))
                    .filter(|(_, s)| s.by.is_none())
            };
            let mut piles: Vec<((usize, usize), f64)> = free()
                .filter(|(_, s)| s.holds.is_empty() && s.name == *name)
                .map(|(at, s)| (at, s.count))
                .collect();
            piles.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            let best = free()
                .filter(|(_, s)| get(&s.holds, name) > 0.0)
                .max_by(|a, b| {
                    let g = |e: &((usize, usize), &Slot)| get(&e.1.holds, name);
                    g(a).total_cmp(&g(b)).then(b.0.cmp(&a.0))
                })
                .map(|e| e.0);
            let (mut sum, mut l) = (0.0, Vec::new());
            for (at, c) in &piles {
                if sum < *need {
                    sum += c;
                    l.push(*at);
                }
            }
            let how = if sum >= *need || best.is_none() {
                How::Loose
            } else {
                // (a box another bot is bringing: wait for that one)
                if self.lent_out(me, &vec![(name.clone(), *need)]) {
                    continue;
                }
                l = best.into_iter().collect();
                How::Lend
            };
            for (chest, slot) in l.into_iter().take(n - out.len()) {
                if let Some(s) = self.chests[chest].slots.get_mut(&slot) {
                    s.by = Some(me.to_string());
                    s.lent = how == How::Lend;
                }
                out.push(Pick {
                    chest,
                    slot,
                    item: name.clone(),
                    how,
                });
            }
        }
        out
    }
    /// Boxes to carry for `miss`: per kind the fewest that cover it, at most `n` in all.
    pub fn boxes_of(
        &mut self,
        me: &str,
        miss: &Counts,
        n: usize,
        not: &HashSet<usize>,
    ) -> Vec<Pick> {
        let mut out: Vec<Pick> = Vec::new();
        for (name, need) in miss {
            let mut left = *need;
            while left > 0.0 && out.len() < n {
                let free = self
                    .chests
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !not.contains(i))
                    .flat_map(|(i, c)| c.slots.iter().map(move |(k, s)| ((i, *k), s)))
                    .filter(|(_, s)| s.by.is_none() && get(&s.holds, name) > 0.0)
                    .map(|(at, s)| (at, get(&s.holds, name)));
                // the smallest that covers the rest, else the largest
                let best = free.min_by(|a, b| {
                    let key = |v: f64| if v >= left { (0, v) } else { (1, -v) };
                    let (x, y) = (key(a.1), key(b.1));
                    x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then(a.0.cmp(&b.0))
                });
                let Some(((chest, slot), has)) = best else {
                    break;
                };
                if let Some(s) = self.chests[chest].slots.get_mut(&slot) {
                    s.by = Some(me.to_string());
                }
                left -= has;
                out.push(Pick {
                    chest,
                    slot,
                    item: name.clone(),
                    how: How::Box,
                });
            }
        }
        out
    }
    /// Is there any of it in the chests, or on its way to the shelf?
    pub fn has(&self, name: &str) -> bool {
        let mut all = self.chests.iter().flat_map(|c| c.slots.values());
        all.any(|s| s.name == name || get(&s.holds, name) > 0.0)
            || self.loans.iter().any(|l| get(&l.1, name) > 0.0)
    }
    /// Whether another bot has a box on loan that holds something of `miss` (it comes back in a moment).
    fn lent_out(&self, me: &str, miss: &Counts) -> bool {
        let here = self.chests.iter().flat_map(|c| c.slots.values());
        here.filter(|s| s.lent)
            .filter_map(|s| Some((s.by.as_ref()?, &s.holds)))
            .chain(self.loans.iter().map(|l| (&l.0, &l.1)))
            .any(|(by, holds)| by != me && miss.iter().any(|(k, _)| get(holds, k) > 0.0))
    }
}

// ---- the sources -----------------------------------------------------------------------------------------------------------------------

/// The bot as a source drives it.
pub struct Body<'a> {
    pub hands: &'a Hands,
    pub mover: &'a mut dyn Walker,
    pub cancel: CancelFn,
    pub log: &'a (dyn Fn(&str) + Send + Sync),
    /// the temporary block the bot climbs with: never cleared
    pub temp: Option<String>,
}
/// What a fetch or a refill left missing (empty: all there).
pub type Short = Counts;

/// Where a bot's items come from.
pub trait Source: Send {
    /// The kit for `strokes` (several: as many as the pack takes), food and a spare pickaxe with it. Boxes may stay packed.
    fn fetch<'a>(
        &'a mut self,
        b: &'a mut Body<'_>,
        strokes: &'a [&'a Stroke],
    ) -> Step<'a, Result<Short, String>>;
    /// Between two strokes, where the bot stands: the loose stacks for `next`, the hotbar as `next[0]` names it. `later`: every stroke of the
    /// build not finished yet (none of their cells is used), `off` the blueprint's corner in the world.
    fn refill<'a>(
        &'a mut self,
        b: &'a mut Body<'_>,
        next: &'a [&'a Stroke],
        later: &'a [&'a Stroke],
        off: [i32; 3],
    ) -> Step<'a, Result<Short, String>>;
    /// What strokes left over, all but `want` and the bot's own things, back into the stock. How many stacks found no place.
    fn stow<'a>(&'a mut self, _b: &'a mut Body<'_>, _want: &'a Counts) -> Step<'a, usize> {
        Box::pin(async { 0 })
    }
    /// Items in the pack that are no stroke's but stay there (the contents of containers it has still to fill): never a leftover.
    fn spare(&mut self, _items: Counts) {}
    fn stats(&self) -> Stats {
        Stats::default()
    }
}

/// Which source a build uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Boxes,
    Given,
}
/// `BUILD_KIT`: unset or `boxes` = the supply, `given` = the given kit; anything else is refused.
pub fn kind_of(v: Option<&str>) -> Result<Kind, String> {
    match v {
        None | Some("" | "boxes") => Ok(Kind::Boxes),
        Some("given") => Ok(Kind::Given),
        Some(o) => Err(format!("BUILD_KIT={o}: boxes | given")),
    }
}

/// What a bot's supply did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// fetches that walked to the chests for something
    pub trips: u32,
    /// of these, the ones that brought nothing
    pub empty: u32,
    pub refills: u32,
    /// boxes set down and taken up again
    pub opened: u32,
    /// times leftovers were put away, and stacks for which there was no room
    pub stows: u32,
    pub stuck: u32,
}
impl Stats {
    /// For the job's stats: (name, value).
    pub fn all(&self) -> [(&'static str, u32); 6] {
        [
            ("kitTrips", self.trips),
            ("kitEmpty", self.empty),
            ("kitRefills", self.refills),
            ("kitOpened", self.opened),
            ("kitStows", self.stows),
            ("kitStuck", self.stuck),
        ]
    }
}

/// Loose stacks of a kind whose rest is carried in a box; fewer when the kinds are too many for that.
const WORKING: f64 = 4.0;
const WORKINGS: [f64; 3] = [WORKING, 2.0, 1.0];

/// What of `want` is carried loose in `room` pack slots, and what comes along in closed boxes: the kinds with the most stacks, when they are
/// too many (a bot that leaves a long lane for more finds its way back closed by what it built).
pub fn split(want: &Counts, room: f64, size: &dyn Fn(&str) -> f64) -> (Counts, Counts) {
    let slots = |(loose, packed): &(Counts, Counts)| {
        let l = loose.iter().map(|(k, n)| (n / size(k).max(1.0)).ceil());
        let p = packed
            .iter()
            .map(|(k, n)| (n / size(k).max(1.0) / 27.0).ceil());
        l.sum::<f64>() + p.sum::<f64>()
    };
    let mut best = split_at(want, room, size, WORKING);
    for w in WORKINGS {
        let s = split_at(want, room, size, w);
        if slots(&s) < slots(&best) {
            best = s;
        }
        if slots(&best) <= room {
            break;
        }
    }
    best
}
fn split_at(
    want: &Counts,
    room: f64,
    size: &dyn Fn(&str) -> f64,
    working: f64,
) -> (Counts, Counts) {
    let stacks = |k: &str, n: f64| (n / size(k).max(1.0)).ceil();
    let mut loose = want.clone();
    let mut packed = Counts::new();
    loop {
        let slots: f64 = loose.iter().map(|(k, n)| stacks(k, *n)).sum::<f64>()
            + packed
                .iter()
                .map(|(k, n): &(String, f64)| (stacks(k, *n) / 27.0).ceil())
                .sum::<f64>();
        let most = loose
            .iter_mut()
            .filter(|(k, n)| !unpackable(k) && stacks(k, *n) > working + 1.0)
            .max_by(|a, b| stacks(&a.0, a.1).total_cmp(&stacks(&b.0, b.1)));
        let Some((k, n)) = most.filter(|_| slots > room) else {
            return (loose, packed);
        };
        let keep = working * size(k);
        packed.push((k.clone(), *n - keep));
        *n = keep;
    }
}

/// Where the crew's open boxes stand: the old builder's depot (it takes from them, finds them again and puts them away at the end), never in
/// the build's own box (`lo` .. `hi`, both in it).
#[derive(Clone)]
pub struct Shelf {
    pub depot: supply::Depot,
    pub lo: [i32; 3],
    pub hi: [i32; 3],
}

/// The survival supply of one bot over the crew's stock.
pub struct Boxes {
    pub stock: SharedStock,
    pub me: String,
    pub stats: Stats,
    /// boxes are set down once beside the chests and everybody takes loose stacks out of them (None: whole boxes are carried)
    pub shelf: Option<Shelf>,
    /// the closed boxes in the pack belong to the trip under way
    keep: bool,
    /// [`Source::spare`]
    spared: Counts,
}
impl Drop for Boxes {
    fn drop(&mut self) {
        lk(&self.stock).release(&self.me);
    }
}

fn count_boxes(h: &Hands) -> usize {
    h.pack().iter().filter(|i| is_shulker(&i.name)).count()
}

/// Within reach of the chest at `at`.
async fn go(b: &mut Body<'_>, at: [i32; 3]) -> Result<(), String> {
    let r = b
        .mover
        .goto(
            at,
            GotoOpts {
                goal: Some(Arc::new(near_container((at[0], at[1], at[2])))),
                see: Some(at),
                cancel: Some(b.cancel.clone()),
                max_nodes: Some(40000),
                ..GotoOpts::default()
            },
        )
        .await?;
    if !r.ok {
        return Err(format!("not reached: {}", r.why.unwrap_or_default()));
    }
    supply::near(b.hands, b.mover, at).await
}

/// Where the other players stand.
fn others(h: &Hands) -> Vec<[f64; 3]> {
    let bot = h.io.bot();
    let st = &bot.session.state;
    let all = st.entities().into_iter();
    all.filter(|e| e.username.is_some() && Some(e.id) != st.me)
        .map(|e| e.position)
        .collect()
}
/// Nobody in the way of a box at `c`, with `r` cells between its middle and any other player.
fn clear_of(others: &[[f64; 3]], c: [i32; 3], r: f64) -> bool {
    others.iter().all(|p| {
        (p[0] - f64::from(c[0]) - 0.5)
            .abs()
            .max((p[2] - f64::from(c[2]) - 0.5).abs())
            >= r
            || (p[1] - f64::from(c[1])).abs() >= 2.0
    })
}

/// The cells a box can be set down on from where the bot stands: beside it, on a floor, free with the lid's cell, none `used`; first the ones
/// with floor around them (the broken box cannot fall off).
fn spots(b: &mut Body<'_>, used: &(dyn Fn([i32; 3]) -> bool + Send + Sync)) -> Vec<[i32; 3]> {
    let (f, v) = (b.mover.feet(), b.mover.view());
    let who = others(b.hands);
    let floor = |x: i32, z: i32| v.stands(x, f[1] - 1, z);
    let mut l: Vec<(usize, i32, [i32; 3])> = Vec::new();
    for dx in -1..=1 {
        for dz in -1..=1 {
            let c = [f[0] + dx, f[1], f[2] + dz];
            // (a server refuses a box in a cell somebody stands in)
            if (dx, dz) == (0, 0)
                || used(c)
                || !clear_of(&who, c, 0.85)
                || !floor(c[0], c[2])
                || !v.fits(c[0], c[1], c[2])
            {
                continue;
            }
            let open = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .filter(|d| !floor(c[0] + d.0, c[2] + d.1))
                .count();
            l.push((open, dx.abs() + dz.abs(), c));
        }
    }
    l.sort_unstable();
    l.into_iter().map(|e| e.2).collect()
}

/// A shelf is at most this far from its chest (the old builder looks for boxes within `supply::DEPOT_R`).
const SHELF: i32 = 13;
/// Boxes one bot carries from the chests to the shelf at once.
const CARRY: usize = 4;

/// A free shelf cell near the bot and the chest at `at`: two rows of boxes, then an aisle, every eighth column free to walk through; not
/// beside a chest, not in the build's box, not in a cell of `taken`.
fn shelf_cell(
    b: &mut Body<'_>,
    s: &Shelf,
    at: [i32; 3],
    chests: &HashSet<[i32; 3]>,
    taken: &[[i32; 3]],
) -> Option<[i32; 3]> {
    let (p, v) = (b.hands.pos(), b.mover.view());
    let who = others(b.hands);
    let mut l: Vec<(i32, [i32; 3])> = Vec::new();
    for dx in -SHELF..=SHELF {
        for dz in -SHELF..=SHELF {
            let c = [at[0] + dx, at[1], at[2] + dz];
            if c[2].rem_euclid(3) != 1 && c[0].rem_euclid(8) != 7 {
                let d = (f64::from(c[0]) + 0.5 - p[0]).abs() + (f64::from(c[2]) + 0.5 - p[2]).abs();
                l.push((d as i32, c));
            }
        }
    }
    l.sort_unstable();
    l.into_iter().map(|e| e.1).find(|c| {
        // the aisle beside it: where a bot stands to take from it
        let aisle = c[2] + if c[2].rem_euclid(3) == 0 { 1 } else { -1 };
        let site = |k: usize| c[k] >= s.lo[k] - 2 && c[k] <= s.hi[k] + 2;
        !(site(0) && site(2))
            && !taken.contains(c)
            && !(-2..=3).any(|x| (-2..=2).any(|z| chests.contains(&[c[0] - x, c[1], c[2] - z])))
            && v.stands(c[0], c[1] - 1, c[2])
            && v.fits(c[0], c[1], c[2])
            && v.stands(c[0], c[1] - 1, aisle)
            && v.fits(c[0], c[1], aisle)
            && clear_of(&who, *c, 0.85)
    })
}

/// How far a bot goes from a chest to open a lent box, and the room it has there for itself.
const ASIDE: i32 = 14;
const ELBOW: i32 = 4;

/// A cell away from the chest at `at` and from everybody else where `me` opens a box: at the chest the others stand in the way of the box
/// and pick it up when it breaks. `taken`: the cells other bots have chosen. None: no such cell in sight.
fn aside(b: &mut Body<'_>, at: [i32; 3], taken: &[[i32; 3]]) -> Option<[i32; 3]> {
    let (f, v) = (b.mover.feet(), b.mover.view());
    let who = others(b.hands);
    let free = |x: i32, z: i32| v.stands(x, f[1] - 1, z) && v.fits(x, f[1], z);
    let mut l: Vec<(i32, [i32; 3])> = Vec::new();
    for dx in -ASIDE..=ASIDE {
        for dz in -ASIDE..=ASIDE {
            let c = [at[0] + dx, f[1], at[2] + dz];
            if dx.abs().max(dz.abs()) >= 3 {
                l.push(((c[0] - f[0]).abs() + (c[2] - f[2]).abs(), c));
            }
        }
    }
    l.sort_unstable();
    l.into_iter().map(|e| e.1).find(|c| {
        let near = |o: &[i32; 3]| (o[0] - c[0]).abs().max((o[2] - c[2]).abs()) < ELBOW;
        !taken.iter().any(near)
            && clear_of(&who, *c, f64::from(ELBOW) - 1.0)
            && (-1..=1).all(|x| (-1..=1).all(|z| free(c[0] + x, c[2] + z)))
    })
}

/// Wild flowers of the Overworld (what else grows there is [`replaceable`]).
const FLOWERS: [&str; 17] = [
    "dandelion",
    "poppy",
    "blue_orchid",
    "allium",
    "azure_bluet",
    "red_tulip",
    "orange_tulip",
    "white_tulip",
    "pink_tulip",
    "oxeye_daisy",
    "cornflower",
    "lily_of_the_valley",
    "sunflower",
    "lilac",
    "rose_bush",
    "peony",
    "sweet_berry_bush",
];

/// Does it grow there by itself, or lie there as snow? Never a torch, a wire or a sign: they may be somebody's.
fn weed(name: &str) -> bool {
    let n = crate::build::state::bare(name);
    let grows = replaceable(n) && !n.ends_with("air") && !watery(n);
    grows && !matches!(n, "light" | "structure_void") || FLOWERS.contains(&n)
}

/// (TASK-20261216-101) Break what grows in the cell `c` for a box and in the bot's own: no face is in sight through it, and beside the chests on
/// natural ground grass may be on every cell.
async fn weeded(b: &mut Body<'_>, c: [i32; 3]) {
    for at in [b.mover.feet(), c] {
        if b.hands.block_at(at).is_some_and(|(n, _)| weed(&n)) {
            b.mover.dig(at).await;
        }
    }
}

/// Break the box at `c` and pick it up.
async fn take_up(b: &mut Body<'_>, c: [i32; 3]) -> Result<(), String> {
    let h = b.hands;
    let n0 = count_boxes(h);
    if !b.mover.dig(c).await && !b.mover.dig(c).await {
        return Err(format!(
            "the box at {},{},{} does not break",
            c[0], c[1], c[2]
        ));
    }
    for i in 0..40 {
        if count_boxes(h) > n0 {
            return Ok(());
        }
        if i == 10 {
            // it popped out of reach: onto its cell
            let _ = b.mover.goto(c, GotoOpts::default()).await;
        }
        h.sleep_c(100.0).await;
    }
    Err(format!(
        "the box from {},{},{} was not picked up (bot at {:?}, boxes {n0}, {} slots free, the cell {:?}, items in sight {:?})",
        c[0],
        c[1],
        c[2],
        h.pos(),
        h.free_slots(),
        h.block_at(c),
        h.item_entities()
    ))
}

/// Loose stacks up to `want` out of the open box; when slots are short, loose stacks nothing in `want` or `spared` asks for go into it first.
async fn unload(h: &Hands, want: &Counts, spared: &Counts) -> Result<(), String> {
    let size = |k: &str| supply::stack_of_bot(&h.io.bot(), k);
    let short = missing(want, &loose(&pack_now(h)));
    let inside = supply::carried(&h.window_items());
    let needs: f64 = short
        .iter()
        .map(|(k, n)| (n.min(get(&inside, k)) / size(k)).ceil())
        .sum();
    let mut lack = needs + 1.0 - supply::free_slots(&pack_now(h));
    let mut space = 27 - h.window_items().len().min(27);
    for it in pack_now(h) {
        if lack <= 0.0 || space == 0 {
            break;
        }
        if is_shulker(&it.name)
            || is_tool(&it.name)
            || FOOD.contains(&&*it.name)
            || supply::has(want, &it.name)
            || supply::has(spared, &it.name)
        {
            continue;
        }
        supply::shift(h, supply::win_slot(h, it.slot)).await?;
        lack -= 1.0;
        space -= 1;
    }
    for (k, _) in &short {
        for it in h.window_items().iter().filter(|i| i.name == *k) {
            let pack = pack_now(h);
            let n = (get(want, k) - get(&loose(&pack), k))
                .min(room(&pack, k, size(k)))
                .min(it.count);
            if n < 1.0 {
                break;
            }
            supply::take(h, it, n, true).await?;
        }
    }
    h.sleep_c(200.0).await;
    Ok(())
}

impl Boxes {
    pub fn new(stock: SharedStock, me: &str) -> Boxes {
        Boxes {
            stock,
            me: me.to_string(),
            stats: Stats::default(),
            shelf: None,
            keep: false,
            spared: Counts::new(),
        }
    }
    /// `want` and what is spared.
    fn kept(&self, want: &Counts) -> Counts {
        let mut all = want.clone();
        for (k, n) in &self.spared {
            bump(&mut all, k, *n);
        }
        all
    }

    /// Every chest read once, the crew's bots sharing them out; a chest that cannot be read is said and left out.
    pub async fn read_all(&self, b: &mut Body<'_>) {
        let h = b.hands;
        let mut failed = HashSet::new();
        while !(b.cancel)() {
            let i = lk(&self.stock).claim_read(&self.me, h.pos(), h.date_now(), &failed);
            let Some(i) = i else {
                if !lk(&self.stock).being_read(&self.me, h.date_now()) {
                    return;
                }
                h.sleep(250.0, "wait: another bot reads the stock").await;
                continue;
            };
            if let Err(e) = self.visit(b, i, &[], None).await {
                let at = {
                    let mut s = lk(&self.stock);
                    if (b.cancel)() {
                        s.chests[i].reader = None;
                    } else {
                        s.fail(i, &self.me, &e, h.date_now());
                    }
                    s.chests[i].at
                };
                (b.log)(&format!(
                    "[kit] {}: chest {},{},{} not read: {e}",
                    self.me, at[0], at[1], at[2]
                ));
                failed.insert(i);
            }
        }
    }

    /// One chest: boxes back (`back`: what the kit needs, None = none), the reserved slots out, the index brought up to date.
    async fn visit(
        &self,
        b: &mut Body<'_>,
        i: usize,
        picks: &[Pick],
        back: Option<&Counts>,
    ) -> Result<(), String> {
        let h = b.hands;
        let at = lk(&self.stock).chests[i].at;
        go(b, at).await?;
        supply::open(h, at).await?;
        let r: Result<(), String> = async {
            // out first: a full chest takes boxes back only then
            for p in picks {
                let live = supply::live_slot(h, p.slot);
                let same = lk(&self.stock).chests[i]
                    .slots
                    .get(&p.slot)
                    .is_some_and(|s| {
                        s.by.as_deref() == Some(&*self.me)
                            && live.as_ref().is_some_and(|l| {
                                l.name == s.name && l.count == s.count && l.holds == s.holds
                            })
                    });
                if same {
                    supply::shift(h, p.slot).await?;
                    lk(&self.stock).took(p, h.date_now());
                }
            }
            if let Some(need) = back {
                for slot in returns(&pack_now(h), need) {
                    // (a lent box just taken out still has to be opened)
                    let lent = pack_now(h).iter().any(|s| {
                        s.slot == slot
                            && picks
                                .iter()
                                .any(|p| p.how == How::Lend && get(&s.holds, &p.item) > 0.0)
                    });
                    if !lent {
                        supply::shift(h, supply::win_slot(h, slot)).await?;
                    }
                }
            }
            h.sleep_c(250.0).await;
            lk(&self.stock).refresh(i, &h.window_items(), h.date_now());
            Ok(())
        }
        .await;
        supply::close_safe(h).await;
        h.sleep_c(250.0).await;
        r
    }

    /// Loose stacks up to `want` out of the pack's boxes, each set down, opened, broken and picked up again.
    async fn unpack(
        &mut self,
        b: &mut Body<'_>,
        want: &Counts,
        used: &(dyn Fn([i32; 3]) -> bool + Send + Sync),
    ) -> Result<(), String> {
        let h = b.hands;
        while !(b.cancel)() {
            let pack = h.pack();
            let have = loose(&pack);
            // the box with the least of the first missing kind: it is empty soonest
            let next = missing(want, &have).iter().find_map(|(k, _)| {
                pack.iter()
                    .filter(|s| full_box(s) && get(&s.holds, k) > 0.0)
                    .min_by(|a, b| get(&a.holds, k).total_cmp(&get(&b.holds, k)))
                    .cloned()
            });
            let Some(bx) = next else { return Ok(()) };
            let mut at = None;
            for c in spots(b, used) {
                weeded(b, c).await;
                // every box has the same name: the one wanted goes into the hand first
                let slot = h
                    .pack()
                    .iter()
                    .find(|s| s.name == bx.name && s.holds == bx.holds)
                    .map(|s| s.slot);
                let Some(slot) = slot else { break };
                {
                    let mut bot = h.io.bot();
                    bot.inv_op(|inv, out| inv.equip(slot as i64, "hand", out))
                        .map_err(|e| crate::skills::commands::item::inv_message(&e))?;
                }
                h.sleep_c(100.0).await;
                match b.mover.place_item(&bx.name, c, "up").await {
                    Ok(()) => {
                        at = Some(c);
                        break;
                    }
                    Err(e) => (b.log)(&format!(
                        "[kit] {}: no box at {},{},{}: {e}",
                        self.me, c[0], c[1], c[2]
                    )),
                }
            }
            let Some(c) = at else {
                return Err("no free cell beside the bot for a box".into());
            };
            self.stats.opened += 1;
            let mut r = supply::open(h, c).await;
            if r.is_err() {
                r = supply::open(h, c).await;
            }
            if r.is_ok() {
                r = unload(h, want, &self.spared).await;
                supply::close_safe(h).await;
                h.sleep_c(150.0).await;
            }
            take_up(b, c).await?;
            r?;
            if missing(want, &loose(&h.pack())) == missing(want, &have) {
                // the pack is full
                return Ok(());
            }
        }
        Ok(())
    }

    /// Food and pickaxes short of a kit's share, over what the pack has.
    fn with_own(&self, blocks: &Counts, all0: &Counts) -> Counts {
        let mut want = blocks.clone();
        let total = |l: &[&str]| l.iter().map(|k| get(all0, k)).sum::<f64>();
        let s = lk(&self.stock);
        for (kinds, low, n) in [(&FOOD[..], FOOD_LOW, FOOD_N), (&PICKS[..], PICK_N, PICK_N)] {
            let have = total(kinds);
            if have < low {
                if let Some(k) = s.first_of(kinds) {
                    // (over what it has of that kind: the rest of the need may be another kind)
                    want.push((k.clone(), n - have + get(all0, &k)));
                }
            }
        }
        want
    }

    /// The loose stacks of `want` out of the shelf's box `c`; an emptied one is taken up. False: there is no such box any more.
    async fn take_from(
        &mut self,
        b: &mut Body<'_>,
        c: &supply::BoxRef,
        want: &Counts,
        s: &Shelf,
    ) -> Result<bool, String> {
        let h = b.hands;
        let at = c.lock().unwrap_or_else(|e| e.into_inner()).cell();
        let gone = |h: &Hands| !h.block_at(at).is_some_and(|(n, _)| is_shulker(&n));
        let off = || {
            let mut d = s.depot.lock().unwrap_or_else(|e| e.into_inner());
            d.retain(|x| !Arc::ptr_eq(x, c));
        };
        if gone(h) {
            off();
            return Ok(false);
        }
        let p = h.pos();
        let d = [0, 1, 2].map(|k| f64::from(at[k]) + 0.5 - p[k] - if k == 1 { 1.62 } else { 0.0 });
        if d.iter().map(|v| v * v).sum::<f64>() > 9.0 {
            go(b, at).await?;
        }
        if supply::open(h, at).await.is_err() {
            if gone(h) {
                off();
                return Ok(false);
            }
            go(b, at).await?;
            supply::open(h, at).await?;
        }
        let r = unload(h, want, &self.spared).await;
        let left = supply::carried(&h.window_items());
        let empty = left.is_empty();
        c.lock().unwrap_or_else(|e| e.into_inner()).holds = Some(left);
        supply::close_safe(h).await;
        h.sleep_c(50.0).await;
        r?;
        if empty {
            off();
            // (another bot that picks it up puts it away as well)
            let _ = take_up(b, at).await;
        }
        Ok(true)
    }

    /// The boxes of the pack that hold something down on the shelf near the chest at `at`.
    async fn shelve(&mut self, b: &mut Body<'_>, s: &Shelf, at: [i32; 3]) -> Result<(), String> {
        let h = b.hands;
        let chests: HashSet<[i32; 3]> = lk(&self.stock).chests.iter().map(|c| c.at).collect();
        let mut no: Vec<[i32; 3]> = Vec::new();
        while !(b.cancel)() {
            let Some(bx) = h.pack().into_iter().find(full_box) else {
                return Ok(());
            };
            let mut taken: Vec<[i32; 3]> = {
                let k = lk(&self.stock);
                let o = k.aside.iter().filter(|e| *e.0 != self.me);
                o.map(|e| *e.1).collect()
            };
            taken.extend(&no);
            let Some(c) = shelf_cell(b, s, at, &chests, &taken) else {
                return Err("no free cell for a box on the shelf".into());
            };
            lk(&self.stock).aside.insert(self.me.clone(), c);
            let r: Result<(), String> = async {
                go(b, c).await?;
                weeded(b, c).await;
                // every box has the same name: the one wanted goes into the hand first
                let slot = h
                    .pack()
                    .iter()
                    .find(|x| x.name == bx.name && x.holds == bx.holds)
                    .map(|x| x.slot)
                    .ok_or("the box is gone")?;
                {
                    let mut bot = h.io.bot();
                    bot.inv_op(|inv, out| inv.equip(slot as i64, "hand", out))
                        .map_err(|e| crate::skills::commands::item::inv_message(&e))?;
                }
                h.sleep_c(50.0).await;
                b.mover.place_item(&bx.name, c, "up").await
            }
            .await;
            lk(&self.stock).aside.remove(&self.me);
            match r {
                Ok(()) => {
                    self.stats.opened += 1;
                    let d = supply::DepotBox {
                        x: c[0],
                        y: c[1],
                        z: c[2],
                        facing: Some("up".into()),
                        holds: Some(bx.holds.clone()),
                        ..supply::DepotBox::default()
                    };
                    let mut l = s.depot.lock().unwrap_or_else(|e| e.into_inner());
                    l.push(Arc::new(Mutex::new(d)));
                }
                Err(e) => {
                    (b.log)(&format!(
                        "[kit] {}: no box at {},{},{}: {e}",
                        self.me, c[0], c[1], c[2]
                    ));
                    no.push(c);
                    if no.len() > 6 {
                        return Err(e);
                    }
                }
            }
        }
        Ok(())
    }

    /// A trip with a shelf: what stands there first, a kind nobody has set down yet out of the chests, for everybody.
    async fn shelf_trip(
        &mut self,
        b: &mut Body<'_>,
        blocks: &Counts,
        s: &Shelf,
    ) -> Result<Short, String> {
        let h = b.hands;
        let short = |h: &Hands| missing(blocks, &loose(&h.pack()));
        if short(h).is_empty() {
            return Ok(Counts::new());
        }
        self.read_all(b).await;
        let all0 = loose(&h.pack());
        let want = self.with_own(blocks, &all0);
        let (mut walked, mut not) = (false, HashSet::new());
        let mut bad: Vec<supply::BoxRef> = Vec::new();
        let size = |k: &str| supply::stack_of_bot(&h.io.bot(), k);
        // what the strokes before left over goes back first: its slots are needed, and others wait for it
        let kept = self.kept(&want);
        if !surplus(&h.pack(), &kept, b.temp.as_deref(), self.keep).is_empty() {
            walked = true;
            self.put_all(b, &want).await;
        }
        let mut t0 = h.date_now();
        while !(b.cancel)() {
            let miss = missing(&want, &loose(&h.pack()));
            let fits = |k: &str| room(&h.pack(), k, size(k)) >= 1.0;
            let miss: Counts = miss.into_iter().filter(|(k, _)| fits(k)).collect();
            if miss.is_empty() {
                break;
            }
            let p = h.pos();
            let next = {
                let d = s.depot.lock().unwrap_or_else(|e| e.into_inner());
                let mut best: Option<(f64, supply::BoxRef)> = None;
                for c in d.iter().filter(|c| !bad.iter().any(|x| Arc::ptr_eq(x, c))) {
                    let q = c.lock().unwrap_or_else(|e| e.into_inner());
                    // (None: set down by the old builder and never looked into)
                    let has = q
                        .holds
                        .as_ref()
                        .is_some_and(|l| miss.iter().any(|(k, _)| get(l, k) > 0.0));
                    let far =
                        (f64::from(q.x) + 0.5 - p[0]).abs() + (f64::from(q.z) + 0.5 - p[2]).abs();
                    drop(q);
                    if has && best.as_ref().is_none_or(|x| far < x.0) {
                        best = Some((far, c.clone()));
                    }
                }
                best.map(|x| x.1)
            };
            if let Some(c) = next {
                walked = true;
                let have = loose(&h.pack());
                let r = self.take_from(b, &c, &want, s).await;
                if let Err(e) = &r {
                    (b.log)(&format!("[kit] {}: a box of the shelf: {e}", self.me));
                }
                if r.is_err() || missing(&miss, &loose(&h.pack())) == missing(&miss, &have) {
                    bad.push(c);
                }
                t0 = h.date_now();
                continue;
            }
            let free = supply::free_slots(&h.pack()) as usize;
            let picks = lk(&self.stock).for_shelf(&self.me, &miss, free.clamp(1, CARRY), &not);
            if picks.is_empty() {
                if h.date_now() - t0 < 2.0 * LENT_MS && lk(&self.stock).lent_out(&self.me, &miss) {
                    h.sleep(250.0, "wait: a box another bot sets down").await;
                    continue;
                }
                // what the ordinary builder has put into a chest since the index saw it
                let old = {
                    let k = lk(&self.stock);
                    (0..k.chests.len()).find(|i| k.chests[*i].stale && !not.contains(i))
                };
                if let Some(i) = old {
                    if let Err(e) = self.visit(b, i, &[], None).await {
                        (b.log)(&format!("[kit] {}: a chest read again: {e}", self.me));
                        not.insert(i);
                    }
                    continue;
                }
                break;
            }
            walked = true;
            let mut chests: Vec<usize> = picks.iter().map(|p| p.chest).collect();
            chests.sort_unstable();
            chests.dedup();
            let mut last = None;
            for i in chests {
                let here: Vec<Pick> = picks.iter().filter(|p| p.chest == i).cloned().collect();
                let at = lk(&self.stock).chests[i].at;
                if let Err(e) = self.visit(b, i, &here, Some(&want)).await {
                    (b.log)(&format!(
                        "[kit] {}: chest {},{},{}: {e}",
                        self.me, at[0], at[1], at[2]
                    ));
                    not.insert(i);
                }
                last = Some(at);
            }
            let r = match last {
                Some(at) => self.shelve(b, s, at).await,
                None => Ok(()),
            };
            lk(&self.stock).release(&self.me);
            t0 = h.date_now();
            if let Err(e) = r {
                // no shelf here: the boxes as they were carried before there was one
                (b.log)(&format!("[kit] {}: {e}", self.me));
                self.unpack(b, &want, &|_| false).await?;
                break;
            }
        }
        if walked {
            self.stats.trips += 1;
            let all = loose(&h.pack());
            if !want.iter().any(|(k, _)| get(&all, k) > get(&all0, k)) {
                self.stats.empty += 1;
            }
        }
        Ok(short(h))
    }

    /// Closed boxes with `packed` out of the chests into the pack (what is not to be had is left out: the bot comes back for it).
    async fn carry(&mut self, b: &mut Body<'_>, packed: &Counts, loose_too: &Counts) {
        let mut not = HashSet::new();
        for _ in 0..3 {
            let inside = {
                let mut o = Counts::new();
                for i in b.hands.pack().iter().filter(|i| full_box(i)) {
                    for (k, n) in &i.holds {
                        bump(&mut o, k, *n);
                    }
                }
                o
            };
            let miss = missing(packed, &inside);
            let free = supply::free_slots(&b.hands.pack()) as usize;
            let picks = lk(&self.stock).boxes_of(&self.me, &miss, free, &not);
            if picks.is_empty() || (b.cancel)() {
                break;
            }
            let mut want = loose_too.clone();
            for (k, n) in packed {
                // (a box is kept as long as its kind is short in the loose stacks)
                bump(&mut want, k, *n);
            }
            let mut chests: Vec<usize> = picks.iter().map(|p| p.chest).collect();
            chests.sort_unstable();
            chests.dedup();
            for i in chests {
                let here: Vec<Pick> = picks.iter().filter(|p| p.chest == i).cloned().collect();
                if let Err(e) = self.visit(b, i, &here, Some(&want)).await {
                    (b.log)(&format!("[kit] {}: a box to carry: {e}", self.me));
                    not.insert(i);
                }
            }
            lk(&self.stock).release(&self.me);
        }
    }

    /// [`surplus`] into the chests with room, then into the shelf's open boxes. How many stacks found no place.
    async fn put_all(&mut self, b: &mut Body<'_>, want: &Counts) -> usize {
        let h = b.hands;
        let want = &self.kept(want);
        let temp = b.temp.clone();
        let keep = self.keep;
        let left = |h: &Hands| surplus(&h.pack(), want, temp.as_deref(), keep).len();
        if left(h) == 0 {
            return 0;
        }
        self.stats.stows += 1;
        let mut not = HashSet::new();
        while left(h) > 0 && !(b.cancel)() {
            let Some(i) = lk(&self.stock).roomy(h.pos(), &not) else {
                break;
            };
            not.insert(i);
            if let Err(e) = self.put_away(b, i, want).await {
                (b.log)(&format!("[kit] {}: leftovers not put away: {e}", self.me));
                if e.starts_with("not reached") {
                    return left(h);
                }
            } else if left(h) > 0 {
                let c = &mut lk(&self.stock).chests[i];
                c.full_at = c.slots.len().max(1);
            }
        }
        if let Some(s) = self.shelf.clone() {
            let mut l: Vec<supply::BoxRef> = {
                let d = s.depot.lock().unwrap_or_else(|e| e.into_inner());
                d.iter().cloned().collect()
            };
            // (a stack of a kind not full still has its slot)
            let used = |c: &supply::BoxRef| -> f64 {
                let c = c.lock().unwrap_or_else(|e| e.into_inner());
                let size = |k: &str| supply::stack_of_bot(&h.io.bot(), k);
                c.holds.as_ref().map_or(27.0, |l| {
                    l.iter().map(|(k, n)| (n / size(k)).ceil() + 1.0).sum()
                })
            };
            l.retain(|c| used(c) < 24.0);
            for c in l.into_iter().take(4) {
                if left(h) == 0 || (b.cancel)() {
                    break;
                }
                let at = c.lock().unwrap_or_else(|e| e.into_inner()).cell();
                let r: Result<(), String> = async {
                    go(b, at).await?;
                    supply::open(h, at).await?;
                    let r = async {
                        let pack = pack_now(h);
                        for slot in surplus(&pack, want, temp.as_deref(), keep) {
                            if pack.iter().any(|s| s.slot == slot && is_shulker(&s.name)) {
                                continue;
                            }
                            supply::shift(h, supply::win_slot(h, slot)).await?;
                        }
                        h.sleep_c(150.0).await;
                        let holds = supply::carried(&h.window_items());
                        c.lock().unwrap_or_else(|e| e.into_inner()).holds = Some(holds);
                        Ok(())
                    }
                    .await;
                    supply::close_safe(h).await;
                    r
                }
                .await;
                if let Err(e) = r {
                    (b.log)(&format!("[kit] {}: no leftovers into a box: {e}", self.me));
                }
            }
        }
        let n = left(h);
        if n > 0 {
            self.stats.stuck += n as u32;
            (b.log)(&format!(
                "[kit] {}: no room in the stock for {n} stacks it does not need",
                self.me
            ));
        }
        n
    }

    /// The loose stacks `want` does not ask for (not the bot's own things) and the boxes it does not need into chest `i`.
    async fn put_away(&mut self, b: &mut Body<'_>, i: usize, want: &Counts) -> Result<(), String> {
        let h = b.hands;
        let at = lk(&self.stock).chests[i].at;
        go(b, at).await?;
        supply::open(h, at).await?;
        let r: Result<(), String> = async {
            for slot in surplus(&pack_now(h), want, b.temp.as_deref(), self.keep) {
                supply::shift(h, supply::win_slot(h, slot)).await?;
            }
            h.sleep_c(150.0).await;
            lk(&self.stock).refresh(i, &h.window_items(), h.date_now());
            Ok(())
        }
        .await;
        supply::close_safe(h).await;
        h.sleep_c(100.0).await;
        r
    }

    async fn trip(&mut self, b: &mut Body<'_>, blocks: &Counts) -> Result<Short, String> {
        let h = b.hands;
        let short = |h: &Hands| missing(blocks, &carried_all(&h.pack()));
        if short(h).is_empty() {
            return Ok(Counts::new());
        }
        self.read_all(b).await;
        let all0 = carried_all(&h.pack());
        let want = self.with_own(blocks, &all0);
        let (mut walked, mut not) = (false, HashSet::new());
        let t0 = h.date_now();
        while !(b.cancel)() {
            let pack = h.pack();
            let miss = missing(&want, &carried_all(&pack));
            // a working stack of every kind still packed needs its slot later
            let have = loose(&pack);
            let working = blocks.iter().filter(|(k, _)| get(&have, k) == 0.0).count();
            let slots = (supply::free_slots(&pack) as usize).saturating_sub(working + SPARE);
            let picks = {
                let reg = &h.io.bot().kit.reg.clone();
                let size = |k: &str| supply::stack_of(reg.item_by_name(k).map(|d| d.stack_size));
                lk(&self.stock).reserve(&self.me, &miss, &size, slots, &not)
            };
            if picks.is_empty() {
                if h.date_now() - t0 < LENT_MS && lk(&self.stock).lent_out(&self.me, &miss) {
                    h.sleep(500.0, "wait: a box on loan to another bot").await;
                    continue;
                }
                break;
            }
            walked = true;
            let mut chests: Vec<usize> = picks.iter().map(|p| p.chest).collect();
            chests.sort_unstable();
            chests.dedup();
            while !chests.is_empty() && !(b.cancel)() {
                let p = h.pos();
                let far = |i: &usize| {
                    let at = lk(&self.stock).chests[*i].at;
                    (f64::from(at[0]) + 0.5 - p[0]).abs() + (f64::from(at[2]) + 0.5 - p[2]).abs()
                };
                let k = (0..chests.len())
                    .min_by(|a, b| far(&chests[*a]).total_cmp(&far(&chests[*b])))
                    .unwrap_or(0);
                let i = chests.swap_remove(k);
                let here: Vec<Pick> = picks.iter().filter(|p| p.chest == i).cloned().collect();
                let mut r = self.visit(b, i, &here, Some(&want)).await;
                let lent: Counts = want
                    .iter()
                    .filter(|w| here.iter().any(|p| p.how == How::Lend && p.item == w.0))
                    .cloned()
                    .collect();
                if r.is_ok() && !lent.is_empty() {
                    let at = lk(&self.stock).chests[i].at;
                    let taken: Vec<[i32; 3]> = {
                        let s = lk(&self.stock);
                        let o = s.aside.iter().filter(|e| *e.0 != self.me);
                        o.map(|e| *e.1).collect()
                    };
                    if let Some(c) = aside(b, at, &taken) {
                        lk(&self.stock).aside.insert(self.me.clone(), c);
                        // (not there: the box is opened where the bot stands)
                        let _ = b.mover.goto(c, GotoOpts::default()).await;
                    }
                    r = self.unpack(b, &lent, &|_| false).await;
                    lk(&self.stock).aside.remove(&self.me);
                    // the box back at once: the others may wait for it
                    r = self.visit(b, i, &[], Some(&want)).await.and(r);
                    lk(&self.stock).loans.retain(|l| l.0 != self.me);
                }
                if let Err(e) = r {
                    let at = lk(&self.stock).chests[i].at;
                    (b.log)(&format!(
                        "[kit] {}: chest {},{},{}: {e}",
                        self.me, at[0], at[1], at[2]
                    ));
                    not.insert(i);
                }
            }
            lk(&self.stock).release(&self.me);
        }
        if walked {
            self.stats.trips += 1;
            let all = carried_all(&h.pack());
            if !want.iter().any(|(k, _)| get(&all, k) > get(&all0, k)) {
                self.stats.empty += 1;
            }
        }
        Ok(short(h))
    }
}

impl Source for Boxes {
    fn fetch<'a>(
        &'a mut self,
        b: &'a mut Body<'_>,
        strokes: &'a [&'a Stroke],
    ) -> Step<'a, Result<Short, String>> {
        Box::pin(async move {
            let want = wants(strokes);
            let r = match self.shelf.clone() {
                Some(s) => {
                    let size = |k: &str| supply::stack_of_bot(&b.hands.io.bot(), k);
                    let mine = own_slots(&b.hands.pack(), b.temp.as_deref());
                    let spared: f64 = self.spared.iter().map(|(k, n)| (n / size(k)).ceil()).sum();
                    let room = 36.0 - (mine + SPARE) as f64 - spared;
                    let (want, packed) = split(&want, room, &size);
                    let r = self.shelf_trip(b, &want, &s).await;
                    if !packed.is_empty() && !(b.cancel)() {
                        self.carry(b, &packed, &want).await;
                        // no closed box of a kind left in the chests (it stands open on the shelf): more of it loose
                        let mut inside = Counts::new();
                        for i in b.hands.pack().iter().filter(|i| full_box(i)) {
                            for (k, n) in &i.holds {
                                bump(&mut inside, k, *n);
                            }
                        }
                        let miss = missing(&packed, &inside);
                        if !miss.is_empty() && !(b.cancel)() {
                            let mut more = want.clone();
                            for (k, n) in &miss {
                                bump(&mut more, k, *n);
                            }
                            self.keep = true;
                            let r = self.shelf_trip(b, &more, &s).await;
                            self.keep = false;
                            lk(&self.stock).release(&self.me);
                            return r;
                        }
                    }
                    r
                }
                None => self.trip(b, &want).await,
            };
            lk(&self.stock).release(&self.me);
            r
        })
    }
    fn refill<'a>(
        &'a mut self,
        b: &'a mut Body<'_>,
        next: &'a [&'a Stroke],
        later: &'a [&'a Stroke],
        off: [i32; 3],
    ) -> Step<'a, Result<Short, String>> {
        Box::pin(async move {
            let mut want = wants(next);
            if self.shelf.is_some() {
                // a kind that is in a box of the pack comes out a few stacks at a time, so that the others keep their slots
                let pack = b.hands.pack();
                for (k, n) in &mut want {
                    if pack.iter().any(|s| full_box(s) && get(&s.holds, k) > 0.0) {
                        let size = supply::stack_of_bot(&b.hands.io.bot(), k);
                        *n = n.min(WORKING * size);
                    }
                }
            }
            if !missing(&want, &loose(&b.hands.pack())).is_empty() {
                self.stats.refills += 1;
                let used = |c: [i32; 3]| used_by(next, off, c) || used_by(later, off, c);
                if let Err(e) = self.unpack(b, &want, &used).await {
                    // in the middle of a lane every cell beside the body is some later stroke's; the box stands there for a moment only
                    if !e.starts_with("no free cell") {
                        return Err(e);
                    }
                    self.unpack(b, &want, &|c| used_by(next, off, c)).await?;
                }
            }
            if let Some(s) = next.first() {
                arrange(b.hands, &s.items).await?;
            }
            Ok(missing(&want, &loose(&b.hands.pack())))
        })
    }
    fn stow<'a>(&'a mut self, b: &'a mut Body<'_>, want: &'a Counts) -> Step<'a, usize> {
        Box::pin(self.put_all(b, want))
    }
    fn spare(&mut self, items: Counts) {
        self.spared = items;
    }
    fn stats(&self) -> Stats {
        self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::super::types::{Click, Floor, Touch};
    use super::*;

    fn c(v: &[(&str, f64)]) -> Counts {
        v.iter().map(|(k, n)| (k.to_string(), *n)).collect()
    }
    fn stroke(
        from: i32,
        to: i32,
        period: u16,
        items: &[&str],
        clicks: &[(u16, u8, i32, i32)],
    ) -> Stroke {
        Stroke {
            id: 0,
            bundle: 0,
            level: 0,
            axis: Axis::X,
            dir: if from <= to { 1 } else { -1 },
            from,
            to,
            feet: [5, 0],
            jump: true,
            period,
            items: items.iter().map(|s| s.to_string()).collect(),
            states: Vec::new(),
            clicks: clicks
                .iter()
                .map(|&(phase, item, y, c)| Click {
                    phase,
                    lead: 0,
                    y,
                    c,
                    item,
                    state: 0,
                    face: 1,
                    cursor: [0.5; 3],
                    yaw: 0.0,
                    pitch: 0.0,
                    head: false,
                    touch: Touch::Edge,
                })
                .collect(),
            floor: Floor::Ground,
            after: Vec::new(),
        }
    }
    fn bx(slot: usize, item: &str, n: f64) -> Stack {
        Stack {
            slot,
            name: "white_shulker_box".into(),
            count: 1.0,
            type_: 1,
            holds: if n > 0.0 {
                c(&[(item, n)])
            } else {
                Counts::new()
            },
        }
    }
    fn pile(slot: usize, item: &str, n: f64) -> Stack {
        Stack {
            slot,
            name: item.into(),
            count: n,
            type_: 2,
            holds: Counts::new(),
        }
    }
    /// The largest cause of the standstill of 2026-12-16: bots full of what strokes had left over put it into the nearest chest, which was full, and went
    /// on with a full pack; and a kit of many kinds that did not fit was never complete.
    #[test]
    fn kit_leftovers_go_where_there_is_room() {
        let own = [pile(9, "dirt", 64.0), pile(10, "dirt", 64.0)];
        let pack = [
            own.as_slice(),
            &[
                pile(11, "dirt", 64.0),
                pile(12, "hopper", 64.0),
                pile(13, "hopper", 64.0),
                pile(14, "chest", 20.0),
                pile(15, "iron_pickaxe", 1.0),
            ],
        ]
        .concat();
        assert_eq!(
            surplus(&pack, &c(&[("hopper", 50.0)]), Some("dirt"), false),
            [11, 13, 14]
        );
        assert_eq!(own_slots(&pack, Some("dirt")), 3);
        let full: Vec<Stack> = (0..CHEST).map(|i| pile(i, "stone", 64.0)).collect();
        let mut s = stock(&[full, vec![pile(0, "stone", 64.0)]]);
        s.chests[1].at = [9, 0, 0];
        let near = [0.0, 0.0, 0.0];
        assert_eq!(s.roomy(near, &HashSet::new()), Some(1));
        // one the crew cannot use is no place for them, until it can be
        s.shut(&[s.chests[1].at]);
        assert_eq!(s.roomy(near, &HashSet::new()), None);
        s.shut(&[]);
        s.fail(1, "a", "not reached", 0.0);
        assert_eq!(s.roomy(near, &HashSet::new()), None);
        s.again(s.chests[1].at);
        assert_eq!(s.roomy(near, &HashSet::new()), Some(1));
        s.chests[1].full_at = 1;
        assert_eq!(s.roomy(near, &HashSet::new()), None);
    }
    /// A second run that needs no more of the first item: its place in the hotbar held the only stack of the second one, and the bot asked for
    /// that for good.
    #[test]
    fn kit_hand_takes_a_stack_out_of_the_place_of_an_item_not_carried() {
        let items = ["chest", "smooth_quartz_stairs"].map(String::from);
        let pack = [pile(36, "smooth_quartz_stairs", 64.0)];
        assert_eq!(to_hand(&pack, &items, 0), None);
        assert_eq!(to_hand(&pack, &items, 1), Some(36));
        let pack = [pile(36, "chest", 4.0), pile(37, "chest", 64.0)];
        assert_eq!(to_hand(&pack, &items, 0), None);
        assert_eq!(to_hand(&pack, &items, 1), None);
    }
    /// What a bot carries for containers it has still to fill is no leftover.
    #[test]
    fn kit_contents_still_to_fill_are_no_leftovers() {
        let mut b = Boxes::new(Stock::shared(&[[0, 0, 0]]), "a");
        let pack = [
            pile(9, "paper", 64.0),
            pile(10, "hopper", 64.0),
            pile(11, "hopper", 64.0),
        ];
        let want = c(&[("hopper", 60.0)]);
        assert_eq!(surplus(&pack, &b.kept(&want), None, false), [9, 11]);
        b.spare(c(&[("paper", 5.0), ("hopper", 10.0)]));
        assert!(surplus(&pack, &b.kept(&want), None, false).is_empty());
    }

    /// Stroke 10 of the region (dispensers, chests, hoppers, ...): 33 stacks for 27 free slots. Shulker boxes go in no box.
    #[test]
    fn kit_of_many_kinds_fits_with_boxes() {
        let want = c(&[
            ("dispenser", 82.0),
            ("chest", 490.0),
            ("white_concrete", 82.0),
            ("hopper", 327.0),
            ("sticky_piston", 164.0),
            ("dropper", 245.0),
            ("repeater", 82.0),
            ("smooth_quartz_stairs", 164.0),
            ("smooth_quartz_slab", 164.0),
        ]);
        let slots = |l: &Counts| l.iter().map(|e| (e.1 / 64.0).ceil()).sum::<f64>();
        assert_eq!(slots(&want), 33.0);
        let (l, p) = split(&want, 27.0, &size);
        assert!(slots(&l) + p.len() as f64 <= 27.0, "{l:?} {p:?}");
        for (k, n) in &want {
            assert_eq!(get(&l, k) + get(&p, k), *n);
        }
        let (l, p) = split(&c(&[("white_shulker_box", 82.0)]), 27.0, &|_| 1.0);
        assert!(p.is_empty() && l.len() == 1);
    }

    fn stock(chests: &[Vec<Stack>]) -> Stock {
        let mut s = Stock::new(&vec![[0, 0, 0]; chests.len()]);
        for (i, l) in chests.iter().enumerate() {
            s.refresh(i, l, 0.0);
        }
        s
    }
    fn size(_: &str) -> f64 {
        64.0
    }

    #[test]
    fn kit_need_is_clicks_times_slices_plus_two_percent() {
        // 100 cells, period 1: two stone and one glass per slice
        let a = stroke(
            0,
            99,
            1,
            &["stone", "glass"],
            &[(0, 0, 4, 0), (0, 0, 4, 1), (0, 1, 6, 1)],
        );
        assert_eq!(
            need(&[&a]),
            vec![("stone".to_string(), 204), ("glass".to_string(), 102)]
        );
        // backwards, period 3 over 10 cells: the begun fourth slice counts; 4 of each = 4.08 -> 5
        let b = stroke(9, 0, 3, &["glass", "lever"], &[(0, 0, 4, 0), (2, 1, 4, 0)]);
        assert_eq!(slices(&b), 4);
        assert_eq!(
            need(&[&b]),
            vec![("glass".to_string(), 5), ("lever".to_string(), 5)]
        );
        // the sum is rounded once
        assert_eq!(
            need(&[&a, &b]),
            vec![
                ("stone".to_string(), 204),
                ("glass".to_string(), 107),
                ("lever".to_string(), 5)
            ]
        );
        assert!(need(&[]).is_empty());
    }

    #[test]
    fn kit_only_plants_are_broken_for_a_box() {
        assert!(weed("minecraft:short_grass") && weed("poppy") && weed("snow"));
        for n in [
            "air",
            "minecraft:cave_air",
            "water",
            "seagrass",
            "grass_block",
            "torch",
            "wall_torch",
            "redstone_wire",
            "oak_sign",
            "rail",
            "lever",
            "wheat",
        ] {
            assert!(!weed(n), "{n}");
        }
    }

    #[test]
    fn kit_spot_is_never_a_cell_of_a_stroke() {
        let s = stroke(0, 9, 1, &["stone"], &[(0, 0, 4, 2)]);
        let off = [100, 60, 200];
        for used in [
            [100, 65, 200],
            [109, 66, 200],
            [105, 67, 200],
            [105, 64, 200],
            [104, 64, 202],
        ] {
            assert!(used_by(&[&s], off, used), "{used:?}");
        }
        for free in [
            [110, 65, 200],
            [99, 65, 200],
            [105, 65, 201],
            [104, 65, 202],
        ] {
            assert!(!used_by(&[&s], off, free), "{free:?}");
        }
    }

    #[test]
    fn kit_two_bots_never_reserve_the_same_box() {
        let mut s = stock(&[vec![
            bx(0, "stone", 1728.0),
            bx(1, "stone", 1728.0),
            bx(2, "stone", 500.0),
        ]]);
        let no = HashSet::new();
        let want = c(&[("stone", 2000.0)]);
        let a = s.reserve("a", &want, &size, 20, &no);
        // the fewest boxes: a full one and the smallest that covers the rest
        assert_eq!(a.iter().map(|p| p.slot).collect::<Vec<_>>(), vec![0, 2]);
        let b = s.reserve("b", &want, &size, 20, &no);
        assert_eq!(b.iter().map(|p| p.slot).collect::<Vec<_>>(), vec![1]);
        // nothing left: no trip
        assert!(s.reserve("c", &want, &size, 20, &no).is_empty());
        s.release("b");
        assert_eq!(s.reserve("c", &want, &size, 20, &no).len(), 1);
    }

    #[test]
    fn kit_small_needs_are_loose_or_lent_and_the_pack_bounds_a_trip() {
        let no = HashSet::new();
        let mut s = stock(&[vec![
            pile(0, "stone", 64.0),
            bx(1, "stone", 1728.0),
            bx(2, "lever", 1728.0),
            bx(3, "stone", 1728.0),
        ]]);
        let p = s.reserve("a", &c(&[("stone", 50.0), ("lever", 10.0)]), &size, 20, &no);
        assert_eq!(
            p.iter().map(|p| (p.slot, p.how)).collect::<Vec<_>>(),
            vec![(0, How::Loose), (2, How::Lend)]
        );
        let lever = c(&[("lever", 1.0)]);
        assert!(s.lent_out("b", &lever) && !s.lent_out("a", &lever));
        // still on loan while it stands beside the chest
        s.took(&p[1], 0.0);
        assert!(s.lent_out("b", &lever));
        assert_eq!(s.first_of(&["stick", "lever"]).as_deref(), Some("lever"));
        s.release("a");
        assert!(!s.lent_out("b", &lever));
        // one slot: one box, though two are wanted
        assert_eq!(
            s.reserve("b", &c(&[("stone", 3000.0)]), &size, 1, &no)
                .len(),
            1
        );
        assert!(s
            .reserve("b", &c(&[("stone", 3000.0)]), &size, 0, &no)
            .is_empty());
    }

    #[test]
    fn kit_index_keeps_reservations_and_drops_ghosts() {
        let no = HashSet::new();
        let items = vec![bx(0, "stone", 1728.0), bx(1, "stone", 1728.0)];
        let mut s = stock(std::slice::from_ref(&items));
        let a = s.reserve("a", &c(&[("stone", 1000.0)]), &size, 9, &no);
        let b = s.reserve("b", &c(&[("stone", 1000.0)]), &size, 9, &no);
        s.took(&a[0], 5000.0);
        // b's window still shows both: a's box does not come back, b's stays b's
        s.refresh(0, &items, 5100.0);
        assert_eq!(s.chests[0].slots.len(), 1);
        assert_eq!(s.chests[0].slots[&b[0].slot].by.as_deref(), Some("b"));
    }

    #[test]
    fn kit_returns_empty_and_unneeded_boxes() {
        let pack = vec![
            bx(9, "", 0.0),
            bx(10, "stone", 500.0),
            bx(11, "glass", 64.0),
            pile(12, "stone", 64.0),
        ];
        assert_eq!(returns(&pack, &c(&[("stone", 100.0)])), vec![9, 11]);
        // the blueprint wants a shulker box: the empty one stays
        assert_eq!(
            returns(&pack, &c(&[("stone", 64.0), ("white_shulker_box", 1.0)])),
            vec![10, 11]
        );
        assert_eq!(room(&pack, "stone", 64.0), 31.0 * 64.0);
    }

    #[test]
    fn kit_kind_is_closed() {
        assert_eq!(kind_of(None), Ok(Kind::Boxes));
        assert_eq!(kind_of(Some("given")), Ok(Kind::Given));
        assert!(kind_of(Some("Given")).is_err());
    }
}
