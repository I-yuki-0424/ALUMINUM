//! The sweep builder's kits (build::sweep::kit) on the in-process simulator (TASK-20261215-100, docs/proposed/build-order/unit-sweep-kit.md).
//! Two double chests hold exactly the eight full shulker boxes (four kinds, one kind per box) that two survival bots need for 4,000 blocks
//! each, loose food and one box of pickaxes (lent: each bot takes two out and puts it back). Both fetch at the same time, walk 20 cells off and refill there before each of three strokes. The
//! executor is not part of this: after each refill the harness asks the server what the pack holds, then takes the stroke's blocks out of it
//! (`clear`), as placing them would. Prints `SWEEP-KIT bots= trips= empty= refills= items_ok=`.
//! Second test: the given kit over the host's RCON link. Both are skipped without the cached CI world (scripts/pc/rust.sh sets it).

use aipbot::bot::{At, Bot, Kit, Link, Options};
use aipbot::build::drive::hooks::{hands_of, DriveHooks};
use aipbot::build::mover::Mover;
use aipbot::build::supply::GotoOpts;
use aipbot::build::sweep::kit::{wants, Body, Boxes, SharedStock, Source, Stats, Stock};
use aipbot::build::sweep::types::{Axis, Click, Floor, Stroke, Touch};
use aipbot::build::target::Target;
use aipbot::client::Shared;
use aipbot::data::Registry;
use aipbot::host::sched::Brain;
use aipbot::host::service::construct::crew_of;
use aipbot::host::service::kit_given::{allowed_on, Given};
use aipbot::host::service::rcon_link::{RconLink, Reply};
use aipbot::host::sim::{Lockstep, WorldOpts};
use aipbot::proto::json::Json;
use aipbot::skills::exec::Task;
use aipbot::skills::options::Rules;
use aipbot::work::jobs::blueprint::{from_cells, Cell};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

const KINDS: [&str; 4] = ["stone", "white_concrete", "glass", "oak_planks"];
/// Slices of the three strokes: 1,000, four blocks each = 4,000 per bot.
const LENS: [i32; 3] = [334, 333, 333];

fn env() -> Option<(String, [f64; 3], String)> {
    let w = forgeaip_sim::paths::fixture("AIPBOT_SIM_WORLD", "sim/worlds/1082013240725284109");
    let c = std::env::var("AIPBOT_SIM_CAPTURE").unwrap_or_else(|_| "builtin".into());
    let meta = std::fs::read_to_string(format!("{w}/meta.json")).ok()?;
    let m = Json::parse(&meta).ok()?;
    let s = m.get("spawn");
    let spawn = [s.at(0).num()?, s.at(1).num()?, s.at(2).num()?];
    (c == "builtin" || std::path::Path::new(&c).exists()).then(|| (format!("{w}/region"), spawn, c))
}

/// A stroke along +x from 0 in lane z = `c`, its four blocks beside the lane.
fn stroke(id: u32, len: i32, c: i32) -> Stroke {
    let click = |i: usize| Click {
        phase: 0,
        lead: 2,
        y: (i / 2) as i32,
        c: c + if i.is_multiple_of(2) { 1 } else { -1 },
        item: i as u8,
        state: 0,
        face: 1,
        cursor: [0.5; 3],
        yaw: 0.0,
        pitch: 0.0,
        head: false,
        touch: Touch::Edge,
    };
    Stroke {
        id,
        bundle: 0,
        level: 0,
        axis: Axis::X,
        dir: 1,
        from: 0,
        to: len - 1,
        feet: [0, c],
        jump: true,
        period: 1,
        items: KINDS.iter().map(|s| s.to_string()).collect(),
        states: Vec::new(),
        clicks: (0..4).map(click).collect(),
        floor: Floor::Ground,
        after: Vec::new(),
    }
}

/// What a bot and the harness tell each other.
#[derive(Default)]
struct Talk {
    /// refills done / stacks taken by the harness
    refilled: usize,
    used: usize,
    hotbar: Vec<String>,
    stats: Stats,
    end: Option<Result<(), String>>,
}
type Talks = Arc<Mutex<Talk>>;

/// How the test makes a bot's source.
enum Src {
    Boxes(SharedStock),
    Given(Arc<RconLink>),
}
struct Go {
    src: Src,
    strokes: Vec<Stroke>,
    /// where the lane ends: the bot stands there for every refill
    stand: [i32; 3],
    off: [i32; 3],
    sites: Vec<[i32; 3]>,
}
struct KitBrain {
    name: String,
    go: Arc<Mutex<Option<Go>>>,
    talk: Talks,
    log: Arc<Mutex<Vec<String>>>,
    wall: aipbot::build::ledger::Clock,
    task: Option<Task<()>>,
    seen: u64,
}

