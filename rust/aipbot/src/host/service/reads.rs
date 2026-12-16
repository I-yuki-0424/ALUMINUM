//! Reads: nearby entities and containers, survey, dimensions, range checks, bots in a number range, leaving a pit, the server's tick query
//! (the console port, unit-console-reads.md; JS: src/work/service/commands.js nearbyEntities / containersNear / survey / leavePit,
//! jobs.js botsInRange / checkRange / dimensionsList, routes/brain.js `tick query`).
//!
//! What a bot's own state is read from (its entities, its world with the planner's rules, its pack) lives on the bot's thread: those reads
//! are queued as a [`super::brain::Probe`] and answered at the bot's next pass (50 ms), beside whatever task the bot runs (a read never
//! cancels a command). `leave_pit` is an order on the bot (a [`Kind::Job`] with its own `cmd` record), so Stop ends it and the console sees
//! it in the bot's view; it answers at once with the order's id and the console waits for the result in its mirror (remote_reads.js).

use super::brain::{JobMake, JobRun, Kind, Order};
use super::proto::{args_of, get, int_in, name_arg, Error};
use super::{lock, wall, Cmd, Service};
use crate::bot::Bot;
use crate::proto::json::Json;
use crate::skills::runner::{j, js_round, Cancel, Outcome};
use crate::skills::Rules;
use crate::work::shared::read;
use crate::work::world::dimensions::{self as dims, Learned, RangeSpec};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

/// How long a read waits for the bot's next pass.
const PROBE_WAIT: Duration = Duration::from_secs(5);
/// How long the tick query waits for the server.
const RCON_WAIT: Duration = Duration::from_secs(10);
/// commands.js `nearbyEntities`: at most this many rows.
const ENTITY_ROWS: usize = 40;
/// commands.js `containersNear`: at most this many cells.
const CONTAINER_ROWS: usize = 60;

// ---- arguments -------------------------------------------------------------------------------------------------------------------------

/// A radius in blocks, 1..=64 (`lo` .. 64); absent = `default`.
fn radius_arg(v: &Json, default: i64, lo: i64) -> Result<i64, Error> {
    if v.absent() || v.is_null() {
        return Ok(default);
    }
    int_in(v, lo, 64, "radius")
}

/// Runs `f` on the bot's thread at its next pass and waits for the answer. The bot must be on the roster and online.
fn on_bot<T: Send + 'static>(
    svc: &Service,
    name: &str,
    f: impl FnOnce(&mut Bot, &Arc<Rules>) -> T + Send + 'static,
) -> Result<T, Error> {
    let ctl = {
        let g = lock(&svc.inner);
        let Some(r) = g.bots.get(name) else {
            return Err(Error::new("not_found", format!("no bot {name}")));
        };
        if r.state != "online" {
            return Err(Error::new("conflict", format!("bot {name} is {}", r.state)));
        }
        r.ctl.clone()
    };
    let (tx, rx) = channel();
    ctl.probe(Box::new(move |b, rules| {
        let _ = tx.send(f(b, rules));
    }));
    rx.recv_timeout(PROBE_WAIT)
        .map_err(|_| Error::new("unavailable", format!("bot {name} did not answer in time")))
}

// ---- entities --------------------------------------------------------------------------------------------------------------------------

/// One entity as the list reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct EntRow {
    pub id: i32,
    /// `e.name || e.type`
    pub ty: String,
    /// `e.type`
    pub kind: String,
    pub username: Option<String>,
    /// the item of an item entity
    pub item: Option<String>,
    pub pos: [f64; 3],
}

