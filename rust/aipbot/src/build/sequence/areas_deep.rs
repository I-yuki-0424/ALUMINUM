//! Areas by dependency depth (the owner's design of 2026-12-12 evening; it replaces the straight-line equal split `areas::equal`).
//!
//! 1. Contract: every hard edge of the step graph gets a depth (`depth`): 3 = deep (a machine's parts and sources, pushed blocks,
//!    observers and what they watch, a rail group's chain, a basin's walls and its water, a waterlogged block), 2 = medium (an attached
//!    block and what it hangs on, a container and its contents), 1 = shallow (support, click, temporaries). Bucket and fill steps belong
//!    to their cell. The deep edges, then the medium ones, are contracted by union-find (Kruskal order), a union only while the
//!    cluster's difficulty stays under `CAP_SHARE` of one area's: a machine is one cluster unless it is larger than that (the hall of a
//!    storage system, whose machines all touch, would else be one cluster); `Deep::cut_deep` counts the deep edges the areas cut.
//! 2. Partition: the clusters (weight = the sum of their cells' `difficulty::cell_secs`, place = their mean column) are cut into N by
//!    recursive bisection on x or z; each cut is the plane, among those whose sides are within `SLACK` of one area's difficulty of the
//!    balanced share, that crosses the least edge weight (deep 8, medium 3, shallow 1, and 0.25 per face-adjacent cell pair, so a cut
//!    is also short: areas stay compact). Then boundary clusters move from the heaviest area to a lighter neighbour while the spread
//!    falls (`balance`).
//! 3. Columns: a column (x, z) belongs to the area holding most of its cells; a column outside the blueprint to the nearest owned one
//!    (`Split::cols`): where an area may raise a pillar of temporary blocks.

use super::areas::Split;
use super::edges::{why, Graph, Model, Step};
use std::collections::HashMap;

/// A cluster's difficulty is kept under this share of one area's.
pub const CAP_SHARE: f64 = 0.25;
/// A bisection plane may leave its sides off the balanced share by this much of one area's difficulty.
pub const SLACK: f64 = 0.05;
/// Edge weights by depth (index = depth), and per face-adjacent pair of cells.
const W_DEPTH: [f64; 4] = [0.0, 1.0, 3.0, 8.0];
const W_ADJ: f64 = 0.25;

/// The depth of a hard edge: 3 deep, 2 medium, 1 shallow.
pub fn depth(w: u8) -> u8 {
    match w {
        why::PART
        | why::SOURCE
        | why::PUSH
        | why::OBSERVER
        | why::WATCHED
        | why::WATCH_AROUND
        | why::RAIL
        | why::RAIL_TEMP
        | why::WALL
        | why::WATER
        | why::LOGGED => 3,
        why::ATTACHED | why::FILL | why::KEEP_OPEN => 2,
        _ => 1,
    }
}

pub struct Deep {
    /// area per cell
    pub area: Vec<u16>,
    pub split: Split,
    /// cluster per cell, and the number of clusters
    pub cluster: Vec<u32>,
    pub clusters: usize,
    /// deep edges between cells of different areas / all deep edges between cells
    pub cut_deep: usize,
    pub deep_edges: usize,
    /// per area the sum of its cells' weights
    pub weight: Vec<f64>,
}

struct Uf {
    p: Vec<u32>,
    w: Vec<f64>,
}

impl Uf {
    fn find(&mut self, mut a: u32) -> u32 {
        while self.p[a as usize] != a {
            let g = self.p[self.p[a as usize] as usize];
            self.p[a as usize] = g;
            a = g;
        }
        a
    }
}

/// Edges between graph nodes with their depth (a node's own bucket/fill steps are joined to its place step separately).
fn node_edges(g: &Graph) -> Vec<(u32, u32, u8)> {
    let mut e = Vec::new();
    for (b, ps) in g.preds.iter().enumerate() {
        for &(a, w) in ps {
            e.push((a, b as u32, depth(w)));
        }
    }
    e
}

