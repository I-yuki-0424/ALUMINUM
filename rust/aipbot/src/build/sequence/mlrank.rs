//! The learned pairwise precedence ranker of the order planner (docs/proposed/build-order/unit-order-ml.md, TASK-20261212-097, ML side of
//! the owner's design "detailed placement procedures decided by determinism and machine learning, each decision verified by the fastest
//! local simulator"). Three parts, none of them wired into the planner:
//!
//! * `Hood`: the 5x5x5 neighbourhood of a cell as numeric cell descriptors, and `pair_features(a, b)`: the features of "A goes before B in
//!   this local context" (the one definition; tools/order-ml/feat.py is its numpy port, checked by `mlrank_python_scores_agree`).
//! * the generator `aipbot sequence mlrank-gen`: samples hard neighbourhoods of a blueprint, builds K random dependency-respecting
//!   orders (hard edges of `edges::base`; some with one temporary block), adjacent-swap neighbours of them, and the order the hand rules
//!   (`make`) give, replays each on the dry build and writes JSON lines (hood table, then candidates with their outcome).
//! * `Ranker`: loads the exported model (xgboost/lightgbm trees or an MLP, JSON) and scores P(A first); `mlrank-eval` orders held-out
//!   neighbourhoods by the model, at random and by the hand rules and replays them.
//!
//! aipbot sequence mlrank-gen <blueprint> --out FILE --tag NAME [--hoods N] [--bases R] [--swaps S] [--seed N] [--threads N] [--hand 1] [--skip a.jsonl,b.jsonl]
//! aipbot sequence mlrank-eval <blueprint> --hoods FILE --model model.json [--out FILE] [--threads N]
//! The one call the search of sequence/procs.rs would make: `Ranker::order(&Hood::around(&model, cell), &hard_edges)` (see `Ranker`).

use super::dry::Dry;
use super::edges::{self, Cell, Model, FACES};
use crate::work::jobs::blueprint::{Blueprint, BpBlock, PState};
use forgeaip_sim::data::Data;
use forgeaip_sim::json::{self, J};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write as _;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Box half width: the neighbourhood is (2R+1)^3.
pub const R: i32 = 2;
pub const SIDE: i32 = 2 * R + 1;
/// Kinds of cells (`kind_of`).
pub const NK: usize = 20;
/// Pair features: two one-hot kinds, 35 relative / facing / mask / centre features, the kind counts of the hood.
pub const NF: usize = 2 * NK + 35 + NK;
/// Pairs further apart than this (Chebyshev) are not scored; 4 = every pair of the 5x5x5 box.
pub const NEAR: i32 = 4;
/// The generator's random swap experiments prefer pairs this close (half of them).
const SWAP_NEAR: i32 = 2;

/// The kind of a block (a coarse class of how it behaves when placed): index into `KIND_NAMES`.
pub fn kind_of(name: &str) -> u8 {
    match name {
        "rail" => 1,
        "powered_rail" => 2,
        "detector_rail" | "activator_rail" => 3,
        "piston" => 4,
        "sticky_piston" => 5,
        "observer" => 6,
        "hopper" => 7,
        "repeater" => 8,
        "comparator" => 9,
        "redstone_wire" => 10,
        "redstone_torch" | "redstone_wall_torch" => 11,
        "dropper" | "dispenser" => 12,
        "lever" => 13,
        "redstone_block" => 14,
        "water" | "lava" | "bubble_column" => 15,
        "chest" | "trapped_chest" | "barrel" | "note_block" | "redstone_lamp" | "target"
        | "daylight_detector" | "tnt" | "shulker_box" | "lectern" | "jukebox" | "tripwire_hook"
        | "tripwire" | "slime_block" | "honey_block" => 19,
        n if n.ends_with("_button") || n.ends_with("_pressure_plate") => 13,
        n if n.ends_with("_slab") || n.ends_with("_stairs") => 16,
        n if forgeaip_sim::sim::gravity_block(n) || n.ends_with("anvil") => 17,
        n if edges::needs_under(n)
            || n.ends_with("torch")
            || n == "ladder"
            || n.ends_with("_sign")
            || n.ends_with("_trapdoor") =>
        {
            18
        }
        _ => 0,
    }
}

pub const KIND_NAMES: [&str; NK] = [
    "solid",
    "rail",
    "powered_rail",
    "det_rail",
    "piston",
    "sticky_piston",
    "observer",
    "hopper",
    "repeater",
    "comparator",
    "wire",
    "torch",
    "dropper",
    "lever_button",
    "redstone_block",
    "fluid",
    "partial",
    "gravity",
    "attached",
    "special",
];

const SUBS: [&str; 19] = [
    "north_south",
    "east_west",
    "ascending_east",
    "ascending_west",
    "ascending_north",
    "ascending_south",
    "south_east",
    "south_west",
    "north_west",
    "north_east",
    "x",
    "y",
    "z",
    "top",
    "bottom",
    "double",
    "floor",
    "wall",
    "ceiling",
];

/// One cell of a neighbourhood, numeric.
#[derive(Clone, Debug, PartialEq)]
pub struct HCell {
    /// position in the box (0..SIDE)
    pub p: [i32; 3],
    pub kind: u8,
    /// facing as an index of `FACES`, 6 = none
    pub fac: u8,
    /// shape / axis / half / face code, 0 = none
    pub sub: u8,
    /// bit 0 waterlogged, bit 1 wanted powered / lit, bit 2 wanted extended
    pub flags: u8,
    /// bit f: the face-f neighbour is a block of the neighbourhood
    pub nb: u8,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hood {
    pub cells: Vec<HCell>,
    pub center: usize,
}

fn facing_of(v: &str) -> u8 {
    match v {
        "down" => 0,
        "up" => 1,
        "north" => 2,
        "south" => 3,
        "west" => 4,
        "east" => 5,
        _ => 6,
    }
}

/// Descriptor of one block: kind, facing, sub code, flags (no neighbour mask).
pub fn describe(name: &str, props: &[(String, String)]) -> (u8, u8, u8, u8) {
    let get = |k: &str| props.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
    let kind = kind_of(name);
    let fac = get("facing").map_or(6, facing_of);
    let mut sub = 0u8;
    for k in ["shape", "axis", "half", "type", "face"] {
        if let Some(v) = get(k) {
            if let Some(i) = SUBS.iter().position(|s| *s == v) {
                sub = i as u8 + 1;
                break;
            }
        }
    }
    if name == "redstone_wire" {
        sub = 1 + ["north", "east", "south", "west"]
            .iter()
            .filter(|k| get(k).is_some_and(|v| v != "none"))
            .count() as u8;
    }
    let mut flags = 0u8;
    if get("waterlogged") == Some("true") {
        flags |= 1;
    }
    if get("powered") == Some("true") || get("lit") == Some("true") {
        flags |= 2;
    }
    if get("extended") == Some("true") {
        flags |= 4;
    }
    (kind, fac, sub, flags)
}

impl Hood {
    /// The neighbourhood of `c` in a blueprint model: its box (cells, derived cells and piston heads count as blocks), centre `c`.
    /// Returns the hood and the sub-blueprint it was made from (cell index = the sub-model's cell index).
    pub fn around(m: &Model, c: Cell) -> (Hood, Blueprint) {
        let lo = [c[0] - R, c[1] - R, c[2] - R];
        let mut b = Builder::new();
        for dx in 0..SIDE {
            for dy in 0..SIDE {
                for dz in 0..SIDE {
                    let q = [lo[0] + dx, lo[1] + dy, lo[2] + dz];
                    if let Some(i) = m.at(q) {
                        b.put([dx, dy, dz], &m.want[i as usize].name, &m.props[i as usize]);
                    } else if let Some(w) = m.derived.get(&q) {
                        let (_, props) = super::dry::parse_spec(&w.spec);
                        b.put([dx, dy, dz], &w.name, &props);
                    } else if m.free.contains(&q) {
                        b.put([dx, dy, dz], "piston_head", &[]);
                    }
                }
            }
        }
        let bp = b.finish();
        let sm = Model::new(&bp);
        (Hood::of_model(&sm, [R, R, R]), bp)
    }

