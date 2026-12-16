//! Levels (step 3 of the sweep planner): which lanes have to wait for which, and the layer each bundle is built in.
//!
//! The hard edges are the planner's own (`sequence::edges`, `basins`, `machine_edges`), computed on a sample (`sample`), and lifted to lanes. An
//! edge is worth one level when it is deep or medium (`areas_deep::depth`) and goes from one unit to another; a shallow one (support) only keeps
//! the order: what stands on a block is never in a lower level. A unit is a machine without its power sources and what comes after them; a source
//! lane, a lane after a source and every other lane stand alone. Lanes that wait for each other in a circle share a level. A sorter also
//! waits for the shulker loaders its items flow to. Level = the longest chain of such waits.
//! A cell in no lane passes a wait on without adding a level.
//!
//! A bundle whose lanes land in different levels is split, so that one bundle has one level.

use super::analyze::{self as A, Grid, Kind, Lanes, NONE};
use super::types::{Axis, Bundle, Features, Lane};
use crate::build::machine::is_source_name;
use crate::build::sequence::areas_deep::depth;
use crate::build::sequence::edges::{self, Graph, Model, Step};
use crate::build::sequence::{basins, machine_edges};
use crate::circuits::rules::Cell;
use crate::work::jobs::blueprint::Blueprint;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// What a piston can push: so far its line is sampled.
const PUSH: i32 = 12;
/// How far a sorter's items are followed.
const FLOW: usize = 64;

/// The blueprint cut down to the cells that show every kind of neighbourhood once: both ends of every lane (two periods), the first cell of every
/// combination of lanes that touch, whatever is near a power source, an observer or a piston there, and the cells outside the lanes.
pub fn sample(bp: &Blueprint, g: &Grid, bundles: &[Bundle], ls: &Lanes) -> Blueprint {
    let mut mark = vec![false; g.ids.len()];
    let faces = edges::FACES;
    let around = |mark: &mut Vec<bool>, c: Cell, r: i32| {
        for dx in -r..=r {
            for dy in -r..=r {
                for dz in -r..=r {
                    if let Some(k) = g.index([c[0] + dx, c[1] + dy, c[2] + dz]) {
                        mark[k] = true;
                    }
                }
            }
        }
    };
    let name = |k: usize| match g.ids[k] {
        0 => "",
        s => g.states[s as usize - 1].name.as_str(),
    };
    let wide = |mark: &mut Vec<bool>, k: usize, c: Cell| {
        let n = name(k);
        if is_source_name(n) || n == "observer" || n == "lever" {
            around(mark, c, machine_edges::MR);
        }
        if n == "piston" || n == "sticky_piston" {
            around(mark, c, 1);
            let f = match g.states[g.ids[k] as usize - 1].prop("facing") {
                Some("north") => [0, 0, -1],
                Some("south") => [0, 0, 1],
                Some("west") => [-1, 0, 0],
                Some("east") => [1, 0, 0],
                Some("down") => [0, -1, 0],
                _ => [0, 1, 0],
            };
            for s in 1..=PUSH {
                if let Some(k) = g.index([c[0] + f[0] * s, c[1] + f[1] * s, c[2] + f[2] * s]) {
                    mark[k] = true;
                }
            }
        }
    };
    let mut seen: HashSet<[u32; 8]> = HashSet::new();
    for b in &bp.blocks {
        let c = [b.x, b.y, b.z];
        let Some(k) = g.index(c) else { continue };
        let me = ls.owner[k];
        if me == NONE {
            // cells outside the lanes, and what the world makes
            mark[k] = true;
            if g.ids[k] != 0 {
                for d in faces {
                    if let Some(j) = g.index(A::add(c, d)) {
                        mark[j] = true;
                    }
                }
            }
            continue;
        }
        let (bi, _) = ls.list[me as usize];
        let bu = &bundles[bi as usize];
        let pos = A::along(bu.axis, c).0;
        let w = 2 * i32::from(bu.period);
        if pos < bu.from + w || pos > bu.to - w {
            mark[k] = true;
        }
        let mut key = [NONE; 8];
        key[0] = me;
        key[1] = u32::from(g.ids[k]);
        for (i, d) in faces.iter().enumerate() {
            if let Some(j) = g.index(A::add(c, *d)) {
                key[i + 2] = ls.owner[j];
            }
        }
        if seen.insert(key) {
            mark[k] = true;
            for d in faces {
                if let Some(j) = g.index(A::add(c, d)) {
                    mark[j] = true;
                }
            }
            wide(&mut mark, k, c);
        }
    }
    Blueprint {
        size: bp.size,
        palette: bp.palette.clone(),
        blocks: bp
            .blocks
            .iter()
            .filter(|b| g.index([b.x, b.y, b.z]).is_some_and(|k| mark[k]))
            .cloned()
            .collect(),
        entities: Vec::new(),
        data_version: bp.data_version,
        offset: None,
    }
}

