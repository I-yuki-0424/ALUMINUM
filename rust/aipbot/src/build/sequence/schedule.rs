//! The crew schedule (the owner's pipeline, 2026-12-12 evening): N bots, one per area, each working its queue of the plan in order;
//! a step waits for the steps of other areas it depends on (`b:i` in the plan file). A neighbour that must postpone work because of
//! an order dependency is a planning fault, so the plan simulates it before any bot moves and reports the waits.
//!
//! `simulate`: each step takes `difficulty::step_secs` plus `difficulty::WALK` per block from the previous step's stance; a step starts
//! at the later of its bot being free and the end of every step it waits for. Exact for these durations (the queues are fixed, the
//! seams form a DAG over them). `blocked_s` of a bot = the sum of its waits; `blocked_s_worst` = the largest of those; `finish_s` = the
//! last bot's end; `busy_s` = the sum of the step and walk times (the bot's difficulty).
//!
//! `prioritise`: the mitigation. Every node gets a deadline: the time its own area wanted to start it (its start less its wait in the
//! last simulation), lowered to (deadline of a successor - own duration) over every successor, so a step another area waits for and
//! everything before it in its own area move up. A new global order is a topological sort by deadline (ties: the old rank); the areas'
//! queues are cut from it again. Any topological order of the step graph is a linear extension, so the new seams cannot deadlock.

use super::difficulty::{step_secs, WALK};
use super::edges::{Graph, Model};
use super::planfile::FStep;
use super::stance::cdist;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone, Debug, Default)]
pub struct Sched {
    /// per area, per step: start and wait (seconds)
    pub start: Vec<Vec<f64>>,
    pub wait: Vec<Vec<f64>>,
    pub busy_s: Vec<f64>,
    pub blocked_s: Vec<f64>,
    pub end_s: Vec<f64>,
    pub finish_s: f64,
    pub blocked_s_total: f64,
    pub blocked_s_worst: f64,
    /// the longest single wait, and (area, step) of it
    pub wait_max: f64,
    pub wait_at: (usize, usize),
    /// steps that never became startable (a seam cycle: a planning bug)
    pub stuck: usize,
}

impl Sched {
    pub fn blocked_share(&self) -> f64 {
        let b: f64 = self.busy_s.iter().sum();
        if b > 0.0 {
            self.blocked_s_total / b
        } else {
            0.0
        }
    }
}

/// The durations of an area's steps (step + walk from the previous stance).
pub fn durations(m: &Model, q: &[FStep]) -> Vec<f64> {
    let mut last: Option<[i32; 3]> = None;
    q.iter()
        .map(|s| {
            let f = s.stance.unwrap_or(s.c);
            let w = last.map_or(0.0, |l| cdist(l, f) * WALK);
            last = Some(f);
            w + step_secs(m, s.kind, s.c)
        })
        .collect()
}

pub fn simulate(m: &Model, areas: &[Vec<FStep>]) -> Sched {
    let dur: Vec<Vec<f64>> = areas.iter().map(|q| durations(m, q)).collect();
    simulate_d(areas, &dur)
}

