//! The executor of strokes: one body runs a stroke with the lane motor ([`crate::act::rush`]) and clicks its repeated slice at running speed.
//! Everything is worked out before the run ([`Table`]: which uses become due when the body enters which cell); while running there is no path
//! search, no stance search and no ray test. The page: docs/proposed/build-order/unit-sweep-exec.md.
//!
//! How a [`Stroke`] is read (blueprint coordinates; `p` = the coordinate along the axis):
//!
//! - the body runs from cell `from` to cell `to` on the lane (`feet` = y, c); the clicked cells are those with `p` in the same range and
//!   `p mod period == phase` (`p` itself, not its distance from `from`: a lane run backwards repeats the same pattern);
//! - a click is due when the body enters the cell `lead` cells before its own (`lead` < 0: after it); what would fall before the start or after
//!   the end is due at the start or at the end. Due is the earliest moment: the click goes out on the first tick it can, while in reach;
//! - a `Floor::Own` stroke starts in the cell BEFORE `from`, which must have a floor already; every other stroke starts in `from`;
//! - `Touch::Face(d)`: the click waits until the cell at `d` holds a block (clicks of the same tick, in the stroke's order, count);
//!   `Touch::Edge` is not checked.
//!
//! The run itself ([`Run`]) is a piece of the bot's tick between the physics step and the position update ([`crate::bot::Motor`]): a use sent
//! after the update would be judged with a head yaw the server does not have yet. Per tick: the answers of the server, the cells that became
//! due, one window click per hotbar slot that runs low, the clicks that can go out with the head yaw the server has, and the yaw to report for
//! the next tick (the oldest click that waits for one: a slice with several yaws alternates them).

use super::crew::{add, Board};
use super::types::{Axis, Floor, Stroke, Touch};
use crate::act::physics::KEYS;
use crate::act::rush::{self, Rush, RushState, Use};
use crate::bot::Bot;
use crate::build::drive::bot::bodies;
use crate::build::facts::seen_of;
use crate::build::ledger::Cell;
use crate::build::mover::plan::PathNode;
use crate::build::mover::{
    DigTool, GoalCx, GotoOpts, Mover, MoverHooks, MoverRef, PlanOpts, LEAN_DEPTH,
};
use crate::build::state::{bare, item_of, matches, St};
use crate::build::survey::replaceable;
use crate::data::Registry;
use crate::skills::exec::{Io, NextTick};
use crate::skills::runner::Cancel;
use aipcore::crew::rule;
use aipcore::world::{NoRules, Rules, World};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// From the eye to the hit point at most.
const REACH: f64 = 4.4;
/// Uses per tick at most (the server sets no limit; the rest goes out in the next tick).
const PER_TICK: usize = 16;
/// Ticks after a click until a cell that is not right is clicked again.
const AGAIN: u64 = 10;
/// Ticks a blocked lane is tried before the stroke is given back.
const BLOCKED: u32 = 30;
/// The same while a body stands where the next block goes.
const CROWDED: u32 = 200;
/// Cells a return pass must be for, and one per this many metres of it: fewer are the ordinary builder's.
const BACK_MIN: usize = 4;
const BACK_PER: i32 = 8;
/// The same for a click the server has not answered at all: it may still come, and a second one would put a block on top of the first.
const UNANSWERED: u64 = 60;
/// Open cells at the end of a stroke that are worth a second run of it.
const REDO: usize = 16;
/// Ticks a body waits for clicks that only wait for their head yaw or their stack before it goes on without them.
const HOLD: u32 = 20;
/// Ticks in one place without a click going out before the stroke is given back.
const STILL: u32 = 400;
/// Ticks in the last cell without a click going out before what is left counts as missed (a change of head yaw takes one).
const IDLE: u32 = 3;
/// Food at or below which the body cannot sprint.
const NO_SPRINT: i32 = 6;

/// Why a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// to the end, the return pass included
    Done,
    /// the lane is not free (the motor's reason)
    Blocked(String),
    Fell,
    /// neither the hotbar nor the pack holds the item
    Missing(String),
    /// too little food to sprint, and nothing to eat
    Food,
    /// the return pass is left for later: another body is on the lane
    Shared,
    /// no way to the start of the stroke
    NoWay(String),
    /// the stroke cannot be read (unknown block, empty range)
    Plan(String),
    Died,
    Cancelled,
}

/// What a run leaves behind.
#[derive(Clone, Debug, PartialEq)]
pub struct Ran {
    pub stop: Stop,
    /// where the body was along the axis (blueprint): the stroke goes on from there
    pub at: i32,
    /// cells that are not right (blueprint), with the reason
    pub left: Vec<([i32; 3], String)>,
}

/// One cell of the stroke.
#[derive(Clone, Debug)]
struct Todo {
    /// 0 = `from`, counted in running direction
    step: i32,
    u: Use,
    /// index into the stroke's states
    want: u16,
    /// needs the server's head yaw
    head: bool,
    solid: bool,
    /// the world cell that must hold a block
    touch: Option<[i32; 3]>,
    /// uses of the standing block after the click (a repeater's delay), and the state they lead to
    done: u32,
    tapped: u64,
    /// the block needs one under it
    floor: bool,
    /// clicks the server did not turn into the state
    tries: u8,
    /// not right so far, and why
    why: &'static str,
}

/// Clicks a cell gets in the first pass and altogether: what the server refuses that often is the rest's.
const CLICKS: (u8, u8) = (3, 5);

/// Ticks between two rounds of uses on one block.
const TAP: u64 = 5;

/// The state a click gives on the way to `st` (a repeater stands at delay 1 first).
fn clicked(st: &St) -> St {
    let mut o = st.clone();
    if st.name.ends_with("repeater") {
        if let Some(d) = o.props.iter_mut().find(|(k, _)| k == "delay") {
            d.1 = "1".into();
        }
    }
    o
}
/// Does the block stand as wanted? A composter's level is no matter of placing it: taking it away and placing it again gives level 0 again, and
/// drops the comparator on it.
pub fn same(want: &St, have: &St) -> bool {
    matches(want, have) || [want, have].iter().all(|s| bare(&s.name) == "composter")
}
/// Blocks that fall off without one under them.
fn needs_floor(name: &str) -> bool {
    matches!(name, "repeater" | "comparator" | "redstone_wire") || name.ends_with("rail")
}

/// A stroke compiled for the run (world coordinates). Arithmetic only.
#[derive(Clone, Debug)]
pub struct Table {
    cells: Vec<Todo>,
    /// cells by the body's step they become due at: index = step + 1
    due: Vec<Vec<u32>>,
    /// uses of each slot a running body needs in one tick at most
    per_tick: [u32; 9],
    /// the stroke's length in cells
    len: i32,
}

