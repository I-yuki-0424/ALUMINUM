//! Chests the crew cannot use, on the in-process simulator (TASK-20261216-101, t11; docs/proposed/sim-real/unit-101-chests.md): one bot, a
//! bedrock floor in the air over the cached CI world, a good chest (stone) and a second place for a chest (a gold block) that is, by case:
//! (a) behind a wall two high with a way round: reachable; (b) on a ledge three high and five wide: not reachable on foot (nothing to
//! pillar with); (c) under a solid block: reached, does not open; (d) walled in on every side with a roof over it: not reachable (it must not
//! be opened through the wall either); (e) two double chests side by side with one aisle cell, as the harness sets them: both reachable.
//! Whether a chest can be walked to is judged by a flood fill written here (steps, jumps of one, falls of three) over the cells the test
//! set, never by the search. The obstacles are bedrock and the pack is empty, so the search has only the same moves. The bot's first read
//! must agree with the flood; a chest left out must be named, with its reason, in the log and in the job's detail.
//! Skipped without AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE.

use aipbot::bot::{Bot, Kit, Link, Options};
use aipbot::build::drive::run::{drive, DriveOpts};
use aipbot::build::supply::Site;
use aipbot::build::target::Target;
use aipbot::client::Shared;
use aipbot::data::Registry;
use aipbot::host::sched::Brain;
use aipbot::host::service::construct::{build_detail, crew_of};
use aipbot::host::sim::{Lockstep, WorldOpts};
use aipbot::proto::json::Json;
use aipbot::skills::exec::Task;
use aipbot::work::jobs::blueprint::{from_cells, Cell};
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};

type C3 = (i32, i32, i32);

fn env() -> Option<(String, [f64; 3], String)> {
    let w = forgeaip_sim::paths::fixture("AIPBOT_SIM_WORLD", "sim/worlds/1082013240725284109");
    let c = std::env::var("AIPBOT_SIM_CAPTURE").unwrap_or_else(|_| "builtin".into());
    let meta = std::fs::read_to_string(format!("{w}/meta.json")).ok()?;
    let m = Json::parse(&meta).ok()?;
    let s = m.get("spawn");
    let spawn = [s.at(0).num()?, s.at(1).num()?, s.at(2).num()?];
    if !(c == "builtin" || std::path::Path::new(&c).exists()) {
        return None;
    }
    Some((format!("{w}/region"), spawn, c))
}

/// Can the chest be used on foot from `start`? `solid`: every full block and chest of the arena. A cell to open it from: within two cells
/// across and one up or down, and the line from the eyes to the chest's middle or lid passes no solid block (other chests do not count).
fn walks_to(solid: &HashSet<C3>, chests: &[C3], start: C3, chest: C3) -> bool {
    let free = |c: C3| !solid.contains(&c);
    let fits = |c: C3| free(c) && free((c.0, c.1 + 1, c.2));
    let sees = |c: C3| {
        [0.45, 0.85].iter().any(|h| {
            let a = [
                f64::from(c.0) + 0.5,
                f64::from(c.1) + 1.62,
                f64::from(c.2) + 0.5,
            ];
            let b = [
                f64::from(chest.0) + 0.5,
                f64::from(chest.1) + h,
                f64::from(chest.2) + 0.5,
            ];
            (0..=400).all(|i| {
                let t = f64::from(i) / 400.0;
                let p = [0, 1, 2].map(|k| (a[k] + (b[k] - a[k]) * t).floor() as i32);
                let q = (p[0], p[1], p[2]);
                free(q) || chests.contains(&q)
            })
        })
    };
    let mut seen = HashSet::from([start]);
    let mut q = VecDeque::from([start]);
    while let Some(c) = q.pop_front() {
        if (c.0 - chest.0).abs() <= 2
            && (c.2 - chest.2).abs() <= 2
            && (c.1 - chest.1).abs() <= 1
            && (c.0, c.2) != (chest.0, chest.2)
            && sees(c)
        {
            return true;
        }
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = (c.0 + dx, c.1, c.2 + dz);
            let next = if fits(n) {
                // level, or down to the floor at most three below
                (0..=3)
                    .map(|d| (n.0, n.1 - d, n.2))
                    .find(|m| !free((m.0, m.1 - 1, m.2)))
            } else {
                let up = (n.0, n.1 + 1, n.2);
                (fits(up) && free((c.0, c.1 + 2, c.2))).then_some(up)
            };
            if let Some(m) = next {
                if seen.insert(m) {
                    q.push_back(m);
                }
            }
        }
    }
    false
}