/// Split the model's cells into `n` areas by dependency depth, balanced on `cw` (per cell, seconds).
pub fn deep(m: &Model, g: &Graph, cw: &[f64], n: usize) -> Deep {
    let n = n.max(1);
    let nc = m.cells.len();
    let nn = g.nodes.len();
    let total: f64 = cw.iter().sum();
    let cap = (total / n as f64 * CAP_SHARE).max(1.0);
    // union-find over nodes; a cell's weight sits on its place node
    let mut uf = Uf { p: (0..nn as u32).collect(), w: vec![0.0; nn] };
    for i in 0..nc {
        uf.w[g.place[i] as usize] += cw[i];
    }
    let join = |uf: &mut Uf, a: u32, b: u32, capped: bool| {
        let (ra, rb) = (uf.find(a), uf.find(b));
        if ra == rb {
            return;
        }
        if capped && uf.w[ra as usize] + uf.w[rb as usize] > cap {
            return;
        }
        let (big, small) = if uf.w[ra as usize] >= uf.w[rb as usize] { (ra, rb) } else { (rb, ra) };
        uf.p[small as usize] = big;
        uf.w[big as usize] += uf.w[small as usize];
    };
    for (k, s) in g.nodes.iter().enumerate() {
        if let Step::Bucket(i) | Step::Fill(i) = s {
            join(&mut uf, g.place[*i as usize], k as u32, false);
        }
    }
    let edges = node_edges(g);
    // Kruskal order: deep before medium; within a depth, edges between two circuit blocks first (a machine's own parts join before
    // the floor it stands on can fill the cluster up to the cap)
    let circ = |n: u32| g.cell_of(n).is_some_and(|i| super::difficulty::circuit(m.name(i)));
    let mut order: Vec<(u8, u8, u32, u32)> = edges
        .iter()
        .filter(|e| e.2 >= 2)
        .map(|&(a, b, d)| (3 - d, 2 - circ(a) as u8 - circ(b) as u8, a, b))
        .collect();
    order.sort_unstable();
    for &(_, _, a, b) in &order {
        join(&mut uf, a, b, true);
    }
    // clusters of cells
    let mut cid: HashMap<u32, u32> = HashMap::new();
    let mut cluster = vec![0u32; nc];
    for (i, c) in cluster.iter_mut().enumerate() {
        let r = uf.find(g.place[i]);
        let k = cid.len() as u32;
        *c = *cid.entry(r).or_insert(k);
    }
    let ncl = cid.len();
    let mut cw_cl = vec![0.0f64; ncl];
    let mut cx = vec![(0.0f64, 0.0f64, 0usize); ncl];
    for i in 0..nc {
        let k = cluster[i] as usize;
        cw_cl[k] += cw[i];
        cx[k].0 += m.cells[i][0] as f64;
        cx[k].1 += m.cells[i][2] as f64;
        cx[k].2 += 1;
    }
    let pos: Vec<[f64; 2]> = cx.iter().map(|&(x, z, c)| [x / c.max(1) as f64, z / c.max(1) as f64]).collect();
    // cluster graph: hard edges between cells (gates resolved to the cells around them) and face adjacency
    let mut cell_of_node: Vec<u32> = vec![u32::MAX; nn];
    for (k, c) in cell_of_node.iter_mut().enumerate() {
        if let Some(i) = g.cell_of(k as u32) {
            *c = i;
        }
    }
    // a gate stands for the cells it joins: attach it to the first cell among its predecessors
    for (k, s) in g.nodes.iter().enumerate() {
        if *s == Step::Gate {
            if let Some(&(a, _)) = g.preds[k].iter().find(|(a, _)| cell_of_node[*a as usize] != u32::MAX) {
                cell_of_node[k] = cell_of_node[a as usize];
            }
        }
    }
    let mut cg: HashMap<(u32, u32), f64> = HashMap::new();
    let (mut deep_edges, mut deep_cell_edges) = (0usize, Vec::new());
    for &(a, b, d) in &edges {
        let (ca, cb) = (cell_of_node[a as usize], cell_of_node[b as usize]);
        if ca == u32::MAX || cb == u32::MAX || ca == cb {
            continue;
        }
        if d == 3 {
            deep_edges += 1;
            deep_cell_edges.push((ca, cb));
        }
        let (ka, kb) = (cluster[ca as usize], cluster[cb as usize]);
        if ka != kb {
            *cg.entry((ka.min(kb), ka.max(kb))).or_default() += W_DEPTH[d as usize];
        }
    }
    for (i, c) in m.cells.iter().enumerate() {
        for d in [[1, 0, 0], [0, 1, 0], [0, 0, 1]] {
            if let Some(j) = m.at([c[0] + d[0], c[1] + d[1], c[2] + d[2]]) {
                let (ka, kb) = (cluster[i], cluster[j as usize]);
                if ka != kb {
                    *cg.entry((ka.min(kb), ka.max(kb))).or_default() += W_ADJ;
                }
            }
        }
    }
    let mut adj: Vec<Vec<(u32, f64)>> = vec![Vec::new(); ncl];
    for (&(a, b), &w) in &cg {
        adj[a as usize].push((b, w));
        adj[b as usize].push((a, w));
    }
    for v in &mut adj {
        v.sort_by_key(|e| e.0);
    }
    // recursive bisection
    let mut part = vec![0u16; ncl];
    let mut next = 0u16;
    let mean = total / n as f64;
    bisect(&pos, &cw_cl, &adj, (0..ncl as u32).collect(), n, mean, &mut part, &mut next);
    balance(&cw_cl, &adj, &mut part, n, mean);
    let area: Vec<u16> = cluster.iter().map(|&k| part[k as usize]).collect();
    let mut weight = vec![0.0; n];
    for i in 0..nc {
        weight[area[i] as usize] += cw[i];
    }
    let cut_deep = deep_cell_edges.iter().filter(|(a, b)| area[*a as usize] != area[*b as usize]).count();
    let split = Split::from_cells(m, &area);
    Deep { area, split, cluster, clusters: ncl, cut_deep, deep_edges, weight }
}