/// commands.js `nearbyEntities`: the rows within `radius` of `me`, nearest first (the rounded distance, ties in the entities' order), at
/// most [`ENTITY_ROWS`], as `{id, type, kind, username, item, dist, pos: {x, y, z}}`.
pub fn entity_list(rows: &[EntRow], me: [f64; 3], radius: f64) -> Json {
    let mut out: Vec<(f64, Json)> = Vec::new();
    for e in rows {
        let d = aipcore::jsmath::hypot([e.pos[0] - me[0], e.pos[1] - me[1], e.pos[2] - me[2]]);
        if d > radius {
            continue;
        }
        let dist = js_round(d * 10.0) / 10.0;
        let r = |v: f64| j::n(js_round(v) + 0.0);
        out.push((
            dist,
            j::o(vec![
                ("id", j::i(e.id.into())),
                ("type", j::s(&e.ty)),
                ("kind", j::s(&e.kind)),
                ("username", e.username.as_deref().map_or(Json::Null, j::s)),
                ("item", e.item.as_deref().map_or(Json::Null, j::s)),
                ("dist", j::n(dist)),
                (
                    "pos",
                    j::o(vec![
                        ("x", r(e.pos[0])),
                        ("y", r(e.pos[1])),
                        ("z", r(e.pos[2])),
                    ]),
                ),
            ]),
        ));
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    j::a(out.into_iter().take(ENTITY_ROWS).map(|x| x.1).collect())
}

/// The bot's entities (`bot.entities` order, itself left out) as rows.
fn entity_rows(bot: &Bot) -> Vec<EntRow> {
    let st = &bot.session.state;
    let reg = &bot.kit.reg;
    st.entities()
        .into_iter()
        .filter(|e| Some(e.id) != st.me)
        .map(|e| {
            let kind = e.type_name(reg).unwrap_or("").to_string();
            let ty = match e.name(reg) {
                Some(n) if !n.is_empty() => n.to_string(),
                _ => kind.clone(),
            };
            let item = e
                .dropped_item(reg)
                .and_then(|s| crate::client::inv::Item::from_wire(s, &bot.inv.items))
                .map(|i| i.name.to_string());
            EntRow {
                id: e.id,
                ty,
                kind,
                username: e.username.clone(),
                item,
                pos: e.position,
            }
        })
        .collect()
}

pub fn nearby_entities(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    let o = args_of(args, &["name", "radius"])?;
    let name = name_arg(o)?;
    let radius = radius_arg(get(o, "radius"), 32, 1)?;
    on_bot(svc, &name, move |bot, _| {
        let me = bot.act.body.entity.pos;
        entity_list(&entity_rows(bot), me, radius as f64)
    })
}

// ---- containers ------------------------------------------------------------------------------------------------------------------------

/// operator/inventory.js CONTAINER: `/(^|:|_)(chest|trapped_chest|barrel|shulker_box|hopper|dropper|dispenser|furnace|blast_furnace|smoker|brewing_stand)$/`.
pub fn container_name(n: &str) -> bool {
    const KINDS: [&str; 10] = [
        "chest",
        "trapped_chest",
        "barrel",
        "shulker_box",
        "hopper",
        "dropper",
        "dispenser",
        "furnace",
        "blast_furnace",
        "smoker",
    ];
    let hit = |k: &str| {
        n.strip_suffix(k)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with(':') || rest.ends_with('_'))
    };
    KINDS.iter().any(|k| hit(k)) || hit("brewing_stand")
}

pub fn containers_near(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    let o = args_of(args, &["name", "radius"])?;
    let name = name_arg(o)?;
    let radius = radius_arg(get(o, "radius"), 24, 1)?;
    let ws = svc.ws.clone();
    let cells = on_bot(svc, &name, move |bot, rules| {
        let me = bot.act.body.entity.pos;
        let mut w = crate::skills::world::Wv::of(bot, rules);
        let mut pred = |reg: &crate::data::Registry, s: u32| {
            container_name(crate::skills::world::state_name(reg, s))
        };
        let hits = crate::skills::world::find_states(
            &mut w,
            me,
            radius as i32,
            &mut pred,
            CONTAINER_ROWS,
            radius as i32,
        );
        let reg = w.reg;
        hits.into_iter()
            .map(|h| {
                (
                    [h.x, h.y, h.z],
                    crate::skills::world::state_name(reg, h.sid).to_string(),
                )
            })
            .collect::<Vec<_>>()
    })?;
    let sites = read(&ws.sites);
    Ok(j::a(
        cells
            .into_iter()
            .map(|(c, block)| {
                j::o(vec![
                    ("x", j::i(c[0].into())),
                    ("y", j::i(c[1].into())),
                    ("z", j::i(c[2].into())),
                    ("block", j::s(&block)),
                    (
                        "site",
                        sites
                            .at(c[0], c[1], c[2])
                            .map_or(Json::Null, |s| j::s(&s.name)),
                    ),
                ])
            })
            .collect(),
    ))
}

// ---- survey ----------------------------------------------------------------------------------------------------------------------------

pub fn survey(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    let o = args_of(args, &["name", "target", "radius"])?;
    let name = name_arg(o)?;
    let target = match get(o, "target").str() {
        Some(t) if super::operator::item_ok(t) => t.to_string(),
        _ => return Err(Error::invalid("target: a block or item name")),
    };
    let radius = radius_arg(get(o, "radius"), 32, 4)?;
    // the work env over a task of its own (gather.js `survey` reads the bot through it), run to its end at once: it never waits
    let wctx = {
        let g = lock(&svc.inner);
        match g.bots.get(&name) {
            Some(r) => svc.pit_wctx(r),
            None => return Err(Error::new("not_found", format!("no bot {name}"))),
        }
    };
    on_bot(svc, &name, move |bot, rules| {
        let rules = rules.clone();
        let mut t = crate::skills::exec::Task::new(bot, move |io| {
            Box::pin(async move {
                let env = wctx.env(io, rules, Cancel::default());
                crate::work::jobs::gather::survey(&env, &target, radius)
            })
        });
        t.run_turns(bot, 64);
        t.take().unwrap_or_else(|| {
            j::o(vec![
                ("ok", j::b(false)),
                ("why", j::s("the survey did not finish")),
            ])
        })
    })
}