impl Table {
    pub fn new(s: &Stroke, off: [i32; 3], reg: &Registry) -> Result<Table, String> {
        let dir = i32::from(s.dir.signum());
        let len = (s.to - s.from) * dir + 1;
        if dir == 0 || len < 1 || s.period == 0 || s.items.len() > 9 {
            return Err(format!("stroke {}: bad range, period or items", s.id));
        }
        let mut states = Vec::new();
        for st in &s.states {
            let id_of = |st: &St| {
                let props: Vec<(&str, &str)> = st
                    .props
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                let id = reg
                    .block_id(&st.name)
                    .ok_or_else(|| format!("stroke {}: no block {}", s.id, st.name))?;
                reg.state_from_properties(id, &props)
                    .map_err(|e| format!("stroke {}: {} {e:?}", s.id, st.name))
            };
            let id = id_of(&clicked(st))?;
            states.push((
                id,
                (id_of(st)?, needs_floor(&st.name)),
                rush::reads_head(reg.state_name(id)),
                reg.shapes(id).is_some_and(|b| !b.is_empty()),
            ));
        }
        let mut t = Table {
            cells: Vec::new(),
            due: vec![Vec::new(); len as usize + 1],
            per_tick: [0; 9],
            len,
        };
        for step in 0..len {
            let p = s.from + step * dir;
            let phase = p.rem_euclid(i32::from(s.period));
            let mut n = [0u32; 9];
            for k in s.clicks.iter().filter(|k| i32::from(k.phase) == phase) {
                let (Some(&(state, (done, floor), reads, solid)), true) = (
                    states.get(usize::from(k.state)),
                    usize::from(k.item) < s.items.len(),
                ) else {
                    return Err(format!("stroke {}: click index out of range", s.id));
                };
                let cell = world(s.axis, off, p, k.y, k.c);
                // a wall torch takes the first wall in the player's looking order: look at the one it belongs to
                let wall = s.states[usize::from(k.state)]
                    .name
                    .ends_with("wall_torch")
                    .then(|| s.states[usize::from(k.state)].prop("facing"))
                    .flatten();
                let (yaw, pitch) = match wall {
                    Some("north") => (0.0, 0.0),
                    Some("east") => (90.0, 0.0),
                    Some("south") => (180.0, 0.0),
                    Some("west") => (-90.0, 0.0),
                    _ => (k.yaw, k.pitch),
                };
                let at = (step - i32::from(k.lead)).clamp(-1, len - 1);
                t.due[(at + 1) as usize].push(t.cells.len() as u32);
                n[usize::from(k.item)] += 1;
                t.cells.push(Todo {
                    step,
                    u: Use {
                        cell,
                        face: k.face,
                        cursor: k.cursor,
                        yaw,
                        pitch,
                        slot: k.item,
                        state,
                    },
                    want: k.state,
                    head: k.head || reads,
                    solid,
                    touch: match k.touch {
                        Touch::Face(d) => Some([cell[0] + d[0], cell[1] + d[1], cell[2] + d[2]]),
                        Touch::Edge => None,
                    },
                    done,
                    tapped: 0,
                    floor,
                    tries: 0,
                    why: "not reached",
                });
            }
            for (a, b) in t.per_tick.iter_mut().zip(n) {
                // a body enters at most one cell per tick; twice a slice is room for what waited
                *a = (*a).max(2 * b);
            }
        }
        Ok(t)
    }
    pub fn cells(&self) -> usize {
        self.cells.len()
    }
}

/// The world cell of (along, y, across).
fn world(axis: Axis, off: [i32; 3], p: i32, y: i32, c: i32) -> [i32; 3] {
    match axis {
        Axis::X => [off[0] + p, off[1] + y, off[2] + c],
        Axis::Z => [off[0] + c, off[1] + y, off[2] + p],
    }
}

fn same_yaw(a: f32, b: f32) -> bool {
    let d = (a - b).rem_euclid(360.0);
    !(1e-3..=360.0 - 1e-3).contains(&d)
}

/// The item's fullest stack in the pack and the hotbar (slots 9..44 without `not`): (slot, count).
fn stack_of(bot: &Bot, item: &str, not: impl Fn(i64) -> bool) -> Option<(i64, i32)> {
    (9..45i64)
        .filter(|s| !not(*s))
        .filter_map(|s| {
            let i = bot.inv.inventory.slot(s)?;
            (&*i.name == item).then_some((s, i.count))
        })
        .max_by_key(|&(s, n)| (n, -s))
}

/// The hotbar slots a stroke uses; the others are pack to it.
fn own_slots(items: &[String]) -> std::ops::Range<i64> {
    36..36 + items.len() as i64
}

/// The hotbar slot's count of `item`.
fn in_slot(bot: &Bot, slot: usize, item: &str) -> i32 {
    bot.inv
        .inventory
        .slot(36 + slot as i64)
        .filter(|i| &*i.name == item)
        .map_or(0, |i| i.count)
}

/// The hotbar in the order of the stroke's items: one number-key swap per slot that holds something else.
fn load(bot: &mut Bot, items: &[String]) {
    for (s, it) in items.iter().enumerate() {
        if in_slot(bot, s, it) > 0 {
            continue;
        }
        // (not out of the place of one before it, unless the pack has none of that one: kit.rs `to_hand`)
        let placed = |q: i64| {
            (36..36 + s as i64).contains(&q) && {
                let k = (q - 36) as usize;
                in_slot(bot, k, &items[k]) > 0
            }
        };
        if let Some((from, _)) = stack_of(bot, it, placed) {
            let _ = bot.click(from as i16, s as i8, 2);
        }
    }
}

/// A stroke being run: the per-tick part.
struct Run {
    board: Arc<Board>,
    /// the stroke's index on the board
    i: usize,
    t: Table,
    items: Vec<String>,
    states: Vec<St>,
    axis: Axis,
    dir: i32,
    /// world coordinate along the axis of step 0
    origin: i32,
    rush: Rush,
    /// the next entry of `t.due`
    next: usize,
    /// due and not clicked, oldest first
    pending: Vec<u32>,
    /// clicked, the server's state not seen yet: (cell, tick)
    waiting: Vec<(u32, u64)>,
    missed: Vec<u32>,
    /// the pass over the missed cells, backwards
    back: bool,
    /// (a slot's count last seen, uses sent since that the count does not show yet)
    slots: [(i32, i32); 9],
    /// uses the stroke may still make of a slot
    rest: [u32; 9],
    blocked: u32,
    idle: u32,
    /// a body stands in a due cell
    crowded: bool,
    /// the farthest step the body may take now: due clicks that only wait for their head yaw or their stack must stay in reach
    hold: Option<i32>,
    /// ticks since the body last got on or a click went out, and how far it was
    still: u32,
    far: i32,
    /// the step a second run of the stroke starts from
    redo: Option<i32>,
    tick: u64,
    seen: u64,
    /// is a world state right for a state of the stroke (the comparison is made once per pair)
    right: HashMap<(u16, u32), bool>,
    out: Option<Ran>,
}

