//! The plan file. Version 1 (`aipbot sequence static --out`): per area an ordered queue of steps, each with its click face and the
//! other areas' queue positions it waits for. Version 2 (`aipbot sequence plan --bots N --out`, the owner's pipeline of 2026-12-12):
//! the same plus, per step, the stance (the feet cell the bot stands in when it does the step), one area per bot, and a stats trailer
//! per area. Text, one step per line, so a 400k-step plan is a few MB and diffs read well.
//!
//! ```text
//! AIPORDER 1 | AIPORDER 2
//! size <sx> <sy> <sz>                   blueprint box; cells are blueprint coordinates (x, y, z), y 0 = the layer on the ground
//! bots <N>                              (version 2 only) the number of bots = areas
//! summary cells=<N> areas=<A> steps=<S> temps=<T> unordered=<U> seam=<K> ...
//! temp_block <name>                     what a temporary block (T/U) is made of; temporary rails (R/Q) are minecraft:rail
//! area <a> <n> <x0> <z0> <x1> <z1>      then the area's n steps in order (its footprint box, inclusive)
//! <K> <x> <y> <z> <face> [<b>:<i>,...]  (version 1) K: P place (a waterlogged block without its water), B bucket (a fluid source,
//!                                       or the water of a waterlogged block), F fill (the blueprint's items into the container),
//!                                       T temporary block, U remove it, R temporary rail, Q remove it.
//!                                       face: the FACES index (0 down 1 up 2 north 3 south 4 west 5 east) from the cell toward the
//!                                       block it is clicked on (0 on the bottom layer = the ground), '-' none (fill, removals,
//!                                       a cell placed without a click: `unordered`).
//!                                       b:i: this step waits until area b has done its steps 0..=i (cross-area dependencies only;
//!                                       inside an area the queue order is the order).
//! <K> <x> <y> <z> <face> <sx> <sy> <sz> [<b>:<i>,...]
//!                                       (version 2) as version 1, plus the stance: the feet cell (sx, sy, sz) the bot stands in.
//!                                       The bot's eye is at (sx + 0.5, sy + 1.62, sz + 0.5); the clicked point (the centre of the
//!                                       face between the cell and its click neighbour, or the cell's centre for F, U, Q and '-') is
//!                                       within `stance::REACH` = 4.4 of it, on the cell's side of the face, and no standing block of
//!                                       the area's own order lies on the line between them. The stance is standable at that point of
//!                                       the area's order: feet and head cells free (or passable: wire, rails, torches ...), on the
//!                                       ground (sy = 0: the ground is flat at y = -1 under and around the box) or on a standing block
//!                                       of the same area (or one of its temporary blocks). Conventions for the plan's own
//!                                       temporaries (`stance::sequence`):
//!                                         T whose stance equals its cell: a pillar block, placed by jumping and placing under the
//!                                           feet (face 0); the bot then stands on it (feet one higher);
//!                                         U whose stance is the cell above it: digging down the block the bot stands on (the
//!                                           pillar is taken down from the top before the bot leaves the column).
//!                                       F, U and Q (removals) click the block itself (face '-').
//! stats steps=<S> stances=<T> walk=<W> difficulty=<D>
//!                                       (version 2) after each area's steps: S steps, T stances (runs of equal consecutive stances),
//!                                       W the sum of the Euclidean distances between consecutive stances (blocks, 1 decimal), D the
//!                                       area's expected seconds (`difficulty`: steps plus 0.25 s per block walked, 1 decimal).
//! end
//! ```
//! Lines starting with '#' are comments. A reader must reject another version (this one reads 1 and 2).

use super::areas::Areas;
use super::edges::{Cell, Graph, Model, Step};
use super::static_order::{Click, Order};
use std::fmt::Write as _;

pub const VERSION: u32 = 2;

/// Per area of a version 2 file: the stats trailer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaStats {
    pub steps: usize,
    pub stances: usize,
    pub walk: f64,
    /// seconds: the steps' `difficulty::step_secs` plus `difficulty::WALK` per block walked
    pub difficulty: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FStep {
    pub kind: char,
    pub c: Cell,
    pub face: Option<u8>,
    pub deps: Vec<(u16, u32)>,
    /// version 2: the feet cell the bot stands in for this step
    pub stance: Option<Cell>,
}

#[derive(Clone, Debug, Default)]
pub struct PlanFile {
    /// 1 or 2 (0 = 1)
    pub version: u32,
    /// version 2: the number of bots
    pub bots: usize,
    /// version 2: per area its stats trailer
    pub stats: Vec<AreaStats>,
    pub size: [i32; 3],
    pub temp_block: String,
    pub summary: String,
    pub areas: Vec<Vec<FStep>>,
}

pub fn steps_of(m: &Model, g: &Graph, o: &Order, a: &Areas) -> Vec<Vec<FStep>> {
    a.queues
        .iter()
        .map(|q| {
            q.iter()
                .map(|&s| {
                    let (kind, c) = match g.nodes[s as usize] {
                        Step::Place(i) => ('P', m.cells[i as usize]),
                        Step::Bucket(i) => ('B', m.cells[i as usize]),
                        Step::Fill(i) => ('F', m.cells[i as usize]),
                        Step::Temp(c, rail) => (if rail { 'R' } else { 'T' }, c),
                        Step::Untemp(c, rail) => (if rail { 'Q' } else { 'U' }, c),
                        Step::Gate => ('G', [0, 0, 0]),
                    };
                    let face = match o.click.get(s as usize) {
                        Some(Click::Face(f)) => Some(*f),
                        _ => None,
                    };
                    FStep {
                        kind,
                        c,
                        face,
                        deps: a.deps[s as usize].clone(),
                        stance: None,
                    }
                })
                .collect()
        })
        .collect()
}

