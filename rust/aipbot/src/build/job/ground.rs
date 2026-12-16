//! The site's ground in parts (TASK-20261216-101): a big site on natural terrain is cleared part by part, each part by a pit of its own box,
//! and a part that is clear is built on while the next one is dug. Before, nothing was placed until the pit over the whole site was done: on a
//! hill (9,900 cells for a 45 x 23 x 46 blueprint) that was the whole run.
//!
//! A pit digs everything in its box, so a part's pit never reaches into a part that is built on; what the blueprint has within a cell of a part
//! that is not clear waits with it. Only for the sweep builder: the ordinary drive has half its crew on a small part then, with few stances, and
//! ends later than with one pit. BUILD_PARTS=1 cuts for both, 0 for none. A site with little to dig, or a crew of one, is one part as before.

use super::{BuildJob, PitBox, PIT_ROUNDS};
use crate::build::ledger::Cell;
use crate::build::task::{Kind, Stage, Task};

/// Less to dig than this: one part.
const MIN_CELLS: usize = 1500;
/// About this wide is a part (the pit's regions are 16 wide), and at most this many parts.
const WIDE: i32 = 22;
const MOST: i32 = 8;
/// A builder that has found nothing to do for this long digs with the others, ms.
const IDLE_MS: f64 = 20_000.0;
/// No task done for this long is nothing to do, ms.
const DRY_MS: f64 = 60_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub x0: i32,
    pub x1: i32,
    pub z0: i32,
    pub z1: i32,
    /// pits dug here
    pub rounds: u32,
    pub clear: bool,
}

impl Part {
    fn has(&self, x: i32, z: i32, by: i32) -> bool {
        x >= self.x0 - by && x <= self.x1 + by && z >= self.z0 - by && z <= self.z1 + by
    }
}

#[derive(Clone, Debug, Default)]
pub struct Ground {
    pub parts: Vec<Part>,
    /// cells to dig in the parts that are not clear, kept out of the job's tasks (once a part is clear)
    pub later: Vec<Cell>,
    /// the cut was decided (once per job)
    pub decided: bool,
    /// the sweep builder builds this site: only it gains from parts
    pub sweep: bool,
    /// the sweep builder's wish: cut the site across x (true) or z
    pub across_x: Option<bool>,
    /// (after a restart) columns the crew has built on already: no pit there
    pub built: Vec<(i32, i32)>,
    /// builders that found nothing to do, since when
    idle: std::collections::BTreeMap<String, f64>,
}

/// `n` strips of about the same width across x or z.
pub fn strips(x: (i32, i32), z: (i32, i32), across_x: bool) -> Vec<Part> {
    let (lo, hi) = if across_x { x } else { z };
    let len = hi - lo + 1;
    let n = (len / WIDE).clamp(1, MOST);
    (0..n)
        .map(|i| {
            let (a, b) = (lo + len * i / n, lo + len * (i + 1) / n - 1);
            Part {
                x0: if across_x { a } else { x.0 },
                x1: if across_x { b } else { x.1 },
                z0: if across_x { z.0 } else { a },
                z1: if across_x { z.1 } else { b },
                rounds: 0,
                clear: false,
            }
        })
        .collect()
}

/// Is it work for the pit (`planPit`)?
fn digs(tk: &Task) -> bool {
    matches!(tk.kind, Kind::Clear | Kind::Fill) || tk.kind == Kind::Place && tk.wrong
}

impl Ground {
    /// Some part is not clear yet.
    pub fn partial(&self) -> bool {
        self.parts.iter().any(|p| !p.clear)
    }
    /// Some parts are clear and some are not.
    pub fn mixed(&self) -> bool {
        self.partial() && self.parts.iter().any(|p| p.clear)
    }
    /// Is the column, with one cell around it, in clear parts only?
    pub fn open(&self, x: i32, z: i32) -> bool {
        self.open_box([x, x, z, z])
    }
    /// The same for all columns of x0, x1, z0, z1.
    pub fn open_box(&self, b: [i32; 4]) -> bool {
        !self.parts.iter().any(|p| {
            !p.clear && b[0] <= p.x1 + 1 && b[1] >= p.x0 - 1 && b[2] <= p.z1 + 1 && b[3] >= p.z0 - 1
        })
    }
    fn part_at(&self, x: i32, z: i32) -> Option<usize> {
        self.parts.iter().position(|p| p.has(x, z, 0))
    }
}

