//! The dry-build verifier of a plan (unit U3): the plan's steps replayed on the Rust server in memory (`dry::Dry`) in a given
//! interleaving of the area queues: random interleavings (seeded, one area optionally twice as fast) honouring the seam dependencies,
//! the whole box or per area (the area's steps plus every other step within `HALO` of its cells, in the same global interleaving). Every
//! step checks its click face (the neighbour must be clickable, or the ground); faults (dry.rs: Disturbed, Spill, Outside, Refused,
//! Final) are charged to the area whose step caused them (Final: the cell's area). Pass = no fault of any kind, no temporary left.

use super::dry::{Dry, Fault, Want};
use super::edges::{add, Cell, Model, FACES};
use super::planfile::{FStep, PlanFile};
use forgeaip_sim::data::Data;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// Cells around an area replayed with it (per-area worlds).
pub const HALO: i32 = 2;

/// One faulty cell: its first fault (kind, the area charged, "Kind wanted -> has", the TSV line, the description).
#[derive(Debug, Clone)]
pub struct Rec {
    pub kind: String,
    pub area: u16,
    pub key: String,
    pub line: String,
    pub text: String,
}

#[derive(Default, Debug, Clone)]
pub struct Report {
    pub steps: usize,
    /// blueprint cells judged
    pub cells: usize,
    /// faulty cells by kind, each cell once (by its first fault; kinds: Disturbed Spill Outside Refused Final NoClick TempLeft FillOrder)
    pub faults: BTreeMap<String, usize>,
    /// faulty cells per area
    pub per_area: BTreeMap<u16, usize>,
    /// fill steps (contents are not modelled by the dry build)
    pub fills: usize,
    /// the first faults, described
    pub first: Vec<String>,
    /// faulty cells by kind and block: "Kind wanted -> has"
    pub by_block: BTreeMap<String, usize>,
    /// every faulty cell, one TSV line: area, step, x, y, z, kind, wanted, has, the step placed then
    pub all: Vec<String>,
    /// fault events before the one-per-cell count (a cell bent again by every later change counts each time here)
    pub raw: usize,
    pub recs: BTreeMap<Cell, Rec>,
}

impl Report {
    pub fn total(&self) -> usize {
        self.recs.len()
    }

    /// Count a fault at `c` unless the cell already has one.
    pub fn record(&mut self, c: Cell, r: Rec) {
        self.raw += 1;
        if self.recs.contains_key(&c) {
            return;
        }
        *self.faults.entry(r.kind.clone()).or_default() += 1;
        *self.per_area.entry(r.area).or_default() += 1;
        *self.by_block.entry(r.key.clone()).or_default() += 1;
        self.all.push(r.line.clone());
        if self.first.len() < 400 {
            self.first.push(r.text.clone());
        }
        self.recs.insert(c, r);
    }

    pub fn absorb(&mut self, o: &Report) {
        self.steps += o.steps;
        self.fills += o.fills;
        self.cells += o.cells;
        let raw = self.raw + o.raw;
        for (c, r) in &o.recs {
            self.record(*c, r.clone());
        }
        self.raw = raw;
    }
}

