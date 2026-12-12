//! Areas by dependency depth (the owner's design of 2026-12-12 evening; it replaces the straight-line equal split `areas::equal`).
//!
//! 1. Depth: every hard edge of the step graph gets a depth (`depth`): 3 = deep (a machine's parts and sources, pushed blocks,
//!    observers and what they watch, a rail group's chain, a basin's walls and its water, a waterlogged block), 2 = medium (an attached
//!    block and what it hangs on, a container and its contents), 1 = shallow (support, click, temporaries).
//! 2. Contract: areas are made of whole columns (x, z): a bot works from the ground and from its own blocks, never from another area's,
//!    so an area must be a region (cell-level clusters interleaved and left a quarter of the steps without a legal stance). The columns
//!    joined by deep edges, then medium ones, are united (Kruskal order: deeper first, edges between two circuit blocks first, short
//!    before long, so clusters grow as compact blobs) while the cluster's difficulty stays under `CAP_SHARE` of one area's: a machine
//!    is one cluster unless it is larger than that (a storage hall's machines all touch); `Deep::cut_deep` counts the deep edges cut.
//! 3. Partition: the clusters (weight = their cells' difficulty, place = their weighted mean column) are cut into N by recursive
//!    bisection on x or z, each plane the one, among those within `SLACK` of one area's difficulty of the balanced share, that crosses
//!    the least edge weight (deep 8, medium 3, shallow 1, 0.25 per face-adjacent cell pair: cuts are short, areas compact). Then
//!    `connect` (a piece of an area cut off from its largest piece joins the neighbour it shares most with) and `balance` (diffusion:
//!    a boundary cluster moves to its lightest neighbouring area when that narrows the pair's difference) alternate.
//!    `deep_from` with the last round's areas skips the bisection: `make2` refines its areas on measured costs.
//! 4. Columns: `Split::from_cells`, the area holding most of a column's cells owns it (where the area may raise a pillar).
//! 5. `reclick`: a cell clicked on another area's block takes, where it can, an own-area face that stands earlier (a seam removed).

use super::areas::Split;
use super::edges::{add, click_mask, why, Graph, Model, Step, FACES};
use super::static_order::{Click, Order};
use std::collections::HashMap;

/// A cluster's difficulty is kept under this share of one area's.
pub const CAP_SHARE: f64 = 0.15;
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

/// Split the model's cells into `n` areas by dependency depth, balanced on `cw` (per cell, seconds). Areas are made of whole columns
/// (x, z): a bot works its area from the ground and from its own blocks, never from another area's, so an area must be a region.
pub fn deep(m: &Model, g: &Graph, cw: &[f64], n: usize) -> Deep {
    deep_from(m, g, cw, n, None)
}