type Ended = Arc<Mutex<Option<String>>>;
type Go = Arc<Mutex<Option<(Arc<aipbot::build::drive::Crew>, String, Vec<Site>)>>>;

struct DriveBrain {
    go: Go,
    task: Option<Task<()>>,
    seen: u64,
    ended: Ended,
}
impl Brain for DriveBrain {
    fn tick(&mut self, bot: &mut Bot, _at: aipbot::bot::At, _ticked: bool) -> bool {
        if bot.stats.stepped > self.seen {
            self.seen = bot.stats.stepped;
            if let Some(t) = self.task.as_mut() {
                t.physics_tick(bot);
            }
        }
        false
    }
    fn after(&mut self, bot: &mut Bot, _at: aipbot::bot::At, _ticked: bool) {
        if self.task.is_none() {
            let go = self.go.lock().unwrap().take();
            if let Some((crew, name, supply_sites)) = go {
                let ended = self.ended.clone();
                self.task = Some(Task::new(bot, move |io| {
                    Box::pin(async move {
                        let rules = Arc::new(aipbot::skills::options::Rules::default());
                        let o = DriveOpts {
                            supply_sites,
                            ..DriveOpts::default()
                        };
                        let r = drive(crew, &name, io, rules, o).await;
                        *ended.lock().unwrap() = Some(r);
                    })
                }));
            }
        }
        if let Some(t) = self.task.as_mut() {
            t.run_turns(bot, 64);
        }
    }
}

/// A case, in cells relative to the arena's corner (the floor's top is y 0).
#[derive(Default)]
struct Case {
    addr: &'static str,
    /// boxes of bedrock (both corners included)
    walls: Vec<(C3, C3)>,
    /// left halves; `double`: the right half beside it
    chests: Vec<C3>,
    double: bool,
    /// when the first chest left out is said, this box is cleared
    clear: Option<(C3, C3)>,
}
struct Out {
    /// by chest of the case: the flood's word, read at the first read
    agree: Vec<(bool, bool)>,
    log: Vec<String>,
    at: Vec<C3>,
    detail: Json,
    gold: bool,
    ended: Option<String>,
}
const GOOD: C3 = (2, 0, 3);
const START: C3 = (2, 0, 6);