// ---- dimensions and ranges -------------------------------------------------------------------------------------------------------------

/// A bot as the dimension reads see it: online, its dimension, the limits its login packet gave.
#[derive(Clone, Debug, PartialEq)]
pub struct BotDim {
    pub online: bool,
    pub dim: Option<String>,
    pub min_y: Option<i32>,
    pub height: Option<i32>,
}

/// jobs.js `_limits(dim)`: what the first online bot in `dim` has told us.
pub fn limits_of(bots: &[BotDim], dim: &str) -> Option<Learned> {
    bots.iter()
        .filter(|b| b.online && dims::canon(b.dim.as_deref()).as_deref() == Some(dim))
        .find_map(|b| {
            Some(Learned {
                min_y: f64::from(b.min_y?),
                height: f64::from(b.height?),
            })
        })
}

fn opt_bool(v: Option<bool>) -> Json {
    v.map_or(Json::Null, j::b)
}

/// jobs.js `dimensionsList`: the three vanilla dimensions, every dimension a bot is in and every dimension a tagged site stands in.
pub fn dimension_list(bots: &[BotDim], site_dims: &[String]) -> Json {
    let mut seen: Vec<(String, i64, i64)> = ["overworld", "nether", "end"]
        .iter()
        .map(|n| (n.to_string(), 0, 0))
        .collect();
    let mut add = |d: &str, bot: bool| {
        let Some(c) = dims::canon(Some(d)) else {
            return;
        };
        let i = match seen.iter().position(|s| s.0 == c) {
            Some(i) => i,
            None => {
                seen.push((c, 0, 0));
                seen.len() - 1
            }
        };
        if bot {
            seen[i].1 += 1;
        } else {
            seen[i].2 += 1;
        }
    };
    for b in bots.iter().filter(|b| b.online) {
        if let Some(d) = b.dim.as_deref().filter(|d| !d.is_empty()) {
            add(d, true);
        }
    }
    for d in site_dims {
        add(d, false);
    }
    j::o(vec![(
        "dimensions",
        j::a(
            seen.iter()
                .filter_map(|(name, nb, ns)| {
                    let p = dims::profile(name, limits_of(bots, name)).ok()?;
                    Some(j::o(vec![
                        ("name", j::s(name)),
                        ("bots", j::i(*nb)),
                        ("sites", j::i(*ns)),
                        ("known", j::b(p.known)),
                        ("minY", j::i(p.min_y.into())),
                        ("maxY", j::i(p.max_y.into())),
                        ("voidBelow", opt_bool(p.void_below)),
                        ("scale", j::i(p.scale.into())),
                    ]))
                })
                .collect(),
        ),
    )])
}

/// The bots of the roster as the dimension reads see them.
fn bot_dims(svc: &Service) -> Vec<BotDim> {
    let g = lock(&svc.inner);
    g.bots
        .values()
        .map(|r| BotDim {
            online: r.state == "online",
            dim: r.snap.dim.clone(),
            min_y: r.snap.min_y,
            height: r.snap.height,
        })
        .collect()
}

pub fn dimensions_list(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    args_of(args, &[])?;
    let bots = bot_dims(svc);
    let sites: Vec<String> = read(&svc.ws.sites)
        .list()
        .into_iter()
        .filter_map(|s| s.dim.clone())
        .filter(|d| !d.is_empty())
        .collect();
    Ok(dimension_list(&bots, &sites))
}

/// The keys of a range (jobs.js `checkRange`'s `{dim, x0, z0, x1, z1, y0?, y1?}`), closed.
const RANGE_KEYS: [&str; 7] = ["dim", "x0", "z0", "x1", "z1", "y0", "y1"];

/// A number of a range as `designate` reads it: absent = undefined, anything but a number = NaN (it is not an integer).
fn range_num(o: &[(String, Json)], k: &str) -> Option<f64> {
    let v = get(o, k);
    if v.absent() {
        return None;
    }
    Some(v.num().unwrap_or(f64::NAN))
}