/// As `deep`, but when `prev` (an area per cell) is given the clusters start in the area most of their weight had there and only the
/// boundary moves of `balance` change them: a later round of `make2` refines the last one on measured costs instead of starting over.
pub fn deep_from(m: &Model, g: &Graph, cw: &[f64], n: usize, prev: Option<&[u16]>) -> Deep {
    let n = n.max(1);
    let nc = m.cells.len();
    let nn = g.nodes.len();
    let total: f64 = cw.iter().sum();
    let cap = (total / n as f64 * CAP_SHARE).max(1.0);
    // columns
    let mut colid: HashMap<(i32, i32), u32> = HashMap::new();
    let mut col = vec![0u32; nc];
    let mut cols: Vec<(i32, i32)> = Vec::new();
    for (i, c) in m.cells.iter().enumerate() {
        let k = *colid.entry((c[0], c[2])).or_insert_with(|| {
            cols.push((c[0], c[2]));
            (cols.len() - 1) as u32
        });
        col[i] = k;
    }
    let ncol = cols.len();
    let mut uf = Uf {
        p: (0..ncol as u32).collect(),
        w: vec![0.0; ncol],
    };
    for i in 0..nc {
        uf.w[col[i] as usize] += cw[i];
    }
    // cell of every node (gates: the first cell among their predecessors)
    let mut cell_of_node: Vec<u32> = vec![u32::MAX; nn];
    for (k, c) in cell_of_node.iter_mut().enumerate() {
        if let Some(i) = g.cell_of(k as u32) {
            *c = i;
        }
    }
    for (k, s) in g.nodes.iter().enumerate() {
        if *s == Step::Gate {
            if let Some(&(a, _)) = g.preds[k]
                .iter()
                .find(|(a, _)| cell_of_node[*a as usize] != u32::MAX)
            {
                cell_of_node[k] = cell_of_node[a as usize];
            }
        }
    }
    // cell edges with their depth
    let mut cedges: Vec<(u32, u32, u8)> = Vec::new();
    for &(a, b, d) in &node_edges(g) {
        let (ca, cb) = (cell_of_node[a as usize], cell_of_node[b as usize]);
        if ca != u32::MAX && cb != u32::MAX && ca != cb {
            cedges.push((ca, cb, d));
        }
    }
    // Kruskal order: deep before medium; then edges between two circuit blocks (a machine's own parts join before the floor around
    // it fills the cluster up to the cap); then short before long (clusters grow as compact blobs, not stars that interleave)
    let circ: Vec<bool> = (0..nc as u32)
        .map(|i| super::difficulty::circuit(m.name(i)))
        .collect();
    let mut order: Vec<(u8, u8, i32, u32, u32)> = cedges
        .iter()
        .filter(|e| e.2 >= 2 && col[e.0 as usize] != col[e.1 as usize])
        .map(|&(a, b, d)| {
            let (pa, pb) = (m.cells[a as usize], m.cells[b as usize]);
            let dist = (pa[0] - pb[0]).abs().max((pa[2] - pb[2]).abs());
            (
                3 - d,
                2 - circ[a as usize] as u8 - circ[b as usize] as u8,
                dist,
                col[a as usize],
                col[b as usize],
            )
        })
        .collect();
    order.sort_unstable();
    order.dedup();
    for &(_, _, _, a, b) in &order {
        let (ra, rb) = (uf.find(a), uf.find(b));
        if ra == rb || uf.w[ra as usize] + uf.w[rb as usize] > cap {
            continue;
        }
        let (big, small) = if uf.w[ra as usize] >= uf.w[rb as usize] {
            (ra, rb)
        } else {
            (rb, ra)
        };
        uf.p[small as usize] = big;
        uf.w[big as usize] += uf.w[small as usize];
    }
    // clusters of columns
    let mut cid: HashMap<u32, u32> = HashMap::new();
    let mut ccl = vec![0u32; ncol];
    for (k, c) in ccl.iter_mut().enumerate() {
        let r = uf.find(k as u32);
        let id = cid.len() as u32;
        *c = *cid.entry(r).or_insert(id);
    }
    let ncl = cid.len();
    let cluster: Vec<u32> = col.iter().map(|&k| ccl[k as usize]).collect();
    let mut cw_cl = vec![0.0f64; ncl];
    let mut cx = vec![(0.0f64, 0.0f64, 0.0f64); ncl];
    for i in 0..nc {
        let k = cluster[i] as usize;
        let w = cw[i].max(1e-6);
        cw_cl[k] += cw[i];
        cx[k].0 += m.cells[i][0] as f64 * w;
        cx[k].1 += m.cells[i][2] as f64 * w;
        cx[k].2 += w;
    }
    let pos: Vec<[f64; 2]> = cx
        .iter()
        .map(|&(x, z, w)| [x / w.max(1e-9), z / w.max(1e-9)])
        .collect();
    // cluster graph: hard edges by depth, face-adjacent cell pairs, and side-adjacent columns (so a cluster graph is connected where
    // the ground connects it)
    let mut cg: HashMap<(u32, u32), f64> = HashMap::new();
    let mut deep_cell_edges = Vec::new();
    for &(a, b, d) in &cedges {
        if d == 3 {
            deep_cell_edges.push((a, b));
        }
        let (ka, kb) = (cluster[a as usize], cluster[b as usize]);
        if ka != kb {
            *cg.entry((ka.min(kb), ka.max(kb))).or_default() += W_DEPTH[d as usize];
        }
    }
    for (i, c) in m.cells.iter().enumerate() {
        for d in [[1, 0, 0], [0, 0, 1]] {
            if let Some(j) = m.at([c[0] + d[0], c[1] + d[1], c[2] + d[2]]) {
                let (ka, kb) = (cluster[i], cluster[j as usize]);
                if ka != kb {
                    *cg.entry((ka.min(kb), ka.max(kb))).or_default() += W_ADJ;
                }
            }
        }
    }
    for (k, &(x, z)) in cols.iter().enumerate() {
        for (dx, dz) in [(1, 0), (0, 1)] {
            if let Some(&j) = colid.get(&(x + dx, z + dz)) {
                let (ka, kb) = (ccl[k], ccl[j as usize]);
                if ka != kb {
                    *cg.entry((ka.min(kb), ka.max(kb))).or_default() += 1e-3;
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
    let mut part = vec![0u16; ncl];
    let mut next = 0u16;
    let mean = total / n as f64;
    match prev {
        Some(pv) if pv.len() == nc => {
            let mut votes: HashMap<(u32, u16), f64> = HashMap::new();
            for i in 0..nc {
                *votes.entry((cluster[i], pv[i])).or_default() += cw[i].max(1e-6);
            }
            let mut bestv = vec![(-1.0f64, 0u16); ncl];
            let mut vv: Vec<_> = votes.into_iter().collect();
            vv.sort_by_key(|x| x.0);
            for ((k, a), w) in vv {
                if w > bestv[k as usize].0 {
                    bestv[k as usize] = (w, a.min(n as u16 - 1));
                }
            }
            for (k, p) in part.iter_mut().enumerate() {
                *p = bestv[k].1;
            }
        }
        _ => bisect(
            &pos,
            &cw_cl,
            &adj,
            (0..ncl as u32).collect(),
            n,
            mean,
            &mut part,
            &mut next,
        ),
    }
    let dbg = std::env::var_os("PLAN2_DEBUG").is_some();
    let spread_of = |part: &[u16]| {
        let mut aw = vec![0.0f64; n];
        for (c, &p) in part.iter().enumerate() {
            aw[p as usize] += cw_cl[c];
        }
        let lo = aw.iter().cloned().fold(f64::MAX, f64::min);
        let hi = aw.iter().cloned().fold(0.0, f64::max);
        (hi - lo) / mean
    };
    if dbg {
        let big = cw_cl.iter().cloned().fold(0.0, f64::max);
        eprintln!(
            "plan2 deep: {ncl} clusters (largest {:.2} of an area), bisect spread {:.3}",
            big / mean,
            spread_of(&part)
        );
    }
    for _ in 0..4 {
        connect(&cw_cl, &adj, &mut part, n);
        balance(&cw_cl, &adj, &mut part, n, mean);
    }
    if dbg {
        eprintln!("plan2 deep: balanced spread {:.3}", spread_of(&part));
    }
    let area: Vec<u16> = cluster.iter().map(|&k| part[k as usize]).collect();
    let mut weight = vec![0.0; n];
    for i in 0..nc {
        weight[area[i] as usize] += cw[i];
    }
    let deep_edges = deep_cell_edges.len();
    let cut_deep = deep_cell_edges
        .iter()
        .filter(|(a, b)| area[*a as usize] != area[*b as usize])
        .count();
    let split = Split::from_cells(m, &area);
    Deep {
        area,
        split,
        cluster,
        clusters: ncl,
        cut_deep,
        deep_edges,
        weight,
    }
}

/// Every area one connected region: a piece of an area cut off from its largest piece (connected through the cluster graph) goes to
/// the neighbouring area it shares the most edge weight with. True when something moved.
fn connect(w: &[f64], adj: &[Vec<(u32, f64)>], part: &mut [u16], n: usize) -> bool {
    let ncl = part.len();
    let mut comp = vec![u32::MAX; ncl];
    let mut comps: Vec<(u16, f64, Vec<u32>)> = Vec::new();
    for s in 0..ncl {
        if comp[s] != u32::MAX {
            continue;
        }
        let id = comps.len() as u32;
        let mut st = vec![s as u32];
        comp[s] = id;
        let mut members = Vec::new();
        let mut cw = 0.0;
        while let Some(c) = st.pop() {
            members.push(c);
            cw += w[c as usize];
            for &(d, _) in &adj[c as usize] {
                if comp[d as usize] == u32::MAX && part[d as usize] == part[s] {
                    comp[d as usize] = id;
                    st.push(d);
                }
            }
        }
        comps.push((part[s], cw, members));
    }
    let mut largest = vec![u32::MAX; n];
    for (k, c) in comps.iter().enumerate() {
        let a = c.0 as usize;
        if largest[a] == u32::MAX || c.1 > comps[largest[a] as usize].1 {
            largest[a] = k as u32;
        }
    }
    let mut moved = false;
    for (k, c) in comps.iter().enumerate() {
        if largest[c.0 as usize] == k as u32 {
            continue;
        }
        let mut to: HashMap<u16, f64> = HashMap::new();
        for &m in &c.2 {
            for &(d, ew) in &adj[m as usize] {
                let pd = part[d as usize];
                if pd != c.0 {
                    *to.entry(pd).or_default() += ew;
                }
            }
        }
        if let Some((&b, _)) = to
            .iter()
            .max_by(|x, y| x.1.total_cmp(y.1).then(y.0.cmp(x.0)))
        {
            for &m in &c.2 {
                part[m as usize] = b;
            }
            moved = true;
        }
    }
    moved
}

/// Seams the order made by choice: a cell clicked on a block of another area (the click is an OR over the allowed faces) gets, where
/// one exists, a face toward a block of its own area that stands earlier in the order (or the ground); its click edge moves with it.
/// Returns the number of cells re-clicked.
pub fn reclick(m: &Model, g: &mut Graph, o: &mut Order, area: &[u16]) -> usize {
    let mut rank = vec![u32::MAX; g.nodes.len()];
    for (k, &s) in o.seq.iter().enumerate() {
        rank[s as usize] = k as u32;
    }
    let mut n_re = 0;
    for i in 0..m.cells.len() as u32 {
        let n = g.place[i as usize];
        let Some(Click::Face(f)) = o.click.get(n as usize).copied() else {
            continue;
        };
        let c = m.cells[i as usize];
        let Some(j) = m.at(add(c, FACES[f as usize])) else {
            continue;
        };
        if area[j as usize] == area[i as usize] {
            continue;
        }
        let pj = g.place[j as usize];
        let Some(e) = g.preds[n as usize]
            .iter()
            .position(|&(a, w)| a == pj && w == why::CLICK)
        else {
            continue;
        };
        let mask = click_mask(m, i);
        let mut pick: Option<(u8, Option<u32>)> = None;
        for f2 in 0..6u8 {
            if mask & (1 << f2) == 0 || f2 == f {
                continue;
            }
            let k = add(c, FACES[f2 as usize]);
            match m.at(k) {
                Some(j2) => {
                    if area[j2 as usize] == area[i as usize]
                        && m.clickable(j2)
                        && rank[g.place[j2 as usize] as usize] < rank[n as usize]
                        && !g.head_gate.contains_key(&k)
                    {
                        pick = Some((f2, Some(j2)));
                        break;
                    }
                }
                None if f2 == 0 && c[1] == 0 => {
                    pick = Some((0, None));
                    break;
                }
                None => {}
            }
        }
        let Some((f2, j2)) = pick else { continue };
        g.preds[n as usize].remove(e);
        if let Some(j2) = j2 {
            g.edge(g.place[j2 as usize], n, why::CLICK);
        }
        o.click[n as usize] = Click::Face(f2);
        n_re += 1;
    }
    n_re
}

/// The cross-area edges of a planned round by kind and origin (PLAN2_DEBUG): per edge `why` name and depth, with three origins
/// told apart: a click on another area's block although an own-area face is allowed (`click own-face`), a click with no own-area
/// face (`click forced`), and an edge from a temporary of another area (`temp`). `area_of[node]` = the node's area (u16::MAX: none).
pub fn seam_table(m: &Model, g: &Graph, area_of: &[u16]) -> Vec<(String, usize)> {
    let mut by: HashMap<String, usize> = HashMap::new();
    for (b, ps) in g.preds.iter().enumerate() {
        let ab = area_of.get(b).copied().unwrap_or(u16::MAX);
        if ab == u16::MAX {
            continue;
        }
        for &(a, w) in ps {
            let aa = area_of.get(a as usize).copied().unwrap_or(u16::MAX);
            if aa == u16::MAX || aa == ab {
                continue;
            }
            let name = why::NAMES.get(w as usize).copied().unwrap_or("?");
            let key = if matches!(g.nodes[a as usize], Step::Temp(..) | Step::Untemp(..)) {
                format!("temp ({name})")
            } else if w == why::CLICK {
                let own = g.cell_of(b as u32).is_some_and(|i| {
                    let c = m.cells[i as usize];
                    let mask = click_mask(m, i);
                    (0..6u8).any(|f| {
                        mask & (1 << f) != 0
                            && (if let Some(j) = m.at(add(c, FACES[f as usize])) {
                                m.clickable(j)
                                    && area_of.get(g.place[j as usize] as usize).copied()
                                        == Some(ab)
                            } else {
                                f == 0 && c[1] == 0
                            })
                    })
                });
                if own {
                    "click own-face".to_string()
                } else {
                    "click forced".to_string()
                }
            } else {
                format!("{name} d{}", depth(w))
            };
            *by.entry(key).or_default() += 1;
        }
    }
    let mut v: Vec<(String, usize)> = by.into_iter().collect();
    v.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
    v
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
        s.sort_by(|a, b| {
            pos[*a as usize][ax]
                .total_cmp(&pos[*b as usize][ax])
                .then(a.cmp(b))
        });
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
            within
                .into_iter()
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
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
    // diffusion: a boundary cluster moves to the lightest neighbouring area when that narrows the pair's difference (its weight is
    // under the difference); clusters most bound to the other side first. Passes until nothing moves.
    let mut idx: Vec<usize> = (0..part.len()).collect();
    for _ in 0..60 {
        // per cluster: (its edge weight to other areas - inside)
        let key: Vec<f64> = (0..part.len())
            .map(|c| {
                adj[c]
                    .iter()
                    .map(|&(d, ew)| if part[d as usize] == part[c] { -ew } else { ew })
                    .sum()
            })
            .collect();
        idx.sort_by(|x, y| key[*y].total_cmp(&key[*x]));
        let mut moved = 0;
        for &c in &idx {
            let a = part[c] as usize;
            if w[c] <= 0.0 || aw[a] <= mean * 0.98 {
                continue;
            }
            let mut to: Option<usize> = None;
            for &(d, _) in &adj[c] {
                let b = part[d as usize] as usize;
                if b != a && aw[a] - aw[b] > w[c] + 0.01 * mean && to.is_none_or(|t| aw[b] < aw[t])
                {
                    to = Some(b);
                }
            }
            if let Some(b) = to {
                part[c] = b as u16;
                aw[a] -= w[c];
                aw[b] += w[c];
                moved += 1;
            }
        }
        let hi = aw.iter().cloned().fold(0.0, f64::max);
        let lo = aw.iter().cloned().fold(f64::MAX, f64::min);
        if moved == 0 || hi - lo <= 0.02 * mean {
            return;
        }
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
        cells.push((
            [10, 1, 4],
            "lever",
            &[("face", "floor"), ("facing", "east"), ("powered", "true")],
        ));
        cells.push(([11, 1, 4], "redstone_wire", &[]));
        cells.push(([12, 1, 4], "redstone_wire", &[]));
        cells.push((
            [13, 1, 4],
            "sticky_piston",
            &[("facing", "east"), ("extended", "false")],
        ));
        cells.push(([14, 1, 4], "slime_block", &[]));
        let m = Model::new(&bp(&cells));
        let g = graph(&m);
        let cw: Vec<f64> = (0..m.cells.len() as u32)
            .map(|i| super::super::difficulty::cell_secs(&m, i))
            .collect();
        let d = deep(&m, &g, &cw, 2);
        let a = |c: [i32; 3]| d.area[m.at(c).unwrap_or(0) as usize];
        let mach = [[10, 1, 4], [11, 1, 4], [12, 1, 4], [13, 1, 4], [14, 1, 4]];
        let cl = |c: [i32; 3]| d.cluster[m.at(c).unwrap_or(0) as usize];
        eprintln!(
            "clusters {} machine {:?} areas {:?} deep {}/{}",
            d.clusters,
            mach.map(cl),
            mach.map(a),
            d.cut_deep,
            d.deep_edges
        );
        assert!(mach.iter().all(|c| a(*c) == a(mach[0])), "machine cut");
        assert!(
            d.deep_edges > 0 && d.cut_deep == 0,
            "cut_deep {}",
            d.cut_deep
        );
        let (lo, hi) = (
            d.weight.iter().cloned().fold(f64::MAX, f64::min),
            d.weight.iter().cloned().fold(0.0, f64::max),
        );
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
        let cw: Vec<f64> = m
            .cells
            .iter()
            .map(|c| if c[0] < 10 { 3.75 } else { 0.75 })
            .collect();
        let d = deep(&m, &g, &cw, 2);
        let n0 = d
            .area
            .iter()
            .filter(|&&a| a == d.area[m.at([0, 0, 0]).unwrap_or(0) as usize])
            .count();
        assert!(
            n0 < m.cells.len() / 2,
            "the heavy side has {n0} of {} cells",
            m.cells.len()
        );
        let (lo, hi) = (d.weight[0].min(d.weight[1]), d.weight[0].max(d.weight[1]));
        assert!(hi / lo < 1.1, "weights {:?}", d.weight);
    }
}
