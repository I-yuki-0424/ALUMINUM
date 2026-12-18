//! TASK-20261218-102 (docs/proposed/sim-real/unit-102-retry.md): retries on game ticks (rust/aipbot/src/build/retry.rs) and the host timers
//! built on them. The file's name sorts last among the test targets, so `cargo test -q retry_ | tail -3` (the unit's check) shows its line.

use aipbot::build::retry::*;
use aipbot::host::service::reconnect_due;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn retry_event_wakes_on_the_next_tick() {
    let mut r = Retry::new();
    let now = 10_000.0; // tick 200
    let due = r.arm(
        "5,64,5",
        (5, 64, 5),
        Cause::Block,
        now,
        "Bd0a",
        FALLBACK_TICKS,
    );
    assert!(due >= ms_of(200 + FALLBACK_TICKS));
    // a change far away wakes nothing
    assert!(r.on_block((40, 64, 40), now + 50.0).is_empty());
    // a change beside the cell, at tick 201: the retry is due at tick 202
    let w = r.on_block((6, 65, 4), now + 50.0);
    assert_eq!(w, vec![("5,64,5".to_string(), ms_of(202))]);
    assert_eq!(r.waiting(), 0);
    assert_eq!(r.woken, 1);
    // a second change finds nothing waiting
    assert!(r.on_block((6, 65, 4), now + 100.0).is_empty());
}

#[test]
fn retry_items_wake_only_item_causes() {
    let mut r = Retry::new();
    r.arm("a", (0, 0, 0), Cause::Item, 0.0, "x", FALLBACK_TICKS);
    r.arm("b", (100, 0, 0), Cause::Path, 0.0, "x", PATH_FALLBACK_TICKS);
    let w = r.on_items(1000.0);
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].0, "a");
    assert_eq!(r.waiting(), 1);
}

#[test]
fn retry_fallback_is_fixed_not_doubling() {
    let mut r = Retry::new();
    let name = "Bd0a";
    let s = stagger(name);
    let mut waits = Vec::new();
    for attempt in 0..8 {
        let now = 1000.0 * f64::from(attempt) * 100.0;
        let due = r.arm("k", (0, 0, 0), Cause::Block, now, name, FALLBACK_TICKS);
        waits.push(due - ms_of(tick_of(now)));
    }
    assert!(
        waits.iter().all(|w| *w == ms_of(FALLBACK_TICKS + s)),
        "{waits:?}"
    );
    assert_eq!(due_ms(0.0, name, COOL_TICKS), ms_of(COOL_TICKS + s));
    assert_eq!(
        due_ms(10_000.0, name, COOL_TICKS),
        due_ms(0.0, name, COOL_TICKS) + 10_000.0
    );
}

#[test]
fn retry_stagger_spreads_a_crew_and_repeats() {
    let names: Vec<String> = (0..12)
        .map(|i| format!("Bd0{}", (b'a' + i) as char))
        .collect();
    let s: Vec<i64> = names.iter().map(|n| stagger(n)).collect();
    assert!(s.iter().all(|v| (0..STAGGER_TICKS).contains(v)));
    let distinct: BTreeSet<i64> = s.iter().copied().collect();
    assert!(distinct.len() >= 4, "12 bots on at least 4 ticks: {s:?}");
    let again: Vec<i64> = names.iter().map(|n| stagger(n)).collect();
    assert_eq!(s, again);
}

#[test]
fn retry_cap_bounds_retries_per_tick() {
    let mut r = Retry::new();
    // twenty cells beside one another fail at once; one block change wakes all of them
    for i in 0..20 {
        r.arm(
            &format!("{i}"),
            (i % 3, 0, i / 3 % 3),
            Cause::Path,
            0.0,
            "same",
            PATH_FALLBACK_TICKS,
        );
    }
    let mut per: BTreeMap<i64, u32> = BTreeMap::new();
    let w = r.on_block((1, 0, 1), 500.0); // tick 10
    assert_eq!(w.len(), 20);
    for (_, ms) in &w {
        *per.entry(tick_of(*ms)).or_insert(0) += 1;
    }
    assert!(per.values().all(|n| *n <= CAP_PER_TICK), "{per:?}");
    assert_eq!(
        *per.keys().next().unwrap(),
        11,
        "the first ones on the next tick"
    );
    assert_eq!(per.len(), 5, "20 retries over 5 ticks of 4");
    assert!(r.capped > 0);
}

#[test]
fn retry_parks_after_n_attempts_not_after_time() {
    // the callers park after MAX_FAILS attempts; the waits between them stay one fallback each, so N attempts take N fallbacks
    let mut r = Retry::new();
    let n = aipbot::build::job::MAX_FAILS as i64;
    let mut now = 0.0;
    for _ in 0..n {
        now = r.arm("k", (0, 0, 0), Cause::Block, now, "Bd0a", FALLBACK_TICKS);
    }
    assert_eq!(tick_of(now), n * (FALLBACK_TICKS + stagger("Bd0a")));
    assert!(
        now <= 60_000.0,
        "eight attempts within a minute, not 8 doublings"
    );
}

#[test]
fn retry_cause_from_why() {
    assert_eq!(Cause::of("missing_item"), Cause::Item);
    assert_eq!(Cause::of("no way to the stance 1,2,3"), Cause::Path);
    assert_eq!(Cause::of("got minecraft:air"), Cause::Block);
}

#[test]
fn retry_reconnect_and_host_timers_do_not_double() {
    let s = ms_of(stagger("Bd0a"));
    // every attempt waits the same game time: reconnect_ms (rounded up to a tick) plus the bot's stagger
    for now in [0.0, 50_000.0, 3_600_000.0] {
        assert_eq!(reconnect_due(now, 3000.0, "Bd0a") - now, 3000.0 + s);
    }
    assert_eq!(due_ms(0.0, "Bd0a", COOL_TICKS), 5000.0 + s);
    assert_eq!(due_ms(0.0, "Bd0a", IDLE_TICKS), 6000.0 + s);
    assert_eq!(due_ms(0.0, "Bd0a", REPAIR_TICKS), 3000.0 + s);
}
