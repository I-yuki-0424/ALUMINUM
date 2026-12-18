//! unit clock (TASK-20261208-094, docs/proposed/sim-real/unit-clock.md): the service's reconnect back-off and delayed save, and the
//! host's clocks, run on game time under `aipbot sim serve`: a clock that does not advance fires nothing, however much wall time passes.

use super::sched::Clocks;
use super::service::{reconnect_due, save_due};
use crate::build::retry::{stagger, TICK_MS};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

fn cell(ms: f64) -> &'static AtomicU64 {
    Box::leak(Box::new(AtomicU64::new(ms.to_bits())))
}

#[test]
fn clock094_reconnect_advances_with_game_time_only() {
    let c = cell(5000.0);
    let clocks = Clocks::virtual_in(c);
    // TASK-102: reconnect_ms rounded to game ticks plus the bot's stagger, the same for every attempt (no doubling)
    let s = stagger("Bd0a") as f64 * TICK_MS;
    let due = reconnect_due(clocks.real(), 1000.0, "Bd0a");
    assert_eq!(due, 6000.0 + s);
    std::thread::sleep(Duration::from_millis(30));
    assert!(
        clocks.real() < due,
        "a frozen game clock never reaches the reconnect"
    );
    c.store((due - 1.0).to_bits(), Ordering::SeqCst);
    assert!(clocks.real() < due);
    c.store(due.to_bits(), Ordering::SeqCst);
    assert!(
        clocks.real() >= due,
        "1000 game ms (and the stagger) later the reconnect is due"
    );
    assert_eq!(reconnect_due(0.0, 1000.0, "Bd0a"), 1000.0 + s);
    assert_eq!(reconnect_due(0.0, 5000.0, "Bd0a"), 5000.0 + s);
    // a wait that is not a whole tick is rounded up to one
    assert_eq!(reconnect_due(0.0, 120.0, "Bd0a"), 150.0 + s);
}

#[test]
fn clock094_save_debounce_waits_500_game_ms() {
    let c = cell(100.0);
    let clocks = Clocks::virtual_in(c);
    let dirty = Some(clocks.real());
    assert!(!save_due(None, 1e9), "nothing changed: no save");
    std::thread::sleep(Duration::from_millis(20));
    assert!(
        !save_due(dirty, clocks.real()),
        "frozen clock: the save never fires"
    );
    c.store(599.0f64.to_bits(), Ordering::SeqCst);
    assert!(!save_due(dirty, clocks.real()));
    c.store(600.0f64.to_bits(), Ordering::SeqCst);
    assert!(save_due(dirty, clocks.real()));
}

#[test]
fn clock094_virtual_clocks_ignore_wall_time() {
    let c = cell(0.0);
    let clocks = Clocks::virtual_in(c).with_epoch(1_000_000.0);
    let (r0, w0) = (clocks.real(), clocks.wall());
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!((clocks.real(), clocks.wall()), (r0, w0));
    assert_eq!(w0, 1_000_000.0);
    c.store(50.0f64.to_bits(), Ordering::SeqCst);
    assert_eq!((clocks.real(), clocks.wall()), (50.0, 1_000_050.0));
}
