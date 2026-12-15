//! Scaffold and targets (step 4 of the sweep planner): which lanes of a bundle a body can run on, and which ones other lanes are clicked on.
//!
//! - `Bundle.scaffold`: the (y, c) of the bundle's own lanes whose top is walkable at one height over the whole length and whose two cells above
//!   are free at some point of the order: empty, or built in the same or a later level (a cell in `rest` counts as later). The body's feet are
//!   in the cell above (a bottom slab: in the same cell).
//! - `Bundle.targets`: the (y, c) of the bundle's own lanes that another lane or a cell of `rest` can be placed against: the block it stands on or
//!   hangs from, or a neighbour on a face its state may be clicked on (`edges::click_mask`), built in the same or an earlier level.

use super::analyze::{self as A, Grid, Lanes};
use super::levels;
use super::types::Features;
use crate::build::sequence::edges::{self, why, Model, Step};
use crate::build::sequence::stance;
use crate::build::state::St;
use crate::data::{rules, Registry};
use crate::work::jobs::blueprint::Blueprint;
use std::collections::BTreeSet;

/// The height of the block's top if a body can run on it, in sixteenths.
fn top(reg: &Registry, s: &St) -> Option<i32> {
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
    let id = reg
        .state_from_properties(b.id, &props)
        .unwrap_or(b.default_state);
    let boxes = reg.shapes(id)?;
    if rules::stands_on(&s.name, b.bounding_box, boxes) {
        return boxes.iter().map(|b| (b[4] * 16.0).round() as i32).max();
    }
    // a bottom slab: half a block lower, still flat
    (s.name.ends_with("_slab") && rules::partial_on(&s.name, b.bounding_box, boxes).is_some())
        .then_some(8)
}

/// Marks the scaffold and the targets (after `levels::assign`: both depend on the levels).
pub fn mark(bp: &Blueprint, f: &mut Features) {
    let g = Grid::new(bp);
    let ls = Lanes::new(bp, &g, &f.bundles);
    let reg = Registry::vanilla();
    let level = |l: u32| f.bundles[ls.list[l as usize].0 as usize].level;
    let mut scaffold: Vec<BTreeSet<[i32; 2]>> = vec![BTreeSet::new(); f.bundles.len()];
    for (i, b) in f.bundles.iter().enumerate() {
        let tops: Vec<Option<i32>> = b.states.iter().map(|s| top(&reg, s)).collect();
        for (l, lane) in b.lanes.iter().enumerate() {
            let mut it = b
                .cells
                .iter()
                .map(|row| row[l].and_then(|s| tops[s as usize]));
            let first = it.next().flatten();
            if first.is_none() || !it.all(|t| t == first) {
                continue;
            }
            let free = |c| match ls.of(&g, c) {
                Some(o) => {
                    level(o) >= b.level || stance::passable(&g.states[g.at(c) as usize - 1].name)
                }
                None => true,
            };
            if (b.from..=b.to)
                .all(|p| (1..=2).all(|up| free(A::cell(b.axis, p, lane.y + up, lane.c))))
            {
                scaffold[i].insert([lane.y, lane.c]);
            }
        }
    }
    let mut targets: Vec<BTreeSet<[i32; 2]>> = vec![BTreeSet::new(); f.bundles.len()];
    let m = Model::new(&levels::sample(bp, &g, &f.bundles, &ls));
    let gr = edges::base(&m);
    for i in 0..m.cells.len() as u32 {
        let c = m.cells[i as usize];
        let me = ls.of(&g, c);
        let mask = edges::click_mask(&m, i);
        let clicks = edges::FACES
            .iter()
            .enumerate()
            .filter(|(k, _)| mask >> k & 1 == 1)
            .filter_map(|(_, d)| m.at(edges::add(c, *d)));
        let holds = gr.preds[gr.place[i as usize] as usize]
            .iter()
            .filter(|(_, w)| matches!(*w, why::SUPPORT | why::ATTACHED))
            .filter_map(|(p, _)| match gr.nodes[*p as usize] {
                Step::Place(j) => Some(j),
                _ => None,
            });
        for j in clicks.filter(|&j| m.clickable(j)).chain(holds) {
            let Some(t) = ls.of(&g, m.cells[j as usize]) else {
                continue;
            };
            if Some(t) == me || me.is_some_and(|o| level(o) < level(t)) {
                continue;
            }
            let (b, l) = ls.list[t as usize];
            let lane = &f.bundles[b as usize].lanes[l as usize];
            targets[b as usize].insert([lane.y, lane.c]);
        }
    }
    for ((b, s), t) in f.bundles.iter_mut().zip(scaffold).zip(targets) {
        b.scaffold = s.into_iter().collect();
        b.targets = t.into_iter().collect();
    }
}
