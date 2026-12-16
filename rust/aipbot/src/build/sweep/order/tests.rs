//! The plan of small builds, checked by `verify` in all three readings.

use super::*;
use crate::build::sweep::{analyze, text};
use crate::work::jobs::blueprint::BpBlock;

type P<'a> = &'a [(&'a str, &'a str)];

fn empty(size: Cell) -> Blueprint {
    Blueprint {
        size,
        palette: Vec::new(),
        blocks: Vec::new(),
        entities: Vec::new(),
        data_version: 3955,
        offset: None,
    }
}

fn put(b: &mut Blueprint, at: Cell, n: &str, p: P) {
    let s = crate::work::jobs::blueprint::PState {
        name: format!("minecraft:{n}"),
        props: p
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    };
    let k = b.palette.iter().position(|o| *o == s).unwrap_or_else(|| {
        b.palette.push(s);
        b.palette.len() - 1
    });
    b.blocks.push(BpBlock {
        x: at[0],
        y: at[1],
        z: at[2],
        s: k as u32,
        nbt: None,
    });
}

/// Plans and expects no fault, every cell once, and a plan file that reads back as the same plan.
fn good(what: &str, bp: &Blueprint, share: f64, temps: usize) -> Plan {
    let p = planned(bp, &analyze::all(bp), 12, "dirt").expect(what);
    let r = &p.report;
    let list: Vec<String> = r.faults.iter().take(12).map(|f| format!("{f:?}")).collect();
    println!(
        "{what}: cells {} strokes {} in strokes {} rest {} later {} temps {} rounds {} {:?}",
        r.cells,
        p.plan.strokes.len(),
        r.in_strokes,
        r.rest,
        r.later,
        r.temps,
        p.rounds,
        r.notes
    );
    if r.in_strokes < r.cells || r.temps > 0 {
        for s in &p.plan.strokes {
            println!(
                "{} after {:?}",
                crate::build::sweep::cli::describe(s),
                s.after
            );
        }
        println!(
            "rest {:?} temps {:?}",
            p.plan.rest.iter().take(3).collect::<Vec<_>>(),
            p.plan.temps.iter().take(12).collect::<Vec<_>>()
        );
    }
    assert_eq!(r.wrong, 0, "{what}: {:?}\n{}", r.kinds(), list.join("\n"));
    assert!(r.ideal_min > 0.0, "{what}: the races ran");
    assert!(
        r.in_strokes as f64 >= share * r.cells as f64,
        "{what}: {} of {} cells in strokes",
        r.in_strokes,
        r.cells
    );
    assert!(r.temps <= temps, "{what}: {} temporaries", r.temps);
    let back = text::read(&text::write(&p.plan)).expect("the plan file reads back");
    let again = verify::check(bp, &back);
    assert_eq!(again.wrong, 0, "{what}, read back: {:?}", again.kinds());
    assert_eq!(again.in_strokes, r.in_strokes);
    p.plan
}

fn slabs() -> Blueprint {
    let mut b = empty([60, 3, 24]);
    for x in 0..60 {
        for z in 2..22 {
            put(
                &mut b,
                [x, 0, z],
                "smooth_stone_slab",
                &[("type", "bottom"), ("waterlogged", "false")],
            );
        }
    }
    b
}

/// Five wide: a dropper wall beside a walkway, pistons under observers that look at the blocks over them.
fn machine() -> Blueprint {
    let mut b = empty([60, 6, 14]);
    for x in 0..60 {
        for z in 4..9 {
            put(&mut b, [x, 0, z], "stone", &[]);
        }
        for y in 1..3 {
            let p = [("facing", "south"), ("triggered", "false")];
            put(&mut b, [x, y, 4], "dropper", &p);
        }
        put(
            &mut b,
            [x, 1, 8],
            "piston",
            &[("extended", "false"), ("facing", "north")],
        );
        // what the pistons push when they fire
        put(&mut b, [x, 1, 7], "stone", &[]);
        put(
            &mut b,
            [x, 2, 8],
            "observer",
            &[("facing", "up"), ("powered", "false")],
        );
        put(&mut b, [x, 3, 8], "white_concrete", &[]);
        let p = [("extended", "false"), ("facing", "north")];
        put(&mut b, [x, 1, 6], "sticky_piston", &p);
    }
    b
}