/// jobs.js `checkRange(spec)` over the bots' limits: the normalised range, the dimension's limits, its centre and the same spot in the twin
/// dimension.
pub fn range_check(spec: &Json, bots: &[BotDim]) -> Result<Json, Error> {
    let o = match spec {
        Json::Obj(o) => o.as_slice(),
        _ => return Err(Error::invalid("range missing")),
    };
    args_of(spec, &RANGE_KEYS)?;
    // jobs.js `_dimSpec`: no dim, null or '' = the overworld; any other must name a dimension
    let dim = match get(o, "dim") {
        Json::Null => "overworld".to_string(),
        Json::Str(s) if s.is_empty() => "overworld".to_string(),
        Json::Str(s) => dims::need(Some(s.as_str()), s).map_err(Error::invalid)?,
        other => {
            let shown = other.to_string();
            return Err(Error::invalid(
                dims::need(None, &shown).err().unwrap_or_default(),
            ));
        }
    };
    let learned = limits_of(bots, &dim);
    let rs = RangeSpec {
        dim: Some(Some(dim.clone())),
        x0: range_num(o, "x0"),
        x1: range_num(o, "x1"),
        z0: range_num(o, "z0"),
        z1: range_num(o, "z1"),
        y0: range_num(o, "y0"),
        y1: range_num(o, "y1"),
    };
    let r = dims::designate_default(&rs, learned).map_err(Error::invalid)?;
    let p = dims::profile(&dim, learned).map_err(Error::invalid)?;
    let (cd, cx, cy, cz) = dims::centre(&r);
    let twin = match dim.as_str() {
        "overworld" => Some("nether"),
        "nether" => Some("overworld"),
        _ => None,
    };
    let twin = match twin {
        Some(t) => {
            let (x, y, z, d, exact) =
                dims::convert(f64::from(cx), f64::from(cy), f64::from(cz), &dim, t)
                    .map_err(Error::invalid)?;
            j::o(vec![
                ("x", j::n(x + 0.0)),
                ("y", j::n(y + 0.0)),
                ("z", j::n(z + 0.0)),
                ("dim", j::s(&d)),
                ("exact", j::b(exact)),
            ])
        }
        None => Json::Null,
    };
    Ok(j::o(vec![
        (
            "range",
            j::o(vec![
                ("dim", j::s(&r.dim)),
                ("x0", j::i(r.x0.into())),
                ("z0", j::i(r.z0.into())),
                ("x1", j::i(r.x1.into())),
                ("z1", j::i(r.z1.into())),
                ("y0", j::i(r.y0.into())),
                ("y1", j::i(r.y1.into())),
                (
                    "warnings",
                    j::a(r.warnings.iter().map(|w| j::s(w)).collect()),
                ),
            ]),
        ),
        (
            "limits",
            j::o(vec![
                ("minY", j::i(p.min_y.into())),
                ("maxY", j::i(p.max_y.into())),
                ("known", j::b(p.known)),
                ("learned", j::b(p.learned)),
                ("voidBelow", opt_bool(p.void_below)),
            ]),
        ),
        (
            "centre",
            j::o(vec![
                ("dim", j::s(&cd)),
                ("x", j::i(cx.into())),
                ("y", j::i(cy.into())),
                ("z", j::i(cz.into())),
            ]),
        ),
        ("twin", twin),
    ]))
}

pub fn check_range(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    let o = args_of(args, &["range"])?;
    range_check(get(o, "range"), &bot_dims(svc))
}

// ---- bots in a range -------------------------------------------------------------------------------------------------------------------

/// jobs.js `botsInRange(from, to)`: the roster's bots whose name ends in a number between `from` and `to` (either order), in number order
/// (equal numbers by name).
pub fn range_names(names: &[String], from: f64, to: f64) -> Result<Vec<String>, Error> {
    let whole = |v: f64| v.is_finite() && v.fract() == 0.0 && v.abs() <= 9_007_199_254_740_991.0;
    if !whole(from) || !whole(to) {
        return Err(Error::invalid(
            "from and to must be whole numbers (Work3 is number 3)",
        ));
    }
    let (lo, hi) = (from.min(to), from.max(to));
    let mut v: Vec<(f64, &String)> = names
        .iter()
        .filter_map(|n| {
            let digits = n.len() - n.trim_end_matches(|c: char| c.is_ascii_digit()).len();
            if digits == 0 {
                return None;
            }
            let k: f64 = n[n.len() - digits..].parse().ok()?;
            (k >= lo && k <= hi).then_some((k, n))
        })
        .collect();
    v.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| crate::work::js::locale_cmp(a.1, b.1))
    });
    if v.is_empty() {
        let n = |x: f64| crate::work::js::num_str(x);
        return Err(Error::new(
            "not_found",
            format!("no bot is numbered {}..{}", n(lo), n(hi)),
        ));
    }
    Ok(v.into_iter().map(|x| x.1.clone()).collect())
}

pub fn bots_in_range(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    let o = args_of(args, &["from", "to"])?;
    let num = |k: &str| get(o, k).num().unwrap_or(f64::NAN);
    let names: Vec<String> = lock(&svc.inner).bots.keys().cloned().collect();
    let v = range_names(&names, num("from"), num("to"))?;
    Ok(j::a(v.iter().map(|n| j::s(n)).collect()))
}

// ---- leaving a pit ---------------------------------------------------------------------------------------------------------------------

