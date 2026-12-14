//! Placement on the way (TASK-20261214-099, docs/proposed/sim-real/unit-099-onway.md; owner: "ordinary players place blocks while moving").
//!
//! While `work` walks or climbs to a claim's stance, every tick of the mover's walk (`walk_to`, `climb_to`) calls [`tick`] through the
//! hooks' `walk_tick`. It may click ONE cell of the bot's own claim that is ready now: a `place` task whose cell is empty, whose block the
//! eye where the body is this tick reaches (place.rs `ways` from that eye, REACH 4.4 to the hit point, a free ray onto the clicked face),
//! with the item in the pack, no sneak, lean or under-the-feet click, no property a later click must set, not in a body, not on the bot's
//! own route or another bot's, and none of the batch loop's refusals (own pillar, shut in, closes in, room, shape items, beds, doors).
//! The click goes out in the same tick's input frame: the rotation the click needs as a look packet, the use packet, the swing, and the
//! rotation the walk had (so the walk's own steering and its next movement packet are untouched); a held-item swap is undone the same tick.
//! Nothing is recorded as done: the cell stays in the claim, and the stance's batch loop finds it built (`S::matches`, reported ok by the
//! usual path) or, when the server did not take it, places it as before. Counters: `onwayClick`, `onwayTook`, `onwayMiss` in the job's stats.
//! On by default since the simulated CI comparison of 2026-12-14 (unit-099-onway.md); `BUILD_ONWAY=0` turns it off (the hook is not even armed
//! then: the old behaviour, byte for byte).

use super::bot as B;
use super::hooks::{Bw, DriveHooks};
use super::pure;
use crate::bot::Bot;
use crate::build::drive::stat_add;
use crate::build::ledger::Cell;
use crate::build::mover::bot_world;
use crate::build::place;
use crate::build::state::{self as S, St};
use crate::build::task::{Kind, Task};
use crate::proto::v767::{play_s, types};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

/// Placement on the way is on unless `BUILD_ONWAY=0`.
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("BUILD_ONWAY").ok().as_deref() != Some("0"))
}

/// Ray tests (`ways` calls) per tick at most: the host's CPU is the limit above 12 bots.
const TRIES: usize = 3;
/// A click not seen in the world after this long (ms) is given up (the batch loop places the cell as before).
const PENDING_MS: f64 = 1500.0;

struct Pending {
    c: Cell,
    want: St,
    at: f64,
}

#[derive(Default)]
struct Walk {
    tasks: Vec<Task>,
    pending: Vec<Pending>,
}

/// The armed walks by bot name (bot names are unique in one host).
fn walks() -> std::sync::MutexGuard<'static, HashMap<String, Walk>> {
    static W: OnceLock<Mutex<HashMap<String, Walk>>> = OnceLock::new();
    W.get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Arms the hook for the walk to a claim's stance: its place tasks are the candidates.
pub fn arm(name: &str, tasks: &[Task]) {
    if !on() {
        return;
    }
    let tasks: Vec<Task> = tasks
        .iter()
        .filter(|t| t.kind == Kind::Place)
        .cloned()
        .collect();
    walks().entry(name.to_string()).or_default().tasks = tasks;
}

/// Ends the walk: no more clicks; what is still pending is left to the batch loop (and counted on the next walk's ticks).
pub fn disarm(name: &str) {
    if !on() {
        return;
    }
    if let Some(w) = walks().get_mut(name) {
        w.tasks.clear();
    }
}

/// Items placed as two blocks or with a later click: not on the way.
fn odd_item(item: &str) -> bool {
    item.ends_with("_bed")
        || item.ends_with("_door")
        || item.contains("bucket")
        || item == "redstone"
        || pure::connects(item)
}

/// The route cells (floor, feet, head) of every bot's planned way; `routes` holds their floors.
fn on_routes(job: &crate::build::job::BuildJob, c: Cell) -> bool {
    job.f.routes.values().any(|(floors, _)| {
        floors.contains(&c)
            || floors.contains(&(c.0, c.1 - 1, c.2))
            || floors.contains(&(c.0, c.1 - 2, c.2))
    })
}