    /// The hood of a sub-model (box coordinates), `center` the hard cell.
    pub fn of_model(sm: &Model, center: Cell) -> Hood {
        let occupied =
            |q: Cell| sm.at(q).is_some() || sm.derived.contains_key(&q) || sm.free.contains(&q);
        let mut cells = Vec::with_capacity(sm.cells.len());
        for (i, c) in sm.cells.iter().enumerate() {
            let (kind, fac, sub, flags) = describe(&sm.want[i].name, &sm.props[i]);
            let mut nb = 0u8;
            for (f, d) in FACES.iter().enumerate() {
                if occupied(edges::add(*c, *d)) {
                    nb |= 1 << f;
                }
            }
            cells.push(HCell {
                p: *c,
                kind,
                fac,
                sub,
                flags,
                nb,
                name: sm.want[i].name.clone(),
            });
        }
        let cen = sm.at(center).map_or(0, |i| i as usize);
        Hood { cells, center: cen }
    }

    pub fn counts(&self) -> [u8; NK] {
        let mut k = [0u8; NK];
        for c in &self.cells {
            k[c.kind as usize] = k[c.kind as usize].saturating_add(1);
        }
        k
    }

    /// The features of "cell a goes before cell b" (NF numbers; every one an integer, so Rust and numpy agree exactly).
    pub fn pair_features(&self, a: usize, b: usize) -> [f32; NF] {
        let (ca, cb) = (&self.cells[a], &self.cells[b]);
        let mut f = [0f32; NF];
        f[ca.kind as usize] = 1.0;
        f[NK + cb.kind as usize] = 1.0;
        let o = 2 * NK;
        let d = [cb.p[0] - ca.p[0], cb.p[1] - ca.p[1], cb.p[2] - ca.p[2]];
        f[o] = d[0] as f32;
        f[o + 1] = d[1] as f32;
        f[o + 2] = d[2] as f32;
        f[o + 3] = d.iter().map(|x| x.abs()).max().unwrap_or(0) as f32;
        f[o + 4] = d.iter().map(|x| x.abs()).sum::<i32>() as f32;
        let fv = |fac: u8| {
            if fac < 6 {
                FACES[fac as usize]
            } else {
                [0, 0, 0]
            }
        };
        let (va, vb) = (fv(ca.fac), fv(cb.fac));
        let dot = |u: [i32; 3], w: [i32; 3]| u[0] * w[0] + u[1] * w[1] + u[2] * w[2];
        let e = [-d[0], -d[1], -d[2]];
        f[o + 5] = dot(va, d).signum() as f32;
        f[o + 6] = dot(vb, e).signum() as f32;
        f[o + 7] = (ca.fac < 6 && ca.fac == cb.fac) as u8 as f32;
        f[o + 8] = (ca.fac < 6 && cb.fac < 6 && dot(va, vb) == -1) as u8 as f32;
        f[o + 9] = ca.fac as f32;
        f[o + 10] = cb.fac as f32;
        f[o + 11] = ca.sub as f32;
        f[o + 12] = cb.sub as f32;
        f[o + 13] = ca.flags as f32;
        f[o + 14] = cb.flags as f32;
        for k in 0..6 {
            f[o + 15 + k] = ((ca.nb >> k) & 1) as f32;
            f[o + 21 + k] = ((cb.nb >> k) & 1) as f32;
        }
        let cen = &self.cells[self.center];
        let cheb = |p: [i32; 3]| (0..3).map(|i| (p[i] - cen.p[i]).abs()).max().unwrap_or(0);
        f[o + 27] = (a == self.center) as u8 as f32;
        f[o + 28] = (b == self.center) as u8 as f32;
        f[o + 29] = cheb(ca.p) as f32;
        f[o + 30] = cheb(cb.p) as f32;
        f[o + 31] = self.cells.len() as f32;
        f[o + 32] = (ca.fac < 6 && va == d) as u8 as f32;
        f[o + 33] = (cb.fac < 6 && vb == e) as u8 as f32;
        f[o + 34] = (d[0] == 0 && d[2] == 0 && d[1] != 0) as u8 as f32;
        let n = self.counts();
        for k in 0..NK {
            f[o + 35 + k] = n[k] as f32;
        }
        f
    }

    /// Cheb distance of two cells.
    pub fn cheb(&self, a: usize, b: usize) -> i32 {
        (0..3)
            .map(|i| (self.cells[a].p[i] - self.cells[b].p[i]).abs())
            .max()
            .unwrap_or(0)
    }
}

/// A sub-blueprint under construction (palette shared).
struct Builder {
    palette: Vec<PState>,
    map: HashMap<(String, Vec<(String, String)>), u32>,
    blocks: Vec<BpBlock>,
}

impl Builder {
    fn new() -> Builder {
        Builder {
            palette: vec![PState {
                name: "minecraft:air".into(),
                props: vec![],
            }],
            map: HashMap::new(),
            blocks: vec![],
        }
    }

    fn put(&mut self, p: [i32; 3], name: &str, props: &[(String, String)]) {
        let key = (name.to_string(), props.to_vec());
        let s = match self.map.get(&key) {
            Some(s) => *s,
            None => {
                self.palette.push(PState {
                    name: format!("minecraft:{name}"),
                    props: props.to_vec(),
                });
                self.map.insert(key, (self.palette.len() - 1) as u32);
                (self.palette.len() - 1) as u32
            }
        };
        self.blocks.push(BpBlock {
            x: p[0],
            y: p[1],
            z: p[2],
            s,
            nbt: None,
        });
    }

