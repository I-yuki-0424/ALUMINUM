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
    let dl = deadlines(g, seq, want, dur);
    // keys: deadline in milliseconds (total order), then the old rank
    let key = |n: u32| -> (i64, u32) {
        let d = dl[n as usize];
        (
            if d.is_finite() {
                (d * 1000.0) as i64
            } else {
                i64::MAX
            },
            rank[n as usize],
        )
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

/// The deadlines of `prioritise`: `want[node]` lowered to (deadline of a successor - own duration) over every successor `seq` honours.
pub fn deadlines(g: &Graph, seq: &[u32], want: &[f64], dur: &[f64]) -> Vec<f64> {
    let nn = g.nodes.len();
    let mut rank = vec![u32::MAX; nn];
    for (k, &s) in seq.iter().enumerate() {
        rank[s as usize] = k as u32;
    }
    let mut dl: Vec<f64> = want.to_vec();
    dl.resize(nn, f64::INFINITY);
    // in reverse rank a node's deadline is final once every successor's is
    let mut succ: Vec<Vec<u32>> = vec![Vec::new(); nn];
    for (b, ps) in g.preds.iter().enumerate() {
        if rank[b] == u32::MAX {
            continue;
        }
        for &(a, _) in ps {
            if rank[a as usize] < rank[b] {
                succ[a as usize].push(b as u32);
            }
        }
    }
    for &n in seq.iter().rev() {
        let d = dur.get(n as usize).copied().unwrap_or(0.0);
        let mut v = dl[n as usize];
        for &s in &succ[n as usize] {
            v = v.min(dl[s as usize] - d);
        }
        dl[n as usize] = v;
    }
    dl
}

/// A list schedule of the whole queues (the seam mitigation): the N bots run with the durations `dur`; a free bot takes, among the
/// steps of its area whose predecessors are all done, the one with the lowest `key` (ties: the old rank; `None` = the old rank alone,
/// i.e. its queue order skipping what still waits), and waits only when no step of its area is ready. Gates (nodes in no area)
/// complete with their last predecessor. Returns the new order (the steps by start, ties: the old rank), the finish and the
/// blocked seconds of that schedule. O((N + E) log N). Every step starts after its predecessors end, so the order is a linear
/// extension of every edge `seq` honours, and the strict simulation of the queues cut from it is at least as early.
pub fn list_sched(
    g: &Graph,
    seq: &[u32],
    area_of: &[u16],
    n: usize,
    dur: &[f64],
    key: Option<&[f64]>,
) -> (Vec<u32>, f64, f64) {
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
    let ms = |t: f64| (t * 1000.0).round() as i64;
    let kf = |x: u32| -> i64 {
        match key {
            Some(k) => {
                let v = k.get(x as usize).copied().unwrap_or(f64::INFINITY);
                if v.is_finite() {
                    ms(v)
                } else {
                    i64::MAX
                }
            }
            None => 0,
        }
    };
    let area = |x: u32| -> usize {
        let a = area_of.get(x as usize).copied().unwrap_or(u16::MAX) as usize;
        if a < n {
            a
        } else {
            usize::MAX
        }
    };
    let mut left = vec![0usize; n];
    for &s in seq {
        let a = area(s);
        if a != usize::MAX {
            left[a] += 1;
        }
    }
    let mut ready_t = vec![0.0f64; nn];
    let mut start = vec![f64::INFINITY; nn];
    // per area: ready nodes not yet released by time (by ready time), and released ones (by key, rank)
    type Pend = BinaryHeap<Reverse<(i64, i64, u32, u32)>>;
    type Avail = BinaryHeap<Reverse<(i64, u32, u32)>>;
    let mut pend: Vec<Pend> = (0..n).map(|_| BinaryHeap::new()).collect();
    let mut avail: Vec<Avail> = (0..n).map(|_| BinaryHeap::new()).collect();
    // bots: busy until, the time of their pending event (i64::MAX = parked) and its version
    let mut busy = vec![0.0f64; n];
    let mut next_ev = vec![0i64; n];
    let mut ver = vec![0u32; n];
    let mut ev: BinaryHeap<Reverse<(i64, usize, u32)>> =
        (0..n).map(|a| Reverse((0i64, a, 0u32))).collect();
    let mut finish = 0.0f64;
    // a node is done at `end`: successors learn it; gates complete at once; a node whose last predecessor ends joins its area's
    // pending heap and wakes its bot if that bot would otherwise look later
    let mut stack: Vec<(u32, f64)> = Vec::new();
    macro_rules! settle {
        ($x:expr, $end:expr) => {{
            stack.push(($x, $end));
            while let Some((v, e)) = stack.pop() {
                for i in 0..succ[v as usize].len() {
                    let s = succ[v as usize][i];
                    let su = s as usize;
                    ready_t[su] = ready_t[su].max(e);
                    unmet[su] -= 1;
                    if unmet[su] > 0 {
                        continue;
                    }
                    let b = area(s);
                    if b == usize::MAX {
                        start[su] = ready_t[su];
                        stack.push((s, ready_t[su]));
                        continue;
                    }
                    pend[b].push(Reverse((ms(ready_t[su]), kf(s), rank[su], s)));
                    let t = ms(busy[b].max(ready_t[su]));
                    if t < next_ev[b] {
                        next_ev[b] = t;
                        ver[b] += 1;
                        ev.push(Reverse((t, b, ver[b])));
                    }
                }
            }
        }};
    }
    // roots
    for &s in seq {
        if unmet[s as usize] != 0 {
            continue;
        }
        let a = area(s);
        if a == usize::MAX {
            start[s as usize] = 0.0;
            settle!(s, 0.0);
        } else {
            pend[a].push(Reverse((0, kf(s), rank[s as usize], s)));
        }
    }
    while let Some(Reverse((tm, a, v))) = ev.pop() {
        if v != ver[a] || left[a] == 0 {
            continue;
        }
        let now = (tm as f64 / 1000.0).max(busy[a]);
        let nowm = ms(now);
        while let Some(Reverse((rt, k, r, x))) = pend[a].peek().copied() {
            if rt > nowm {
                break;
            }
            pend[a].pop();
            avail[a].push(Reverse((k, r, x)));
        }
        if let Some(Reverse((_, _, x))) = avail[a].pop() {
            // never before its ready time (the heaps hold milliseconds; a gate completes at the exact time)
            let now = now.max(ready_t[x as usize]);
            start[x as usize] = now;
            let e = now + dur.get(x as usize).copied().unwrap_or(0.0);
            busy[a] = e;
            finish = finish.max(e);
            left[a] -= 1;
            ver[a] += 1;
            next_ev[a] = ms(e);
            ev.push(Reverse((ms(e), a, ver[a])));
            settle!(x, e);
        } else if let Some(Reverse((rt, _, _, _))) = pend[a].peek().copied() {
            // the next step of this area becomes ready later: the bot waits (blocked)
            busy[a] = rt as f64 / 1000.0;
            ver[a] += 1;
            next_ev[a] = rt;
            ev.push(Reverse((rt, a, ver[a])));
        } else {
            // nothing of this area is ready: parked until a step of it gets its last predecessor
            busy[a] = now;
            ver[a] += 1;
            next_ev[a] = i64::MAX;
        }
    }
    // blocked: per area the gaps between a step's start and the end of the step before it
    let mut parked_wait = 0.0f64;
    {
        let mut per: Vec<Vec<u32>> = vec![Vec::new(); n];
        for &s in seq {
            let a = area(s);
            if a != usize::MAX && start[s as usize].is_finite() {
                per[a].push(s);
            }
        }
        for q in per.iter_mut() {
            q.sort_by(|x, y| start[*x as usize].total_cmp(&start[*y as usize]));
            let mut t = 0.0f64;
            for &x in q.iter() {
                parked_wait += (start[x as usize] - t).max(0.0);
                t = start[x as usize] + dur.get(x as usize).copied().unwrap_or(0.0);
            }
        }
    }
    let mut out: Vec<u32> = seq.to_vec();
    out.sort_by(|x, y| {
        start[*x as usize]
            .total_cmp(&start[*y as usize])
            .then(rank[*x as usize].cmp(&rank[*y as usize]))
    });
    (out, finish, parked_wait)
}

/// True when `new` is a permutation of `old` that keeps every edge `old` honours (predecessor ranked lower) in order.
pub fn consistent(g: &Graph, old: &[u32], new: &[u32]) -> bool {
    if old.len() != new.len() {
        return false;
    }
    let nn = g.nodes.len();
    let (mut r0, mut r1) = (vec![u32::MAX; nn], vec![u32::MAX; nn]);
    for (k, &s) in old.iter().enumerate() {
        r0[s as usize] = k as u32;
    }
    for (k, &s) in new.iter().enumerate() {
        if r1[s as usize] != u32::MAX {
            return false;
        }
        r1[s as usize] = k as u32;
    }
    for (b, ps) in g.preds.iter().enumerate() {
        if r0[b] == u32::MAX {
            continue;
        }
        for &(a, _) in ps {
            if r0[a as usize] < r0[b] && r1[a as usize] > r1[b] {
                return false;
            }
        }
    }
    true
}

/// The `k` longest waits as text: who waits (area, index / queue length, kind, cell) for which step of which area.
pub fn top_waits(areas: &[Vec<FStep>], s: &Sched, k: usize) -> Vec<String> {
    let mut w: Vec<(f64, usize, usize)> = Vec::new();
    for (a, v) in s.wait.iter().enumerate() {
        for (i, &x) in v.iter().enumerate() {
            if x > 0.0 {
                w.push((x, a, i));
            }
        }
    }
    w.sort_by(|p, q| q.0.total_cmp(&p.0));
    w.iter()
        .take(k)
        .map(|&(x, a, i)| {
            let st = &areas[a][i];
            let d: Vec<String> = st
                .deps
                .iter()
                .map(|(b, j)| {
                    let (b, j) = (*b as usize, *j as usize);
                    let o = areas.get(b).and_then(|q| q.get(j));
                    format!(
                        "{b}:{j}/{} {:?} {:?}",
                        areas.get(b).map_or(0, Vec::len),
                        o.map(|o| o.kind),
                        o.map(|o| o.c)
                    )
                })
                .collect();
            format!(
                "wait {x:.0}s area {a} step {i}/{} {} {:?} for {}",
                areas[a].len(),
                st.kind,
                st.c,
                d.join(" ")
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(c: [i32; 3], deps: Vec<(u16, u32)>) -> FStep {
        FStep {
            kind: 'P',
            c,
            face: Some(0),
            deps,
            stance: Some([c[0], 0, c[2] - 2]),
        }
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
        assert!(
            (s.blocked_s[1] - 10.0).abs() < 1e-9 && s.blocked_s[0] == 0.0,
            "{:?}",
            s.blocked_s
        );
        assert_eq!(s.wait_at, (1, 0));
        assert!((s.finish_s - 20.0).abs() < 1e-9);
        // the same dependency on area 0's first step costs one second
        a1[0].deps = vec![(0, 0)];
        let s = simulate_d(&[a0, a1], &d);
        assert!(
            (s.blocked_s_total - 1.0).abs() < 1e-9,
            "{}",
            s.blocked_s_total
        );
    }
}