fn run(c: &Case) -> Option<Out> {
    let Some((region, spawn, cap)) = env() else {
        eprintln!("build_chests_sim: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE: skipped");
        return None;
    };
    let a: Vec<String> = [
        "--regions",
        &region,
        "--spawn",
        &format!("{},{},{}", spawn[0], spawn[1], spawn[2]),
        "--capture",
        &cap,
        "--addr",
        c.addr,
    ]
    .map(String::from)
    .to_vec();
    let (wo, _) = WorldOpts::parse(&a).expect("world options");
    let reg = Arc::new(Registry::try_vanilla().expect("registry"));
    let kit = Arc::new(Kit::new(reg.clone()).expect("kit"));
    let shared = Arc::new(Shared::with_vanilla(reg.clone()));
    let front = wo.open(reg).expect("sim world");
    let mut ls = Lockstep::new(front);
    let name = "Ch0";
    let bot = Bot::connect(
        shared,
        kit,
        1,
        Link::offline(&wo.addr, name),
        Options::default(),
        ls.clocks.real(),
    )
    .expect("connect");
    let o = (
        spawn[0].floor() as i32 - 10,
        spawn[1].floor() as i32 + 25,
        spawn[2].floor() as i32 - 10,
    );
    let w = |c: C3| (o.0 + c.0, o.1 + c.1, o.2 + c.2);
    // the blueprint: a row of stone and a gold block, beside the start
    let mut cells: Vec<Cell> = (0..12).map(|x| (x, "stone")).map(cell).collect();
    cells.push(cell((12, "gold_block")));
    let bp = from_cells(&cells).expect("blueprint");
    let site = w((2, 0, 18));
    let t = Target::new(&bp, [site.0, site.1, site.2]).expect("target");
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let l2 = log.clone();
    let clocks = ls.clocks;
    let crew = crew_of(
        t,
        Arc::new(move || clocks.wall()),
        Arc::new(move |m: &str| l2.lock().unwrap().push(m.to_string())),
        Vec::new(),
    );
    let ended: Ended = Arc::default();
    let go: Go = Arc::default();
    ls.add(
        bot,
        Box::new(DriveBrain {
            go: go.clone(),
            task: None,
            seen: 0,
            ended: ended.clone(),
        }),
    );
    let mut settle = 0;
    while ls.front.players() < 1 && settle < 400 {
        ls.step();
        settle += 1;
    }
    assert_eq!(ls.front.players(), 1, "the bot joined");
    let fill = |a: C3, b: C3, what: &str| {
        let (a, b) = (w(a), w(b));
        format!(
            "fill {} {} {} {} {} {} minecraft:{what}",
            a.0, a.1, a.2, b.0, b.1, b.2
        )
    };
    // the arena and the test's own list of what is solid in it
    let mut solid = HashSet::new();
    let mut add = |a: C3, b: C3| {
        for x in a.0..=b.0 {
            for y in a.1..=b.1 {
                for z in a.2..=b.2 {
                    solid.insert((x, y, z));
                }
            }
        }
    };
    let floor = ((0, -1, 0), (23, -1, 23));
    let mut cmds = vec![
        fill((-3, -3, -3), (26, 8, 26), "air"),
        fill(floor.0, floor.1, "bedrock"),
    ];
    add(floor.0, floor.1);
    for (a, b) in &c.walls {
        cmds.push(fill(*a, *b, "bedrock"));
        add(*a, *b);
    }
    let mut halves = vec![GOOD];
    let g = w(GOOD);
    cmds.push(format!(
        "setblock {} {} {} minecraft:chest[facing=north]",
        g.0, g.1, g.2
    ));
    cmds.push(format!(
        "item replace block {} {} {} container.0 with minecraft:stone 64",
        g.0, g.1, g.2
    ));
    for k in &c.chests {
        let p = w(*k);
        if c.double {
            for (d, side) in [(0, "left"), (1, "right")] {
                cmds.push(format!(
                    "setblock {} {} {} minecraft:chest[facing=north,type={side}]",
                    p.0 + d,
                    p.1,
                    p.2
                ));
                halves.push((k.0 + d, k.1, k.2));
            }
        } else {
            // (air first: a case may put the chest inside its wall's box)
            cmds.push(format!(
                "setblock {} {} {} minecraft:chest[facing=north] replace",
                p.0, p.1, p.2
            ));
            halves.push(*k);
        }
        cmds.push(format!(
            "item replace block {} {} {} container.0 with minecraft:gold_block 4",
            p.0, p.1, p.2
        ));
    }
    solid.extend(halves.iter().copied());
    let s = w(START);
    cmds.push(format!("gamemode survival {name}"));
    cmds.push(format!(
        "tp {name} {} {} {}",
        f64::from(s.0) + 0.5,
        s.1,
        f64::from(s.2) + 0.5
    ));
    for c in cmds {
        let a = ls.front.rcon(&c);
        eprintln!("rcon {c}: {a}");
    }
    for _ in 0..80 {
        ls.step();
    }
    let all: Vec<C3> = std::iter::once(GOOD)
        .chain(c.chests.iter().copied())
        .collect();
    let sites = all
        .iter()
        .map(|k| {
            let p = w(*k);
            Site {
                x: p.0,
                y: p.1,
                z: p.2,
                holds_all: None,
                holds_at: 0.0,
            }
        })
        .collect();
    *go.lock().unwrap() = Some((crew.clone(), name.to_string(), sites));
    let mut t = 0;
    let mut first: Option<usize> = None;
    while ended.lock().unwrap().is_none() && t < 12000 {
        ls.step();
        t += 1;
        if first.is_none() {
            let n = {
                let l = log.lock().unwrap();
                l.iter()
                    .any(|l| l.contains("supply read by"))
                    .then_some(l.len())
            };
            if n.is_some() {
                first = n;
                if let Some((a, b)) = &c.clear {
                    eprintln!("clear: {}", ls.front.rcon(&fill(*a, *b, "air")));
                }
            }
        }
    }
    let log = log.lock().unwrap().clone();
    for l in &log {
        eprintln!("log: {l}");
    }
    let end = ended.lock().unwrap().clone();
    eprintln!("ended {end:?} after {t} ticks");
    let agree = all
        .iter()
        .map(|k| {
            let p = w(*k);
            let say = format!("supply: {} {} {} read", p.0, p.1, p.2);
            (
                walks_to(&solid, &halves, START, *k),
                log[..first.unwrap_or(log.len())].contains(&say),
            )
        })
        .collect();
    let gold = ls
        .front
        .rcon(&format!(
            "execute if block {} {} {} minecraft:gold_block",
            site.0 + 12,
            site.1,
            site.2
        ))
        .contains("passed");
    let detail = build_detail(&crew, &Default::default());
    eprintln!("chests {}", detail.get("chests"));
    eprintln!("result {}", detail.get("result"));
    Some(Out {
        agree,
        log,
        at: all.iter().map(|k| w(*k)).collect(),
        detail,
        gold,
        ended: end,
    })
}
fn cell((x, b): (i32, &str)) -> Cell {
    Cell {
        x,
        y: 0,
        z: 0,
        block: b.into(),
        props: Vec::new(),
    }
}

