//! What the order stage and its check both read: the blueprint as a grid, what each state is to a body and to a click, and which cell has to
//! stand before which (the planner's hard edges over the whole blueprint, cell by cell).

use super::click;
use crate::build::sequence::edges::{self, why, Cell, Model, Step};
use crate::build::state::{self as S, St};
use crate::build::sweep::analyze::Grid;
use crate::build::sweep::levels;
use crate::data::Registry;
use crate::work::jobs::blueprint::Blueprint;

/// From the eye to the hit point at most (the executor's limit).
pub const REACH: f64 = 4.4;
pub const EYE: f64 = 1.62;
/// How much higher the eye is at the top of a jump.
pub const JUMP: f64 = 1.25;
/// Cells a click must be ahead of what another body needs it for: the answer's way and the body's lead in one tick.
pub const SAFE: i32 = 3;

/// What a state is, once clicked.
#[derive(Clone, Debug)]
pub struct Info {
    /// what one click gives
    pub st: St,
    /// a later click has to finish it
    pub later: bool,
    /// the item; None: no click places it
    pub item: Option<String>,
    /// a body can run on its top, flush with the cell's top
    pub walk: bool,
    /// a body runs through it
    pub pass: bool,
    /// the faces that hold something up, as bits (0 down .. 5 east)
    pub sturdy: u8,
    /// reads the server's head yaw
    pub head: bool,
}

type Boxes<'a> = &'a [[f64; 6]];

/// The registry's state of `s` (properties it does not name: the default ones).
fn state_id(reg: &Registry, s: &St) -> Option<u32> {
    let b = reg.block_by_name(&s.name)?;
    let d: Vec<(String, String)> = reg
        .state_properties(b.default_state)?
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.text().to_string()))
        .collect();
    let props: Vec<(&str, &str)> = d
        .iter()
        .map(|(k, v)| (k.as_str(), s.prop(k).unwrap_or(v)))
        .collect();
    reg.state_from_properties(b.id, &props).ok()
}

fn sturdy(b: Boxes<'_>) -> u8 {
    let full = |lo: f64, hi: f64| lo <= 0.001 && hi >= 0.999;
    let mut m = 0;
    for x in b {
        let (a0, a1, a2) = (full(x[0], x[3]), full(x[1], x[4]), full(x[2], x[5]));
        let side = [
            a0 && a2 && x[1] <= 0.001,
            a0 && a2 && x[4] >= 0.999,
            a0 && a1 && x[2] <= 0.001,
            a0 && a1 && x[5] >= 0.999,
            a1 && a2 && x[0] <= 0.001,
            a1 && a2 && x[3] >= 0.999,
        ];
        for (k, s) in side.into_iter().enumerate() {
            m |= u8::from(s) << k;
        }
    }
    m
}

fn no_floor(n: &str) -> bool {
    // they slow, throw, slide, hurt or fall
    matches!(
        n,
        "slime_block" | "honey_block" | "soul_sand" | "magma_block" | "cactus" | "mud"
    ) || n.ends_with("ice")
        || n.ends_with("_shulker_box")
        || n == "shulker_box"
}

fn runs_through(n: &str) -> bool {
    n == "redstone_wire"
        || n == "lever"
        || (n.ends_with("torch"))
        || (n.ends_with("rail") && n != "detector_rail")
        || n.ends_with("_button")
        || n.ends_with("_sign")
        || n.ends_with("_banner")
}

fn info(reg: &Registry, s: &St) -> Info {
    let (st, later) = click::one_click(s);
    let id = state_id(reg, &st);
    let empty: Boxes = &[];
    let boxes: Boxes = id.and_then(|i| reg.shapes(i)).unwrap_or(empty);
    let mut sturdy = sturdy(boxes);
    if st.name == "hopper" {
        // its rim holds what stands on it, no body runs over the hole
        sturdy |= 2;
    }
    let item = S::item_of(&st.name, &st.props).filter(|_| id.is_some() && !S::is_fluid(&st.name));
    Info {
        walk: sturdy & 2 != 0 && st.name != "hopper" && !no_floor(&st.name),
        pass: boxes.is_empty() && runs_through(&st.name),
        sturdy,
        head: crate::act::rush::reads_head(&st.name),
        item,
        later,
        st,
    }
}

/// The blueprint as the order stage reads it.
pub struct World {
    pub g: Grid,
    /// per `g.states`
    pub info: Vec<Info>,
    /// cells (grid index) that must stand before this one: `pre[at[k]..at[k + 1]]`
    pre: Vec<u32>,
    at: Vec<u32>,
    /// waterlogged cells: their water is a bucket's work
    pub logged: Vec<bool>,
    /// cells where no temporary block may stand: in the blueprint, before an observer, made by the world
    pub no_temp: Vec<bool>,
    pub model: Model,
}

