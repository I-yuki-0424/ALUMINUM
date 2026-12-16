//! The sweep builder inside a build job (build::sweep::drive, TASK-20261215-100, docs/proposed/build-order/unit-sweep.md) on the in-process
//! simulator: two survival bots build a small hall from a chest (floor, two walls, a row of machines, a strip of temporary blocks: four
//! strokes from an AIPSWEEP file) and ten cells outside the strokes, five of them on the lane of the walls. The job is cancelled when at
//! least one stroke is finished and another is not, its saved progress goes through JSON text, a new crew takes it over, and the ordinary builder does the rest. Every cell
//! is read back from the server. Prints `SWEEP-DRIVE cells= right= rest= state=`. Skipped without the cached CI world.

use aipbot::bot::{At, Bot, Kit, Link, Options};
use aipbot::build::drive::run::{drive, DriveOpts};
use aipbot::build::drive::Crew;
use aipbot::build::state::decided_props;
use aipbot::build::supply::Site;
use aipbot::build::sweep::{drive as sweep, text};
use aipbot::build::target::Target;
use aipbot::client::Shared;
use aipbot::data::Registry;
use aipbot::host::sched::Brain;
use aipbot::host::service::construct::crew_of;
use aipbot::host::sim::{Lockstep, WorldOpts};
use aipbot::proto::json::Json;
use aipbot::skills::exec::Task;
use aipbot::skills::options::Rules;
use aipbot::skills::runner::Cancel;
use aipbot::work::jobs::blueprint::{from_cells, Cell};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const LEN: i32 = 40;
const SIZE: [i32; 3] = [LEN, 6, 7];
const NAMES: [&str; 2] = ["Sd0", "Sd1"];

fn env() -> Option<(String, [f64; 3], String)> {
    let w = forgeaip_sim::paths::fixture("AIPBOT_SIM_WORLD", "sim/worlds/1082013240725284109");
    let c = std::env::var("AIPBOT_SIM_CAPTURE").unwrap_or_else(|_| "builtin".into());
    let meta = std::fs::read_to_string(format!("{w}/meta.json")).ok()?;
    let m = Json::parse(&meta).ok()?;
    let s = m.get("spawn");
    let spawn = [s.at(0).num()?, s.at(1).num()?, s.at(2).num()?];
    (c == "builtin" || std::path::Path::new(&c).exists()).then(|| (format!("{w}/region"), spawn, c))
}

fn plan_text() -> String {
    let end = LEN - 1;
    let mut o = format!(
        "AIPSWEEP 1\nsize {} {} {}\nbots 2\ntemp dirt\n",
        SIZE[0], SIZE[1], SIZE[2]
    );
    o += &format!("stroke 1 0 0 X 1 0 {end} 1 3 1 1 own 1 1 7 0\nitems stone\nstate stone -\n");
    for c in [3, 2, 4, 1, 5, 0, 6] {
        o += &format!("click 0 4 0 {c} 0 0 1 0.5 1 0.5 -90 40 0 -1,0,0\n");
    }
    o += &format!(
        "stroke 2 0 1 X 1 0 {end} 1 2 1 1 built 2 2 8 1\nitems stone oak_planks\n\
state stone -\nstate oak_planks -\nafter 1 8\n"
    );
    for y in 1..5 {
        for (item, c, z) in [(0, 0, 1), (1, 6, 0)] {
            o += &format!("click 0 2 {y} {c} {item} {item} 1 0.5 0 {z} 0 20 0 0,-1,0\n");
        }
    }
    o += &format!(
        "stroke 3 0 2 X -1 {end} 0 1 4 1 4 built 7 7 16 1\n\
items dropper sticky_piston observer bricks cobblestone oak_planks stone\n\
state dropper facing=north;triggered=false\nstate sticky_piston extended=false;facing=up\n\
state observer facing=north;powered=false\nstate bricks -\nstate cobblestone -\nstate oak_planks -\nstate stone -\n\
after 1 -\n"
    );
    for phase in 0..4 {
        let k = 3 + phase;
        o += &format!("click {phase} 2 1 5 0 0 1 0.5 0 0 0 0 1 0,-1,0\n");
        o += &format!("click {phase} 2 2 5 1 1 1 0.5 0 0 0 90 1 0,-1,0\n");
        o += &format!("click {phase} 2 1 1 2 2 1 0.5 0 1 180 0 1 0,-1,0\n");
        o += &format!("click {phase} 2 2 1 {k} {k} 1 0.5 0 1 180 20 0 0,-1,0\n");
    }
    // a strip of temporary blocks on the floor, where the blueprint has nothing
    o += "stroke 4 0 3 X -1 35 28 1 4 1 1 built 1 1 1 1\nitems dirt\nstate dirt -\nafter 3 -\n\
click 0 2 1 3 0 0 1 0.5 0 1 180 40 0 0,-1,0\n";
    for x in 28..36 {
        o += &format!("temp-cell {x} 1 3\n");
    }
    o + "end\n"
}

