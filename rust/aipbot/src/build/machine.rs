//! The data side of src/build/machine.js: the machines of a target (redstone parts within two cells of each other, with what their pistons
//! can push), which part is a power source, whether a machine is powered by what the world holds, and the order rule `waits`. The watch
//! (`attach`: counting piston fires from block updates) is behaviour and stays with the drive's port.

use super::rules::vec_of;
use super::state::{self as S, St};
use super::target::Target;
use crate::work::pat::alt;
use std::collections::HashMap;
use std::sync::Mutex;

/// `PART`.
pub fn is_part(n: &str) -> bool {
    alt(
        n,
        &[
            "redstone_wire",
            "redstone_torch",
            "redstone_wall_torch",
            "redstone_block",
            "repeater",
            "comparator",
            "piston",
            "sticky_piston",
            "piston_head",
            "observer",
            "lever",
            "daylight_detector",
            "target",
            "tripwire_hook",
            "hopper",
            "dropper",
            "dispenser",
            "note_block",
            "redstone_lamp",
            "lectern",
            "trapped_chest",
            "detector_rail",
            "powered_rail",
            "activator_rail",
            "sculk_sensor",
            "calibrated_sculk_sensor",
        ],
        &["_button", "_pressure_plate"],
        &[],
    )
}
/// `SOURCE`.
pub fn is_source_name(n: &str) -> bool {
    matches!(
        n,
        "redstone_torch" | "redstone_wall_torch" | "redstone_block"
    )
}
/// `isSource(w)`: a lever that is on counts.
pub fn is_source(w: &St) -> bool {
    let n = S::bare(&w.name);
    is_source_name(n) || (n == "lever" && w.prop("powered") == Some("true"))
}

/// A machine's gate: its id, the cells of its region that are not sources, and the 5 s cache of `waits` (shared by every source of it).
#[derive(Debug)]
pub struct Machine {
    pub id: usize,
    pub cells: Vec<usize>,
    cache: Mutex<Option<(f64, bool)>>,
}

impl Machine {
    /// machine.js's `m.at`, `m.left` (the "cells still open" answer of the last 5 s) set from outside: the crew L4 starts the machines where
    /// the recorded JS job's stood (BuildJob::load); None forgets it.
    pub fn set_cache(&self, v: Option<(f64, bool)>) {
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = v;
    }
}

/// `machines(t)`.
#[derive(Debug, Default)]
pub struct Machines {
    /// source cell -> its machine (an index into `machines`)
    pub gate: HashMap<usize, usize>,
    /// in `gate`'s insertion order
    pub gate_order: Vec<usize>,
    pub machines: Vec<Machine>,
    /// observer cell -> the cell it watches
    pub watch: HashMap<usize, usize>,
    /// observers whose watched cell is a piston head of the blueprint (its piston extended): the head comes when the machine runs, so the
    /// observer goes in only once the head stands (`watches_head`)
    pub watch_head: std::collections::HashSet<usize>,
    /// observers whose watched cell rests on them (a repeater on an observer facing up): the observer goes first, its watched cell after
    /// it by the support rule (the static order's `early_obs`); waiting for that cell too was a two-way wait (the survey's dropper lines)
    pub rests: std::collections::HashSet<usize>,
    /// observer -> the cells watched further down its chain (an observer watching an observer fires when that one's watched cell comes)
    pub chain: HashMap<usize, Vec<usize>>,
    pub groups: usize,
    pub group_of: HashMap<usize, usize>,
    /// group -> its sources, in order
    pub sources: HashMap<usize, Vec<usize>>,
}

/// `machines(t)`, computed once per target.
pub fn machines(t: &Target) -> &Machines {
    t.machines.get_or_init(|| compute(t))
}