    fn finish(self) -> Blueprint {
        Blueprint {
            size: [SIDE, SIDE, SIDE],
            palette: self.palette,
            blocks: self.blocks,
            entities: vec![],
            data_version: 3955,
            offset: None,
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------
// the orders: steps, hard edges, random topological orders, the replay
// ------------------------------------------------------------------------------------------------------------------------------------

/// A step of a candidate order.
#[derive(Clone, Debug, PartialEq)]
pub enum Stp {
    Place(usize),
    Bucket(usize),
    Temp(Cell, &'static str),
    Untemp(Cell),
}

impl Stp {
    fn json(&self, o: &mut String) {
        match self {
            Stp::Place(i) => o.push_str(&i.to_string()),
            Stp::Bucket(i) => o.push_str(&(1000 + i).to_string()),
            Stp::Temp(c, s) => o.push_str(&format!("\"T{},{},{},{}\"", c[0], c[1], c[2], s)),
            Stp::Untemp(c) => o.push_str(&format!("\"U{},{},{}\"", c[0], c[1], c[2])),
        }
    }
}

/// The nodes of a hood's order problem: Place(i) for every cell i, then Bucket(i) for every waterlogged cell; `preds` = hard edges.
pub struct Problem {
    pub n: usize,
    pub nodes: Vec<Stp>,
    pub preds: Vec<Vec<usize>>,
}

impl Problem {
    pub fn new(sm: &Model) -> Problem {
        let g = edges::base(sm);
        let n = sm.cells.len();
        let mut nodes: Vec<Stp> = (0..n).map(Stp::Place).collect();
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, pi) in preds.iter_mut().enumerate() {
            for (p, _) in &g.preds[g.place[i] as usize] {
                if let edges::Step::Place(j) = g.nodes[*p as usize] {
                    if j as usize != i && !pi.contains(&(j as usize)) {
                        pi.push(j as usize);
                    }
                }
            }
        }
        for i in 0..n {
            if sm.logged(i as u32) {
                nodes.push(Stp::Bucket(i));
                preds.push(vec![i]);
            }
        }
        Problem { n, nodes, preds }
    }

    /// A topological order of the nodes, ready nodes taken by `pick` (an index into the ready list). Cycles are cut at the node with the
    /// fewest unmet predecessors.
    pub fn topo(&self, mut pick: impl FnMut(&[usize]) -> usize) -> Vec<usize> {
        let m = self.nodes.len();
        let mut unmet: Vec<usize> = self.preds.iter().map(Vec::len).collect();
        let mut succ: Vec<Vec<usize>> = vec![Vec::new(); m];
        for (i, ps) in self.preds.iter().enumerate() {
            for p in ps {
                succ[*p].push(i);
            }
        }
        let mut done = vec![false; m];
        let mut ready: Vec<usize> = (0..m).filter(|i| unmet[*i] == 0).collect();
        let mut out = Vec::with_capacity(m);
        while out.len() < m {
            if ready.is_empty() {
                let k = (0..m)
                    .filter(|i| !done[*i])
                    .min_by_key(|i| unmet[*i])
                    .unwrap_or(0);
                ready.push(k);
            }
            let r = pick(&ready).min(ready.len() - 1);
            let k = ready.swap_remove(r);
            if done[k] {
                continue;
            }
            done[k] = true;
            out.push(k);
            for s in &succ[k] {
                if !done[*s] {
                    unmet[*s] = unmet[*s].saturating_sub(1);
                    if unmet[*s] == 0 && !ready.contains(s) {
                        ready.push(*s);
                    }
                }
            }
        }
        out
    }
}

/// splitmix64: draws.
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
}

static PROF_NEW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PROF_FIN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PROF_ALL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PROF_N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Mean microseconds per replay: world setup, the final settle, the whole replay.
pub fn prof() -> String {
    let n = PROF_N.load(Ordering::Relaxed).max(1);
    format!(
        "replays={n} new_us={} finish_us={} all_us={}",
        PROF_NEW.load(Ordering::Relaxed) / n,
        PROF_FIN.load(Ordering::Relaxed) / n,
        PROF_ALL.load(Ordering::Relaxed) / n
    )
}

/// What a replay found: the cells that went wrong (cell index; derived cells 500 + their rank; outside the blueprint 10000 + a hash).
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub wrong: BTreeSet<i64>,
    pub faults: usize,
}

fn min_ticks(name: &str, bucket: bool) -> usize {
    if bucket {
        return 40;
    }
    match name {
        "redstone_torch" | "redstone_wall_torch" | "redstone_block" | "lever" | "observer" => 6,
        _ => 0,
    }
}

/// Replay `steps` on the dry build of the sub-model `sm`; the world is judged as `dry.rs` judges it.
pub fn replay(d: &Rc<Data>, sm: &Model, steps: &[Stp]) -> Outcome {
    let t0 = std::time::Instant::now(); // wall: the MLRANK_PROF report only
    let mut dry = Dry::with(d.clone(), sm.size, sm.wants(), sm.free.clone());
    PROF_NEW.fetch_add(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
    dry.derived = sm.derived.keys().copied().collect();
    for s in steps {
        match s {
            Stp::Place(i) => {
                dry.min_ticks = min_ticks(&sm.want[*i].name, false);
                dry.place_as(
                    sm.cells[*i],
                    &sm.place_spec[*i].clone(),
                    !sm.logged(*i as u32),
                );
            }
            Stp::Bucket(i) => {
                dry.min_ticks = min_ticks("", true);
                dry.place_as(sm.cells[*i], &sm.want[*i].spec.clone(), true);
            }
            Stp::Temp(c, spec) => {
                dry.min_ticks = 0;
                dry.temp(*c, Some(&format!("minecraft:{spec}")));
            }
            Stp::Untemp(c) => {
                dry.min_ticks = 0;
                dry.temp(*c, None);
            }
        }
        dry.min_ticks = 0;
    }
    let t1 = std::time::Instant::now();
    dry.finish();
    PROF_FIN.fetch_add(t1.elapsed().as_micros() as u64, Ordering::Relaxed);
    PROF_ALL.fetch_add(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
    PROF_N.fetch_add(1, Ordering::Relaxed);
    let mut dk: Vec<Cell> = sm.derived.keys().copied().collect();
    dk.sort();
    let mut out = Outcome {
        faults: dry.faults.len(),
        ..Default::default()
    };
    for (_, c, _) in &dry.faults {
        let code = match sm.at(*c) {
            Some(i) => i as i64,
            None => match dk.iter().position(|k| k == c) {
                Some(r) => 500 + r as i64,
                None => {
                    10000
                        + (((c[0] + 64) as i64 * 256) + (c[1] + 64) as i64) * 256
                        + (c[2] + 64) as i64
                }
            },
        };
        out.wrong.insert(code);
    }
    if !dry.temps.is_empty() {
        out.faults += dry.temps.len();
        out.wrong.insert(9999);
    }
    out
}

/// The hand rules' order of a sub-blueprint: `make` with one area, as the steps a replay takes (the click faces are not judged here).
pub fn hand_steps(bp: &Blueprint, sm: &Model) -> Vec<Stp> {
    let mk = super::make(bp, 1, "dirt");
    let mut v = Vec::new();
    for s in mk.file.areas.first().map(Vec::as_slice).unwrap_or(&[]) {
        match s.kind {
            'P' => {
                if let Some(i) = sm.at(s.c) {
                    v.push(Stp::Place(i as usize));
                }
            }
            'B' => {
                if let Some(i) = sm.at(s.c) {
                    v.push(Stp::Bucket(i as usize));
                }
            }
            'T' => v.push(Stp::Temp(s.c, "dirt")),
            'R' => v.push(Stp::Temp(s.c, "rail")),
            'U' | 'Q' => v.push(Stp::Untemp(s.c)),
            _ => {}
        }
    }
    v
}

// ------------------------------------------------------------------------------------------------------------------------------------
// the model: trees or an MLP, evaluated without Python
// ------------------------------------------------------------------------------------------------------------------------------------

enum Net {
    /// trees: per tree, flat node arrays; leaves have feature -1 (value in `v`); sum of leaves + base -> sigmoid (logistic) or raw
    Gbt { base: f32, trees: Vec<Tree> },
    Mlp {
        mean: Vec<f32>,
        std: Vec<f32>,
        layers: Vec<(Vec<f32>, Vec<f32>, usize, usize)>,
    },
}

struct Tree {
    f: Vec<i32>,
    t: Vec<f32>,
    l: Vec<i32>,
    r: Vec<i32>,
    v: Vec<f32>,
}

/// The exported model: score(A, B) = P(A goes before B) in a neighbourhood. Format: tools/order-ml/export.py.
pub struct Ranker {
    net: Net,
}

fn nums(j: &J) -> Vec<f32> {
    j.arr().iter().map(|x| x.f() as f32).collect()
}

impl Ranker {
    pub fn load(path: &str) -> Result<Ranker, String> {
        let s = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        Self::parse(&s)
    }

    pub fn parse(s: &str) -> Result<Ranker, String> {
        let j = json::parse(s)?;
        if j.get("nf").i() as usize != NF {
            return Err(format!(
                "model has {} features, mlrank has {NF}",
                j.get("nf").i()
            ));
        }
        match j.get("type").s() {
            "gbt" => {
                let trees = j
                    .get("trees")
                    .arr()
                    .iter()
                    .map(|t| Tree {
                        f: t.get("f").arr().iter().map(|x| x.i() as i32).collect(),
                        t: nums(t.get("t")),
                        l: t.get("l").arr().iter().map(|x| x.i() as i32).collect(),
                        r: t.get("r").arr().iter().map(|x| x.i() as i32).collect(),
                        v: nums(t.get("v")),
                    })
                    .collect();
                Ok(Ranker {
                    net: Net::Gbt {
                        base: j.get("base").f() as f32,
                        trees,
                    },
                })
            }
            "mlp" => {
                let layers = j
                    .get("layers")
                    .arr()
                    .iter()
                    .map(|l| {
                        let w: Vec<f32> = l.get("w").arr().iter().flat_map(nums_of).collect();
                        let b = nums(l.get("b"));
                        let (o, i) = (b.len(), if b.is_empty() { 0 } else { w.len() / b.len() });
                        (w, b, i, o)
                    })
                    .collect();
                Ok(Ranker {
                    net: Net::Mlp {
                        mean: nums(j.get("mean")),
                        std: nums(j.get("std")),
                        layers,
                    },
                })
            }
            t => Err(format!("model type {t:?}")),
        }
    }

    /// The raw model output (logit of "A first").
    pub fn logit(&self, x: &[f32; NF]) -> f32 {
        match &self.net {
            Net::Gbt { base, trees } => {
                let mut s = *base;
                for t in trees {
                    let mut n = 0usize;
                    while t.f[n] >= 0 {
                        n = if x[t.f[n] as usize] < t.t[n] {
                            t.l[n]
                        } else {
                            t.r[n]
                        } as usize;
                    }
                    s += t.v[n];
                }
                s
            }
            Net::Mlp { mean, std, layers } => {
                let mut h: Vec<f32> = (0..NF).map(|i| (x[i] - mean[i]) / std[i]).collect();
                for (k, (w, b, ni, no)) in layers.iter().enumerate() {
                    let mut o = b.clone();
                    for (j, oj) in o.iter_mut().enumerate().take(*no) {
                        let row = &w[j * ni..(j + 1) * ni];
                        *oj += row.iter().zip(h.iter()).map(|(a, b)| a * b).sum::<f32>();
                    }
                    if k + 1 < layers.len() {
                        for v in o.iter_mut() {
                            *v = v.max(0.0);
                        }
                    }
                    h = o;
                }
                h.first().copied().unwrap_or(0.0)
            }
        }
    }

    /// P(a goes before b) in the hood.
    pub fn p_first(&self, h: &Hood, a: usize, b: usize) -> f32 {
        1.0 / (1.0 + (-self.logit(&h.pair_features(a, b))).exp())
    }

    /// The matrix of P(a first) for every pair within `NEAR`; 0.5 elsewhere.
    pub fn matrix(&self, h: &Hood) -> Vec<Vec<f32>> {
        let n = h.cells.len();
        let mut m = vec![vec![0.5f32; n]; n];
        for (a, row) in m.iter_mut().enumerate() {
            for (b, v) in row.iter_mut().enumerate() {
                if a != b && h.cheb(a, b) <= NEAR {
                    *v = self.p_first(h, a, b);
                }
            }
        }
        m
    }

    /// An order of the problem's nodes honouring its hard edges; among the ready cells the one the model prefers before all cells still to
    /// come (largest mean of P(a first) over the open cells within NEAR; ties by index). Buckets go as soon as they are ready.
    /// This is the call the search of sequence/procs.rs would make: `ranker.order(&hood, &problem)`.
    pub fn order(&self, h: &Hood, pr: &Problem) -> Vec<usize> {
        self.order_by(h, pr, |sc| {
            let mut best = 0;
            for (i, s) in sc.iter().enumerate() {
                if s.1 > sc[best].1 || (s.1 == sc[best].1 && s.0 < sc[best].0) {
                    best = i;
                }
            }
            best
        })
    }

    /// The same, sampled: among the ready cells one with probability proportional to exp(score / `temp`) (a lower `temp` is closer to
    /// `order`): K different proposals for the simulator to verify (the owner's design: the model proposes, the dry build decides).
    pub fn order_sample(&self, h: &Hood, pr: &Problem, rng: &mut Rng, temp: f32) -> Vec<usize> {
        self.order_by(h, pr, |sc| {
            if let Some(i) = sc.iter().position(|s| s.1 == f32::MAX) {
                return i;
            }
            let mx = sc.iter().map(|s| s.1).fold(f32::MIN, f32::max);
            let w: Vec<f32> = sc.iter().map(|s| ((s.1 - mx) / temp).exp()).collect();
            let mut r = (rng.next_u64() >> 40) as f32 / (1u64 << 24) as f32 * w.iter().sum::<f32>();
            for (i, x) in w.iter().enumerate() {
                if r < *x {
                    return i;
                }
                r -= x;
            }
            w.len() - 1
        })
    }

    /// `choose` gets the ready (node, score) list and returns the index to take.
    fn order_by(
        &self,
        h: &Hood,
        pr: &Problem,
        mut choose: impl FnMut(&[(usize, f32)]) -> usize,
    ) -> Vec<usize> {
        let m = self.matrix(h);
        let n = pr.n;
        let mut open = vec![true; n];
        let nodes = &pr.nodes;
        pr.topo(|ready| {
            let sc: Vec<(usize, f32)> = ready
                .iter()
                .map(|&node| {
                    let s = match nodes[node] {
                        Stp::Bucket(_) => f32::MAX,
                        Stp::Place(a) => {
                            let (mut s, mut c) = (0.0f32, 0usize);
                            for b in 0..n {
                                if b != a && open[b] && h.cheb(a, b) <= NEAR {
                                    s += m[a][b];
                                    c += 1;
                                }
                            }
                            if c == 0 {
                                0.5
                            } else {
                                s / c as f32
                            }
                        }
                        _ => 0.5,
                    };
                    (node, s)
                })
                .collect();
            let i = choose(&sc).min(sc.len() - 1);
            if let Stp::Place(a) = nodes[sc[i].0] {
                open[a] = false;
            }
            i
        })
    }
}

fn nums_of(j: &J) -> Vec<f32> {
    nums(j)
}

// ------------------------------------------------------------------------------------------------------------------------------------
// the generator
// ------------------------------------------------------------------------------------------------------------------------------------

fn opt<'a>(args: &'a [String], k: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == k)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn num<T: std::str::FromStr>(args: &[String], k: &str, d: T) -> T {
    opt(args, k).and_then(|v| v.parse().ok()).unwrap_or(d)
}

fn hash64(x: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in x {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The hard kinds a sample is stratified by: a kind 1..=15 or "waterlogged" (index 20).
fn hard_kind(m: &Model, i: u32) -> Option<usize> {
    if m.logged(i) {
        return Some(20);
    }
    let k = kind_of(m.name(i)) as usize;
    if (1..=15).contains(&k) {
        Some(k)
    } else {
        None
    }
}

fn write_json_nums(o: &mut String, v: impl Iterator<Item = i64>) {
    o.push('[');
    for (k, x) in v.enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str(&x.to_string());
    }
    o.push(']');
}

/// The adjacent swaps that turn order `from` into order `to` (both topological for the same hard edges): positions j on the order as it
/// stands, so a swap is always of two steps whose order differs between the two and no hard edge joins.
fn path_swaps(from: &[usize], to: &[usize]) -> Vec<usize> {
    let mut rank = vec![0usize; from.len().max(to.len()) + 1];
    for (r, n) in to.iter().enumerate() {
        if *n < rank.len() {
            rank[*n] = r;
        }
    }
    let mut cur = from.to_vec();
    let mut v = Vec::new();
    loop {
        let mut moved = false;
        for j in 0..cur.len().saturating_sub(1) {
            if rank[cur[j]] > rank[cur[j + 1]] {
                cur.swap(j, j + 1);
                v.push(j);
                moved = true;
            }
        }
        if !moved {
            return v;
        }
    }
}

/// Everything one hood produces: its table line and its candidate lines (`pairs` = decisive pair lines "x before y is the good order").
///
/// Protocol (docs/proposed/build-order/unit-order-ml.md): the hand-rule order; 4 random dependency-respecting orders (4 more when all
/// came out alike); in a hood where some pass and some fail, `paths` binary searches along the adjacent-swap path from a failing to a passing
/// order (the one swap where the verdict flips is a causal pair label: nothing else differs), `swaps` random near adjacent swaps of passing
/// orders (a flip is a label, no flip a tie) and `temps` orders with one temporary block. ok = the dry build found no fault at all.
#[allow(clippy::too_many_arguments)]
fn make_hood(
    d: &Rc<Data>,
    m: &Model,
    c: Cell,
    id: usize,
    tag: &str,
    cfg: &Cfg,
    rng: &mut Rng,
    seen: &Mutex<HashSet<u64>>,
) -> Option<(u64, String, usize)> {
    let (h, bp) = Hood::around(m, c);
    let sm = Model::new(&bp);
    if sm.cells.len() < 3 || sm.cells.len() > 110 {
        return None;
    }
    // pattern: the box content relative to the hard cell, translation-free
    let mut pat: Vec<u8> = Vec::new();
    for (i, hc) in h.cells.iter().enumerate() {
        pat.extend_from_slice(&[hc.p[0] as u8, hc.p[1] as u8, hc.p[2] as u8]);
        pat.extend_from_slice(sm.want[i].spec.as_bytes());
        pat.push(b';');
    }
    let pat_h = hash64(&pat);
    // a pattern seen before (this run) costs nothing more
    if !seen.lock().unwrap_or_else(|e| e.into_inner()).insert(pat_h) {
        return None;
    }
    let pr = Problem::new(&sm);
    let mut out = String::new();
    out.push_str(&format!("{{\"t\":\"h\",\"id\":{id},\"tag\":\"{tag}\",\"c\":[{},{},{}],\"pat\":\"{pat_h:x}\",\"cen\":{},\"cells\":[", c[0], c[1], c[2], h.center));
    for (i, hc) in h.cells.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "[{},{},{},{},{},{},{},{},\"{}\"]",
            hc.p[0], hc.p[1], hc.p[2], hc.kind, hc.fac, hc.sub, hc.flags, hc.nb, hc.name
        ));
    }
    out.push_str("],\"hard\":[");
    let mut first = true;
    for (i, ps) in pr.preds.iter().enumerate() {
        for p in ps {
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str(&format!("[{p},{i}]"));
        }
    }
    out.push_str("]}\n");
    let mut ncand = 0usize;
    // one replay, one candidate line; returns (its index in the hood, ok)
    let mut cand = |out: &mut String,
                    kind: char,
                    base: i64,
                    sw: i64,
                    steps: &[Stp]|
     -> (i64, bool) {
        let o = replay(d, &sm, steps);
        let idx = ncand;
        ncand += 1;
        out.push_str(&format!("{{\"t\":\"c\",\"h\":{id},\"k\":\"{kind}\",\"b\":{base},\"sw\":{sw},\"ok\":{},\"f\":{},\"w\":", o.faults == 0, o.faults));
        write_json_nums(out, o.wrong.iter().copied());
        out.push_str(",\"o\":[");
        for (k, s) in steps.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            s.json(out);
        }
        out.push_str("]}\n");
        (idx as i64, o.faults == 0)
    };
    let to_steps = |o: &[usize]| -> Vec<Stp> { o.iter().map(|n| pr.nodes[*n].clone()).collect() };
    // a pair line: cells (Place nodes only) x, y, g = 1: x before y is the good order, 2: no difference
    let pair = |out: &mut String, x: usize, y: usize, g: u8, via: char| {
        if let (Stp::Place(a), Stp::Place(b)) = (&pr.nodes[x], &pr.nodes[y]) {
            out.push_str(&format!(
                "{{\"t\":\"p\",\"h\":{id},\"x\":{a},\"y\":{b},\"g\":{g},\"via\":\"{via}\"}}\n"
            ));
        }
    };
    if cfg.hand {
        cand(&mut out, 'h', -1, -1, &hand_steps(&bp, &sm));
    }
    // (candidate index, order, ok)
    let mut bases: Vec<(i64, Vec<usize>, bool)> = Vec::new();
    for _round in 0..2 {
        for _ in 0..cfg.bases {
            let ord = pr.topo(|r| rng.below(r.len()));
            let (idx, ok) = cand(&mut out, 'r', -1, -1, &to_steps(&ord));
            bases.push((idx, ord, ok));
        }
        if bases.iter().any(|b| b.2) && bases.iter().any(|b| !b.2) {
            break;
        }
    }
    let oks: Vec<usize> = (0..bases.len()).filter(|i| bases[*i].2).collect();
    let fails: Vec<usize> = (0..bases.len()).filter(|i| !bases[*i].2).collect();
    if !oks.is_empty() && !fails.is_empty() {
        for _ in 0..cfg.paths {
            let (f, o) = (fails[rng.below(fails.len())], oks[rng.below(oks.len())]);
            let sw = path_swaps(&bases[f].1, &bases[o].1);
            let (mut lo, mut hi) = (0usize, sw.len());
            let at = |k: usize| -> Vec<usize> {
                let mut ord = bases[f].1.clone();
                for j in &sw[..k] {
                    ord.swap(*j, *j + 1);
                }
                ord
            };
            while hi - lo > 1 {
                let mid = (lo + hi) / 2;
                let (_, ok) = cand(&mut out, 's', bases[f].0, mid as i64, &to_steps(&at(mid)));
                if ok {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            if hi == lo + 1 {
                // order `lo` fails, order `hi` passes: swap number `lo` made the difference
                let ord = at(lo);
                let j = sw[lo];
                pair(&mut out, ord[j + 1], ord[j], 1, 'p');
            }
        }
        // near adjacent swaps of passing orders: a flip is a label (the base's order is the good one), no flip a tie
        for &bi in &oks {
            let ord = &bases[bi].1;
            let cands: Vec<usize> = (0..ord.len().saturating_sub(1))
                .filter(|j| {
                    let (x, y) = (ord[*j], ord[*j + 1]);
                    !pr.preds[y].contains(&x) && matches!((&pr.nodes[x], &pr.nodes[y]), (Stp::Place(a), Stp::Place(b)) if h.cheb(*a, *b) <= SWAP_NEAR)
                })
                .collect();
            for _ in 0..cfg.swaps {
                if cands.is_empty() {
                    break;
                }
                let j = cands[rng.below(cands.len())];
                let mut o2 = ord.clone();
                o2.swap(j, j + 1);
                let (_, ok) = cand(&mut out, 's', bases[bi].0, j as i64, &to_steps(&o2));
                pair(&mut out, ord[j], ord[j + 1], if ok { 2 } else { 1 }, 's');
            }
        }
        // temp variants: one temporary block put at an air cell beside a cell for a stretch of an order
        for _ in 0..cfg.temps {
            let ord = pr.topo(|r| rng.below(r.len()));
            let mut steps = to_steps(&ord);
            let ci = rng.below(sm.cells.len());
            let t = edges::add(sm.cells[ci], FACES[rng.below(6)]);
            if sm.at(t).is_some() || sm.derived.contains_key(&t) || sm.free.contains(&t) || t[1] < 0
            {
                continue;
            }
            let on = rng.below(steps.len() + 1);
            let off = on + rng.below(steps.len() + 1 - on);
            steps.insert(off, Stp::Untemp(t));
            steps.insert(on, Stp::Temp(t, "dirt"));
            cand(&mut out, 't', -1, -1, &steps);
        }
    }
    Some((pat_h, out, ncand))
}

struct Cfg {
    bases: usize,
    paths: usize,
    swaps: usize,
    temps: usize,
    hand: bool,
}

fn read_bp(f: &str) -> Result<Blueprint, String> {
    let buf = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
    crate::work::jobs::litematic::read(&buf, false).map_err(|e| format!("{f}: {e:?}"))
}

fn data_path(args: &[String]) -> String {
    opt(args, "--data")
        .map(str::to_string)
        .or_else(|| std::env::var("SIM_DATA").ok())
        .unwrap_or_else(|| "tools/sim/data/data-1.21.1.json".into())
}

fn run_gen(args: &[String]) -> Result<(), String> {
    let f = args.first().ok_or("mlrank-gen: blueprint")?;
    let out_path = opt(args, "--out").ok_or("mlrank-gen: --out FILE")?;
    let tag = opt(args, "--tag").unwrap_or("bp").to_string();
    let want_hoods: usize = num(args, "--hoods", 1000);
    let seed: u64 = num(args, "--seed", 1);
    let threads: usize = num(args, "--threads", 4);
    let cfg = Cfg {
        bases: num(args, "--bases", 4),
        paths: num(args, "--paths", 4),
        swaps: num(args, "--swaps", 2),
        temps: num(args, "--temps", 2),
        hand: num(args, "--hand", 1u8) == 1,
    };
    let bp = read_bp(f)?;
    let m = Model::new(&bp);
    // the hard cells by kind
    let mut by: Vec<Vec<u32>> = vec![Vec::new(); 21];
    for i in 0..m.cells.len() as u32 {
        if let Some(k) = hard_kind(&m, i) {
            by[k].push(i);
        }
    }
    let kinds: Vec<usize> = (0..21).filter(|k| !by[*k].is_empty()).collect();
    if kinds.is_empty() {
        return Err("no hard cells".into());
    }
    eprintln!(
        "mlrank-gen {tag}: {} cells, hard cells by kind {:?}",
        m.cells.len(),
        kinds
            .iter()
            .map(|k| (
                if *k == 20 {
                    "waterlogged"
                } else {
                    KIND_NAMES[*k]
                },
                by[*k].len()
            ))
            .collect::<Vec<_>>()
    );
    let file = Mutex::new(std::io::BufWriter::new(
        std::fs::File::create(out_path).map_err(|e| format!("{out_path}: {e}"))?,
    ));
    let seen: Mutex<HashSet<u64>> = Mutex::new(HashSet::new());
    // patterns of earlier runs (--skip a.jsonl,b.jsonl) are not made again
    for f in opt(args, "--skip")
        .unwrap_or("")
        .split(',')
        .filter(|f| !f.is_empty())
    {
        let text = std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?;
        let mut s = seen.lock().unwrap_or_else(|e| e.into_inner());
        for l in text.lines().filter(|l| l.starts_with("{\"t\":\"h\"")) {
            if let Some(i) = l.find("\"pat\":\"") {
                let rest = &l[i + 7..];
                if let Some(j) = rest.find('"') {
                    if let Ok(v) = u64::from_str_radix(&rest[..j], 16) {
                        s.insert(v);
                    }
                }
            }
        }
    }
    let accepted = AtomicUsize::new(0);
    let tries = AtomicUsize::new(0);
    let cands = AtomicUsize::new(0);
    let dp = data_path(args);
    let t0 = std::time::Instant::now(); // wall: the candidates-per-second report only
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| {
                let Ok(d) = Data::from_file(&dp) else {
                    eprintln!("mlrank-gen: cannot read {dp}");
                    return;
                };
                let d = Rc::new(d);
                loop {
                    let id = tries.fetch_add(1, Ordering::SeqCst);
                    if accepted.load(Ordering::SeqCst) >= want_hoods || id >= want_hoods * 30 {
                        break;
                    }
                    let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
                        ^ (id as u64).wrapping_mul(0x9E37_79B9));
                    let k = kinds[rng.below(kinds.len())];
                    let i = by[k][rng.below(by[k].len())];
                    let c = m.cells[i as usize];
                    let hid = id;
                    let Some((_, text, n)) = make_hood(&d, &m, c, hid, &tag, &cfg, &mut rng, &seen)
                    else {
                        continue;
                    };
                    if accepted.fetch_add(1, Ordering::SeqCst) >= want_hoods {
                        break;
                    }
                    cands.fetch_add(n, Ordering::SeqCst);
                    let _ = file
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .write_all(text.as_bytes());
                    let a = accepted.load(Ordering::SeqCst);
                    if a.is_multiple_of(200) {
                        let s = t0.elapsed().as_secs_f64();
                        eprintln!(
                            "  {a} hoods, {} candidates, {:.0} s, {:.1} candidates/s",
                            cands.load(Ordering::SeqCst),
                            s,
                            cands.load(Ordering::SeqCst) as f64 / s
                        );
                    }
                }
            });
        }
    });
    let _ = file.lock().unwrap_or_else(|e| e.into_inner()).flush();
    eprintln!("{}", prof());
    let s = t0.elapsed().as_secs_f64();
    let n = cands.load(Ordering::SeqCst);
    println!(
        "MLGEN {tag} hoods={} tries={} candidates={n} secs={s:.1} cand_per_s={:.1} threads={threads}",
        accepted.load(Ordering::SeqCst).min(want_hoods),
        tries.load(Ordering::SeqCst),
        n as f64 / s.max(1e-9)
    );
    Ok(())
}