/// The hard edges of a (sampled) blueprint.
pub fn graph(m: &Model) -> Graph {
    let mut g = edges::base(m);
    basins::add_edges(m, &mut g);
    machine_edges::add_machines(m, &mut g, &[]);
    g
}

/// Strongly connected components of a graph given by successors; returns the component per node, numbered in reverse topological order
/// (a component's successors have smaller numbers).
fn circles(succ: &[Vec<(u32, u32)>]) -> (Vec<u32>, usize) {
    let n = succ.len();
    let (mut index, mut low) = (vec![0u32; n], vec![0u32; n]);
    let mut comp = vec![NONE; n];
    let (mut next, mut comps) = (1u32, 0u32);
    let mut open: Vec<u32> = Vec::new();
    let mut call: Vec<(u32, usize)> = Vec::new();
    for s in 0..n as u32 {
        if index[s as usize] != 0 {
            continue;
        }
        call.push((s, 0));
        while let Some((v, i)) = call.pop() {
            let vu = v as usize;
            if i == 0 {
                index[vu] = next;
                low[vu] = next;
                next += 1;
                open.push(v);
            } else {
                low[vu] = low[vu].min(low[succ[vu][i - 1].0 as usize]);
            }
            let mut k = i;
            let mut down = None;
            while k < succ[vu].len() {
                let t = succ[vu][k].0;
                k += 1;
                if index[t as usize] == 0 {
                    down = Some(t);
                    break;
                }
                if comp[t as usize] == NONE {
                    low[vu] = low[vu].min(index[t as usize]);
                }
            }
            if let Some(t) = down {
                call.push((v, k));
                call.push((t, 0));
                continue;
            }
            if low[vu] == index[vu] {
                while let Some(w) = open.pop() {
                    comp[w as usize] = comps;
                    if w == v {
                        break;
                    }
                }
                comps += 1;
            }
        }
    }
    (comp, comps as usize)
}

/// The shulker loaders the items of a sorter reach: down its lower hopper and along the hoppers and droppers after it.
fn flows_to(g: &Grid, ls: &Lanes, from: Cell) -> Vec<Cell> {
    let mut c = from;
    for _ in 0..FLOW {
        let near: Vec<Cell> = edges::FACES
            .iter()
            .map(|d| A::add(c, *d))
            .filter(|n| ls.loaders.contains(n))
            .collect();
        if !near.is_empty() {
            return near;
        }
        let Some(s) = g.at(c).checked_sub(1).map(|k| &g.states[k as usize]) else {
            break;
        };
        if s.name != "hopper" && s.name != "dropper" {
            break;
        }
        c = match s.prop("facing") {
            Some("north") => A::add(c, [0, 0, -1]),
            Some("south") => A::add(c, [0, 0, 1]),
            Some("west") => A::add(c, [-1, 0, 0]),
            Some("east") => A::add(c, [1, 0, 0]),
            Some("up") => A::add(c, [0, 1, 0]),
            _ => A::add(c, [0, -1, 0]),
        };
    }
    Vec::new()
}

