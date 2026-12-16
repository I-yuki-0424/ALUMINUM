//! The sweep planner (build::sweep, TASK-20261216-101, docs/proposed/build-order/unit-sweep.md): the same blueprint gives the same plan, byte for
//! byte as AIPSWEEP text, and the same check on 1 and on 4 threads. Every analysis is made anew (each hash map has its own order).

use aipbot::build::sweep::{analyze, order, text};
use aipbot::work::jobs::litematic;

/// (CI-build takes a minute a plan; these two have 10 and 23 groups for the threads to share and take about a second)
const FILES: [&str; 2] = ["iron-farm-34-nether-side-main", "easy-ironfarm-fixd"];

#[test]
fn sweep_plan_is_the_same_on_any_number_of_threads() {
    for file in FILES {
        let path = format!(
            "{}/../../tests/fixtures/{file}.litematic",
            env!("CARGO_MANIFEST_DIR")
        );
        let buf = std::fs::read(path).expect("the fixture");
        let bp = litematic::read(&buf, false).expect("a blueprint");
        let plan = |threads: usize| {
            let p = order::planned_on(&bp, &analyze::all(&bp), 8, "dirt", threads).expect(file);
            assert!(p.plan.strokes.len() > 20, "{}", p.plan.strokes.len());
            let check = format!("{} {:?} {:?}", p.rounds, p.report.faults, p.report.notes);
            (text::write(&p.plan), check)
        };
        let one = plan(1);
        for threads in [4, 1, 4] {
            let o = plan(threads);
            assert!(o.0 == one.0, "{file}: another plan on {threads} threads");
            assert_eq!(o.1, one.1, "{file}: another check on {threads} threads");
        }
    }
}
