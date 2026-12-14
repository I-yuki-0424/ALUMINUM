//! The movement metric of a mover (TASK-20261214-099, docs/proposed/sim-real/unit-099-paths.md): what the bot's body did while a goal was set
//! (inside a top-level `goto`), sampled at every wait of the mover (each wait ends on a physics tick, so the samples are game ticks, no wall
//! clock). Flushed into the build job's `stats` at the end of each top-level walk (keys `mv*`, [`Track::flush`]):
//!
//! - `mvGoals`, `mvReached`, `mvAbandoned`: top-level walks, those that got there, those that did not;
//! - `mvStraight`: the straight-line distance (blocks, 3D) from the start cell to the walk's target cell, summed over the REACHED walks;
//! - `mvPathOk`: the distance the body moved during the reached walks; `mvPath`: during all walks (blocks, 3D, sample to sample);
//! - `mvTicks`, `mvStopped`: ticks sampled with a goal set, of them ticks the body moved less than [`STILL`];
//! - `mvCells`, `mvRevisits`: cell changes of the feet, of them entries into a cell left less than [`REVISIT_TICKS`] ago;
//! - `mvReversals`: cell changes whose horizontal direction is opposite to the previous horizontal cell change's (a back-and-forth);
//! - `mvBreak<Why>`: routes given up mid-walk, by the follower's reason ([`break_key`]: OffRoute, NoProgress, EndedAt, Floor, NoRoom, Lava,
//!   Breath, Step = a step's own failure); `mvNoPlan`: tries whose search found no way;
//! - `mvPlans`: searches made by the walks (one per try); `mvReplans` = searches beyond the first of each walk; `mvPlanTicks`: game ticks
//!   the walks stood while their searches ran (not in `mvTicks`).
//!
//! Wasted-move share = 1 - mvStraight / mvPath (the path a crow's flight to every reached goal does not need); path/straight ratio of the
//! reached walks = mvPathOk / mvStraight.

use std::collections::VecDeque;

/// Below this many blocks per tick the body counts as stopped.
pub const STILL: f64 = 0.02;
/// A cell entered again within this many ticks of leaving it is a revisit (10 s).
pub const REVISIT_TICKS: u64 = 200;

#[derive(Clone, Debug, Default)]
pub struct Track {
    /// ticks sampled (the metric's own clock)
    pub tick: u64,
    last_pos: Option<[f64; 3]>,
    last_cell: Option<[i32; 3]>,
    last_dir: Option<(i32, i32)>,
    /// cells left recently: (cell, tick left)
    recent: VecDeque<([i32; 3], u64)>,
    /// the top-level walk going on: start cell, target, path at its start, plans at its start
    walk: Option<([i32; 3], [i32; 3], f64)>,
    pub goals: f64,
    pub reached: f64,
    pub abandoned: f64,
    pub straight: f64,
    pub path: f64,
    pub path_ok: f64,
    pub ticks: f64,
    pub stopped: f64,
    pub cells: f64,
    pub revisits: f64,
    pub reversals: f64,
    pub plans: f64,
    pub replans: f64,
    pub plan_ticks: f64,
    /// routes given up mid-walk, by [`BREAKS`] index
    pub breaks: [f64; 8],
    pub no_plan: f64,
}

/// The stats keys of the break reasons ([`break_key`]).
pub const BREAKS: [&str; 8] = [
    "mvBreakOffRoute",
    "mvBreakNoProgress",
    "mvBreakEndedAt",
    "mvBreakFloor",
    "mvBreakNoRoom",
    "mvBreakLava",
    "mvBreakBreath",
    "mvBreakStep",
];

/// The [`BREAKS`] index of a follower's or step's reason (the `why` strings of moves.rs `follow_in` / `goto_in`).
pub fn break_key(why: &str) -> usize {
    if why.starts_with("off the route") {
        0
    } else if why.starts_with("no progress") {
        1
    } else if why.starts_with("ended at") {
        2
    } else if why.starts_with("the floor") {
        3
    } else if why.starts_with("no room") {
        4
    } else if why.starts_with("lava") {
        5
    } else if why.starts_with("out of breath") {
        6
    } else {
        7
    }
}