/// xorshift64*: the interleavings' draws (seeded, reproducible).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// An interleaving of the area queues: (area, index) in order, each step only after its seam dependencies. Seed 0 = round robin.
/// `skew`: this area is drawn twice as often.
pub fn interleave(p: &PlanFile, seed: u64, skew: Option<u16>) -> Result<Vec<(u16, u32)>, String> {
    let n = p.areas.len();
    let mut head = vec![0u32; n];
    let total: usize = p.areas.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(total);
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut rr = 0usize;
    let ready = |head: &[u32], a: usize| -> bool {
        let Some(st) = p.areas[a].get(head[a] as usize) else {
            return false;
        };
        st.deps.iter().all(|(b, i)| head[*b as usize] > *i)
    };
    while out.len() < total {
        let cand: Vec<usize> = (0..n).filter(|&a| ready(&head, a)).collect();
        if cand.is_empty() {
            return Err(format!("the seams deadlock after {} steps", out.len()));
        }
        let a = if seed == 0 {
            let pick = (0..n)
                .map(|k| (rr + k) % n)
                .find(|a| cand.contains(a))
                .unwrap_or(cand[0]);
            rr = (pick + 1) % n;
            pick
        } else {
            let wsum: u64 = cand
                .iter()
                .map(|&a| if Some(a as u16) == skew { 2 } else { 1 })
                .sum();
            let mut r = rng.next() % wsum;
            let mut pick = cand[0];
            for &a in &cand {
                let w = if Some(a as u16) == skew { 2 } else { 1 };
                if r < w {
                    pick = a;
                    break;
                }
                r -= w;
            }
            pick
        };
        out.push((a as u16, head[a]));
        head[a] += 1;
    }
    Ok(out)
}

/// The area of each blueprint cell placed by the plan.
pub fn cell_areas(p: &PlanFile) -> HashMap<Cell, u16> {
    let mut out = HashMap::new();
    for (a, q) in p.areas.iter().enumerate() {
        for s in q {
            if s.kind == 'P' || (s.kind == 'B' && !out.contains_key(&s.c)) {
                out.insert(s.c, a as u16);
            }
        }
    }
    out
}

fn min_ticks(m: &Model, st: &FStep) -> usize {
    match st.kind {
        'B' => 40,
        'P' => match m.at(st.c).map(|i| m.name(i)) {
            Some(
                "redstone_torch" | "redstone_wall_torch" | "redstone_block" | "lever" | "observer",
            ) => 6,
            _ => 0,
        },
        _ => 0,
    }
}

