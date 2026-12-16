//! Destroy and redo (docs/proposed/build-order/unit-procs-repair.md, TASK-20261212-097): the executor reports the cells of an area whose
//! state differs from what the plan expects at that point; this finds the smallest set of cells to break, a safe order to break them in
//! (power sources first, then from the top down, what hangs on a cell before the cell), and the steps that rebuild them, each candidate
//! confirmed on the micro-simulator (`procs::Micro`) with the area's neighbourhood as it actually stands.
//!
//! Break sets are tried growing: the wrong cells alone; plus the cells that depend on them (stand on, hang on, are clicked against,
//! continue their rail, watch them); plus those transitively; plus every cell within 1 the plan placed after them; plus every cell
//! within 1. The first set whose break-and-redo leaves every cell of the neighbourhood holding its wanted state wins.
//!
//! World dump (`AIPWORLD 1`, what the executor writes):
//! ```text
//! AIPWORLD 1
//! done <area> <i>                     area's queue steps 0..=i are done (absent: the whole area is done)
//! cell <x> <y> <z> <state>            a cell whose actual state differs from the plan's (minecraft:air = missing)
//! end
//! ```
//! `aipbot sequence repair --plan P --world DUMP --bp BLUEPRINT [--budget N] [--registry R]`

use super::dry;
use super::edges::{self, add, Cell, Model, FACES};
use super::planfile::PlanFile;
use super::procs::{self, want_of, Case, Micro, PStep, Stats};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

/// The neighbourhood of the wrong cells the micro world holds.
pub const NEAR: i32 = 2;
/// Break sets above this size or span are not simulated (the micro slot is 24 cells; the search grows with the cells).
pub const MAX_SET: usize = 24;
pub const MAX_SPAN: i32 = 8;
/// How far below a cell the support column is followed.
pub const CHAIN: usize = 8;

#[derive(Default, Debug, Clone)]
pub struct Dump {
    pub done: HashMap<u16, u32>,
    pub cells: HashMap<Cell, String>,
}

pub fn read_dump(text: &str) -> Result<Dump, String> {
    let mut d = Dump::default();
    let mut lines = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
    if lines.next().map(str::trim) != Some("AIPWORLD 1") {
        return Err("not AIPWORLD 1".into());
    }
    for l in lines {
        let f: Vec<&str> = l.split_whitespace().collect();
        let int = |s: &str| s.parse::<i32>().map_err(|e| format!("{l}: {e}"));
        match f.first().copied() {
            Some("done") if f.len() == 3 => {
                d.done.insert(int(f[1])? as u16, int(f[2])? as u32);
            }
            Some("cell") if f.len() == 5 => {
                d.cells
                    .insert([int(f[1])?, int(f[2])?, int(f[3])?], f[4].to_string());
            }
            Some("end") => break,
            _ => return Err(format!("bad line: {l}")),
        }
    }
    Ok(d)
}

#[derive(Debug, Clone, Default)]
pub struct Repair {
    /// cells not holding their wanted state
    pub wrong: Vec<Cell>,
    /// (cell, the state seen, the state wanted) of each wrong cell
    pub seen: Vec<(Cell, String, String)>,
    /// the cells to break, in order
    pub breaks: Vec<Cell>,
    /// the steps that rebuild them (absolute blueprint cells, click faces)
    pub redo: Vec<PStep>,
    pub verified: bool,
    pub checks: usize,
    /// every break set tried: (label, size, outcome)
    pub tried: Vec<(String, usize, String)>,
}

impl Repair {
    pub fn text(&self) -> String {
        let mut s = format!(
            "REPAIR wrong={} break={} redo={} verified={} checks={}\n",
            self.wrong.len(),
            self.breaks.len(),
            self.redo.len(),
            self.verified,
            self.checks
        );
        for (c, have, want) in &self.seen {
            let _ = writeln!(
                s,
                "# wrong {} {} {} have {have} want {want}",
                c[0], c[1], c[2]
            );
        }
        for (l, n, o) in &self.tried {
            let _ = writeln!(s, "# tried {l} size={n}: {o}");
        }
        for c in &self.breaks {
            let _ = writeln!(s, "X {} {} {} -", c[0], c[1], c[2]);
        }
        for st in &self.redo {
            let _ = writeln!(s, "{}", st.text());
        }
        s
    }
}