// ------------------------------------------------------------------------------------------------------------------------------------
// the evaluation: model order vs random vs hand rules on held-out hoods
// ------------------------------------------------------------------------------------------------------------------------------------

/// `--hoods FILE`: lines `{"c":[x,y,z]}`; per hood: the model's order once, `--random` random orders and
/// the hand rules' order, each replayed; ok = no fault at all. Output lines `{"c":..,"model":bool,"rand":[bool..],"hand":bool}`.
fn run_eval(args: &[String]) -> Result<(), String> {
    let f = args.first().ok_or("mlrank-eval: blueprint")?;
    let hf = opt(args, "--hoods").ok_or("mlrank-eval: --hoods FILE")?;
    let ranker = Ranker::load(opt(args, "--model").ok_or("mlrank-eval: --model FILE")?)?;
    let out_path = opt(args, "--out").ok_or("mlrank-eval: --out FILE")?;
    let nrand: usize = num(args, "--random", 8);
    let temp: f32 = num(args, "--temp", 0.05);
    let threads: usize = num(args, "--threads", 4);
    let bp = read_bp(f)?;
    let m = Model::new(&bp);
    let text = std::fs::read_to_string(hf).map_err(|e| format!("{hf}: {e}"))?;
    let jobs: Vec<J> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| json::parse(l).ok())
        .collect();
    let next = AtomicUsize::new(0);
    let res: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());
    let dp = data_path(args);
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| {
                let Ok(d) = Data::from_file(&dp) else { return };
                let d = Rc::new(d);
                loop {
                    let k = next.fetch_add(1, Ordering::SeqCst);
                    let Some(j) = jobs.get(k) else { break };
                    let c = [j.get("c").at(0).i() as i32, j.get("c").at(1).i() as i32, j.get("c").at(2).i() as i32];
                                        let (h, bp) = Hood::around(&m, c);
                    let sm = Model::new(&bp);
                    let pr = Problem::new(&sm);
                    let ok = |o: &Outcome| o.faults == 0;
                    let steps = |o: &[usize]| -> Vec<Stp> { o.iter().map(|n| pr.nodes[*n].clone()).collect() };
                    let model_ok = ok(&replay(&d, &sm, &steps(&ranker.order(&h, &pr))));
                    let mut rng = Rng(0x5eed ^ (k as u64).wrapping_mul(0x9E37_79B9));
                    // K sampled proposals of the model (temperature `--temp`), each verified by the dry build
                    let model_k: Vec<bool> = (0..nrand).map(|_| ok(&replay(&d, &sm, &steps(&ranker.order_sample(&h, &pr, &mut rng, temp))))).collect();
                    let rand_ok: Vec<bool> = (0..nrand).map(|_| ok(&replay(&d, &sm, &steps(&pr.topo(|r| rng.below(r.len())))))).collect();
                    let hand_ok = ok(&replay(&d, &sm, &hand_steps(&bp, &sm)));
                    let line = format!(
                        "{{\"c\":[{},{},{}],\"model\":{model_ok},\"model_k\":[{}],\"rand\":[{}],\"hand\":{hand_ok}}}\n",
                        c[0], c[1], c[2],
                        model_k.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(","),
                        rand_ok.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(",")
                    );
                    res.lock().unwrap_or_else(|e| e.into_inner()).push((k, line));
                }
            });
        }
    });
    let mut r = res.into_inner().unwrap_or_default();
    r.sort();
    std::fs::write(out_path, r.into_iter().map(|(_, l)| l).collect::<String>())
        .map_err(|e| format!("{out_path}: {e}"))?;
    Ok(())
}