/// A level per lane.
fn lane_levels(g: &Grid, ls: &Lanes, m: &Model, gr: &Graph) -> Vec<u32> {
    // the lane or loose cell of every graph node
    let nl = ls.list.len();
    let lane: Vec<Option<u32>> = m.cells.iter().map(|c| ls.of(g, *c)).collect();
    // what comes after a power source by any edge
    let mut succ: Vec<Vec<u32>> = vec![Vec::new(); gr.nodes.len()];
    for (b, ps) in gr.preds.iter().enumerate() {
        for (a, _) in ps {
            succ[*a as usize].push(b as u32);
        }
    }
    let source = |i: u32| {
        is_source_name(m.name(i)) || (m.name(i) == "lever" && m.prop(i, "powered") == Some("true"))
    };
    let mut alone = vec![false; nl];
    let mut seen = vec![false; gr.nodes.len()];
    let mut st: Vec<u32> = (0..m.cells.len() as u32)
        .filter(|&i| source(i))
        .map(|i| gr.place[i as usize])
        .collect();
    while let Some(n) = st.pop() {
        if std::mem::replace(&mut seen[n as usize], true) {
            continue;
        }
        if let Step::Place(i) = gr.nodes[n as usize] {
            if let Some(l) = lane[i as usize] {
                alone[l as usize] = true;
            }
        }
        st.extend(succ[n as usize].iter().copied());
    }
    // units: the machines' bodies, then single lanes, then loose cells, then the graph's own nodes (gates, waterlogged blocks' buckets)
    let mut body: BTreeMap<u32, u32> = BTreeMap::new();
    let mut units = 0u32;
    let mut fresh = || {
        units += 1;
        units - 1
    };
    let unit: Vec<u32> = (0..nl)
        .map(|l| match &ls.kind[l] {
            Kind::Machine(k) if !alone[l] => *body.entry(*k).or_insert_with(&mut fresh),
            _ => fresh(),
        })
        .collect();
    let cell_unit: Vec<u32> = lane
        .iter()
        .map(|l| l.map_or_else(&mut fresh, |l| unit[l as usize]))
        .collect();
    let node: Vec<u32> = gr
        .nodes
        .iter()
        .map(|s| match s {
            Step::Place(i) | Step::Fill(i) => cell_unit[*i as usize],
            Step::Bucket(i) if m.source(*i) => cell_unit[*i as usize],
            _ => fresh(),
        })
        .collect();
    let mut e: BTreeSet<(u32, u32, u32)> = BTreeSet::new();
    for (b, ps) in gr.preds.iter().enumerate() {
        for &(a, w) in ps {
            // a gate only passes on: the wait was counted on the way in
            let through = gr.nodes[a as usize] == Step::Gate;
            // a loose cell is no feature: what waits for it counts, it adds no level of its own
            let loose = matches!(gr.nodes[b], Step::Place(i) | Step::Bucket(i) | Step::Fill(i) if lane[i as usize].is_none());
            let w = u32::from(depth(w) >= 2 && !through && !loose);
            let (a, b) = (node[a as usize], node[b]);
            if a != b {
                e.insert((a, b, w));
            }
        }
    }
    for s in &ls.sorters {
        let Some(u) = ls.of(g, s.lower).map(|l| unit[l as usize]) else {
            continue;
        };
        for l in flows_to(g, ls, s.lower)
            .into_iter()
            .filter_map(|c| ls.of(g, c))
        {
            if unit[l as usize] != u {
                e.insert((unit[l as usize], u, 1));
            }
        }
    }
    let mut out: Vec<Vec<(u32, u32)>> = vec![Vec::new(); units as usize];
    for (a, b, w) in e {
        out[a as usize].push((b, w));
    }
    let (comp, n) = circles(&out);
    let mut order: Vec<u32> = (0..units).collect();
    order.sort_by_key(|u| (std::cmp::Reverse(comp[*u as usize]), *u));
    let mut level = vec![0u32; n];
    for u in order {
        let c = comp[u as usize];
        for &(t, w) in &out[u as usize] {
            let d = comp[t as usize];
            if d != c {
                level[d as usize] = level[d as usize].max(level[c as usize] + w);
            }
        }
    }
    unit.iter()
        .map(|u| level[comp[*u as usize] as usize])
        .collect()
}

/// The lanes of `b` with these indices as a bundle of their own.
fn part(b: &Bundle, keep: &[usize], level: u16) -> Bundle {
    let mut map: BTreeMap<u16, u16> = BTreeMap::new();
    let mut states = Vec::new();
    let mut of = |s: u16| {
        *map.entry(s).or_insert_with(|| {
            states.push(b.states[s as usize].clone());
            states.len() as u16 - 1
        })
    };
    let lanes: Vec<Lane> = keep
        .iter()
        .map(|&l| Lane {
            state: of(b.lanes[l].state),
            ..b.lanes[l].clone()
        })
        .collect();
    let cells = b
        .cells
        .iter()
        .map(|row| keep.iter().map(|&l| row[l].map(&mut of)).collect())
        .collect();
    Bundle {
        lanes,
        cells,
        states,
        level,
        ..b.clone()
    }
}

/// Assigns the levels; a bundle with lanes in several levels becomes one bundle per level. Bundles are numbered by level, then size.
pub fn assign(bp: &Blueprint, f: &mut Features) {
    let g = Grid::new(bp);
    let ls = Lanes::new(bp, &g, &f.bundles);
    let m = Model::new(&sample(bp, &g, &f.bundles, &ls));
    let gr = graph(&m);
    let lv = lane_levels(&g, &ls, &m, &gr);
    // no gaps: levels only loose cells have are left out
    let used: BTreeSet<u32> = lv.iter().copied().collect();
    let rank: BTreeMap<u32, u16> = used
        .iter()
        .enumerate()
        .map(|(i, l)| (*l, i as u16))
        .collect();
    let mut by: BTreeMap<(u32, u16), Vec<usize>> = BTreeMap::new();
    for (i, (b, l)) in ls.list.iter().enumerate() {
        by.entry((*b, rank[&lv[i]])).or_default().push(*l as usize);
    }
    let mut out: Vec<Bundle> = by
        .iter()
        .map(|((b, l), keep)| part(&f.bundles[*b as usize], keep, *l))
        .collect();
    A::number(&mut out);
    f.bundles = out;
}

/// The axis' letter and the cross coordinate's (reports).
pub fn letters(a: Axis) -> (&'static str, &'static str) {
    match a {
        Axis::X => ("X", "z"),
        Axis::Z => ("Z", "x"),
    }
}
