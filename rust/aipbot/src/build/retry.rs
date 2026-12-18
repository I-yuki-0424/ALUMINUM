//! Retries on game ticks (TASK-20261218-102, docs/proposed/sim-real/unit-102-retry.md): a failed action is tried again at the next game tick
//! on which its cause can have changed (a block changed near its cell, the crew's packs changed), else after a short fixed number of ticks.
//! No doubling: a retry's wait never grows with its attempts; parking after N failures counts attempts (the callers' `MAX_FAILS`,
//! `QUICK_REPAIRS`). A per-bot stagger spreads the retries of a crew over a few ticks and a cap of retries per tick bounds the path searches
//! and claims the wakes cause at once (the next free tick takes the rest).
//!
//! The clock is the caller's ms clock: under `aipbot sim serve` that is game time (the virtual clocks of host/sched.rs advance by 50 ms per
//! server tick), on a live host the system clock (one tick = 50 ms at 20 ticks/s). Everything here is deterministic: the stagger is a fixed
//! hash of the bot's name and every table is ordered (`[det]` repeats run to run).

use std::collections::{BTreeMap, BTreeSet};

/// One game tick (ms).
pub const TICK_MS: f64 = 50.0;
/// No event wakes the retry: it is tried this many ticks later (1 s).
pub const FALLBACK_TICKS: i64 = 20;
/// A failed path search (no way to the cell) without an event: 5 s.
pub const PATH_FALLBACK_TICKS: i64 = 100;
/// A goal given up for now after its N attempts (containers): tried again on an event or after this many ticks (10 s).
pub const LONG_FALLBACK_TICKS: i64 = 200;
/// A bot's retries are moved by 0..STAGGER_TICKS ticks after its name.
pub const STAGGER_TICKS: i64 = 8;
/// At most this many retries fall due on one tick (per job, per host service).
pub const CAP_PER_TICK: u32 = 4;
/// A block change wakes the retries of cells at most this far (Chebyshev).
pub const WAKE_RADIUS: i32 = 2;
/// Host timers (builder.rs, service reconnect): a bot cooled down by its worker after repeated failures is put back after 100 ticks (5 s), an idle bot of a
/// running job after 120 ticks (6 s), a quick repair pass runs 60 ticks (3 s) after the last worker ended.
pub const COOL_TICKS: i64 = 100;
pub const IDLE_TICKS: i64 = 120;
pub const REPAIR_TICKS: i64 = 60;

/// The tick a ms time falls in.
pub fn tick_of(ms: f64) -> i64 {
    (ms / TICK_MS).floor() as i64
}
/// The ms at which tick `t` starts.
pub fn ms_of(t: i64) -> f64 {
    t as f64 * TICK_MS
}
/// FNV-1a of the name (fixed across runs and hosts).
fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}
/// The bot's stagger: 0..STAGGER_TICKS ticks, the same for a name in every run.
pub fn stagger(name: &str) -> i64 {
    (fnv(name) % STAGGER_TICKS as u64) as i64
}
/// The ms at which a retry `ticks` after `now` falls due for `name` (the start of a later tick, staggered by the name). No cap: the host
/// timers, which run one per bot.
pub fn due_ms(now: f64, name: &str, ticks: i64) -> f64 {
    ms_of(tick_of(now) + ticks.max(1) + stagger(name))
}

/// What made an action fail: which event can change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cause {
    /// the world at the cell (a block in the way, nothing to click, a wrong state): a block change near it
    Block,
    /// an item or tool missing: a change of the crew's packs (or a block change near it)
    Item,
    /// no way to the cell: a block change near it
    Path,
}

impl Cause {
    /// The cause of a failure from its `why`.
    pub fn of(why: &str) -> Cause {
        let w = why.to_ascii_lowercase();
        if w.contains("missing") || w.contains("item") || w.contains("tool") || w.contains("stock")
        {
            Cause::Item
        } else if w.contains("way")
            || w.contains("stance")
            || w.contains("path")
            || w.contains("reach")
        {
            Cause::Path
        } else {
            Cause::Block
        }
    }
}

#[derive(Clone, Debug)]
struct Wait {
    cell: (i32, i32, i32),
    cause: Cause,
    due: i64,
}

/// The retries waiting in one job (or one host service): the cell index for the wakes and the per-tick cap.
#[derive(Clone, Debug, Default)]
pub struct Retry {
    waits: BTreeMap<String, Wait>,
    grid: BTreeMap<(i32, i32, i32), BTreeSet<String>>,
    per_tick: BTreeMap<i64, u32>,
    /// counters for the status line and the unit page: armed, woken by an event, moved by the cap
    pub armed: u64,
    pub woken: u64,
    pub capped: u64,
}