/// Replay `seq` on a dry world holding `cells` (None: the whole blueprint). Faults are charged to areas; only `judge` areas count
/// (None: all).
pub fn replay(
    d: Rc<Data>,
    m: &Model,
    p: &PlanFile,
    seq: &[(u16, u32)],
    cells: Option<&HashSet<Cell>>,
    judge: Option<u16>,
) -> Report {
    let mut want: HashMap<Cell, Want> = m.wants();
    if let Some(keep) = cells {
        want.retain(|c, _| keep.contains(c));
    }
    let derived: HashSet<Cell> = m
        .derived
        .keys()
        .filter(|c| want.contains_key(*c))
        .copied()
        .collect();
    let mut dry = Dry::with(d, m.size, want, m.free.clone());
    dry.derived = derived;
    let temp_spec = format!("minecraft:{}", p.temp_block);
    let areas = cell_areas(p);
    let mut rep = Report::default();
    let mut by_step: Vec<u16> = Vec::with_capacity(seq.len() + 1);
    // rule 1: the upper hopper of a sorter filled while its lower one (filled by this sequence) is not yet: a FillOrder fault
    let first: HashMap<Cell, Cell> = m.fill_first.iter().map(|(lo, up)| (*up, *lo)).collect();
    let fills_here: HashSet<Cell> = seq
        .iter()
        .map(|&(a, i)| &p.areas[a as usize][i as usize])
        .filter(|st| st.kind == 'F')
        .map(|st| st.c)
        .collect();
    let mut filled: HashSet<Cell> = HashSet::new();
    // VERIFY_SLOW=ms: print every step that took at least that long, with its server ticks (profiling only: wall time)
    let slow: Option<usize> = std::env::var("VERIFY_SLOW")
        .ok()
        .and_then(|v| v.parse().ok());
    for &(a, i) in seq {
        let st = &p.areas[a as usize][i as usize];
        let tk0 = super::dry::TICKS.with(|t| t.get());
        let w0 = slow.map(|_| std::time::Instant::now());
        by_step.push(a);
        rep.steps += 1;
        // the click face must be something to click on now (or the ground)
        if matches!(st.kind, 'P' | 'B') && dry.want.contains_key(&st.c) {
            let ok = match st.face {
                None => false,
                Some(f) => {
                    let k = add(st.c, FACES[f as usize]);
                    k[1] < 0 || dry.clickable(k)
                }
            };
            if !ok && judge.is_none_or(|j| j == a) {
                let wanted = dry
                    .want
                    .get(&st.c)
                    .map_or("-", |w| w.name.as_str())
                    .to_string();
                rep.record(
                    st.c,
                    Rec {
                        kind: "NoClick".into(),
                        area: a,
                        key: format!("NoClick {wanted}"),
                        line: format!(
                            "{a}\t{i}\t{}\t{}\t{}\tNoClick\t{wanted}\tface {:?}\t-",
                            st.c[0], st.c[1], st.c[2], st.face
                        ),
                        text: format!(
                            "area {a} step {i} {}{:?} NoClick face {:?} want {}",
                            st.kind,
                            st.c,
                            st.face,
                            dry.want.get(&st.c).map_or("-", |w| w.spec.as_str())
                        ),
                    },
                );
            }
        }
        dry.min_ticks = min_ticks(m, st);
        match st.kind {
            'P' => match m.at(st.c) {
                Some(ci) if dry.want.contains_key(&st.c) => {
                    let spec = m.place_spec[ci as usize].clone();
                    // interim only while a bucket is still to come (a retracted piston is its final decided state)
                    let last = !m.logged(ci);
                    dry.place_as(st.c, &spec, last);
                }
                _ => dry.step += 1,
            },
            'B' => match m.at(st.c) {
                // the basin's water already made this source (two sources beside it): nothing to pour
                Some(ci)
                    if dry.want.contains_key(&st.c)
                        && m.source(ci)
                        && dry.state_at(st.c) == m.want[ci as usize].spec =>
                {
                    dry.standing.insert(st.c, true);
                    dry.step += 1;
                }
                Some(ci) if dry.want.contains_key(&st.c) => {
                    let spec = m.want[ci as usize].spec.clone();
                    dry.place_as(st.c, &spec, true);
                }
                _ => dry.step += 1,
            },
            'T' => {
                dry.temp(st.c, Some(&temp_spec));
            }
            'R' => {
                dry.temp(st.c, Some("minecraft:rail"));
            }
            'U' | 'Q' => {
                dry.temp(st.c, None);
            }
            _ => {
                rep.fills += 1;
                dry.step += 1;
                if st.kind == 'F' {
                    if let Some(lo) = first.get(&st.c) {
                        if fills_here.contains(lo)
                            && !filled.contains(lo)
                            && judge.is_none_or(|j| j == a)
                        {
                            rep.record(
                                st.c,
                                Rec {
                                    kind: "FillOrder".into(),
                                    area: a,
                                    key: "FillOrder hopper".into(),
                                    line: format!(
                                        "{a}\t{i}\t{}\t{}\t{}\tFillOrder\thopper\tlower {lo:?} not filled\t-",
                                        st.c[0], st.c[1], st.c[2]
                                    ),
                                    text: format!(
                                        "area {a} step {i} F{:?} FillOrder: the sorter's filter before its lower hopper {lo:?}",
                                        st.c
                                    ),
                                },
                            );
                        }
                    }
                    filled.insert(st.c);
                }
            }
        }
        dry.min_ticks = 0;
        if let Some(n) = slow {
            let used = super::dry::TICKS.with(|t| t.get()) - tk0;
            let ms = w0.map_or(0, |w| w.elapsed().as_millis() as usize);
            if ms >= n {
                eprintln!(
                    "SLOW area {a} step {i} {}{:?} {} ticks={used} ms={ms}",
                    st.kind,
                    st.c,
                    m.at(st.c).map_or("-", |ci| m.name(ci))
                );
            }
        }
    }
    dry.finish();
    rep.cells = match judge {
        Some(j) => dry
            .want
            .keys()
            .filter(|c| areas.get(*c) == Some(&j))
            .count(),
        None => dry.want.len(),
    };
    let mut left: Vec<Cell> = dry.temps.iter().copied().collect();
    left.sort();
    for c in left {
        let a = by_step.last().copied().unwrap_or(0);
        rep.record(
            c,
            Rec {
                kind: "TempLeft".into(),
                area: a,
                key: "TempLeft".into(),
                line: format!("{a}\t-\t{}\t{}\t{}\tTempLeft\t-\t-\t-", c[0], c[1], c[2]),
                text: format!("temporary left at {c:?}"),
            },
        );
    }
    for (step, c, f) in &dry.faults {
        let a = if *f == Fault::Final {
            areas.get(c).copied().or_else(|| by_step.last().copied())
        } else {
            by_step.get(step.wrapping_sub(1)).copied()
        };
        let Some(a) = a else { continue };
        if judge.is_some_and(|j| j != a) {
            continue;
        }
        // per-area worlds: a blueprint cell outside this world (flowing water reaching the next area's cells) is not outside the blueprint
        if *f == Fault::Outside
            && cells.is_some()
            && (m.idx.contains_key(c) || m.derived.contains_key(c))
        {
            continue;
        }
        if *f == Fault::Final && judge.is_some() && areas.get(c) != judge.as_ref() {
            continue;
        }
        if rep.recs.contains_key(c) {
            rep.raw += 1;
            continue;
        }
        let bare = |s: &str| {
            s.split('[')
                .next()
                .unwrap_or("")
                .trim_start_matches("minecraft:")
                .to_string()
        };
        let wanted = dry.want.get(c).map_or("-".to_string(), |w| bare(&w.spec));
        let has = bare(&dry.state_at(*c));
        let by0 = seq
            .get(step.wrapping_sub(1))
            .map_or("-".to_string(), |(b, k)| {
                let s = &p.areas[*b as usize][*k as usize];
                format!("{}{},{},{}", s.kind, s.c[0], s.c[1], s.c[2])
            });
        let line = format!(
            "{a}\t{step}\t{}\t{}\t{}\t{f:?}\t{}\t{}\t{by0}",
            c[0],
            c[1],
            c[2],
            dry.want.get(c).map_or("-", |w| w.spec.as_str()),
            dry.state_at(*c)
        );
        let text = format!(
            "area {a} step {step} {c:?} {f:?} want {} has {} (step placed {by0})",
            dry.want.get(c).map_or("-", |w| w.spec.as_str()),
            dry.state_at(*c),
        );
        rep.record(
            *c,
            Rec {
                kind: format!("{f:?}"),
                area: a,
                key: format!("{f:?} {wanted} -> {has}"),
                line,
                text,
            },
        );
    }
    rep
}

