//! The old builder (`build::drive`) with a short stock on the in-process simulator (TASK-20261214-099, docs/proposed/sim-real/unit-099-skip-missing.md):
//! one Rust bot, a stone floor built by RCON in the air over the cached CI world, one supply chest that holds stone, the temporary block,
//! tools and four water buckets (more than the cap of three, fewer than the six water cells), and NO gold block. The blueprint: a row of stone with a gold block in it and a stone resting on the gold
//! block's top beside another stone (placeable against that one), and a stone basin of six water cells. A pool of water stands beside the site.
//! The bot must place every placeable cell (read back from the server), park the gold block as out of stock, fill every water cell (refilling
//! its empty buckets at water), never carry more than a few buckets, and the job must end `finished` with the
//! gold block in its parked list. Skipped without AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE (scripts/bot/test.sh mounts them when present).

use aipbot::bot::{Bot, Kit, Link, Options};
use aipbot::build::drive::run::{drive, DriveOpts};
use aipbot::build::supply::Site;
use aipbot::build::target::Target;
use aipbot::client::Shared;
use aipbot::data::Registry;
use aipbot::host::sched::Brain;
use aipbot::host::service::construct::crew_of;
use aipbot::host::sim::{Lockstep, WorldOpts};
use aipbot::proto::json::Json;
use aipbot::skills::exec::Task;
use aipbot::work::jobs::blueprint::{from_cells, Cell};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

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

type Ended = Arc<Mutex<Option<String>>>;
type Go = Arc<Mutex<Option<(Arc<aipbot::build::drive::Crew>, String, Vec<Site>)>>>;

