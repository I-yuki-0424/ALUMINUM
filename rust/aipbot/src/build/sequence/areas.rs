//! The split into areas (unit U2b): a k-d cut of the footprint (x, z) into `n` areas balanced by cell count, each cut at the plane that
//! the fewest hard edges cross within `SLACK` of the balanced position (the logic of job/tour.rs `tour_cut`, with the coupling term; that
//! file is not touched). Each area gets its cells' queue (the global order restricted to it) and the seam dependencies: per step, for
//! every other area, the last queue index there it must wait for (edges through gate nodes are followed to the real steps behind them).
//! A strict pop of each queue honouring those is a linear extension of the whole graph, so no interleaving of areas can deadlock.

use super::edges::{Graph, Model, Step};
use super::static_order::Order;

/// How far a cut may move off the balanced position (a share of the region's cells) to cross fewer edges.
pub const SLACK: f64 = 0.12;

/// Area per cell (0..n).
pub fn cut(m: &Model, g: &Graph, n: usize) -> Vec<u16> {
    let nc = m.cells.len();
    let mut area = vec![0u16; nc];
    // cell-to-cell edges (gates and temporaries are not geometry)
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    for (b, ps) in g.preds.iter().enumerate() {
        let Some(bc) = (match g.nodes[b] {
            Step::Place(i) | Step::Bucket(i) => Some(i),
            _ => None,
        }) else {
            continue;
        };
        for (a, _) in ps {
            if let Step::Place(i) | Step::Bucket(i) = g.nodes[*a as usize] {
                if i != bc {
                    pairs.push((i, bc));
                }
            }
        }
    }
    let all: Vec<u32> = (0..nc as u32).collect();
    let mut next = 0u16;
    split(m, &pairs, all, n.max(1), &mut area, &mut next);
    area
}

fn split(
    m: &Model,
    pairs: &[(u32, u32)],
    cells: Vec<u32>,
    n: usize,
    area: &mut [u16],
    next: &mut u16,
) {
    if n <= 1 || cells.len() < 2 {
        for &c in &cells {
            area[c as usize] = *next;
        }
        *next += 1;
        return;
    }
    let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
    for &c in &cells {
        let p = m.cells[c as usize];
        for (k, a) in [0usize, 2].iter().enumerate() {
            lo[k] = lo[k].min(p[*a]);
            hi[k] = hi[k].max(p[*a]);
        }
    }
    let ax = if hi[0] - lo[0] >= hi[1] - lo[1] { 0 } else { 2 };
    let k = if ax == 0 { 0 } else { 1 };
    let width = (hi[k] - lo[k] + 1) as usize;
    let mut count = vec![0usize; width + 1];
    for &c in &cells {
        count[(m.cells[c as usize][ax] - lo[k]) as usize] += 1;
    }
    // crossings of the plane between v-1 and v: edges with one end < v and the other >= v, inside this region
    let mut inside = vec![false; m.cells.len()];
    for &c in &cells {
        inside[c as usize] = true;
    }
    let mut diff = vec![0i64; width + 2];
    for &(a, b) in pairs {
        if !inside[a as usize] || !inside[b as usize] {
            continue;
        }
        let (va, vb) = (
            m.cells[a as usize][ax] - lo[k],
            m.cells[b as usize][ax] - lo[k],
        );
        let (s, e) = (va.min(vb) as usize, va.max(vb) as usize);
        if s != e {
            diff[s + 1] += 1;
            diff[e + 1] -= 1;
        }
    }
    let n1 = n / 2;
    let frac = n1 as f64 / n as f64;
    let total = cells.len() as f64;
    let mut best: Option<(i64, f64, usize)> = None;
    let (mut left, mut cross) = (0usize, 0i64);
    for v in 1..width {
        left += count[v - 1];
        cross += diff[v];
        let share = left as f64 / total;
        let off = (share - frac).abs();
        if off > SLACK || left < n1 || cells.len() - left < n - n1 {
            continue;
        }
        if best.is_none_or(|b| cross < b.0 || (cross == b.0 && off < b.1)) {
            best = Some((cross, off, v));
        }
    }
    let v = match best {
        Some(b) => b.2,
        // no plane within the slack (one coordinate holds most cells): the balanced one
        None => {
            let mut acc = 0;
            let mut v = 1;
            for (i, c) in count.iter().enumerate() {
                acc += c;
                if acc as f64 >= frac * total {
                    v = i + 1;
                    break;
                }
            }
            v.min(width.max(2) - 1)
        }
    };
    let (a, b): (Vec<u32>, Vec<u32>) = cells
        .into_iter()
        .partition(|&c| ((m.cells[c as usize][ax] - lo[k]) as usize) < v);
    split(m, pairs, a, n1, area, next);
    split(m, pairs, b, n - n1, area, next);
}