fn holds(actual: &str, want: &dry::Want) -> bool {
    let (n, p) = dry::parse_spec(actual);
    n == want.name && dry::holds_decided(&want.decided, &dry::decided_of(&n, &p))
}

/// Power first: a source broken before the machine it drives (an observer, a torch, a lever, a redstone block, a wire).
fn power(n: &str) -> bool {
    matches!(
        n,
        "redstone_block"
            | "redstone_torch"
            | "redstone_wall_torch"
            | "lever"
            | "observer"
            | "redstone_wire"
            | "daylight_detector"
            | "target"
            | "tripwire_hook"
    ) || n.ends_with("_button")
        || n.ends_with("_pressure_plate")
}

/// Cells that depend on `w` (placed against it, on it, continuing it): they cannot stay when it is broken and placed again.
fn dependents(m: &Model, w: Cell, standing: &dyn Fn(Cell) -> bool) -> Vec<Cell> {
    let mut v = Vec::new();
    let wn = m.at(w).map(|i| m.name(i).to_string()).unwrap_or_default();
    for f in FACES {
        let q = add(w, f);
        let Some(j) = m.at(q) else { continue };
        if !standing(q) {
            continue;
        }
        let n = m.name(j);
        let on = f == [0, 1, 0] && edges::needs_under(n);
        let hangs = edges::attached_to(m, j) == Some(w);
        let rail = super::super::rails::is_rail(n) && super::super::rails::is_rail(&wn);
        let watches = n == "observer"
            && m.prop(j, "facing").is_some_and(|d| {
                let dv = match d {
                    "north" => [0, 0, -1],
                    "south" => [0, 0, 1],
                    "west" => [-1, 0, 0],
                    "east" => [1, 0, 0],
                    "up" => [0, 1, 0],
                    _ => [0, -1, 0],
                };
                add(q, dv) == w
            });
        if on || hangs || rail || watches {
            v.push(q);
        }
    }
    v
}

/// The safe break order: power sources first, then from the top down, what hangs on another cell before it.
pub fn break_order(m: &Model, set: &BTreeSet<Cell>) -> Vec<Cell> {
    let mut v: Vec<Cell> = set.iter().copied().collect();
    v.sort_by_key(|c| {
        let i = m.at(*c);
        let n = i.map(|i| m.name(i)).unwrap_or("");
        let hangs = i.is_some_and(|i| edges::attached_to(m, i).is_some());
        (!power(n), -c[1], !hangs, *c)
    });
    v
}