pub fn write(p: &PlanFile) -> String {
    let mut s = String::with_capacity(p.areas.iter().map(Vec::len).sum::<usize>() * 20 + 256);
    let v2 = p.version >= 2;
    let _ = writeln!(s, "AIPORDER {}", if v2 { 2 } else { 1 });
    let _ = writeln!(s, "size {} {} {}", p.size[0], p.size[1], p.size[2]);
    if v2 {
        let _ = writeln!(s, "bots {}", p.bots);
    }
    let _ = writeln!(s, "summary {}", p.summary);
    let _ = writeln!(s, "temp_block {}", p.temp_block);
    for (k, q) in p.areas.iter().enumerate() {
        let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for st in q {
            x0 = x0.min(st.c[0]);
            z0 = z0.min(st.c[2]);
            x1 = x1.max(st.c[0]);
            z1 = z1.max(st.c[2]);
        }
        let _ = writeln!(s, "area {k} {} {x0} {z0} {x1} {z1}", q.len());
        for st in q {
            let f = st.face.map_or("-".to_string(), |f| f.to_string());
            let _ = write!(s, "{} {} {} {} {f}", st.kind, st.c[0], st.c[1], st.c[2]);
            if v2 {
                let t = st.stance.unwrap_or(st.c);
                let _ = write!(s, " {} {} {}", t[0], t[1], t[2]);
            }
            if !st.deps.is_empty() {
                let d: Vec<String> = st.deps.iter().map(|(b, i)| format!("{b}:{i}")).collect();
                let _ = write!(s, " {}", d.join(","));
            }
            s.push('\n');
        }
        if v2 {
            let a = p.stats.get(k).cloned().unwrap_or_default();
            let _ = writeln!(
                s,
                "# stats steps={} stances={} walk={:.1} difficulty={:.1}",
                a.steps, a.stances, a.walk, a.difficulty
            );
        }
    }
    s.push_str("end\n");
    s
}

pub fn read(text: &str) -> Result<PlanFile, String> {
    let mut p = PlanFile::default();
    // `# stats ...` (the per-area trailer, a comment so the executor's reader `build/line/plan.rs` skips it) is read; other comments are not
    let mut lines = text
        .lines()
        .map(|l| {
            l.strip_prefix("# stats ")
                .map_or(l, |r| &l[l.len() - r.len() - 6..])
        })
        .filter(|l| !l.starts_with('#'));
    p.version = match lines.next() {
        Some("AIPORDER 1") => 1,
        Some("AIPORDER 2") => 2,
        other => return Err(format!("not an AIPORDER 1 or 2 file: {other:?}")),
    };
    let v2 = p.version == 2;
    let mut ended = false;
    for l in lines {
        let w: Vec<&str> = l.split_whitespace().collect();
        let num = |k: usize| -> Result<i32, String> {
            w.get(k)
                .and_then(|v| v.parse().ok())
                .ok_or_else(|| format!("bad line: {l}"))
        };
        match w.first().copied() {
            Some("size") => p.size = [num(1)?, num(2)?, num(3)?],
            Some("bots") if v2 => p.bots = num(1)? as usize,
            Some("stats") if v2 => {
                let mut a = AreaStats::default();
                for kv in &w[1..] {
                    let (k, v) = kv
                        .split_once('=')
                        .ok_or_else(|| format!("bad stats: {l}"))?;
                    let bad = || format!("bad stats: {l}");
                    match k {
                        "steps" => a.steps = v.parse().map_err(|_| bad())?,
                        "stances" => a.stances = v.parse().map_err(|_| bad())?,
                        "walk" => a.walk = v.parse().map_err(|_| bad())?,
                        "difficulty" => a.difficulty = v.parse().map_err(|_| bad())?,
                        _ => {}
                    }
                }
                p.stats.push(a);
            }
            Some("summary") => p.summary = w[1..].join(" "),
            Some("temp_block") => p.temp_block = w.get(1).unwrap_or(&"dirt").to_string(),
            Some("area") => p.areas.push(Vec::new()),
            Some("end") => ended = true,
            Some(k) if k.len() == 1 => {
                let kind = k.chars().next().unwrap_or('?');
                let face = match w.get(4) {
                    Some(&"-") | None => None,
                    Some(f) => Some(f.parse::<u8>().map_err(|_| format!("bad face: {l}"))?),
                };
                let (stance, dk) = if v2 {
                    (Some([num(5)?, num(6)?, num(7)?]), 8)
                } else {
                    (None, 5)
                };
                let mut deps = Vec::new();
                if let Some(d) = w.get(dk) {
                    for x in d.split(',') {
                        let (b, i) = x.split_once(':').ok_or_else(|| format!("bad dep: {l}"))?;
                        deps.push((
                            b.parse().map_err(|_| format!("bad dep: {l}"))?,
                            i.parse().map_err(|_| format!("bad dep: {l}"))?,
                        ));
                    }
                }
                let q = p.areas.last_mut().ok_or("a step before any area")?;
                q.push(FStep {
                    kind,
                    c: [num(1)?, num(2)?, num(3)?],
                    face,
                    deps,
                    stance,
                });
            }
            _ => return Err(format!("bad line: {l}")),
        }
    }
    if !ended {
        return Err("plan file cut off (no `end`)".into());
    }
    Ok(p)
}