async fn work(
    io: Arc<aipbot::skills::exec::Io>,
    name: String,
    go: Go,
    talk: Talks,
    log: Arc<Mutex<Vec<String>>>,
    wall: aipbot::build::ledger::Clock,
) -> Result<(), String> {
    // the crew's mover needs a job: a one-cell blueprint far from everything
    let bp = from_cells(&[Cell {
        x: 0,
        y: 0,
        z: 0,
        block: "stone".into(),
        props: Vec::new(),
    }])?;
    let l = log.clone();
    let say = move |m: &str| l.lock().unwrap().push(m.to_string());
    let far = [go.off[0], go.off[1] + 40, go.off[2]];
    let crew = crew_of(
        Target::new(&bp, far)?,
        wall,
        Arc::new(say.clone()),
        vec!["dirt".into()],
    );
    {
        let mut job = crew.job();
        job.f.sites = go.sites.iter().map(|s| (s[0], s[1], s[2])).collect();
        job.mover_rules.insert(name.clone());
    }
    let hands = hands_of(&crew, &name, &io, Arc::new(Rules::default()));
    let hooks = DriveHooks {
        crew: crew.clone(),
        name: name.clone(),
        hands: hands.clone(),
    };
    aipbot::build::drive::feed::publish(&crew, &name, &io.bot());
    let mut mv = Mover::new(io.clone(), hooks);
    let mut boxes = None;
    let mut given = None;
    match go.src {
        Src::Boxes(s) => boxes = Some(Boxes::new(s, &name)),
        Src::Given(r) => given = Some(Given::new(r, allowed_on(true, "kit-sim", None, None))?),
    }
    let all: Vec<&Stroke> = go.strokes.iter().collect();
    for i in 0..=all.len() {
        let src: &mut dyn Source = match (&mut boxes, &mut given) {
            (Some(b), _) => b,
            (_, Some(g)) => g,
            _ => return Err("no source".into()),
        };
        let mut body = Body {
            hands: &hands,
            mover: &mut mv,
            cancel: Arc::new(|| false),
            log: &say,
            temp: None,
        };
        let short = if i == 0 {
            src.fetch(&mut body, &all).await?
        } else {
            let r = body.mover.goto(go.stand, GotoOpts::default()).await?;
            if !r.ok {
                return Err(format!("not at the lane's end: {:?}", r.why));
            }
            src.refill(&mut body, &all[i - 1..i], &all[i - 1..], go.off)
                .await?
        };
        if !short.is_empty() {
            return Err(format!("step {i}: short of {short:?}"));
        }
        if let Some(b) = &boxes {
            talk.lock().unwrap().stats = b.stats;
        }
        if i > 0 {
            let hotbar = {
                let b = io.bot();
                (0..4)
                    .map(|k| {
                        b.inv
                            .inventory
                            .slot(36 + k)
                            .map_or(String::new(), |s| s.name.to_string())
                    })
                    .collect()
            };
            {
                let mut t = talk.lock().unwrap();
                t.hotbar = hotbar;
                t.refilled = i;
            }
            while talk.lock().unwrap().used < i {
                hands.sleep_c(100.0).await;
            }
        }
    }
    Ok(())
}

impl Brain for KitBrain {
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
        if self.task.is_none() {
            if let Some(go) = self.go.lock().unwrap().take() {
                let (name, talk, log, wall) = (
                    self.name.clone(),
                    self.talk.clone(),
                    self.log.clone(),
                    self.wall.clone(),
                );
                self.task = Some(Task::new(bot, move |io| {
                    Box::pin(async move {
                        let r = work(io, name, go, talk.clone(), log, wall).await;
                        talk.lock().unwrap().end = Some(r);
                    })
                }));
            }
        }
        if let Some(t) = self.task.as_mut() {
            t.run_turns(bot, 64);
        }
    }
}