impl Run {
    fn new(board: Arc<Board>, i: usize, t: Table, bot: &Bot) -> Run {
        let s = &board.plan.strokes[i];
        let off = board.off;
        let (axis, along, across) = match s.axis {
            Axis::X => (rush::Axis::X, off[0], off[2]),
            Axis::Z => (rush::Axis::Z, off[2], off[0]),
        };
        let dir = i32::from(s.dir);
        let r = Rush::new(
            axis,
            dir,
            across + s.feet[1],
            off[1] + s.feet[0],
            along + s.to,
            s.jump,
        );
        let items: Vec<String> = s.items.iter().map(|n| item_name(n)).collect();
        let mut slots = [(0, 0); 9];
        for (k, it) in items.iter().enumerate() {
            slots[k].0 = in_slot(bot, k, it);
        }
        let mut rest = [0; 9];
        for c in &t.cells {
            rest[usize::from(c.u.slot)] += 1;
        }
        Run {
            i,
            items,
            states: s.states.clone(),
            axis: s.axis,
            dir,
            origin: along + s.from,
            rush: r,
            next: 0,
            pending: Vec::new(),
            waiting: Vec::new(),
            missed: Vec::new(),
            back: false,
            slots,
            rest,
            blocked: 0,
            idle: 0,
            crowded: false,
            hold: None,
            still: 0,
            far: -2,
            redo: None,
            tick: 0,
            seen: 0,
            right: HashMap::new(),
            out: None,
            t,
            board,
        }
    }

    fn along(&self, v: [f64; 3]) -> f64 {
        match self.axis {
            Axis::X => v[0],
            Axis::Z => v[2],
        }
    }
    /// The step of the cell the body's middle is in.
    fn step(&self, bot: &Bot) -> i32 {
        (self.along(bot.act.body.entity.pos).floor() as i32 - self.origin) * self.dir
    }

    /// One tick; false when the run is over (`out` is set).
    fn tick(&mut self, bot: &mut Bot) -> bool {
        if bot.stats.stepped == self.seen {
            return true;
        }
        self.seen = bot.stats.stepped;
        self.tick += 1;
        let st = &self.board.stats;
        add(&st.run_ticks, 1);
        let k = self.step(bot);
        if !self.back {
            self.board
                .moved(self.i, k.clamp(0, self.t.len - 1), self.t.len);
        }
        // (a body that stands on the edge of the cell before the start has its middle one cell farther back)
        while self.next < self.t.due.len() && self.next as i32 <= k.max(-1) + 1 {
            self.pending.append(&mut self.t.due[self.next]);
            self.next += 1;
        }
        self.answers(bot);
        bot.settle_held(false);
        self.refill(bot);
        let (batch, missing) = self.pick(bot);
        if let Some(m) = missing {
            if self.back {
                // what it carries is for the cells in front, not for those behind
                return self.finish(bot);
            }
            return self.stop(bot, Stop::Missing(m));
        }
        // the gap to the body in front
        let last = self.t.len - 1;
        let end = if self.back {
            self.rush.end
        } else {
            let lim = self.board.limit(self.i).map_or(last, |l| l.min(last));
            let lim = self
                .hold
                .filter(|_| self.still < HOLD)
                .map_or(lim, |h| lim.min(h.max(k)));
            self.origin + lim * self.dir
        };
        let held_up = !self.back && end != self.origin + last * self.dir;
        self.rush.end = end;
        let uses: Vec<Use> = batch.iter().map(|&i| self.t.cells[i as usize].u).collect();
        let mut seq = bot.act.body.use_sequence;
        let state = self.rush.tick(bot, &uses, &mut seq);
        bot.act.body.use_sequence = seq;
        let mut sent = 0;
        for i in batch {
            let c = &self.t.cells[i as usize];
            let u = &c.u;
            if bot.act.overlay.get(u.cell[0], u.cell[1], u.cell[2]) == Some(u.state) {
                let s = usize::from(u.slot);
                self.slots[s].1 += 1;
                self.rest[s] = self.rest[s].saturating_sub(1);
                self.waiting.push((i, self.tick));
                sent += 1;
            } else {
                add(&self.board.stats.dropped, 1);
                self.pending.push(i);
            }
        }
        if sent > 0 {
            self.board.stats.clicked(bot.act.at.wall);
        }
        if sent > 0 || k > self.far && !self.back {
            self.still = 0;
            self.far = self.far.max(k);
        } else {
            self.still += 1;
        }
        if self.still > STILL {
            // behind a body that does not come on: somebody else's turn; else the lane's fault
            let why = match (self.back, held_up) {
                (true, _) => return self.finish(bot),
                (_, true) => Stop::Cancelled,
                _ => Stop::Blocked("no progress".into()),
            };
            return self.stop(bot, why);
        }
        let food = bot.session.state.food.unwrap_or(20);
        if food <= NO_SPRINT {
            return self.stop(bot, Stop::Food);
        }
        match state {
            RushState::Fell => return self.stop(bot, Stop::Fell),
            RushState::Blocked(w) => {
                self.blocked = if sent > 0 { 0 } else { self.blocked + 1 };
                let all = self.next >= self.t.due.len();
                if all && self.pending.is_empty() && self.waiting.is_empty() && sent == 0 {
                    // the lane ends early, nothing is left to place
                    return self.pass_over(bot);
                }
                if self.blocked > BLOCKED && self.back {
                    // the stroke's own blocks stand in the lane behind it
                    return self.finish(bot);
                }
                if self.blocked > if self.crowded { CROWDED } else { BLOCKED } {
                    return self.stop(bot, Stop::Blocked(format!("{w:?}")));
                }
            }
            RushState::Running => {
                self.blocked = 0;
                self.idle = 0;
            }
            RushState::Arrived if held_up => {
                self.blocked = 0;
                add(&self.board.stats.wait_ticks, 1);
            }
            RushState::Arrived => {
                let open = !self.waiting.is_empty() || sent > 0;
                self.idle = if open { 0 } else { self.idle + 1 };
                if self.waiting.is_empty() && (self.pending.is_empty() || self.idle > IDLE) {
                    return self.pass_over(bot);
                }
            }
        }
        true
    }

    fn release(&mut self, bot: &mut Bot) {
        self.rush.finish(bot);
        bot.settle_held(true);
        for k in KEYS {
            bot.set_control(k, false);
        }
    }

    fn stop(&mut self, bot: &mut Bot, why: Stop) -> bool {
        self.release(bot);
        // a lane behind its body is done from the end on (only the return pass is left)
        let last = self.t.len - 1;
        let k = if let Some(k) = self.redo {
            k.clamp(0, last)
        } else if self.back {
            last
        } else {
            let k = self.step(bot).clamp(0, last);
            // what waits for its item is behind the body already
            let open = self
                .pending
                .iter()
                .map(|&i| &self.t.cells[i as usize])
                .filter(|c| matches!(why, Stop::Missing(_)) && c.why == "no item in the hand")
                .map(|c| c.step)
                .min();
            open.map_or(k, |o| k.min(o.max(0)))
        };
        let mut left: Vec<u32> = self.missed.clone();
        left.extend(&self.pending);
        left.extend(self.waiting.iter().map(|w| w.0));
        left.extend(self.t.due[self.next..].iter().flatten());
        left.sort_unstable();
        let off = self.board.off;
        let held = |c: [i32; 3]| {
            bot.session
                .world()
                .and_then(|w| w.snapshot_for(bot.session.bot).state(c[0], c[1], c[2]))
                .map_or("not loaded", |s| bot.kit.reg.state_name(s))
        };
        let why = match why {
            // what is in the body's way, two cells on
            Stop::Blocked(w) => {
                let p = bot.act.body.entity.pos;
                let at = [0, 1, 2].map(|k| p[k].floor() as i32);
                let d = if self.back { -self.dir } else { self.dir };
                let mut o = format!(
                    "{w} at {:.2},{:.2},{:.2} {:?}:",
                    p[0], p[1], p[2], self.rush.counts
                );
                for k in 0..3 {
                    for dy in -1..2 {
                        let c = match self.axis {
                            Axis::X => [at[0] + k * d, self.rush.y + dy, self.rush.cross],
                            Axis::Z => [self.rush.cross, self.rush.y + dy, at[2] + k * d],
                        };
                        o += &format!(" {}", held(c));
                    }
                    o.push(';');
                }
                Stop::Blocked(o)
            }
            w => w,
        };
        self.out = Some(Ran {
            stop: why,
            at: (self.origin + k * self.dir)
                - match self.axis {
                    Axis::X => off[0],
                    Axis::Z => off[2],
                },
            left: left
                .into_iter()
                .map(|i| {
                    let c = &self.t.cells[i as usize];
                    (
                        [
                            c.u.cell[0] - off[0],
                            c.u.cell[1] - off[1],
                            c.u.cell[2] - off[2],
                        ],
                        format!("{} ({})", c.why, held(c.u.cell)),
                    )
                })
                .collect(),
        });
        false
    }