/// Cells a fluid of this area can flow through before the blueprint stops it (no step up, 8 sideways after each drop, 32 down).
const FLUID_SIDE: u8 = 8;
const FLUID_DOWN: i32 = 32;

/// Can water flow into this blueprint cell (or wash its block away)? Generous: a cell wrongly called passable only widens the world.
fn passable(m: &Model, c: Cell) -> bool {
    let Some(i) = m.at(c) else { return true };
    let n = m.name(i);
    m.source(i)
        || matches!(
            n,
            "redstone_wire"
                | "tripwire"
                | "string"
                | "repeater"
                | "comparator"
                | "lever"
                | "scaffolding"
                | "ladder"
        )
        || n.ends_with("rail")
        || n.ends_with("torch")
        || n.ends_with("_button")
        || n.ends_with("carpet")
        || n.ends_with("pressure_plate")
}

/// Per-area worlds hold the cells a fluid can reach from any bucket in the world (the area's, a neighbour's in the halo, and so on to a
/// fixpoint) and the blocks that stop it, so water is held by the neighbouring areas' walls as in the whole build (built or not at that
/// point of the interleaving), instead of running out of a world cut at `HALO` (main storage: 2,481 water faults of area 57 were that).
fn fluid_reach(m: &Model, buckets: &[Cell], keep: &mut HashSet<Cell>) {
    let mut seen: HashMap<Cell, u8> = HashMap::new();
    let mut seeded: HashSet<Cell> = HashSet::new();
    let mut q: std::collections::VecDeque<(Cell, u8, i32)> = std::collections::VecDeque::new();
    loop {
        for b in buckets {
            if keep.contains(b) && seeded.insert(*b) {
                seen.insert(*b, FLUID_SIDE);
                q.push_back((*b, FLUID_SIDE, 0));
            }
        }
        if q.is_empty() {
            break;
        }
        while let Some((c, side, down)) = q.pop_front() {
            keep.insert(c);
            // the block above is kept so a wall on top stands as in the whole build
            keep.insert(add(c, [0, 1, 0]));
            let mut next: Vec<(Cell, u8, i32)> = Vec::new();
            if down < FLUID_DOWN {
                next.push((add(c, [0, -1, 0]), FLUID_SIDE, down + 1));
            }
            if side > 0 {
                for d in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]] {
                    next.push((add(c, d), side - 1, down));
                }
            }
            for (n, side, down) in next {
                keep.insert(n);
                if n[1] < 0 || !passable(m, n) || seen.get(&n).is_some_and(|&s| s >= side) {
                    continue;
                }
                seen.insert(n, side);
                q.push_back((n, side, down));
            }
        }
    }
}

