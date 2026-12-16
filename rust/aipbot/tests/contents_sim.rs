//! The contents of a blueprint's containers (TASK-20261216-101) on the in-process simulator, once with the ordinary builder and once with the
//! sweep builder: two survival bots build a small machine of three strokes whose containers hold items, from a chest. Three kinds that went
//! wrong: a row of hoppers over hoppers (an unlocked hopper gives its items to the one under it: the lock, redstone blocks, comes with a later
//! stroke, which also closes the row in), droppers a later stroke closes in, a hopper and a chest outside the strokes. Every stack is read back from the
//! server a while after the build ended, so that items that do not stay count as wrong. Prints `CONTENTS builder= containers= right= ...`.
//! Skipped without the cached CI world.

use aipbot::bot::{At, Bot, Kit, Link, Options};
use aipbot::build::drive::run::{drive, DriveOpts};
use aipbot::build::drive::Crew;
use aipbot::build::supply::Site;
use aipbot::build::sweep::{drive as sweep, text};
use aipbot::build::target::Target;
use aipbot::client::Shared;
use aipbot::data::Registry;
use aipbot::host::sched::Brain;
use aipbot::host::service::construct::crew_of;
use aipbot::host::sim::{Lockstep, WorldOpts};
use aipbot::proto::json::Json;
use aipbot::proto::nbt::Nbt;
use aipbot::skills::exec::Task;
use aipbot::skills::options::Rules;
use aipbot::skills::runner::Cancel;
use aipbot::work::jobs::blueprint::{from_cells, Cell};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const LEN: i32 = 16;
const SIZE: [i32; 3] = [LEN, 4, 7];
const NAMES: [&str; 2] = ["Cd0", "Cd1"];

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
    // the containers: hopper on hopper at z 1, a dropper at z 5
    o += &format!(
        "stroke 2 0 1 X 1 0 {end} 1 3 1 1 built 2 2 3 1\nitems hopper dropper\n\
state hopper enabled=false;facing=down\nstate dropper facing=north;triggered=false\nafter 1 -\n"
    );
    o += "click 0 2 1 1 0 0 1 0.5 0 1 180 20 0 0,-1,0\n";
    o += "click 0 2 2 1 0 0 1 0.5 0 1 180 10 0 0,-1,0\n";
    o += "click 0 2 1 5 1 1 1 0.5 0 0 0 0 1 0,-1,0\n";
    // what locks the hoppers (z 0) and what closes everything in
    o += &format!(
        "stroke 3 0 2 X -1 {end} 0 1 3 1 1 built 3 3 8 1\nitems redstone_block oak_planks stone\n\
state redstone_block -\nstate oak_planks -\nstate stone -\nafter 2 -\n"
    );
    for (y, c, i, z) in [
        (1, 0, 0, 1),
        (2, 0, 0, 1),
        (1, 2, 1, 1),
        (2, 2, 1, 1),
        (3, 1, 2, 1),
        (1, 6, 2, 0),
        (2, 5, 2, 0),
        (1, 4, 2, 0),
    ] {
        let yaw = if z == 1 { 180 } else { 0 };
        o += &format!("click 0 2 {y} {c} {i} {i} 1 0.5 0 {z} {yaw} 20 0 0,-1,0\n");
    }
    o + "end\n"
}

type Blocks = BTreeMap<[i32; 3], (String, Vec<(String, String)>)>;
/// The blueprint: the strokes' cells, two hoppers and a chest outside them.
fn blueprint() -> Blocks {
    let p = text::read(&plan_text()).expect("plan");
    let mut m = BTreeMap::new();
    for s in &p.strokes {
        for x in 0..LEN {
            for k in &s.clicks {
                let st = &s.states[usize::from(k.state)];
                let props = st.props.iter().map(|(a, b)| (a.to_string(), b.to_string()));
                let old = m.insert([x, k.y, k.c], (st.name.clone(), props.collect()));
                assert!(old.is_none());
            }
        }
    }
    for x in [4, 11] {
        let p = [("enabled", "true"), ("facing", "down")].map(|(a, b)| (a.into(), b.into()));
        assert!(m.insert([x, 3, 5], ("hopper".into(), p.to_vec())).is_none());
    }
    let p = [("facing", "south"), ("type", "single")].map(|(a, b)| (a.into(), b.into()));
    assert!(m.insert([8, 3, 5], ("chest".into(), p.to_vec())).is_none());
    m
}

