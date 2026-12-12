//! The static partial order, part 3 (unit U1c): machines and rails.
//!
//! Machines: redstone parts within two cells of each other form one machine (as build/machine.rs). In a machine that has power sources
//! (redstone blocks, redstone torches, a lever that is on) or observers, nothing may fire or move while it is built:
//! - a source comes after every part of its machine within `MR` cells, and every block a retracted piston there would push (up to 12
//!   in front): no part is placed into a powered circuit (a piston placed powered extends at once);
//! - an observer comes after the sources within `MR` (power is what changes its watched cell once that cell and its neighbours stand:
//!   `edges` watched + watch-around); with every part (`PART` gate edges) a part placed after it is not fired: nothing changes in front
//!   of it. An observer that holds up the cell it
//!   watches (a comparator on it) is a part instead (`edges::Graph::early_obs`).
//!
//! What stands on or hangs from a source or an observer (a wire on a redstone block), or comes after one by any edge, is left out of
//! these edges (else a cycle). Local edges keep it linear (at most (2 MR + 1)^3 per source or observer) and keep the seams few: a hall
//! that is one machine does not make every source wait for the whole hall. A piston head stands (`Graph::head_gate`) once the sources
//! near its piston are in.
//!
//! Rails: `build::rails::plan` gives each rail group whose shapes depend on the order (corners, T and L shapes) its step chain with the
//! temporary rails each step needs; the chain becomes edges, each temporary rail a Temp / Untemp node pair around the steps it serves.

use super::edges::{add, why, Cell, Graph, Model, Step};
use crate::build::rails;
use std::collections::{HashMap, HashSet};

#[derive(Default, Debug)]
pub struct MachineStats {
    pub machines: usize,
    pub gated: usize,
    pub sources: usize,
    pub observers: usize,
    pub push: usize,
    pub rail_groups: usize,
    pub rail_temps: usize,
    /// rails `rails::plan_all` found no step for
    pub rail_failed: usize,
    /// cells resting on a piston head (after the machine's sources)
    pub on_head: usize,
}

fn is_source(m: &Model, i: u32) -> bool {
    let n = m.name(i);
    crate::build::machine::is_source_name(n)
        || (n == "lever" && m.prop(i, "powered") == Some("true"))
}

fn find(p: &mut [u32], mut x: u32) -> u32 {
    while p[x as usize] != x {
        let up = p[p[x as usize] as usize];
        p[x as usize] = up;
        x = up;
    }
    x
}

fn dir(f: &str) -> Option<Cell> {
    Some(match f {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        "east" => [1, 0, 0],
        "up" => [0, 1, 0],
        "down" => [0, -1, 0],
        _ => return None,
    })
}

/// Cells whose place step comes after one of `roots`' by any edge already in the graph (what stands on a redstone block, a rail chained
/// to one on an observer...), the roots not included: they cannot go before the machine's gates (that would be a cycle).
fn after(m: &Model, g: &Graph, roots: &[u32]) -> HashSet<u32> {
    let mut succ: Vec<Vec<u32>> = vec![Vec::new(); g.nodes.len()];
    for (b, ps) in g.preds.iter().enumerate() {
        for (a, _) in ps {
            succ[*a as usize].push(b as u32);
        }
    }
    let mut seen = vec![false; g.nodes.len()];
    let mut st: Vec<u32> = roots.iter().map(|&r| g.place[r as usize]).collect();
    while let Some(n) = st.pop() {
        for &k in &succ[n as usize] {
            if !seen[k as usize] {
                seen[k as usize] = true;
                st.push(k);
            }
        }
    }
    let _ = m;
    (0..g.nodes.len())
        .filter(|&k| seen[k])
        .filter_map(|k| match g.nodes[k] {
            Step::Place(i) | Step::Bucket(i) if g.place[i as usize] == k as u32 => Some(i),
            _ => None,
        })
        .collect()
}

/// A source waits for the machine's parts within this many cells of it, an observer for the sources (Chebyshev).
pub const MR: i32 = 5;