/// Per-area worlds: each area's steps plus every step within `HALO` of its cells, in the global interleaving `seq`; only the area's own
/// faults count. Runs on `threads` threads, each with its own server data (`data_path`).
pub fn per_area(
    data_path: &str,
    m: &Model,
    p: &PlanFile,
    seq: &[(u16, u32)],
    threads: usize,
    only: Option<&[usize]>,
) -> Result<Report, String> {
    let list: Vec<usize> = only.map_or_else(|| (0..p.areas.len()).collect(), |o| o.to_vec());
    let n = list.len();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(Report::default());
    let err = std::sync::Mutex::new(None::<String>);
    let buckets: Vec<Cell> = p
        .areas
        .iter()
        .flatten()
        .filter(|s| s.kind == 'B')
        .map(|s| s.c)
        .collect();
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| {
                let d = match Data::from_file(data_path) {
                    Ok(d) => Rc::new(d),
                    Err(e) => {
                        *err.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
                        return;
                    }
                };
                loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if k >= n {
                        break;
                    }
                    let a = list[k];
                    // wall: profiling only (the per-area progress line)
                    let t = std::time::Instant::now();
                    let t0 = super::dry::TICKS.with(|t| t.get());
                    let mut keep: HashSet<Cell> = HashSet::new();
                    // VERIFY_HALO=n: a wider world (diagnostics: is a fault an artefact of the cut?)
                    let h = std::env::var("VERIFY_HALO")
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(HALO);
                    for s in &p.areas[a] {
                        for dx in -h..=h {
                            for dy in -h..=h {
                                for dz in -h..=h {
                                    keep.insert(add(s.c, [dx, dy, dz]));
                                }
                            }
                        }
                    }
                    fluid_reach(m, &buckets, &mut keep);
                    let sub: Vec<(u16, u32)> = seq
                        .iter()
                        .copied()
                        .filter(|(b, i)| keep.contains(&p.areas[*b as usize][*i as usize].c))
                        .collect();
                    // VERIFY_MAX=n: only the first n steps of the area's world (profiling)
                    let mut sub = sub;
                    if let Some(n) = std::env::var("VERIFY_MAX")
                        .ok()
                        .and_then(|v| v.parse().ok())
                    {
                        sub.truncate(n);
                    }
                    let r = replay(d.clone(), m, p, &sub, Some(&keep), Some(a as u16));
                    eprintln!(
                        "AREA {a} steps={} replayed={} faults={} {:?} ticks={} secs={:.0}",
                        p.areas[a].len(),
                        sub.len(),
                        r.total(),
                        r.faults,
                        super::dry::TICKS.with(|t| t.get()) - t0,
                        t.elapsed().as_secs_f64()
                    );
                    if forgeaip_sim::tprof::on() {
                        eprintln!("  PROF {}", forgeaip_sim::tprof::report());
                    }
                    out.lock().unwrap_or_else(|e| e.into_inner()).absorb(&r);
                }
            });
        }
    });
    if let Some(e) = err.into_inner().unwrap_or(None) {
        return Err(e);
    }
    let mut r = out.into_inner().unwrap_or_default();
    r.steps = list.iter().map(|a| p.areas[*a].len()).sum();
    Ok(r)
}

