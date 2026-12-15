//! act::rush on the in-process simulator (TASK-20261215-100): one survival bot runs four lanes and places while it runs; every cell is read
//! back from the server with its properties. (a) a floor strip 5 x 64 laid ahead of the body in the air, four blocks in turn; (b) a wall 3
//! high beside the lane, with a low ceiling over a part of it; (c) a lane of observers facing across and one facing up; (d) droppers against
//! droppers. Prints `RUSH <case> cells= right= ticks=`. Skipped without AIPBOT_SIM_WORLD (scripts/pc/rust.sh sets it).

use aipbot::act::rush::{Axis, Counts, Rush, RushState, Use};
use aipbot::bot::{At, Bot, Kit, Link, Options};
use aipbot::client::Shared;
use aipbot::data::Registry;
use aipbot::host::sched::Brain;
use aipbot::host::sim::{Lockstep, WorldOpts};
use aipbot::proto::json::Json;
use std::sync::{Arc, Mutex};

const LEN: i32 = 64;
/// A use is offered when its cell's near side is this close along the lane (from the position the server knows).
const LEAD: f64 = 4.2;
/// Uses per tick at most.
const PER_TICK: usize = 10;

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

/// One lane: the motor, its uses in running order, and what the run showed.
struct Run {
    rush: Rush,
    uses: Vec<Use>,
    next: usize,
    /// (uses of a slot after which it is refilled, where the next stack lies): a number-key swap out of the inventory
    refill: Option<(usize, i16)>,
    used: [usize; 9],
    warm: bool,
    from: Option<[f64; 3]>,
    ticks: u32,
    off: f64,
    most: u64,
    opened: bool,
    blocked: Vec<String>,
    stops: u64,
    done: Option<(RushState, Counts)>,
}

struct RushBrain {
    run: Arc<Mutex<Option<Run>>>,
    seen: u64,
    seq: i32,
}

impl Brain for RushBrain {
    fn tick(&mut self, bot: &mut Bot, _at: At, _ticked: bool) -> bool {
        if bot.stats.stepped == self.seen {
            return false;
        }
        self.seen = bot.stats.stepped;
        let mut g = self.run.lock().unwrap();
        let Some(r) = g.as_mut().filter(|r| r.done.is_none()) else {
            return false;
        };
        let pos = bot.act.body.entity.pos;
        let from = *r.from.get_or_insert(pos);
        if r.ticks > 0 || pos != from {
            r.ticks += 1;
        }
        r.off = r.off.max(r.rush.off_centre(bot).abs());
        r.opened |= bot.inv.window().is_some();
        // the first tick only reports the look the first uses' head yaw needs
        let mut batch = Vec::new();
        let x = bot.act.body.last_sent().x;
        while r.warm && batch.len() < PER_TICK {
            let Some(u) = r.uses.get(r.next) else { break };
            if f64::from(u.cell[0]) - x > LEAD {
                break;
            }
            let s = usize::from(u.slot);
            if let Some((n, slot)) = r.refill {
                if r.used[s] == n {
                    if !batch.is_empty() {
                        break;
                    }
                    bot.click(slot + s as i16, s as i8, 2).expect("refill");
                    r.used[s] = 0;
                }
            }
            r.used[s] += 1;
            batch.push(*u);
            r.next += 1;
        }
        r.warm = true;
        let sent = r.rush.counts.sent;
        let st = r.rush.tick(bot, &batch, &mut self.seq);
        r.most = r.most.max(r.rush.counts.sent - sent);
        if let RushState::Blocked(w) = st {
            r.blocked.push(format!("{w:?} at {pos:?}"));
        }
        let all = r.next == r.uses.len();
        if st == RushState::Fell || r.ticks > 1000 || (st == RushState::Arrived && all) {
            r.rush.finish(bot);
            r.stops = bot.act.body.guard.as_ref().map_or(0, |g| g.stops);
            r.done = Some((st, r.rush.counts));
        }
        false
    }
}

