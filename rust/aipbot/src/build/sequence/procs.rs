//! The procedure registry (docs/proposed/build-order/unit-procs-repair.md, TASK-20261212-097): for every hard cell of a blueprint (a rail
//! that is not a plain straight track, an observer, a piston, a hopper, a diode, a waterlogged block) the canonical local pattern around it
//! (the wanted states of its 3x3x3 neighbourhood, the same under rotation and mirroring; a pattern with a rail in it keeps its frame) maps to a verified step sequence (places, buckets,
//! temporary blocks and rails on and off, click faces) that produces exactly that pattern. A miss is solved by a bounded breadth-first
//! search over candidates (orders of the cells, then one, then two temporaries), each checked on the micro-simulator: the Rust server's
//! block-update logic (`dry::Dry`) in a world holding only the neighbourhood. The first candidate whose end state equals the target is
//! registered. A registered procedure that fails with the cells the plan puts there before it (radius `CTX`) is searched again in that
//! context and the corrected version replaces it.
//!
//! Learning hook: every candidate tried is logged (`log_line`: pattern, kind, level, features, steps, outcome) for a ranking policy the PC
//! trains later; until then candidates of one level are ordered by the success rate of their features in that log (`Stats`).
//!
//! Registry file (`AIPPROCS 1`, `rust/aipbot/data/procs.txt` for the generic vanilla patterns):
//! ```text
//! AIPPROCS 1
//! pattern <kind> ground <dy|-> cells <n> checks <c> ctx <0|1>   the canonical frame: hard cell at 0 0 0; ground = the relative y of the
//!                                                               stone under blueprint y 0 when it is next to the box, '-' none
//! c <dx> <dy> <dz> <state>                                      n target cells
//! a <dx> <dy> <dz> <state>                                      anchors: blueprint cells outside the box it stands or hangs on
//!                                                               (standing before it, judged to stay)
//! x <dx> <dy> <dz> <state>                                      a context variant only: the cells standing first it is for
//! s <K> <dx> <dy> <dz> <face>                                   the steps: K = P place, N/E place a rail looking north_south /
//!                                                               east_west (W: across its own axis, only inside a search), B bucket,
//!                                                               T/U temporary block on/off, R/Q temporary rail on/off, X break;
//!                                                               face = FACES index toward the clicked block, '-' none
//! end
//! ```

use super::dry::{self, Dry, Want};
use super::edges::{self, add, face_of, Cell, Model, FACES};
use crate::build::state as S;
use crate::work::jobs::blueprint::{mirror_props, rotate_props, Blueprint, BpBlock, PState};
use forgeaip_sim::data::Data;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::rc::Rc;

/// The pattern's neighbourhood: cells within this Chebyshev distance of the hard cell.
pub const RADIUS: i32 = 1;
/// The larger neighbourhood a registered procedure is checked in (cells the plan places before it).
pub const CTX: i32 = 2;
/// At most this many target cells per pattern (the nearest; plain blocks off the hard cell's faces go first).
pub const MAX_CELLS: usize = 12;
/// Different contexts a pattern is checked in per blueprint run.
pub const CTX_SAMPLES: usize = 8;
/// Default micro-simulations per pattern.
pub const BUDGET: usize = 1500;
pub const VERSION: u32 = 1;

// ------------------------------------------------------------------------------------------------ steps and transforms

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PStep {
    /// P place, W place a rail looking across, N/E place a rail looking north_south / east_west (absolute), B bucket, T/U temporary block on/off, R/Q temporary rail on/off, X break
    pub k: char,
    pub c: Cell,
    pub face: Option<u8>,
}

impl PStep {
    pub fn new(k: char, c: Cell) -> PStep {
        PStep { k, c, face: None }
    }
    pub fn text(&self) -> String {
        format!(
            "{} {} {} {} {}",
            self.k,
            self.c[0],
            self.c[1],
            self.c[2],
            self.face.map_or("-".into(), |f| f.to_string())
        )
    }
    fn short(&self) -> String {
        format!(
            "{}{},{},{}/{}",
            self.k,
            self.c[0],
            self.c[1],
            self.c[2],
            self.face.map_or("-".into(), |f| f.to_string())
        )
    }
}

/// A horizontal symmetry: mirror x (east <-> west) first, then `q` quarter turns clockwise seen from above.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Tf {
    pub q: u8,
    pub mx: bool,
}

impl Tf {
    pub fn all() -> impl Iterator<Item = Tf> {
        (0..8u8).map(|i| Tf {
            q: i % 4,
            mx: i >= 4,
        })
    }
    pub fn pos(&self, c: Cell) -> Cell {
        let [mut x, y, mut z] = c;
        if self.mx {
            x = -x;
        }
        for _ in 0..self.q {
            // north (0,-1) -> east (1,0): (x, z) -> (-z, x)
            (x, z) = (-z, x);
        }
        [x, y, z]
    }
    /// The inverse position map.
    pub fn inv(&self, c: Cell) -> Cell {
        let [mut x, y, mut z] = c;
        for _ in 0..self.q {
            (x, z) = (z, -x);
        }
        if self.mx {
            x = -x;
        }
        [x, y, z]
    }
    pub fn spec(&self, spec: &str) -> String {
        if spec == FREE {
            return spec.to_string();
        }
        let (n, mut p) = dry::parse_spec(spec);
        if self.mx {
            p = mirror_props(&n, &p, 'x');
        }
        if self.q > 0 {
            p = rotate_props(&n, &p, self.q as u32);
        }
        S::str_of(&n, &p)
    }
    fn face(f: Option<u8>, map: impl Fn(Cell) -> Cell) -> Option<u8> {
        f.and_then(|f| face_of(map(FACES[f as usize])).map(|g| g as u8))
    }
    /// A rail's look is an absolute axis (`N` north_south, `E` east_west): a quarter turn swaps them.
    fn kind(&self, k: char) -> char {
        match (k, self.q % 2) {
            ('N', 1) => 'E',
            ('E', 1) => 'N',
            _ => k,
        }
    }
    pub fn step(&self, s: &PStep) -> PStep {
        PStep {
            k: self.kind(s.k),
            c: self.pos(s.c),
            face: Self::face(s.face, |d| self.pos(d)),
        }
    }
    pub fn step_inv(&self, s: &PStep) -> PStep {
        PStep {
            k: self.kind(s.k),
            c: self.inv(s.c),
            face: Self::face(s.face, |d| self.inv(d)),
        }
    }
}

// ------------------------------------------------------------------------------------------------ patterns

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub kind: String,
    /// relative to the hard cell, the full wanted state; sorted
    pub cells: Vec<(Cell, String)>,
    /// relative y of the ground (the stone under blueprint y 0) when it touches the box
    pub ground: Option<i32>,
    /// blueprint cells outside the box the pattern stands or hangs on (under its bottom layer, what an attached cell hangs on, the side
    /// and top neighbours of a cell with nothing under it): standing before it, never placed by it, judged to stay
    pub anchors: Vec<(Cell, String)>,
}

impl Pattern {
    pub fn key(&self) -> String {
        let mut s = format!(
            "{} g{} ",
            self.kind,
            self.ground.map_or("-".into(), |g| g.to_string())
        );
        for (c, st) in &self.cells {
            let _ = write!(s, "{},{},{}={};", c[0], c[1], c[2], st);
        }
        if !self.anchors.is_empty() {
            s.push_str(" on ");
            for (c, st) in &self.anchors {
                let _ = write!(s, "{},{},{}={};", c[0], c[1], c[2], st);
            }
        }
        s
    }
    /// The same pattern seen through `tf`.
    pub fn map(&self, tf: Tf) -> Pattern {
        let mut cells: Vec<(Cell, String)> = self
            .cells
            .iter()
            .map(|(c, s)| (tf.pos(*c), tf.spec(s)))
            .collect();
        cells.sort();
        let mut anchors: Vec<(Cell, String)> = self
            .anchors
            .iter()
            .map(|(c, s)| (tf.pos(*c), tf.spec(s)))
            .collect();
        anchors.sort();
        Pattern {
            kind: self.kind.clone(),
            cells,
            ground: self.ground,
            anchors,
        }
    }
    /// The canonical form and the transform from this frame to it (the least key of the eight symmetries).
    /// A pattern with a rail in it (cell or anchor) keeps its frame: vanilla updates the neighbours of a placed rail in a fixed direction order (west, east, north,
    /// south), so a track that comes out right in one frame comes out differently turned or mirrored (a corner next to the open end of
    /// a parallel track bends one of them in one frame only).
    pub fn canonical(&self) -> (Pattern, Tf) {
        let has_rail = |l: &[(Cell, String)]| {
            l.iter()
                .any(|t| t.1.split('[').next().is_some_and(|n| n.ends_with("rail")))
        };
        if self.kind == "rail" || has_rail(&self.cells) || has_rail(&self.anchors) {
            return (self.clone(), Tf::default());
        }
        let mut best: Option<(String, Pattern, Tf)> = None;
        for tf in Tf::all() {
            let p = self.map(tf);
            let k = p.key();
            if best.as_ref().is_none_or(|b| k < b.0) {
                best = Some((k, p, tf));
            }
        }
        let (_, p, tf) = best.expect("eight transforms");
        (p, tf)
    }
}

fn reactive(n: &str) -> bool {
    const R: [&str; 24] = [
        "rail",
        "redstone",
        "piston",
        "observer",
        "hopper",
        "repeater",
        "comparator",
        "lever",
        "button",
        "torch",
        "lamp",
        "water",
        "lava",
        "door",
        "gate",
        "note_block",
        "dispenser",
        "dropper",
        "tnt",
        "target",
        "pressure_plate",
        "tripwire",
        "sculk",
        "bell",
    ];
    R.iter().any(|r| n.contains(r)) || edges::needs_under(n)
}

/// A block whose order among its neighbours does not matter by itself (no shape, no power, no support, no attachment).
pub fn plain(name: &str, spec: &str) -> bool {
    !reactive(name) && !spec.contains("waterlogged=true")
}

/// The kind of a hard cell, or None for a cell any order places right.
pub fn hard_kind(m: &Model, i: u32) -> Option<&'static str> {
    let n = m.name(i);
    if m.logged(i) {
        return Some("waterlogged");
    }
    if super::super::rails::is_rail(n) {
        let c = m.cells[i as usize];
        let shape = m.prop(i, "shape").unwrap_or("north_south");
        if shape != "north_south" && shape != "east_west" {
            return Some("rail");
        }
        let links = super::super::rails::links(c, shape);
        // a straight rail with another rail beside it that is not on its own track: parallel tracks bend into each other
        for dx in -1..=1 {
            for dz in -1..=1 {
                for dy in -1..=1 {
                    let q = [c[0] + dx, c[1] + dy, c[2] + dz];
                    if q == c || links.iter().any(|l| l[0] == q[0] && l[2] == q[2]) {
                        continue;
                    }
                    if (dx == 0 || dz == 0)
                        && m.at(q)
                            .is_some_and(|j| super::super::rails::is_rail(m.name(j)))
                    {
                        return Some("rail");
                    }
                }
            }
        }
        return None;
    }
    match n {
        "observer" => Some("observer"),
        "piston" | "sticky_piston" => Some("piston"),
        "hopper" if m.prop(i, "facing") != Some("down") => Some("hopper"),
        "repeater" | "comparator" => Some("diode"),
        _ => None,
    }
}

/// The pattern around cell `i` in the blueprint's frame (relative to the cell), its neighbourhood of `radius`.
pub fn pattern_at(m: &Model, i: u32, kind: &str, radius: i32) -> Pattern {
    let o = m.cells[i as usize];
    let mut cells: Vec<(i32, bool, Cell, String)> = Vec::new();
    for dx in -radius..=radius {
        for dy in -radius..=radius {
            for dz in -radius..=radius {
                let q = [o[0] + dx, o[1] + dy, o[2] + dz];
                if m.free.contains(&q) || m.derived.contains_key(&q) {
                    // a piston head, flowing water: the world makes them; never placed, never judged
                    cells.push((0, false, [dx, dy, dz], FREE.into()));
                    continue;
                }
                let Some(j) = m.at(q) else { continue };
                let w = &m.want[j as usize];
                let far = dx.abs() + dy.abs() + dz.abs();
                let pl = plain(&w.name, &w.spec) && far > 1;
                cells.push((far, pl, [dx, dy, dz], w.spec.clone()));
            }
        }
    }
    // keep the nearest, plain blocks off the faces last
    cells.sort_by_key(|(far, pl, c, _)| (*pl, *far, *c));
    cells.truncate(MAX_CELLS);
    let mut cells: Vec<(Cell, String)> = cells.into_iter().map(|(_, _, c, s)| (c, s)).collect();
    cells.sort();
    let mut anchors: Vec<(Cell, String)> = Vec::new();
    let kept: HashSet<Cell> = cells.iter().map(|t| t.0).collect();
    for (r, spec) in &cells {
        if spec == FREE {
            continue;
        }
        let q = add(o, *r);
        let below = add(q, [0, -1, 0]);
        let mut on: Vec<Cell> = vec![below];
        if let Some(a) = m.at(q).and_then(|j| edges::attached_to(m, j)) {
            on.push(a);
        }
        if let Some(a) = m.at(q).and_then(|j| uphill_of(m, j)) {
            on.push(a);
        }
        // a cell with nothing under it is clicked on a side (or the cell above): those outside the box stand first
        if m.at(below).is_none() {
            on.extend(FACES.iter().skip(1).map(|f| add(q, *f)));
        }
        // a cell clicked only on certain faces (a hopper on its output, a log on its axis) with none of them in the box: those
        if let Some(j) = m.at(q) {
            let mask = edges::click_mask(m, j);
            let faces: Vec<Cell> = (0..6)
                .filter(|f| mask & (1 << f) != 0)
                .map(|f| add(q, FACES[f]))
                .collect();
            let rel = |a: Cell| [a[0] - o[0], a[1] - o[1], a[2] - o[2]];
            if !faces
                .iter()
                .any(|a| kept.contains(&rel(*a)) && m.at(*a).is_some())
            {
                on.extend(faces);
            }
        }
        for a in on {
            let ra = [a[0] - o[0], a[1] - o[1], a[2] - o[2]];
            // a cell of the box that the cap dropped is an anchor too: what the pattern stands on stays in the micro world
            if kept.contains(&ra) || anchors.iter().any(|t| t.0 == ra) {
                continue;
            }
            if let Some(j) = m.at(a) {
                anchors.push((ra, m.place_spec[j as usize].clone()));
            }
        }
    }
    // the rails a rail of the box links to outside it (a slope's upper neighbour, the next rail of a run): they stand before the pattern
    // and are not judged for their shape
    let mut linked: Vec<Cell> = Vec::new();
    for (r, spec) in &cells {
        if !is_rail_spec(spec) {
            continue;
        }
        for l in super::super::rails::links(*r, &shape_of(spec).unwrap_or_default()) {
            let a = add(o, l);
            if !kept.contains(&l) && !anchors.iter().any(|t| t.0 == l) && !linked.contains(&l) {
                if let Some(j) = m.at(a) {
                    if super::super::rails::is_rail(m.name(j)) {
                        linked.push(l);
                        anchors.push((l, m.place_spec[j as usize].clone()));
                    }
                }
            }
        }
    }
    add_supports(m, o, &mut anchors, &|r| kept.contains(&r));
    // the plan puts fluids last (a bucket after everything it would flow over): a fluid standing from the start would run into the
    // cells the pattern is about to fill, and nothing is clicked on or held up by it
    anchors.retain(|t| {
        !matches!(
            dry::parse_spec(&t.1).0.as_str(),
            "water" | "lava" | "bubble_column"
        )
    });
    anchors.sort();
    Pattern {
        kind: kind.to_string(),
        cells,
        anchors,
        ground: if o[1] <= radius {
            Some(-o[1] - 1)
        } else {
            None
        },
    }
}

/// The block an ascending rail leans on: the cell on its uphill side, which must be solid or the rail pops at the first update.
pub fn uphill_of(m: &Model, i: u32) -> Option<Cell> {
    let n = m.name(i);
    if !super::super::rails::is_rail(n) {
        return None;
    }
    let d = match m.prop(i, "shape")? {
        "ascending_east" => [1, 0, 0],
        "ascending_west" => [-1, 0, 0],
        "ascending_north" => [0, 0, -1],
        "ascending_south" => [0, 0, 1],
        _ => return None,
    };
    Some(add(m.cells[i as usize], d))
}

