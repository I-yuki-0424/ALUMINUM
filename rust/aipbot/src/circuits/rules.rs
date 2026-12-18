//! Class rules given by the owner (docs/proposed/CIRCUIT-CLASSES-v1.md section 4). Unlike the learned classes (`sample`, `matcher`) these
//! are the owner's own definitions, read from the blueprint's RAW block states and block entities (not `build::state::decided_props`: the
//! builder ignores a hopper's `enabled`, which is what makes the lower hopper locked).
//!
//! Rule 1 (owner 2026-12-14): a hopper holding a renamed item over a locked hopper, with a comparator reading the upper one, is a sorter;
//! a sorter whose lower hopper holds full stacks of the sorted item in all five slots is a double-speed sorter; when the filters are
//! loaded the lower hopper is filled before the upper one (`fill_order`: the builder's contents goals, the planner's fill edge and the
//! verifier's `FillOrder` fault use it).

use crate::proto::nbt::Nbt;
use crate::work::jobs::blueprint::{Blueprint, BpBlock};
use crate::work::nbtfile::{js_string, list, simple_number};
use crate::work::pat::bare;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub type Cell = [i32; 3];

/// One sorter in blueprint cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Sorter {
    /// H1: the filter hopper (holds a renamed item)
    pub upper: Cell,
    /// H2: the locked hopper directly below it
    pub lower: Cell,
    /// the first comparator found reading H1 (direct before through a block; north, south, west, east)
    pub comparator: Cell,
    /// the comparator reads H1 through a redstone conductor between them
    pub through: bool,
    /// the sorted item: H1's non-renamed item kind (one kind), else H2's kind for a double-speed sorter, else None
    pub item: Option<String>,
    /// H2's five slots all hold full stacks of the sorted item
    pub double: bool,
}

/// One item of a block entity's `Items`, as the rule reads it.
#[derive(Clone, Debug)]
struct Stack {
    slot: i64,
    item: String,
    count: f64,
    renamed: bool,
    other: bool,
}

/// An item with a custom name: 1.21 `components."minecraft:custom_name"`, or the 1.20 `tag.display.Name`.
fn renamed(it: &Nbt) -> bool {
    if it
        .get("components")
        .and_then(|c| c.get("minecraft:custom_name"))
        .is_some()
    {
        return true;
    }
    it.get("tag")
        .and_then(|t| t.get("display"))
        .and_then(|d| d.get("Name"))
        .is_some()
}

fn has_components(it: &Nbt) -> bool {
    match it.get("components").or_else(|| it.get("tag")) {
        Some(Nbt::Compound(m)) => !m.is_empty(),
        Some(_) => true,
        None => false,
    }
}

fn stacks(b: &BpBlock) -> Vec<Stack> {
    let Some(be) = b.nbt.as_deref() else {
        return Vec::new();
    };
    let Some(items) = be.get("Items") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for it in list(items) {
        let Some(id) = it.get("id") else { continue };
        let slot = it.get("Slot").map(simple_number).unwrap_or(f64::NAN);
        let count = it
            .get("count")
            .or_else(|| it.get("Count"))
            .map_or(1.0, simple_number);
        if !slot.is_finite() || slot < 0.0 || count.is_nan() || count <= 0.0 {
            continue;
        }
        let r = renamed(it);
        out.push(Stack {
            slot: slot as i64,
            item: bare(&js_string(id)).to_string(),
            count,
            renamed: r,
            other: !r && has_components(it),
        });
    }
    out
}

/// BlockState.isRedstoneConductor of 1.21.1 by block name (tools/sim's fact table; slabs conduct only as `type=double`, the only block
/// whose states differ). An unknown name: not a conductor.
pub fn conductor(name: &str, props: &[(String, String)]) -> bool {
    static T: OnceLock<HashMap<String, bool>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let mut m: HashMap<String, bool> = HashMap::new();
        // rows `[id,"name",conductor,...`
        for l in forgeaip_sim::data::FACTS_1211.lines() {
            let mut q = l.splitn(3, '"');
            let (Some(_), Some(n), Some(rest)) = (q.next(), q.next(), q.next()) else {
                continue;
            };
            let c = rest.trim_start_matches(',').starts_with('1');
            m.entry(n.to_string()).and_modify(|v| *v |= c).or_insert(c);
        }
        m
    });
    let n = bare(name);
    if n.ends_with("_slab") {
        return props.iter().any(|(k, v)| k == "type" && v == "double");
    }
    t.get(n).copied().unwrap_or(false)
}