/// The result of the pit exit as the command's outcome: `{ok, how, levels?, dug?}` keeps its fields in the detail, a failure its reason.
pub fn exit_outcome(r: &Json) -> Outcome {
    if r.get("ok").bool() == Some(true) {
        let detail = match r {
            Json::Obj(o) => Json::Obj(o.iter().filter(|(k, _)| k != "ok").cloned().collect()),
            _ => j::o(vec![]),
        };
        return Outcome {
            ok: true,
            reason: None,
            detail,
            ticks: 0,
            ms: 0.0,
            phases: Vec::new(),
            trace: Vec::new(),
        };
    }
    crate::work::bot::env::outcome_of(r)
}

/// commands.js `leavePit(name)`: brings the bot out of its pit by the pillar method. An order on the bot ([`Kind::Job`]) recorded as its
/// command `leave_pit`, so Stop cancels it; answers `{id, cmd}` at once, the result comes with the command's end.
pub fn leave_pit(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    let o = args_of(args, &["name"])?;
    let name = name_arg(o)?;
    let mut g = lock(&svc.inner);
    let seq = g.cmd_seq + 1;
    let (job, wctx) = {
        let Some(r) = g.bots.get(&name) else {
            return Err(Error::new("not_found", format!("no online bot {name}")));
        };
        if r.state != "online" {
            return Err(Error::new("not_found", format!("no online bot {name}")));
        }
        let pits = lock(&svc.pits);
        let job = r
            .job
            .str()
            .and_then(|id| pits.get(id))
            .map(|p| (p.id.clone(), p.bx));
        let Some(job) = job else {
            return Err(Error::new("conflict", format!("{name} has no pit job")));
        };
        let working = pits.bots.get(&name).is_some_and(|b| b.worker.is_some())
            || r.script.is_some()
            || r.cmd.as_ref().is_some_and(|c| c.status == "running");
        if working {
            return Err(Error::new(
                "conflict",
                format!("{name} is working: pause the job first"),
            ));
        }
        (job, svc.pit_wctx(r))
    };
    let (jid, bx) = job;
    let me = svc.clone();
    let who = name.clone();
    let make: JobMake = Arc::new(move |io, rules, cancel| {
        let (wctx, me, who, jid) = (wctx.clone(), me.clone(), who.clone(), jid.clone());
        Box::pin(async move {
            let mut env = wctx.env(io, rules, cancel);
            env.within = Some(bx.to_json());
            let r = crate::work::bot::exit::leave_pit(&mut env, &bx, 40).await;
            let ok = r.get("ok").bool() == Some(true);
            let how = if ok {
                r.get("how").str().unwrap_or("").to_string()
            } else {
                r.get("reason").str().unwrap_or("error").to_string()
            };
            let levels = r
                .get("levels")
                .num()
                .map_or(String::new(), |l| format!(" ({} levels)", l));
            me.note(
                if ok { "info" } else { "warn" },
                &format!("{who} leave pit: {how}{levels} (job {jid})"),
            );
            exit_outcome(&r)
        })
    });
    let cancel = Cancel::default();
    let cmd = Cmd {
        id: seq,
        name: "leave_pit".into(),
        args: j::o(vec![]),
        via: Vec::new(),
        status: "running",
        started: wall().floor(),
        cancel: cancel.clone(),
        result: None,
    };
    let view = Service::cmd_view(&cmd);
    let Some(r) = g.bots.get_mut(&name) else {
        return Err(Error::new("not_found", format!("no online bot {name}")));
    };
    r.cmd = Some(cmd);
    r.ctl.order(Order {
        id: seq,
        name: "leave_pit".into(),
        args: Json::Null,
        routed: false,
        cancel,
        kind: Kind::Job(JobRun { make, pulse: None }),
    });
    g.cmd_seq = seq;
    Service::dirty(&mut g);
    Ok(j::o(vec![("id", j::i(seq as i64)), ("cmd", view)]))
}

// ---- the server's tick query -----------------------------------------------------------------------------------------------------------

