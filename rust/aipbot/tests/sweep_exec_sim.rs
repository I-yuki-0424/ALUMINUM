//! The sweep executor (rust/aipbot/src/build/sweep/{exec,crew}.rs, TASK-20261215-100) on the in-process simulator: a cross-section 7 wide and
//! 5 high, 64 long, in the air, from strokes written by hand in the text format: the floor laid ahead of the body, two walls, a lane of
//! droppers, one of observers facing across, one of sticky pistons facing up, one of four blocks in turn. First one bot, then two with an
//! `After` gap. Survival, items given by RCON; every cell is read back from the server with its properties. Prints
//! `SWEEP-EXEC bots= cells= right= ticks= per_bot_min=` (ticks: first click to last click). Skipped without AIPBOT_SIM_WORLD
//! (scripts/pc/rust.sh sets it).

use aipbot::bot::{At, Bot, Kit, Link, Options};
use aipbot::build::mover::Mover;
use aipbot::build::state::decided_props;
use aipbot::build::sweep::crew::{self, Board};
use aipbot::build::sweep::exec::Travel;
use aipbot::build::sweep::text;
use aipbot::client::Shared;
use aipbot::data::Registry;
use aipbot::host::sched::Brain;
use aipbot::host::sim::{Lockstep, WorldOpts};
use aipbot::proto::json::Json;
use aipbot::skills::exec::Task;
use aipbot::skills::runner::Cancel;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};

const LEN: i32 = 64;
/// Blocks per bot-minute that must be reached.
const WANT: f64 = 400.0;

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

/// One bot: waits for the board, then runs strokes until none is left.
struct SweepBrain {
    name: String,
    go: Arc<Mutex<Option<Arc<Board>>>>,
    task: Option<Task<()>>,
    seen: u64,
    ended: Arc<Mutex<Vec<String>>>,
}

impl Brain for SweepBrain {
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
            if let Some(board) = self.go.lock().unwrap().clone() {
                let (ended, name) = (self.ended.clone(), self.name.clone());
                self.task = Some(Task::new(bot, move |io| {
                    Box::pin(async move {
                        let mut mv = Mover::new(io, Travel);
                        let r = crew::run(&board, &name, &mut mv, &Cancel::default()).await;
                        ended.lock().unwrap().push(format!("{name}: {r}"));
                    })
                }));
            }
        }
        if let Some(t) = self.task.as_mut() {
            t.run_turns(bot, 64);
        }
    }
}