/// The `shape` of a rail's state.
pub fn shape_of(spec: &str) -> Option<String> {
    let (_, p) = dry::parse_spec(spec);
    p.into_iter().find(|(k, _)| k == "shape").map(|t| t.1)
}

pub fn is_rail_spec(spec: &str) -> bool {
    super::super::rails::is_rail(&dry::parse_spec(spec).0)
}

/// The blocks the cells of `list` (relative to `o`, with their states) stand or hang on, followed down: a rail on a rail on a floor, a
/// torch on its post. The micro world sets them before anything runs and the first neighbour update pops a cell that has lost its
/// support, so a support the box left out would be judged as a fault of the procedure. `known(r)`: already a cell of the case.
pub fn add_supports(
    m: &Model,
    o: Cell,
    list: &mut Vec<(Cell, String)>,
    known: &dyn Fn(Cell) -> bool,
) {
    let mut i = 0;
    while i < list.len() && list.len() < 4 * MAX_CELLS {
        let a = add(o, list[i].0);
        i += 1;
        let Some(j) = m.at(a) else { continue };
        let mut on: Vec<Cell> = Vec::new();
        if edges::needs_under(m.name(j)) {
            on.push(add(a, [0, -1, 0]));
        }
        on.extend(edges::attached_to(m, j));
        on.extend(uphill_of(m, j));
        for b in on {
            let r = [b[0] - o[0], b[1] - o[1], b[2] - o[2]];
            if known(r) || list.iter().any(|t| t.0 == r) {
                continue;
            }
            if let Some(k) = m.at(b) {
                list.push((r, m.place_spec[k as usize].clone()));
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ the micro-simulator

/// The state written for a cell the world makes (a piston head, flowing water): not placed, not judged.
pub const FREE: &str = "minecraft:free";

/// One check's world: target cells (placed by the steps), context cells (standing before), the ground.
#[derive(Clone, Debug)]
pub struct Case {
    /// (relative cell, wanted, place spec, click mask, waterlogged)
    pub cells: Vec<(Cell, Want, String, u8, bool)>,
    /// (relative cell, the state it stands in at the start, the state it must hold at the end)
    pub context: Vec<(Cell, String, Want)>,
    /// cells the world makes (piston heads, flowing water): whatever they end as is no fault
    pub free: Vec<Cell>,
    /// target cells standing at the start in this state (repair: the wrong ones), set before the prefix
    pub initial: Vec<(Cell, String)>,
    /// steps run before every candidate (repair: the breaks)
    pub prefix: Vec<PStep>,
    pub ground: Option<i32>,
    pub kind: String,
    /// the height of the origin above the slot floor when the pattern does not stand on the ground (`LIFT`; a case with cells far
    /// below the origin, a support column, takes more)
    pub lift: i32,
    /// context rails that only have to stay the same kind of rail: the anchor rails outside the box (their own links lie beyond the
    /// micro world, so a neighbour update may bend them there)
    pub loose: Vec<Cell>,
}

pub fn want_of(spec: &str) -> Want {
    let (n, p) = dry::parse_spec(spec);
    Want {
        spec: S::str_of(&n, &p),
        decided: dry::decided_of(&n, &p),
        name: n,
    }
}

impl Case {
    /// The case of a pattern: its cells as targets, place specs and click faces as the planner's model gives them.
    pub fn of(p: &Pattern) -> Case {
        let mut c = Case {
            cells: Vec::new(),
            context: Vec::new(),
            free: Vec::new(),
            initial: Vec::new(),
            prefix: Vec::new(),
            ground: p.ground,
            kind: p.kind.clone(),
            lift: LIFT,
            loose: Vec::new(),
        };
        let (free, cells): (Vec<_>, Vec<_>) = p.cells.iter().cloned().partition(|t| t.1 == FREE);
        c.free = free.into_iter().map(|t| t.0).collect();
        c.add_targets(&cells);
        c.context = p
            .anchors
            .iter()
            .map(|(r, st)| (*r, st.clone(), want_of(st)))
            .collect();
        // an anchor rail outside the box has its own neighbours beyond the micro world: a neighbour update may bend it there, so it is
        // judged by its kind only
        c.loose = p
            .anchors
            .iter()
            .filter(|t| is_rail_spec(&t.1))
            .map(|t| t.0)
            .collect();
        c
    }

    pub fn add_targets(&mut self, cells: &[(Cell, String)]) {
        // a tiny blueprint of the cells (shifted to positive coordinates) for the model's place spec and click mask
        let sh = [8, 8, 8];
        let mut palette = vec![PState {
            name: "minecraft:air".into(),
            props: vec![],
        }];
        let mut blocks = Vec::new();
        for (c, spec) in cells {
            let (n, props) = dry::parse_spec(spec);
            palette.push(PState {
                name: format!("minecraft:{n}"),
                props,
            });
            blocks.push(BpBlock {
                x: c[0] + sh[0],
                y: c[1] + sh[1],
                z: c[2] + sh[2],
                s: (palette.len() - 1) as u32,
                nbt: None,
            });
        }
        let bp = Blueprint {
            size: [32, 32, 32],
            palette,
            blocks,
            entities: vec![],
            data_version: 3955,
            offset: None,
        };
        let m = Model::new(&bp);
        for (c, spec) in cells {
            let Some(i) = m.at([c[0] + sh[0], c[1] + sh[1], c[2] + sh[2]]) else {
                continue;
            };
            self.cells.push((
                *c,
                want_of(spec),
                m.place_spec[i as usize].clone(),
                edges::click_mask(&m, i),
                m.logged(i),
            ));
        }
    }

    fn target(&self, c: Cell) -> Option<usize> {
        self.cells.iter().position(|t| t.0 == c)
    }
    fn occupied_at_start(&self) -> HashSet<Cell> {
        self.context
            .iter()
            .map(|t| t.0)
            .chain(self.initial.iter().map(|t| t.0))
            .collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub ok: bool,
    /// target or context cells not holding their state at the end, temporaries left standing
    pub wrong: usize,
    /// a step found no face to click on (index)
    pub noclick: Option<usize>,
    pub refused: bool,
    /// the steps with the click faces found
    pub steps: Vec<PStep>,
    /// the cells that ended wrong: `dx,dy,dz have <state> want <state>`, or `dx,dy,dz extra <state>` for a cell off the case
    pub bad: Vec<String>,
}

impl Outcome {
    pub fn label(&self) -> String {
        if self.ok {
            "ok".into()
        } else if let Some(i) = self.noclick {
            format!("noclick@{i}")
        } else if self.refused {
            "refused".into()
        } else {
            format!("wrong={}", self.wrong)
        }
    }
}

/// The micro-simulator. Creating a server costs about 10 ms, a tick 30 us: so one `Dry` world is cut into slots (`GRID` x `GRID` columns of
/// `PITCH` cells, `LAYERS` layers of `PITCH`, each with its own stone floor), every check takes a fresh slot, and a new world is made when
/// the slots run out. A slot still changing after its check (a clock) is wiped, so later checks see quiet ticks. `fresh` makes a new
/// world per check (the reference the slot world is tested against).
pub struct Micro {
    pub d: Rc<Data>,
    pub temp_block: String,
    pub checks: u64,
    pub nanos: u128,
    pub fresh: bool,
    /// worlds made, slots wiped (counters for the report)
    pub worlds: u64,
    pub wiped: u64,
    pub killed: u64,
    world: Option<Dry>,
    slot: usize,
    norm: HashMap<String, Want>,
}

pub const PITCH: i32 = 24;
const GRID: i32 = 4;
const LAYERS: i32 = 12;
const SLOTS: usize = (GRID * GRID * LAYERS) as usize;
/// The pattern's origin inside its slot (x, z), its height above the slot floor when it does not stand on the ground.
const MID: i32 = 12;
pub const LIFT: i32 = 8;
/// Ticks every step and the final settle run at least (a step also runs until two quiet ticks: an observer's pulse, 2 ticks after its
/// change, shows within them; slower circuits settle in the final run).
/// Half the side of the stone floor laid under a grounded pattern above the first layer.
const FLOOR: i32 = 5;
const STEP_TICKS: usize = 2;
const FINAL_TICKS: usize = 10;

impl Micro {
    pub fn new(d: Rc<Data>) -> Micro {
        Micro {
            d,
            temp_block: "minecraft:dirt".into(),
            checks: 0,
            nanos: 0,
            fresh: false,
            worlds: 0,
            wiped: 0,
            killed: 0,
            world: None,
            slot: SLOTS,
            norm: HashMap::new(),
        }
    }

    pub fn per_sec(&self) -> f64 {
        if self.nanos == 0 {
            0.0
        } else {
            self.checks as f64 / (self.nanos as f64 / 1e9)
        }
    }

    /// The blueprint cell (of the dry world) of the slot's (x, floor y, z) corner.
    fn corner(slot: usize) -> Cell {
        let s = slot as i32;
        [
            (s % GRID) * PITCH,
            (s / (GRID * GRID)) * PITCH,
            ((s / GRID) % GRID) * PITCH,
        ]
    }

    fn at(case: &Case, base: Cell, c: Cell) -> Cell {
        let y = match case.ground {
            Some(g) => c[1] - g - 1,
            None => c[1] + case.lift,
        };
        [base[0] + MID + c[0], base[1] + y, base[2] + MID + c[2]]
    }

    /// A wanted state with every property the server gives it (a blueprint may leave defaults out).
    fn normal(&mut self, w: &Want) -> Want {
        if let Some(n) = self.norm.get(&w.spec) {
            return n.clone();
        }
        let n = match self.world.as_ref().and_then(|d| d.srv.parse_state(&w.spec)) {
            Some(sid) => {
                let (n, p) = (self.d.block(sid).name.clone(), self.d.props_of_state(sid));
                Want {
                    spec: w.spec.clone(),
                    decided: dry::decided_of(&n, &p),
                    name: n,
                }
            }
            None => w.clone(),
        };
        self.norm.insert(w.spec.clone(), n.clone());
        n
    }

    /// Run `steps` on a fresh slot of the case; the end state judged against the targets and the context.
    pub fn check(&mut self, case: &Case, steps: &[PStep]) -> Outcome {
        let t0 = std::time::Instant::now();
        let out = self.run(case, steps);
        self.checks += 1;
        self.nanos += t0.elapsed().as_nanos();
        out
    }

    fn take_slot(&mut self, grounded: bool) -> Cell {
        if self.fresh || self.slot >= SLOTS || self.world.is_none() {
            let n = GRID * PITCH;
            self.world = Some(Dry::with(
                self.d.clone(),
                [n, LAYERS * PITCH + 8, n],
                HashMap::new(),
                Default::default(),
            ));
            self.slot = 0;
            self.worlds += 1;
        }
        let c = Self::corner(self.slot);
        self.slot += 1;
        // a stone floor under a grounded pattern above the first layer (y -1 there is the world's own stone): FLOOR around the middle
        if grounded && c[1] > 0 {
            if let Some(dry) = self.world.as_mut() {
                let stone = self.d.bid("stone");
                Self::raw(dry, |s| {
                    for x in -FLOOR..=FLOOR {
                        for z in -FLOOR..=FLOOR {
                            let w = Dry::world([c[0] + MID + x, c[1] - 1, c[2] + MID + z]);
                            s.s.set(w[0], w[1], w[2], stone);
                        }
                    }
                });
            }
        }
        c
    }

    /// Set blocks as they stand, without the level's rules (no updates, no ticks), then drop the journal of it.
    fn raw(dry: &mut Dry, f: impl FnOnce(&mut forgeaip_sim::serve::Server)) {
        let s = &mut dry.srv;
        let (rs, fl, rt) = (s.s.redstone, s.s.fluids, s.s.rt.on);
        (s.s.redstone, s.s.fluids, s.s.rt.on) = (false, false, false);
        f(s);
        (s.s.redstone, s.s.fluids, s.s.rt.on) = (rs, fl, rt);
        let _ = s.changes();
    }

    fn run(&mut self, case: &Case, steps: &[PStep]) -> Outcome {
        let base = self.take_slot(case.ground.is_some());
        let targets: Vec<Want> = case.cells.iter().map(|t| t.1.clone()).collect();
        let targets: Vec<Want> = targets.iter().map(|w| self.normal(w)).collect();
        let ctx: Vec<Want> = case.context.iter().map(|t| t.2.clone()).collect();
        let ctx: Vec<Want> = ctx.iter().map(|w| self.normal(w)).collect();
        let temp_block = self.temp_block.clone();
        let Some(dry) = self.world.as_mut() else {
            return Outcome::default();
        };
        dry.faults.clear();
        dry.min_ticks = STEP_TICKS;
        let at = |c: Cell| Self::at(case, base, c);
        let mut out = Outcome::default();
        // the start: context and initial states set as they stand, without updates (the world they were built in is gone)
        Self::raw(dry, |s| {
            for (c, spec) in case
                .context
                .iter()
                .map(|t| (t.0, &t.1))
                .chain(case.initial.iter().map(|t| (t.0, &t.1)))
            {
                let w = Dry::world(at(c));
                if let Some(sid) = s.parse_state(spec) {
                    s.s.set(w[0], w[1], w[2], sid);
                }
            }
        });
        let mut temps: HashSet<Cell> = HashSet::new();
        for (si, st) in case.prefix.iter().chain(steps.iter()).enumerate() {
            let w = at(st.c);
            let mut st = st.clone();
            let ok = match st.k {
                'P' | 'B' | 'W' | 'N' | 'E' => {
                    let Some(ti) = case.target(st.c) else {
                        out.refused = true;
                        break;
                    };
                    let (_, wn, place, mask, logged) = &case.cells[ti];
                    if st.k != 'B' && !Self::free(dry, w) {
                        out.refused = true;
                        break;
                    }
                    if st.k != 'B' {
                        let mask = if wn.name == "water" || wn.name == "lava" {
                            0b11_1111
                        } else {
                            *mask
                        };
                        match Self::face(dry, w, mask, st.face) {
                            Some(f) => st.face = Some(f),
                            None => {
                                out.noclick = Some(si);
                                break;
                            }
                        }
                        // a rail is put down looking along one axis (the look the player has: the shape it starts from); W looks across
                        if super::super::rails::is_rail(&wn.name) {
                            let init = match st.k {
                                'N' | 'E' => rail_init_axis(place, st.k == 'E'),
                                k => rail_init(place, k == 'W'),
                            };
                            // the step is kept with its absolute look: the frame it was found in does not matter after a turn
                            st.k = if init.contains("east_west") { 'E' } else { 'N' };
                            dry.place_as(w, &init, !*logged)
                        } else {
                            dry.place_as(w, place, !*logged)
                        }
                    } else {
                        dry.place_as(w, &wn.spec, true)
                    }
                }
                'T' | 'R' => {
                    if !Self::free(dry, w) {
                        out.refused = true;
                        break;
                    }
                    let mask = if st.k == 'R' { 1 } else { 0b11_1111 };
                    match Self::face(dry, w, mask, st.face) {
                        Some(f) => st.face = Some(f),
                        None => {
                            out.noclick = Some(si);
                            break;
                        }
                    }
                    temps.insert(st.c);
                    let spec = if st.k == 'R' {
                        "minecraft:rail"
                    } else {
                        temp_block.as_str()
                    };
                    dry.temp(w, Some(spec))
                }
                // breaking a cell that is already gone (it popped, it was never there) is nothing to do
                'U' | 'Q' | 'X' if !dry.occupied(w) => true,
                'U' | 'Q' | 'X' => dry.temp(w, None),
                _ => false,
            };
            if !ok {
                out.refused = true;
                break;
            }
            if si >= case.prefix.len() {
                out.steps.push(st);
            }
        }
        if out.noclick.is_none() && !out.refused {
            dry.min_ticks = FINAL_TICKS;
            dry.finish();
            let holds = |c: Cell, w: &Want| {
                let (n, p) = dry::parse_spec(&dry.state_at(at(c)));
                n == w.name && dry::holds_decided(&w.decided, &dry::decided_of(&n, &p))
            };
            let cs = case.cells.iter().map(|t| (t.0, &t.1.spec));
            let cx = case.context.iter().map(|t| (t.0, &t.2.spec));
            for ((c, spec), w) in cs.chain(cx).zip(targets.iter().chain(ctx.iter())) {
                if case.loose.contains(&c) && dry::parse_spec(&dry.state_at(at(c))).0 == w.name {
                    continue;
                }
                if !holds(c, w) {
                    out.wrong += 1;
                    out.bad.push(format!(
                        "{},{},{} have {} want {}",
                        c[0],
                        c[1],
                        c[2],
                        dry.state_at(at(c)),
                        spec
                    ));
                }
            }
            // every other cell of the slot the steps changed must end as air (a temporary taken away, nothing pushed, popped or
            // spilled there); fluids running off a case that holds fluids are the world's (judged as flowing water is: not here)
            let fluids = case
                .cells
                .iter()
                .any(|t| t.4 || t.1.name == "water" || t.1.name == "lava")
                || case
                    .context
                    .iter()
                    .any(|t| t.2.name == "water" || t.2.name == "lava");
            let lo = Dry::world(base);
            let known: HashSet<Cell> = case
                .cells
                .iter()
                .map(|t| at(t.0))
                .chain(case.context.iter().map(|t| at(t.0)))
                .chain(case.free.iter().map(|c| at(*c)))
                .collect();
            let mut extra: Vec<Cell> = dry
                .faults
                .iter()
                .map(|f| f.1)
                .filter(|c| !known.contains(c))
                .filter(|c| {
                    let w = Dry::world(*c);
                    (0..3).all(|k| w[k] >= lo[k] - 1 && w[k] < lo[k] + PITCH)
                })
                .collect();
            extra.extend(temps.iter().map(|c| at(*c)).filter(|c| !known.contains(c)));
            extra.sort();
            extra.dedup();
            for c in extra {
                let (n, _) = dry::parse_spec(&dry.state_at(c));
                let fluid = n == "water" || n == "lava" || n == "bubble_column";
                if !dry::is_air(&n) && !(fluids && fluid) {
                    out.wrong += 1;
                    let y = match case.ground {
                        Some(g) => c[1] - base[1] + g + 1,
                        None => c[1] - base[1] - case.lift,
                    };
                    out.bad.push(format!(
                        "{},{},{} extra {}",
                        c[0] - base[0] - MID,
                        y,
                        c[2] - base[2] - MID,
                        dry.state_at(c)
                    ));
                }
            }
            out.ok = out.wrong == 0;
        } else {
            out.wrong = usize::MAX;
        }
        // items popped and TNT lit by this check: gone (they would pile up and slow every later tick of the world)
        if !dry.srv.ent_items.is_empty() || !dry.srv.ents.tnt.is_empty() {
            dry.srv.command("kill @e[type=!player]");
            self.killed += 1;
        }
        // every slot is wiped to air without updates after its check: a machine that keeps running (a slow clock passes the quiet
        // test) would make every later step of the world tick to its limit; its pending block ticks find air (a scheduled tick acts
        // only on the block it was scheduled for)
        {
            self.wiped += 1;
            let lo = Dry::world(base);
            let cells: Vec<(i32, i32, i32)> = dry
                .srv
                .s
                .edits
                .keys()
                .filter(|k| {
                    (lo[0]..lo[0] + PITCH).contains(&k.0)
                        && (lo[1]..lo[1] + PITCH - 1).contains(&k.1)
                        && (lo[2]..lo[2] + PITCH).contains(&k.2)
                })
                .copied()
                .collect();
            let air = self.d.air;
            Self::raw(dry, |s| {
                for (x, y, z) in cells {
                    s.s.set(x, y, z, air);
                }
            });
        }
        out
    }

    /// A player can place into the cell: air or a fluid, nothing else.
    fn free(dry: &Dry, w: Cell) -> bool {
        let (n, _) = dry::parse_spec(&dry.state_at(w));
        dry::is_air(&n) || n == "water" || n == "lava"
    }

    /// The first face (down first) in `mask` whose neighbour can be clicked on now.
    fn face(dry: &Dry, w: Cell, mask: u8, given: Option<u8>) -> Option<u8> {
        let ok = |f: u8| f < 6 && mask & (1 << f) != 0 && dry.clickable(add(w, FACES[f as usize]));
        match given {
            Some(f) => Some(f).filter(|&f| ok(f)),
            None => (0..6u8).find(|&f| ok(f)),
        }
    }
}

/// The state a player's placement gives a rail before its neighbours bend it (`BaseRailBlock.getStateForPlacement`): north_south or
/// east_west, by the way the player looks (`east_west`: looking along x).
pub fn rail_init_axis(spec: &str, east_west: bool) -> String {
    let (n, mut p) = dry::parse_spec(spec);
    for (k, v) in p.iter_mut() {
        if k == "shape" {
            *v = if east_west {
                "east_west"
            } else {
                "north_south"
            }
            .to_string();
        }
    }
    S::str_of(&n, &p)
}

/// `across` takes the other axis than the wanted shape's own (a corner's own: north_south).
pub fn rail_init(spec: &str, across: bool) -> String {
    let (n, mut p) = dry::parse_spec(spec);
    for (k, v) in p.iter_mut() {
        if k == "shape" {
            let ew = matches!(
                v.as_str(),
                "east_west" | "ascending_east" | "ascending_west"
            );
            *v = if ew != across {
                "east_west"
            } else {
                "north_south"
            }
            .to_string();
        }
    }
    S::str_of(&n, &p)
}

// ------------------------------------------------------------------------------------------------ the learned statistic and the log

/// Success counts per (kind, feature) from the candidate log: the simplest learned ranking.
#[derive(Default, Clone, Debug)]
pub struct Stats {
    pub n: HashMap<(String, String), (u32, u32)>,
}

impl Stats {
    /// Read a candidate log (`log_line` lines; anything else is skipped).
    pub fn from_log(text: &str) -> Stats {
        let mut s = Stats::default();
        for l in text.lines() {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 6 || f[0] != "C" {
                continue;
            }
            let ok = f[5] == "ok";
            for feat in f[3].split(',').filter(|x| !x.is_empty()) {
                s.add(f[2], feat, ok);
            }
        }
        s
    }
    pub fn add(&mut self, kind: &str, feat: &str, ok: bool) {
        let e = self
            .n
            .entry((kind.to_string(), feat.to_string()))
            .or_default();
        e.0 += 1;
        if ok {
            e.1 += 1;
        }
    }
    /// Laplace-smoothed success rate, averaged over the features.
    pub fn score(&self, kind: &str, feats: &[String]) -> f64 {
        if feats.is_empty() {
            return 0.5;
        }
        feats
            .iter()
            .map(|f| {
                let (t, o) = self
                    .n
                    .get(&(kind.to_string(), f.clone()))
                    .copied()
                    .unwrap_or((0, 0));
                (o as f64 + 1.0) / (t as f64 + 2.0)
            })
            .sum::<f64>()
            / feats.len() as f64
    }
}

/// One candidate tried, as a log line: `C <key> <kind> <features> <level> <outcome> <steps> <micros>` (tab-separated; features
/// comma-separated; steps `K<dx>,<dy>,<dz>/<face>` space-separated; the key is the canonical pattern, so the PC can featurize the cells).
pub fn log_line(
    key: &str,
    kind: &str,
    level: u8,
    feats: &[String],
    out: &Outcome,
    steps: &[PStep],
    micros: u128,
) -> String {
    format!(
        "C\t{key}\t{kind}\t{}\t{level}\t{}\t{}\t{micros}",
        feats.join(","),
        out.label(),
        steps.iter().map(PStep::short).collect::<Vec<_>>().join(" ")
    )
}

// ------------------------------------------------------------------------------------------------ the search

struct Cand {
    steps: Vec<PStep>,
    feats: Vec<String>,
    level: u8,
}

/// The place (and bucket) steps of the target cells in `order` (indices into `case.cells`); buckets right after their block or all at
/// the end.
fn steps_of(case: &Case, order: &[usize], buckets_last: bool) -> Vec<PStep> {
    let mut v = Vec::new();
    let mut later = Vec::new();
    for &i in order {
        let (c, w, _, _, logged) = &case.cells[i];
        let src = w.name == "water" || w.name == "lava";
        v.push(PStep::new(if src { 'B' } else { 'P' }, *c));
        if *logged {
            if buckets_last {
                later.push(PStep::new('B', *c));
            } else {
                v.push(PStep::new('B', *c));
            }
        }
    }
    v.extend(later);
    v
}

fn dir_feat(c: Cell) -> String {
    format!("{},{},{}", c[0].signum(), c[1].signum(), c[2].signum())
}

/// Level 0: orders of the target cells. The base: by height, plain blocks first, the hard cell (origin) last among its height; then the
/// hard cell at every place, every cell moved to the front and to the end, and every order of the reactive cells when there are few.
fn orders(case: &Case) -> Vec<(Vec<usize>, Vec<String>)> {
    let n = case.cells.len();
    let hard = case.cells.iter().position(|t| t.0 == [0, 0, 0]);
    let pl: Vec<bool> = case
        .cells
        .iter()
        .map(|t| plain(&t.1.name, &t.1.spec))
        .collect();
    let mut base: Vec<usize> = (0..n).collect();
    base.sort_by_key(|&i| (case.cells[i].0[1], !pl[i], Some(i) == hard, case.cells[i].0));
    let mut out: Vec<(Vec<usize>, Vec<String>)> = vec![(base.clone(), vec!["o:base".into()])];
    let mut seen: HashSet<Vec<usize>> = HashSet::new();
    seen.insert(base.clone());
    let mut push = |o: Vec<usize>, f: Vec<String>, out: &mut Vec<(Vec<usize>, Vec<String>)>| {
        if seen.insert(o.clone()) {
            out.push((o, f));
        }
    };
    if let Some(h) = hard {
        let rest: Vec<usize> = base.iter().copied().filter(|&i| i != h).collect();
        for k in 0..n {
            let mut o = rest.clone();
            o.insert(k.min(o.len()), h);
            let at = if k == 0 {
                "first"
            } else if k + 1 >= n {
                "last"
            } else {
                "mid"
            };
            push(o, vec![format!("o:hard_{at}")], &mut out);
        }
    }
    // the reactive cells in every order (plain ones first, by height) when there are at most 5
    let re: Vec<usize> = base.iter().copied().filter(|&i| !pl[i]).collect();
    let pls: Vec<usize> = base.iter().copied().filter(|&i| pl[i]).collect();
    if re.len() <= 5 {
        let mut perm = re.clone();
        permute(&mut perm, 0, &mut |p| {
            let mut o = pls.clone();
            o.extend_from_slice(p);
            push(o, vec!["o:perm".into()], &mut out);
        });
    }
    for i in 0..n {
        let c = base[i];
        let mut o: Vec<usize> = base.iter().copied().filter(|&x| x != c).collect();
        o.push(c);
        let f = format!("o:last:{}", dir_feat(case.cells[c].0));
        push(o.clone(), vec![f], &mut out);
        o.pop();
        o.insert(0, c);
        push(
            o,
            vec![format!("o:first:{}", dir_feat(case.cells[c].0))],
            &mut out,
        );
    }
    out
}

fn permute(v: &mut [usize], k: usize, f: &mut dyn FnMut(&[usize])) {
    if k == v.len() {
        f(v);
        return;
    }
    for i in k..v.len() {
        v.swap(k, i);
        permute(v, k + 1, f);
        v.swap(k, i);
    }
}

/// The free cells a temporary may take: next to a target cell (a face), not a target or context cell, within 2 of the hard cell.
fn spots(case: &Case) -> Vec<Cell> {
    let taken: HashSet<Cell> = case
        .cells
        .iter()
        .map(|t| t.0)
        .chain(case.occupied_at_start())
        .collect();
    let mut v: Vec<Cell> = Vec::new();
    for (c, ..) in &case.cells {
        for f in FACES {
            let q = add(*c, f);
            if taken.contains(&q) || v.contains(&q) || q.iter().any(|x| x.abs() > 2) {
                continue;
            }
            if case.ground.is_some_and(|g| q[1] <= g) {
                continue;
            }
            v.push(q);
        }
    }
    v.sort();
    v
}

/// Level 1/2: one more temporary on a candidate: T/R inserted before the hard cell's step (or before the first step), U/Q right after
/// the hard cell or at the end.
fn with_temp(case: &Case, base: &Cand, rails: bool) -> Vec<Cand> {
    let hard_at = base
        .steps
        .iter()
        .position(|s| s.c == [0, 0, 0] && is_place(s.k));
    let mut v = Vec::new();
    for q in spots(case) {
        if base.steps.iter().any(|s| s.c == q) {
            continue;
        }
        let kinds: &[(char, char, &str)] = if rails {
            &[('T', 'U', "blk"), ('R', 'Q', "rail")]
        } else {
            &[('T', 'U', "blk")]
        };
        for &(on, off, nm) in kinds {
            let mut ins: Vec<usize> = vec![0];
            if let Some(h) = hard_at {
                ins.push(h);
            }
            ins.dedup();
            for &i in &ins {
                for after_hard in [true, false] {
                    let mut s = base.steps.clone();
                    s.insert(i, PStep::new(on, q));
                    let off_at = match (after_hard, hard_at) {
                        (true, Some(h)) => h + 2,
                        (true, None) => continue,
                        (false, _) => s.len(),
                    };
                    s.insert(off_at.min(s.len()), PStep::new(off, q));
                    let mut feats = base.feats.clone();
                    feats.push(format!("t:{nm}:{}", dir_feat(q)));
                    feats.push(format!(
                        "t:on_{}",
                        if i == 0 { "first" } else { "before_hard" }
                    ));
                    feats.push(format!(
                        "t:off_{}",
                        if after_hard { "after_hard" } else { "end" }
                    ));
                    v.push(Cand {
                        steps: s,
                        feats,
                        level: base.level + 1,
                    });
                }
            }
        }
    }
    v
}

// ------------------------------------------------------------------------------------------------ rails

pub fn is_place(k: char) -> bool {
    matches!(k, 'P' | 'W' | 'N' | 'E')
}

/// The rail targets of a case: (index into `case.cells`, cell, wanted shape).
fn rail_targets(case: &Case) -> Vec<(usize, Cell, String)> {
    case.cells
        .iter()
        .enumerate()
        .filter(|(_, t)| super::super::rails::is_rail(&t.1.name))
        .map(|(i, t)| {
            let (_, p) = dry::parse_spec(&t.1.spec);
            let shape = p
                .iter()
                .find(|(k, _)| k == "shape")
                .map_or("north_south".to_string(), |(_, v)| v.clone());
            (i, t.0, shape)
        })
        .collect()
}

/// Rail targets touch when they are horizontal neighbours at the same height or one step up or down (they can link).
fn touch(a: Cell, b: Cell) -> bool {
    (a[0] - b[0]).abs() + (a[2] - b[2]).abs() == 1 && (a[1] - b[1]).abs() <= 1
}

/// Orders of the rail targets along the track: every connected group walked from each of its ends (an end: one neighbour; a ring or a
/// lone rail: its first cell), the groups in the order of their first cell. Variant `rev` starts the walk at the other end.
fn rail_walks(case: &Case) -> Vec<(Vec<usize>, &'static str)> {
    let rs = rail_targets(case);
    if rs.len() < 2 {
        return Vec::new();
    }
    let n = rs.len();
    let adj: Vec<Vec<usize>> = (0..n)
        .map(|i| {
            (0..n)
                .filter(|&j| j != i && touch(rs[i].1, rs[j].1))
                .collect()
        })
        .collect();
    // groups
    let mut group = vec![usize::MAX; n];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        if group[i] != usize::MAX {
            continue;
        }
        let g = groups.len();
        let mut stack = vec![i];
        group[i] = g;
        let mut members = Vec::new();
        while let Some(x) = stack.pop() {
            members.push(x);
            for &y in &adj[x] {
                if group[y] == usize::MAX {
                    group[y] = g;
                    stack.push(y);
                }
            }
        }
        members.sort_by_key(|&x| rs[x].1);
        groups.push(members);
    }
    let walk = |start: usize| -> Vec<usize> {
        let mut seen = vec![false; n];
        let mut out = Vec::new();
        let mut stack = vec![start];
        while let Some(x) = stack.pop() {
            if seen[x] {
                continue;
            }
            seen[x] = true;
            out.push(x);
            // the nearest-straight neighbour last on the stack = walked first
            let mut nb: Vec<usize> = adj[x].iter().copied().filter(|&y| !seen[y]).collect();
            nb.sort_by_key(|&y| std::cmp::Reverse(rs[y].1));
            stack.extend(nb);
        }
        out
    };
    let mut res = Vec::new();
    for (rev, name) in [(false, "fwd"), (true, "rev")] {
        let mut order: Vec<usize> = Vec::new();
        for g in &groups {
            let ends: Vec<usize> = g.iter().copied().filter(|&x| adj[x].len() <= 1).collect();
            let start = if rev {
                ends.last().or(g.last())
            } else {
                ends.first().or(g.first())
            };
            let Some(&st) = start else { continue };
            order.extend(walk(st).into_iter().filter(|x| g.contains(x)));
        }
        res.push((order.iter().map(|&x| rs[x].0).collect(), name));
    }
    res.dedup_by(|a, b| a.0 == b.0);
    res
}

/// Candidates that build the rails along the track: the other cells in the base order, the rails in walk order, merged three ways: the
/// others first; the rails first; each rail after the cells under or below it.
fn rail_seeds(case: &Case) -> Vec<Cand> {
    let n = case.cells.len();
    let pl: Vec<bool> = case
        .cells
        .iter()
        .map(|t| plain(&t.1.name, &t.1.spec))
        .collect();
    let mut base: Vec<usize> = (0..n).collect();
    base.sort_by_key(|&i| {
        (
            case.cells[i].0[1],
            !pl[i],
            case.cells[i].0 == [0, 0, 0],
            case.cells[i].0,
        )
    });
    let rails: HashSet<usize> = rail_targets(case).iter().map(|t| t.0).collect();
    let others: Vec<usize> = base
        .iter()
        .copied()
        .filter(|i| !rails.contains(i))
        .collect();
    let mut v = Vec::new();
    for (k, plan) in rail_plans(case).iter().enumerate() {
        v.extend(plan_cands(
            case,
            &others,
            plan,
            if k == 0 { "fwd" } else { "rev" },
        ));
    }
    let mut seen: HashSet<Vec<usize>> = HashSet::new();
    for (walk, wn) in rail_walks(case) {
        let mut cands: Vec<(Vec<usize>, &str)> = Vec::new();
        let mut m1 = others.clone();
        m1.extend(&walk);
        cands.push((m1, "others_first"));
        let mut m2 = walk.clone();
        m2.extend(&others);
        cands.push((m2, "rails_first"));
        let mut m3: Vec<usize> = Vec::new();
        let mut left = others.clone();
        for &r in &walk {
            let rc = case.cells[r].0;
            let (now, later): (Vec<usize>, Vec<usize>) = left.iter().partition(|&&i| {
                case.cells[i].0[1] < rc[1] || case.cells[i].0 == add(rc, [0, -1, 0])
            });
            m3.extend(now);
            left = later;
            m3.push(r);
        }
        m3.extend(left);
        cands.push((m3, "support_first"));
        for (o, mn) in cands {
            if seen.insert(o.clone()) {
                v.push(Cand {
                    steps: steps_of(case, &o, false),
                    feats: vec![format!("o:rail_{mn}"), format!("o:walk_{wn}")],
                    level: 0,
                });
            }
        }
    }
    v
}

/// One step of a rail plan: target `t` (index into `case.cells`) put down looking `across` or along its own axis, with these temporary
/// rails standing (cell, with a temporary block under it).
#[derive(Clone, Debug)]
struct RStep {
    t: usize,
    across: bool,
    /// temporary rails put down before the rail, and after it (a rail beside it that bends it)
    before: Vec<(Cell, bool)>,
    after: Vec<(Cell, bool)>,
}

/// Work cap of one plan search, in `rails::place` calls.
const PLAN_SIMS: usize = 100_000;

/// Plans for the rails of a case on vanilla's `RailState` as a forward model (`rails::place`, microseconds a call): an order of the rail
/// targets, a look for each, and the temporary rails that stand when it is put down, such that every placed rail has its wanted shape
/// after every step (taking a temporary rail away changes no neighbour). The rails of the context stand from the start. A depth-first
/// search with the placed set as memory (the world after a step depends on nothing else); `rev` tries the targets from the other end.
/// Not a proof: the micro-simulator checks the steps built from it.
fn rail_plans(case: &Case) -> Vec<Vec<RStep>> {
    use super::super::rails as R;
    let tg = rail_targets(case);
    if tg.is_empty() || tg.len() > 10 {
        return Vec::new();
    }
    let name_of = |i: usize| case.cells[i].1.name.clone();
    // the rails standing from the start
    let mut w0: HashMap<Cell, (String, String)> = HashMap::new();
    for (c, st, w) in &case.context {
        if R::is_rail(&w.name) {
            let (_, p) = dry::parse_spec(st);
            let shape = p
                .iter()
                .find(|(k, _)| k == "shape")
                .map_or("north_south".to_string(), |(_, v)| v.clone());
            w0.insert(*c, (w.name.clone(), shape));
        }
    }
    let taken: HashSet<Cell> = case
        .cells
        .iter()
        .map(|t| t.0)
        .chain(case.occupied_at_start())
        .collect();
    let solid: HashSet<Cell> = case
        .cells
        .iter()
        .map(|t| (t.0, &t.1.name))
        .chain(case.context.iter().map(|t| (t.0, &t.2.name)))
        .filter(|(_, n)| clickable_name(n) && !R::is_rail(n))
        .map(|t| t.0)
        .collect();
    let held =
        |q: Cell| solid.contains(&add(q, [0, -1, 0])) || case.ground.is_some_and(|g| q[1] - 1 <= g);
    let horizontal = |spec: &str, across: bool| {
        if rail_init(spec, across).contains("east_west") {
            "east"
        } else {
            "north"
        }
    };
    let n = tg.len();
    let mut plans = Vec::new();
    for rev in [false, true] {
        let mut sims = 0usize;
        let mut dead: HashSet<u32> = HashSet::new();
        let mut steps: Vec<RStep> = Vec::new();
        #[allow(clippy::too_many_arguments)]
        fn dfs(
            mask: u32,
            n: usize,
            rev: bool,
            tg: &[(usize, Cell, String)],
            case: &Case,
            w0: &HashMap<Cell, (String, String)>,
            held: &dyn Fn(Cell) -> bool,
            taken: &HashSet<Cell>,
            name_of: &dyn Fn(usize) -> String,
            horizontal: &dyn Fn(&str, bool) -> &'static str,
            sims: &mut usize,
            dead: &mut HashSet<u32>,
            steps: &mut Vec<RStep>,
        ) -> bool {
            use super::super::rails as R;
            if mask == (1u32 << n) - 1 {
                return true;
            }
            if dead.contains(&mask) || *sims > PLAN_SIMS {
                return false;
            }
            // the world: the context, the placed targets in their wanted shapes
            let mut base = w0.clone();
            for (k, (i, c, shape)) in tg.iter().enumerate() {
                if mask & (1 << k) != 0 {
                    base.insert(*c, (name_of(*i), shape.clone()));
                }
            }
            let order: Vec<usize> = if rev {
                (0..n).rev().collect()
            } else {
                (0..n).collect()
            };
            for k in order.into_iter().filter(|k| mask & (1 << k) == 0) {
                let (i, c, shape) = &tg[k];
                let spec = &case.cells[*i].1.spec;
                // temporary rails: where the wanted shape links to, beside the target, beside a placed neighbour of it
                let mut spots: Vec<(Cell, bool)> = Vec::new();
                let push = |q: Cell, spots: &mut Vec<(Cell, bool)>| {
                    if q == *c
                        || taken.contains(&q)
                        || base.contains_key(&q)
                        || spots.iter().any(|t| t.0 == q)
                    {
                        return;
                    }
                    if case.ground.is_some_and(|g| q[1] <= g) {
                        return;
                    }
                    let under = add(q, [0, -1, 0]);
                    if held(q) {
                        spots.push((q, false));
                    } else if !taken.contains(&under) && !base.contains_key(&under) {
                        spots.push((q, true));
                    }
                };
                for l in R::links(*c, shape) {
                    push(l, &mut spots);
                }
                for f in &FACES[2..] {
                    for dy in [0, 1, -1] {
                        push(add(add(*c, *f), [0, dy, 0]), &mut spots);
                    }
                }
                for f in &FACES[2..] {
                    let q = add(*c, *f);
                    if base.contains_key(&q) {
                        for g in &FACES[2..] {
                            push(add(q, *g), &mut spots);
                        }
                    }
                }
                spots.truncate(8);
                // (before, after) sets of temporary rails, the fewest first
                type Rails = Vec<(Cell, bool)>;
                let mut sets: Vec<(Rails, Rails)> = vec![(Vec::new(), Vec::new())];
                for &s in &spots {
                    sets.push((vec![s], Vec::new()));
                    sets.push((Vec::new(), vec![s]));
                }
                for a in 0..spots.len() {
                    for b in 0..spots.len() {
                        if a != b {
                            sets.push((vec![spots[a]], vec![spots[b]]));
                        }
                    }
                    for b in a + 1..spots.len() {
                        sets.push((vec![spots[a], spots[b]], Vec::new()));
                        sets.push((Vec::new(), vec![spots[a], spots[b]]));
                    }
                }
                for (before, after) in sets {
                    for across in [false, true] {
                        let h = horizontal(spec, across);
                        // robust to the look of the temporary rails
                        let mut ok = true;
                        'looks: for look in ["north", "east"] {
                            let perms: Vec<Vec<(Cell, bool)>> = if before.len() == 2 {
                                vec![before.clone(), vec![before[1], before[0]]]
                            } else {
                                vec![before.clone()]
                            };
                            for pm in perms {
                                let mut m = base.clone();
                                for (q, _) in &pm {
                                    *sims += 1;
                                    R::place(&mut m, *q, R::TEMP, look, false);
                                }
                                *sims += 1;
                                R::place(&mut m, *c, &name_of(*i), h, false);
                                for (q, _) in &after {
                                    *sims += 1;
                                    R::place(&mut m, *q, R::TEMP, look, false);
                                }
                                let right = m.get(c) == Some(&(name_of(*i), shape.clone()))
                                    && tg.iter().enumerate().all(|(j, (ii, cc, sh))| {
                                        mask & (1 << j) == 0
                                            || m.get(cc) == Some(&(name_of(*ii), sh.clone()))
                                    })
                                    && w0.iter().all(|(cc, v)| {
                                        case.loose.contains(cc) || m.get(cc) == Some(v)
                                    });
                                if !right {
                                    ok = false;
                                    break 'looks;
                                }
                            }
                        }
                        if !ok {
                            continue;
                        }
                        steps.push(RStep {
                            t: *i,
                            across,
                            before: before.clone(),
                            after: after.clone(),
                        });
                        if dfs(
                            mask | (1 << k),
                            n,
                            rev,
                            tg,
                            case,
                            w0,
                            held,
                            taken,
                            name_of,
                            horizontal,
                            sims,
                            dead,
                            steps,
                        ) {
                            return true;
                        }
                        steps.pop();
                        if *sims > PLAN_SIMS {
                            return false;
                        }
                    }
                }
            }
            dead.insert(mask);
            false
        }
        let tgv: Vec<(usize, Cell, String)> = tg.iter().map(|t| (t.0, t.1, t.2.clone())).collect();
        if dfs(
            0,
            n,
            rev,
            &tgv,
            case,
            &w0,
            &held,
            &taken,
            &name_of,
            &horizontal,
            &mut sims,
            &mut dead,
            &mut steps,
        ) {
            plans.push(steps);
        }
    }
    plans.dedup_by(|a, b| {
        a.iter().map(|s| (s.t, s.across)).collect::<Vec<_>>()
            == b.iter().map(|s| (s.t, s.across)).collect::<Vec<_>>()
    });
    plans
}

/// The steps of one rail plan step: temporary blocks and rails on before and after the rail, all off after it.
fn plan_block(case: &Case, st: &RStep) -> Vec<PStep> {
    let mut v = Vec::new();
    let on = |list: &[(Cell, bool)], v: &mut Vec<PStep>| {
        for (q, post) in list {
            if *post {
                v.push(PStep::new('T', add(*q, [0, -1, 0])));
            }
            v.push(PStep::new('R', *q));
        }
    };
    on(&st.before, &mut v);
    v.push(PStep::new(
        if st.across { 'W' } else { 'P' },
        case.cells[st.t].0,
    ));
    if case.cells[st.t].4 {
        v.push(PStep::new('B', case.cells[st.t].0));
    }
    on(&st.after, &mut v);
    for (q, post) in st.after.iter().chain(st.before.iter()).rev() {
        v.push(PStep::new('Q', *q));
        if *post {
            v.push(PStep::new('U', add(*q, [0, -1, 0])));
        }
    }
    v
}

/// Gives every step of `steps` something to click on: where a placement has no allowed face with a block to click, a temporary block
/// goes on a free allowed face first (a rail: under it), taken away at the end. The blocks standing are tracked as the micro-simulator
/// finds them: the context, the ground, what the steps placed.
fn fix_clicks(case: &Case, steps: &[PStep]) -> Vec<PStep> {
    let mut solid: HashSet<Cell> = case
        .context
        .iter()
        .filter(|t| clickable_name(&t.2.name))
        .map(|t| t.0)
        .collect();
    let taken: HashSet<Cell> = case
        .cells
        .iter()
        .map(|t| t.0)
        .chain(case.occupied_at_start())
        .chain(case.free.iter().copied())
        .collect();
    let ground = case.ground;
    let can = |c: Cell, mask: u8, solid: &HashSet<Cell>| -> bool {
        (0..6).any(|f| {
            mask & (1 << f) != 0 && {
                let q = add(c, FACES[f]);
                solid.contains(&q) || ground.is_some_and(|g| q[1] <= g)
            }
        })
    };
    let mut out: Vec<PStep> = Vec::new();
    let mut autos: Vec<Cell> = Vec::new();
    for st in steps {
        let (mask, name): (u8, String) = match st.k {
            'P' | 'W' | 'N' | 'E' => case
                .target(st.c)
                .map(|ti| {
                    let t = &case.cells[ti];
                    (
                        if t.1.name == "water" || t.1.name == "lava" {
                            0b11_1111
                        } else {
                            t.3
                        },
                        t.1.name.clone(),
                    )
                })
                .unwrap_or((0b11_1111, String::new())),
            'R' => (1, "rail".into()),
            'T' => (0b11_1111, "temp".into()),
            _ => (0b11_1111, String::new()),
        };
        if matches!(st.k, 'P' | 'W' | 'N' | 'E' | 'R' | 'T') && !can(st.c, mask, &solid) {
            let spot = (0..6)
                .filter(|f| mask & (1 << f) != 0)
                .map(|f| add(st.c, FACES[f]))
                .filter(|q| !taken.contains(q) && !autos.contains(q) && !solid.contains(q))
                .min_by_key(|q| !can(*q, 0b11_1111, &solid));
            if let Some(q) = spot {
                out.push(PStep::new('T', q));
                autos.push(q);
                solid.insert(q);
            }
        }
        out.push(st.clone());
        match st.k {
            'P' | 'W' | 'N' | 'E'
                if clickable_name(&name) && !super::super::rails::is_rail(&name) =>
            {
                solid.insert(st.c);
            }
            'T' => {
                solid.insert(st.c);
            }
            'U' | 'X' => {
                solid.remove(&st.c);
            }
            _ => {}
        }
    }
    for q in autos.iter().rev() {
        if solid.contains(q) {
            out.push(PStep::new('U', *q));
        }
    }
    out
}

/// Candidates that build the rails by `plan`: the click-greedy build (or the base order) of the others with the rails taken out, the
/// plan's steps in the place of the last rail, every step given something to click on.
fn plan_cands(case: &Case, others: &[usize], plan: &[RStep], tag: &str) -> Vec<Cand> {
    let rails: HashSet<Cell> = rail_targets(case).iter().map(|t| t.1).collect();
    let block: Vec<PStep> = plan.iter().flat_map(|st| plan_block(case, st)).collect();
    let temps = plan
        .iter()
        .map(|s| s.before.len() + s.after.len())
        .sum::<usize>();
    let feats = |how: &str| {
        vec![
            format!("o:rail_plan_{how}"),
            format!("t:plan_{tag}"),
            format!("t:plan_temps{}", temps.min(4)),
        ]
    };
    let mut v = Vec::new();
    // the base order of the others, then the plan
    let mut s = steps_of(case, others, false);
    s.extend(block.iter().cloned());
    v.push(Cand {
        steps: fix_clicks(case, &s),
        feats: feats("others_first"),
        level: 0,
    });
    // the click-greedy seeds with the plan where their last rail was
    for seed in click_seeds(case) {
        let last = seed
            .steps
            .iter()
            .rposition(|s| is_place(s.k) && rails.contains(&s.c));
        let Some(last) = last else { continue };
        let mut s: Vec<PStep> = Vec::new();
        for (i, st) in seed.steps.iter().enumerate() {
            if st.k == 'B' && rails.contains(&st.c) {
                continue;
            }
            if is_place(st.k) && rails.contains(&st.c) {
                if i == last {
                    s.extend(block.iter().cloned());
                }
                continue;
            }
            s.push(st.clone());
        }
        v.push(Cand {
            steps: fix_clicks(case, &s),
            feats: feats("greedy"),
            level: 0,
        });
    }
    v
}

/// The cells a temporary rail cannot take: the target rails and what stands at the start. The cell of another target can hold one until
/// that target is placed (a corner's missing leg is the cell of the block that goes there later).
fn rail_blocked(case: &Case) -> HashSet<Cell> {
    rail_targets(case)
        .iter()
        .map(|t| t.1)
        .chain(case.occupied_at_start())
        .collect()
}

/// The free cells a rail's wanted shape links to that no target rail holds, with the rail they serve: a temporary rail there forces the
/// corner or the slope.
fn link_spots(case: &Case) -> Vec<(Cell, Cell)> {
    let taken = rail_blocked(case);
    let mut v: Vec<(Cell, Cell)> = Vec::new();
    for (_, c, shape) in rail_targets(case) {
        for l in super::super::rails::links(c, &shape) {
            if taken.contains(&l) || v.iter().any(|t| t.0 == l && t.1 == c) {
                continue;
            }
            if case.ground.is_some_and(|g| l[1] <= g) {
                continue;
            }
            v.push((l, c));
        }
    }
    v
}

/// A temporary rail for the rail it serves: put down right before that rail, taken away right after it, after the step after it, or at the
/// end; on the cells its shape links to first, then the free horizontal neighbours of every rail. A cell with no block under it gets a
/// temporary block there first (a rail in the air: a slope that climbs to a cell the pattern leaves empty).
fn with_serve(case: &Case, base: &Cand) -> Vec<Cand> {
    let mut spots: Vec<(Cell, Cell, &str)> = link_spots(case)
        .into_iter()
        .map(|(q, r)| (q, r, "link"))
        .collect();
    let taken: HashSet<Cell> = case
        .cells
        .iter()
        .map(|t| t.0)
        .chain(case.occupied_at_start())
        .collect();
    let blocked = rail_blocked(case);
    let solid: HashSet<Cell> = case
        .cells
        .iter()
        .map(|t| (t.0, &t.1.name))
        .chain(case.context.iter().map(|t| (t.0, &t.2.name)))
        .filter(|(_, n)| clickable_name(n) && !super::super::rails::is_rail(n))
        .map(|t| t.0)
        .collect();
    let held =
        |q: Cell| solid.contains(&add(q, [0, -1, 0])) || case.ground.is_some_and(|g| q[1] - 1 <= g);
    for (_, c, _) in rail_targets(case) {
        for f in &FACES[2..] {
            for dy in [0, 1, -1] {
                let q = add(add(c, *f), [0, dy, 0]);
                if blocked.contains(&q)
                    || spots.iter().any(|t| t.0 == q && t.1 == c)
                    || q.iter().any(|x| x.abs() > 3)
                    || case.ground.is_some_and(|g| q[1] <= g)
                {
                    continue;
                }
                spots.push((q, c, "side"));
            }
        }
    }
    let mut v = Vec::new();
    for (q, rc, why) in spots {
        let Some(j) = base.steps.iter().position(|s| s.c == rc && is_place(s.k)) else {
            continue;
        };
        // the cell of a block the candidate places later may hold the temporary rail until then
        let real = base.steps.iter().position(|s| s.c == q);
        if real.is_some_and(|r| r <= j || !is_place(base.steps[r].k)) {
            continue;
        }
        // with its own temporary block under it when nothing holds it
        let under = add(q, [0, -1, 0]);
        let post = if held(q) {
            [(PStep::new('R', q), PStep::new('Q', q), "rail")]
        } else if !taken.contains(&under) && base.steps.iter().all(|s| s.c != under) {
            [(PStep::new('R', q), PStep::new('Q', q), "rail_post")]
        } else {
            continue;
        };
        for (on, off, kind) in post {
            for (at, nm) in [
                (1usize, "right_after"),
                (2, "after_next"),
                (usize::MAX, "end"),
            ] {
                let mut s = base.steps.clone();
                let mut ons = Vec::new();
                let mut offs = Vec::new();
                if kind == "rail_post" {
                    ons.push(PStep::new('T', under));
                    offs.push(PStep::new('U', under));
                }
                ons.push(on.clone());
                offs.insert(0, off.clone());
                let n_on = ons.len();
                for (k, st) in ons.into_iter().enumerate() {
                    s.insert(j + k, st);
                }
                // the rail step is now at j + n_on; the temporaries come off `at` steps after it
                let pos = if at == usize::MAX {
                    s.len()
                } else {
                    (j + n_on + at).min(s.len())
                };
                for (k, st) in offs.into_iter().enumerate() {
                    s.insert((pos + k).min(s.len()), st);
                }
                // the temporary rail comes off before the block of its cell goes there
                let off_at = s.iter().position(|st| st.k == 'Q' && st.c == q);
                let real_at = s.iter().position(|st| st.c == q && is_place(st.k));
                if matches!((off_at, real_at), (Some(a), Some(b)) if a > b) {
                    continue;
                }
                let mut feats = base.feats.clone();
                feats.push(format!("t:{kind}_{why}:{}", dir_feat(q)));
                feats.push(format!("t:off_{nm}"));
                v.push(Cand {
                    steps: s,
                    feats,
                    level: base.level + 1,
                });
            }
        }
    }
    v
}

/// The look of a rail when it is put down: every rail looking across, and each alone (the other axis than its own shape's).
fn with_look(case: &Case, base: &Cand) -> Vec<Cand> {
    let rails: HashSet<Cell> = rail_targets(case).iter().map(|t| t.1).collect();
    let idx: Vec<usize> = base
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| is_place(s.k) && rails.contains(&s.c))
        .map(|(i, _)| i)
        .collect();
    let mut v = Vec::new();
    let flip = |s: &PStep| PStep {
        k: if s.k == 'P' { 'W' } else { 'P' },
        ..s.clone()
    };
    if idx.len() > 1 {
        let mut s = base.steps.clone();
        for &i in &idx {
            s[i] = flip(&s[i]);
        }
        let mut feats = base.feats.clone();
        feats.push("l:all".into());
        v.push(Cand {
            steps: s,
            feats,
            level: base.level + 1,
        });
    }
    for &i in &idx {
        let mut s = base.steps.clone();
        s[i] = flip(&s[i]);
        let mut feats = base.feats.clone();
        feats.push("l:one".into());
        v.push(Cand {
            steps: s,
            feats,
            level: base.level + 1,
        });
    }
    v
}

fn clickable_name(n: &str) -> bool {
    !(n == "water"
        || n == "lava"
        || n == "redstone_wire"
        || n == "tripwire"
        || n == "light"
        || dry::is_air(n))
}

/// The cells of a bridge of temporary blocks that ends at `to`, the first next to something to click on (`ok`): a breadth-first walk
/// through the cells that are not `blocked`, at most 4 long, within the micro world's reach. Just `[to]` when it already has something.
fn bridge(to: Cell, blocked: &dyn Fn(Cell) -> bool, ok: &dyn Fn(Cell) -> bool) -> Vec<Cell> {
    if ok(to) {
        return vec![to];
    }
    let mut prev: HashMap<Cell, Cell> = HashMap::new();
    let mut queue: std::collections::VecDeque<(Cell, usize)> = std::collections::VecDeque::new();
    queue.push_back((to, 0));
    prev.insert(to, to);
    while let Some((c, d)) = queue.pop_front() {
        if d >= 4 {
            continue;
        }
        for f in FACES {
            let q = add(c, f);
            if prev.contains_key(&q)
                || blocked(q)
                || q[0].abs() > 6
                || q[2].abs() > 6
                || q[1].abs() > 6
            {
                continue;
            }
            prev.insert(q, c);
            if ok(q) {
                // walk back from q to `to`: the bridge in the order it is laid
                let mut path = vec![q];
                let mut at = q;
                while at != to {
                    at = prev[&at];
                    path.push(at);
                }
                return path;
            }
            queue.push_back((q, d + 1));
        }
    }
    vec![to]
}

/// The click-greedy order (deterministic): place, in the base order, the first cell that has something to click on an allowed face
/// (the ground, an anchor, a cell placed); when none has, the first one gets a temporary block on an allowed face that is free in the
/// pattern. Two candidates: temporaries taken away at the end, and right after the cell they serve.
fn click_seeds(case: &Case) -> Vec<Cand> {
    let mut v = click_seed_run(case, false);
    for c in click_seed_run(case, true) {
        if !v.iter().any(|d| d.steps == c.steps) {
            v.push(c);
        }
    }
    v
}

/// One click-greedy run; `from_end`: when no cell has anything to click on, the bridge serves the last cell of the base order (the hard
/// cell, often the one the others stand on) and not the first.
fn click_seed_run(case: &Case, from_end: bool) -> Vec<Cand> {
    let n = case.cells.len();
    let pl: Vec<bool> = case
        .cells
        .iter()
        .map(|t| plain(&t.1.name, &t.1.spec))
        .collect();
    let mut rest: Vec<usize> = (0..n).collect();
    rest.sort_by_key(|&i| {
        (
            case.cells[i].0[1],
            !pl[i],
            case.cells[i].0 == [0, 0, 0],
            case.cells[i].0,
        )
    });
    let mut solid: HashSet<Cell> = case
        .context
        .iter()
        .filter(|t| clickable_name(&t.2.name))
        .map(|t| t.0)
        .collect();
    let targets: HashSet<Cell> = case.cells.iter().map(|t| t.0).collect();
    let taken: HashSet<Cell> = targets
        .iter()
        .copied()
        .chain(case.occupied_at_start())
        .chain(case.free.iter().copied())
        .collect();
    let ground = case.ground;
    let can = |c: Cell, mask: u8, solid: &HashSet<Cell>| -> bool {
        (0..6).any(|f| {
            mask & (1 << f) != 0 && {
                let q = add(c, FACES[f]);
                solid.contains(&q) || ground.is_some_and(|g| q[1] <= g)
            }
        })
    };
    let mut steps: Vec<PStep> = Vec::new();
    let mut temps: Vec<(Cell, usize)> = Vec::new();
    // how many of the last temporaries belong to the cell about to be placed (a bridge of more than one)
    let mut fresh = 0usize;
    while !rest.is_empty() {
        let mask_of = |i: usize| {
            let t = &case.cells[i];
            if t.1.name == "water" || t.1.name == "lava" {
                0b11_1111
            } else {
                t.3
            }
        };
        let pick = rest
            .iter()
            .position(|&i| can(case.cells[i].0, mask_of(i), &solid));
        let k = match pick {
            Some(k) => k,
            None => {
                // a temporary on the first allowed face that is free in the pattern (and itself has something to click on)
                let at = if from_end { rest.len() - 1 } else { 0 };
                let i = rest[at];
                let c = case.cells[i].0;
                let m = mask_of(i);
                let spot = (0..6)
                    .filter(|f| m & (1 << f) != 0)
                    .map(|f| add(c, FACES[f]))
                    .filter(|q| !taken.contains(q) && !temps.iter().any(|t| t.0 == *q))
                    .min_by_key(|q| !can(*q, 0b11_1111, &solid));
                match spot {
                    Some(q) => {
                        // a spot with nothing to click on is reached by a bridge of temporaries from the nearest cell that has
                        let blocked = |c: Cell| {
                            taken.contains(&c)
                                || solid.contains(&c)
                                || temps.iter().any(|t| t.0 == c)
                                || ground.is_some_and(|g| c[1] <= g)
                        };
                        let chain = bridge(q, &blocked, &|c| can(c, 0b11_1111, &solid));
                        for b in chain {
                            steps.push(PStep::new('T', b));
                            temps.push((b, steps.len()));
                            solid.insert(b);
                            fresh += 1;
                        }
                        at
                    }
                    None => at,
                }
            }
        };
        let i = rest.remove(k);
        let (c, w, _, _, logged) = &case.cells[i];
        let src = w.name == "water" || w.name == "lava";
        steps.push(PStep::new(if src { 'B' } else { 'P' }, *c));
        if *logged {
            steps.push(PStep::new('B', *c));
        }
        if clickable_name(&w.name) && !src {
            solid.insert(*c);
        }
        let n_temps = temps.len();
        for t in temps[n_temps - fresh.min(n_temps)..].iter_mut() {
            t.1 = steps.len();
        }
        fresh = 0;
    }
    let mut at_end = steps.clone();
    for (q, _) in temps.iter().rev() {
        at_end.push(PStep::new('U', *q));
    }
    let mut v = vec![Cand {
        steps: at_end,
        feats: vec!["o:click".into(), format!("t:auto{}", temps.len().min(3))],
        level: 0,
    }];
    if !temps.is_empty() {
        // each temporary taken away right after the cell it was put for
        let mut s2 = steps.clone();
        for (q, after) in temps.iter().rev() {
            s2.insert((*after).min(s2.len()), PStep::new('U', *q));
        }
        v.push(Cand {
            steps: s2,
            feats: vec!["o:click".into(), "t:auto_after".into()],
            level: 0,
        });
    }
    v
}

pub struct Found {
    pub steps: Vec<PStep>,
    pub checks: usize,
    pub level: u8,
}

/// The bounded breadth-first search: level 0 (orders), level 1 (one temporary on the 6 best orders), level 2 (a second temporary on the 3
/// best level-1 candidates); within a level the learned statistic orders the candidates. Every candidate is checked; each is logged.
pub fn search(
    micro: &mut Micro,
    case: &Case,
    key: &str,
    stats: &Stats,
    budget: usize,
    log: &mut Vec<String>,
) -> Option<Found> {
    search_full(micro, case, key, stats, budget, log).0
}

/// The candidate that came nearest in a search that found nothing, for the table of unsolved patterns.
#[derive(Clone, Debug)]
pub struct Best {
    pub steps: Vec<PStep>,
    pub out: Outcome,
    pub level: u8,
    pub checks: usize,
}

/// `search`, and on a miss the nearest candidate (fewest wrong cells, the latest missing click).
pub fn search_full(
    micro: &mut Micro,
    case: &Case,
    key: &str,
    stats: &Stats,
    budget: usize,
    log: &mut Vec<String>,
) -> (Option<Found>, Option<Best>) {
    let mut best: Option<((usize, std::cmp::Reverse<usize>), Best)> = None;
    let rails = case.cells.iter().any(|t| t.1.name.ends_with("rail"));
    let mut checks = 0usize;
    let mut level: Vec<Cand> = click_seeds(case);
    if rails {
        level.extend(rail_seeds(case));
    }
    for (o, f) in orders(case) {
        for bl in [false, true] {
            if bl && !case.cells.iter().any(|t| t.4) {
                continue;
            }
            let mut feats = f.clone();
            if bl {
                feats.push("b:last".into());
            }
            level.push(Cand {
                steps: steps_of(case, &o, bl),
                feats,
                level: 0,
            });
        }
    }
    for lv in 0..3u8 {
        level.sort_by(|a, b| {
            stats
                .score(&case.kind, &b.feats)
                .partial_cmp(&stats.score(&case.kind, &a.feats))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut tried: Vec<((usize, std::cmp::Reverse<usize>), Cand)> = Vec::new();
        for c in level {
            if checks >= budget {
                return (None, best.map(|b| b.1));
            }
            let t0 = std::time::Instant::now();
            let out = micro.check(case, &c.steps);
            checks += 1;
            log.push(log_line(
                key,
                &case.kind,
                c.level,
                &c.feats,
                &out,
                &c.steps,
                t0.elapsed().as_micros(),
            ));
            if out.ok {
                return (
                    Some(Found {
                        steps: out.steps,
                        checks,
                        level: lv,
                    }),
                    None,
                );
            }
            // a candidate that fails later is nearer: a click missing at step 9 beats one missing at step 0
            let k = (out.wrong, std::cmp::Reverse(out.noclick.unwrap_or(0)));
            if best.as_ref().is_none_or(|b| k < b.0) {
                best = Some((
                    k,
                    Best {
                        steps: c.steps.clone(),
                        out,
                        level: c.level,
                        checks,
                    },
                ));
            }
            tried.push((k, c));
        }
        if lv == 2 {
            break;
        }
        tried.sort_by_key(|t| t.0);
        let keep = if lv == 0 { 6 } else { 3 };
        level = tried
            .into_iter()
            .take(keep)
            .flat_map(|(_, c)| {
                let mut v = Vec::new();
                if rails {
                    v.extend(with_look(case, &c));
                    v.extend(with_serve(case, &c));
                }
                v.extend(with_temp(case, &c, rails));
                v
            })
            .collect();
    }
    (None, best.map(|b| b.1))
}

// ------------------------------------------------------------------------------------------------ the registry

#[derive(Clone, Debug)]
pub struct Proc {
    pub pat: Pattern,
    pub steps: Vec<PStep>,
    pub checks: usize,
    pub ctx: bool,
    /// a context variant: the cells standing before it (canonical frame) that the generic procedure fails with
    pub context: Vec<(Cell, String)>,
}

impl Proc {
    pub fn key(&self) -> String {
        proc_key(&self.pat, &self.context)
    }
}

/// The registry key: the pattern's, and for a context variant the context cells.
pub fn proc_key(p: &Pattern, ctx: &[(Cell, String)]) -> String {
    let mut k = p.key();
    if !ctx.is_empty() {
        k.push_str("|ctx ");
        for (c, st) in ctx {
            let _ = write!(k, "{},{},{}={};", c[0], c[1], c[2], st);
        }
    }
    k
}

#[derive(Default, Debug, Clone)]
pub struct Registry {
    pub procs: BTreeMap<String, Proc>,
}

impl Registry {
    pub fn read(text: &str) -> Result<Registry, String> {
        let mut r = Registry::default();
        let mut lines = text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
        match lines.next() {
            Some(l) if l.trim() == format!("AIPPROCS {VERSION}") => {}
            other => return Err(format!("not AIPPROCS {VERSION}: {other:?}")),
        }
        let mut cur: Option<Proc> = None;
        for l in lines {
            let f: Vec<&str> = l.split_whitespace().collect();
            let int = |s: &str| s.parse::<i32>().map_err(|e| format!("{l}: {e}"));
            match f.first().copied() {
                Some("pattern") if f.len() >= 10 => {
                    cur = Some(Proc {
                        pat: Pattern {
                            kind: f[1].to_string(),
                            cells: vec![],
                            ground: if f[3] == "-" { None } else { Some(int(f[3])?) },
                            anchors: vec![],
                        },
                        steps: vec![],
                        checks: f[7].parse().unwrap_or(0),
                        ctx: f[9] == "1",
                        context: vec![],
                    })
                }
                Some("c") if f.len() == 5 => {
                    let p = cur.as_mut().ok_or("c outside a pattern")?;
                    p.pat
                        .cells
                        .push(([int(f[1])?, int(f[2])?, int(f[3])?], f[4].to_string()));
                }
                Some("a") if f.len() == 5 => {
                    let p = cur.as_mut().ok_or("a outside a pattern")?;
                    p.pat
                        .anchors
                        .push(([int(f[1])?, int(f[2])?, int(f[3])?], f[4].to_string()));
                }
                Some("x") if f.len() == 5 => {
                    let p = cur.as_mut().ok_or("x outside a pattern")?;
                    p.context
                        .push(([int(f[1])?, int(f[2])?, int(f[3])?], f[4].to_string()));
                }
                Some("s") if f.len() == 6 => {
                    let p = cur.as_mut().ok_or("s outside a pattern")?;
                    let k = f[1].chars().next().ok_or("step kind")?;
                    p.steps.push(PStep {
                        k,
                        c: [int(f[2])?, int(f[3])?, int(f[4])?],
                        face: if f[5] == "-" {
                            None
                        } else {
                            Some(int(f[5])? as u8)
                        },
                    });
                }
                Some("end") => {
                    let mut p = cur.take().ok_or("end outside a pattern")?;
                    p.pat.cells.sort();
                    p.pat.anchors.sort();
                    p.context.sort();
                    r.procs.insert(p.key(), p);
                }
                _ => return Err(format!("bad line: {l}")),
            }
        }
        Ok(r)
    }

    pub fn write(&self) -> String {
        let mut s = format!(
            "AIPPROCS {VERSION}\n# procedure registry (rust/aipbot/src/build/sequence/procs.rs): one verified step sequence per canonical pattern\n"
        );
        for p in self.procs.values() {
            let _ = writeln!(
                s,
                "pattern {} ground {} cells {} checks {} ctx {}",
                p.pat.kind,
                p.pat.ground.map_or("-".into(), |g| g.to_string()),
                p.pat.cells.len(),
                p.checks,
                p.ctx as u8
            );
            for (c, st) in &p.pat.cells {
                let _ = writeln!(s, "c {} {} {} {}", c[0], c[1], c[2], st);
            }
            for (c, st) in &p.pat.anchors {
                let _ = writeln!(s, "a {} {} {} {}", c[0], c[1], c[2], st);
            }
            for (c, st) in &p.context {
                let _ = writeln!(s, "x {} {} {} {}", c[0], c[1], c[2], st);
            }
            for st in &p.steps {
                let _ = writeln!(s, "s {}", st.text());
            }
            s.push_str("end\n");
        }
        s
    }

    /// The procedure for a pattern in its own frame (steps mapped back from the canonical one).
    pub fn lookup(&self, p: &Pattern) -> Option<(Vec<PStep>, &Proc)> {
        let (cp, tf) = p.canonical();
        let pr = self.procs.get(&cp.key())?;
        Some((pr.steps.iter().map(|s| tf.step_inv(s)).collect(), pr))
    }

    /// Register steps found in the pattern's own frame (stored canonically).
    pub fn insert(&mut self, p: &Pattern, steps: &[PStep], checks: usize, ctx: bool) {
        let (cp, tf) = p.canonical();
        let steps = steps.iter().map(|s| tf.step(s)).collect();
        self.procs.insert(
            cp.key(),
            Proc {
                pat: cp,
                steps,
                checks,
                ctx,
                context: Vec::new(),
            },
        );
    }

    /// Register a context variant: steps that make the pattern with `ctx` standing (both in the pattern's frame).
    pub fn insert_ctx(
        &mut self,
        p: &Pattern,
        ctx: &[(Cell, String)],
        steps: &[PStep],
        checks: usize,
    ) {
        let (cp, tf) = p.canonical();
        let mut context: Vec<(Cell, String)> =
            ctx.iter().map(|(c, s)| (tf.pos(*c), tf.spec(s))).collect();
        context.sort();
        let pr = Proc {
            pat: cp,
            steps: steps.iter().map(|s| tf.step(s)).collect(),
            checks,
            ctx: true,
            context,
        };
        self.procs.insert(pr.key(), pr);
    }

    /// The procedure for a pattern with `ctx` standing: its context variant if one is registered, else the generic one.
    pub fn lookup_ctx(&self, p: &Pattern, ctx: &[(Cell, String)]) -> Option<Vec<PStep>> {
        let (cp, tf) = p.canonical();
        let mut context: Vec<(Cell, String)> =
            ctx.iter().map(|(c, s)| (tf.pos(*c), tf.spec(s))).collect();
        context.sort();
        match self.procs.get(&proc_key(&cp, &context)) {
            Some(pr) => Some(pr.steps.iter().map(|s| tf.step_inv(s)).collect()),
            None => self.lookup(p).map(|t| t.0),
        }
    }
}

/// Look a pattern up; on a miss search (in the canonical frame) and register. Returns the steps in the pattern's frame, or None.
pub fn solve(
    micro: &mut Micro,
    reg: &mut Registry,
    p: &Pattern,
    stats: &Stats,
    budget: usize,
    log: &mut Vec<String>,
) -> Option<Vec<PStep>> {
    if let Some((s, _)) = reg.lookup(p) {
        return Some(s);
    }
    let (cp, tf) = p.canonical();
    let found = search(micro, &Case::of(&cp), &cp.key(), stats, budget, log)?;
    reg.procs.insert(
        cp.key(),
        Proc {
            pat: cp,
            steps: found.steps.clone(),
            checks: found.checks,
            ctx: false,
            context: Vec::new(),
        },
    );
    Some(found.steps.iter().map(|s| tf.step_inv(s)).collect())
}

/// The case of a pattern instance with the cells the plan places before it (within `CTX`, `before(cell)`) standing as context.
pub fn context_case(m: &Model, i: u32, p: &Pattern, before: &dyn Fn(Cell) -> bool) -> Case {
    let o = m.cells[i as usize];
    let mut case = Case::of(p);
    let inside: HashSet<Cell> = p.cells.iter().map(|t| t.0).collect();
    for dx in -CTX..=CTX {
        for dy in -CTX..=CTX {
            for dz in -CTX..=CTX {
                let r = [dx, dy, dz];
                let q = add(o, r);
                if inside.contains(&r) || case.context.iter().any(|t| t.0 == r) || !before(q) {
                    continue;
                }
                if let Some(j) = m.at(q) {
                    // standing as the plan leaves it then (a piston retracted, an observer unpowered, a waterlogged block dry until
                    // its bucket), judged against its wanted state
                    let w = &m.want[j as usize];
                    case.context
                        .push((r, m.place_spec[j as usize].clone(), w.clone()));
                }
            }
        }
    }
    case.ground = if o[1] <= CTX { Some(-o[1] - 1) } else { None };
    // what the context stands on, even beyond CTX
    let mut have: Vec<(Cell, String)> = case.context.iter().map(|t| (t.0, t.1.clone())).collect();
    let n0 = have.len();
    add_supports(m, o, &mut have, &|r| inside.contains(&r));
    for (r, st) in have.split_off(n0) {
        case.context.push((r, st.clone(), want_of(&st)));
    }
    case
}

// ------------------------------------------------------------------------------------------------ a blueprint run

#[derive(Default, Debug)]
pub struct RunReport {
    /// per kind: (instances, unique patterns, solved patterns, registry hits, unsolved patterns, context failures, corrected,
    /// context variants, context failures left)
    pub kinds: BTreeMap<String, [usize; 9]>,
    pub checks: u64,
    pub secs: f64,
    /// time spent inside checks, summed over threads: checks / busy = one thread's rate
    pub busy: f64,
    /// micro worlds made, slots wiped
    pub worlds: u64,
    pub wiped: u64,
    /// one `U` line per unsolved pattern (`unsolved_line`)
    pub unsolved: Vec<String>,
}

impl RunReport {
    pub fn lines(&self) -> String {
        let mut s = String::new();
        let mut tot = [0usize; 9];
        for (k, v) in &self.kinds {
            let _ = writeln!(
                s,
                "KIND {k:12} instances={} patterns={} solved={} hits={} unsolved={} ctx_fail={} corrected={} variants={} ctx_left={}",
                v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8]
            );
            for (t, x) in tot.iter_mut().zip(v.iter()) {
                *t += x;
            }
        }
        let _ = writeln!(
            s,
            "PROCS instances={} patterns={} solved={} hits={} unsolved={} ctx_fail={} corrected={} variants={} ctx_left={} checks={} secs={:.1} checks_per_sec={:.0} per_thread={:.0} worlds={} wiped={}",
            tot[0], tot[1], tot[2], tot[3], tot[4], tot[5], tot[6], tot[7], tot[8], self.checks, self.secs,
            self.checks as f64 / self.secs.max(1e-9), self.checks as f64 / self.busy.max(1e-9), self.worlds, self.wiped
        );
        s
    }
}

/// One unsolved pattern as a line: `U <kind> <level> <outcome> <failing step> | <wrong cells> | <steps> | <key>`. The failing step is
/// the click that found no face (its kind and cell with the wanted state), else `-`.
pub fn unsolved_line(p: &Pattern, key: &str, best: Option<&Best>) -> String {
    let Some(b) = best else {
        return format!("U\t{}\t-\tnone\t-\t\t\t{key}", p.kind);
    };
    let step = b.out.noclick.and_then(|i| {
        let st = b.steps.get(i)?;
        let want = p
            .cells
            .iter()
            .find(|t| t.0 == st.c)
            .map_or("temp".to_string(), |t| t.1.clone());
        Some(format!(
            "{}@{},{},{}={}",
            st.k, st.c[0], st.c[1], st.c[2], want
        ))
    });
    format!(
        "U\t{}\t{}\t{}\t{}\t{}\t{}\t{key}",
        p.kind,
        b.level,
        b.out.label(),
        step.unwrap_or_else(|| "-".into()),
        b.out.bad.join(" ; "),
        b.steps
            .iter()
            .map(PStep::short)
            .collect::<Vec<_>>()
            .join(" ")
    )
}

/// A context check: the item, the outcome, the pattern's registry entries after it, the candidate log.
type Checked = (usize, Ctx, Registry, Vec<String>);

/// A pattern's search: its key, what was found, the candidate log.
type Searched = (String, Option<Found>, Option<Best>, Vec<String>);

#[allow(clippy::too_many_arguments)]
/// Every hard cell of a model: its pattern solved (registry first, search on a miss), then, with `pos` (the plan position of each cell),
/// checked with the cells placed before it and corrected on a failure. Patterns are solved on `threads` threads (one Data each).
pub fn run_model(
    data_path: &str,
    m: &Model,
    pos: Option<&HashMap<Cell, usize>>,
    reg: &mut Registry,
    stats: &Stats,
    budget: usize,
    threads: usize,
    only: Option<&str>,
    log: &mut Vec<String>,
) -> Result<RunReport, String> {
    let t0 = std::time::Instant::now();
    let mut rep = RunReport::default();
    let mut inst: Vec<(u32, &'static str, Pattern)> = Vec::new();
    for i in 0..m.cells.len() as u32 {
        if let Some(k) = hard_kind(m, i).filter(|k| only.is_none_or(|o| o == *k)) {
            inst.push((i, k, pattern_at(m, i, k, RADIUS)));
        }
    }
    // unique canonical patterns
    let mut uniq: BTreeMap<String, Pattern> = BTreeMap::new();
    for (_, k, p) in &inst {
        rep.kinds.entry(k.to_string()).or_default()[0] += 1;
        let (cp, _) = p.canonical();
        uniq.entry(cp.key()).or_insert(cp);
    }
    let mut todo: Vec<(String, Pattern)> = Vec::new();
    for (key, cp) in &uniq {
        let e = rep.kinds.entry(cp.kind.clone()).or_default();
        e[1] += 1;
        if reg.procs.contains_key(key) {
            e[3] += 1;
        } else {
            todo.push((key.clone(), cp.clone()));
        }
    }
    // search the misses in parallel
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<Searched>> = Default::default();
    let checks = std::sync::atomic::AtomicU64::new(0);
    let busy = std::sync::atomic::AtomicU64::new(0);
    let worlds = std::sync::atomic::AtomicU64::new(0);
    let wiped = std::sync::atomic::AtomicU64::new(0);
    let no_data = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| {
                let Ok(d) = Data::from_file(data_path) else {
                    no_data.store(true, std::sync::atomic::Ordering::Relaxed);
                    return;
                };
                let mut micro = Micro::new(Rc::new(d));
                micro.temp_block = format!("minecraft:{}", reg_temp());
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((key, cp)) = todo.get(i) else { break };
                    let mut l = Vec::new();
                    let (f, b) = search_full(&mut micro, &Case::of(cp), key, stats, budget, &mut l);
                    if let Ok(mut r) = results.lock() {
                        r.push((key.clone(), f, b, l));
                    }
                }
                checks.fetch_add(micro.checks, std::sync::atomic::Ordering::Relaxed);
                busy.fetch_add(micro.nanos as u64, std::sync::atomic::Ordering::Relaxed);
                worlds.fetch_add(micro.worlds, std::sync::atomic::Ordering::Relaxed);
                wiped.fetch_add(micro.wiped, std::sync::atomic::Ordering::Relaxed);
            });
        }
    });
    if no_data.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(format!(
            "cannot read the block data {data_path} (--data FILE or SIM_DATA)"
        ));
    }
    let mut res = results.into_inner().map_err(|e| e.to_string())?;
    res.sort_by(|a, b| a.0.cmp(&b.0));
    for (key, f, best, l) in res {
        log.extend(l);
        let cp = uniq[&key].clone();
        let e = rep.kinds.entry(cp.kind.clone()).or_default();
        match f {
            Some(f) => {
                e[2] += 1;
                reg.procs.insert(
                    key,
                    Proc {
                        pat: cp,
                        steps: f.steps,
                        checks: f.checks,
                        ctx: false,
                        context: Vec::new(),
                    },
                );
            }
            None => {
                e[4] += 1;
                rep.unsolved.push(unsolved_line(&cp, &key, best.as_ref()));
            }
        }
    }
    // the larger context: each instance with the cells the plan places before it, at most CTX_SAMPLES different contexts per pattern;
    // checked in parallel against the registry as it stands, the results applied in instance order
    if let Some(pos) = pos {
        let mut items: Vec<(&'static str, Pattern, Case)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut per: HashMap<String, usize> = HashMap::new();
        for (i, k, p) in &inst {
            if reg.lookup(p).is_none() {
                continue;
            }
            let first = p
                .cells
                .iter()
                .filter_map(|(r, _)| pos.get(&add(m.cells[*i as usize], *r)))
                .min()
                .copied()
                .unwrap_or(0);
            let before = |q: Cell| pos.get(&q).is_some_and(|&x| x < first);
            let case = context_case(m, *i, p, &before);
            if case.context.len() <= p.anchors.len() {
                continue;
            }
            let mut sig = p.key();
            for (r, s, _) in &case.context {
                let _ = write!(sig, "|{},{},{}={}", r[0], r[1], r[2], s);
            }
            let n = per.entry(p.canonical().0.key()).or_default();
            if *n >= CTX_SAMPLES || !seen.insert(sig) {
                continue;
            }
            *n += 1;
            items.push((k, p.clone(), case));
        }
        let snapshot = reg.clone();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let results: std::sync::Mutex<Vec<Checked>> = Default::default();
        std::thread::scope(|sc| {
            for _ in 0..threads.max(1) {
                sc.spawn(|| {
                    let Ok(d) = Data::from_file(data_path) else {
                        return;
                    };
                    let mut micro = Micro::new(Rc::new(d));
                    micro.temp_block = format!("minecraft:{}", reg_temp());
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some((_, p, case)) = items.get(i) else {
                            break;
                        };
                        // only this pattern's entries: the change to apply
                        let mut r = Registry::default();
                        if let Some(pr) = snapshot.procs.get(&p.canonical().0.key()) {
                            r.procs.insert(pr.key(), pr.clone());
                        }
                        let mut l = Vec::new();
                        let c =
                            check_context(&mut micro, &mut r, p, case, stats, budget / 2, &mut l);
                        if let Ok(mut res) = results.lock() {
                            res.push((i, c, r, l));
                        }
                    }
                    checks.fetch_add(micro.checks, std::sync::atomic::Ordering::Relaxed);
                    busy.fetch_add(micro.nanos as u64, std::sync::atomic::Ordering::Relaxed);
                    worlds.fetch_add(micro.worlds, std::sync::atomic::Ordering::Relaxed);
                    wiped.fetch_add(micro.wiped, std::sync::atomic::Ordering::Relaxed);
                });
            }
        });
        let mut res = results.into_inner().map_err(|e| e.to_string())?;
        res.sort_by_key(|t| t.0);
        let mut replaced: HashSet<String> = HashSet::new();
        for (i, c, r, l) in res {
            log.extend(l);
            let (k, p, _) = &items[i];
            let e = rep.kinds.entry(k.to_string()).or_default();
            let key = p.canonical().0.key();
            match c {
                Ctx::Held => {}
                // the first correction of a pattern replaces it; a later one (found against the old entry) is kept as a variant
                Ctx::Corrected if replaced.insert(key.clone()) => {
                    e[5] += 1;
                    e[6] += 1;
                    if let Some(pr) = r.procs.get(&key) {
                        reg.procs.insert(key, pr.clone());
                    }
                }
                Ctx::Corrected | Ctx::Variant => {
                    e[5] += 1;
                    e[7] += 1;
                    for (kk, pr) in r.procs {
                        if kk != key {
                            reg.procs.insert(kk, pr);
                        } else if c == Ctx::Corrected {
                            let ctx: Vec<(Cell, String)> = items[i]
                                .2
                                .context
                                .iter()
                                .map(|t| (t.0, t.1.clone()))
                                .collect();
                            reg.insert_ctx(
                                p,
                                &ctx,
                                &pr.steps
                                    .iter()
                                    .map(|s| p.canonical().1.step_inv(s))
                                    .collect::<Vec<_>>(),
                                pr.checks,
                            );
                        }
                    }
                }
                Ctx::Kept => {
                    e[5] += 1;
                    e[8] += 1;
                }
            }
        }
    }
    rep.checks += checks.load(std::sync::atomic::Ordering::Relaxed);
    rep.secs = t0.elapsed().as_secs_f64();
    rep.busy = busy.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e9;
    rep.worlds = worlds.load(std::sync::atomic::Ordering::Relaxed);
    rep.wiped = wiped.load(std::sync::atomic::Ordering::Relaxed);
    Ok(rep)
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Ctx {
    /// the registered procedure makes the pattern with the context standing
    Held,
    /// it did not; one found in the context, that also makes the bare pattern, replaced it
    Corrected,
    /// it did not; the one found in the context fails the bare pattern: registered as a context variant, the generic one stays
    Variant,
    /// it did not and nothing was found in the context within the budget (the candidates are in the log)
    Kept,
}