/// Item.getMaxStackSize of 1.21.1 (the bot's registry; 64 for an unknown name).
pub fn stack_size(item: &str) -> f64 {
    static T: OnceLock<HashMap<String, u32>> = OnceLock::new();
    let t = T.get_or_init(|| {
        crate::data::Registry::vanilla()
            .items()
            .map(|i| (i.name.clone(), i.stack_size))
            .collect()
    });
    f64::from(t.get(bare(item)).copied().unwrap_or(64))
}

fn step(f: &str) -> Option<Cell> {
    Some(match f {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        "east" => [1, 0, 0],
        _ => return None,
    })
}

fn prop<'a>(props: &'a [(String, String)], k: &str) -> Option<&'a str> {
    props.iter().find(|p| p.0 == k).map(|p| p.1.as_str())
}

/// Every sorter of the blueprint (blueprint cells), in block order.
pub fn detect(bp: &Blueprint) -> Vec<Sorter> {
    let name_of = |b: &BpBlock| bp.palette.get(b.s as usize).map(|p| bare(&p.name));
    // H1 candidates first: a hopper holding a renamed item (most blueprints have none, and then no cell map is built)
    let cands: Vec<&BpBlock> = bp
        .blocks
        .iter()
        .filter(|b| name_of(b) == Some("hopper") && stacks(b).iter().any(|s| s.renamed))
        .collect();
    if cands.is_empty() {
        return Vec::new();
    }
    let mut at: HashMap<Cell, &BpBlock> = HashMap::with_capacity(bp.blocks.len());
    for b in &bp.blocks {
        at.insert([b.x, b.y, b.z], b);
    }
    let state = |c: Cell| {
        at.get(&c).and_then(|b| {
            bp.palette
                .get(b.s as usize)
                .map(|p| (bare(&p.name), p.props.as_slice()))
        })
    };
    let mut out = Vec::new();
    for h1 in cands {
        let up = [h1.x, h1.y, h1.z];
        let lo = [h1.x, h1.y - 1, h1.z];
        // H2: a hopper directly below, locked (`enabled=false`)
        match state(lo) {
            Some(("hopper", p)) if prop(p, "enabled") == Some("false") => {}
            _ => continue,
        }
        // a comparator reading H1: DiodeBlock.getInputSignal reads pos.relative(FACING); ComparatorBlock reads a container there, or one
        // block further when that cell is a redstone conductor (tools/sim redstone.rs `diode_input`)
        let mut found: Option<(Cell, bool)> = None;
        for f in ["north", "south", "west", "east"] {
            let d = step(f).unwrap_or([0, 0, 0]);
            let p1 = [up[0] - d[0], up[1], up[2] - d[2]];
            if let Some(("comparator", p)) = state(p1) {
                if prop(p, "facing") == Some(f) {
                    found = Some((p1, false));
                    break;
                }
            }
            if let Some((n, p)) = state(p1) {
                if conductor(n, p) {
                    let p2 = [up[0] - 2 * d[0], up[1], up[2] - 2 * d[2]];
                    if let Some(("comparator", q)) = state(p2) {
                        if prop(q, "facing") == Some(f) && found.is_none() {
                            found = Some((p2, true));
                        }
                    }
                }
            }
        }
        let Some((comparator, through)) = found else {
            continue;
        };
        let s1 = stacks(h1);
        let kinds: HashSet<&str> = s1
            .iter()
            .filter(|s| !s.renamed && !s.other)
            .map(|s| s.item.as_str())
            .collect();
        let s2 = at.get(&lo).map(|b| stacks(b)).unwrap_or_default();
        // double speed: slots 0..4 of H2 each hold one full stack of the sorted item (no components)
        let full: Option<String> = {
            let first = s2.iter().find(|s| s.slot == 0).map(|s| s.item.clone());
            match first {
                Some(k)
                    if (0..5).all(|sl| {
                        s2.iter().any(|s| {
                            s.slot == sl
                                && s.item == k
                                && !s.renamed
                                && !s.other
                                && s.count >= stack_size(&s.item)
                        })
                    }) && (kinds.is_empty() || kinds.contains(k.as_str())) =>
                {
                    Some(k)
                }
                _ => None,
            }
        };
        let item = if kinds.len() == 1 {
            kinds.iter().next().map(|s| s.to_string())
        } else {
            full.clone()
        };
        out.push(Sorter {
            upper: up,
            lower: lo,
            comparator,
            through,
            item,
            double: full.is_some(),
        });
    }
    out
}