/// The strokes: floor, walls, the four lanes of machines. With two bots the walls follow the floor 8 cells behind on a lane of their own, and
/// the machines are run back on a third lane while the walls still go up at the other end.
fn strokes(bots: usize) -> String {
    let end = LEN - 1;
    let mut o = format!("AIPSWEEP 1\nsize {LEN} 5 7\nbots {bots}\ntemp dirt\n");
    // the floor, the running lane first
    o += &format!("stroke 1 0 0 X 1 0 {end} 1 3 1 1 own 1 1 7 0\nitems stone\nstate stone -\n");
    for c in [3, 2, 4, 1, 5, 0, 6] {
        o += &format!("click 0 4 0 {c} 0 0 1 0.5 1 0.5 -90 40 0 -1,0,0\n");
    }
    // both walls, 4 high
    let (dir, from, to, lane, after) = match bots {
        1 => (-1, end, 0, 3, "1 -"),
        _ => (1, 0, end, 2, "1 8"),
    };
    o += &format!(
        "stroke 2 0 1 X {dir} {from} {to} 1 {lane} 1 1 built 2 2 8 1\nitems stone oak_planks\n\
state stone -\nstate oak_planks -\nafter {after}\n"
    );
    for y in 1..5 {
        for (item, c, z) in [(0, 0, 1), (1, 6, 0)] {
            o += &format!("click 0 2 {y} {c} {item} {item} 1 0.5 0 {z} 0 20 0 0,-1,0\n");
        }
    }
    // droppers against the far wall, sticky pistons up on them, observers watching the near wall, four blocks in turn on those
    let (dir, from, to, lane, after) = match bots {
        1 => (1, 0, end, 3, "2 -"),
        _ => (-1, end, 0, 4, "1 -"),
    };
    o += &format!(
        "stroke 3 0 2 X {dir} {from} {to} 1 {lane} 1 4 built 7 7 16 1\n\
items dropper sticky_piston observer bricks cobblestone oak_planks stone\n\
state dropper facing=north;triggered=false\nstate sticky_piston extended=false;facing=up\n\
state observer facing=north;powered=false\nstate bricks -\nstate cobblestone -\nstate oak_planks -\nstate stone -\n\
after {after}\n"
    );
    for phase in 0..4 {
        let k = 3 + phase;
        o += &format!("click {phase} 2 1 5 0 0 1 0.5 0 0 0 0 1 0,-1,0\n");
        o += &format!("click {phase} 2 2 5 1 1 1 0.5 0 0 0 90 1 0,-1,0\n");
        o += &format!("click {phase} 2 1 1 2 2 1 0.5 0 1 180 0 1 0,-1,0\n");
        o += &format!("click {phase} 2 2 1 {k} {k} 1 0.5 0 1 180 20 0 0,-1,0\n");
    }
    // region A1's faults: a repeater's delay set in passing, a comparator on a composter (one bot: an idle one would stand in the way)
    if bots == 1 {
        o += &format!(
        "stroke 4 0 3 X 1 0 {end} 1 4 0 1 built 3 3 3 1\nitems repeater composter comparator\n\
state repeater delay=3;facing=south\nstate composter level=0\nstate comparator facing=south;mode=compare\nafter 3 -\n\
click 0 1 1 3 0 0 1 0.5 0.5 0.5 180 0 0 0,-1,0\nclick 0 2 1 2 1 1 1 0.5 0.5 0.5 180 0 0 0,-1,0\n\
click 0 0 2 2 2 2 1 0.5 0.5 0.5 180 0 0 0,-1,0\n"
    );
    }
    o + "end\n"
}