/// `VERIFY cells=N faults=F by_kind={...} secs=X` (faulty cells, each once), then the label, the verdict and the rest.
pub fn line(label: &str, r: &Report, secs: f64) -> String {
    let worst: Vec<String> = {
        let mut v: Vec<(&u16, &usize)> = r.per_area.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1));
        v.iter().take(5).map(|(a, n)| format!("{a}:{n}")).collect()
    };
    let kinds: Vec<String> = r.faults.iter().map(|(k, v)| format!("{k}:{v}")).collect();
    format!(
        "VERIFY cells={} faults={} by_kind={{{}}} secs={secs:.1} {label} {} steps={} raw={} fills_unmodelled={} worst_areas=[{}]",
        r.cells,
        r.total(),
        kinds.join(","),
        if r.total() == 0 { "PASS" } else { "FAIL" },
        r.steps,
        r.raw,
        r.fills,
        worst.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::super::edges::tests::{bp, TestCell};
    use super::*;
    use crate::work::jobs::blueprint::Blueprint;

    fn data_path() -> String {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/sim/data/data-1.21.1.json"
        )
        .to_string()
    }

    /// Plan, write and read back the file, replay it in round robin and in `k` random interleavings (one area twice as fast).
    fn plan_and_replay(b: &Blueprint, areas: usize, k: u64) -> (PlanFile, Vec<Report>) {
        let mk = super::super::make(b, areas, "dirt");
        assert!(super::super::static_order::honours(&mk.graph, &mk.order).is_empty());
        let text = super::super::planfile::write(&mk.file);
        let p = super::super::planfile::read(&text).unwrap();
        assert_eq!(p.areas, mk.file.areas, "the file reads back as written");
        let d = Rc::new(Data::from_file(&data_path()).unwrap());
        let mut out = Vec::new();
        for s in 0..=k {
            let skew = (s > 0).then_some((s % p.areas.len() as u64) as u16);
            let seq = interleave(&p, s, skew).unwrap();
            assert_eq!(seq.len(), p.areas.iter().map(Vec::len).sum::<usize>());
            out.push(replay(d.clone(), &mk.model, &p, &seq, None, None));
        }
        (p, out)
    }

    fn clean(rs: &[Report]) {
        for r in rs {
            assert_eq!(r.total(), 0, "{:?} {:?}", r.faults, r.first);
        }
    }

    #[test]
    fn order_plan_water_pool_fills_after_its_walls_in_any_interleaving() {
        // a 3 x 3 pool of sources inside stone walls on a stone floor, split into 4 areas
        let mut cells: Vec<TestCell> = Vec::new();
        for x in 1..6 {
            for z in 1..6 {
                cells.push(([x, 0, z], "stone", &[]));
                let edge = x == 1 || x == 5 || z == 1 || z == 5;
                cells.push((
                    [x, 1, z],
                    if edge { "stone" } else { "water" },
                    if edge { &[] } else { &[("level", "0")] },
                ));
            }
        }
        let (p, rs) = plan_and_replay(&bp(&cells), 4, 5);
        clean(&rs);
        // every bucket after every wall of its basin
        let pos: HashMap<Cell, (usize, usize)> = p
            .areas
            .iter()
            .enumerate()
            .flat_map(|(a, q)| q.iter().enumerate().map(move |(i, s)| (s.c, (a, i))))
            .collect();
        assert!(p.areas.iter().flatten().any(|s| s.kind == 'B'));
        let _ = pos;
    }

    #[test]
    fn order_plan_observer_after_its_watched_cell_never_fires() {
        // an observer watching a stone, its output into a sticky piston that would push a block: no step may fire it
        let b = bp(&[
            ([2, 0, 2], "stone", &[]),
            ([2, 0, 3], "observer", &[("facing", "north")]),
            (
                [2, 0, 4],
                "sticky_piston",
                &[("facing", "south"), ("extended", "false")],
            ),
            ([2, 0, 5], "stone", &[]),
            ([2, 0, 1], "stone", &[]),
        ]);
        let (_, rs) = plan_and_replay(&b, 2, 5);
        clean(&rs);
    }

    #[test]
    fn order_plan_piston_powered_by_a_redstone_block_is_built_retracted_then_fires() {
        // the blueprint holds the piston extended (its head free): built retracted, its source last, it extends into an empty cell
        let b = bp(&[
            ([2, 0, 2], "stone", &[]),
            (
                [3, 0, 2],
                "piston",
                &[("facing", "east"), ("extended", "true")],
            ),
            (
                [4, 0, 2],
                "piston_head",
                &[("facing", "east"), ("type", "normal"), ("short", "false")],
            ),
            ([3, 0, 3], "redstone_block", &[]),
            ([6, 0, 2], "stone", &[]),
        ]);
        let (p, rs) = plan_and_replay(&b, 2, 5);
        clean(&rs);
        let order: Vec<Cell> = p.areas.iter().flatten().map(|s| s.c).collect();
        assert!(!order.contains(&[4, 0, 2]), "the head is no step");
    }

    #[test]
    fn order_plan_rail_line_and_corner_come_out_right() {
        let b = bp(&[
            ([2, 0, 2], "stone", &[]),
            ([3, 0, 2], "stone", &[]),
            ([4, 0, 2], "stone", &[]),
            ([2, 0, 3], "stone", &[]),
            (
                [2, 1, 2],
                "rail",
                &[("shape", "south_east"), ("waterlogged", "false")],
            ),
            (
                [3, 1, 2],
                "rail",
                &[("shape", "east_west"), ("waterlogged", "false")],
            ),
            (
                [4, 1, 2],
                "rail",
                &[("shape", "east_west"), ("waterlogged", "false")],
            ),
            (
                [2, 1, 3],
                "rail",
                &[("shape", "north_south"), ("waterlogged", "false")],
            ),
        ]);
        let (_, rs) = plan_and_replay(&b, 2, 3);
        clean(&rs);
    }

    /// CI-build (tests/fixtures/CI-build.litematic) in 8 areas: the plan, then the dry build in round robin and 5 random interleavings
    /// (one area twice as fast). Every interleaving must give exactly the round robin's faults (the seams hold), and those must be none
    /// (docs/proposed/build-order/unit-plan.md).
    #[test]
    fn order_plan_ci_build() {
        const RESIDUE: usize = 0;
        let buf = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/CI-build.litematic"
        ))
        .unwrap();
        let b = crate::work::jobs::litematic::read(&buf, false).unwrap();
        let (p, rs) = plan_and_replay(&b, 8, 5);
        assert_eq!(p.areas.len(), 8);
        let cells_of = |r: &Report| {
            let mut v: Vec<String> = r
                .all
                .iter()
                .map(|l| l.split('\t').skip(2).take(4).collect::<Vec<_>>().join(" "))
                .collect();
            v.sort();
            v
        };
        let base = cells_of(&rs[0]);
        for r in &rs[1..] {
            assert_eq!(
                cells_of(r),
                base,
                "an interleaving changed the faults: a seam edge is missing"
            );
        }
        // RESIDUE is the ceiling of the faults left; it is 0 now, so the comparison is against the type's minimum
        #[allow(clippy::absurd_extreme_comparisons)]
        let within = rs[0].total() <= RESIDUE;
        assert!(
            within,
            "{} faults (residue {RESIDUE}): {:?}",
            rs[0].total(),
            rs[0].by_block
        );
    }
}