/// The per-area queues and the seams.
#[derive(Clone)]
pub struct Areas {
    pub n: usize,
    /// per area: its steps (graph nodes) in order
    pub queues: Vec<Vec<u32>>,
    /// per node: (its area, its index in that queue), u16::MAX for gates
    pub pos: Vec<(u16, u32)>,
    /// per node: the other areas' queue indexes it waits for, (area, index) sorted
    pub deps: Vec<Vec<(u16, u32)>>,
    /// steps with at least one cross-area dependency
    pub seam: usize,
    /// the longest chain of cross-area waits
    pub chain: usize,
}

fn merge(into: &mut Vec<(u16, u32)>, from: &[(u16, u32)]) {
    for &(a, i) in from {
        match into.iter_mut().find(|x| x.0 == a) {
            Some(x) => x.1 = x.1.max(i),
            None => into.push((a, i)),
        }
    }
}

pub fn queues(g: &Graph, o: &Order, area: &[u16], n: usize) -> Areas {
    let nn = g.nodes.len();
    let mut q: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut pos = vec![(u16::MAX, 0u32); nn];
    for &s in &o.seq {
        if g.nodes[s as usize] == Step::Gate {
            continue;
        }
        if let Some(c) = g.cell_of(s) {
            let a = area[c as usize];
            pos[s as usize] = (a, q[a as usize].len() as u32);
            q[a as usize].push(s);
        }
    }
    seams(g, o, q, pos)
}

/// The seams of given queues: `pos` holds per node its (area, index in the area's queue), u16::MAX for gates (and steps in no queue).
/// The queues may be any per-area order whose every step comes after its own area's predecessors (`stance::sequence` reorders them).
pub fn seams(g: &Graph, o: &Order, q: Vec<Vec<u32>>, pos: Vec<(u16, u32)>) -> Areas {
    let nn = g.nodes.len();
    let n = q.len();
    // what a node stands for when another waits on it: a real step itself, a gate the union of its predecessors' (in order: preds first)
    let mut reach: Vec<Vec<(u16, u32)>> = vec![Vec::new(); nn];
    let mut deps: Vec<Vec<(u16, u32)>> = vec![Vec::new(); nn];
    let mut hops = vec![0usize; nn];
    let (mut seam, mut chain) = (0, 0);
    // global rank: a predecessor that comes later is a cycle the planner broke (static_order::Order::cycles): no wait on it
    let mut rank = vec![usize::MAX; nn];
    for (k, &s) in o.seq.iter().enumerate() {
        rank[s as usize] = k;
    }
    for &s in &o.seq {
        let mut d: Vec<(u16, u32)> = Vec::new();
        let mut h = 0;
        for (p, _) in &g.preds[s as usize] {
            let p = *p as usize;
            if rank[p] > rank[s as usize] {
                continue;
            }
            if pos[p].0 == u16::MAX {
                merge(&mut d, &reach[p]);
            } else {
                merge(&mut d, &[pos[p]]);
            }
            h = h.max(hops[p] + usize::from(pos[p].0 != pos[s as usize].0 && pos[p].0 != u16::MAX));
        }
        hops[s as usize] = h;
        if pos[s as usize].0 == u16::MAX {
            reach[s as usize] = d;
            continue;
        }
        let me = pos[s as usize].0;
        d.retain(|x| x.0 != me);
        d.sort();
        if !d.is_empty() {
            seam += 1;
            chain = chain.max(h);
        }
        deps[s as usize] = d;
    }
    Areas {
        n,
        queues: q,
        pos,
        deps,
        seam,
        chain,
    }
}