/// One tick of the walk (the bot locked by the mover; `seq` its block_place sequence).
pub fn tick(h: &DriveHooks, bot: &mut Bot, seq: &mut i32) {
    let mut ws = walks();
    let Some(w) = ws.get_mut(&h.name) else {
        return;
    };
    let now = bot.act.at.wall;
    // the server's answers to earlier clicks
    if !w.pending.is_empty() {
        let mut took = 0.0;
        let mut miss = 0.0;
        w.pending.retain(|p| {
            if B::seen(bot, p.c).is_some_and(|have| S::matches(&p.want, &have)) {
                took += 1.0;
                return false;
            }
            if now - p.at > PENDING_MS {
                miss += 1.0;
                return false;
            }
            true
        });
        if took + miss > 0.0 {
            let mut job = h.crew.job();
            if took > 0.0 {
                stat_add(&mut job, "onwayTook", took);
            }
            if miss > 0.0 {
                stat_add(&mut job, "onwayMiss", miss);
            }
        }
    }
    if w.tasks.is_empty() || !B::has_entity(bot) || bot.act.body.controls.sneak {
        return;
    }
    let pos = B::pos(bot);
    let eh = bot.act.body.eye_height;
    let eye = [
        pos[0],
        pos[1] + if eh != 0.0 { eh } else { place::EYE },
        pos[2],
    ];
    let pend: HashSet<Cell> = w.pending.iter().map(|p| p.c).collect();
    // nearest first, prefiltered by distance to the cell's centre
    let mut cand: Vec<(f64, usize)> = w
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| !pend.contains(&(t.x, t.y, t.z)))
        .filter_map(|(i, t)| {
            let d = [
                f64::from(t.x) + 0.5 - eye[0],
                f64::from(t.y) + 0.5 - eye[1],
                f64::from(t.z) + 0.5 - eye[2],
            ];
            let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            (d2 <= (place::REACH + 0.9) * (place::REACH + 0.9)).then_some((d2, i))
        })
        .collect();
    if cand.is_empty() {
        return;
    }
    cand.sort_by(|a, b| a.0.total_cmp(&b.0));
    let me = B::feet(bot);
    let bodies = B::bodies(bot);
    let mut tries = 0;
    let mut chosen: Option<(usize, place::Way, String, St)> = None;
    let mut built: Vec<usize> = Vec::new();
    for (_, i) in cand {
        if tries >= TRIES {
            break;
        }
        let tk = &w.tasks[i];
        let c = (tk.x, tk.y, tk.z);
        let Some(have) = B::seen(bot, c) else {
            continue;
        };
        let job = h.crew.job();
        if !job.claims.get(&tk.k).is_some_and(|n| *n == h.name) {
            built.push(i);
            continue;
        }
        let want = job.want(tk);
        if S::matches(&want, &have) {
            built.push(i);
            continue;
        }
        if !(S::is_air(&have.name) || crate::build::survey::replaceable(&have.name))
            || have.name == "water"
            || have.name == "lava"
        {
            continue;
        }
        let wn = S::bare(&want.name).to_string();
        if S::is_fluid(&wn)
            || !S::decided_props(&wn, &want.props)
                .iter()
                .all(|(k, _)| place::placed(k))
        {
            continue;
        }
        let Some(rr) = job.recipe(tk) else { continue };
        if rr.room.is_some() {
            continue;
        }
        let item = rr.item.clone().unwrap_or_default();
        if item.is_empty() || odd_item(&item) || odd_item(&wn) {
            continue;
        }
        if crate::build::mover::count_of(bot, &item) < 1.0 {
            continue;
        }
        if pure::body_in(&bodies, c) || on_routes(&job, c) {
            continue;
        }
        let mine_p = |y: i32| {
            job.f
                .ledger
                .get((tk.x, y, tk.z))
                .is_some_and(|e| *e.by == *h.name && &*e.how == "pillar" && e.released.is_none())
        };
        if mine_p(tk.y) || mine_p(tk.y - 1) || mine_p(tk.y - 2) {
            continue;
        }
        let crew = B::crew_at(bot, &|n| job.bots.has(&n.to_string()));
        let bx = pure::Bx {
            x: job.t.bx[0],
            y: job.t.bx[1],
            z: job.t.bx[2],
            sx: job.t.size[0],
            sy: job.t.size[1],
            sz: job.t.size[2],
        };
        drop(job);
        tries += 1;
        let way = {
            let world = place::BotWorld::new(Bw(bot_world(bot)), &bot.kit.reg);
            let o = place::WaysOpts {
                max: 1,
                no_under: true,
                eye: Some(eye),
                ..place::WaysOpts::default()
            };
            place::ways(
                &world,
                [c.0, c.1, c.2],
                &want,
                &item,
                &[place::Station::at([me.0, me.1, me.2])],
                &o,
            )
            .into_iter()
            .next()
        };
        let Some(way) = way else { continue };
        if way.sneak || way.lean.is_some() || way.under {
            continue;
        }
        {
            let mut l = B::BotLook::new(bot);
            let shut = pure::shuts_in_at(&mut l, me, c)
                || crew.iter().any(|q| {
                    pure::shuts_in_at(
                        &mut l,
                        (
                            q[0].floor() as i32,
                            (q[1] + 0.16).floor() as i32,
                            q[2].floor() as i32,
                        ),
                        c,
                    )
                });
            if shut || pure::closes_in(&mut l, bx, me, &crew, c) {
                continue;
            }
        }
        chosen = Some((i, way, item, want));
        break;
    }
    // cells built meanwhile (by anyone) or no longer this bot's: no more candidates
    if !built.is_empty() {
        let mut k = 0;
        w.tasks.retain(|_| {
            let keep = !built.contains(&k);
            k += 1;
            keep
        });
        if let Some(ch) = chosen.as_mut() {
            ch.0 -= built.iter().filter(|&&b| b < ch.0).count();
        }
    }
    let Some((i, way, item, want)) = chosen else {
        return;
    };
    // the item into the hand (undone after the click, so the mover's own steps keep what they hold)
    let before = bot.inv.held().map(|it| it.name.to_string());
    if before.as_deref() != Some(item.as_str()) && !hold(bot, &item) {
        return;
    }
    let aim = place::aim_of(way.look);
    let ls = *bot.act.body.last_sent();
    let og = bot.act.body.entity.on_ground;
    bot.out.push(play_s::Packet::Look(play_s::Look {
        yaw: crate::act::conv::to_notchian_yaw(aim.yaw) as f32,
        pitch: crate::act::conv::to_notchian_pitch(aim.pitch) as f32,
        on_ground: og,
    }));
    *seq += 1;
    let cur = [
        way.hit[0] - f64::from(way.n[0]),
        way.hit[1] - f64::from(way.n[1]),
        way.hit[2] - f64::from(way.n[2]),
    ];
    bot.out.push(play_s::Packet::BlockPlace(play_s::BlockPlace {
        hand: 0,
        location: types::Position {
            x: way.n[0],
            y: way.n[1],
            z: way.n[2],
        },
        direction: crate::build::mover::sight::face_num(way.face),
        cursor_x: cur[0] as f32,
        cursor_y: cur[1] as f32,
        cursor_z: cur[2] as f32,
        inside_block: false,
        sequence: *seq,
    }));
    bot.swing_arm();
    bot.out.push(play_s::Packet::Look(play_s::Look {
        yaw: ls.yaw as f32,
        pitch: ls.pitch as f32,
        on_ground: og,
    }));
    if let Some(b) = before {
        if b != item {
            hold(bot, &b);
        }
    }
    let tk = w.tasks.remove(i);
    w.pending.push(Pending {
        c: (tk.x, tk.y, tk.z),
        want,
        at: now,
    });
    stat_add(&mut h.crew.job(), "onwayClick", 1.0);
}

/// move.js `hold(item)` without the await (the mover's [`crate::build::mover::Mover::hold`]).
fn hold(bot: &mut Bot, item: &str) -> bool {
    let Some(slot) = bot
        .inv
        .inventory
        .items()
        .iter()
        .find(|(_, i)| &*i.name == item)
        .map(|(s, _)| *s as i64)
    else {
        return false;
    };
    if bot.inv_op(|inv, out| inv.equip(slot, "hand", out)).is_err() {
        return false;
    }
    bot.inv.held().is_some_and(|h| &*h.name == item)
}