type Blocks = BTreeMap<[i32; 3], (String, Vec<(String, String)>)>;
/// The blueprint: the strokes' cells without the temporary ones, and ten cells of glass outside them.
fn blueprint() -> Blocks {
    let p = text::read(&plan_text()).expect("plan");
    let mut m = BTreeMap::new();
    for s in &p.strokes {
        for x in s.from.min(s.to)..=s.from.max(s.to) {
            for k in &s.clicks {
                let c = [x, k.y, k.c];
                if x % i32::from(s.period) == i32::from(k.phase) && !p.temps.contains(&c) {
                    let st = &s.states[usize::from(k.state)];
                    let props = st.props.iter().map(|(a, b)| (a.to_string(), b.to_string()));
                    assert!(m.insert(c, (st.name.clone(), props.collect())).is_none());
                }
            }
        }
    }
    for x in 10..15 {
        // on the lane of the walls, and on top of a wall
        for c in [[x, 1, 2], [x, 5, 0]] {
            assert!(m.insert(c, ("glass".into(), Vec::new())).is_none());
        }
    }
    m
}

struct Go {
    crew: Arc<Crew>,
    site: [i32; 3],
    cancel: Cancel,
}
type Slot<T> = Arc<Mutex<Option<T>>>;
struct DriveBrain {
    name: String,
    go: Slot<Go>,
    ended: Slot<String>,
    task: Option<Task<()>>,
    seen: u64,
}
impl Brain for DriveBrain {
    fn tick(&mut self, bot: &mut Bot, _at: At, _ticked: bool) -> bool {
        if bot.stats.stepped > self.seen {
            self.seen = bot.stats.stepped;
            if let Some(t) = self.task.as_mut() {
                t.physics_tick(bot);
            }
        }
        false
    }
    fn after(&mut self, bot: &mut Bot, _at: At, _ticked: bool) {
        if let Some(go) = self.go.lock().unwrap().take() {
            let (name, ended) = (self.name.clone(), self.ended.clone());
            self.task = Some(Task::new(bot, move |io| {
                Box::pin(async move {
                    let [x, y, z] = go.site;
                    let site = Site {
                        x,
                        y,
                        z,
                        holds_all: None,
                        holds_at: 0.0,
                    };
                    let o = DriveOpts {
                        cancel: go.cancel,
                        supply_sites: vec![site],
                        pit_work: None,
                    };
                    let r = drive(go.crew, &name, io, Arc::new(Rules::default()), o).await;
                    *ended.lock().unwrap() = Some(r);
                })
            }));
        }
        if let Some(t) = self.task.as_mut() {
            t.run_turns(bot, 64);
        }
    }
}