/// The chest left out is named: one log line with its cell and why, its entry in the job's detail, its item as unreachable stock.
fn named(o: &Out, i: usize, state: &str) {
    let p = o.at[i];
    let at = format!("{},{},{}", p.0, p.1, p.2);
    let said: Vec<&String> = o
        .log
        .iter()
        .filter(|l| l.contains(&at) && l.contains(state))
        .collect();
    assert_eq!(said.len(), 1, "one line names the chest {at}: {said:?}");
    let list = o.detail.get("chests").items();
    assert_eq!(list.len(), o.at.len(), "every chest is in the job's list");
    assert_eq!(list[0].get("state").str(), Some("read"));
    assert_eq!(list[i].get("state").str(), Some(state));
    assert!(list[i].get("why").str().is_some_and(|w| !w.is_empty()));
    let parked = o.detail.get("result").get("parked").to_string();
    assert!(
        parked.contains("unreachable stock: gold_block"),
        "not out of stock: {parked}"
    );
    assert_eq!(o.ended.as_deref(), Some("finished"));
}

#[test]
fn chests_behind_a_wall_with_a_way_round() {
    let Some(o) = run(&Case {
        addr: "chests-a:25565",
        walls: vec![((9, 0, 0), (9, 1, 14))],
        chests: vec![(10, 0, 5)],
        ..Case::default()
    }) else {
        return;
    };
    assert_eq!(o.agree, [(true, true), (true, true)]);
    assert!(o.gold, "the gold block is placed");
}
#[test]
fn chests_on_a_ledge_three_high() {
    let Some(o) = run(&Case {
        addr: "chests-b:25565",
        walls: vec![((10, 0, 3), (14, 2, 7))],
        chests: vec![(12, 3, 5)],
        ..Case::default()
    }) else {
        return;
    };
    assert_eq!(o.agree, [(true, true), (false, false)]);
    named(&o, 1, "unreachable");
}
#[test]
fn chests_under_a_block() {
    let Some(o) = run(&Case {
        addr: "chests-c:25565",
        walls: vec![((12, 1, 5), (12, 1, 5))],
        chests: vec![(12, 0, 5)],
        ..Case::default()
    }) else {
        return;
    };
    // (walked to, not opened: not the way's fault)
    assert_eq!(o.agree, [(true, true), (true, false)]);
    named(&o, 1, "blocked");
}
#[test]
fn chests_walled_in() {
    let Some(o) = run(&Case {
        addr: "chests-d:25565",
        walls: walled(),
        chests: vec![(12, 0, 5)],
        ..Case::default()
    }) else {
        return;
    };
    assert_eq!(o.agree, [(true, true), (false, false)]);
    named(&o, 1, "unreachable");
}
/// Four walls two high round 12,0,5 and a roof two cells over the chest (it could open).
fn walled() -> Vec<(C3, C3)> {
    vec![
        ((11, 0, 4), (13, 1, 4)),
        ((11, 0, 6), (13, 1, 6)),
        ((11, 0, 5), (11, 1, 5)),
        ((13, 0, 5), (13, 1, 5)),
        ((11, 2, 4), (13, 2, 6)),
    ]
}
#[test]
fn chests_double_side_by_side() {
    let Some(o) = run(&Case {
        addr: "chests-e:25565",
        chests: vec![(10, 0, 5), (13, 0, 5)],
        double: true,
        ..Case::default()
    }) else {
        return;
    };
    assert_eq!(o.agree, [(true, true); 3]);
    assert!(o.gold);
}
/// The wall goes away while the crew builds: the chest is tried again, read, and its item placed.
#[test]
fn chests_are_tried_again_when_the_site_changes() {
    let Some(o) = run(&Case {
        addr: "chests-f:25565",
        walls: walled(),
        chests: vec![(12, 0, 5)],
        clear: Some(((13, 0, 4), (13, 1, 6))),
        ..Case::default()
    }) else {
        return;
    };
    assert_eq!(o.agree, [(true, true), (false, false)]);
    assert_eq!(
        o.detail.get("chests").at(1).get("state").str(),
        Some("read")
    );
    assert!(o.gold, "the gold block is placed after all");
}