#[test]
fn rush_places_at_running_speed_on_the_simulator() {
    let Some((region, spawn, cap)) = env() else {
        eprintln!("rush_sim: no AIPBOT_SIM_WORLD / AIPBOT_SIM_CAPTURE: skipped");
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
        "rush-sim:25565".into(),
    ];
    let (wo, _) = WorldOpts::parse(&a).expect("world options");
    let reg = Arc::new(Registry::try_vanilla().expect("registry"));
    let kit = Arc::new(Kit::new(reg.clone()).expect("kit"));
    let shared = Arc::new(Shared::with_vanilla(reg.clone()));
    let front = wo.open(reg.clone()).expect("sim world");
    let mut ls = Lockstep::new(front);
    let name = "Ru0";
    let bot = Bot::connect(
        shared,
        kit,
        1,
        Link::offline(&wo.addr, name),
        Options::default(),
        ls.clocks.real(),
    )
    .expect("connect");
    let run: Arc<Mutex<Option<Run>>> = Arc::default();
    ls.add(
        bot,
        Box::new(RushBrain {
            run: run.clone(),
            seen: 0,
            seq: 0,
        }),
    );
    let mut settle = 0;
    while ls.front.players() < 1 && settle < 400 {
        ls.step();
        settle += 1;
    }
    assert_eq!(ls.front.players(), 1, "the bot joined");
    let rcon = |ls: &mut Lockstep, c: String| {
        let a = ls.front.rcon(&c);
        eprintln!("rcon {c}: {a}");
    };
    rcon(&mut ls, "difficulty peaceful".into());
    rcon(&mut ls, format!("gamemode survival {name}"));

    // a lane runs along +x from a platform of 3 cells; x0 is the first cell of its 64
    let x0 = spawn[0].floor() as i32 - 32;
    let y = spawn[1].floor() as i32 + 40;
    let state = |b: &str, props: &[(&str, &str)]| {
        let id = reg.block_id(b).expect("block");
        reg.state_from_properties(id, props).expect("state")
    };
    let mut failed = Vec::new();
    for (i, case) in ["a", "b", "c", "d"].into_iter().enumerate() {
        let z = spawn[2].floor() as i32 - 24 + 16 * i as i32;
        let x1 = x0 + LEN - 1;
        let mut rush = Rush::new(Axis::X, 1, z, y, x1, case != "d");
        let mut uses = Vec::new();
        let stacks: Vec<&str>;
        let mut refill = None;
        let mut build = vec![
            format!(
                "tp {name} {} {y} {}",
                f64::from(x0) - 1.5,
                f64::from(z) + 0.5
            ),
            format!("clear {name}"),
            format!(
                "fill {} {} {} {} {} {} minecraft:air",
                x0 - 4,
                y - 4,
                z - 4,
                x1 + 4,
                y + 5,
                z + 4
            ),
            format!(
                "fill {} {} {} {} {} {} minecraft:smooth_stone",
                x0 - 3,
                y - 1,
                z - 2,
                if case == "a" { x0 - 1 } else { x1 },
                y - 1,
                z + 2
            ),
        ];
        for k in 0..LEN {
            let x = x0 + k;
            let mut add = |cell, face, yaw, pitch, slot, state| {
                uses.push(Use {
                    cell,
                    face,
                    cursor: [0.5, 0.5, 0.5],
                    yaw,
                    pitch,
                    slot,
                    state,
                })
            };
            match case {
                "a" => {
                    let b = ["stone", "oak_planks", "cobblestone", "bricks"];
                    let s = (k % 4) as usize;
                    for dz in [0, -1, 1, -2, 2] {
                        add(
                            [x, y - 1, z + dz],
                            1,
                            -90.0,
                            60.0,
                            s as u8,
                            state(b[s], &[]),
                        );
                    }
                }
                "b" => {
                    let b = ["stone", "oak_planks", "bricks"];
                    for (s, b) in b.into_iter().enumerate() {
                        let c = [x, y + s as i32, z + 1];
                        add(c, 1, -90.0, 0.0, s as u8, state(b, &[]));
                    }
                }
                // looking south (+z), across the lane: one faces where the player looks, the other up by its pitch alone
                "c" => {
                    let f = |f| state("observer", &[("facing", f), ("powered", "false")]);
                    add([x, y, z + 1], 3, 0.0, 0.0, 0, f("south"));
                    add([x, y, z - 1], 1, 0.0, -90.0, 1, f("up"));
                }
                // looking south: the dropper faces the player; clicked "on" the side of its neighbour
                _ => {
                    let s = state("dropper", &[("facing", "north"), ("triggered", "false")]);
                    add([x, y, z + 1], 5, 0.0, 0.0, 0, s);
                    add([x, y + 1, z + 1], 1, 0.0, 0.0, 1, s);
                }
            }
        }
        match case {
            "a" => {
                let b = ["stone", "oak_planks", "cobblestone", "bricks"];
                stacks = b.into_iter().chain(b).collect();
                // 80 of each: after 60 the second stack, which lies in hotbar slots 4..7, comes into the slot
                refill = Some((60, 40));
            }
            "b" => {
                stacks = vec!["stone", "oak_planks", "bricks"];
                build.push(format!(
                    "fill {} {} {z} {} {} {z} minecraft:glass",
                    x0 + 28,
                    y + 2,
                    x0 + 36,
                    y + 2
                ));
            }
            "c" => {
                stacks = vec!["observer"; 2];
                rush.held = (0.0, 0.0);
            }
            _ => {
                stacks = vec!["dropper"; 2];
                rush.held = (0.0, 0.0);
            }
        }
        // the floor first under a bot in the air, then the bot onto it
        for c in build.iter().skip(2).chain(&build[..2]) {
            rcon(&mut ls, c.clone());
        }
        for b in &stacks {
            rcon(&mut ls, format!("give {name} minecraft:{b} 64"));
        }
        for _ in 0..60 {
            ls.step();
        }
        let cells = uses.clone();
        *run.lock().unwrap() = Some(Run {
            rush,
            uses,
            next: 0,
            refill,
            used: [0; 9],
            warm: false,
            from: None,
            ticks: 0,
            off: 0.0,
            most: 0,
            opened: false,
            blocked: Vec::new(),
            stops: 0,
            done: None,
        });
        let mut t = 0;
        while run.lock().unwrap().as_ref().unwrap().done.is_none() && t < 1200 {
            ls.step();
            t += 1;
        }
        // the observers' pulses end
        for _ in 0..20 {
            ls.step();
        }
        let r = run.lock().unwrap().take().unwrap();
        let mut right = 0;
        for u in &cells {
            let props: Vec<String> = reg
                .state_properties(u.state)
                .unwrap_or_default()
                .iter()
                .map(|(k, v)| format!("{k}={}", v.text()))
                .collect();
            let [cx, cy, cz] = u.cell;
            let c = format!(
                "execute if block {cx} {cy} {cz} minecraft:{}[{}]",
                reg.state_name(u.state),
                props.join(",")
            );
            let a = ls.front.rcon(&c);
            if a.starts_with("Test passed") {
                right += 1;
            } else if cells.len() - right < 4 {
                eprintln!("wrong: {c}: {a}");
            }
        }
        println!(
            "RUSH {case} cells={} right={right} ticks={}",
            cells.len(),
            r.ticks
        );
        eprintln!(
            "  end {:?} most per tick {} off centre {:.3} guard stops {} blocked {:?}",
            r.done, r.most, r.off, r.stops, r.blocked
        );
        let n = cells.len() as u64;
        let ok = right == cells.len()
            && r.done
                == Some((
                    RushState::Arrived,
                    Counts {
                        sent: n,
                        ..Counts::default()
                    },
                ))
            && r.blocked.is_empty()
            && r.off <= 0.15
            && r.stops == 0
            && !r.opened
            && (case != "a" || r.ticks <= 240);
        if !ok {
            failed.push(case);
        }
    }
    assert!(failed.is_empty(), "failed: {failed:?}");
}