/// routes/brain.js: `tick query` over the host's RCON; answers `{text}` as the server wrote it (the page's regexes read the numbers).
pub fn tick_query(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    args_of(args, &[])?;
    let Some(link) = &svc.rcon else {
        return Err(Error::new(
            "unavailable",
            "no RCON: the host needs --rcon and AIPBOT_RCON_PASSWORD",
        ));
    };
    match link.command("tick query").recv_timeout(RCON_WAIT) {
        Ok(Ok(text)) => Ok(j::o(vec![("text", j::s(&text))])),
        Ok(Err(e)) => Err(Error::new("unavailable", e)),
        Err(_) => Err(Error::new(
            "unavailable",
            "the server did not answer `tick query`",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ent(id: i32, ty: &str, kind: &str, pos: [f64; 3]) -> EntRow {
        EntRow {
            id,
            ty: ty.into(),
            kind: kind.into(),
            username: None,
            item: None,
            pos,
        }
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn console_reads_entities_nearest_first_with_js_shapes() {
        let mut item = ent(7, "item", "object", [1.4, 64.0, 0.6]);
        item.item = Some("cobblestone".into());
        let mut p = ent(9, "player", "player", [3.0, 64.0, 4.0]);
        p.username = Some("Seia_Y".into());
        let rows = vec![
            ent(3, "zombie", "hostile", [10.0, 64.0, 0.0]),
            p,
            item,
            ent(4, "cow", "passive", [100.0, 64.0, 0.0]),
        ];
        let v = entity_list(&rows, [0.0, 64.0, 0.0], 32.0);
        let a = v.items();
        assert_eq!(a.len(), 3, "the cow is out of range: {v}");
        assert_eq!(a[0].get("id").int(), Some(7));
        assert_eq!(a[0].get("item").str(), Some("cobblestone"));
        assert_eq!(a[0].get("dist").num(), Some(1.5));
        assert_eq!(a[0].get("pos").to_string(), r#"{"x":1,"y":64,"z":1}"#);
        assert_eq!(a[1].get("username").str(), Some("Seia_Y"));
        assert!(a[1].get("item").is_null());
        assert_eq!(a[2].get("type").str(), Some("zombie"));
        assert_eq!(a[2].get("kind").str(), Some("hostile"));
        assert_eq!(a[2].get("dist").num(), Some(10.0));
    }

    #[test]
    fn console_reads_entities_are_cut_at_forty() {
        let rows: Vec<EntRow> = (0..60)
            .map(|i| ent(i, "cow", "passive", [f64::from(i), 0.0, 0.0]))
            .collect();
        let v = entity_list(&rows, [0.0; 3], 64.0);
        assert_eq!(v.items().len(), 40);
        assert_eq!(v.items()[39].get("id").int(), Some(39));
    }

    #[test]
    fn console_reads_container_names() {
        for n in [
            "chest",
            "trapped_chest",
            "barrel",
            "white_shulker_box",
            "blast_furnace",
            "create:item_vault_chest",
            "brewing_stand",
            "hopper",
        ] {
            assert!(container_name(n), "{n}");
        }
        for n in [
            "ender_chest_x",
            "chestnut",
            "stone",
            "furnace_top",
            "xbarrel",
            "",
        ] {
            assert!(!container_name(n), "{n}");
        }
        // the regex's `(^|:|_)`: ender_chest ends in `_chest`, so it counts (as in the JS)
        assert!(container_name("ender_chest"));
    }

    #[test]
    fn console_reads_range_names_by_number() {
        let roster = names(&["Work3", "Work10", "Work2", "Bob", "Zed2", "W_1"]);
        assert_eq!(
            range_names(&roster, 2.0, 3.0).unwrap(),
            names(&["Work2", "Zed2", "Work3"])
        );
        assert_eq!(
            range_names(&roster, 10.0, 1.0).unwrap(),
            names(&["W_1", "Work2", "Zed2", "Work3", "Work10"])
        );
        let e = range_names(&roster, 40.0, 50.0).unwrap_err();
        assert_eq!((e.code, e.status), ("not_found", 404));
        assert!(e.msg.contains("no bot is numbered 40..50"), "{}", e.msg);
        for bad in [(1.5, 2.0), (f64::NAN, 2.0), (1.0, f64::INFINITY)] {
            let e = range_names(&roster, bad.0, bad.1).unwrap_err();
            assert_eq!((e.code, e.status), ("invalid", 400), "{bad:?}");
        }
    }

    fn online(dim: &str, min_y: i32, height: i32) -> BotDim {
        BotDim {
            online: true,
            dim: Some(dim.into()),
            min_y: Some(min_y),
            height: Some(height),
        }
    }

    #[test]
    fn console_reads_dimension_list_counts_bots_and_sites() {
        let bots = vec![
            online("minecraft:overworld", -64, 384),
            online("minecraft:overworld", -64, 384),
            online("twilightforest:twilight_forest", 0, 256),
            BotDim {
                online: false,
                dim: Some("minecraft:the_nether".into()),
                min_y: None,
                height: None,
            },
        ];
        let v = dimension_list(&bots, &["nether".to_string(), "mars:red".to_string()]);
        let d = v.get("dimensions").items();
        let by = |n: &str| d.iter().find(|x| x.get("name").str() == Some(n)).unwrap();
        assert_eq!(d.len(), 5, "{v}");
        assert_eq!(by("overworld").get("bots").int(), Some(2));
        assert_eq!(by("overworld").get("minY").int(), Some(-64));
        assert_eq!(by("overworld").get("scale").int(), Some(1));
        assert_eq!(by("nether").get("bots").int(), Some(0));
        assert_eq!(by("nether").get("sites").int(), Some(1));
        assert_eq!(by("nether").get("scale").int(), Some(8));
        assert_eq!(by("end").get("voidBelow").bool(), Some(true));
        let tf = by("twilightforest:twilight_forest");
        assert_eq!(tf.get("bots").int(), Some(1));
        assert_eq!(tf.get("known").bool(), Some(false));
        assert_eq!(tf.get("maxY").int(), Some(255));
        assert!(by("mars:red").get("voidBelow").is_null());
        // the three vanilla ones come first, in this order
        assert_eq!(d[0].get("name").str(), Some("overworld"));
        assert_eq!(d[2].get("name").str(), Some("end"));
    }

    fn rc(s: &str, bots: &[BotDim]) -> Result<Json, Error> {
        range_check(&Json::parse(s).unwrap(), bots)
    }

    #[test]
    fn console_reads_range_check_normalises_and_finds_the_twin() {
        let v = rc(r#"{"x0":80,"x1":0,"z0":16,"z1":-16}"#, &[]).unwrap();
        assert_eq!(v.get("range").get("dim").str(), Some("overworld"));
        assert_eq!(v.get("range").get("x0").int(), Some(0));
        assert_eq!(v.get("range").get("x1").int(), Some(80));
        assert_eq!(v.get("range").get("z0").int(), Some(-16));
        assert_eq!(v.get("range").get("y0").int(), Some(-59));
        assert_eq!(v.get("range").get("y1").int(), Some(319));
        assert_eq!(v.get("limits").get("minY").int(), Some(-64));
        assert_eq!(v.get("limits").get("known").bool(), Some(true));
        assert_eq!(v.get("limits").get("learned").bool(), Some(false));
        assert_eq!(
            v.get("centre").to_string(),
            r#"{"dim":"overworld","x":40,"y":319,"z":0}"#
        );
        assert_eq!(
            v.get("twin").to_string(),
            r#"{"x":5,"y":319,"z":0,"dim":"nether","exact":true}"#
        );
        assert!(v.get("range").get("warnings").items().is_empty());
        let n = rc(
            r#"{"dim":"the_nether","x0":0,"x1":8,"z0":0,"z1":8,"y0":0,"y1":10}"#,
            &[],
        )
        .unwrap();
        assert_eq!(n.get("range").get("dim").str(), Some("nether"));
        assert_eq!(n.get("range").get("warnings").items().len(), 1, "{n}");
        assert_eq!(n.get("twin").get("dim").str(), Some("overworld"));
        assert_eq!(n.get("twin").get("x").int(), Some(32));
        let t = rc(r#"{"dim":"mars:red","x0":0,"x1":8,"z0":0,"z1":8}"#, &[]).unwrap();
        assert!(t.get("twin").is_null());
        assert_eq!(t.get("limits").get("known").bool(), Some(false));
        // a bot's limits make a dimension we know nothing of learned
        let l = rc(
            r#"{"dim":"mars:red","x0":0,"x1":8,"z0":0,"z1":8,"y1":300}"#,
            &[online("mars:red", -16, 400)],
        )
        .unwrap();
        assert_eq!(l.get("limits").get("learned").bool(), Some(true));
        assert_eq!(l.get("limits").get("maxY").int(), Some(383));
    }

    #[test]
    fn console_reads_range_check_refuses_closed_form_errors() {
        for bad in [
            r#"{"x0":0,"x1":8,"z0":0}"#,
            r#"{"x0":0.5,"x1":8,"z0":0,"z1":1}"#,
            r#"{"x0":"0","x1":8,"z0":0,"z1":1}"#,
            r#"{"x0":0,"x1":8,"z0":0,"z1":1,"w":2}"#,
            r#"{"x0":0,"x1":8,"z0":0,"z1":1,"y1":9999}"#,
            r#"{"x0":0,"x1":5000,"z0":0,"z1":1}"#,
            r#"{"dim":"Not A Dim!","x0":0,"x1":8,"z0":0,"z1":1}"#,
            r#"{"dim":5,"x0":0,"x1":8,"z0":0,"z1":1}"#,
            r#"[]"#,
            r#"5"#,
        ] {
            let e = rc(bad, &[]).unwrap_err();
            assert_eq!((e.code, e.status), ("invalid", 400), "{bad}: {}", e.msg);
        }
        let e = rc(r#"{"x0":0,"x1":8,"z0":0,"z1":1,"y1":9999}"#, &[]).unwrap_err();
        assert!(
            e.msg
                .starts_with("y must lie between -64 and 319 in overworld"),
            "{}",
            e.msg
        );
        let e = rc(r#"{"x0":0,"x1":8,"z0":0}"#, &[]).unwrap_err();
        assert_eq!(e.msg, "z1 must be an integer");
    }

    #[test]
    fn console_reads_exit_outcome_keeps_how_and_reason() {
        let ok = exit_outcome(
            &Json::parse(r#"{"ok":true,"how":"lifted","levels":12,"dug":0}"#).unwrap(),
        );
        assert!(ok.ok);
        assert_eq!(
            ok.detail.to_string(),
            r#"{"how":"lifted","levels":12,"dug":0}"#
        );
        let bad = exit_outcome(
            &Json::parse(r#"{"ok":false,"reason":"unreachable","detail":{"why":"no ground"}}"#)
                .unwrap(),
        );
        assert!(!bad.ok);
        assert_eq!(bad.reason.map(|r| r.as_str()), Some("unreachable"));
        assert_eq!(bad.detail.get("why").str(), Some("no ground"));
    }

    // ---- over a service without a game server (the bot's connection is refused: offline) ----

    fn service(tag: &str) -> Arc<Service> {
        let d = std::env::temp_dir().join(format!("aipbot-reads-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let cfg = super::super::Config::from_args(&[
            "--socket".into(),
            d.join("s.sock").display().to_string(),
            "--data".into(),
            d.join("data").display().to_string(),
            "--server".into(),
            "127.0.0.1:1".into(),
        ])
        .unwrap();
        Service::new(cfg).unwrap()
    }

    fn call(
        svc: &Arc<Service>,
        f: fn(&Arc<Service>, &Json) -> Result<Json, Error>,
        a: &str,
    ) -> Result<Json, Error> {
        f(svc, &Json::parse(a).unwrap())
    }

    #[test]
    fn console_reads_service_methods_refuse_what_is_not_closed_or_not_there() {
        let svc = service("refuse");
        svc.handle(super::super::proto::Method::AddBot {
            name: "Work3".into(),
            job: None,
        })
        .unwrap();
        svc.handle(super::super::proto::Method::AddBot {
            name: "Work12".into(),
            job: None,
        })
        .unwrap();
        // bots in a range, from the host's roster
        let v = call(&svc, bots_in_range, r#"{"from":12,"to":1}"#).unwrap();
        assert_eq!(v.to_string(), r#"["Work3","Work12"]"#);
        assert_eq!(
            call(&svc, bots_in_range, r#"{"from":1,"to":2}"#)
                .unwrap_err()
                .status,
            404
        );
        assert_eq!(
            call(&svc, bots_in_range, r#"{"from":"1","to":2}"#)
                .unwrap_err()
                .status,
            400
        );
        // a bot that is not online answers 409, an unknown one 404, a bad name or radius 400
        for (f, a) in [
            (
                nearby_entities as fn(&Arc<Service>, &Json) -> Result<Json, Error>,
                r#"{"name":"Work3"}"#,
            ),
            (containers_near, r#"{"name":"Work3","radius":10}"#),
            (survey, r#"{"name":"Work3","target":"iron_ore"}"#),
        ] {
            let e = call(&svc, f, a).unwrap_err();
            assert_eq!(e.status, 409, "{a}: {}", e.msg);
        }
        assert_eq!(
            call(&svc, nearby_entities, r#"{"name":"Nobody"}"#)
                .unwrap_err()
                .status,
            404
        );
        for (f, a) in [
            (
                nearby_entities as fn(&Arc<Service>, &Json) -> Result<Json, Error>,
                r#"{"name":"x"}"#,
            ),
            (nearby_entities, r#"{"name":"Work3","radius":0}"#),
            (nearby_entities, r#"{"name":"Work3","radius":65}"#),
            (nearby_entities, r#"{"name":"Work3","radius":2.5}"#),
            (containers_near, r#"{"name":"Work3","radius":"9"}"#),
            (survey, r#"{"name":"Work3","target":"Iron Ore"}"#),
            (survey, r#"{"name":"Work3","target":"iron_ore","radius":3}"#),
            (survey, r#"{"name":"Work3"}"#),
            (leave_pit, r#"{"name":"../x"}"#),
        ] {
            let e = call(&svc, f, a).unwrap_err();
            assert_eq!((e.code, e.status), ("invalid", 400), "{a}: {}", e.msg);
        }
        // leave_pit: an offline bot is not there, an unknown one neither
        assert_eq!(
            call(&svc, leave_pit, r#"{"name":"Work3"}"#)
                .unwrap_err()
                .status,
            404
        );
        assert_eq!(
            call(&svc, leave_pit, r#"{"name":"Nobody"}"#)
                .unwrap_err()
                .status,
            404
        );
        // dimensions and ranges
        let d = call(&svc, dimensions_list, "{}").unwrap();
        assert_eq!(d.get("dimensions").items().len(), 3);
        let r = call(
            &svc,
            check_range,
            r#"{"range":{"x0":0,"x1":3,"z0":0,"z1":3}}"#,
        )
        .unwrap();
        assert_eq!(r.get("range").get("x1").int(), Some(3));
        assert_eq!(
            call(&svc, check_range, r#"{"range":5}"#)
                .unwrap_err()
                .status,
            400
        );
        assert_eq!(call(&svc, check_range, "{}").unwrap_err().status, 400);
        // no RCON: the tick query is unavailable
        assert_eq!(call(&svc, tick_query, "{}").unwrap_err().status, 503);
        assert_eq!(
            call(&svc, tick_query, r#"{"x":1}"#).unwrap_err().status,
            400
        );
    }
}