struct Rig {
    ls: Lockstep,
    names: Vec<String>,
    go: Vec<Arc<Mutex<Option<Go>>>>,
    talk: Vec<Talks>,
    log: Arc<Mutex<Vec<String>>>,
    /// the platform's corner: 40 x 20 cells of stone, this cell on top of it
    at: [i32; 3],
}
impl Rig {
    fn new(addr: &str, names: &[&str]) -> Option<Rig> {
        let Some((region, spawn, cap)) = env() else {
            eprintln!("sweep_kit_sim: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE: skipped");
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
            addr,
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
        let log: Arc<Mutex<Vec<String>>> = Arc::default();
        let (mut go, mut talk) = (Vec::new(), Vec::new());
        for (i, n) in names.iter().enumerate() {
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
            talk.push(Arc::default());
            ls.add(
                bot,
                Box::new(KitBrain {
                    name: n.to_string(),
                    go: Arc::clone(&go[i]),
                    talk: Arc::clone(&talk[i]),
                    log: log.clone(),
                    wall: Arc::new(move || clocks.wall()),
                    task: None,
                    seen: 0,
                }),
            );
        }
        for _ in 0..400 {
            if ls.front.players() == names.len() {
                break;
            }
            ls.step();
        }
        assert_eq!(ls.front.players(), names.len(), "the bots joined");
        let at = [
            spawn[0].floor() as i32 - 20,
            spawn[1].floor() as i32 + 25,
            spawn[2].floor() as i32 - 8,
        ];
        let mut r = Rig {
            ls,
            names: names.iter().map(|s| s.to_string()).collect(),
            go,
            talk,
            log,
            at,
        };
        let (x, y, z) = (at[0], at[1], at[2]);
        r.rcon("difficulty peaceful");
        r.rcon(&format!(
            "fill {x} {y} {z} {} {} {} minecraft:air",
            x + 39,
            y + 5,
            z + 19
        ));
        r.rcon(&format!(
            "fill {x} {} {z} {} {} {} minecraft:stone",
            y - 1,
            x + 39,
            y - 1,
            z + 19
        ));
        for (i, n) in r.names.clone().iter().enumerate() {
            r.rcon(&format!("gamemode survival {n}"));
            r.rcon(&format!(
                "tp {n} {}.5 {y} {}.5",
                x + 6,
                z + 8 + 3 * i as i32
            ));
        }
        Some(r)
    }
    fn rcon(&mut self, c: &str) -> String {
        self.ls.front.rcon(c)
    }
    /// What the server counts of `item` in the pack (top-level stacks, not inside boxes).
    fn count(&mut self, bot: &str, item: &str) -> u32 {
        let a = self.rcon(&format!("clear {bot} minecraft:{item} 0"));
        a.strip_prefix("Found ")
            .and_then(|r| r.split(' ').next()?.parse().ok())
            .unwrap_or(0)
    }
    /// Steps until every bot's work ended. After each refill the server's counts are compared with the stroke's need and the stroke's
    /// blocks taken away. True: every count was right. `each` runs every tick.
    fn run(&mut self, strokes: &[Vec<Stroke>], mut each: impl FnMut(&mut Lockstep)) -> bool {
        let mut ok = true;
        let mut t = 0;
        while t < 24000 && self.talk.iter().any(|k| k.lock().unwrap().end.is_none()) {
            self.ls.step();
            each(&mut self.ls);
            t += 1;
            #[allow(clippy::needless_range_loop)]
            for i in 0..self.names.len() {
                let n = {
                    let k = self.talk[i].lock().unwrap();
                    if k.refilled == k.used || k.end.is_some() {
                        continue;
                    }
                    k.refilled
                };
                let s = &strokes[i][n - 1];
                let name = self.names[i].clone();
                for (k, w) in wants(&[s]) {
                    let have = self.count(&name, &k);
                    eprintln!("tick {t}: {name} refill {n}: {k} {have} (wanted {w})");
                    ok &= f64::from(have) == w;
                    self.rcon(&format!("clear {name} minecraft:{k} {}", s.to + 1));
                }
                ok &= self.talk[i].lock().unwrap().hotbar == KINDS;
                self.talk[i].lock().unwrap().used = n;
            }
        }
        for l in self.log.lock().unwrap().iter() {
            eprintln!("log: {l}");
        }
        for (n, k) in self.names.iter().zip(&self.talk) {
            let k = k.lock().unwrap();
            eprintln!("{n}: {:?} {:?} after {t} ticks", k.end, k.stats);
            ok &= k.end == Some(Ok(())) && k.used == LENS.len();
        }
        ok
    }
}

fn strokes(c: i32) -> Vec<Stroke> {
    LENS.iter()
        .enumerate()
        .map(|(i, l)| stroke(i as u32, *l, c))
        .collect()
}

#[test]
fn sweep_kit_two_bots_fetch_boxes_and_refill_on_the_simulator() {
    let Some(mut r) = Rig::new("kit-sim:25565", &["Kt0", "Kt1"]) else {
        return;
    };
    let [x, y, z] = r.at;
    // two double chests (the stock's layout, src/work/operator/stock.js), each kind's two boxes side by side; food loose
    let sites = vec![[x + 3, y, z + 6], [x + 3, y, z + 14]];
    let tmp = [x + 1, y, z + 1];
    for (ci, s) in sites.iter().enumerate() {
        for (dx, half) in [(0, "left"), (1, "right")] {
            r.rcon(&format!(
                "setblock {} {} {} minecraft:chest[facing=north,type={half}] replace",
                s[0] + dx,
                s[1],
                s[2]
            ));
        }
        // (slot 4 of the first chest: the one box of pickaxes, which both bots need two of)
        for slot in 0..if ci == 0 { 5 } else { 4 } {
            let [a, b, c] = tmp;
            r.rcon(&format!(
                "setblock {a} {b} {c} minecraft:white_shulker_box replace"
            ));
            for j in 0..27 {
                let it = if slot == 4 {
                    "iron_pickaxe 1".into()
                } else {
                    format!("{} 64", KINDS[ci * 2 + slot / 2])
                };
                r.rcon(&format!(
                    "item replace block {a} {b} {c} container.{j} with minecraft:{it}"
                ));
            }
            let q = r.rcon(&format!(
                "loot replace block {} {} {} container.{slot} mine {a} {b} {c} minecraft:iron_pickaxe",
                s[0], s[1], s[2]
            ));
            eprintln!("box {ci}/{slot}: {q}");
            r.rcon(&format!("setblock {a} {b} {c} minecraft:air replace"));
        }
    }
    for (slot, it) in ["cooked_beef 64", "cooked_beef 64"].iter().enumerate() {
        // (the right half: slots 27.. of the window)
        r.rcon(&format!(
            "item replace block {} {} {} container.{slot} with minecraft:{it}",
            sites[0][0] + 1,
            sites[0][1],
            sites[0][2]
        ));
    }
    for _ in 0..80 {
        r.ls.step();
    }
    let stock = Stock::shared(&sites);
    let off = [x + 26, y, z];
    let all = [strokes(4), strokes(15)];
    for (i, s) in all.iter().enumerate() {
        *r.go[i].lock().unwrap() = Some(Go {
            src: Src::Boxes(stock.clone()),
            strokes: s.clone(),
            stand: [off[0], y, off[2] + s[0].feet[1]],
            off,
            sites: sites.clone(),
        });
    }
    let mut ok = r.run(&all, |_| {});
    for n in r.names.clone() {
        ok &= r.count(&n, "cooked_beef") >= 16 && r.count(&n, "iron_pickaxe") == 2;
    }
    // the lent box is back with the other 23
    let left: Vec<f64> = {
        let s = stock.lock().unwrap();
        let all = s.chests.iter().flat_map(|c| c.slots.values());
        all.flat_map(|s| s.holds.iter().map(|h| h.1)).collect()
    };
    eprintln!("boxes left in the chests: {left:?}");
    ok &= left == [23.0];
    let st: Vec<Stats> = r.talk.iter().map(|k| k.lock().unwrap().stats).collect();
    let sum = |f: fn(&Stats) -> u32| st.iter().map(f).sum::<u32>();
    println!(
        "SWEEP-KIT bots={} trips={} empty={} refills={} items_ok={}",
        st.len(),
        sum(|s| s.trips),
        sum(|s| s.empty),
        sum(|s| s.refills),
        if ok { "yes" } else { "no" }
    );
    assert!(ok, "every pack count right after every refill");
    assert_eq!(sum(|s| s.empty), 0);
    assert!(st.iter().all(|s| s.trips == 1 && s.refills == 3), "{st:?}");
}

#[test]
fn sweep_kit_given_fills_the_pack_by_rcon_on_the_simulator() {
    let Some(mut r) = Rig::new("given-sim:25565", &["Kg0"]) else {
        return;
    };
    let (tx, rx): (Sender<(String, Sender<Reply>)>, Receiver<_>) = channel();
    let [x, y, z] = r.at;
    let off = [x + 26, y, z];
    let all = [strokes(4)];
    *r.go[0].lock().unwrap() = Some(Go {
        src: Src::Given(Arc::new(RconLink::direct(tx))),
        strokes: all[0].clone(),
        stand: [off[0], y, off[2] + 4],
        off,
        sites: Vec::new(),
    });
    let mut n = 0;
    let ok = r.run(&all, |ls| {
        while let Ok((cmd, back)) = rx.try_recv() {
            n += 1;
            let _ = back.send(Ok(ls.front.rcon(&cmd)));
        }
    });
    assert!(ok, "every pack count right after every refill");
    assert_eq!(n, 2 + 3 * 4, "food, pickaxes and four kinds per stroke");
    let log = r.log.lock().unwrap();
    assert!(
        log.iter().filter(|l| l.starts_with("[kit] given")).count() == 1 + 3,
        "{log:?}"
    );
}