/// The equal split (owner's pipeline, 2026-12-12): `n` areas cut by straight lines in x and z, each holding the same number of the
/// blueprint's cells (cells present, not the box) as near as whole columns allow. Recursive bisection: at each region every plane on
/// both axes and every share of the region's areas (k : n - k, strips included) is tried; the cut whose two sides come closest to the
/// global mean per area wins (ties: k nearest n / 2, then the longer axis). A column (x, z) belongs to exactly one area (`Split::at`).
#[derive(Clone, Debug, Default)]
pub struct Split {
    /// Leaf(area) or Cut(axis 0 = x / 2 = z, v: cells with coordinate < v go left, left, right)
    nodes: Vec<SNode>,
    /// or a column map (`from_cells`): (x0, z0, width, depth, owner per column)
    cols: Option<(i32, i32, i32, i32, Vec<u16>)>,
}

#[derive(Clone, Copy, Debug)]
enum SNode {
    Leaf(u16),
    Cut(usize, i32, usize, usize),
}

impl Split {
    /// The area of column (x, z); any column, inside the blueprint or not.
    pub fn at(&self, x: i32, z: i32) -> u16 {
        if let Some((x0, z0, w, d, own)) = &self.cols {
            let (i, j) = ((x - x0).clamp(0, w - 1), (z - z0).clamp(0, d - 1));
            return own[(i * d + j) as usize];
        }
        let mut k = 0;
        loop {
            match self.nodes.get(k) {
                Some(SNode::Leaf(a)) => return *a,
                Some(SNode::Cut(ax, v, l, r)) => k = if [x, 0, z][*ax] < *v { *l } else { *r },
                None => return 0,
            }
        }
    }
}

impl Split {
    /// The column map of any per-cell areas: a column belongs to the area holding most of its cells (ties: the lower area), a column
    /// the blueprint does not use (within `COL_MARGIN` of the box) to the nearest used one (breadth first, 4-neighbours); beyond the
    /// margin the edge column's owner.
    pub fn from_cells(m: &Model, area: &[u16]) -> Split {
        if m.cells.is_empty() {
            return Split::default();
        }
        let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for c in &m.cells {
            x0 = x0.min(c[0]);
            z0 = z0.min(c[2]);
            x1 = x1.max(c[0]);
            z1 = z1.max(c[2]);
        }
        let (x0, z0) = (x0 - COL_MARGIN, z0 - COL_MARGIN);
        let (w, d) = (x1 + COL_MARGIN + 1 - x0, z1 + COL_MARGIN + 1 - z0);
        let mut votes: std::collections::HashMap<(usize, u16), u32> =
            std::collections::HashMap::new();
        for (i, c) in m.cells.iter().enumerate() {
            let k = ((c[0] - x0) * d + (c[2] - z0)) as usize;
            *votes.entry((k, area[i])).or_default() += 1;
        }
        let mut own = vec![u16::MAX; (w * d) as usize];
        let mut cnt = vec![0u32; (w * d) as usize];
        let mut v: Vec<_> = votes.into_iter().collect();
        v.sort();
        for ((k, a), n) in v {
            if n > cnt[k] {
                cnt[k] = n;
                own[k] = a;
            }
        }
        let mut q: std::collections::VecDeque<usize> =
            (0..own.len()).filter(|&k| own[k] != u16::MAX).collect();
        while let Some(k) = q.pop_front() {
            let (i, j) = (k as i32 / d, k as i32 % d);
            for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (i + di, j + dj);
                if a >= 0 && b >= 0 && a < w && b < d {
                    let n = (a * d + b) as usize;
                    if own[n] == u16::MAX {
                        own[n] = own[k];
                        q.push_back(n);
                    }
                }
            }
        }
        Split {
            nodes: Vec::new(),
            cols: Some((x0, z0, w, d, own)),
        }
    }
}