/// (sorters, double-speed sorters).
pub fn counts(v: &[Sorter]) -> (usize, usize) {
    (v.len(), v.iter().filter(|s| s.double).count())
}

/// Rule 1's order as (lower, upper) cell pairs: the lower hopper's contents before the upper hopper's.
pub fn fill_order(bp: &Blueprint) -> Vec<(Cell, Cell)> {
    detect(bp).into_iter().map(|s| (s.lower, s.upper)).collect()
}

/// `aipbot circuits rules FILE`: the counts, then one line per sorter.
pub fn run(src: &str) -> Result<(), String> {
    let buf = std::fs::read(src).map_err(|e| format!("{src}: {e}"))?;
    let bp =
        crate::work::jobs::litematic::read(&buf, false).map_err(|e| format!("{src}: {e:?}"))?;
    let v = detect(&bp);
    let (n, d) = counts(&v);
    println!("sorters {n}");
    println!("double_speed {d}");
    for s in &v {
        println!(
            "sorter upper {:?} lower {:?} comparator {:?}{} item {} double {}",
            s.upper,
            s.lower,
            s.comparator,
            if s.through { " (through a block)" } else { "" },
            s.item.as_deref().unwrap_or("-"),
            s.double
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::jobs::blueprint::PState;
    use std::sync::Arc;

    type P<'a> = &'a [(&'a str, &'a str)];

    /// (slot, item, count, renamed)
    type It<'a> = (i8, &'a str, i32, bool);

    fn items(v: &[It]) -> Arc<Nbt> {
        let l = v
            .iter()
            .map(|(slot, id, n, named)| {
                let mut c = vec![
                    ("id".to_string(), Nbt::String(format!("minecraft:{id}"))),
                    ("Slot".to_string(), Nbt::Byte(*slot)),
                    ("count".to_string(), Nbt::Int(*n)),
                ];
                if *named {
                    c.push((
                        "components".to_string(),
                        Nbt::Compound(vec![(
                            "minecraft:custom_name".to_string(),
                            Nbt::String("\"Dummy\"".into()),
                        )]),
                    ));
                }
                Nbt::Compound(c)
            })
            .collect();
        Arc::new(Nbt::Compound(vec![
            ("id".into(), Nbt::String("minecraft:hopper".into())),
            ("Items".into(), Nbt::List(10, l)),
        ]))
    }

    struct B {
        palette: Vec<PState>,
        blocks: Vec<BpBlock>,
    }
    impl B {
        fn new() -> B {
            B {
                palette: vec![PState {
                    name: "minecraft:air".into(),
                    props: vec![],
                }],
                blocks: vec![],
            }
        }
        fn put(mut self, at: Cell, n: &str, p: P, nbt: Option<Arc<Nbt>>) -> B {
            self.blocks.retain(|b| [b.x, b.y, b.z] != at);
            self.palette.push(PState {
                name: format!("minecraft:{n}"),
                props: p
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            });
            self.blocks.push(BpBlock {
                x: at[0],
                y: at[1],
                z: at[2],
                s: (self.palette.len() - 1) as u32,
                nbt,
            });
            self
        }
        fn bp(self) -> Blueprint {
            Blueprint {
                size: [6, 4, 3],
                palette: self.palette,
                blocks: self.blocks,
                entities: vec![],
                data_version: 3955,
                offset: None,
            }
        }
    }

    const FILTER: &[It] = &[
        (0, "cobblestone", 18, false),
        (1, "cobblestone", 1, true),
        (2, "cobblestone", 1, true),
        (3, "cobblestone", 1, true),
        (4, "cobblestone", 1, true),
    ];
    const FULL: &[It] = &[
        (0, "cobblestone", 64, false),
        (1, "cobblestone", 64, false),
        (2, "cobblestone", 64, false),
        (3, "cobblestone", 64, false),
        (4, "cobblestone", 64, false),
    ];

    /// A sorter cell: stone floor, H2 (2,1,1) locked, H1 (2,2,1) with the filter, a comparator at (3,2,1) reading H1 (facing west).
    fn cell(lower: Option<&[It]>, enabled: &str, filter: &[It]) -> B {
        let mut b = B::new();
        for x in 0..6 {
            b = b.put([x, 0, 1], "stone", &[], None);
        }
        b.put(
            [2, 1, 1],
            "hopper",
            &[("facing", "down"), ("enabled", enabled)],
            lower.map(items),
        )
        .put(
            [2, 2, 1],
            "hopper",
            &[("facing", "down"), ("enabled", "true")],
            Some(items(filter)),
        )
        .put([3, 1, 1], "stone", &[], None)
        .put(
            [3, 2, 1],
            "comparator",
            &[
                ("facing", "west"),
                ("mode", "compare"),
                ("powered", "false"),
            ],
            None,
        )
    }

    #[test]
    fn detects_a_sorter_and_a_double_speed_sorter() {
        let v = detect(&cell(None, "false", FILTER).bp());
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!(
            (v[0].upper, v[0].lower, v[0].comparator, v[0].through),
            ([2, 2, 1], [2, 1, 1], [3, 2, 1], false)
        );
        assert_eq!(v[0].item.as_deref(), Some("cobblestone"));
        assert!(!v[0].double);
        let v = detect(&cell(Some(FULL), "false", FILTER).bp());
        assert_eq!(counts(&v), (1, 1));
        // not full: one slot 63, or a slot of another item
        let mut part = FULL.to_vec();
        part[4].2 = 63;
        assert_eq!(
            counts(&detect(&cell(Some(&part), "false", FILTER).bp())),
            (1, 0)
        );
        let mut other = FULL.to_vec();
        other[2].1 = "dirt";
        assert_eq!(
            counts(&detect(&cell(Some(&other), "false", FILTER).bp())),
            (1, 0)
        );
        // full stacks of a 16-stack item count as full at 16
        let pearl: Vec<It> = (0..5).map(|s| (s, "ender_pearl", 16, false)).collect();
        let pf: Vec<It> = vec![(0, "ender_pearl", 10, false), (1, "ender_pearl", 1, true)];
        assert_eq!(
            counts(&detect(&cell(Some(&pearl), "false", &pf).bp())),
            (1, 1)
        );
    }

    #[test]
    fn rule_negatives() {
        // unlocked lower hopper
        assert!(detect(&cell(None, "true", FILTER).bp()).is_empty());
        // no comparator
        let b = cell(None, "false", FILTER).put([3, 2, 1], "stone", &[], None);
        assert!(detect(&b.bp()).is_empty());
        // comparator facing away (its input is (4,2,1))
        let b = cell(None, "false", FILTER).put(
            [3, 2, 1],
            "comparator",
            &[
                ("facing", "east"),
                ("mode", "compare"),
                ("powered", "false"),
            ],
            None,
        );
        assert!(detect(&b.bp()).is_empty());
        // no renamed item in the upper hopper
        let plain: Vec<It> = FILTER
            .iter()
            .map(|&(s, i, n, _)| (s, i, n, false))
            .collect();
        assert!(detect(&cell(None, "false", &plain).bp()).is_empty());
        // no hopper below
        let b = cell(None, "false", FILTER).put([2, 1, 1], "chest", &[], None);
        assert!(detect(&b.bp()).is_empty());
    }

    #[test]
    fn rule_comparator_through_a_block() {
        // the comparator one further, a solid conductor between: reads H1 (ComparatorBlock.getInputSignal)
        let through = |mid: &str| {
            cell(None, "false", FILTER)
                .put([3, 2, 1], mid, &[], None)
                .put([4, 1, 1], "stone", &[], None)
                .put(
                    [4, 2, 1],
                    "comparator",
                    &[
                        ("facing", "west"),
                        ("mode", "compare"),
                        ("powered", "false"),
                    ],
                    None,
                )
                .bp()
        };
        let v = detect(&through("stone"));
        assert_eq!(v.len(), 1);
        assert!(v[0].through && v[0].comparator == [4, 2, 1]);
        // glass is no conductor: no reading, no sorter
        assert!(detect(&through("glass")).is_empty());
        assert!(conductor("stone", &[]) && !conductor("glass", &[]) && !conductor("hopper", &[]));
        let dbl = [("type".to_string(), "double".to_string())];
        assert!(conductor("stone_slab", &dbl) && !conductor("stone_slab", &[]));
    }

    #[test]
    fn rule_contents_order_of_a_built_target() {
        use crate::build::job::BuildJob;
        use crate::build::target::Target;
        let bp = cell(Some(FULL), "false", FILTER).bp();
        let t = Target::new(&bp, [100, 64, 100]).expect("target");
        let goal = |c: (i32, i32, i32)| t.contents_at.get(&c).cloned().unwrap_or_default();
        let lo = goal((102, 65, 101));
        let up = goal((102, 66, 101));
        assert_eq!((lo.len(), up.len()), (1, 1), "{:?}", t.contents);
        assert_eq!(t.contents_first.get(&up[0]), Some(&lo));
        assert!(!t.contents_first.contains_key(&lo[0]));
        let mut job = BuildJob::new(Arc::new(t), Arc::new(|| 0.0), Arc::new(|_: &str| {}));
        assert_eq!(job.contents_first_open(up[0], &|_| false), lo);
        let lk = job.t.contents[lo[0]].k.clone();
        // set in the same batch (the placement shortcut)
        assert!(job.contents_first_open(up[0], &|k| k == lk).is_empty());
        job.contents_done.insert(lk);
        assert!(job.contents_first_open(up[0], &|_| false).is_empty());
        assert!(job.contents_first_open(lo[0], &|_| false).is_empty());
        // the filter open (not closed in): its goal and the lower one wait for the Late stage
        assert!(!job.early_goal(up[0]) && !job.early_goal(lo[0]));
        // the filter closed in on every side: it is set at placement (Place stage), so the lower hopper's goal is promoted to Place too
        let closed = cell(Some(FULL), "false", FILTER)
            .put([1, 2, 1], "stone", &[], None)
            .put([2, 2, 0], "stone", &[], None)
            .put([2, 2, 2], "stone", &[], None)
            .put([2, 3, 1], "stone", &[], None)
            .bp();
        let t = Target::new(&closed, [0, 0, 0]).expect("target");
        let (l2, u2) = (t.contents_at[&(2, 1, 1)][0], t.contents_at[&(2, 2, 1)][0]);
        assert!(t.contents[u2].closed && !t.contents[l2].closed);
        let job = BuildJob::new(Arc::new(t), Arc::new(|| 0.0), Arc::new(|_: &str| {}));
        assert!(job.early_goal(l2) && job.early_goal(u2));
        assert_eq!(
            job.contents_task(l2).stage(),
            crate::build::task::Stage::Place
        );
        // a plain sorter (empty lower hopper): no order to keep
        let t = Target::new(&cell(None, "false", FILTER).bp(), [0, 0, 0]).expect("target");
        assert!(t.contents_first.is_empty());
    }

    #[test]
    fn an_open_hopper_waits_for_the_hopper_it_points_at_to_be_filled() {
        // CI-build's filters (TASK-20261218-102): plain items over a full locked hopper, no renamed item and no comparator, so no rule 1;
        // set first, the open upper hopper ran its barriers down into the lower one
        use crate::build::job::BuildJob;
        use crate::build::target::Target;
        let plain: Vec<It> = FILTER
            .iter()
            .map(|&(s, i, n, _)| (s, i, n, false))
            .collect();
        let bp = cell(Some(FULL), "false", &plain)
            .put([3, 2, 1], "stone", &[], None)
            .bp();
        assert!(detect(&bp).is_empty());
        let t = Target::new(&bp, [0, 0, 0]).expect("target");
        let (lo, up) = (t.contents_at[&(2, 1, 1)][0], t.contents_at[&(2, 2, 1)][0]);
        assert!(t.contents_first.is_empty());
        let mut job = BuildJob::new(Arc::new(t), Arc::new(|| 0.0), Arc::new(|_: &str| {}));
        let t2 = job.t.clone();
        let mut seen = |c: (i32, i32, i32)| t2.at(c.0, c.1, c.2).cloned();
        let why = job.contents_wait(up, &mut seen);
        assert!(
            why.as_deref()
                .is_some_and(|w| w.contains("hopper at 2,1,1")),
            "{why:?}"
        );
        // the lower one (locked, as it stands) waits for nothing
        assert_eq!(job.contents_wait(lo, &mut seen), None);
        let lk = job.t.contents[lo].k.clone();
        job.contents_done.insert(lk);
        assert_eq!(job.contents_wait(up, &mut seen), None);
    }

    #[test]
    fn rule_planner_edge_and_verifier_fault() {
        use crate::build::sequence::edges::{base, why, Model};
        use crate::build::sequence::planfile::{FStep, PlanFile};
        use crate::build::sequence::verify::replay;
        let bp = cell(Some(FULL), "false", FILTER).bp();
        let m = Model::new(&bp);
        assert_eq!(m.fill_first, vec![([2, 1, 1], [2, 2, 1])]);
        let g = base(&m);
        let (lo, up) = (m.at([2, 1, 1]).unwrap(), m.at([2, 2, 1]).unwrap());
        let (fl, fu) = (g.fill[&lo], g.fill[&up]);
        assert!(g.preds[fu as usize].contains(&(fl, why::SORTER)));
        assert_eq!(why::NAMES[why::SORTER as usize], "sorter");
        let d = std::rc::Rc::new(
            forgeaip_sim::data::Data::from_file(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tools/sim/data/data-1.21.1.json"
            ))
            .expect("data"),
        );
        let st = |kind: char, c: Cell| FStep {
            kind,
            c,
            face: if kind == 'P' { Some(0) } else { None },
            deps: vec![],
            stance: None,
        };
        let plan = |fills: [Cell; 2]| {
            let mut v: Vec<FStep> = m.cells.iter().map(|c| st('P', *c)).collect();
            v.extend(fills.iter().map(|c| st('F', *c)));
            PlanFile {
                version: 1,
                size: m.size,
                temp_block: "dirt".into(),
                areas: vec![v],
                ..Default::default()
            }
        };
        let run = |p: &PlanFile| {
            let seq: Vec<(u16, u32)> = (0..p.areas[0].len() as u32).map(|i| (0, i)).collect();
            replay(d.clone(), &m, p, &seq, None, None)
        };
        let bad = run(&plan([[2, 2, 1], [2, 1, 1]]));
        assert_eq!(bad.faults.get("FillOrder"), Some(&1), "{:?}", bad.first);
        assert!(bad.recs[&[2, 2, 1]].kind == "FillOrder");
        let good = run(&plan([[2, 1, 1], [2, 2, 1]]));
        assert_eq!(good.faults.get("FillOrder"), None, "{:?}", good.first);
    }
}