/// A registered procedure checked in a larger context; on a failure the corrected version found there replaces it when it still makes
/// the bare pattern (the registry stays generic), else it is registered as a variant for that context.
pub fn check_context(
    micro: &mut Micro,
    reg: &mut Registry,
    p: &Pattern,
    case: &Case,
    stats: &Stats,
    budget: usize,
    log: &mut Vec<String>,
) -> Ctx {
    let Some((steps, _)) = reg.lookup(p) else {
        return Ctx::Kept;
    };
    if micro.check(case, &steps).ok {
        return Ctx::Held;
    }
    let key = format!("ctx {}", p.key());
    if let Some(f) = search(micro, case, &key, stats, budget, log) {
        if micro.check(&Case::of(p), &f.steps).ok {
            reg.insert(p, &f.steps, f.checks, true);
            return Ctx::Corrected;
        }
        let ctx: Vec<(Cell, String)> = case.context.iter().map(|t| (t.0, t.1.clone())).collect();
        reg.insert_ctx(p, &ctx, &f.steps, f.checks);
        return Ctx::Variant;
    }
    Ctx::Kept
}

fn reg_temp() -> String {
    std::env::var("PROCS_TEMP_BLOCK").unwrap_or_else(|_| "dirt".into())
}

/// The plan position of every placed cell (`make`'s global order).
pub fn positions(m: &Model, g: &super::edges::Graph, seq: &[u32]) -> HashMap<Cell, usize> {
    let mut pos = HashMap::new();
    for (k, &n) in seq.iter().enumerate() {
        if let super::edges::Step::Place(i) = g.nodes[n as usize] {
            pos.insert(m.cells[i as usize], k);
        }
    }
    pos
}

