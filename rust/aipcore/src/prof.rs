//! Host cpu spans (TASK-20261214-098, docs/proposed/sim-real/unit-host-cpu.md): wall time per part of the bot host's work on this
//! thread, kept only with SIM_PROF=1 (profiling only: nothing reads it but the `[prof]` line; without the variable no clock is read).
//! Spans nest: each part gets its SELF time (a child's time is taken out of its parent's) and its INCLUSIVE time (counted once while a
//! part is on the stack more than once).

#[cfg(not(target_arch = "wasm32"))]
use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

/// The parts. Path search = the four searches (walk A*, walk reach, nav A*, crew search).
pub const NAMES: [&str; 23] = [
    "walkPlan",
    "walkReach",
    "navSearch",
    "crewSearch",
    "moverSlice",
    "navPlan",
    "claim",
    "claimNext",
    "widen",
    "way",
    "survey",
    "claimPre",
    "claimKeys",
    "claimUntemp",
    "claimScan",
    "claimDoable",
    "claimSeeds",
    "runTurns",
    "snapshot",
    "seedStations",
    "seedNoBest",
    "seedProbe",
    "seedPark",
];
pub const WALK_PLAN: usize = 0;
pub const WALK_REACH: usize = 1;
pub const NAV_SEARCH: usize = 2;
pub const CREW_SEARCH: usize = 3;
pub const MOVER_SLICE: usize = 4;
pub const NAV_PLAN: usize = 5;
pub const CLAIM: usize = 6;
pub const CLAIM_NEXT: usize = 7;
pub const WIDEN: usize = 8;
pub const WAY: usize = 9;
pub const SURVEY: usize = 10;
pub const CLAIM_PRE: usize = 11;
pub const CLAIM_KEYS: usize = 12;
pub const CLAIM_UNTEMP: usize = 13;
pub const CLAIM_SCAN: usize = 14;
pub const CLAIM_DOABLE: usize = 15;
pub const CLAIM_SEEDS: usize = 16;
pub const RUN_TURNS: usize = 17;
pub const SNAPSHOT: usize = 18;
/// (TASK-099) inside `claimSeeds`: the station loop, its `near` lists, its bridge searches, the candidates' evaluation
pub const SEED_STATIONS: usize = 19;
pub const SEED_NEAR: usize = 20;
pub const SEED_BRIDGE: usize = 21;
pub const SEED_EVAL: usize = 22;
#[cfg(not(target_arch = "wasm32"))]
const N: usize = NAMES.len();

#[cfg(not(target_arch = "wasm32"))]
struct Acc {
    own: [u64; N],
    incl: [u64; N],
    calls: [u64; N],
    depth: [u32; N],
    /// (part, entered at)
    stack: Vec<(usize, Instant)>,
    /// the last time self time was charged
    mark: Option<Instant>,
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static ACC: RefCell<Acc> = const { RefCell::new(Acc { own: [0; N], incl: [0; N], calls: [0; N], depth: [0; N], stack: Vec::new(), mark: None }) };
}

/// SIM_PROF=1 (read once).
pub fn on() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        false
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *V.get_or_init(|| std::env::var("SIM_PROF").is_ok_and(|v| v == "1"))
    }
}

/// An open span; it closes when dropped.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct Span(bool);

/// Opens part `k` (a no-op when off).
#[inline]
pub fn span(k: usize) -> Span {
    #[cfg(target_arch = "wasm32")]
    let _ = k;
    if !on() {
        return Span(false);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // wall: profiling only (SIM_PROF)
        let now = Instant::now();
        ACC.with(|a| {
            let mut a = a.borrow_mut();
            if let (Some(&(top, _)), Some(m)) = (a.stack.last(), a.mark) {
                a.own[top] += now.duration_since(m).as_nanos() as u64;
            }
            a.stack.push((k, now));
            a.depth[k] += 1;
            a.calls[k] += 1;
            a.mark = Some(now);
        });
    }
    Span(true)
}

impl Drop for Span {
    fn drop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.0 {
            // wall: profiling only (SIM_PROF)
            let now = Instant::now();
            ACC.with(|a| {
                let mut a = a.borrow_mut();
                if let Some((k, t0)) = a.stack.pop() {
                    if let Some(m) = a.mark {
                        a.own[k] += now.duration_since(m).as_nanos() as u64;
                    }
                    a.depth[k] -= 1;
                    if a.depth[k] == 0 {
                        a.incl[k] += now.duration_since(t0).as_nanos() as u64;
                    }
                }
                a.mark = Some(now);
            });
        }
    }
}

/// The parts so far: `name=self/inclusive/calls` (ms, ms, count), the parts never entered left out.
pub fn report() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        String::new()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        ACC.with(|a| {
            let a = a.borrow();
            (0..N)
                .filter(|&k| a.calls[k] > 0)
                .map(|k| {
                    format!(
                        "{}={:.0}/{:.0}/{}",
                        NAMES[k],
                        a.own[k] as f64 / 1e6,
                        a.incl[k] as f64 / 1e6,
                        a.calls[k]
                    )
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
    }
}