    /// The end of the run; with many cells still open the stroke is run once more from the first of them, with items for it.
    fn finish(&mut self, bot: &mut Bot) -> bool {
        let open = self.missed.iter().chain(&self.pending);
        let steps: Vec<i32> = open
            .map(|&i| &self.t.cells[i as usize])
            .filter(|c| c.why != "wrong block")
            .map(|c| c.step)
            .collect();
        if steps.len() >= REDO && !self.board.lane_shared(self.i) && self.board.again(self.i) {
            self.redo = steps.into_iter().min();
            return self.stop(bot, Stop::Missing("a second run".into()));
        }
        self.stop(bot, Stop::Done)
    }

    /// The end of a pass: the return pass over the missed cells, or the end of the run.
    fn pass_over(&mut self, bot: &mut Bot) -> bool {
        self.missed.append(&mut self.pending);
        // a wrong block does not go away by running past it again
        let again: Vec<u32> = self
            .missed
            .iter()
            .copied()
            .filter(|&i| {
                let c = &self.t.cells[i as usize];
                c.why != "wrong block" && (self.back || c.tries < CLICKS.1)
            })
            .collect();
        if !self.back {
            add(&self.board.stats.missed, self.missed.len() as u64);
        }
        let far = again
            .iter()
            .map(|&i| self.t.len - 1 - self.t.cells[i as usize].step)
            .max()
            .unwrap_or(0);
        let few = again.len() < BACK_MIN.max((far / BACK_PER) as usize)
            && !again.iter().any(|&i| {
                let c = self.t.cells[i as usize].u.cell;
                self.board
                    .is_floor([0, 1, 2].map(|k| c[k] - self.board.off[k]))
            });
        if self.back || again.is_empty() || few {
            return self.finish(bot);
        }
        if self.board.lane_shared(self.i) {
            return self.stop(bot, Stop::Shared);
        }
        self.missed.retain(|i| !again.contains(i));
        self.back = true;
        self.idle = 0;
        self.blocked = 0;
        // back to the cell beside the farthest one; past it when it is in the lane itself
        let (lane, y) = (self.rush.cross, self.rush.y);
        let end = again
            .iter()
            .map(|&i| {
                let c = &self.t.cells[i as usize];
                let across = match self.axis {
                    Axis::X => c.u.cell[2],
                    Axis::Z => c.u.cell[0],
                };
                let own = across == lane && (0..2).contains(&(c.u.cell[1] - y));
                c.step + if own { 2 } else { 0 }
            })
            .min()
            .unwrap_or(0)
            .min(self.step(bot));
        // the missed cells from the body backwards, in the stroke's order within a slice
        self.pending = again;
        let cells = &self.t.cells;
        self.pending
            .sort_by_key(|&i| (std::cmp::Reverse(cells[i as usize].step), i));
        let r = &self.rush;
        let held = r.held;
        self.rush = Rush::new(
            r.axis,
            -self.dir,
            r.cross,
            r.y,
            self.origin + end * self.dir,
            r.jump,
        );
        self.rush.held = held;
        true
    }

    fn is_right(&mut self, reg: &Registry, want: u16, state: u32) -> bool {
        let states = &self.states;
        *self.right.entry((want, state)).or_insert_with(|| {
            states
                .get(usize::from(want))
                .is_some_and(|w| same(w, &seen_of(reg, state)))
        })
    }

    /// The uses that turn the repeater standing there into the wanted one: None when it is no repeater.
    fn uses_left(&self, reg: &Registry, want: u16, state: u32) -> Option<u8> {
        let w = self.states.get(usize::from(want))?;
        let now = seen_of(reg, state);
        let d = |v: Option<&str>| v.and_then(|d| d.parse::<u8>().ok());
        let (w, n) = (
            d(w.prop("delay").filter(|_| w.name == "repeater"))?,
            d(now.prop("delay").filter(|_| now.name == "repeater"))?,
        );
        Some((w + 4 - n) % 4).filter(|k| *k > 0)
    }

    /// The clicked cells the server has answered for.
    fn answers(&mut self, bot: &mut Bot) {
        let reg = bot.kit.reg.clone();
        let mut open = Vec::with_capacity(self.waiting.len());
        for (i, at) in std::mem::take(&mut self.waiting) {
            let c = self.t.cells[i as usize].clone();
            let ([x, y, z], want, slot) = (c.u.cell, c.want, usize::from(c.u.slot));
            let state = match bot.act.overlay.held(x, y, z) {
                Some((s, true)) => Some(s),
                Some((_, false)) => None,
                None => bot
                    .session
                    .world()
                    .and_then(|w| w.snapshot_for(bot.session.bot).state(x, y, z)),
            };
            if state.is_some_and(|s| self.is_right(&reg, want, s)) {
                add(&self.board.stats.placed, 1);
            } else if let (Some(n), true) = (
                state.and_then(|s| self.uses_left(&reg, want, s)),
                self.tick - at < AGAIN + 2 * TAP,
            ) {
                // the block stands: the uses that set it, all in this tick; the world shows them a moment after the server's answer
                if self.tick >= c.tapped + TAP {
                    let mut seq = bot.act.body.use_sequence;
                    let mut u = c.u;
                    for k in 0..n {
                        if k + 1 == n {
                            u.state = c.done;
                        }
                        bot.use_cell(&u, &mut seq);
                    }
                    bot.act.body.use_sequence = seq;
                    self.t.cells[i as usize].tapped = self.tick;
                }
                open.push((i, at));
            } else if self.tick - at < if state.is_none() { UNANSWERED } else { AGAIN } {
                open.push((i, at));
            } else {
                // the prediction goes: the server never confirmed it
                bot.act.overlay.server_cell([x, y, z]);
                let back = self.back;
                let c = &mut self.t.cells[i as usize];
                c.why = "refused by the server";
                c.tries += 1;
                if c.tries >= if back { CLICKS.1 } else { CLICKS.0 } {
                    self.missed.push(i);
                } else {
                    self.rest[slot] += 1;
                    self.pending.push(i);
                }
                add(&self.board.stats.again, 1);
            }
        }
        self.waiting = open;
    }

