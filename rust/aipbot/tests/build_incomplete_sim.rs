//! How a construct job ends (TASK-20261216-101) on the in-process simulator: one survival bot builds four blocks from a chest through the
//! host's own order (`run_of`), and the host's registry (`Registry::ended`) turns the drive's end into the job's state. Without oak planks in
//! the chest one cell can never be placed: the job is `incomplete`, with one parked cell and its reason; with planks it is `finished`. Every
//! cell is read back from the server. Prints `INCOMPLETE-SIM ...` per case. Skipped without the cached CI world.

use aipbot::bot::{At, Bot, Kit, Link, Options};
use aipbot::build::supply::Site;
use aipbot::build::target::Target;
use aipbot::client::Shared;
use aipbot::data::Registry as Data;
use aipbot::host::sched::Brain;
use aipbot::host::service::construct::{crew_of, run_of, view, CBot, CJob, Registry};
use aipbot::host::sim::{Lockstep, WorldOpts};
use aipbot::proto::json::Json;
use aipbot::skills::exec::Task;
use aipbot::skills::options::Rules;
use aipbot::skills::runner::{Cancel, Outcome};
use aipbot::work::jobs::blueprint::{from_cells, Cell};
use std::sync::{Arc, Mutex};

const NAME: &str = "Inc0";
type Slot<T> = Arc<Mutex<Option<T>>>;

fn env() -> Option<(String, [f64; 3], String)> {
    let w = forgeaip_sim::paths::fixture("AIPBOT_SIM_WORLD", "sim/worlds/1082013240725284109");
    let c = std::env::var("AIPBOT_SIM_CAPTURE").unwrap_or_else(|_| "builtin".into());
    let meta = std::fs::read_to_string(format!("{w}/meta.json")).ok()?;
    let m = Json::parse(&meta).ok()?;
    let s = m.get("spawn");
    let spawn = [s.at(0).num()?, s.at(1).num()?, s.at(2).num()?];
    (c == "builtin" || std::path::Path::new(&c).exists()).then(|| (format!("{w}/region"), spawn, c))
}

struct JobBrain {
    go: Slot<aipbot::host::service::brain::JobRun>,
    out: Slot<Outcome>,
    task: Option<Task<()>>,
    seen: u64,
}
impl Brain for JobBrain {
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
        if let Some(run) = self.go.lock().unwrap().take() {
            let out = self.out.clone();
            self.task = Some(Task::new(bot, move |io| {
                Box::pin(async move {
                    let o = (run.make)(io, Arc::new(Rules::default()), Cancel::default()).await;
                    *out.lock().unwrap() = Some(o);
                })
            }));
        }
        if let Some(t) = self.task.as_mut() {
            t.run_turns(bot, 64);
        }
    }
}