/// How far around the box `Split::from_cells` maps columns.
pub const COL_MARGIN: i32 = 12;

/// Area per cell (0..n) and the split.
pub fn equal(m: &Model, n: usize) -> (Vec<u16>, Split) {
    let n = n.max(1);
    let mut area = vec![0u16; m.cells.len()];
    let mut sp = Split::default();
    let mean = m.cells.len() as f64 / n as f64;
    let mut next = 0u16;
    let all: Vec<u32> = (0..m.cells.len() as u32).collect();
    eq_split(m, all, n, mean, &mut area, &mut sp, &mut next);
    (area, sp)
}

fn eq_split(
    m: &Model,
    cells: Vec<u32>,
    n: usize,
    mean: f64,
    area: &mut [u16],
    sp: &mut Split,
    next: &mut u16,
) -> usize {
    let me = sp.nodes.len();
    if n <= 1 || cells.len() < 2 {
        for &c in &cells {
            area[c as usize] = *next;
        }
        sp.nodes.push(SNode::Leaf(*next));
        *next += n.max(1) as u16;
        return me;
    }
    let total = cells.len();
    // (error, k off the middle, -extent, axis, plane, k)
    let mut best: Option<(f64, usize, i32, usize, i32, usize)> = None;
    for ax in [0usize, 2] {
        let lo = cells
            .iter()
            .map(|&c| m.cells[c as usize][ax])
            .min()
            .unwrap_or(0);
        let hi = cells
            .iter()
            .map(|&c| m.cells[c as usize][ax])
            .max()
            .unwrap_or(0);
        let mut count = vec![0usize; (hi - lo + 1) as usize];
        for &c in &cells {
            count[(m.cells[c as usize][ax] - lo) as usize] += 1;
        }
        let mut left = 0usize;
        for (v, cnt) in count.iter().enumerate().take(count.len() - 1) {
            left += cnt;
            let r = (left as f64) * n as f64 / total as f64;
            for k in [r.floor() as usize, r.ceil() as usize] {
                if k == 0 || k >= n {
                    continue;
                }
                let e = ((left as f64 / k as f64 - mean).abs())
                    .max(((total - left) as f64 / (n - k) as f64 - mean).abs())
                    / mean;
                let mid = k.abs_diff(n / 2).min(k.abs_diff(n.div_ceil(2)));
                let key = (e, mid, -(hi - lo), ax, lo + v as i32 + 1, k);
                let better = match best {
                    None => true,
                    Some(b) => {
                        if (key.0 - b.0).abs() > 0.002 {
                            key.0 < b.0
                        } else {
                            (key.1, key.2) < (b.1, b.2)
                        }
                    }
                };
                if better {
                    best = Some(key);
                }
            }
        }
    }
    let Some((_, _, _, ax, v, k)) = best else {
        // one column holds every cell: no straight cut separates it
        for &c in &cells {
            area[c as usize] = *next;
        }
        sp.nodes.push(SNode::Leaf(*next));
        *next += n as u16;
        return me;
    };
    sp.nodes.push(SNode::Leaf(0));
    let (a, b): (Vec<u32>, Vec<u32>) = cells
        .into_iter()
        .partition(|&c| m.cells[c as usize][ax] < v);
    let l = eq_split(m, a, k, mean, area, sp, next);
    let r = eq_split(m, b, n - k, mean, area, sp, next);
    sp.nodes[me] = SNode::Cut(ax, v, l, r);
    me
}