    /// A slot that holds less than one tick's need gets the pack's fullest stack of its item: one number-key swap, the rest goes to the pack.
    fn refill(&mut self, bot: &mut Bot) {
        for s in 0..self.items.len() {
            let n = in_slot(bot, s, &self.items[s]);
            let (seen, sent) = &mut self.slots[s];
            // uses sent show in the count one answer later
            *sent = (*sent - (*seen - n).max(0)).max(0);
            *seen = n;
            let have = n - *sent;
            let need = self.rest[s].min(self.t.per_tick[s]) as i32;
            if need == 0 || have >= need {
                continue;
            }
            let own = own_slots(&self.items);
            let Some((from, m)) = stack_of(bot, &self.items[s], |q| own.contains(&q)) else {
                continue;
            };
            if m > have && bot.click(from as i16, s as i8, 2).is_ok() {
                self.slots[s] = (m, 0);
                add(&self.board.stats.refills, 1);
            }
        }
    }

    /// The uses of this tick, and the head yaw to report at its end. The second value: an item that a due cell needs and nobody carries.
    fn pick(&mut self, bot: &mut Bot) -> (Vec<u32>, Option<String>) {
        let reg = bot.kit.reg.clone();
        let sent = *bot.act.body.last_sent();
        let eye = [sent.x, sent.y + bot.act.body.eye_height, sent.z];
        let head = bot.act.body.head_yaw();
        let running = if self.back { -self.dir } else { self.dir };
        let here = self.along(bot.act.body.entity.pos);
        let me = bot.act.body.entity.pos;
        let own = [[sent.x, sent.y, sent.z], me];
        let others: Vec<[f64; 3]> = bodies(bot).into_iter().filter(|p| *p != me).collect();
        let hit = |c: [i32; 3], p: &[f64; 3], half: f64| {
            let lo = c.map(f64::from);
            p[0] + half > lo[0]
                && p[0] - half < lo[0] + 1.0
                && p[2] + half > lo[2]
                && p[2] - half < lo[2] + 1.0
                && p[1] + 1.8 > lo[1]
                && p[1] < lo[1] + 1.0
        };
        let mut left = [0i32; 9];
        for (l, s) in left.iter_mut().zip(&self.slots) {
            *l = s.0 - s.1;
        }
        let mut batch: Vec<u32> = Vec::new();
        let mut keep: Vec<u32> = Vec::with_capacity(self.pending.len());
        let mut missing = None;
        self.crowded = false;
        self.hold = None;
        // the look for the next tick: the oldest click that only waits for its yaw, else the next one that comes into reach
        let mut turn: Option<(f32, f32)> = None;
        let mut soon: Option<(f32, f32)> = None;
        'due: for i in std::mem::take(&mut self.pending) {
            let c = self.t.cells[i as usize].clone();
            let [x, y, z] = c.u.cell;
            let state = |bot: &Bot, c: [i32; 3]| {
                bot.session.world().and_then(|w| {
                    bot.act
                        .overlay
                        .over(w.snapshot_for(bot.session.bot))
                        .state(c[0], c[1], c[2])
                })
            };
            let why: &'static str = 'w: {
                let Some(now) = state(bot, [x, y, z]) else {
                    break 'w "not loaded";
                };
                if self.is_right(&reg, c.want, now) {
                    let r = &mut self.rest[usize::from(c.u.slot)];
                    *r = r.saturating_sub(1);
                    add(&self.board.stats.already, 1);
                    continue 'due;
                }
                if !replaceable(reg.state_name(now)) {
                    self.t.cells[i as usize].why = "wrong block";
                    self.missed.push(i);
                    continue 'due;
                }
                let d2: f64 = (0..3)
                    .map(|a| (f64::from(c.u.cell[a]) + f64::from(c.u.cursor[a]) - eye[a]).powi(2))
                    .sum();
                if d2 > REACH * REACH {
                    let mid = f64::from(self.origin + c.step * self.dir) + 0.5;
                    if (mid - here) * f64::from(running) < 0.0 {
                        // gone by
                        self.missed.push(i);
                        continue 'due;
                    }
                    if c.head && soon.is_none() {
                        soon = Some((c.u.yaw, c.u.pitch));
                    }
                    break 'w "out of reach";
                }
                if let Some(t) = c.touch {
                    let stands = |t: [i32; 3]| {
                        batch.iter().any(|&j| self.t.cells[j as usize].u.cell == t)
                            || state(bot, t).is_some_and(|s| !replaceable(reg.state_name(s)))
                    };
                    let under = [x, y - 1, z];
                    // the planner's neighbour may be a block that stands later (another stroke's access column): any other will do, but not
                    // for what falls off without its floor
                    let ok = if c.floor {
                        stands(under)
                    } else {
                        stands(t)
                            || t != under
                                && (0..27).any(|k| {
                                    k != 13
                                        && stands([x + k % 3 - 1, y + k / 3 % 3 - 1, z + k / 9 - 1])
                                })
                    };
                    if !ok {
                        break 'w "no block beside it";
                    }
                }
                if c.solid
                    && (own.iter().any(|p| hit(c.u.cell, p, 0.3))
                        // another body moves on before the click arrives
                        || others.iter().any(|p| hit(c.u.cell, p, 0.65)))
                {
                    self.crowded |= c.step >= self.step(bot);
                    break 'w "a body in the cell";
                }
                let s = usize::from(c.u.slot);
                if left[s] <= 0 {
                    if self.slots[s].0 <= 0
                        && stack_of(bot, &self.items[s], |q| own_slots(&self.items).contains(&q))
                            .is_none()
                    {
                        missing = Some(self.items[s].clone());
                    }
                    break 'w "no item in the hand";
                }
                if c.head && !head.is_some_and(|h| same_yaw(h, c.u.yaw)) {
                    if turn.is_none() {
                        turn = Some((c.u.yaw, c.u.pitch));
                    }
                    break 'w "head yaw";
                }
                if batch.len() >= PER_TICK {
                    break 'w "too many in one tick";
                }
                left[s] -= 1;
                batch.push(i);
                continue 'due;
            };
            if matches!(
                why,
                "head yaw" | "too many in one tick" | "no item in the hand"
            ) {
                // how far along the lane the click still reaches
                let side: f64 = (0..3)
                    .filter(|a| {
                        *a != match self.axis {
                            Axis::X => 0,
                            Axis::Z => 2,
                        }
                    })
                    .map(|a| (f64::from(c.u.cell[a]) + f64::from(c.u.cursor[a]) - eye[a]).powi(2))
                    .sum();
                let on = (REACH * REACH - side).max(0.0).sqrt() - 0.3;
                let lim = c.step + on.max(0.0) as i32;
                self.hold = Some(self.hold.map_or(lim, |h| h.min(lim)));
            }
            self.t.cells[i as usize].why = why;
            keep.push(i);
        }
        self.pending = keep;
        // nothing waits: the look of the next head click that will be due
        let next = || {
            self.t.due[self.next..]
                .iter()
                .take(4)
                .flatten()
                .map(|&i| &self.t.cells[i as usize])
                .find(|c| c.head)
                .map(|c| (c.u.yaw, c.u.pitch))
        };
        if let Some(h) = turn.or(soon).or_else(next) {
            self.rush.held = h;
        }
        (batch, missing)
    }
}