impl BuildJob {
    /// Both sides of the site across x and z, whole.
    pub fn site_xz(&self) -> ((i32, i32), (i32, i32)) {
        let (b, s) = (self.t.bx, self.t.size);
        ((b[0], b[0] + s[0] - 1), (b[2], b[2] + s[2] - 1))
    }

    /// A survey's tasks: the cut is decided with the first one, the parts that are clear now are marked, and what stands in or beside a part that
    /// is not clear is taken out.
    pub(super) fn ground_survey(&mut self, tasks: Vec<Task>, unknown: usize) -> Vec<Task> {
        let dig = |me: &Self, tk: &Task| digs(tk) && me.t.inside(tk.x, tk.y, tk.z);
        if !self.ground.decided && !tasks.is_empty() {
            self.ground.decided = true;
            let n = tasks.iter().filter(|t| dig(self, t)).count();
            let env = |k: &str| std::env::var(k).unwrap_or_default();
            // the ordinary drive is faster with everyone in one pit (docs/proposed/sim-real/unit-101-natural.md)
            let wanted = match env("BUILD_PARTS").as_str() {
                "0" => false,
                "1" => true,
                _ => self.ground.sweep,
            };
            if n >= MIN_CELLS
                && self.bots.len() >= 2
                && self.pit_factory.is_some()
                && (self.pit_rounds == 0 || !self.ground.built.is_empty())
                && self.stat("placed") == 0.0
                && wanted
                && env("BUILD_PIT") != "0"
            {
                let (x, z) = self.site_xz();
                let across = self.ground.across_x.unwrap_or(x.1 - x.0 >= z.1 - z.0);
                let mut parts = strips(x, z, across);
                for p in &mut parts {
                    p.clear = self.ground.built.iter().any(|c| p.has(c.0, c.1, 0));
                }
                if parts.len() > 1 && parts.iter().any(|p| !p.clear) {
                    self.say(&format!(
                        "the site is cleared in {} parts across {}: a part that is clear is built on while the next one is dug",
                        parts.len(),
                        if across { "x" } else { "z" }
                    ));
                    self.ground.parts = parts;
                    self.pit_rounds = 0;
                }
            }
        }
        if !self.ground.partial() || self.wrapping {
            return tasks;
        }
        let running = self.pit_phase.as_ref().is_some_and(|p| !p.done);
        if !running {
            let mut left = vec![0usize; self.ground.parts.len()];
            for tk in tasks.iter().filter(|t| dig(self, t)) {
                if let Some(i) = self.ground.part_at(tk.x, tk.z) {
                    left[i] += 1;
                }
            }
            let stalled = self.pit_phase.as_ref().is_some_and(|p| p.stalled);
            let mut said = Vec::new();
            for (i, p) in self.ground.parts.iter_mut().enumerate() {
                let dug = p.rounds >= PIT_ROUNDS || p.rounds > 0 && (stalled || left[i] == 0);
                if !p.clear && (dug || left[i] == 0 && unknown == 0) {
                    p.clear = true;
                    said.push(format!(
                        "the ground of {}..{} x {}..{} is ready ({} cells left as they are)",
                        p.x0, p.x1, p.z0, p.z1, left[i]
                    ));
                }
            }
            for s in said {
                self.say(&s);
            }
            if !self.ground.partial() {
                // what the pits left is parked as after the last round of one pit over the whole site
                self.pit_rounds = PIT_ROUNDS;
                self.ground.later.clear();
                return tasks;
            }
        }
        if !self.ground.mixed() {
            return tasks;
        }
        self.ground.later.clear();
        let mut out = Vec::new();
        for tk in tasks {
            if self.ground.open(tk.x, tk.z) {
                // water, lava and what comes last wait until the whole site is dug
                if tk.kind.stage() != Stage::Late {
                    out.push(tk);
                }
            } else if tk.kind == Kind::Untemp {
                out.push(tk);
            } else if dig(self, &tk) {
                self.ground.later.push((tk.x, tk.y, tk.z));
            }
        }
        out
    }