/// The repair of the wrong cells. `standing(c)`: the plan expects c built at this point; `after(a, b)`: the plan places a after b;
/// `actual`: the states the executor saw where they differ from the plan.
pub fn analyse(
    micro: &mut Micro,
    m: &Model,
    standing: &dyn Fn(Cell) -> bool,
    after: &dyn Fn(Cell, Cell) -> bool,
    actual: &HashMap<Cell, String>,
    stats: &Stats,
    budget: usize,
) -> Repair {
    let mut r = Repair::default();
    let state_of = |c: Cell| -> Option<String> {
        actual.get(&c).cloned().or_else(|| {
            m.at(c)
                .filter(|_| standing(c))
                .map(|i| m.place_spec[i as usize].clone())
        })
    };
    let mut wrong: Vec<Cell> = actual
        .iter()
        .filter(|(c, s)| m.at(**c).is_none_or(|i| !holds(s, &m.want[i as usize])))
        .map(|(c, _)| *c)
        .collect();
    wrong.sort();
    r.wrong = wrong.clone();
    if wrong.is_empty() {
        r.verified = true;
        return r;
    }
    // break sets, growing
    let ws: BTreeSet<Cell> = wrong.iter().copied().collect();
    let mut sets: Vec<(String, BTreeSet<Cell>)> = vec![("wrong".into(), ws.clone())];
    let mut b1 = ws.clone();
    for w in &wrong {
        b1.extend(dependents(m, *w, standing));
    }
    sets.push(("dependents".into(), b1.clone()));
    let mut b2 = b1.clone();
    loop {
        let more: Vec<Cell> = b2
            .iter()
            .flat_map(|w| dependents(m, *w, standing))
            .filter(|c| !b2.contains(c))
            .collect();
        if more.is_empty() {
            break;
        }
        b2.extend(more);
    }
    sets.push(("closure".into(), b2.clone()));
    let near1 = |later: bool| -> BTreeSet<Cell> {
        let mut s = b2.clone();
        for w in &wrong {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let q = add(*w, [dx, dy, dz]);
                        if m.at(q).is_some() && standing(q) && (!later || after(q, *w)) {
                            s.insert(q);
                        }
                    }
                }
            }
        }
        s
    };
    sets.push(("later_near".into(), near1(true)));
    sets.push(("near".into(), near1(false)));
    sets.dedup_by(|a, b| a.1 == b.1);
    let o = wrong[0];
    let rel = |c: Cell| [c[0] - o[0], c[1] - o[1], c[2] - o[2]];
    r.seen = wrong
        .iter()
        .map(|c| {
            let want = m.at(*c).map_or("minecraft:air".to_string(), |i| {
                m.want[i as usize].spec.clone()
            });
            (*c, actual.get(c).cloned().unwrap_or_default(), want)
        })
        .collect();
    for (label, set) in sets {
        // the micro world holds a slot of PITCH cells: a larger break set is not tried here (the executor redoes it from the plan)
        let span = (0..3)
            .map(|k| {
                set.iter().map(|c| c[k]).max().unwrap_or(0)
                    - set.iter().map(|c| c[k]).min().unwrap_or(0)
            })
            .max()
            .unwrap_or(0);
        if set.len() > MAX_SET || span > MAX_SPAN {
            r.tried.push((
                label,
                set.len(),
                format!("too large for the micro world (span {span})"),
            ));
            continue;
        }
        // the micro world: every standing or reported cell within NEAR of a broken one
        let mut world: BTreeSet<Cell> = BTreeSet::new();
        for b in &set {
            for dx in -NEAR..=NEAR {
                for dy in -NEAR..=NEAR {
                    for dz in -NEAR..=NEAR {
                        let q = add(*b, [dx, dy, dz]);
                        if actual.contains_key(&q) || (m.at(q).is_some() && standing(q)) {
                            world.insert(q);
                        }
                    }
                }
            }
        }
        // the support column: what each cell stands on, down to CHAIN cells; a column cut there ends on stone (the micro world must
        // not lose the cells that hold a structure up at its edge: scaffolding, sand, a rail on a floor)
        let mut caps: Vec<Cell> = Vec::new();
        let ring: Vec<Cell> = world.iter().chain(set.iter()).copied().collect();
        for c in ring {
            let mut q = c;
            for k in 0..CHAIN {
                let b = add(q, [0, -1, 0]);
                if m.at(b).is_none() || !standing(b) {
                    break;
                }
                if k + 1 == CHAIN {
                    caps.push(b);
                    break;
                }
                world.insert(b);
                q = b;
            }
        }
        caps.retain(|c| !world.contains(c) && !set.contains(c));
        caps.sort();
        caps.dedup();
        let targets: Vec<(Cell, String)> = set
            .iter()
            .filter_map(|c| m.at(*c).map(|i| (rel(*c), m.want[i as usize].spec.clone())))
            .collect();
        let mut case = Case {
            cells: Vec::new(),
            context: Vec::new(),
            free: Vec::new(),
            initial: Vec::new(),
            prefix: Vec::new(),
            ground: if o[1] <= NEAR + 1 {
                Some(-o[1] - 1)
            } else {
                None
            },
            kind: "repair".into(),
            lift: procs::LIFT,
            loose: Vec::new(),
        };
        case.add_targets(&targets);
        // the slot is PITCH high: a column that does not fit above and below the origin is cut at the neighbourhood after all
        let lo = world
            .iter()
            .chain(caps.iter())
            .map(|c| c[1])
            .min()
            .unwrap_or(o[1]);
        let hi = world
            .iter()
            .chain(set.iter())
            .map(|c| c[1])
            .max()
            .unwrap_or(o[1]);
        if case.ground.is_none() {
            let lift = procs::LIFT.max(o[1] - lo + 1);
            if hi - o[1] + lift < procs::PITCH - 3 {
                case.lift = lift;
            } else {
                caps.clear();
                world.retain(|c| c[1] > o[1] - procs::LIFT);
            }
        }
        for c in &caps {
            case.context.push((
                rel(*c),
                "minecraft:stone".into(),
                want_of("minecraft:stone"),
            ));
        }
        for c in &world {
            let Some(st) = state_of(*c) else { continue };
            if set.contains(c) {
                case.initial.push((rel(*c), st));
            } else {
                let w = m
                    .at(*c)
                    .map(|i| m.want[i as usize].clone())
                    .unwrap_or_else(|| want_of("minecraft:air"));
                case.context.push((rel(*c), st, w));
            }
        }
        let order = break_order(m, &set);
        case.prefix = order.iter().map(|c| PStep::new('X', rel(*c))).collect();
        let key = format!("repair {label} {:?}", rel(o));
        let mut log = Vec::new();
        let left = budget.saturating_sub(r.checks);
        let per = left.min(400);
        let (found, best) = procs::search_full(micro, &case, &key, stats, per.max(1), &mut log);
        r.checks += log.len();
        match found {
            Some(f) => {
                r.tried.push((label, set.len(), "ok".into()));
                r.breaks = order;
                r.redo = f
                    .steps
                    .iter()
                    .map(|s| PStep {
                        k: s.k,
                        c: add(s.c, o),
                        face: s.face,
                    })
                    .collect();
                r.verified = true;
                return r;
            }
            None => {
                // what the nearest candidate got wrong (the first cells), to see whether the world or the procedure is at fault
                let bad: Vec<String> = best
                    .map(|b| b.out.bad.into_iter().take(3).collect())
                    .unwrap_or_default();
                let why = if bad.is_empty() {
                    String::new()
                } else {
                    format!(" (nearest: {})", bad.join(" ; "))
                };
                r.tried.push((
                    label,
                    set.len(),
                    format!("no redo in {} checks{why}", log.len()),
                ))
            }
        }
        if r.checks >= budget {
            break;
        }
    }
    r
}