/// Dispatch of `aipbot sequence mlrank-gen|mlrank-eval|mlrank-dump`.
pub fn main(cmd: &str, args: &[String]) -> Result<(), String> {
    match cmd {
        "mlrank-gen" => run_gen(args),
        "mlrank-eval" => run_eval(args),
        "mlrank-dump" => run_dump(args),
        _ => Err("mlrank-gen|mlrank-eval|mlrank-dump".into()),
    }
}

/// `mlrank-dump <blueprint> --out FILE [--n 100]`: pair-feature samples with the model's logit for the cross-check with Python
/// (`--model FILE` adds the logit): lines `{"f":[NF numbers],"logit":x}` over hoods of the blueprint.
fn run_dump(args: &[String]) -> Result<(), String> {
    let f = args.first().ok_or("mlrank-dump: blueprint")?;
    let out_path = opt(args, "--out").ok_or("mlrank-dump: --out FILE")?;
    let n: usize = num(args, "--n", 100);
    let ranker = opt(args, "--model").map(Ranker::load).transpose()?;
    let bp = read_bp(f)?;
    let m = Model::new(&bp);
    let mut rng = Rng(7);
    let mut out = String::new();
    let hard: Vec<u32> = (0..m.cells.len() as u32)
        .filter(|i| hard_kind(&m, *i).is_some())
        .collect();
    for _ in 0..n {
        let c = m.cells[hard[rng.below(hard.len())] as usize];
        let (h, _) = Hood::around(&m, c);
        if h.cells.len() < 2 {
            continue;
        }
        let a = rng.below(h.cells.len());
        let b = (a + 1 + rng.below(h.cells.len() - 1)) % h.cells.len();
        let x = h.pair_features(a, b);
        let lg = ranker.as_ref().map_or(0.0, |r| r.logit(&x));
        out.push_str(&format!(
            "{{\"c\":[{},{},{}],\"a\":{a},\"b\":{b},\"f\":[{}],\"logit\":{lg}}}\n",
            c[0],
            c[1],
            c[2],
            x.iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    std::fs::write(out_path, out).map_err(|e| format!("{out_path}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::sequence::edges::tests::bp;

    fn data() -> Rc<Data> {
        Rc::new(
            Data::from_file(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tools/sim/data/data-1.21.1.json"
            ))
            .unwrap(),
        )
    }

    fn ci_build() -> Blueprint {
        let buf = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/CI-build.litematic"
        ))
        .unwrap();
        crate::work::jobs::litematic::read(&buf, false).unwrap()
    }

    #[test]
    fn mlrank_features_describe_the_cells() {
        let b = bp(&[
            ([5, 5, 5], "stone", &[]),
            ([5, 6, 5], "rail", &[("shape", "north_south")]),
            ([6, 5, 5], "observer", &[("facing", "up")]),
            (
                [5, 5, 6],
                "repeater",
                &[("facing", "north"), ("powered", "false")],
            ),
        ]);
        let m = Model::new(&b);
        let (h, sub) = Hood::around(&m, [5, 6, 5]);
        assert_eq!(h.cells.len(), 4);
        assert_eq!(Model::new(&sub).cells.len(), 4);
        let cen = &h.cells[h.center];
        assert_eq!(
            (cen.kind, cen.p),
            (1, [2, 2, 2]),
            "the rail is the centre of the box"
        );
        assert_eq!(cen.sub, 1, "north_south");
        let rail = h.center;
        let obs = h.cells.iter().position(|c| c.kind == 6).unwrap();
        let f = h.pair_features(obs, rail);
        assert_eq!(f.len(), NF);
        assert_eq!(f[6], 1.0, "observer is kind 6 as A");
        assert_eq!(f[NK + 1], 1.0, "rail is kind 1 as B");
        let o = 2 * NK;
        assert_eq!((f[o], f[o + 1], f[o + 2]), (-1.0, 1.0, 0.0), "B - A");
        assert_eq!(
            f[o + 5],
            1.0,
            "the observer faces up, the rail is up and beside: dot = 1"
        );
        assert_eq!(f[o + 27], 0.0);
        assert_eq!(f[o + 28], 1.0, "B is the centre");
        assert_eq!(f[o + 35 + 1], 1.0, "one rail in the box");
        assert!(h.pair_features(rail, obs) != f);
    }

    #[test]
    fn mlrank_orders_respect_hard_edges_and_the_dry_build_judges_them() {
        let d = data();
        let b = bp(&[([1, 0, 1], "stone", &[]), ([1, 1, 1], "sand", &[])]);
        let sm = Model::new(&b);
        let pr = Problem::new(&sm);
        let mut rng = Rng(3);
        for _ in 0..8 {
            let o = pr.topo(|r| rng.below(r.len()));
            let pos = |n: usize| o.iter().position(|x| *x == n).unwrap();
            for (i, ps) in pr.preds.iter().enumerate() {
                for p in ps {
                    assert!(pos(*p) < pos(i), "hard edge {p} -> {i} broken");
                }
            }
            let steps: Vec<Stp> = o.iter().map(|n| pr.nodes[*n].clone()).collect();
            let r = replay(&d, &sm, &steps);
            assert_eq!(
                r.faults, 0,
                "stone then sand is clean: {:?} {steps:?}",
                r.wrong
            );
        }
        // the sand first: it falls (no click faces judged here), the dry build sees it
        let bad = vec![
            Stp::Place(sm.at([1, 1, 1]).unwrap() as usize),
            Stp::Place(sm.at([1, 0, 1]).unwrap() as usize),
        ];
        assert!(replay(&d, &sm, &bad).faults > 0);
    }

    #[test]
    fn mlrank_path_swaps_walk_between_orders() {
        let (from, to) = (vec![3, 1, 4, 0, 2], vec![0, 1, 2, 3, 4]);
        let sw = path_swaps(&from, &to);
        let mut cur = from.clone();
        let mut seen = std::collections::HashSet::new();
        for j in &sw {
            assert!(
                seen.insert((cur[*j].min(cur[*j + 1]), cur[*j].max(cur[*j + 1]))),
                "each inverted pair is swapped once"
            );
            cur.swap(*j, *j + 1);
        }
        assert_eq!(cur, to);
        assert_eq!(sw.len(), 6, "the inversions of 3 1 4 0 2");
    }

    #[test]
    fn mlrank_generator_writes_parseable_lines() {
        let d = data();
        let b = ci_build();
        let m = Model::new(&b);
        let cfg = Cfg {
            bases: 3,
            paths: 2,
            swaps: 1,
            temps: 1,
            hand: true,
        };
        let mut made = 0;
        for (k, c) in m
            .cells
            .iter()
            .enumerate()
            .filter(|(i, _)| hard_kind(&m, *i as u32).is_some())
            .step_by(97)
            .take(4)
        {
            let mut rng = Rng(k as u64);
            let Some((_, text, n)) = make_hood(
                &d,
                &m,
                *c,
                k,
                "ci",
                &cfg,
                &mut rng,
                &Mutex::new(HashSet::new()),
            ) else {
                continue;
            };
            let lines: Vec<J> = text.lines().map(|l| json::parse(l).unwrap()).collect();
            assert_eq!(lines[0].get("t").s(), "h");
            let ncell = lines[0].get("cells").arr().len();
            let ncand = lines.iter().filter(|l| l.get("t").s() == "c").count();
            assert_eq!(ncand, n);
            for l in &lines {
                match l.get("t").s() {
                    "c" => assert!(l
                        .get("o")
                        .arr()
                        .iter()
                        .all(|s| s.i() < 2000 || !s.s().is_empty())),
                    "p" => assert!(
                        (l.get("x").i() as usize) < ncell
                            && (l.get("y").i() as usize) < ncell
                            && matches!(l.get("g").i(), 1 | 2)
                    ),
                    _ => {}
                }
            }
            made += 1;
        }
        assert!(made > 0);
    }

    /// The Python port (tools/order-ml/feat.py) and the exported model (tools/order-ml/train.py) against this file: features exactly, the
    /// framework's logit of the model to 1e-3, on the 100 samples tools/order-ml/model/agree.txt (pairs of CI-build neighbourhoods).
    #[test]
    fn mlrank_python_scores_agree() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/order-ml/model");
        let ranker = Ranker::load(&format!("{dir}/order-rank.json")).unwrap();
        let m = Model::new(&ci_build());
        let text = std::fs::read_to_string(format!("{dir}/agree.txt")).unwrap();
        let mut n = 0;
        let mut worst = 0f32;
        for l in text.lines() {
            let j = json::parse(l).unwrap();
            let c = [
                j.get("c").at(0).i() as i32,
                j.get("c").at(1).i() as i32,
                j.get("c").at(2).i() as i32,
            ];
            let (h, _) = Hood::around(&m, c);
            let (a, b) = (j.get("a").i() as usize, j.get("b").i() as usize);
            let f = h.pair_features(a, b);
            for (k, x) in j.get("f").arr().iter().enumerate() {
                assert_eq!(f[k], x.f() as f32, "feature {k} of {c:?} {a}->{b}");
            }
            let lg = ranker.logit(&f);
            worst = worst.max((lg - j.get("logit").f() as f32).abs());
            assert!(
                (lg - j.get("logit").f() as f32).abs() < 1e-3,
                "logit {lg} vs {} at {c:?}",
                j.get("logit").f()
            );
            n += 1;
        }
        assert_eq!(n, 100);
        eprintln!("mlrank: {n} samples agree, worst logit difference {worst:.2e}");
    }

    #[test]
    fn mlrank_model_order_is_topological() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/order-ml/model");
        let ranker = Ranker::load(&format!("{dir}/order-rank.json")).unwrap();
        let m = Model::new(&ci_build());
        let c = m
            .cells
            .iter()
            .copied()
            .find(|c| m.at(*c).is_some_and(|i| m.name(i) == "sticky_piston"))
            .unwrap();
        let (h, bp) = Hood::around(&m, c);
        let sm = Model::new(&bp);
        let pr = Problem::new(&sm);
        let o = ranker.order(&h, &pr);
        assert_eq!(o.len(), pr.nodes.len());
        let pos = |n: usize| o.iter().position(|x| *x == n).unwrap();
        for (i, ps) in pr.preds.iter().enumerate() {
            for p in ps {
                assert!(pos(*p) < pos(i));
            }
        }
        assert_eq!(o, ranker.order(&h, &pr), "deterministic");
    }
}