fn bucket(c: (i32, i32, i32)) -> (i32, i32, i32) {
    (c.0 >> 3, c.1 >> 3, c.2 >> 3)
}

impl Retry {
    pub fn new() -> Retry {
        Retry::default()
    }
    /// The first tick from `want` on that has room under the cap; takes it.
    pub fn slot(&mut self, want: i64, now_tick: i64) -> i64 {
        // ticks already past hold nothing any more
        while let Some((&t, _)) = self.per_tick.iter().next() {
            if t >= now_tick {
                break;
            }
            self.per_tick.remove(&t);
        }
        let mut t = want.max(now_tick + 1);
        loop {
            let n = self.per_tick.entry(t).or_insert(0);
            if *n < CAP_PER_TICK {
                *n += 1;
                if t != want.max(now_tick + 1) {
                    self.capped += 1;
                }
                return t;
            }
            t += 1;
        }
    }
    /// A failed attempt of `key` (its cell `cell`) by `name`: the ms at which it is tried again without an event (`ticks` later, staggered,
    /// capped). An event of its cause brings it forward ([`Retry::on_block`], [`Retry::on_items`]).
    pub fn arm(
        &mut self,
        key: &str,
        cell: (i32, i32, i32),
        cause: Cause,
        now: f64,
        name: &str,
        ticks: i64,
    ) -> f64 {
        let nt = tick_of(now);
        let due = self.slot(nt + ticks.max(1) + stagger(name), nt);
        self.forget(key);
        self.waits
            .insert(key.to_string(), Wait { cell, cause, due });
        self.grid
            .entry(bucket(cell))
            .or_default()
            .insert(key.to_string());
        self.armed += 1;
        if self.waits.len() > 8192 {
            self.prune(nt);
        }
        ms_of(due)
    }
    /// The key is not waiting any more (done, parked, unparked).
    pub fn forget(&mut self, key: &str) {
        if let Some(w) = self.waits.remove(key) {
            let b = bucket(w.cell);
            if let Some(s) = self.grid.get_mut(&b) {
                s.remove(key);
                if s.is_empty() {
                    self.grid.remove(&b);
                }
            }
        }
    }
    /// Drops every wait already due.
    fn prune(&mut self, now_tick: i64) {
        let gone: Vec<String> = self
            .waits
            .iter()
            .filter(|(_, w)| w.due <= now_tick)
            .map(|(k, _)| k.clone())
            .collect();
        for k in gone {
            self.forget(&k);
        }
    }
    fn wake(&mut self, keys: Vec<String>, nt: i64) -> Vec<(String, f64)> {
        let mut out = Vec::new();
        for k in keys {
            let Some(w) = self.waits.get(&k) else {
                continue;
            };
            if w.due <= nt + 1 {
                // due anyway (or already past): nothing to bring forward
                if w.due <= nt {
                    self.forget(&k);
                }
                continue;
            }
            let t = self.slot(nt + 1, nt);
            self.forget(&k);
            self.woken += 1;
            out.push((k, ms_of(t)));
        }
        out
    }
    /// A block changed at `c` at `now`: the waiting retries of cells near it fall due at the next free tick. Returns (key, ms) of each.
    pub fn on_block(&mut self, c: (i32, i32, i32), now: f64) -> Vec<(String, f64)> {
        if self.waits.is_empty() {
            return Vec::new();
        }
        let nt = tick_of(now);
        let r = WAKE_RADIUS;
        let (lo, hi) = (
            bucket((c.0 - r, c.1 - r, c.2 - r)),
            bucket((c.0 + r, c.1 + r, c.2 + r)),
        );
        let mut keys = Vec::new();
        for bx in lo.0..=hi.0 {
            for by in lo.1..=hi.1 {
                for bz in lo.2..=hi.2 {
                    let Some(s) = self.grid.get(&(bx, by, bz)) else {
                        continue;
                    };
                    for k in s {
                        let w = &self.waits[k];
                        if (w.cell.0 - c.0).abs() <= r
                            && (w.cell.1 - c.1).abs() <= r
                            && (w.cell.2 - c.2).abs() <= r
                        {
                            keys.push(k.clone());
                        }
                    }
                }
            }
        }
        self.wake(keys, nt)
    }
    /// The crew's packs changed: every retry waiting for an item falls due at the next free tick.
    pub fn on_items(&mut self, now: f64) -> Vec<(String, f64)> {
        let keys: Vec<String> = self
            .waits
            .iter()
            .filter(|(_, w)| w.cause == Cause::Item)
            .map(|(k, _)| k.clone())
            .collect();
        self.wake(keys, tick_of(now))
    }
    /// Retries waiting now (diagnostics, tests).
    pub fn waiting(&self) -> usize {
        self.waits.len()
    }
}

// Tests: tests/zz_retry.rs (`retry_*`).