#[allow(clippy::too_many_arguments)]
fn bisect(
    pos: &[[f64; 2]],
    w: &[f64],
    adj: &[Vec<(u32, f64)>],
    mut cl: Vec<u32>,
    k: usize,
    mean: f64,
    part: &mut [u16],
    next: &mut u16,
) {
    if k <= 1 || cl.len() < 2 {
        for &c in &cl {
            part[c as usize] = *next;
        }
        *next += k.max(1) as u16;
        return;
    }
    let k1 = k / 2;
    let tot: f64 = cl.iter().map(|&c| w[c as usize]).sum();
    let target = tot * k1 as f64 / k as f64;
    let slack = SLACK * mean;
    // (score, imbalance, axis, position)
    let mut best: Option<(f64, f64, usize, usize)> = None;
    let mut sorted: [Vec<u32>; 2] = [Vec::new(), Vec::new()];
    for (ax, srt) in sorted.iter_mut().enumerate() {
        let mut s = cl.clone();
        s.sort_by(|a, b| pos[*a as usize][ax].total_cmp(&pos[*b as usize][ax]).then(a.cmp(b)));
        let mut at: HashMap<u32, usize> = HashMap::with_capacity(s.len());
        for (p, &c) in s.iter().enumerate() {
            at.insert(c, p);
        }
        // crossing weight of the cut after position p: edges (u, v) with p(u) <= p < p(v)
        let mut diff = vec![0.0f64; s.len() + 1];
        for (p, &c) in s.iter().enumerate() {
            for &(d, ew) in &adj[c as usize] {
                if let Some(&q) = at.get(&d) {
                    if q > p {
                        diff[p] += ew;
                        diff[q] -= ew;
                    }
                }
            }
        }
        let (mut left, mut cross) = (0.0, 0.0);
        let mut cands: Vec<(f64, f64, usize)> = Vec::new();
        for p in 0..s.len() - 1 {
            left += w[s[p] as usize];
            cross += diff[p];
            // only between distinct positions on the axis: equal columns stay together
            if pos[s[p] as usize][ax] == pos[s[p + 1] as usize][ax] {
                continue;
            }
            cands.push((cross, (left - target).abs(), p));
        }
        let within: Vec<&(f64, f64, usize)> = cands.iter().filter(|c| c.1 <= slack).collect();
        let pick = if within.is_empty() {
            cands.iter().min_by(|a, b| a.1.total_cmp(&b.1))
        } else {
            within.into_iter().min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
        };
        if let Some(&(cr, im, p)) = pick {
            // a cut outside the slack competes on balance first
            let score = if im <= slack { cr } else { f64::MAX / 4.0 + im };
            if best.is_none_or(|b| (score, im) < (b.0, b.1)) {
                best = Some((score, im, ax, p));
            }
        }
        *srt = s;
    }
    let Some((_, _, ax, p)) = best else {
        for &c in &cl {
            part[c as usize] = *next;
        }
        *next += k as u16;
        return;
    };
    cl = std::mem::take(&mut sorted[ax]);
    let right = cl.split_off(p + 1);
    bisect(pos, w, adj, cl, k1, mean, part, next);
    bisect(pos, w, adj, right, k - k1, mean, part, next);
}

/// Move boundary clusters from the heaviest area to a lighter neighbour while that lowers the heaviest (the cluster whose move cuts
/// the least extra edge weight first).
fn balance(w: &[f64], adj: &[Vec<(u32, f64)>], part: &mut [u16], n: usize, mean: f64) {
    if n < 2 {
        return;
    }
    let mut aw = vec![0.0f64; n];
    for (c, &p) in part.iter().enumerate() {
        aw[p as usize] += w[c];
    }
    for _ in 0..20_000 {
        let (h, &wh) = match aw.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)) {
            Some(x) => x,
            None => return,
        };
        let wl = aw.iter().cloned().fold(f64::MAX, f64::min);
        if wh - wl <= 0.02 * mean {
            return;
        }
        // candidates: clusters of h with a neighbour in another area
        let mut best: Option<(f64, u32, u16)> = None;
        for c in 0..part.len() {
            if part[c] as usize != h || w[c] <= 0.0 {
                continue;
            }
            let mut to: HashMap<u16, f64> = HashMap::new();
            let mut inside = 0.0;
            for &(d, ew) in &adj[c] {
                let pd = part[d as usize];
                if pd as usize == h {
                    inside += ew;
                } else {
                    *to.entry(pd).or_default() += ew;
                }
            }
            for (&b, &ext) in &to {
                // the move must leave both below the old heaviest
                if aw[b as usize] + w[c] >= wh {
                    continue;
                }
                let gain = inside - ext;
                if best.is_none_or(|x| gain < x.0) {
                    best = Some((gain, c as u32, b));
                }
            }
        }
        let Some((_, c, b)) = best else { return };
        part[c as usize] = b;
        aw[h] -= w[c as usize];
        aw[b as usize] += w[c as usize];
    }
}