/// A state the running machine sets and a player's placement does not give: the cell changes when power first comes.
pub fn changed_by_power(m: &Model, i: u32) -> bool {
    let n = m.name(i);
    let is = |k: &str, v: &str| m.prop(i, k) == Some(v);
    is("extended", "true")
        || is("powered", "true")
        || is("triggered", "true")
        || (n == "redstone_lamp" && is("lit", "true"))
        || (n.starts_with("redstone") && n.ends_with("torch") && is("lit", "false"))
        || (n == "redstone_wire" && m.prop(i, "power").is_some_and(|p| p != "0"))
        || (n == "hopper" && is("enabled", "false"))
}

pub fn add_machines(m: &Model, g: &mut Graph, area: &[u16]) -> MachineStats {
    let mut st = MachineStats::default();
    let n = m.cells.len();
    let _ = area;
    let part: Vec<bool> = (0..n as u32)
        .map(|i| crate::build::machine::is_part(m.name(i)))
        .collect();
    let mut uf: Vec<u32> = (0..n as u32).collect();
    for i in 0..n as u32 {
        if !part[i as usize] {
            continue;
        }
        let c = m.cells[i as usize];
        for dx in -2..=2 {
            for dy in -2..=2 {
                for dz in -2..=2 {
                    if let Some(j) = m.at(add(c, [dx, dy, dz])) {
                        if j > i && part[j as usize] {
                            let (a, b) = (find(&mut uf, i), find(&mut uf, j));
                            if a != b {
                                uf[a.max(b) as usize] = a.min(b);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut groups: HashMap<u32, Vec<u32>> = HashMap::new();
    for i in 0..n as u32 {
        if part[i as usize] {
            let r = find(&mut uf, i);
            groups.entry(r).or_default().push(i);
        }
    }
    st.machines = groups.len();
    let sources: Vec<u32> = (0..n as u32).filter(|&i| is_source(m, i)).collect();
    // an observer pulses once when it is placed (vanilla updates the new state from its neighbours' shapes: ObserverBlock.updateShape
    // on its facing side schedules the pulse), so it is a part like any other, placed before what its output reaches
    let observers: Vec<u32> = (0..n as u32).filter(|&i| m.name(i) == "observer").collect();
    // an observer whose watched cell the running machine changes (a piston extended in the blueprint, a powered diode or rail, a lit
    // lamp, a torch turned off): it fires when power first comes, so it is placed after the sources near it, with what it reaches
    let late: HashSet<u32> = observers
        .iter()
        .copied()
        .filter(|o| !g.early_obs.contains(o))
        .filter(|&o| {
            let watched = |o: u32| {
                m.prop(o, "facing")
                    .and_then(dir)
                    .and_then(|f| m.at(add(m.cells[o as usize], f)))
            };
            // or it watches an observer that holds up such a cell (`edges::Graph::early_obs`: that one is first and pulses with power)
            watched(o).is_some_and(|w| {
                changed_by_power(m, w)
                    || (g.early_obs.contains(&w)
                        && watched(w).is_some_and(|w2| changed_by_power(m, w2)))
            })
        })
        .collect();
    let late_obs = |i: u32| late.contains(&i);
    // the cells resting on or hanging from a piston head: the head is there only once the machine runs
    let mut head_of: HashMap<Cell, u32> = HashMap::new();
    for i in 0..n as u32 {
        let nm = m.name(i);
        if (nm == "piston" || nm == "sticky_piston") && m.prop(i, "extended") == Some("true") {
            if let Some(f) = m.prop(i, "facing").and_then(dir) {
                let h = add(m.cells[i as usize], f);
                if m.free.contains(&h) {
                    head_of.insert(h, i);
                }
            }
        }
    }
    let mut on_head: Vec<(u32, Cell)> = Vec::new();
    for i in 0..n as u32 {
        let c = m.cells[i as usize];
        let under = add(c, [0, -1, 0]);
        let rest = if super::edges::needs_under(m.name(i)) && head_of.contains_key(&under) {
            Some(under)
        } else {
            super::edges::attached_to(m, i).filter(|a| head_of.contains_key(a))
        };
        if let Some(h) = rest {
            on_head.push((i, h));
        }
    }
    let mut roots_s = sources.clone();
    roots_s.extend(on_head.iter().map(|(i, _)| *i));
    let mut late_s = after(m, g, &roots_s);
    late_s.extend(on_head.iter().map(|(i, _)| *i));
    let late_o = after(m, g, &observers);
    // an observer before the cell behind it (its output) and the parts beside that cell: its placement pulse fires into nothing.
    // Skipped where the target is already an ancestor of the observer (a cycle).
    let mut out_edges = Vec::new();
    for &o in &observers {
        let Some(f) = m.prop(o, "facing").and_then(dir) else {
            continue;
        };
        let oc = m.cells[o as usize];
        let out = add(oc, [-f[0], -f[1], -f[2]]);
        let Some(oi) = m.at(out) else { continue };
        let mut anc: HashSet<u32> = HashSet::new();
        let mut st2 = vec![g.place[o as usize]];
        while let Some(x) = st2.pop() {
            if anc.len() > 256 {
                break;
            }
            for (p, _) in &g.preds[x as usize] {
                if anc.insert(*p) {
                    st2.push(*p);
                }
            }
        }
        let mut targets = vec![oi];
        if !part[oi as usize] {
            for d in super::edges::FACES {
                if let Some(j) = m.at(add(out, d)) {
                    if j != o && part[j as usize] {
                        targets.push(j);
                    }
                }
            }
        }
        for t in targets {
            if !anc.contains(&g.place[t as usize]) && !late_s.contains(&t) {
                out_edges.push((o, t));
            }
        }
    }
    for (o, t) in out_edges {
        g.edge(g.place[o as usize], g.place[t as usize], why::OBSERVER);
        st.observers += 1;
    }
    // an observer after the neighbours of its watched cell, unless that neighbour comes after an observer itself
    let is_obs: HashSet<u32> = observers.iter().copied().collect();
    for (k, o) in std::mem::take(&mut g.watch_around) {
        if !late_o.contains(&k) && !is_obs.contains(&k) {
            g.edge(g.place[k as usize], g.place[o as usize], why::WATCH_AROUND);
        }
    }
    // what comes after a late observer (its output, what watches that) cannot come before the sources either
    let late_v: Vec<u32> = late.iter().copied().collect();
    let late_l = after(m, g, &late_v);
    let mut gate_of: HashMap<u32, u32> = HashMap::new();
    let has_head: HashSet<u32> = head_of.values().copied().collect();
    let mut keys: Vec<u32> = groups.keys().copied().collect();
    keys.sort();
    for k in keys {
        let cells = &groups[&k];
        let srcs: Vec<u32> = cells.iter().copied().filter(|&i| is_source(m, i)).collect();
        let obs: Vec<u32> = cells.iter().copied().filter(|&i| late_obs(i)).collect();
        if srcs.is_empty() && obs.is_empty() {
            continue;
        }
        st.gated += 1;
        // a hopper (power only locks it) and a dropper or dispenser that power does not reach in the blueprint neither move nor emit
        // when placed into a powered circuit: free to come later (the only click face may be a part that waits for power)
        let inert = |i: u32| match m.name(i) {
            "hopper" => true,
            "dropper" | "dispenser" => m.prop(i, "triggered") != Some("true"),
            _ => false,
        };
        let early = |i: u32| {
            !is_source(m, i)
                && !inert(i)
                && !late_obs(i)
                && !late_s.contains(&i)
                && !late_o.contains(&i)
                && !late_l.contains(&i)
        };
        let mut before: Vec<u32> = cells.iter().copied().filter(|&i| early(i)).collect();
        // what the machine's retracted pistons would push
        for &i in cells {
            let nm = m.name(i);
            if (nm == "piston" || nm == "sticky_piston") && m.prop(i, "extended") != Some("true") {
                if let Some(f) = m.prop(i, "facing").and_then(dir) {
                    let mut c = m.cells[i as usize];
                    for _ in 0..12 {
                        c = add(c, f);
                        let Some(j) = m.at(c) else { break };
                        if !part[j as usize] && early(j) {
                            before.push(j);
                            st.push += 1;
                        }
                    }
                }
            }
        }
        before.sort();
        before.dedup();
        // local edges: a source after the machine's parts within MR of it, an observer after the parts and sources within MR (a hall
        // that is one machine would else make every source wait for the whole hall, every area for every other)
        let set: HashSet<u32> = before.iter().copied().collect();
        let src_set: HashSet<u32> = srcs
            .iter()
            .copied()
            .filter(|s| !late_o.contains(s))
            .collect();
        let around = |c: Cell, f: &mut dyn FnMut(u32)| {
            for dx in -MR..=MR {
                for dy in -MR..=MR {
                    for dz in -MR..=MR {
                        if let Some(j) = m.at(add(c, [dx, dy, dz])) {
                            f(j);
                        }
                    }
                }
            }
        };
        for &s in &srcs {
            if late_o.contains(&s) {
                continue;
            }
            let mut pre = Vec::new();
            around(m.cells[s as usize], &mut |j| {
                if set.contains(&j) {
                    pre.push(j);
                }
            });
            for j in pre {
                g.edge(g.place[j as usize], g.place[s as usize], why::SOURCE);
            }
            st.sources += 1;
        }
        for &o in &obs {
            let mut pre = Vec::new();
            // its watched cell and that cell's neighbours come first (`edges`); what changes the watched cell afterwards is power: the
            // sources near it
            around(m.cells[o as usize], &mut |j| {
                if src_set.contains(&j) {
                    pre.push(j);
                }
            });
            for j in pre {
                g.edge(g.place[j as usize], g.place[o as usize], why::OBSERVER);
            }
            st.observers += 1;
        }
        // a piston head stands once the sources near its piston are in
        for &i in cells {
            if !has_head.contains(&i) {
                continue;
            }
            let gt = g.add(Step::Gate);
            let mut pre = Vec::new();
            around(m.cells[i as usize], &mut |j| {
                if src_set.contains(&j) {
                    pre.push(j);
                }
            });
            for j in pre {
                g.edge(g.place[j as usize], gt, why::SOURCE);
            }
            g.edge(g.place[i as usize], gt, why::SOURCE);
            gate_of.insert(i, gt);
        }
    }
    for (h, p) in &head_of {
        if let Some(&g2) = gate_of.get(p) {
            g.head_gate.insert(*h, g2);
        }
    }
    for (i, h) in on_head {
        if let Some(&g2) = g.head_gate.get(&h) {
            g.edge(g2, g.place[i as usize], why::SUPPORT);
            st.on_head += 1;
        }
    }
    st
}

/// A block next to which a temporary solid block could carry power or change a circuit (rails are not: the support's own rail is
/// above it, and a powered rail is powered only through a block that a source powers).
fn conducts_near(n: &str) -> bool {
    n.contains("redstone")
        || n.contains("repeater")
        || n.contains("comparator")
        || n.contains("observer")
        || n.contains("piston")
        || n.contains("lever")
        || n.contains("button")
        || n.contains("pressure_plate")
        || n.contains("torch")
        || n.contains("hopper")
        || n.contains("dropper")
        || n.contains("dispenser")
        || n.contains("note_block")
        || n.contains("daylight")
        || n.contains("target")
        || n.contains("lamp")
        || n.contains("door")
        || n.contains("trapdoor")
        || n.contains("tripwire")
        || n.contains("sculk")
        || n.contains("bell")
        || n.contains("tnt")
}

/// Rail groups: their step chains and temporary rails (`rails::plan`).
pub fn add_rails(m: &Model, g: &mut Graph, st: &mut MachineStats) {
    let list: Vec<(rails::P, String, String)> = (0..m.cells.len() as u32)
        .filter(|&i| rails::is_rail(m.name(i)))
        .map(|i| {
            (
                m.cells[i as usize],
                m.name(i).to_string(),
                m.prop(i, "shape").unwrap_or("north_south").to_string(),
            )
        })
        .collect();
    if list.is_empty() {
        return;
    }
    let watched: HashSet<Cell> = (0..m.cells.len() as u32)
        .filter(|&i| m.name(i) == "observer")
        .filter_map(|i| {
            m.prop(i, "facing")
                .and_then(dir)
                .map(|f| add(m.cells[i as usize], f))
        })
        .collect();
    // a blueprint block placed later may make way for a temporary rail (it comes after the rail is taken away), unless something
    // stands on it, hangs from it, or it is a machine part
    let later = |p: rails::P| {
        m.at(p).is_some_and(|i| {
            !rails::is_rail(m.name(i))
                && !crate::build::machine::is_part(m.name(i))
                && super::edges::FACES.iter().all(|d| {
                    m.at(add(p, *d)).is_none_or(|j| {
                        super::edges::attached_to(m, j) != Some(p)
                            && !(super::edges::needs_under(m.name(j)) && *d == [0, 1, 0])
                    })
                })
        })
    };
    // an air cell under a temporary rail may hold a temporary block (the rail's support) when nothing there can be powered through it
    // or hangs from it: main storage's grids of short powered tracks need a rail in the gap between their ends (rails.rs test
    // plan_all_grid_of_short_powered_tracks)
    let support_ok = |b: rails::P| {
        b[1] >= 0
            && !m.idx.contains_key(&b)
            && !m.derived.contains_key(&b)
            && !m.free.contains(&b)
            && !watched.contains(&b)
            && super::edges::FACES.iter().all(|d| {
                let n = add(b, *d);
                *d == [0, 1, 0]
                    || m.at(n).is_none_or(|j| {
                        if m.name(j) == "observer" {
                            // an observer beside it neither watches it (`watched`) nor outputs into it
                            m.prop(j, "facing")
                                .and_then(dir)
                                .is_none_or(|f| add(n, [-f[0], -f[1], -f[2]]) != b)
                        } else {
                            !conducts_near(m.name(j))
                        }
                    })
            })
    };
    let free = |p: rails::P| {
        p[1] >= 0
            && (!m.idx.contains_key(&p) || later(p))
            && !m.derived.contains_key(&p)
            && !m.free.contains(&p)
            && !watched.contains(&p)
            && (p[1] == 0
                || m.idx.contains_key(&add(p, [0, -1, 0]))
                || support_ok(add(p, [0, -1, 0])))
    };
    let seq = rails::plan_all(&list, &free);
    st.rail_groups += seq.steps.iter().filter(|s| !s.temps.is_empty()).count();
    st.rail_failed += seq.failed.len();
    if std::env::var("SEQ_RAILDBG").is_ok() {
        for (k, f) in seq.failed.iter().enumerate() {
            eprintln!("RAILFAIL {f:?}");
            if k < 8 || (f[1] == 53 && f[0] <= 6) {
                // why no temporary rail: each side cell, what stands there and under it
                for d in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]] {
                    let q = add(*f, d);
                    let b = add(q, [0, -1, 0]);
                    let nm = |c: Cell| m.at(c).map_or("air", |i| m.name(i));
                    let around: Vec<&str> =
                        super::edges::FACES.iter().map(|e| nm(add(b, *e))).collect();
                    eprintln!(
                        "  side {q:?} {} free={} below {} support_ok={} around_below={around:?}",
                        nm(q),
                        free(q),
                        nm(b),
                        support_ok(b)
                    );
                }
            }
        }
    }
    // every rail event (a temporary rail in, a target, a temporary rail out) after the last event on each cell within REACH of it: steps
    // that can see each other keep the plan's order, the rest are free (rails::Seq)
    let r = rails::REACH;
    let mut last: HashMap<Cell, u32> = HashMap::new();
    let mut event = |g: &mut Graph, at: Cell, node: u32, w: u8| {
        for dx in -r..=r {
            for dz in -r..=r {
                if dx.abs() + dz.abs() > r {
                    continue;
                }
                for dy in -r..=r {
                    if let Some(&e) = last.get(&add(at, [dx, dy, dz])) {
                        if e != node {
                            g.edge(e, node, w);
                        }
                    }
                }
            }
        }
        last.insert(at, node);
    };
    for s in &seq.steps {
        let Some(i) = m.at(s.c) else { continue };
        let pn = g.place[i as usize];
        let mut outs = Vec::new();
        for &t in &s.temps {
            let tn = g.add(Step::Temp(t, true));
            let un = g.add(Step::Untemp(t, true));
            g.serves.insert(tn, i);
            g.serves.insert(un, i);
            let below = add(t, [0, -1, 0]);
            if let Some(f) = m.at(below) {
                g.edge(g.place[f as usize], tn, why::SUPPORT);
            } else if below[1] >= 0 {
                // the temporary support: in before the rail, out after it
                let sn = g.add(Step::Temp(below, false));
                let su = g.add(Step::Untemp(below, false));
                g.serves.insert(sn, i);
                g.serves.insert(su, i);
                g.edge(sn, tn, why::RAIL_TEMP);
                g.edge(un, su, why::RAIL_TEMP);
                g.edge(sn, su, why::RAIL_TEMP);
                g.no_temp.insert(below);
                st.rail_temps += 1;
            }
            event(g, t, tn, why::RAIL_TEMP);
            g.edge(tn, pn, why::RAIL_TEMP);
            g.edge(tn, un, why::RAIL_TEMP);
            outs.push((t, un));
            g.no_temp.insert(t);
            st.rail_temps += 1;
        }
        event(g, s.c, pn, why::RAIL);
        for (t, un) in outs {
            g.edge(pn, un, why::RAIL_TEMP);
            event(g, t, un, why::RAIL_TEMP);
            if let Some(b) = m.at(t) {
                g.edge(un, g.place[b as usize], why::RAIL_TEMP);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::edges::{base, tests::bp, Model};
    use super::*;

    #[test]
    fn order_plan_pistons_get_their_push_set_and_power_last() {
        let b = bp(&[
            (
                [2, 0, 2],
                "sticky_piston",
                &[("facing", "east"), ("extended", "false")],
            ),
            ([3, 0, 2], "slime_block", &[]),
            ([4, 0, 2], "stone", &[]),
            ([1, 0, 2], "redstone_block", &[]),
            ([2, 0, 4], "observer", &[("facing", "north")]),
            ([2, 0, 3], "redstone_wire", &[]),
        ]);
        let m = Model::new(&b);
        let mut g = base(&m);
        let s = add_machines(&m, &mut g, &vec![0; m.cells.len()]);
        // the observer's output cell (south of it) is empty: no output edge
        assert_eq!(
            (s.gated, s.sources, s.observers, s.push),
            (1, 1, 0, 2),
            "{s:?}"
        );
        let rb = g.place[m.at([1, 0, 2]).unwrap() as usize];
        let parts: HashSet<Cell> = g.preds[rb as usize]
            .iter()
            .map(|(p, _)| m.cells[g.cell_of(*p).unwrap() as usize])
            .collect();
        // the parts within MR (the observer and the wire too) and the blocks the piston pushes
        let want: HashSet<Cell> = [[2, 0, 2], [3, 0, 2], [4, 0, 2], [2, 0, 3], [2, 0, 4]]
            .into_iter()
            .collect();
        assert_eq!(parts, want);
    }

    #[test]
    fn order_plan_rails_corner_gets_a_chain() {
        // an L of rails: the corner must come where its neighbours bend it right
        let b = bp(&[
            ([2, 0, 2], "rail", &[("shape", "south_east")]),
            ([3, 0, 2], "rail", &[("shape", "east_west")]),
            ([2, 0, 3], "rail", &[("shape", "north_south")]),
            ([4, 0, 2], "rail", &[("shape", "east_west")]),
        ]);
        let m = Model::new(&b);
        let mut g = base(&m);
        let mut s = MachineStats::default();
        add_rails(&m, &mut g, &mut s);
        assert_eq!(s.rail_failed, 0, "{s:?}");
        let rail_edges = g
            .preds
            .iter()
            .flatten()
            .filter(|(_, w)| *w == why::RAIL)
            .count();
        assert!(rail_edges >= 3, "{rail_edges} rail edges");
    }
}