/// The repair of a plan file's state: standing = the plan steps done per the dump; order = queue order within an area.
pub fn analyse_plan(
    micro: &mut Micro,
    m: &Model,
    plan: &PlanFile,
    dump: &Dump,
    stats: &Stats,
    budget: usize,
) -> Repair {
    let mut pos: HashMap<Cell, (u16, u32)> = HashMap::new();
    let mut done: HashSet<Cell> = HashSet::new();
    for (a, q) in plan.areas.iter().enumerate() {
        let lim = dump.done.get(&(a as u16)).copied();
        for (i, st) in q.iter().enumerate() {
            if st.kind != 'P' {
                continue;
            }
            pos.insert(st.c, (a as u16, i as u32));
            if lim.is_none_or(|l| i as u32 <= l) {
                done.insert(st.c);
            }
        }
    }
    let standing = |c: Cell| done.contains(&c);
    let after = |a: Cell, b: Cell| match (pos.get(&a), pos.get(&b)) {
        (Some(x), Some(y)) if x.0 == y.0 => x.1 > y.1,
        _ => true,
    };
    analyse(micro, m, &standing, &after, &dump.cells, stats, budget)
}

pub fn main(args: &[String]) -> Result<(), String> {
    let plan_path = super::opt(args, "--plan").ok_or("repair: --plan")?;
    let world = super::opt(args, "--world").ok_or("repair: --world")?;
    let bp_path = super::opt(args, "--bp").ok_or("repair: --bp blueprint (the wanted states)")?;
    let plan = super::planfile::read(
        &std::fs::read_to_string(plan_path).map_err(|e| format!("{plan_path}: {e}"))?,
    )?;
    let dump = read_dump(&std::fs::read_to_string(world).map_err(|e| format!("{world}: {e}"))?)?;
    let bp = super::read_bp(bp_path)?;
    let m = Model::new(&bp);
    let d = std::rc::Rc::new(forgeaip_sim::data::Data::from_file(&super::data_path(
        args,
    ))?);
    let mut micro = Micro::new(d);
    micro.temp_block = format!("minecraft:{}", plan.temp_block);
    let r = analyse_plan(
        &mut micro,
        &m,
        &plan,
        &dump,
        &Stats::default(),
        super::num(args, "--budget", 4000),
    );
    print!("{}", r.text());
    println!(
        "MICRO checks={} per_sec={:.0}",
        micro.checks,
        micro.per_sec()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::procs::is_place;
    use super::*;
    use crate::build::sequence::edges::tests::bp;

    type C<'a> = ([i32; 3], &'a str, &'a [(&'a str, &'a str)]);

    fn run(cells: &[C], actual: &[([i32; 3], &str)]) -> Repair {
        let m = Model::new(&bp(cells));
        let order: Vec<Cell> = m.cells.clone();
        let pos = |c: Cell| order.iter().position(|x| *x == c);
        let act: HashMap<Cell, String> = actual
            .iter()
            .map(|(c, s)| (*c, format!("minecraft:{s}")))
            .collect();
        let mut micro = Micro::new(procs::tests::data());
        let r = analyse(
            &mut micro,
            &m,
            &|c| m.at(c).is_some(),
            &|a, b| pos(a) > pos(b),
            &act,
            &Stats::default(),
            3000,
        );
        eprintln!(
            "{}MICRO checks={} per_sec={:.0}",
            r.text(),
            micro.checks,
            micro.per_sec()
        );
        r
    }

    #[test]
    fn order_repair_a_rail_that_took_the_wrong_shape() {
        // an L corner that came out straight (its south leg was placed before the east one bent it): break the corner, place it again
        let r = run(
            &[
                ([2, 0, 2], "rail", &[("shape", "south_east")]),
                ([3, 0, 2], "rail", &[("shape", "east_west")]),
                ([2, 0, 3], "rail", &[("shape", "north_south")]),
                ([4, 0, 2], "rail", &[("shape", "east_west")]),
            ],
            &[([2, 0, 2], "rail[shape=north_south]")],
        );
        assert!(r.verified, "{}", r.text());
        assert!(r.breaks.contains(&[2, 0, 2]));
        assert!(r.redo.iter().any(|s| s.c == [2, 0, 2] && is_place(s.k)));
    }

    #[test]
    fn order_repair_a_wrong_orientation_under_two_later_blocks() {
        // a log with the wrong axis under sand under a rail: breaking the log alone drops the sand and pops the rail; the repair breaks
        // the rail, the sand, the log (top down) and builds them again
        let r = run(
            &[
                ([2, 0, 2], "oak_log", &[("axis", "x")]),
                ([2, 1, 2], "sand", &[]),
                ([2, 2, 2], "rail", &[("shape", "north_south")]),
            ],
            &[([2, 0, 2], "oak_log[axis=z]")],
        );
        assert!(r.verified, "{}", r.text());
        assert_eq!(
            r.breaks,
            vec![[2, 2, 2], [2, 1, 2], [2, 0, 2]],
            "{}",
            r.text()
        );
        let at = |c: Cell| {
            r.redo
                .iter()
                .position(|s| s.c == c && is_place(s.k))
                .expect("redone")
        };
        assert!(at([2, 0, 2]) < at([2, 1, 2]) && at([2, 1, 2]) < at([2, 2, 2]));
        assert!(
            r.tried[0].2.contains("no redo"),
            "the log alone fails: {}",
            r.text()
        );
    }

    #[test]
    fn order_repair_a_tall_support_column_is_followed_down() {
        // the top of a 10-high sand column is missing: the micro world holds the two cells under it, and those would fall at its cut
        // edge unless the column below them is followed (CHAIN cells, then stone)
        let mut cells: Vec<C> = vec![([2, 0, 2], "stone", &[])];
        for y in 1..=10 {
            cells.push(([2, y, 2], "sand", &[]));
        }
        let r = run(&cells, &[([2, 10, 2], "air")]);
        assert!(r.verified, "{}", r.text());
        assert!(r.redo.iter().any(|s| s.c == [2, 10, 2] && is_place(s.k)));
    }

    #[test]
    fn order_repair_a_missing_cell_is_placed_again() {
        // a rail that popped (the executor sees air): nothing to break, place it again
        let r = run(
            &[
                ([2, 0, 2], "stone", &[]),
                ([2, 1, 2], "rail", &[("shape", "north_south")]),
            ],
            &[([2, 1, 2], "air")],
        );
        assert!(r.verified, "{}", r.text());
        assert!(
            r.redo.iter().any(|s| s.c == [2, 1, 2] && is_place(s.k)),
            "{}",
            r.text()
        );
    }

    #[test]
    fn order_repair_dump_reads() {
        let d =
            read_dump("AIPWORLD 1\ndone 0 12\ncell 1 2 3 minecraft:rail[shape=north_south]\nend\n")
                .expect("reads");
        assert_eq!(d.done[&0], 12);
        assert_eq!(d.cells[&[1, 2, 3]], "minecraft:rail[shape=north_south]");
    }
}