pub fn simulate_d(areas: &[Vec<FStep>], dur: &[Vec<f64>]) -> Sched {
    let n = areas.len();
    let mut s = Sched {
        start: areas.iter().map(|q| vec![0.0; q.len()]).collect(),
        wait: areas.iter().map(|q| vec![0.0; q.len()]).collect(),
        busy_s: dur.iter().map(|d| d.iter().sum()).collect(),
        blocked_s: vec![0.0; n],
        end_s: vec![0.0; n],
        ..Sched::default()
    };
    let mut fin: Vec<Vec<f64>> = areas.iter().map(|q| vec![0.0; q.len()]).collect();
    let mut ptr = vec![0usize; n];
    let mut free = vec![0.0f64; n];
    loop {
        let mut moved = false;
        for a in 0..n {
            'q: while ptr[a] < areas[a].len() {
                let k = ptr[a];
                let mut t0 = free[a];
                for &(b, i) in &areas[a][k].deps {
                    let (b, i) = (b as usize, i as usize);
                    if b >= n || i >= areas[b].len() {
                        continue;
                    }
                    if ptr[b] <= i {
                        break 'q;
                    }
                    t0 = t0.max(fin[b][i]);
                }
                let w = t0 - free[a];
                s.start[a][k] = t0;
                s.wait[a][k] = w;
                s.blocked_s[a] += w;
                if w > s.wait_max {
                    s.wait_max = w;
                    s.wait_at = (a, k);
                }
                fin[a][k] = t0 + dur[a][k];
                free[a] = fin[a][k];
                ptr[a] += 1;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    s.stuck = (0..n).map(|a| areas[a].len() - ptr[a]).sum();
    s.end_s = free;
    s.finish_s = s.end_s.iter().cloned().fold(0.0, f64::max);
    s.blocked_s_total = s.blocked_s.iter().sum();
    s.blocked_s_worst = s.blocked_s.iter().cloned().fold(0.0, f64::max);
    s
}

/// A new global order by deadlines (see the module comment). `want[node]`: the time the node's area wanted to start it (f64::INFINITY
/// for gates and nodes in no queue), `dur[node]` its duration. Only the edges `seq` honours (rank of the predecessor lower) count.
pub fn prioritise(g: &Graph, seq: &[u32], want: &[f64], dur: &[f64]) -> Vec<u32> {
    let nn = g.nodes.len();
    let mut rank = vec![u32::MAX; nn];
    for (k, &s) in seq.iter().enumerate() {
        rank[s as usize] = k as u32;
    }
    let mut succ: Vec<Vec<u32>> = vec![Vec::new(); nn];
    let mut unmet = vec![0u32; nn];
    for (b, ps) in g.preds.iter().enumerate() {
        if rank[b] == u32::MAX {
            continue;
        }
        for &(a, _) in ps {
            if rank[a as usize] < rank[b] {
                succ[a as usize].push(b as u32);
                unmet[b] += 1;
            }
        }
    }
    let mut dl: Vec<f64> = want.to_vec();
    dl.resize(nn, f64::INFINITY);
    for &n in seq.iter().rev() {
        let d = dur.get(n as usize).copied().unwrap_or(0.0);
        let mut v = dl[n as usize];
        for &s in &succ[n as usize] {
            v = v.min(dl[s as usize] - d);
        }
        dl[n as usize] = v;
    }
    // keys: deadline in milliseconds (total order), then the old rank
    let key = |n: u32| -> (i64, u32) {
        let d = dl[n as usize];
        (if d.is_finite() { (d * 1000.0) as i64 } else { i64::MAX }, rank[n as usize])
    };
    let mut heap: BinaryHeap<Reverse<((i64, u32), u32)>> = BinaryHeap::new();
    for &n in seq {
        if unmet[n as usize] == 0 {
            heap.push(Reverse((key(n), n)));
        }
    }
    let mut out = Vec::with_capacity(seq.len());
    while let Some(Reverse((_, n))) = heap.pop() {
        out.push(n);
        for &s in &succ[n as usize] {
            unmet[s as usize] -= 1;
            if unmet[s as usize] == 0 {
                heap.push(Reverse((key(s), s)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(c: [i32; 3], deps: Vec<(u16, u32)>) -> FStep {
        FStep { kind: 'P', c, face: Some(0), deps, stance: Some([c[0], 0, c[2] - 2]) }
    }

    /// Area 1's first step waits for area 0's last: the schedule finds the blocking seam, its length and who waits.
    #[test]
    fn order_plan2_schedule_finds_a_blocking_seam() {
        let a0: Vec<FStep> = (0..10).map(|k| st([0, k, 0], vec![])).collect();
        let mut a1: Vec<FStep> = (0..10).map(|k| st([20, k, 0], vec![])).collect();
        a1[0].deps = vec![(0, 9)];
        let d: Vec<Vec<f64>> = vec![vec![1.0; 10], vec![1.0; 10]];
        let s = simulate_d(&[a0.clone(), a1.clone()], &d);
        assert_eq!(s.stuck, 0);
        assert!((s.blocked_s[1] - 10.0).abs() < 1e-9 && s.blocked_s[0] == 0.0, "{:?}", s.blocked_s);
        assert_eq!(s.wait_at, (1, 0));
        assert!((s.finish_s - 20.0).abs() < 1e-9);
        // the same dependency on area 0's first step costs one second
        a1[0].deps = vec![(0, 0)];
        let s = simulate_d(&[a0, a1], &d);
        assert!((s.blocked_s_total - 1.0).abs() < 1e-9, "{}", s.blocked_s_total);
    }
}