fn case(bots: usize) -> Result<(), String> {
    let Some((region, spawn, cap)) = env() else {
        eprintln!("sweep_exec_sim: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE: skipped");
        return Ok(());
    };
    let a: Vec<String> = vec![
        "--regions".into(),
        region,
        "--spawn".into(),
        format!("{},{},{}", spawn[0], spawn[1], spawn[2]),
        "--capture".into(),
        cap,
        "--addr".into(),
        format!("sweep-sim-{bots}:25565"),
    ];
    let (wo, _) = WorldOpts::parse(&a).expect("world options");
    let reg = Arc::new(Registry::try_vanilla().expect("registry"));
    let kit = Arc::new(Kit::new(reg.clone()).expect("kit"));
    let shared = Arc::new(Shared::with_vanilla(reg.clone()));
    let mut ls = Lockstep::new(wo.open(reg).expect("sim world"));
    let names: Vec<String> = (0..bots).map(|i| format!("Sw{i}")).collect();
    let go: Arc<Mutex<Option<Arc<Board>>>> = Arc::default();
    let ended: Arc<Mutex<Vec<String>>> = Arc::default();
    for (i, name) in names.iter().enumerate() {
        let bot = Bot::connect(
            shared.clone(),
            kit.clone(),
            i as u32 + 1,
            Link::offline(&wo.addr, name),
            Options::default(),
            ls.clocks.real(),
        )
        .expect("connect");
        ls.add(
            bot,
            Box::new(SweepBrain {
                name: name.clone(),
                go: go.clone(),
                task: None,
                seen: 0,
                ended: ended.clone(),
            }),
        );
    }
    let mut settle = 0;
    while ls.front.players() < bots && settle < 400 {
        ls.step();
        settle += 1;
    }
    assert_eq!(ls.front.players(), bots, "the bots joined");

    let off = [
        spawn[0].floor() as i32 - LEN / 2,
        spawn[1].floor() as i32 + 40,
        spawn[2].floor() as i32 - 3,
    ];
    let [x, y, z] = off;
    let mut cmds = vec![
        "difficulty peaceful".to_string(),
        format!(
            "fill {} {} {} {} {} {} minecraft:air",
            x - 6,
            y - 2,
            z - 2,
            x + LEN + 4,
            y + 7,
            z + 8
        ),
        // the platform the floor starts from
        format!(
            "fill {} {y} {z} {} {y} {} minecraft:smooth_stone",
            x - 5,
            x - 1,
            z + 6
        ),
    ];
    for (i, n) in names.iter().enumerate() {
        cmds.push(format!("gamemode survival {n}"));
        cmds.push(format!("clear {n}"));
        cmds.push(format!(
            "tp {n} {} {} {}",
            f64::from(x) - 2.5,
            y + 1,
            f64::from(z) + 2.5 + i as f64 * 2.0
        ));
        for (item, stacks) in [
            ("stone", 12),
            ("oak_planks", 5),
            ("dropper", 1),
            ("sticky_piston", 1),
            ("observer", 1),
            ("bricks", 1),
            ("cobblestone", 1),
            ("repeater", 1),
            ("composter", 1),
            ("comparator", 1),
        ] {
            for _ in 0..stacks {
                cmds.push(format!("give {n} minecraft:{item} 64"));
            }
        }
    }
    for c in cmds {
        let a = ls.front.rcon(&c);
        if !c.starts_with("give") {
            eprintln!("rcon {c}: {a}");
        }
    }
    for _ in 0..60 {
        ls.step();
    }
    let plan = text::read(&strokes(bots)).expect("plan");
    let board = Arc::new(Board::new(plan, off, names));
    *go.lock().unwrap() = Some(board.clone());
    let mut t = 0;
    while ended.lock().unwrap().len() < bots && t < 6000 {
        ls.step();
        t += 1;
    }
    // the observers' pulses end
    for _ in 0..20 {
        ls.step();
    }

    // what must stand, worked out here from the strokes' text form; read from the server
    let mut want: BTreeMap<[i32; 3], String> = BTreeMap::new();
    for s in &board.plan.strokes {
        for p in 0..LEN {
            for k in &s.clicks {
                if p % i32::from(s.period) == i32::from(k.phase) {
                    let st = &s.states[usize::from(k.state)];
                    let props: Vec<String> = decided_props(&st.name, &st.props)
                        .iter()
                        .map(|(k, v)| format!("{k}={v}"))
                        .collect();
                    let b = format!("minecraft:{}[{}]", st.name, props.join(","));
                    assert!(want.insert([x + p, y + k.y, z + k.c], b).is_none());
                }
            }
        }
    }
    let mut right = 0;
    let mut shown = 0;
    for ([cx, cy, cz], b) in &want {
        let c = format!("execute if block {cx} {cy} {cz} {b}");
        let a = ls.front.rcon(&c);
        if a.starts_with("Test passed") {
            right += 1;
        } else if shown < 8 {
            shown += 1;
            eprintln!("wrong: {c}: {a}");
        }
    }
    let st = &board.stats;
    let ms = st
        .last_ms
        .load(Relaxed)
        .saturating_sub(st.first_ms.load(Relaxed));
    let per = f64::from(right) / bots as f64 / (ms.max(1) as f64 / 60_000.0);
    println!(
        "SWEEP-EXEC bots={bots} cells={} right={right} ticks={} per_bot_min={per:.0}",
        want.len(),
        ms / 50
    );
    let ends = ended.lock().unwrap().clone();
    eprintln!("  {ends:?} after {t} ticks; {:?}", st.all());
    let rest = board.rest();
    eprintln!("  rest {} {:?}", rest.len(), &rest[..rest.len().min(8)]);
    if right as usize != want.len() {
        return Err(format!(
            "{bots} bots: {right} of {} cells right",
            want.len()
        ));
    }
    if ends.len() != bots || ends.iter().any(|e| !e.ends_with(": finished")) {
        return Err(format!("{bots} bots ended {ends:?}"));
    }
    if per < WANT || st.dropped.load(Relaxed) > 0 || !rest.is_empty() {
        return Err(format!(
            "{bots} bots: {per:.0} per bot-minute, {:?}",
            st.all()
        ));
    }
    Ok(())
}

#[test]
fn sweep_strokes_build_at_running_speed_on_the_simulator() {
    let r: Vec<_> = [1, 2].into_iter().map(case).collect();
    assert!(r.iter().all(Result::is_ok), "{r:?}");
}