impl World {
    pub fn new(bp: &Blueprint) -> World {
        let g = Grid::new(bp);
        let reg = Registry::vanilla();
        let info: Vec<Info> = g.states.iter().map(|s| info(&reg, s)).collect();
        let m = Model::new(bp);
        let gr = levels::graph(&m);
        let n = g.ids.len();
        let key = |i: u32| g.index(m.cells[i as usize]).unwrap_or(0) as u32;
        // gates pass on what they wait for; contents are put in when the build stands
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); gr.nodes.len()];
        let mut known = vec![false; gr.nodes.len()];
        let mut stack: Vec<u32> = Vec::new();
        for b in 0..gr.nodes.len() as u32 {
            if !matches!(gr.nodes[b as usize], Step::Place(_) | Step::Bucket(_)) {
                continue;
            }
            let mut seen: std::collections::HashSet<u32> = Default::default();
            let mut out = Vec::new();
            stack.push(b);
            while let Some(x) = stack.pop() {
                for &(a, kind) in &gr.preds[x as usize] {
                    match gr.nodes[a as usize] {
                        // a rail laid beside a standing power source only lights up: no source waits for one
                        Step::Place(i) if kind == why::SOURCE && m.name(i).ends_with("rail") => {}
                        Step::Place(i) | Step::Bucket(i) => out.push(key(i)),
                        Step::Gate if seen.insert(a) => stack.push(a),
                        _ => {}
                    }
                }
            }
            out.sort_unstable();
            out.dedup();
            lists[b as usize] = out;
            known[b as usize] = true;
        }
        let mut per: Vec<u32> = vec![u32::MAX; n];
        for (i, &p) in gr.place.iter().enumerate() {
            per[key(i as u32) as usize] = p;
        }
        // a door's halves come with one click: what the upper one waits for, the lower one waits for
        for k in 0..n {
            let s = g.ids[k];
            let upper = s != 0
                && info[s as usize - 1].item.is_none()
                && info[s as usize - 1].st.name.ends_with("_door");
            let below = k.checked_sub((g.size[0] * g.size[2]) as usize);
            let (Some(low), true) = (below, upper) else {
                continue;
            };
            let (pu, pl) = (per[k] as usize, per[low] as usize);
            if pu < lists.len() && pl < lists.len() {
                let mut up = std::mem::replace(&mut lists[pu], vec![low as u32]);
                up.retain(|a| *a != low as u32);
                lists[pl].extend(up);
                lists[pl].sort_unstable();
                lists[pl].dedup();
            }
        }
        let (mut pre, mut at) = (Vec::new(), Vec::with_capacity(n + 1));
        for (k, &p) in per.iter().enumerate() {
            at.push(pre.len() as u32);
            if p != u32::MAX && known[p as usize] {
                pre.extend(lists[p as usize].iter().filter(|a| **a != k as u32));
            }
        }
        at.push(pre.len() as u32);
        let mut logged = vec![false; n];
        let mut no_temp: Vec<bool> = g.ids.iter().map(|i| *i != 0).collect();
        for i in 0..m.cells.len() as u32 {
            logged[key(i) as usize] = m.logged(i);
        }
        for c in gr.no_temp.iter().chain(m.derived.keys()).chain(&m.free) {
            if let Some(k) = g.index(*c) {
                no_temp[k] = true;
            }
        }
        World {
            g,
            info,
            pre,
            at,
            logged,
            no_temp,
            model: m,
        }
    }
    /// The cells that must stand before cell `k`.
    pub fn before(&self, k: usize) -> &[u32] {
        &self.pre[self.at[k] as usize..self.at[k + 1] as usize]
    }
    /// The state to place in cell `k`.
    pub fn of(&self, k: usize) -> Option<&Info> {
        self.g.ids[k].checked_sub(1).map(|s| &self.info[s as usize])
    }
    pub fn cell(&self, k: usize) -> Cell {
        let s = self.g.size.map(|v| v as usize);
        [
            (k % s[0]) as i32,
            (k / (s[0] * s[2])) as i32,
            (k / s[0] % s[2]) as i32,
        ]
    }
    /// The upper half of a door in cell `k` (the click on the lower half makes it): the lower half's cell.
    pub fn made_by(&self, k: usize) -> Option<usize> {
        let i = self.of(k)?;
        (i.item.is_none() && i.st.name.ends_with("_door") && i.st.prop("half") == Some("upper"))
            .then(|| self.g.index(edges::add(self.cell(k), [0, -1, 0])))
            .flatten()
    }
}

/// How far ahead (and behind) of the body's cell a hit point may lie: the largest |lead| at which it is in reach all the way through the
/// body's cell. `dy`: the hit point above the feet, `dc`: across the lane. None: not even beside the body.
pub fn span(dy: f64, dc: i32, jump: bool) -> Option<i32> {
    let one = |eye: f64| {
        let left = REACH * REACH - f64::from(dc * dc) - (dy - eye).powi(2);
        (left >= 0.25).then(|| (left.sqrt() - 0.5).floor() as i32)
    };
    let a = one(EYE)?;
    if jump {
        Some(a.min(one(EYE + JUMP)?))
    } else {
        Some(a)
    }
}