#[cfg(test)]
mod tests {
    use super::super::edges::tests::bp;
    use super::super::{basins, edges, machine_edges};
    use super::*;

    fn graph(m: &Model) -> Graph {
        let mut g = edges::base(m);
        basins::add_edges(m, &mut g);
        let mut ms = machine_edges::MachineStats::default();
        machine_edges::add_rails(m, &mut g, &mut ms);
        machine_edges::add_machines(m, &mut g, &vec![0u16; m.cells.len()]);
        g
    }

    /// A floor 24 x 8 of stone and a piston machine (lever, wire, piston, stone to push) on top of it across the middle (x 10..14):
    /// the straight equal cut at x 12 would cut the machine; the deep split keeps it in one area and stays balanced.
    #[test]
    fn order_plan2_deep_never_cuts_a_machine() {
        let mut cells: Vec<([i32; 3], &str, &[(&str, &str)])> = Vec::new();
        for x in 0..24 {
            for z in 0..8 {
                cells.push(([x, 0, z], "stone", &[]));
            }
        }
        cells.push(([10, 1, 4], "lever", &[("face", "floor"), ("facing", "east"), ("powered", "true")]));
        cells.push(([11, 1, 4], "redstone_wire", &[]));
        cells.push(([12, 1, 4], "redstone_wire", &[]));
        cells.push(([13, 1, 4], "sticky_piston", &[("facing", "east"), ("extended", "false")]));
        cells.push(([14, 1, 4], "slime_block", &[]));
        let m = Model::new(&bp(&cells));
        let g = graph(&m);
        let cw: Vec<f64> = (0..m.cells.len() as u32).map(|i| super::super::difficulty::cell_secs(&m, i)).collect();
        let d = deep(&m, &g, &cw, 2);
        let a = |c: [i32; 3]| d.area[m.at(c).unwrap_or(0) as usize];
        let mach = [[10, 1, 4], [11, 1, 4], [12, 1, 4], [13, 1, 4], [14, 1, 4]];
        let cl = |c: [i32; 3]| d.cluster[m.at(c).unwrap_or(0) as usize];
        eprintln!("clusters {} machine {:?} areas {:?} deep {}/{}", d.clusters, mach.map(cl), mach.map(a), d.cut_deep, d.deep_edges);
        assert!(mach.iter().all(|c| a(*c) == a(mach[0])), "machine cut");
        assert!(d.deep_edges > 0 && d.cut_deep == 0, "cut_deep {}", d.cut_deep);
        let (lo, hi) = (d.weight.iter().cloned().fold(f64::MAX, f64::min), d.weight.iter().cloned().fold(0.0, f64::max));
        assert!((hi - lo) / (hi + lo) * 2.0 < 0.10, "weights {:?}", d.weight);
        // columns: every column the blueprint has is owned by the area of its cells' majority
        assert_eq!(d.split.at(0, 0), a([0, 0, 0]));
        assert_eq!(d.split.at(23, 7), a([23, 0, 7]));
    }

    /// Balance is on difficulty, not cell count: a row of chests full of items (FILL each) on one side gets a smaller area.
    #[test]
    fn order_plan2_deep_balances_difficulty() {
        let mut cells: Vec<([i32; 3], &str, &[(&str, &str)])> = Vec::new();
        for x in 0..40 {
            for z in 0..4 {
                cells.push(([x, 0, z], "stone", &[]));
            }
        }
        let m = Model::new(&bp(&cells));
        let g = graph(&m);
        // cells with x < 10 cost 5x
        let cw: Vec<f64> = m.cells.iter().map(|c| if c[0] < 10 { 3.75 } else { 0.75 }).collect();
        let d = deep(&m, &g, &cw, 2);
        let n0 = d.area.iter().filter(|&&a| a == d.area[m.at([0, 0, 0]).unwrap_or(0) as usize]).count();
        assert!(n0 < m.cells.len() / 2, "the heavy side has {n0} of {} cells", m.cells.len());
        let (lo, hi) = (d.weight[0].min(d.weight[1]), d.weight[0].max(d.weight[1]));
        assert!(hi / lo < 1.1, "weights {:?}", d.weight);
    }
}
