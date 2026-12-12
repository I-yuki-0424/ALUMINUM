//! Difficulty (the owner's pipeline, 2026-12-12): the expected seconds a survival bot (reach 4.5, no flight) spends on a cell or a step.
//! The areas are balanced on it (`areas::deep`), the schedule simulates with it (`schedule`), the plan file's `stats` trailer reports it.
//!
//! Formula for a blueprint cell (`cell_secs`, known before the order):
//!   PLACE (0.75 s: a plain supported block: aim, click, the server's answer)
//!   + CIRCUIT (0.5 s) when the block is a redstone component (it is checked in place, it may need the right neighbour first)
//!   + ORIENT (0.35 s) when its state depends on how it is placed (facing, axis, half, rotation, slab type, attach face, hinge)
//!   + BUCKET (1.5 s: fill the bucket, aim, pour) for a fluid source or a waterlogged block
//!   + FILL (4.0 s: open the container, move the stacks, close) when the blueprint holds items in it.
//!
//! A step (`step_secs`): P = the cell's place part, B = BUCKET, F = FILL, T/R (temporary block / rail on) = PLACE, U/Q (off) = DIG.
//! Walking between stances: WALK (0.25 s) per block. Calibration: PLACE and WALK are the owner's numbers (2026-12-12); a temporary block
//! costs a place and a dig (DIG 0.75 s: dirt by hand); CIRCUIT, ORIENT, BUCKET and FILL are estimates, not yet measured on the server.

use super::edges::Model;

pub const PLACE: f64 = 0.75;
pub const DIG: f64 = 0.75;
pub const WALK: f64 = 0.25;
pub const CIRCUIT: f64 = 0.5;
pub const ORIENT: f64 = 0.35;
pub const BUCKET: f64 = 1.5;
pub const FILL: f64 = 4.0;

/// A redstone component: its state is a circuit's, placing it wrong or early changes the machine.
pub fn circuit(n: &str) -> bool {
    matches!(
        n,
        "redstone_wire"
            | "repeater"
            | "comparator"
            | "observer"
            | "piston"
            | "sticky_piston"
            | "redstone_torch"
            | "redstone_wall_torch"
            | "redstone_block"
            | "lever"
            | "hopper"
            | "dropper"
            | "dispenser"
            | "crafter"
            | "target"
            | "daylight_detector"
            | "tripwire_hook"
            | "tripwire"
            | "redstone_lamp"
            | "note_block"
            | "powered_rail"
            | "detector_rail"
            | "activator_rail"
            | "sculk_sensor"
            | "calibrated_sculk_sensor"
            | "lectern"
            | "trapped_chest"
    ) || n.ends_with("_button")
        || n.ends_with("_pressure_plate")
}

/// The placed state depends on the click (face, look, hit height).
pub fn oriented(props: &[(String, String)]) -> bool {
    props.iter().any(|(k, _)| {
        matches!(
            k.as_str(),
            "facing" | "axis" | "half" | "rotation" | "type" | "face" | "hinge" | "attachment"
        )
    })
}

/// The place step of cell i (P).
pub fn place_secs(m: &Model, i: u32) -> f64 {
    let n = m.name(i);
    let mut s = PLACE;
    if circuit(n) {
        s += CIRCUIT;
    }
    if m.props.get(i as usize).is_some_and(|p| oriented(p)) {
        s += ORIENT;
    }
    s
}

/// Everything cell i costs before any temporary block: place, bucket, fill.
pub fn cell_secs(m: &Model, i: u32) -> f64 {
    let mut s = place_secs(m, i);
    if m.source(i) || m.logged(i) {
        s += BUCKET;
    }
    if m.items.get(i as usize).copied().unwrap_or(false) {
        s += FILL;
    }
    s
}

/// A plan step of kind `k` on cell `c` (`m.at(c)` for P).
pub fn step_secs(m: &Model, k: char, c: [i32; 3]) -> f64 {
    match k {
        'P' => m.at(c).map_or(PLACE, |i| place_secs(m, i)),
        'B' => BUCKET,
        'F' => FILL,
        'T' | 'R' => PLACE,
        'U' | 'Q' => DIG,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::super::edges::tests::bp;
    use super::*;

    #[test]
    fn order_plan2_difficulty_table() {
        let b = bp(&[
            ([0, 0, 0], "stone", &[]),
            ([1, 0, 0], "repeater", &[("facing", "north")]),
            ([2, 0, 0], "chest", &[("facing", "north")]),
        ]);
        let m = Model::new(&b);
        let s = |c: [i32; 3]| cell_secs(&m, m.at(c).unwrap_or(0));
        assert!((s([0, 0, 0]) - PLACE).abs() < 1e-9);
        assert!((s([1, 0, 0]) - (PLACE + CIRCUIT + ORIENT)).abs() < 1e-9);
        assert!((s([2, 0, 0]) - (PLACE + ORIENT)).abs() < 1e-9);
        assert!(
            (step_secs(&m, 'T', [5, 5, 5]) + step_secs(&m, 'U', [5, 5, 5]) - (PLACE + DIG)).abs()
                < 1e-9
        );
    }
}
