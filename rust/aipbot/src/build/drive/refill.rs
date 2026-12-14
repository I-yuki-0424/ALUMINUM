//! (TASK-20261214-099, docs/proposed/sim-real/unit-099-skip-missing.md) Water buckets refilled on the way: a bot that is to pour water and
//! carries only empty buckets fills one at the nearest water source that refills itself (a source with two source neighbours beside it over
//! a full block or water: vanilla's infinite source), then walks back to the cell. The pack never holds more than a few buckets
//! ([`super::pure::BUCKETS_MAX`]), so the water of a blueprint does not fill it, and the chest's buckets are enough for any amount of water.

use super::bot as B;
use super::hooks::DriveHooks;
use super::Dx;
use crate::build::ledger::Cell;
use crate::build::mover::plan::GoalCx;
use crate::build::mover::{count_of, GotoOpts, Mover};
use crate::build::state::St;
use crate::work::js;

/// How far (blocks, each axis) from the bot a water source is looked for.
const RADIUS: i32 = 24;

fn source(s: Option<&St>) -> bool {
    s.is_some_and(|s| s.name == "water" && s.prop("level").is_none_or(|l| l == "0"))
}

/// Whether the water source at `c` refills itself when taken (two horizontal source neighbours, a full block or water under it).
pub fn infinite(seen: &mut dyn FnMut(i32, i32, i32) -> Option<St>, c: Cell) -> bool {
    if !source(seen(c.0, c.1, c.2).as_ref()) {
        return false;
    }
    let n = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .iter()
        .filter(|(dx, dz)| source(seen(c.0 + dx, c.1, c.2 + dz).as_ref()))
        .count();
    let under = seen(c.0, c.1 - 1, c.2);
    let base = under.is_some_and(|u| {
        u.name == "water" || !(u.name == "air" || u.name == "cave_air" || u.name == "lava")
    });
    n >= 2 && base
}

/// The infinite water sources within [`RADIUS`] of `from` with open air over them (where a bucket reaches), nearest first.
pub fn sources(seen: &mut dyn FnMut(i32, i32, i32) -> Option<St>, from: Cell) -> Vec<Cell> {
    let mut out: Vec<(i64, Cell)> = Vec::new();
    for y in from.1 - 8..=from.1 + 4 {
        for z in from.2 - RADIUS..=from.2 + RADIUS {
            for x in from.0 - RADIUS..=from.0 + RADIUS {
                let c = (x, y, z);
                if !infinite(seen, c) {
                    continue;
                }
                if !seen(x, y + 1, z).is_some_and(|a| a.name == "air") {
                    continue;
                }
                let d = i64::from(x - from.0).pow(2)
                    + i64::from(z - from.2).pow(2)
                    + 4 * i64::from(y - from.1).pow(2);
                out.push((d, c));
            }
        }
    }
    out.sort();
    out.into_iter().map(|e| e.1).take(4).collect()
}

/// A walk to a cell from which `c` is within `r` blocks of the eye, not standing in `c`.
async fn near(dx: &Dx, mv: &mut Mover<DriveHooks>, c: Cell, r: f64) -> bool {
    let mut g = Box::new(move |_: &mut GoalCx<'_>, x: i32, y: i32, z: i32| {
        (x, y, z) != c
            && (x, y - 1, z) != c
            && y >= c.1
            && y <= c.1 + 2
            && js::hypot3(
                f64::from(x - c.0),
                f64::from(y) + 1.62 - f64::from(c.1) - 0.5,
                f64::from(z - c.2),
            ) <= r
    });
    let r = mv
        .goto(
            [c.0, c.1, c.2],
            GotoOpts {
                goal: Some(&mut *g),
                cancel: dx.cancel.c.clone(),
                max_nodes: 20000.0,
                ..GotoOpts::default()
            },
        )
        .await;
    r.ok
}

/// One water bucket filled at the nearest infinite source, then back within reach of `back`. True when the bot holds a water bucket.
pub async fn water(dx: &Dx, mv: &mut Mover<DriveHooks>, back: Cell) -> bool {
    if count_of(&dx.io.bot(), "water_bucket") > 0.0 {
        return true;
    }
    if !(count_of(&dx.io.bot(), "bucket") > 0.0) {
        return false;
    }
    let list = {
        let bot = dx.io.bot();
        let from = B::feet(&bot);
        let mut seen = |x: i32, y: i32, z: i32| B::seen(&bot, (x, y, z));
        sources(&mut seen, from)
    };
    for c in list {
        if !near(dx, mv, c, 4.0).await {
            continue;
        }
        if !mv.hold("bucket").await {
            return false;
        }
        mv.look_at_point([
            f64::from(c.0) + 0.5,
            f64::from(c.1) + 0.8,
            f64::from(c.2) + 0.5,
        ])
        .await;
        dx.io.bot().activate_item();
        dx.sleep(80.0, "other: refill").await;
        dx.io.bot().deactivate_item();
        dx.sleep(400.0, "other: refill").await;
        if count_of(&dx.io.bot(), "water_bucket") > 0.0 {
            dx.say(&format!(
                "{}: a bucket filled at the water at {},{},{}",
                dx.name, c.0, c.1, c.2
            ));
            super::stat_add(&mut dx.crew.job(), "refills", 1.0);
            near(dx, mv, back, 4.2).await;
            return true;
        }
    }
    let (waters, srcs, from) = {
        let bot = dx.io.bot();
        let from = B::feet(&bot);
        let (mut w, mut s) = (0, 0);
        for y in from.1 - 8..=from.1 + 4 {
            for z in from.2 - RADIUS..=from.2 + RADIUS {
                for x in from.0 - RADIUS..=from.0 + RADIUS {
                    let st = B::seen(&bot, (x, y, z));
                    if st.as_ref().is_some_and(|s| s.name == "water") {
                        w += 1;
                    }
                    if source(st.as_ref()) {
                        s += 1;
                    }
                }
            }
        }
        (w, s, from)
    };
    dx.say(&format!(
        "{}: no water source to fill a bucket at (from {},{},{}: {waters} water cells, {srcs} sources seen)",
        dx.name, from.0, from.1, from.2
    ));
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn st(name: &str, level: Option<&str>) -> St {
        St::new(
            name,
            level.map(|l| vec![("level".to_string(), l.to_string())]).unwrap_or_default(),
        )
    }

    #[test]
    fn build_refill_finds_only_infinite_sources() {
        let mut w: HashMap<Cell, St> = HashMap::new();
        // a 2 x 2 pool over stone at y 10, a lone source at x 10, flowing water at x 12
        for x in -2..=12 {
            for z in -2..=2 {
                w.insert((x, 9, z), st("stone", None));
                w.insert((x, 10, z), st("stone", None));
                w.insert((x, 11, z), st("air", None));
            }
        }
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            w.insert((x, 10, z), st("water", Some("0")));
        }
        w.insert((10, 10, 0), st("water", Some("0")));
        w.insert((12, 10, 0), st("water", Some("2")));
        let mut seen = |x: i32, y: i32, z: i32| w.get(&(x, y, z)).cloned();
        assert!(infinite(&mut seen, (0, 10, 0)));
        assert!(!infinite(&mut seen, (10, 10, 0)), "a lone source is used up");
        assert!(!infinite(&mut seen, (12, 10, 0)), "flowing water is no source");
        let l = sources(&mut seen, (3, 11, 0));
        assert_eq!(l.first(), Some(&(1, 10, 0)), "the nearest pool cell first: {l:?}");
        assert_eq!(l.len(), 4);
    }
}