    /// The cells the next pit has to dig: the whole site's, or with parts those of the part that is next (one already begun, else the one with
    /// the least to dig).
    pub(super) fn ground_dig(&mut self) -> Vec<Cell> {
        let mut all: Vec<Cell> = self
            .tasks
            .values()
            .filter_map(|t| {
                let tk = t.get();
                (digs(&tk) && self.t.inside(tk.x, tk.y, tk.z)).then_some((tk.x, tk.y, tk.z))
            })
            .collect();
        if !self.ground.partial() {
            return all;
        }
        all.extend(self.ground.later.iter().copied());
        let mut n = vec![0usize; self.ground.parts.len()];
        for c in &all {
            if let Some(i) = self.ground.part_at(c.0, c.2) {
                n[i] += 1;
            }
        }
        let next = (0..n.len())
            .filter(|&i| !self.ground.parts[i].clear && n[i] > 0)
            .min_by_key(|&i| (self.ground.parts[i].rounds == 0, n[i], i));
        let Some(i) = next else {
            return Vec::new();
        };
        self.ground.parts[i].rounds += 1;
        let p = self.ground.parts[i];
        all.retain(|c| p.has(c.0, c.2, 0));
        all
    }

    /// The box around them.
    pub(super) fn box_of(cells: &[Cell]) -> Option<PitBox> {
        let f = cells.first()?;
        let mut b = PitBox {
            x0: f.0,
            x1: f.0,
            z0: f.2,
            z1: f.2,
            top: f.1,
            bottom: f.1,
        };
        for c in cells {
            b.x0 = b.x0.min(c.0);
            b.x1 = b.x1.max(c.0);
            b.z0 = b.z0.min(c.2);
            b.z1 = b.z1.max(c.2);
            b.top = b.top.max(c.1);
            b.bottom = b.bottom.min(c.1);
        }
        Some(b)
    }

    /// Does this bot build on the parts that are clear while the others dig the next one? The first half of the crew does, as long as there is
    /// something to do for it.
    pub fn builds_meanwhile(&self, name: &str) -> bool {
        if !self.ground.mixed() || self.stage != Stage::Place {
            return false;
        }
        let at = self.bots.keys().position(|n| n == name);
        let idle = self
            .ground
            .idle
            .get(name)
            .is_some_and(|t| self.ms() - t > IDLE_MS);
        at.is_some_and(|i| i < (self.bots.len() / 2).max(1))
            && !idle
            && self.tasks.values().any(|t| t.get().kind.placing())
    }

    /// Does this bot dig now, whatever the stage's own work is (none, when all that is clear is built)?
    pub fn digs_meanwhile(&self, name: &str) -> bool {
        let pit = self.pit_phase.as_ref().is_some_and(|p| !p.done);
        self.ground.mixed()
            && self.stage != Stage::Survey
            && !self.wrapping
            && (pit || !self.ground.later.is_empty() && self.pit_for != Some(self.gen))
            && !self.builds_meanwhile(name)
    }

    /// The bot's last claim: did it get work?
    pub fn ground_claimed(&mut self, name: &str, got: bool) {
        if !self.ground.mixed() {
            return;
        }
        // (claims that all fail are no work either: the last cells of a part often wait for something in the next one)
        let now = self.ms();
        let done = self.record(name).ok.last().copied();
        match done {
            Some(t) if got && now - t < DRY_MS => {
                self.ground.idle.remove(name);
            }
            _ => {
                self.ground.idle.entry(name.to_string()).or_insert(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_strips_cover_the_site_once() {
        let p = strips((7, 51), (4, 49), true);
        assert_eq!(p.len(), 2);
        for x in 7..=51 {
            assert_eq!(p.iter().filter(|q| q.has(x, 10, 0)).count(), 1);
        }
        assert_eq!(strips((0, 368), (0, 368), false).len(), 8);
        assert_eq!(strips((0, 20), (0, 20), true).len(), 1);
    }

    #[test]
    fn natural_only_columns_away_from_undug_parts_are_open() {
        let mut g = Ground {
            parts: strips((0, 45), (0, 9), true),
            ..Ground::default()
        };
        assert!(g.partial() && !g.mixed() && !g.open(3, 3));
        g.parts[0].clear = true;
        assert!(g.mixed() && g.open(21, 3) && !g.open(22, 3) && !g.open(30, 3));
        g.parts[1].clear = true;
        assert!(!g.partial() && g.open(30, 3));
    }
}
