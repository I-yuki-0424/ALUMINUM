//! The line executor's step loop (rust/aipbot/src/build/line, TASK-20261212-097) on the in-process simulator: one Rust bot, a stone floor
//! built by RCON in the air over the cached CI world, a small plan (a row of five blocks on the floor, two on top of it, a temporary block
//! set and taken away), the items given. The bot must place every block of the plan (read back from the server), take the temporary block
//! away, and end `finished`. Skipped without AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE (scripts/bot/test.sh mounts them when present).

use aipbot::bot::{Bot, Kit, Link, Options};
use aipbot::build::line::{self, plan, Line};
use aipbot::build::target::Target;
use aipbot::client::Shared;
use aipbot::data::Registry;
use aipbot::host::sched::Brain;
use aipbot::host::service::construct::crew_of;
use aipbot::host::sim::{Lockstep, WorldOpts};
use aipbot::proto::json::Json;
use aipbot::skills::exec::Task;
use aipbot::skills::runner::Cancel;
use aipbot::work::jobs::blueprint::{from_cells, Cell};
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
type Go = Arc<Mutex<Option<(Arc<aipbot::build::drive::Crew>, String)>>>;

struct LineBrain {
    go: Go,
    task: Option<Task<()>>,
    seen: u64,
    ended: Ended,
}
impl Brain for LineBrain {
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
            if let Some((crew, name)) = go {
                let ended = self.ended.clone();
                self.task = Some(Task::new(bot, move |io| {
                    Box::pin(async move {
                        let rules = Arc::new(aipbot::skills::options::Rules::default());
                        let r = line::exec::drive(
                            crew,
                            &name,
                            io,
                            rules,
                            Vec::new(),
                            "test".into(),
                            Cancel::default(),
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

#[test]
fn build_line_places_a_small_plan_on_the_simulator() {
    let Some((region, spawn, cap)) = env() else {
        eprintln!("build_line_sim: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE: skipped");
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
        "line-sim:25565".into(),
    ];
    let (wo, _) = WorldOpts::parse(&a).expect("world options");
    let reg = Arc::new(Registry::try_vanilla().expect("registry"));
    let kit = Arc::new(Kit::new(reg.clone()).expect("kit"));
    let shared = Arc::new(Shared::with_vanilla(reg.clone()));
    let front = wo.open(reg).expect("sim world");
    let mut ls = Lockstep::new(front);
    let name = "Ln0";
    let bot = Bot::connect(
        shared,
        kit,
        1,
        Link::offline(&wo.addr, name),
        Options::default(),
        ls.clocks.real(),
    )
    .expect("connect");
    // the box: 5 x 2 x 1 on a floor in the air; blueprint y 0 sits on the floor
    let (bx, bz) = (spawn[0].floor() as i32 - 2, spawn[2].floor() as i32 + 2);
    let y = spawn[1].floor() as i32 + 25;
    let origin = [bx, y, bz];
    let mut cells = Vec::new();
    for x in 0..5 {
        cells.push(Cell {
            x,
            y: 0,
            z: 0,
            block: "stone".into(),
            props: Vec::new(),
        });
    }
    for x in [1, 3] {
        cells.push(Cell {
            x,
            y: 1,
            z: 0,
            block: "oak_planks".into(),
            props: Vec::new(),
        });
    }
    let bp = from_cells(&cells).expect("blueprint");
    let t = Target::new(&bp, origin).expect("target");
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let l2 = log.clone();
    let crew = crew_of(
        t,
        Arc::new(|| 0.0),
        Arc::new(move |m: &str| l2.lock().unwrap().push(m.to_string())),
        vec!["dirt".into()],
    );
    // the plan: the floor row, a temporary block beside the row (on the floor), the two planks, the temporary block away
    // then a pillar of three temporary blocks with a bridge block out of its top (the planner's access temporaries: no click face, '-'),
    // taken away top first
    let text = "AIPORDER 1\nsize 5 2 1\ntemp_block dirt\narea 0 18 0 0 4 0\n\
P 0 0 0 0\nP 1 0 0 0\nP 2 0 0 0\nP 3 0 0 0\nP 4 0 0 0\nT 5 0 0 0\nP 1 1 0 0\nP 3 1 0 0\nU 5 0 0 -\nB 2 1 0 -\n\
T 7 0 0 -\nT 7 1 0 -\nT 7 2 0 -\nT 8 2 0 -\nU 8 2 0 -\nU 7 2 0 -\nU 7 1 0 -\nU 7 0 0 -\nend\n";
    let p = plan::read(text).expect("plan");
    let ln = line::install(&crew, Line::new(p, origin, vec![name.to_string()]));
    let ended: Ended = Arc::default();
    let go: Go = Arc::default();
    ls.add(
        bot,
        Box::new(LineBrain {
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
    for c in [
        format!(
            "fill {} {} {} {} {} {} minecraft:air",
            bx - 4,
            y - 1,
            bz - 5,
            bx + 9,
            y + 6,
            bz + 5
        ),
        format!(
            "fill {} {} {} {} {} {} minecraft:stone",
            bx - 3,
            y - 1,
            bz - 4,
            bx + 8,
            y - 1,
            bz + 4
        ),
        format!("gamemode survival {name}"),
        format!("give {name} minecraft:stone 16"),
        format!("give {name} minecraft:oak_planks 8"),
        format!("give {name} minecraft:dirt 16"),
        format!("give {name} minecraft:iron_pickaxe 1"),
        format!("give {name} minecraft:iron_shovel 1"),
        format!(
            "tp {name} {} {y} {}",
            f64::from(bx) + 2.5,
            f64::from(bz) + 3.5
        ),
    ] {
        let a = ls.front.rcon(&c);
        eprintln!("rcon {c}: {a}");
    }
    for _ in 0..80 {
        ls.step();
    }
    // the brain starts the drive on its next turn
    *go.lock().unwrap() = Some((crew.clone(), name.to_string()));
    let mut t = 0;
    while ended.lock().unwrap().is_none() && t < 8000 {
        ls.step();
        t += 1;
    }
    for l in log.lock().unwrap().iter() {
        eprintln!("log: {l}");
    }
    let r = ended.lock().unwrap().clone();
    eprintln!("ended {r:?} after {t} ticks");
    let st = &ln.stats;
    let n = |a: &std::sync::atomic::AtomicU64| a.load(std::sync::atomic::Ordering::SeqCst);
    eprintln!(
        "placed {} already {} removed {} noWay {} noStock {} notDone {} stances {}",
        n(&st.placed),
        n(&st.already),
        n(&st.removed),
        n(&st.no_way),
        n(&st.no_stock),
        n(&st.not_done),
        n(&st.stances)
    );
    assert_eq!(r.as_deref(), Some("finished"));
    assert_eq!(
        n(&st.placed) + n(&st.already),
        7,
        "every block of the plan stands"
    );
    assert_eq!(n(&st.temps), 5, "the temporary blocks were set");
    assert_eq!(n(&st.removed), 5, "the temporary blocks were taken away");
    assert_eq!(
        n(&st.not_done),
        1,
        "the bucket step is recorded as not done"
    );
}