type Stacks = Vec<(i8, &'static str, i32)>;
fn contents() -> BTreeMap<[i32; 3], Stacks> {
    let mut m: BTreeMap<[i32; 3], Stacks> = BTreeMap::new();
    for x in [1, 4, 5, 9, 13] {
        m.insert([x, 2, 1], vec![(0, "redstone", 1 + x % 2)]);
    }
    m.insert([8, 2, 1], vec![(0, "repeater", 1), (1, "redstone", 1)]);
    m.insert([2, 1, 5], vec![(0, "cobblestone", 5)]);
    m.insert([7, 1, 5], vec![(6, "white_shulker_box", 1)]);
    m.insert([12, 1, 5], vec![(0, "stone", 1), (4, "cobblestone", 2)]);
    m.insert([4, 3, 5], vec![(0, "cobblestone", 4)]);
    m.insert([11, 3, 5], vec![(2, "redstone", 3)]);
    m.insert(
        [8, 3, 5],
        vec![(0, "stone", 9), (13, "redstone", 2), (26, "cobblestone", 3)],
    );
    m
}
fn items_tag(s: &Stacks) -> Nbt {
    let one = |(slot, id, n): &(i8, &str, i32)| {
        Nbt::Compound(vec![
            ("Slot".into(), Nbt::Byte(*slot)),
            ("id".into(), Nbt::String(format!("minecraft:{id}"))),
            ("count".into(), Nbt::Int(*n)),
        ])
    };
    let l = Nbt::List(10, s.iter().map(one).collect());
    Nbt::Compound(vec![("Items".into(), l)])
}
/// `Slot`, `id`, `count` of every stack in the server's answer.
fn stacks_of(a: &str) -> Vec<(i8, String, i32)> {
    let num = |s: &str, k: &str| -> Option<i32> {
        let t = &s[s.find(k)? + k.len()..];
        let t: String = t
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        t.parse().ok()
    };
    let mut out = Vec::new();
    let body = a.split_once('[').map_or("", |x| x.1);
    for s in body.split('{').skip(1) {
        let id = s
            .split("minecraft:")
            .nth(1)
            .and_then(|t| t.split('"').next());
        if let (Some(n), Some(id)) = (num(s, "Slot:"), id) {
            let c = num(s, "count:").unwrap_or(1);
            out.push((n as i8, id.to_string(), c));
        }
    }
    out.sort();
    out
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

fn build(swept: bool) {
    let Some((region, spawn, cap)) = env() else {
        eprintln!("contents_sim: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE: skipped");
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
        // (one address each: the two tests run side by side in one process)
        if swept {
            "contents-sweep:25565"
        } else {
            "contents-old:25565"
        },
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
    let fill = contents();
    for (_, k, n) in fill.values().flatten() {
        *need.entry(k.to_string()).or_default() += *n as u32;
    }
    let mut stacks: Vec<(String, u32)> = Vec::new();
    for (k, n) in &need {
        let size = if k.ends_with("shulker_box") { 1 } else { 64 };
        for _ in 0..(n + 1).div_ceil(size) + 1 {
            stacks.push((k.clone(), size));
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
    let mut bp = from_cells(&cells).expect("blueprint");
    assert_eq!(bp.size, SIZE);
    for b in &mut bp.blocks {
        if let Some(s) = fill.get(&[b.x, b.y, b.z]) {
            b.nbt = Some(Arc::new(items_tag(s)));
        }
    }
    let crew = crew_of(
        Target::new(&bp, off).expect("target"),
        Arc::new(move || clocks.wall()),
        Arc::new(move |m: &str| eprintln!("log {:.0} {m}", clocks.wall() / 1000.0 % 100_000.0)),
        vec!["dirt".into()],
    );
    let name = format!("contents-{}-{swept}.txt", std::process::id());
    let file = std::env::temp_dir().join(name);
    if swept {
        std::fs::write(&file, plan_text()).expect("plan file");
        sweep::prepare(&crew, NAMES.len(), None, Some(file.clone()), false);
    }
    let cancel = Cancel::default();
    for g in &go {
        *g.lock().unwrap() = Some(Go {
            crew: crew.clone(),
            site,
            cancel: cancel.clone(),
        });
    }
    let mut t = 0;
    while ended.iter().any(|e| e.lock().unwrap().is_none()) && t < 24_000 {
        ls.step();
        t += 1;
    }
    for _ in 0..400 {
        ls.step();
    }
    std::fs::remove_file(&file).ok();
    let ends: Vec<Option<String>> = ended.iter().map(|e| e.lock().unwrap().clone()).collect();
    let in_sweep = crew.job().stat("contentsInSweep");
    let (mut blocks, mut right) = (0, 0);
    for (c, (b, _)) in &want {
        let q = format!(
            "execute if block {} {} {} minecraft:{b}",
            x + c[0],
            y + c[1],
            z + c[2]
        );
        blocks += usize::from(ls.front.rcon(&q).starts_with("Test passed"));
    }
    // every container, also those that must stay empty
    let mut n = 0;
    for (c, (b, _)) in &want {
        if !["hopper", "dropper", "chest"].contains(&b.as_str()) {
            continue;
        }
        n += 1;
        let q = format!(
            "data get block {} {} {} Items",
            x + c[0],
            y + c[1],
            z + c[2]
        );
        let a = ls.front.rcon(&q);
        let has = stacks_of(&a);
        let mut w: Vec<(i8, String, i32)> = fill
            .get(c)
            .into_iter()
            .flatten()
            .map(|(s, i, n)| (*s, i.to_string(), *n))
            .collect();
        w.sort();
        if has == w {
            right += 1;
        } else {
            eprintln!("wrong: {b} {c:?} wants {w:?}: {a}");
        }
    }
    println!(
        "CONTENTS builder={} containers={n} right={right} blocks={blocks}/{} in_sweep={in_sweep} ticks={t} ends={ends:?}",
        if swept { "sweep" } else { "old" },
        want.len()
    );
    assert_eq!(blocks, want.len(), "every block stands");
    assert_eq!(right, n, "every container holds its items");
    assert!(ends.iter().all(|e| e.as_deref() == Some("finished")));
    if swept {
        // the strokes' containers do not wait for the end of the strokes
        assert!(in_sweep > 0.0, "filled while strokes were left");
    }
}

#[test]
fn contents_old_builder_fills_every_container() {
    build(false);
}
#[test]
fn contents_sweep_builder_fills_every_container() {
    build(true);
}