/// A corridor 30 blocks over the ground: nothing of it stands on anything.
fn arm() -> Blueprint {
    let mut b = empty([60, 36, 16]);
    for x in 0..60 {
        for z in 5..12 {
            put(&mut b, [x, 30, z], "white_concrete", &[]);
        }
        for y in 31..34 {
            put(&mut b, [x, y, 5], "white_stained_glass", &[]);
        }
        let p = [("facing", "north"), ("triggered", "false")];
        put(&mut b, [x, 31, 11], "dropper", &p);
        put(
            &mut b,
            [x, 32, 11],
            "observer",
            &[("facing", "up"), ("powered", "false")],
        );
        put(&mut b, [x, 33, 11], "white_concrete", &[]);
    }
    b
}

/// The sorter cell of the fixtures, 40 times side by side.
fn sorters() -> Blueprint {
    let buf = include_bytes!("../../../../tests/fixtures/litematic/sorter-cell.litematic");
    let one = crate::work::jobs::litematic::read(buf, false).expect("the fixture");
    // side by side along the thinner horizontal axis
    let k = if one.size[0] <= one.size[2] { 0 } else { 2 };
    let mut b = empty(one.size);
    b.size[k] = one.size[k] * 40;
    b.palette = one.palette.clone();
    for i in 0..40 {
        for x in &one.blocks {
            let mut x = x.clone();
            if k == 0 {
                x.x += i * one.size[0];
            } else {
                x.z += i * one.size[2];
            }
            b.blocks.push(x);
        }
    }
    b
}

#[test]
fn sweep_order_slab_floor() {
    let p = good("slab floor", &slabs(), 0.99, 0);
    assert!(
        p.strokes.len() <= 6,
        "{} strokes for 20 lanes",
        p.strokes.len()
    );
}

#[test]
fn sweep_order_machine_slice() {
    good("machine slice", &machine(), 1.0, 8);
}

#[test]
fn sweep_order_floating_arm() {
    good("floating arm", &arm(), 0.95, 120);
}

#[test]
fn sweep_order_sorter_cells() {
    good("sorter cells", &sorters(), 0.5, 200);
}

#[test]
fn sweep_order_swapped_order_is_caught() {
    let bp = machine();
    let w = World::new(&bp);
    let p = planned(&bp, &analyze::all(&bp), 12, "dirt")
        .expect("a plan")
        .plan;
    assert_eq!(verify::check_in(&w, &p).wrong, 0);

    // the dry build on its own: the block over an observer comes last, the observer fires into its piston
    let mut order = verify::race(&w, &p, 12, 7).order;
    assert!(verify::dry(&w, &p, &order).is_empty());
    order.sort_by_key(|c| c[1] == 3);
    assert!(
        !verify::dry(&w, &p, &order).is_empty(),
        "the dry build sees nothing"
    );

    // two strokes the other way round
    let (i, a) = (0..p.strokes.len())
        .find_map(|i| p.strokes[i].after.first().map(|a| (i, *a)))
        .expect("an After rule");
    let mut q = p.clone();
    q.strokes[i].after.clear();
    let (late, j) = (q.strokes[i].id, a.stroke);
    let first = q
        .strokes
        .iter_mut()
        .find(|s| s.id == j)
        .expect("the other stroke");
    first.after = vec![After {
        stroke: late,
        gap: None,
    }];
    let r = verify::check_in(&w, &q);
    assert!(r.wrong > 0, "strokes {late} and {j} swapped: no fault");

    // the rule only left out
    let mut q = p.clone();
    for s in &mut q.strokes {
        s.after.clear();
    }
    assert!(
        verify::check_in(&w, &q).wrong > 0,
        "no After rules: no fault"
    );

    // two clicks of one stroke the other way round: a block that hangs on its neighbour comes first
    let mut tried = 0;
    for (i, s) in p.strokes.iter().enumerate() {
        for (n, c) in s.clicks.iter().enumerate() {
            let on = s.clicks.iter().position(|o| {
                o.lead > c.lead
                    && o.phase == c.phase
                    && s.states[usize::from(c.state)].name == "observer"
                    && (o.y - c.y).abs() + (o.c - c.c).abs() == 1
            });
            let Some(o) = on else { continue };
            let mut q = p.clone();
            let (x, y) = (q.strokes[i].clicks[n].lead, q.strokes[i].clicks[o].lead);
            q.strokes[i].clicks[n].lead = y;
            q.strokes[i].clicks[o].lead = x;
            tried += 1;
            assert!(
                verify::check_in(&w, &q).wrong > 0,
                "stroke {i}: clicks {n} and {o} swapped"
            );
        }
    }
    assert!(tried > 0, "no pair of clicks to swap");
}