struct DriveBrain {
    go: Go,
    task: Option<Task<()>>,
    seen: u64,
    ended: Ended,
    /// the most buckets (full and empty) the bot carried at once
    buckets: Arc<AtomicI64>,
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
        let n: i64 = bot
            .inv
            .inventory
            .items()
            .iter()
            .filter(|(_, i)| &*i.name == "water_bucket" || &*i.name == "bucket")
            .map(|(_, i)| i64::from(i.count))
            .sum();
        self.buckets.fetch_max(n, Ordering::SeqCst);
        if self.task.is_none() {
            let go = self.go.lock().unwrap().take();
            if let Some((crew, name, sites)) = go {
                let ended = self.ended.clone();
                self.task = Some(Task::new(bot, move |io| {
                    Box::pin(async move {
                        let rules = Arc::new(aipbot::skills::options::Rules::default());
                        let r = drive(
                            crew,
                            &name,
                            io,
                            rules,
                            DriveOpts {
                                supply_sites: sites,
                                ..DriveOpts::default()
                            },
                        )
                        .await;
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

fn cell(x: i32, y: i32, z: i32, b: &str) -> Cell {
    Cell {
        x,
        y,
        z,
        block: b.into(),
        props: Vec::new(),
    }
}

#[test]
fn build_skips_missing_kinds_and_refills_buckets_on_the_simulator() {
    let Some((region, spawn, cap)) = env() else {
        eprintln!("build_stock_sim: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE: skipped");
        return;
    };
    let a: Vec<String> = vec![
        "--regions".into(),
        region,
        "--spawn".into(),
        format!("{},{},{}", spawn[0], spawn[1], spawn[2]),
        "--capture".into(),
        cap,
        "--addr".into(),
        "stock-sim:25565".into(),
    ];
    let (wo, _) = WorldOpts::parse(&a).expect("world options");
    let reg = Arc::new(Registry::try_vanilla().expect("registry"));
    let kit = Arc::new(Kit::new(reg.clone()).expect("kit"));
    let shared = Arc::new(Shared::with_vanilla(reg.clone()));
    let front = wo.open(reg).expect("sim world");
    let mut ls = Lockstep::new(front);
    let name = "Sk0";
    let bot = Bot::connect(
        shared,
        kit,
        1,
        Link::offline(&wo.addr, name),
        Options::default(),
        ls.clocks.real(),
    )
    .expect("connect");
    let (bx, bz) = (spawn[0].floor() as i32 - 2, spawn[2].floor() as i32 + 2);
    let y = spawn[1].floor() as i32 + 25;
    let origin = [bx, y, bz];
    // the blueprint (y 0 on the floor): a stone row with a gold block at x 7, stones on top at x 6 and 7 (the one at 7 rests on the gold
    // block but is placeable against the one at 6), a stone ring around six water cells
    let mut cells = Vec::new();
    for x in 0..9 {
        cells.push(cell(x, 0, 0, if x == 7 { "gold_block" } else { "stone" }));
    }
    cells.push(cell(6, 1, 0, "stone"));
    cells.push(cell(7, 1, 0, "stone"));
    let water: Vec<(i32, i32, i32)> = (1..=2)
        .flat_map(|x| (3..=5).map(move |z| (x, 0, z)))
        .collect();
    for x in 0..=3 {
        for z in 2..=6 {
            if water.contains(&(x, 0, z)) {
                cells.push(cell(x, 0, z, "water"));
            } else {
                cells.push(cell(x, 0, z, "stone"));
            }
        }
    }
    let bp = from_cells(&cells).expect("blueprint");
    let t = Target::new(&bp, origin).expect("target");
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let l2 = log.clone();
    let clocks = ls.clocks;
    let crew = crew_of(
        t,
        Arc::new(move || clocks.wall()),
        Arc::new(move |m: &str| l2.lock().unwrap().push(m.to_string())),
        vec!["dirt".into()],
    );
    let ended: Ended = Arc::default();
    let go: Go = Arc::default();
    let buckets = Arc::new(AtomicI64::new(0));
    ls.add(
        bot,
        Box::new(DriveBrain {
            go: go.clone(),
            task: None,
            seen: 0,
            ended: ended.clone(),
            buckets: buckets.clone(),
        }),
    );
    let mut settle = 0;
    while ls.front.players() < 1 && settle < 400 {
        ls.step();
        settle += 1;
    }
    assert_eq!(ls.front.players(), 1, "the bot joined");
    let chest = (bx - 4, y, bz);
    let pool = (bx + 13, bz + 3);
    let mut cmds = vec![
        format!("fill {} {} {} {} {} {} minecraft:air", bx - 8, y - 2, bz - 6, bx + 19, y + 6, bz + 12),
        format!("fill {} {} {} {} {} {} minecraft:stone", bx - 7, y - 1, bz - 5, bx + 18, y - 1, bz + 11),
        // the pool: two by two water sources in the floor, a floor under it
        format!("fill {} {} {} {} {} {} minecraft:stone", pool.0 - 1, y - 2, pool.1 - 1, pool.0 + 2, y - 2, pool.1 + 2),
        format!("fill {} {} {} {} {} {} minecraft:water", pool.0, y - 1, pool.1, pool.0 + 1, y - 1, pool.1 + 1),
        format!("setblock {} {} {} minecraft:chest[facing=north]", chest.0, chest.1, chest.2),
        format!("gamemode survival {name}"),
        format!("tp {name} {} {y} {}", f64::from(chest.0) + 0.5, f64::from(chest.2) + 2.5),
    ];
    for (i, (it, n)) in [
        ("stone", 64),
        ("dirt", 64),
        ("iron_pickaxe", 1),
        ("iron_pickaxe", 1),
        ("iron_shovel", 1),
        ("iron_axe", 1),
        ("water_bucket", 1),
        ("water_bucket", 1),
        ("water_bucket", 1),
        ("water_bucket", 1),
    ]
    .iter()
    .enumerate()
    {
        cmds.push(format!(
            "item replace block {} {} {} container.{i} with minecraft:{it} {n}",
            chest.0, chest.1, chest.2
        ));
    }
    for c in cmds {
        let a = ls.front.rcon(&c);
        eprintln!("rcon {c}: {a}");
    }
    for _ in 0..80 {
        ls.step();
    }
    let pq = ls.front.rcon(&format!("execute if block {} {} {} minecraft:water[level=0]", pool.0, y - 1, pool.1));
    eprintln!("pool {},{},{}: {pq}", pool.0, y - 1, pool.1);
    let sites = vec![Site {
        x: chest.0,
        y: chest.1,
        z: chest.2,
        holds_all: None,
        holds_at: 0.0,
    }];
    *go.lock().unwrap() = Some((crew.clone(), name.to_string(), sites));
    let mut t = 0;
    while ended.lock().unwrap().is_none() && t < 36000 {
        ls.step();
        t += 1;
    }
    for l in log.lock().unwrap().iter() {
        eprintln!("log: {l}");
    }
    let r = ended.lock().unwrap().clone();
    eprintln!("ended {r:?} after {t} ticks ({} game min)", t / 1200);
    {
        let job = crew.job();
        let idle: Vec<String> = job
            .stats
            .iter()
            .filter(|(k, _)| k.starts_with("idleBy:"))
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        eprintln!("idle {idle:?}");
        eprintln!("parked {:?}", job.parked.iter().collect::<Vec<_>>());
    }
    eprintln!(
        "pool after: {}",
        ls.front.rcon(&format!("execute if block {} {} {} minecraft:water[level=0]", pool.0, y - 1, pool.1))
    );
    // read back from the server
    let mut is = |x: i32, y0: i32, z: i32, b: &str| -> bool {
        ls.front
            .rcon(&format!("execute if block {} {} {} minecraft:{b}", bx + x, y + y0, bz + z))
            .contains("passed")
    };
    let mut placeable = 0;
    let mut placed = 0;
    for c in &cells {
        if c.block == "gold_block" {
            continue;
        }
        placeable += 1;
        let want = if c.block == "water" { "water[level=0]".to_string() } else { c.block.clone() };
        if is(c.x, c.y, c.z, &want) {
            placed += 1;
        } else {
            eprintln!("not placed: {} {} {} {}", c.x, c.y, c.z, c.block);
        }
    }
    let max_b = buckets.load(Ordering::SeqCst);
    eprintln!("placed {placed} of {placeable} placeable; most buckets carried {max_b}");
    assert_eq!(placed, placeable, "every placeable cell stands");
    assert!(is(7, 0, 0, "air"), "the gold block's cell stays empty");
    assert_eq!(r.as_deref(), Some("finished"), "the job ends, not stalls");
    let job = crew.job();
    let res = job.result.as_ref().expect("the build's result");
    assert!(!res.ok, "a parked cell is left");
    assert_eq!(res.parked.len(), 1, "only the gold block is parked: {:?}", res.parked);
    assert!(
        res.parked[0].1.contains("gold_block"),
        "parked as out of stock: {:?}",
        res.parked
    );
    assert!(max_b <= 3, "at most three buckets carried at once ({max_b})");
    let refills = job.stat("refills");
    assert!(refills >= 1.0, "the empty buckets were refilled at water ({refills})");
}