impl Track {
    /// One sample: the body at `p` (feet cell `cell`) after `ticks` ticks of waiting with a goal set.
    pub fn sample(&mut self, p: [f64; 3], cell: [i32; 3], ticks: u64) {
        let ticks = ticks.max(1);
        self.tick += ticks;
        self.ticks += ticks as f64;
        if let Some(q) = self.last_pos {
            let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
            // (a teleport, a respawn: not walking)
            if d < 8.0 {
                self.path += d;
                if d < STILL * ticks as f64 {
                    self.stopped += ticks as f64;
                }
            }
        }
        self.last_pos = Some(p);
        match self.last_cell {
            Some(c) if c == cell => {}
            Some(c) => {
                self.cells += 1.0;
                if self
                    .recent
                    .iter()
                    .any(|(r, t)| *r == cell && self.tick - t <= REVISIT_TICKS)
                {
                    self.revisits += 1.0;
                }
                self.recent.push_back((c, self.tick));
                while self
                    .recent
                    .front()
                    .is_some_and(|(_, t)| self.tick - t > REVISIT_TICKS)
                {
                    self.recent.pop_front();
                }
                let dir = ((cell[0] - c[0]).signum(), (cell[2] - c[2]).signum());
                if dir != (0, 0) {
                    if let Some(o) = self.last_dir {
                        if o.0 * dir.0 + o.1 * dir.1 < 0 {
                            self.reversals += 1.0;
                        }
                    }
                    self.last_dir = Some(dir);
                }
                self.last_cell = Some(cell);
            }
            None => self.last_cell = Some(cell),
        }
    }

    /// A top-level walk from `from` to `to` starts.
    pub fn begin(&mut self, from: [i32; 3], to: [i32; 3]) {
        self.walk = Some((from, to, self.path));
        // (the first sample of a walk measures from where it starts, not from where the last walk ended)
        self.last_pos = None;
    }

    /// A search of the walk.
    pub fn planned(&mut self, first: bool) {
        self.plans += 1.0;
        if !first {
            self.replans += 1.0;
        }
    }

    /// The route was given up mid-walk for `why`.
    pub fn broke(&mut self, why: &str) {
        self.breaks[break_key(why)] += 1.0;
    }

    /// The top-level walk ended (`ok`: it got there).
    pub fn end(&mut self, ok: bool) {
        let Some((from, to, p0)) = self.walk.take() else {
            return;
        };
        self.goals += 1.0;
        if ok {
            self.reached += 1.0;
            let d = (0..3)
                .map(|i| f64::from(to[i] - from[i]).powi(2))
                .sum::<f64>()
                .sqrt();
            self.straight += d;
            self.path_ok += self.path - p0;
        } else {
            self.abandoned += 1.0;
        }
        self.last_pos = None;
    }

    /// The counters since the last flush, as (stats key, amount); the counters are cleared.
    pub fn flush(&mut self) -> Vec<(&'static str, f64)> {
        let mut out = vec![
            ("mvGoals", self.goals),
            ("mvReached", self.reached),
            ("mvAbandoned", self.abandoned),
            ("mvStraight", self.straight),
            ("mvPath", self.path),
            ("mvPathOk", self.path_ok),
            ("mvTicks", self.ticks),
            ("mvStopped", self.stopped),
            ("mvCells", self.cells),
            ("mvRevisits", self.revisits),
            ("mvReversals", self.reversals),
            ("mvPlans", self.plans),
            ("mvReplans", self.replans),
            ("mvPlanTicks", self.plan_ticks),
            ("mvNoPlan", self.no_plan),
        ];
        out.extend(BREAKS.iter().zip(self.breaks).map(|(k, v)| (*k, v)));
        let keep = (
            self.tick,
            self.last_pos,
            self.last_cell,
            self.last_dir,
            std::mem::take(&mut self.recent),
            self.walk,
        );
        *self = Track::default();
        (
            self.tick,
            self.last_pos,
            self.last_cell,
            self.last_dir,
            self.recent,
            self.walk,
        ) = keep;
        out.into_iter().filter(|(_, v)| *v != 0.0).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mover_track_counts_back_and_forth() {
        let mut t = Track::default();
        t.begin([0, 64, 0], [3, 64, 0]);
        // 0 -> 1 -> 2 -> 1 -> 2 -> 3, one sample per cell, then two still ticks
        for x in [0, 1, 2, 1, 2, 3, 3, 3] {
            t.sample([f64::from(x) + 0.5, 64.0, 0.5], [x, 64, 0], 1);
        }
        t.end(true);
        assert_eq!(t.cells, 5.0);
        assert_eq!(t.reversals, 2.0);
        assert_eq!(t.revisits, 2.0);
        assert_eq!(t.stopped, 2.0);
        assert!((t.path_ok - 5.0).abs() < 1e-9 && (t.straight - 3.0).abs() < 1e-9);
        let f = t.flush();
        assert!(f.contains(&("mvReached", 1.0)));
        assert_eq!(t.reached, 0.0);
    }
}