/// The job's view after the build, and how many of the four cells the server holds.
fn build(planks: bool) -> Option<(Json, usize)> {
    let Some((region, spawn, cap)) = env() else {
        eprintln!("INCOMPLETE-SIM skipped: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE");
        return None;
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
        // (the two tests run side by side: an address each)
        if planks {
            "incomplete-sim-b:25565"
        } else {
            "incomplete-sim-a:25565"
        },
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (wo, _) = WorldOpts::parse(&a).expect("world options");
    let reg = Arc::new(Data::try_vanilla().expect("registry"));
    let kit = Arc::new(Kit::new(reg.clone()).expect("kit"));
    let shared = Arc::new(Shared::with_vanilla(reg.clone()));
    let mut ls = Lockstep::new(wo.open(reg).expect("sim world"));
    let clocks = ls.clocks;
    let link = Link::offline(&wo.addr, NAME);
    let bot = Bot::connect(shared, kit, 1, link, Options::default(), clocks.real()).expect("bot");
    let (go, out): (Slot<_>, Slot<Outcome>) = (Arc::default(), Arc::default());
    ls.add(
        bot,
        Box::new(JobBrain {
            go: go.clone(),
            out: out.clone(),
            task: None,
            seen: 0,
        }),
    );
    for _ in 0..400 {
        if ls.front.players() == 1 {
            break;
        }
        ls.step();
    }
    assert_eq!(ls.front.players(), 1, "the bot joined");
    // a stone plate in the air, the chest beside the box
    let (x, y, z) = (
        spawn[0].floor() as i32,
        spawn[1].floor() as i32 + 25,
        spawn[2].floor() as i32,
    );
    let (x0, x1, z0, z1) = (x - 6, x + 8, z - 6, z + 8);
    let (cx, cz) = (x - 3, z + 3);
    let mut cmds = vec![
        "difficulty peaceful".to_string(),
        format!("fill {x0} {y} {z0} {x1} {} {z1} minecraft:air", y + 6),
        format!(
            "fill {x0} {} {z0} {x1} {} {z1} minecraft:stone",
            y - 1,
            y - 1
        ),
        format!("setblock {cx} {y} {cz} minecraft:chest[facing=south]"),
    ];
    let mut stock = vec![
        ("stone", 64),
        ("dirt", 64),
        ("bread", 64),
        ("iron_pickaxe", 1),
        ("iron_shovel", 1),
        ("iron_axe", 1),
    ];
    if planks {
        stock.push(("oak_planks", 64));
    }
    for (i, (k, n)) in stock.iter().enumerate() {
        cmds.push(format!(
            "item replace block {cx} {y} {cz} container.{i} with minecraft:{k} {n}"
        ));
    }
    cmds.push(format!("gamemode survival {NAME}"));
    cmds.push(format!("tp {NAME} {cx}.5 {y} {}.5", cz + 2));
    for c in cmds {
        let a = ls.front.rcon(&c);
        eprintln!("rcon {c}: {a}");
    }
    for _ in 0..80 {
        ls.step();
    }
    let want = [
        ([0, 0, 0], "stone"),
        ([1, 0, 0], "stone"),
        ([2, 0, 0], "stone"),
        ([1, 1, 0], "oak_planks"),
    ];
    let cells: Vec<Cell> = want
        .iter()
        .map(|(c, b)| Cell {
            x: c[0],
            y: c[1],
            z: c[2],
            block: b.to_string(),
            props: Vec::new(),
        })
        .collect();
    let bp = from_cells(&cells).expect("blueprint");
    let crew = crew_of(
        Target::new(&bp, [x, y, z]).expect("target"),
        Arc::new(move || clocks.wall()),
        Arc::new(|m: &str| eprintln!("log {m}")),
        vec!["dirt".into()],
    );
    let site = Site {
        x: cx,
        y,
        z: cz,
        holds_all: None,
        holds_at: 0.0,
    };
    *go.lock().unwrap() = Some(run_of(crew.clone(), NAME.into(), vec![site], None));
    let mut t = 0;
    while out.lock().unwrap().is_none() && t < 40_000 {
        ls.step();
        t += 1;
    }
    let o = out.lock().unwrap().take();
    let o = o.unwrap_or_else(|| panic!("the drive did not end in {t} ticks"));
    let mut r = Registry::default();
    r.jobs.push(CJob {
        id: "j1".into(),
        name: "t".into(),
        crew,
        spec: Json::Null,
        summary: Json::Null,
        state: "running".into(),
        created: 0.0,
        members: vec![NAME.into()],
        bots: vec![CBot {
            name: NAME.into(),
            order: 7,
            cancel: Cancel::default(),
            ended: None,
            ctl: 0,
        }],
        old: Vec::new(),
        result: Json::Null,
        pushed: "running".into(),
        slot: Arc::default(),
    });
    let line = r.ended(NAME, 7, &o).expect("the job's order");
    let v = view(&r.jobs[0]);
    let right = want
        .iter()
        .filter(|(c, b)| {
            let q = format!(
                "execute if block {} {} {} minecraft:{b}",
                x + c[0],
                y + c[1],
                z + c[2]
            );
            ls.front.rcon(&q).starts_with("Test passed")
        })
        .count();
    println!(
        "INCOMPLETE-SIM planks={planks} ticks={t} server_right={right} state={} result={} ({line})",
        v.get("state"),
        v.get("result")
    );
    Some((v, right))
}

#[test]
fn a_cell_that_can_never_be_placed_ends_the_job_incomplete() {
    let Some((v, right)) = build(false) else {
        return;
    };
    assert_eq!(right, 3, "the three stones stand, the planks do not");
    assert_eq!(v.get("state").str(), Some("incomplete"));
    let r = v.get("result");
    assert_eq!(r.get("parked").num(), Some(1.0), "{r}");
    assert_eq!(r.get("wrong").num(), Some(1.0), "{r}");
    assert_eq!(r.get("contents_wrong").num(), Some(0.0), "{r}");
    assert_eq!(
        r.get("reasons").to_string(),
        r#"[["missing_item oak_planks",1]]"#
    );
}

#[test]
fn a_build_with_every_cell_right_ends_the_job_finished() {
    let Some((v, right)) = build(true) else {
        return;
    };
    assert_eq!(right, 4, "every block stands");
    assert_eq!(v.get("state").str(), Some("finished"));
    let r = v.get("result");
    for k in ["parked", "wrong", "contents_wrong"] {
        assert_eq!(r.get(k).num(), Some(0.0), "{k}: {r}");
    }
    assert!(r.get("reasons").items().is_empty(), "{r}");
}