/// The registry of generic vanilla patterns kept in the repository (`rust/aipbot/data/procs.txt`).
pub fn builtin() -> Result<Registry, String> {
    Registry::read(include_str!("../../../data/procs.txt"))
}

/// `aipbot sequence procs <blueprint.litematic> [--registry R] [--write] [--log L] [--budget N] [--threads N] [--context]`
pub fn main(args: &[String]) -> Result<(), String> {
    let pos_args = super::positional(args);
    let f = pos_args.first().ok_or("procs: blueprint")?;
    let bp = super::read_bp(f)?;
    let reg_path = super::opt(args, "--registry");
    let mut reg = match reg_path {
        Some(p) => match std::fs::read_to_string(p) {
            Ok(t) => Registry::read(&t)?,
            Err(_) => Registry::default(),
        },
        None => builtin()?,
    };
    let log_path = super::opt(args, "--log");
    let stats = log_path
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| Stats::from_log(&t))
        .unwrap_or_default();
    let before = reg.procs.len();
    let m = Model::new(&bp);
    let ctx = args.iter().any(|a| a == "--context");
    let pos = if ctx {
        let mk = super::make(&bp, super::num(args, "--areas", 64), "dirt");
        Some(positions(&mk.model, &mk.graph, &mk.order.seq))
    } else {
        None
    };
    let mut log = Vec::new();
    let rep = run_model(
        &super::data_path(args),
        &m,
        pos.as_ref(),
        &mut reg,
        &stats,
        super::num(args, "--budget", BUDGET),
        super::threads(args),
        super::opt(args, "--kind"),
        &mut log,
    )?;
    print!("{}", rep.lines());
    if let Some(p) = super::opt(args, "--unsolved") {
        std::fs::write(p, rep.unsolved.join("\n") + "\n").map_err(|e| format!("{p}: {e}"))?;
    }
    println!(
        "REGISTRY before={} after={} path={}",
        before,
        reg.procs.len(),
        reg_path.unwrap_or("(built in)")
    );
    if args.iter().any(|a| a == "--write") {
        let p = reg_path.ok_or("--write needs --registry PATH")?;
        std::fs::write(p, reg.write()).map_err(|e| format!("{p}: {e}"))?;
    }
    if let Some(p) = log_path {
        use std::io::Write as _;
        let mut fh = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .map_err(|e| format!("{p}: {e}"))?;
        for l in &log {
            writeln!(fh, "{l}").map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn data() -> Rc<Data> {
        Rc::new(
            Data::from_file(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tools/sim/data/data-1.21.1.json"
            ))
            .expect("data"),
        )
    }

    fn pat(kind: &str, ground: Option<i32>, cells: &[([i32; 3], &str)]) -> Pattern {
        let mut c: Vec<(Cell, String)> = cells
            .iter()
            .map(|(p, s)| (*p, format!("minecraft:{s}")))
            .collect();
        c.sort();
        Pattern {
            kind: kind.into(),
            cells: c,
            ground,
            anchors: vec![],
        }
    }

    fn solve_and_report(p: &Pattern) -> (Vec<PStep>, Micro, Vec<String>) {
        let mut micro = Micro::new(data());
        let mut reg = Registry::default();
        let mut log = Vec::new();
        let steps = solve(&mut micro, &mut reg, p, &Stats::default(), BUDGET, &mut log);
        eprintln!(
            "{}: {} checks, {:.0}/s, steps {:?}",
            p.kind,
            micro.checks,
            micro.per_sec(),
            steps
                .as_ref()
                .map(|s| s.iter().map(PStep::text).collect::<Vec<_>>())
        );
        let steps = steps.unwrap_or_else(|| {
            panic!(
                "no procedure for {p:?}; log tail {:?}",
                log.iter().rev().take(5).collect::<Vec<_>>()
            )
        });
        // the registry round trip gives the same steps, and they check out in the pattern's frame
        let reg2 = Registry::read(&reg.write()).expect("registry reads back");
        let (back, _) = reg2.lookup(p).expect("registered");
        assert_eq!(back, steps);
        let out = micro.check(&Case::of(p), &steps);
        assert!(out.ok, "{out:?}");
        (steps, micro, log)
    }

    #[test]
    fn order_procs_canonical_form_is_the_same_under_rotation_and_mirror() {
        let p = pat(
            "observer",
            Some(-1),
            &[
                ([0, 0, 0], "observer[facing=north,powered=false]"),
                ([0, 0, -1], "stone"),
                ([1, 0, 1], "tnt"),
            ],
        );
        let rail = pat("rail", Some(-1), &[([0, 0, 0], "rail[shape=south_east]")]);
        assert_eq!(rail.map(Tf { q: 1, mx: true }).canonical().1, Tf::default());
        // a hopper with a rail over it keeps its frame too
        let hop = pat(
            "hopper",
            Some(-1),
            &[
                ([0, 0, 0], "hopper[facing=down,enabled=true]"),
                ([0, 1, 0], "rail[shape=east_west]"),
            ],
        );
        assert_eq!(hop.map(Tf { q: 1, mx: false }).canonical().1, Tf::default());
        let (c0, _) = p.canonical();
        for tf in Tf::all() {
            let (c1, tf1) = p.map(tf).canonical();
            assert_eq!(c0.key(), c1.key());
            let s = PStep {
                k: 'P',
                c: [1, 0, 2],
                face: Some(5),
            };
            assert_eq!(tf1.step_inv(&tf1.step(&s)), s);
        }
    }

    #[test]
    fn order_procs_l_rail_corner_beside_a_parallel_track() {
        // an L: the corner (south_east) with both legs, and a parallel track on its west side whose rails would bend into it
        let p = pat(
            "rail",
            Some(-1),
            &[
                ([0, 0, 0], "rail[shape=south_east]"),
                ([1, 0, 0], "rail[shape=east_west]"),
                ([0, 0, 1], "rail[shape=north_south]"),
                ([-1, 0, -1], "rail[shape=north_south]"),
                ([-1, 0, 0], "rail[shape=north_south]"),
                ([-1, 0, 1], "rail[shape=north_south]"),
            ],
        );
        let (steps, ..) = solve_and_report(&p);
        assert!(steps.iter().filter(|s| is_place(s.k)).count() == 6);
    }

    #[test]
    fn order_procs_art_corner_needs_a_temporary() {
        // a corner with nothing to its east beside a parallel track: no order of the cells alone makes it, a temporary does
        let p = pat(
            "rail",
            Some(-1),
            &[
                ([0, 0, 0], "rail[shape=south_east]"),
                ([0, 0, 1], "rail[shape=north_south]"),
                ([-1, 0, -1], "rail[shape=north_south]"),
                ([-1, 0, 0], "rail[shape=north_south]"),
                ([-1, 0, 1], "rail[shape=north_south]"),
            ],
        );
        let (steps, ..) = solve_and_report(&p);
        assert!(steps.iter().any(|s| matches!(s.k, 'T' | 'R')), "{steps:?}");
        assert!(steps.iter().any(|s| matches!(s.k, 'U' | 'Q')), "{steps:?}");
    }

    #[test]
    fn order_procs_rail_init_looks_along_or_across() {
        let spec = "minecraft:powered_rail[shape=ascending_east,powered=false]";
        assert!(rail_init(spec, false).contains("shape=east_west"));
        assert!(rail_init(spec, true).contains("shape=north_south"));
        let corner = "minecraft:rail[shape=south_west]";
        assert!(rail_init(corner, false).contains("shape=north_south"));
        assert!(rail_init(corner, true).contains("shape=east_west"));
    }

    #[test]
    fn order_procs_rail_walks_start_at_each_end() {
        // a track of four with a corner: walked from either end, the whole track once
        let p = pat(
            "rail",
            Some(-1),
            &[
                ([0, 0, 0], "rail[shape=south_east]"),
                ([1, 0, 0], "rail[shape=east_west]"),
                ([0, 0, 1], "rail[shape=north_south]"),
                ([0, 0, 2], "rail[shape=north_south]"),
                ([5, 0, 5], "rail[shape=north_south]"),
            ],
        );
        let case = Case::of(&p);
        let walks = rail_walks(&case);
        assert_eq!(walks.len(), 2, "{walks:?}");
        let cell = |w: &Vec<usize>| w.iter().map(|&i| case.cells[i].0).collect::<Vec<_>>();
        let (f, r) = (cell(&walks[0].0), cell(&walks[1].0));
        assert_eq!(f.len(), 5);
        assert_eq!(f[0], [0, 0, 2], "{f:?}");
        assert_eq!(f[3], [1, 0, 0], "{f:?}");
        assert_eq!(r[0], [1, 0, 0], "{r:?}");
        // every rail seed places every target once
        for c in rail_seeds(&case) {
            assert_eq!(c.steps.iter().filter(|s| is_place(s.k)).count(), 5);
        }
    }

    #[test]
    fn order_procs_rail_link_spots_name_the_missing_ends() {
        // a corner with only its south leg: the east end is a free cell a temporary rail can hold
        let p = pat(
            "rail",
            Some(-1),
            &[
                ([0, 0, 0], "rail[shape=south_east]"),
                ([0, 0, 1], "rail[shape=north_south]"),
            ],
        );
        let case = Case::of(&p);
        let spots = link_spots(&case);
        assert!(spots.contains(&([1, 0, 0], [0, 0, 0])), "{spots:?}");
        let base = Cand {
            steps: vec![PStep::new('P', [0, 0, 1]), PStep::new('P', [0, 0, 0])],
            feats: vec![],
            level: 0,
        };
        let served = with_serve(&case, &base);
        assert!(served.iter().any(|c| {
            let r = c.steps.iter().position(|s| s.k == 'R' && s.c == [1, 0, 0]);
            let q = c.steps.iter().position(|s| s.k == 'Q' && s.c == [1, 0, 0]);
            let corner = c
                .steps
                .iter()
                .position(|s| s.c == [0, 0, 0] && is_place(s.k));
            matches!((r, corner, q), (Some(r), Some(k), Some(q)) if r < k && k < q)
        }));
        let looks = with_look(&case, &base);
        assert!(looks.iter().any(|c| c.steps.iter().any(|s| s.k == 'W')));
    }

    #[test]
    fn order_procs_rail_l_corner_beside_a_parallel_powered_track() {
        // an L of plain rails (corner south_east, legs east and south) with a powered track one cell to its west: the powered rails
        // are ends that bend towards the corner unless the corner is placed with its legs and the track done first
        let p = pat(
            "rail",
            Some(-1),
            &[
                ([0, 0, 0], "rail[shape=south_east]"),
                ([1, 0, 0], "rail[shape=east_west]"),
                ([0, 0, 1], "rail[shape=north_south]"),
                ([-1, 0, -1], "powered_rail[shape=north_south,powered=false]"),
                ([-1, 0, 0], "powered_rail[shape=north_south,powered=false]"),
                ([-1, 0, 1], "powered_rail[shape=north_south,powered=false]"),
            ],
        );
        let (steps, ..) = solve_and_report(&p);
        assert_eq!(steps.iter().filter(|s| is_place(s.k)).count(), 6);
    }

    #[test]
    fn order_procs_rail_temporary_rail_in_the_cell_of_a_later_block() {
        // a corner whose north leg is the cell of a stone the candidate places after it: a temporary rail holds that cell until then
        let p = pat(
            "rail",
            Some(-1),
            &[([0, 0, 0], "rail[shape=north_east]"), ([0, 0, -1], "stone")],
        );
        let case = Case::of(&p);
        assert!(link_spots(&case).iter().any(|t| t.0 == [0, 0, -1]));
        let base = Cand {
            steps: vec![PStep::new('P', [0, 0, 0]), PStep::new('P', [0, 0, -1])],
            feats: vec![],
            level: 0,
        };
        let served = with_serve(&case, &base);
        let at =
            |c: &Cand, k: char, cell: Cell| c.steps.iter().position(|s| s.k == k && s.c == cell);
        assert!(served.iter().any(|c| {
            let (r, q) = (at(c, 'R', [0, 0, -1]), at(c, 'Q', [0, 0, -1]));
            let (corner, stone) = (at(c, 'P', [0, 0, 0]), at(c, 'P', [0, 0, -1]));
            matches!((r, corner, q, stone), (Some(r), Some(k), Some(q), Some(st)) if r < k && k < q && q < st)
        }));
        // never a temporary rail left on the cell when the stone goes there
        assert!(served.iter().all(|c| {
            match (at(c, 'Q', [0, 0, -1]), at(c, 'P', [0, 0, -1])) {
                (Some(q), Some(st)) => q < st,
                _ => true,
            }
        }));
        // and the search still solves the corner with the stone
        let (steps, ..) = solve_and_report(&p);
        assert_eq!(steps.iter().filter(|s| is_place(s.k)).count(), 2);
    }

    #[test]
    fn order_procs_bridge_of_temporaries_to_something_to_click_on() {
        // a hopper that outputs east is clicked on the block east of it; that cell floats two above the ground, so the temporary there
        // needs a bridge down to the ground first
        let p = pat(
            "hopper",
            Some(-3),
            &[([0, 0, 0], "hopper[facing=east,enabled=true]")],
        );
        let case = Case::of(&p);
        let seeds = click_seeds(&case);
        assert!(
            seeds[0].steps.iter().filter(|s| s.k == 'T').count() >= 2,
            "{:?}",
            seeds[0].steps
        );
        let (steps, ..) = solve_and_report(&p);
        assert!(
            steps.iter().filter(|s| s.k == 'T').count() >= 2,
            "{steps:?}"
        );
        let blocked = |c: Cell| c[1] <= -3;
        let path = bridge([0, 0, 0], &blocked, &|c| c[1] == -2);
        assert_eq!(path.len(), 3, "{path:?}");
        assert_eq!(path[0][1], -2);
        assert_eq!(path[2], [0, 0, 0]);
    }

    #[test]
    fn order_procs_rail_ascending_powered_rail() {
        // a powered rail climbing east onto a stone with a rail on top: the slope forms when the rail on top joins it, or the rail on top
        // stands first
        let p = pat(
            "rail",
            Some(-1),
            &[
                (
                    [0, 0, 0],
                    "powered_rail[shape=ascending_east,powered=false]",
                ),
                ([-1, 0, 0], "powered_rail[shape=east_west,powered=false]"),
                ([1, 0, 0], "stone"),
                ([1, 1, 0], "powered_rail[shape=east_west,powered=false]"),
            ],
        );
        let (steps, ..) = solve_and_report(&p);
        assert_eq!(steps.iter().filter(|s| is_place(s.k)).count(), 4);
    }

    #[test]
    fn order_procs_rail_slope_needs_its_linked_anchor() {
        // a powered slope whose upper neighbour (1,1,0) is a rail outside the box: the neighbour stands first, is not judged for its
        // shape, and the slope forms because it is there
        let mut p = pat(
            "rail",
            Some(-1),
            &[
                (
                    [0, 0, 0],
                    "powered_rail[shape=ascending_east,powered=false]",
                ),
                ([-1, 0, 0], "powered_rail[shape=east_west,powered=false]"),
            ],
        );
        p.anchors = vec![
            ([1, 0, 0], "minecraft:stone".into()),
            ([1, 1, 0], "minecraft:rail[shape=east_west]".into()),
        ];
        let case = Case::of(&p);
        assert_eq!(case.loose, vec![[1, 1, 0]]);
        let (steps, ..) = solve_and_report(&p);
        assert_eq!(steps.iter().filter(|s| is_place(s.k)).count(), 2);
    }

    #[test]
    fn order_procs_rail_curve_between_two_straight_runs() {
        // a plain-rail curve joining two powered runs: the curve is south_west (links west and south), the runs are straight
        let p = pat(
            "rail",
            Some(-1),
            &[
                ([-2, 0, 0], "powered_rail[shape=east_west,powered=false]"),
                ([-1, 0, 0], "powered_rail[shape=east_west,powered=false]"),
                ([0, 0, 0], "rail[shape=south_west]"),
                ([0, 0, 1], "powered_rail[shape=north_south,powered=false]"),
                ([0, 0, 2], "powered_rail[shape=north_south,powered=false]"),
            ],
        );
        let (steps, ..) = solve_and_report(&p);
        assert_eq!(steps.iter().filter(|s| is_place(s.k)).count(), 5);
    }

    #[test]
    fn order_procs_observer_facing_a_cell_placed_later() {
        // an observer watching the stone to its north, TNT behind it: the stone placed after the observer pulses the TNT away
        let p = pat(
            "observer",
            Some(-1),
            &[
                ([0, 0, 0], "observer[facing=north,powered=false]"),
                ([0, 0, -1], "stone"),
                ([0, 0, 1], "tnt"),
            ],
        );
        let mut m2 = Micro::new(data());
        let naive = vec![
            PStep::new('P', [0, 0, 1]),
            PStep::new('P', [0, 0, 0]),
            PStep::new('P', [0, 0, -1]),
        ];
        let out = m2.check(&Case::of(&p), &naive);
        assert!(
            !out.ok,
            "the observer pulses into the TNT when its cell comes last: {}",
            out.label()
        );
        let (steps, ..) = solve_and_report(&p);
        let at = |c: Cell| {
            steps
                .iter()
                .position(|s| s.c == c && s.k == 'P')
                .expect("placed")
        };
        assert!(
            at([0, 0, -1]) < at([0, 0, 0]).max(at([0, 0, 1])),
            "{steps:?}"
        );
    }

    fn art_corner() -> Pattern {
        pat(
            "rail",
            Some(-1),
            &[
                ([0, 0, 0], "rail[shape=south_east]"),
                ([0, 0, 1], "rail[shape=north_south]"),
                ([-1, 0, -1], "rail[shape=north_south]"),
                ([-1, 0, 0], "rail[shape=north_south]"),
                ([-1, 0, 1], "rail[shape=north_south]"),
            ],
        )
    }

    fn parse_steps(t: &str) -> Vec<PStep> {
        t.split(' ')
            .map(|t| {
                let k = t.chars().next().unwrap_or('P');
                let (c, f) = t[1..].split_once('/').unwrap_or((&t[1..], "-"));
                let v: Vec<i32> = c.split(',').map(|x| x.parse().unwrap_or(0)).collect();
                PStep {
                    k,
                    c: [v[0], v[1], v[2]],
                    face: f.parse().ok(),
                }
            })
            .collect()
    }

    #[test]
    fn order_procs_slot_world_gives_the_fresh_world_outcomes() {
        // the reused slot world judges candidates of a search as a fresh world per check does (failures and the success): a powered
        // rail wanted as a corner (vanilla never gives it) never works, so the search runs through its candidates
        let p = pat(
            "rail",
            Some(-1),
            &[
                ([0, 0, 0], "powered_rail[shape=south_east,powered=false]"),
                ([0, 0, 1], "rail[shape=north_south]"),
                ([-1, 0, 1], "rail[shape=north_south]"),
            ],
        );
        let case = Case::of(&p);
        let mut log = Vec::new();
        let mut slot = Micro::new(data());
        let (found, best) =
            search_full(&mut slot, &case, &p.key(), &Stats::default(), 90, &mut log);
        assert!(found.is_none() && best.is_some());
        let mut fresh = Micro::new(data());
        fresh.fresh = true;
        let mut n = 0;
        for l in log
            .iter()
            .step_by((log.len() / 40).max(1))
            .chain(log.last())
        {
            let f: Vec<&str> = l.split('\t').collect();
            let a = fresh.check(&case, &parse_steps(f[6]));
            assert_eq!(a.label(), f[5], "{l}");
            n += 1;
        }
        assert!(n >= 20, "{n}");
        // and a solved search: the winning steps hold in a fresh world too
        let art = art_corner();
        let found = search(
            &mut slot,
            &Case::of(&art),
            &art.key(),
            &Stats::default(),
            BUDGET,
            &mut Vec::new(),
        )
        .expect("solved");
        assert!(fresh.check(&Case::of(&art), &found.steps).ok);
        eprintln!(
            "slot vs fresh: {n} candidates equal; slot {:.0}/s fresh {:.0}/s",
            slot.per_sec(),
            fresh.per_sec()
        );
    }

    #[test]
    fn order_procs_a_context_failure_is_corrected_and_stays_generic() {
        // the art corner's registered procedure uses a temporary; with a block the plan puts on that spot first it fails, and the one
        // found with that block standing replaces it only because it also makes the bare pattern
        let p = art_corner();
        let mut micro = Micro::new(data());
        let mut reg = Registry::default();
        let mut log = Vec::new();
        let steps = solve(
            &mut micro,
            &mut reg,
            &p,
            &Stats::default(),
            BUDGET,
            &mut log,
        )
        .expect("solved");
        // a block standing first on each spot the procedure uses for a temporary, or next to the corner
        let mut spots: Vec<Cell> = steps
            .iter()
            .filter(|s| matches!(s.k, 'T' | 'R'))
            .map(|s| s.c)
            .collect();
        spots.extend([
            [1, 0, 1],
            [0, 0, -1],
            [1, 0, -1],
            [2, 0, 0],
            [0, 0, 2],
            [-1, 0, -2],
        ]);
        let mut seen = Vec::new();
        for spot in spots {
            for st in ["stone", "rail[shape=north_south]", "rail[shape=east_west]"] {
                let spec = format!("minecraft:{st}");
                let mut r2 = reg.clone();
                let mut case = Case::of(&p);
                case.context.push((spot, spec.clone(), want_of(&spec)));
                let r = check_context(
                    &mut micro,
                    &mut r2,
                    &p,
                    &case,
                    &Stats::default(),
                    BUDGET / 4,
                    &mut log,
                );
                let (now, pr) = r2.lookup(&p).expect("registered");
                let ctx = vec![(spot, spec.clone())];
                match r {
                    Ctx::Corrected => {
                        assert!(pr.ctx);
                        assert!(micro.check(&case, &now).ok && micro.check(&Case::of(&p), &now).ok);
                    }
                    Ctx::Variant => {
                        // the generic one stays; the variant is what a lookup with this context gives, and it holds there
                        assert!(!pr.ctx && now == steps);
                        let v = r2.lookup_ctx(&p, &ctx).expect("variant");
                        assert!(v != steps && micro.check(&case, &v).ok);
                        let back = Registry::read(&r2.write()).expect("reads back");
                        assert_eq!(back.lookup_ctx(&p, &ctx), Some(v));
                    }
                    Ctx::Kept | Ctx::Held => assert!(!pr.ctx && now == steps),
                }
                seen.push((spot, st, r));
            }
        }
        eprintln!("contexts: {seen:?}");
        assert!(
            seen.iter()
                .any(|t| matches!(t.2, Ctx::Corrected | Ctx::Variant)),
            "{seen:?}"
        );
    }

    #[test]
    fn order_procs_piston_that_would_push() {
        // a piston with a block in front, driven by an observer whose watched cell is a plain block: if that block comes after the
        // observer and the piston, the pulse pushes the front block away (a non-sticky piston leaves it there)
        let p = pat(
            "piston",
            Some(-1),
            &[
                ([0, 0, 0], "piston[facing=east,extended=false]"),
                ([1, 0, 0], "stone"),
                ([-1, 0, 0], "observer[facing=west,powered=false]"),
                ([-2, 0, 0], "stone"),
            ],
        );
        let naive = vec![
            PStep::new('P', [1, 0, 0]),
            PStep::new('P', [0, 0, 0]),
            PStep::new('P', [-1, 0, 0]),
            PStep::new('P', [-2, 0, 0]),
        ];
        let mut m2 = Micro::new(data());
        let out = m2.check(&Case::of(&p), &naive);
        assert!(
            !out.ok,
            "the piston pushes its front block: {}",
            out.label()
        );
        let (steps, ..) = solve_and_report(&p);
        assert_eq!(steps.iter().filter(|s| s.k == 'P').count(), 4);
    }

    #[test]
    fn order_procs_builtin_registry_entries_check_out() {
        // every procedure kept in rust/aipbot/data/procs.txt makes its pattern (a context variant: with its context standing)
        let reg = builtin().expect("the built-in registry reads");
        let mut micro = Micro::new(data());
        let mut bad = Vec::new();
        for (k, pr) in &reg.procs {
            let mut case = Case::of(&pr.pat);
            for (c, st) in &pr.context {
                case.context.push((*c, st.clone(), want_of(st)));
            }
            let out = micro.check(&case, &pr.steps);
            if !out.ok {
                bad.push(format!("{k}: {}", out.label()));
            }
        }
        eprintln!(
            "builtin: {} procedures, {} checks/s",
            reg.procs.len(),
            micro.per_sec() as u64
        );
        assert!(bad.is_empty(), "{bad:?}");
    }

    #[test]
    fn order_procs_checks_per_second() {
        let p = pat(
            "rail",
            Some(-1),
            &[
                ([0, 0, 0], "rail[shape=south_east]"),
                ([1, 0, 0], "rail[shape=east_west]"),
                ([0, 0, 1], "rail[shape=north_south]"),
                ([-1, 0, 0], "stone"),
            ],
        );
        let case = Case::of(&p);
        let steps: Vec<PStep> = case.cells.iter().map(|t| PStep::new('P', t.0)).collect();
        let mut micro = Micro::new(data());
        for _ in 0..300 {
            micro.check(&case, &steps);
        }
        eprintln!(
            "MICRO checks={} per_sec={:.0}",
            micro.checks,
            micro.per_sec()
        );
    }
}