fn compute(t: &Target) -> Machines {
    let mut parts = Vec::new();
    for i in 0..t.n {
        if t.is_air(i) {
            continue;
        }
        if is_part(S::bare(&t.state_of(i).name)) {
            parts.push(i);
        }
    }
    let is_part_cell: std::collections::HashSet<usize> = parts.iter().copied().collect();
    let mut group: HashMap<usize, usize> = HashMap::new();
    let mut g = 0usize;
    for &p in &parts {
        if group.contains_key(&p) {
            continue;
        }
        let mut q = vec![p];
        group.insert(p, g);
        let mut k = 0;
        while k < q.len() {
            let c = t.cell(q[k]);
            k += 1;
            for dx in -2..=2 {
                for dy in -2..=2 {
                    for dz in -2..=2 {
                        let (x, y, z) = (c[0] + dx, c[1] + dy, c[2] + dz);
                        if !t.inside(x, y, z) {
                            continue;
                        }
                        let j = t.idx(x, y, z);
                        if is_part_cell.contains(&j) && !group.contains_key(&j) {
                            group.insert(j, g);
                            q.push(j);
                        }
                    }
                }
            }
        }
        g += 1;
    }
    let mut boxes: HashMap<usize, [i32; 6]> = HashMap::new();
    let grow = |boxes: &mut HashMap<usize, [i32; 6]>, id: usize, x: i32, y: i32, z: i32| {
        let r = boxes.entry(id).or_insert([x, x, y, y, z, z]);
        r[0] = r[0].min(x);
        r[1] = r[1].max(x);
        r[2] = r[2].min(y);
        r[3] = r[3].max(y);
        r[4] = r[4].min(z);
        r[5] = r[5].max(z);
    };
    for &p in &parts {
        let c = t.cell(p);
        let id = group[&p];
        let w = t.state_of(p);
        grow(&mut boxes, id, c[0] - 1, c[1] - 1, c[2] - 1);
        grow(&mut boxes, id, c[0] + 1, c[1] + 1, c[2] + 1);
        if S::bare(&w.name).ends_with("piston") {
            if let Some(d) = w.prop("facing").and_then(vec_of) {
                grow(
                    &mut boxes,
                    id,
                    c[0] + d[0] * 13,
                    c[1] + d[1] * 13,
                    c[2] + d[2] * 13,
                );
            }
        }
    }
    let mut m = Machines {
        groups: g,
        ..Default::default()
    };
    let mut by_group: HashMap<usize, usize> = HashMap::new();
    let b = t.bx;
    let s = t.size;
    for &p in &parts {
        let w = t.state_of(p);
        let n = S::bare(&w.name);
        if is_source(w) {
            let id = group[&p];
            let mi = match by_group.get(&id) {
                Some(&mi) => mi,
                None => {
                    let r = boxes[&id];
                    let mut l = Vec::new();
                    for y in r[2].max(b[1])..=r[3].min(b[1] + s[1] - 1) {
                        for z in r[4].max(b[2])..=r[5].min(b[2] + s[2] - 1) {
                            for x in r[0].max(b[0])..=r[1].min(b[0] + s[0] - 1) {
                                let j = t.idx(x, y, z);
                                if t.is_air(j) {
                                    continue;
                                }
                                if !is_source(t.state_of(j)) {
                                    l.push(j);
                                }
                            }
                        }
                    }
                    m.machines.push(Machine {
                        id,
                        cells: l,
                        cache: Mutex::new(None),
                    });
                    by_group.insert(id, m.machines.len() - 1);
                    m.machines.len() - 1
                }
            };
            if m.gate.insert(p, mi).is_none() {
                m.gate_order.push(p);
            }
        }
        if n == "observer" {
            if let Some(d) = w.prop("facing").and_then(vec_of) {
                let c = t.cell(p);
                if t.inside(c[0] + d[0], c[1] + d[1], c[2] + d[2]) {
                    let wi = t.idx(c[0] + d[0], c[1] + d[1], c[2] + d[2]);
                    m.watch.insert(p, wi);
                    if !t.is_air(wi) && S::bare(&t.state_of(wi).name) == "piston_head" {
                        m.watch_head.insert(p);
                    }
                }
            }
        }
    }
    for (&p, &wi) in &m.watch {
        let d = {
            let (a, b) = (t.cell(p), t.cell(wi));
            [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
        };
        if t.recipe_of(wi, None)
            .ok()
            .flatten()
            .is_some_and(|r| r.deps.contains(&d))
        {
            m.rests.insert(p);
        }
        let mut l = Vec::new();
        let mut cur = wi;
        while let Some(&next) = m.watch.get(&cur) {
            if next == p || l.contains(&next) || l.len() >= 8 {
                break;
            }
            l.push(next);
            cur = next;
        }
        if !l.is_empty() {
            m.chain.insert(p, l);
        }
    }
    for &p in &m.gate_order {
        m.sources.entry(group[&p]).or_default().push(p);
    }
    m.group_of = group;
    m
}

/// `powered(t, i, have)`: is the machine of part i powered yet (every source of it stands in the world)? `have(j)`: the state in cell j.
pub fn powered(t: &Target, i: usize, have: &dyn Fn(usize) -> Option<St>) -> bool {
    let m = machines(t);
    let Some(id) = m.group_of.get(&i) else {
        return true;
    };
    let Some(src) = m.sources.get(id).filter(|s| !s.is_empty()) else {
        return true;
    };
    src.iter()
        .all(|&j| have(j).is_some_and(|h| S::bare(&h.name) == S::bare(&t.state_of(j).name)))
}

/// TASK-20261214-098 (unit bp-machines): the cell observer `i` watches when that cell is a piston head of the blueprint, else None.
/// The head stands only once the machine has run (its piston is placed retracted and extends when power comes, often only when the late
/// stage fills the container a comparator reads); an observer placed before sees the head arrive and fires the machine a second time (the
/// survey's SelectiveShulker: a piston pushed a column up one cell). Such an observer is placed in the late stage, after the head stands.
pub fn watches_head(t: &Target, i: usize) -> Option<usize> {
    let m = machines(t);
    if m.watch_head.contains(&i) {
        m.watch.get(&i).copied()
    } else {
        None
    }
}

/// `waits(t, tk, open, now)`: why a place or fix of cell `i` waits for its machine, or None. `open(j)`: is cell j still to place.
pub fn waits(
    t: &Target,
    i: Option<usize>,
    open: &dyn Fn(usize) -> bool,
    now: f64,
) -> Option<&'static str> {
    let i = i?;
    let m = machines(t);
    if let Some(&mi) = m.gate.get(&i) {
        let mac = &m.machines[mi];
        let mut c = mac.cache.lock().unwrap_or_else(|e| e.into_inner());
        let left = match *c {
            Some((at, left)) if now - at <= 5000.0 => left,
            _ => {
                let left = mac.cells.iter().any(|&j| open(j));
                *c = Some((now, left));
                left
            }
        };
        if left {
            return Some("a power source: placed when its machine stands");
        }
    }
    if let Some(&wi) = m.watch.get(&i) {
        if open(wi) && !m.rests.contains(&i) {
            return Some("an observer: placed when the cell it watches stands");
        }
    }
    if let Some(l) = m.chain.get(&i) {
        if l.iter().any(|&k| open(k)) {
            return Some("an observer: placed when the cells its chain of observers watches stand");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::jobs::blueprint::{Blueprint, BpBlock, PState};

    type Cell<'a> = ([i32; 3], &'a str, &'a [(&'a str, &'a str)]);

    fn target(cells: &[Cell]) -> Target {
        let mut palette = Vec::new();
        let mut blocks = Vec::new();
        for (c, n, p) in cells {
            palette.push(PState {
                name: format!("minecraft:{n}"),
                props: p
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            });
            blocks.push(BpBlock {
                x: c[0],
                y: c[1],
                z: c[2],
                s: (palette.len() - 1) as u32,
                nbt: None,
            });
        }
        let bp = Blueprint {
            size: [3, 4, 1],
            palette,
            blocks,
            entities: Vec::new(),
            data_version: 0,
            offset: None,
        };
        Target::new(&bp, [0, 0, 0]).expect("target")
    }

    /// TASK-20261214-098: an observer that watches the head of an extended piston waits for the head; one that watches a block does not.
    #[test]
    fn machine_observer_watching_a_piston_head() {
        let t = target(&[
            (
                [1, 3, 0],
                "sticky_piston",
                &[("facing", "down"), ("extended", "true")],
            ),
            (
                [1, 2, 0],
                "piston_head",
                &[("facing", "down"), ("type", "sticky"), ("short", "false")],
            ),
            (
                [1, 1, 0],
                "observer",
                &[("facing", "up"), ("powered", "false")],
            ),
            (
                [0, 1, 0],
                "observer",
                &[("facing", "down"), ("powered", "false")],
            ),
            ([0, 0, 0], "stone", &[]),
        ]);
        let obs = t.idx(1, 1, 0);
        let head = t.idx(1, 2, 0);
        assert_eq!(watches_head(&t, obs), Some(head));
        assert_eq!(watches_head(&t, t.idx(0, 1, 0)), None);
        assert_eq!(watches_head(&t, t.idx(0, 0, 0)), None);
    }

    /// TASK-20261214-098: a repeater on an observer facing up rests on it: the observer does not wait for it (a two-way wait with the
    /// repeater's support); an observer watching that observer waits for the repeater too (its chain).
    #[test]
    fn machine_observer_rests_and_chain() {
        let t = target(&[
            ([1, 3, 0], "repeater", &[("facing", "east"), ("delay", "1")]),
            (
                [1, 2, 0],
                "observer",
                &[("facing", "up"), ("powered", "false")],
            ),
            (
                [1, 1, 0],
                "observer",
                &[("facing", "up"), ("powered", "false")],
            ),
            ([1, 0, 0], "stone", &[]),
        ]);
        let (rep, top, low) = (t.idx(1, 3, 0), t.idx(1, 2, 0), t.idx(1, 1, 0));
        let open_rep = |j: usize| j == rep;
        assert_eq!(waits(&t, Some(top), &open_rep, 0.0), None);
        assert!(waits(&t, Some(low), &open_rep, 0.0).is_some());
        let none = |_: usize| false;
        assert_eq!(waits(&t, Some(low), &none, 0.0), None);
        let open_top = |j: usize| j == top;
        assert!(waits(&t, Some(low), &open_top, 0.0).is_some());
    }
}