#[test]
fn sweep_drive_cancelled_and_started_again_builds_everything() {
    let Some((region, spawn, cap)) = env() else {
        eprintln!("sweep_drive_sim: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE: skipped");
        return;
    };
    let spawn_s = format!("{},{},{}", spawn[0], spawn[1], spawn[2]);
    let a: Vec<String> = [
        "--regions",
        &region,
        "--spawn",
        &spawn_s,
        "--capture",
        &cap,
        "--addr",
        "sweep-drive-sim:25565",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (wo, _) = WorldOpts::parse(&a).expect("world options");
    let reg = Arc::new(Registry::try_vanilla().expect("registry"));
    let kit = Arc::new(Kit::new(reg.clone()).expect("kit"));
    let shared = Arc::new(Shared::with_vanilla(reg.clone()));
    let mut ls = Lockstep::new(wo.open(reg).expect("sim world"));
    let clocks = ls.clocks;
    let mut go: Vec<Slot<Go>> = Vec::new();
    let mut ended: Vec<Slot<String>> = Vec::new();
    for (i, n) in NAMES.iter().enumerate() {
        let bot = Bot::connect(
            shared.clone(),
            kit.clone(),
            i as u32 + 1,
            Link::offline(&wo.addr, n),
            Options::default(),
            clocks.real(),
        )
        .expect("connect");
        go.push(Arc::default());
        ended.push(Arc::default());
        let b = DriveBrain {
            name: n.to_string(),
            go: go[i].clone(),
            ended: ended[i].clone(),
            task: None,
            seen: 0,
        };
        ls.add(bot, Box::new(b));
    }
    for _ in 0..400 {
        if ls.front.players() == NAMES.len() {
            break;
        }
        ls.step();
    }
    assert_eq!(ls.front.players(), NAMES.len(), "the bots joined");
    // a stone plate in the air, the box on it, in front of the first floor cells a row of stone to start from, a double chest beside
    let (x, y, z) = (
        spawn[0].floor() as i32 - 20,
        spawn[1].floor() as i32 + 25,
        spawn[2].floor() as i32 - 4,
    );
    let off = [x, y, z];
    let site = [x - 5, y, z + 9];
    let want = blueprint();
    let mut cmds = vec!["difficulty peaceful".to_string()];
    for dy in [0, 4, 8] {
        cmds.push(format!(
            "fill {} {} {} {} {} {} minecraft:air",
            x - 8,
            y + dy,
            z - 6,
            x + LEN + 6,
            y + dy + 3,
            z + 14
        ));
    }
    cmds.push(format!(
        "fill {} {} {} {} {} {} minecraft:stone",
        x - 8,
        y - 1,
        z - 6,
        x + LEN + 6,
        y - 1,
        z + 14
    ));
    cmds.push(format!(
        "fill {} {y} {z} {} {y} {} minecraft:stone",
        x - 3,
        x - 1,
        z + 6
    ));
    let [sx, sy, sz] = site;
    cmds.push(format!(
        "setblock {sx} {sy} {sz} minecraft:chest[facing=south,type=left]"
    ));
    cmds.push(format!(
        "setblock {} {sy} {sz} minecraft:chest[facing=south,type=right]",
        sx + 1
    ));
    let mut need: BTreeMap<String, u32> = BTreeMap::new();
    for (b, _) in want.values() {
        *need.entry(b.clone()).or_default() += 1;
    }
    // a stack over of everything: the job is started twice
    let mut stacks: Vec<(String, u32)> = Vec::new();
    for (k, n) in &need {
        for _ in 0..(n + 64).div_ceil(64) {
            stacks.push((k.clone(), 64));
        }
    }
    for (k, n, m) in [
        ("dirt", 64, 4),
        ("bread", 64, 1),
        ("iron_pickaxe", 1, 4),
        ("iron_shovel", 1, 2),
        ("iron_axe", 1, 2),
    ] {
        stacks.extend((0..m).map(|_| (k.to_string(), n)));
    }
    assert!(stacks.len() <= 54);
    for (i, (k, n)) in stacks.iter().enumerate() {
        // (the half `left` holds the first 27 slots or the last: the bots read both)
        cmds.push(format!(
            "item replace block {} {sy} {sz} container.{} with minecraft:{k} {n}",
            sx + (i / 27) as i32,
            i % 27
        ));
    }
    for (i, n) in NAMES.iter().enumerate() {
        cmds.push(format!("gamemode survival {n}"));
        cmds.push(format!(
            "tp {n} {}.5 {y} {}.5",
            x - 5 + 2 * i as i32,
            z + 11
        ));
    }
    for c in cmds {
        let a = ls.front.rcon(&c);
        eprintln!("rcon {c}: {a}");
    }
    for _ in 0..80 {
        ls.step();
    }

    let cells: Vec<Cell> = want
        .iter()
        .map(|(c, (b, p))| Cell {
            x: c[0],
            y: c[1],
            z: c[2],
            block: b.clone(),
            props: p.clone(),
        })
        .collect();
    let bp = from_cells(&cells).expect("blueprint");
    assert_eq!(bp.size, SIZE);
    let file = std::env::temp_dir().join(format!("sweep-drive-{}.txt", std::process::id()));
    std::fs::write(&file, plan_text()).expect("plan file");
    let mut saved: Option<String> = None;
    let mut state = "none".to_string();
    let mut rest = 0;
    let resumed = Arc::new(Mutex::new(false));
    for part in 0..2 {
        let seen = resumed.clone();
        let part_s = format!("[{part}]");
        let crew = crew_of(
            Target::new(&bp, off).expect("target"),
            Arc::new(move || clocks.wall()),
            Arc::new(move |m: &str| {
                if m.contains("goes on after a restart: 1 of 4 strokes finished, ") {
                    *seen.lock().unwrap() = true;
                }
                eprintln!("log {part_s} {:.0} {m}", clocks.wall() / 1000.0 % 100_000.0)
            }),
            vec!["dirt".into()],
        );
        if let Some(s) = &saved {
            sweep::restore(&crew, &Json::parse(s).expect("saved"));
        }
        let sw = sweep::prepare(&crew, NAMES.len(), None, Some(file.clone()), false);
        let cancel = Cancel::default();
        for (g, e) in go.iter().zip(&ended) {
            *e.lock().unwrap() = None;
            *g.lock().unwrap() = Some(Go {
                crew: crew.clone(),
                site,
                cancel: cancel.clone(),
            });
        }
        let total = 4;
        let finished = || {
            sw.saved().map_or((0, 0), |s| {
                (s.get("done").items().len(), s.get("at").items().len())
            })
        };
        let first = finished().0;
        let mut t = 0;
        while ended.iter().any(|e| e.lock().unwrap().is_none()) && t < 24_000 {
            ls.step();
            t += 1;
            let (done, begun) = finished();
            if part == 0 && !cancel.is_set() && done >= 1 && begun >= 1 {
                assert!(done < total, "cancelled in the middle");
                eprintln!("cancelled after {t} ticks with {done} strokes finished");
                cancel.cancel();
            }
        }
        let ends: Vec<String> = ended
            .iter()
            .map(|e| {
                e.lock()
                    .unwrap()
                    .clone()
                    .unwrap_or_else(|| "running".into())
            })
            .collect();
        let job = crew.job();
        let stats: Vec<String> = job.stats.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let time: Vec<String> = job
            .time
            .iter()
            .map(|(k, v)| format!("{k}={v:.0}"))
            .collect();
        eprintln!(
            "part {part}: {ends:?} after {t} ticks; from {first} strokes; {}; {}",
            stats.join(" "),
            time.join(" ")
        );
        rest = job.stat("restCells") as usize;
        drop(job);
        if part == 0 {
            assert!(
                cancel.is_set(),
                "the job was cancelled in the middle: {ends:?}"
            );
            assert!(ends.iter().all(|e| e == "cancelled"), "{ends:?}");
            saved = sw.saved().map(|s| s.to_string());
            eprintln!("saved {saved:?}");
        } else {
            state = if ends.iter().all(|e| e == "finished") {
                "finished".into()
            } else {
                ends.join("+")
            };
        }
    }
    std::fs::remove_file(&file).ok();
    let (mut right, mut shown) = (0, 0);
    for (c, (b, p)) in &want {
        let p: Vec<String> = decided_props(b, p)
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let q = format!(
            "execute if block {} {} {} minecraft:{}[{}]",
            x + c[0],
            y + c[1],
            z + c[2],
            b.trim_start_matches("minecraft:"),
            p.join(",")
        );
        let a = ls.front.rcon(&q);
        if a.starts_with("Test passed") {
            right += 1;
        } else if shown < 10 {
            shown += 1;
            eprintln!("wrong: {q}: {a}");
        }
    }
    let mut temps = 0;
    for dx in 0..LEN {
        for dz in 0..SIZE[2] {
            for dy in 0..SIZE[1] {
                let q = format!(
                    "execute if block {} {} {} minecraft:dirt",
                    x + dx,
                    y + dy,
                    z + dz
                );
                temps += usize::from(ls.front.rcon(&q).starts_with("Test passed"));
            }
        }
    }
    println!(
        "SWEEP-DRIVE cells={} right={right} rest={rest} state={state}",
        want.len()
    );
    assert!(
        *resumed.lock().unwrap(),
        "the saved progress was taken over"
    );
    assert_eq!(rest, 10, "the cells outside the strokes");
    assert_eq!(right, want.len(), "every cell is right");
    assert_eq!(state, "finished");
    assert_eq!(temps, 0, "temporary blocks left in the box");
}

// ---- a lane high up, left half way (TASK-20261216-101): the way back to it, and the way out of it -----------------------------------------

/// The floor of the high lane (blueprint), its length, and the step an earlier run stopped at.
const HIGH: i32 = 20;
const HIGH_LEN: i32 = 36;
const STOP: i32 = 18;

/// One stroke over its own floor: floor, two walls of three blocks, and the lane itself filled two cells behind the body. Who stops half way
/// has walls on both sides, its own blocks behind it and the drop in front.
fn high_text() -> String {
    let end = HIGH_LEN - 1;
    let (f, y) = (HIGH, HIGH + 1);
    let mut o = format!(
        "AIPSWEEP 1\nsize {HIGH_LEN} {} 3\nbots 1\ntemp dirt\n\
stroke 1 0 0 X 1 0 {end} {y} 1 1 1 own 2 2 11 0\nitems stone bricks\nstate stone -\nstate bricks -\n",
        HIGH + 4
    );
    for c in [1, 0, 2] {
        o += &format!("click 0 3 {f} {c} 0 0 1 0.5 1 0.5 -90 40 0 -1,0,0\n");
    }
    for dy in 0..3 {
        for (c, z) in [(0, 1), (2, 0)] {
            o += &format!("click 0 3 {} {c} 1 1 1 0.5 0 {z} 0 20 0 0,-1,0\n", y + dy);
        }
    }
    for dy in 0..2 {
        o += &format!("click 0 -2 {} 1 0 0 1 0.5 0 0.5 90 40 0 0,-1,0\n", y + dy);
    }
    o + "end\n"
}

/// What the server has of the lane: (cells right, all cells, temporary blocks left on the whole site).
fn high_count(ls: &mut Lockstep, off: [i32; 3], want: &Blocks) -> (usize, usize) {
    let [x, y, z] = off;
    let right = want
        .iter()
        .filter(|(c, (b, _))| {
            let q = format!(
                "execute if block {} {} {} minecraft:{b}",
                x + c[0],
                y + c[1],
                z + c[2]
            );
            let a = ls.front.rcon(&q);
            if !a.starts_with("Test passed") {
                eprintln!("wrong: {q}: {a}");
            }
            a.starts_with("Test passed")
        })
        .count();
    let mut temps = 0;
    // the whole cleared site, so the columns from the ground up as well
    for dx in -8..HIGH_LEN + 7 {
        for dy in 0..32 {
            for dz in -8..15 {
                let q = format!(
                    "execute if block {} {} {} minecraft:dirt",
                    x + dx,
                    y + dy,
                    z + dz
                );
                temps += usize::from(ls.front.rcon(&q).starts_with("Test passed"));
            }
        }
    }
    (right, temps)
}

/// The lane stands up to [`STOP`], the job goes on from there with one bot, `in_lane`: standing in it without an item, else at the chest.
fn high_lane(in_lane: bool) {
    let what = if in_lane { "out" } else { "in" };
    let Some((region, spawn, cap)) = env() else {
        eprintln!("SWEEP-HIGH {what} SKIPPED: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE");
        return;
    };
    let name = if in_lane { "Sh1" } else { "Sh0" };
    let spawn_s = format!("{},{},{}", spawn[0], spawn[1], spawn[2]);
    let addr = format!("sweep-high-{what}:25565");
    let a: Vec<String> = [
        "--regions",
        &region,
        "--spawn",
        &spawn_s,
        "--capture",
        &cap,
        "--addr",
        &addr,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (wo, _) = WorldOpts::parse(&a).expect("world options");
    let reg = Arc::new(Registry::try_vanilla().expect("registry"));
    let kit = Arc::new(Kit::new(reg.clone()).expect("kit"));
    let shared = Arc::new(Shared::with_vanilla(reg.clone()));
    let mut ls = Lockstep::new(wo.open(reg).expect("sim world"));
    let clocks = ls.clocks;
    let (go, ended): (Slot<Go>, Slot<String>) = Default::default();
    let link = Link::offline(&wo.addr, name);
    let bot = Bot::connect(shared, kit, 1, link, Options::default(), clocks.real());
    let b = DriveBrain {
        name: name.to_string(),
        go: go.clone(),
        ended: ended.clone(),
        task: None,
        seen: 0,
    };
    ls.add(bot.expect("connect"), Box::new(b));
    for _ in 0..400 {
        if ls.front.players() == 1 {
            break;
        }
        ls.step();
    }
    let (x, y, z) = (
        spawn[0].floor() as i32 - 18,
        spawn[1].floor() as i32 + 25,
        spawn[2].floor() as i32 - 1,
    );
    let off = [x, y, z];
    let (x0, x1, z0, z1) = (x - 8, x + HIGH_LEN + 6, z - 8, z + 14);
    let site = [x - 5, y, z + 8];
    let mut cmds = vec!["difficulty peaceful".to_string()];
    for dy in (0..32).step_by(4) {
        cmds.push(format!(
            "fill {x0} {} {z0} {x1} {} {z1} minecraft:air",
            y + dy,
            y + dy + 3
        ));
    }
    cmds.push(format!(
        "fill {x0} {} {z0} {x1} {} {z1} minecraft:stone",
        y - 1,
        y - 1
    ));
    let mut want: Blocks = BTreeMap::new();
    let plan = text::read(&high_text()).expect("plan");
    let s = &plan.strokes[0];
    for p in 0..HIGH_LEN {
        for k in &s.clicks {
            let b = s.states[usize::from(k.state)].name.clone();
            assert!(want.insert([p, k.y, k.c], (b.clone(), vec![])).is_none());
            // placed by the earlier run: what was due before the body stopped
            if p - i32::from(k.lead) < STOP {
                cmds.push(format!(
                    "setblock {} {} {} minecraft:{b}",
                    x + p,
                    y + k.y,
                    z + k.c
                ));
            }
        }
    }
    // (the box begins on the ground)
    want.insert([0, 0, 0], ("glass".into(), vec![]));
    cmds.push(format!("setblock {x} {y} {z} minecraft:glass"));
    let [sx, sy, sz] = site;
    cmds.push(format!(
        "setblock {sx} {sy} {sz} minecraft:chest[facing=south]"
    ));
    for (i, (k, n)) in [
        ("stone", 64),
        ("stone", 64),
        ("stone", 64),
        ("bricks", 64),
        ("bricks", 64),
        ("bricks", 64),
        ("dirt", 64),
        ("dirt", 64),
        ("dirt", 64),
        ("bread", 64),
        ("iron_pickaxe", 1),
        ("iron_shovel", 1),
        ("iron_axe", 1),
    ]
    .iter()
    .enumerate()
    {
        cmds.push(format!(
            "item replace block {sx} {sy} {sz} container.{i} with minecraft:{k} {n}"
        ));
    }
    cmds.push(format!("gamemode survival {name}"));
    // blocks to climb with, as a trip brings them
    cmds.push(format!("give {name} minecraft:dirt 64"));
    cmds.push(format!("tp {name} {}.5 {y} {}.5", x - 3, z + 10));
    for c in cmds {
        let a = ls.front.rcon(&c);
        eprintln!("rcon {c}: {a}");
    }
    for _ in 0..80 {
        ls.step();
    }
    let cells: Vec<Cell> = want
        .iter()
        .map(|(c, (b, p))| Cell {
            x: c[0],
            y: c[1],
            z: c[2],
            block: b.clone(),
            props: p.clone(),
        })
        .collect();
    let bp = from_cells(&cells).expect("blueprint");
    let file = std::env::temp_dir().join(format!("sweep-high-{what}-{}.txt", std::process::id()));
    std::fs::write(&file, high_text()).expect("plan file");
    let running = Arc::new(Mutex::new(false));
    let crew = |tag: &'static str| {
        let running = running.clone();
        crew_of(
            Target::new(&bp, off).expect("target"),
            Arc::new(move || clocks.wall()),
            Arc::new(move |m: &str| {
                if tag == "[1]" && m.contains("the site is clear") {
                    *running.lock().unwrap() = true;
                }
                eprintln!("log {tag} {:.0} {m}", clocks.wall() / 1000.0 % 100_000.0)
            }),
            vec!["dirt".into()],
        )
    };
    let mut saved: Option<String> = None;
    let mut state = "none".to_string();
    let mut took = 0;
    let mut put = false;
    for part in 0..2 {
        let c = crew(if part == 0 { "[0]" } else { "[1]" });
        if let Some(s) = &saved {
            sweep::restore(&c, &Json::parse(s).expect("saved"));
        }
        let sw = sweep::prepare(&c, 1, None, Some(file.clone()), false);
        let cancel = Cancel::default();
        *ended.lock().unwrap() = None;
        *go.lock().unwrap() = Some(Go {
            crew: c.clone(),
            site,
            cancel: cancel.clone(),
        });
        // ten game minutes: the trip, the climb and the rest of the lane take about two
        let mut t = 0;
        while ended.lock().unwrap().is_none() && t < 12_000 {
            ls.step();
            t += 1;
            if part == 1 && in_lane && !put && *running.lock().unwrap() {
                // the strokes run: the bot stands in the lane with nothing but blocks to climb on, the items are in the chest
                put = true;
                let chest = |i: u32, b: &str| {
                    format!("item replace block {sx} {sy} {sz} container.{i} with minecraft:{b} 64")
                };
                let mut v = vec![
                    format!("clear {name}"),
                    format!("give {name} minecraft:dirt 64"),
                    format!("tp {name} {}.5 {} {}.5", x + STOP, y + HIGH + 1, z + 1),
                ];
                v.extend((0..3).map(|i| chest(i, "stone")));
                v.extend((3..6).map(|i| chest(i, "bricks")));
                for c in v {
                    eprintln!("rcon {c}: {}", ls.front.rcon(&c));
                }
            }
            if part == 0 && !cancel.is_set() && sw.saved().is_some() {
                // the name of the plan is known: the stroke counts as run up to STOP
                let plan = sw
                    .saved()
                    .and_then(|s| s.get("plan").str().map(String::from));
                saved =
                    plan.map(|p| format!("{{\"plan\":\"{p}\",\"done\":[],\"at\":[[1,{STOP}]]}}"));
                cancel.cancel();
            }
        }
        state = ended.lock().unwrap().clone().unwrap_or("running".into());
        took = t;
        if part == 0 {
            assert!(saved.is_some(), "a plan: {state}");
        }
    }
    std::fs::remove_file(&file).ok();
    let (right, temps) = high_count(&mut ls, off, &want);
    println!(
        "SWEEP-HIGH {what} cells={} right={right} temps={temps} ticks={took} state={state}",
        want.len()
    );
    assert_eq!(put, in_lane, "the bot was put into the lane");
    assert_eq!(right, want.len(), "every cell is right");
    assert_eq!(state, "finished");
    assert_eq!(temps, 0, "temporary blocks left on the site");
}

#[test]
fn sweep_high_lane_left_half_way_is_reached_from_the_chest() {
    high_lane(false);
}

#[test]
fn sweep_high_lane_lets_a_bot_out_that_is_walled_in() {
    high_lane(true);
}