/// The item that places a block of this name.
fn item_name(block: &str) -> String {
    item_of(block, &[]).unwrap_or_else(|| block.to_string())
}

async fn next_tick(io: &Arc<Io>) {
    let after = io.sig().ticks;
    NextTick {
        io: io.clone(),
        after,
    }
    .await;
}

/// Food that only feeds.
fn eatable(bot: &Bot) -> Option<(String, i32)> {
    const BAD: [&str; 7] = [
        "rotten_flesh",
        "spider_eye",
        "pufferfish",
        "poisonous_potato",
        "chicken",
        "chorus_fruit",
        "suspicious_stew",
    ];
    let reg = &bot.kit.reg;
    bot.inv
        .inventory
        .items()
        .iter()
        .filter(|(_, i)| !BAD.contains(&&*i.name))
        .filter_map(|(_, i)| {
            let f = reg.food(reg.item_id(&i.name)?)?;
            Some((i.name.to_string(), f.food_points, i.id))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(n, _, id)| (n, id))
}

/// Eats between strokes until the food lasts for `len` cells of sprint-jumping. False: too little to sprint and nothing to eat.
async fn eat(io: &Arc<Io>, len: i32) -> bool {
    let want = (NO_SPRINT + 2 + len / 25).min(18);
    for _ in 0..6 {
        let food = io.bot().session.state.food.unwrap_or(20);
        if food >= want {
            break;
        }
        let n0 = {
            let mut b = io.bot();
            let Some((name, id)) = eatable(&b) else { break };
            if b.inv_op(|inv, out| inv.equip_type(id, "hand", out))
                .is_err()
            {
                break;
            }
            b.activate_item();
            (crate::build::mover::count_of(&b, &name), name)
        };
        // eating takes 32 ticks
        for _ in 0..50 {
            next_tick(io).await;
            if crate::build::mover::count_of(&io.bot(), &n0.1) < n0.0 {
                break;
            }
        }
        io.bot().deactivate_item();
        // the new food value comes with the server's next tick
        for _ in 0..3 {
            next_tick(io).await;
        }
    }
    io.bot().session.state.food.unwrap_or(20) > NO_SPRINT
}

/// Is the body on the lane already, close enough to the start to just run (step range `lo..=hi`)?
fn on_lane(bot: &Bot, s: &Stroke, off: [i32; 3], lo: i32, hi: i32) -> bool {
    let e = &bot.act.body.entity;
    let (a, c, oa, oc) = match s.axis {
        Axis::X => (e.pos[0], e.pos[2], off[0], off[2]),
        Axis::Z => (e.pos[2], e.pos[0], off[2], off[0]),
    };
    let step = (a.floor() as i32 - oa - s.from) * i32::from(s.dir);
    e.on_ground
        && (e.pos[1] - f64::from(off[1] + s.feet[0])).abs() < 0.1
        && (c - f64::from(oc + s.feet[1]) - 0.5).abs() < 0.7
        && (lo..=hi).contains(&step)
}

/// The ways up to `to` from the ground beside the box, the nearest side first: ground cells there, and the space from them to `to` (the side
/// at a lane's end holds the lane as far as `to`: the start of a stroke in a tunnel is reached along it).
fn feet_of(to: [i32; 3], off: [i32; 3], size: [i32; 3]) -> Vec<(Vec<[i32; 3]>, [f64; 6])> {
    let mut sides: Vec<(i32, usize, i32, i32)> = Vec::new();
    for a in [0, 2] {
        sides.push((to[a] - off[a], a, off[a] - 2, -1));
        sides.push((off[a] + size[a] - 1 - to[a], a, off[a] + size[a] + 1, 1));
    }
    sides.sort_by_key(|s| s.0);
    let way = |&(_, a, edge, out): &(i32, usize, i32, i32)| {
        let b = 2 - a;
        let mut spots = Vec::new();
        for far in 0..2 {
            for k in [0, 1, -1, 2, -2, 3, -3] {
                let mut c = [0, off[1], 0];
                c[a] = edge + far * out;
                c[b] = to[b] + k;
                spots.push(c);
            }
        }
        let mut bx = [0.0; 6];
        for (i, (lo, hi)) in [
            (a, (to[a].min(edge - 3), to[a].max(edge + 3))),
            (b, (to[b] - 4, to[b] + 4)),
            (1, (off[1] - 1, to[1] + 3)),
        ] {
            bx[i] = f64::from(lo);
            bx[i + 3] = f64::from(hi);
        }
        (spots, bx)
    };
    sides.iter().map(way).collect()
}

/// On the way up to a lane a bot may walk away from a column of any height: the search lets it only as far as the cell beside the top of one
/// deeper than [`LEAN_DEPTH`], and where the lanes around stand no column fits beside the start. The column is the crew's to take away.
const ANY_DEPTH: f64 = 1000.0;
/// Steps in front of the place a stroke stopped at that the bot may come into the lane by (as far as the floor was laid ahead).
const AHEAD: i32 = 8;

/// To one of `cells` by way of the ground beside the box: the way up is planned from there first, so no side is walked to in vain. The second
/// value: how the search of each side ended (`no more cells` = the whole space of that side was looked through).
async fn climb<H: MoverHooks>(
    mv: &mut Mover<H>,
    to: [i32; 3],
    cells: &[[i32; 3]],
    off: [i32; 3],
    size: [i32; 3],
    cancel: &Cancel,
) -> (Option<crate::build::mover::GotoResult>, String) {
    /// ground cells of a side tried
    const SPOTS: usize = 3;
    let mut last = None;
    let mut sides = String::new();
    for (spots, bx) in feet_of(to, off, size) {
        for foot in spots.into_iter().take(SPOTS) {
            if cancel.is_set() {
                return (last, sides);
            }
            let o = PlanOpts {
                temps: mv.walk_temps(to),
                bx: Some(bx),
                max_drop: drop_of(&mv.io),
                lean_depth: ANY_DEPTH,
                ..PlanOpts::default()
            };
            let own = cells.to_vec();
            let mut g = move |_: &mut GoalCx<'_>, x: i32, y: i32, z: i32| own.contains(&[x, y, z]);
            if let Err(l) = mv.plan(foot, &mut g, to, &o, 0, None).await {
                sides += &format!(
                    "; from {},{},{}: {} after {}",
                    foot[0],
                    foot[1],
                    foot[2],
                    l.why.as_str(),
                    l.nodes
                );
                continue;
            }
            mv.purpose = "climb";
            let below = go(mv, foot, &[foot], None, LEAN_DEPTH, cancel).await;
            if below.ok && !cancel.is_set() {
                mv.purpose = "climb";
                let r = go(mv, to, cells, Some(bx), ANY_DEPTH, cancel).await;
                if r.ok {
                    return (Some(r), sides);
                }
                last = Some(r);
            }
            break;
        }
    }
    (last, sides)
}

/// Does a block stand under step `st` of the lane, and none the bot put there to climb on?
fn floor_at<H: MoverHooks>(mv: &Mover<H>, s: &Stroke, off: [i32; 3], st: i32) -> bool {
    let p = s.from + st * i32::from(s.dir);
    let [x, y, z] = world(s.axis, off, p, s.feet[0] - 1, s.feet[1]);
    let b = mv.io.bot();
    let there = b
        .session
        .world()
        .and_then(|w| w.snapshot_for(b.session.bot).state(x, y, z))
        .is_some_and(|v| !replaceable(b.kit.reg.state_name(v)));
    drop(b);
    there && !mv.mine.contains_key(&(x, y, z))
}

/// On a lane half done: the bot's own blocks it came up on, out of the stroke's cells and the body's way before it goes on (the highest first).
async fn clear_own<H: MoverHooks>(mv: &mut Mover<H>, s: &Stroke, off: [i32; 3], cancel: &Cancel) {
    let feet = mv.io.bot().act.body.entity.pos;
    let under = [0, 1, 2].map(|a| (feet[a] - if a == 1 { 0.5 } else { 0.0 }).floor() as i32);
    let per = i32::from(s.period.max(1));
    let mut v: Vec<(i32, i32, i32)> = mv
        .mine
        .keys()
        .copied()
        .filter(|&(x, y, z)| {
            let (p, c) = match s.axis {
                Axis::X => (x - off[0], z - off[2]),
                Axis::Z => (z - off[2], x - off[0]),
            };
            let y0 = y - off[1];
            let body = c == s.feet[1] && (s.feet[0] - 1..s.feet[0] + 3).contains(&y0);
            let cell = s
                .clicks
                .iter()
                .any(|k| (k.y, k.c) == (y0, c) && p.rem_euclid(per) == i32::from(k.phase));
            let d = [x, y, z].map(f64::from);
            let far = (d[0] + 0.5 - feet[0]).powi(2)
                + (d[1] + 0.5 - feet[1] - 1.62).powi(2)
                + (d[2] + 0.5 - feet[2]).powi(2);
            (s.from.min(s.to)..=s.from.max(s.to)).contains(&p)
                && (body || cell)
                && far <= REACH * REACH
                && [x, y, z] != under
        })
        .collect();
    v.sort_unstable_by_key(|c| (std::cmp::Reverse(c.1), c.0, c.2));
    for c in v {
        if cancel.is_set() {
            return;
        }
        mv.dig([c.0, c.1, c.2], DigTool::Auto).await;
    }
}

/// The mover to one of `cells`; `bx`: the space its search stays in.
async fn go<H: MoverHooks>(
    mv: &mut Mover<H>,
    to: [i32; 3],
    cells: &[[i32; 3]],
    bx: Option<[f64; 6]>,
    lean_depth: f64,
    cancel: &Cancel,
) -> crate::build::mover::GotoResult {
    let cells = cells.to_vec();
    let mut g =
        Box::new(move |_: &mut GoalCx<'_>, x: i32, y: i32, z: i32| cells.contains(&[x, y, z]));
    let max_drop = Some(drop_of(&mv.io));
    if mv.purpose == "walk" {
        mv.purpose = "stroke";
    }
    mv.goto(
        to,
        GotoOpts {
            goal: Some(&mut *g),
            cancel: cancel.clone(),
            tries: 3,
            bx,
            max_drop,
            lean_depth,
            ..GotoOpts::default()
        },
    )
    .await
}

/// How deep a bot lets itself fall on the way to a lane (blocks): the strokes end high up, and a column down costs more than the hearts.
fn drop_of(io: &Arc<Io>) -> f64 {
    match io.bot().session.state.health.unwrap_or(0.0) {
        h if h >= 18.0 => 12.0,
        h if h >= 14.0 => 8.0,
        _ => 4.0,
    }
}

/// Is there a floor all the way from the body to step `lo` of its lane?
fn floor_to(bot: &Bot, s: &Stroke, off: [i32; 3], lo: i32) -> bool {
    let p = bot.act.body.entity.pos;
    let along = match s.axis {
        Axis::X => p[0].floor() as i32 - off[0],
        Axis::Z => p[2].floor() as i32 - off[2],
    };
    let dir = i32::from(s.dir);
    let step = (along - s.from) * dir;
    (step + 1..=lo).all(|st| {
        let [x, y, z] = world(s.axis, off, s.from + st * dir, s.feet[0] - 1, s.feet[1]);
        bot.session
            .world()
            .and_then(|w| w.snapshot_for(bot.session.bot).state(x, y, z))
            .is_some_and(|v| !replaceable(bot.kit.reg.state_name(v)))
    })
}

/// Stops the motor when the task that waits for it is dropped.
struct Shared(Arc<Mutex<Option<Ran>>>);

/// One bot runs stroke `i` of the board's plan from `from` (the stroke's start, or where an earlier run stopped) to its end, the return pass
/// over missed cells included. Cells that hold the wanted state already are left alone, so a stroke can be run again from anywhere.
pub async fn run_stroke<H: MoverHooks>(
    mv: &mut Mover<H>,
    board: &Arc<Board>,
    i: usize,
    from: i32,
    cancel: &Cancel,
) -> Ran {
    let io = mv.io.clone();
    let s = &board.plan.strokes[i];
    let off = board.off;
    let t0 = io.sig();
    let ended = |stop: Stop| Ran {
        stop,
        at: from,
        left: Vec::new(),
    };
    // 1. the table
    let table = {
        let reg = io.bot().kit.reg.clone();
        match Table::new(s, off, &reg) {
            Ok(t) => t,
            Err(e) => return ended(Stop::Plan(e)),
        }
    };
    let len = table.len;
    if !eat(&io, len).await {
        return ended(Stop::Food);
    }
    // 2. to the start
    let dir = i32::from(s.dir);
    let step = (from - s.from) * dir;
    let (lo, hi) = match (s.floor, step) {
        // the first floor block is clicked against the one under this cell: no other cell will do
        (Floor::Own, 0) => (-1, -1),
        _ => (step - 1, (step + 1).min(len - 1)),
    };
    let near = {
        let b = io.bot();
        on_lane(&b, s, off, lo - 3, hi)
            && floor_to(&b, s, off, lo)
            && (lo..=hi).any(|st| {
                let [x, y, z] = world(s.axis, off, s.from + st * dir, s.feet[0] - 1, s.feet[1]);
                b.session
                    .world()
                    .and_then(|w| w.snapshot_for(b.session.bot).state(x, y, z))
                    .is_some_and(|v| !replaceable(b.kit.reg.state_name(v)))
            })
    };
    if !near {
        let at = |st: i32| world(s.axis, off, s.from + st * dir, s.feet[0], s.feet[1]);
        // where a block of the build stands under the feet, if there is such a cell: one the bot would have to lay is in the stroke's way
        let on: Vec<i32> = (lo..=hi).filter(|st| floor_at(mv, s, off, *st)).collect();
        let cells: Vec<[i32; 3]> = if on.is_empty() {
            (lo..=hi).map(at).collect()
        } else {
            on.iter().map(|st| at(*st)).collect()
        };
        let to = at(if matches!((s.floor, step), (Floor::Own, 0)) {
            -1
        } else {
            step
        });
        // a lane left half way is open in front only: in at the end of what stands, then back along the lane
        let mut doors = cells.clone();
        if step > 0 && !on.is_empty() {
            for st in hi + 1..=(hi + AHEAD).min(len - 1) {
                if !floor_at(mv, s, off, st) {
                    break;
                }
                doors.push(at(st));
            }
        }
        let mut r = go(mv, to, &doors, None, LEAN_DEPTH, cancel).await;
        // a tall climb is lost in the search of the whole site: from the ground beside the box, up in a narrow space
        if !r.ok && !cancel.is_set() && r.why.as_deref().is_some_and(|w| w.contains("no plan")) {
            let (c, sides) = climb(mv, to, &doors, off, board.plan.size, cancel).await;
            if let Some(c) = c {
                r = c;
            }
            if let Some(w) = r.why.as_mut().filter(|_| !r.ok) {
                if on.is_empty() && matches!(s.floor, Floor::Built | Floor::Ground) {
                    w.push_str("; no block of the build under the start");
                }
                w.push_str(&sides);
            }
        }
        if r.ok && step > 0 {
            clear_own(mv, s, off, cancel).await;
            r = go(mv, to, &cells, None, LEAN_DEPTH, cancel).await;
            clear_own(mv, s, off, cancel).await;
        }
        if cancel.is_set() {
            return ended(Stop::Cancelled);
        }
        if !r.ok {
            return ended(Stop::NoWay(r.why.unwrap_or_default()));
        }
    }
    // 3. the hotbar, 4. the run
    let out = Shared(Arc::default());
    {
        let mut b = io.bot();
        let items: Vec<String> = s.items.iter().map(|n| item_name(n)).collect();
        load(&mut b, &items);
        let mut run = Run::new(board.clone(), i, table, &b);
        let weak = Arc::downgrade(&out.0);
        b.motor = Some(Box::new(move |bot: &mut Bot| {
            let Some(o) = weak.upgrade() else {
                // nobody waits for it any more
                run.release(bot);
                return false;
            };
            let on = run.tick(bot);
            if let Some(r) = run.out.take() {
                *o.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            }
            on
        }));
    }
    board.came(i, io.sig().ticks - t0.ticks);
    loop {
        next_tick(&io).await;
        if let Some(r) = out.0.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return r;
        }
        let stop = if io.sig().deaths > t0.deaths {
            Stop::Died
        } else if cancel.is_set() {
            Stop::Cancelled
        } else {
            continue;
        };
        let mut b = io.bot();
        b.motor = None;
        b.act.body.report = None;
        for k in KEYS {
            b.set_control(k, false);
        }
        return Ran {
            at: board.at(i).unwrap_or(from),
            ..ended(stop)
        };
    }
}

/// The mover's rules of a bot that only travels: nothing is dug, no temporary block is put down.
#[derive(Clone, Copy, Debug, Default)]
pub struct Travel;

impl MoverHooks for Travel {
    fn rules(&self, _: &Bot, _: &MoverRef<'_>, f: &mut dyn FnMut(&mut dyn Rules)) {
        f(&mut NoRules)
    }
    fn mask(&self) -> u32 {
        // the rule is there and answers no
        1 << rule::CAN_DIG
    }
    fn temp(&self, _: &Bot) -> Option<String> {
        None
    }
    fn own_temp(&self, _: &Bot, _: Cell) -> Option<bool> {
        None
    }
    fn own_pillar(&self, _: &Bot, _: Cell) -> Option<bool> {
        None
    }
    fn is_temp(&self, _: &Bot, _: Cell) -> Option<bool> {
        None
    }
    fn may_dig(&self, _: &Bot, _: Cell) -> Option<bool> {
        Some(false)
    }
    fn build_block(&self, _: &Bot, _: Cell) -> Option<String> {
        None
    }
    fn on_temp(&mut self, _: &Bot, _: Cell, _: &str, _: &str) {}
    fn on_untemp(&mut self, _: &Bot, _: Cell) {}
    fn on_dug(&mut self, _: &Bot, _: Cell, _: &str) {}
    fn on_temp_fail(&mut self, _: &Bot, _: Cell, _: &str) {}
    fn on_route(&mut self, _: &Bot, _: &[PathNode]) {}
    fn on_route_done(&mut self, _: &Bot) {}
    fn on_pillar(&mut self, _: &Bot, _: &PathNode) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::sweep::text;

    /// A lane run backwards: the pattern follows the coordinate, a click is due `lead` cells before its own, clamped to the run.
    #[test]
    fn table_phases_and_leads() {
        let p = text::read(
            "AIPSWEEP 1\nsize 8 2 1\nbots 1\ntemp dirt\n\
stroke 1 0 0 X -1 7 0 1 0 0 2 built 2 2 2 0\nitems stone bricks\nstate stone -\nstate bricks -\n\
click 0 2 0 0 0 0 1 0.5 1 0.5 90 30 0 e\nclick 1 -1 0 0 1 1 1 0.5 1 0.5 90 30 0 -1,0,0\nend\n",
        )
        .expect("plan");
        let reg = Registry::vanilla();
        let t = Table::new(&p.strokes[0], [100, 60, 200], &reg).expect("table");
        assert_eq!((t.len, t.cells()), (8, 8));
        for c in &t.cells {
            let p = c.u.cell[0] - 100;
            assert_eq!((c.step, i32::from(c.u.slot)), (7 - p, p % 2));
            let at = t
                .due
                .iter()
                .position(|d| d.iter().any(|&i| t.cells[i as usize].step == c.step))
                .expect("due") as i32
                - 1;
            let lead = if p % 2 == 0 { 2 } else { -1 };
            assert_eq!(at, (c.step - lead).clamp(-1, 7));
        }
        assert_eq!(t.cells[0].touch, Some([106, 60, 200]));
    }

    /// The climb to a lane's end starts on the ground beside that end, whatever the axis, and its space holds both.
    #[test]
    fn the_climb_starts_beside_the_nearest_side() {
        for (to, edge, a) in [
            ([163, 80, 12], 166, 0),
            ([60, 80, 22], 26, 2),
            ([0, 70, 9], -2, 0),
        ] {
            let ways = feet_of(to, [0, 60, 0], [165, 24, 25]);
            assert_eq!(ways.len(), 4);
            let (spots, bx) = ways[0].clone();
            assert_eq!(
                (spots[0][a], spots[0][1], spots[0][2 - a]),
                (edge, 60, to[2 - a])
            );
            for c in spots.iter().chain([&to]) {
                assert!((0..3).all(|i| bx[i] <= f64::from(c[i]) && f64::from(c[i]) <= bx[i + 3]));
            }
        }
    }

    #[test]
    fn a_composter_stands_at_any_level() {
        let st = |n: &str, l: &str| St {
            name: n.into(),
            props: vec![("level".into(), l.into())],
        };
        assert!(same(&st("composter", "1"), &st("composter", "0")));
        assert!(!same(&st("composter", "1"), &st("cauldron", "1")));
    }
}
