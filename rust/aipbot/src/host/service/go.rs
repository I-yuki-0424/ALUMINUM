//! The operator command `go` (docs/proposed/bot-rust/unit-console-commands.md): to a cell (x, y, z, optionally in another dimension)
//! or to a player (the one named, else the only player on the server who is not a bot; with several it refuses and names them). It replaces come / move_to / journey /
//! expert_walk on the console. In this dimension it walks as the operator's move_to ([`super::brain::walk_to`]: legs past
//! TRAVEL_FAR, then climb.js `climbTo`); into another one it goes as journey (a tagged gate that leads there). A player is followed:
//! after each walk the player's position is read again, and when the player moved on the bot walks again ([`ROUNDS`] at most).
//!
//! The choices are pure functions over the RCON replies ([`decide`], [`next`]); [`go`] only reads RCON and walks.

use super::operator::{dim_of, list_names, pos_of, xyz};
use crate::proto::json::Json;
use crate::skills::runner::j;
use crate::work::bot::env::{res_json, BotEnv};
use crate::work::world::dimensions;

/// Walks toward a moving player, at most.
pub const ROUNDS: u32 = 5;
/// Arrived at a player: this close horizontally ...
pub const NEAR_H: f64 = 3.0;
/// ... and vertically.
pub const NEAR_V: i32 = 2;
/// A player who moved farther than this from where the bot walked to is walked to again.
pub const MOVED: f64 = 4.0;

/// How the bot gets to a cell.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// in the bot's dimension: the operator's walk
    Walk([i32; 3]),
    /// in another dimension (canonical name): journey through a tagged gate
    Journey { at: [i32; 3], dim: String },
}

/// Where a player is.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub name: String,
    pub pos: [i32; 3],
    /// canonical (overworld, nether, end, an id)
    pub dim: String,
    /// as the server named it (the_nether)
    pub shown: String,
}

/// RCON's answers about one player: `data get entity NAME Pos` and `... Dimension`.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub name: String,
    pub pos: String,
    pub dim: Option<String>,
}

/// Walk or journey to `at` (`dim` None or the bot's own: walk).
pub fn plan_to(at: [i32; 3], dim: Option<&str>, bot_dim: &str) -> Plan {
    match dim.and_then(|d| dimensions::canon(Some(d))) {
        Some(d) if d != bot_dim => Plan::Journey { at, dim: d },
        _ => Plan::Walk(at),
    }
}

/// The player to ask for a position: the named one, else the only player who is neither this bot nor another bot of the host. Several
/// and none named: refused (the first of the list was another person than the one who pressed the button).
pub fn candidates(
    list: &str,
    want: Option<&str>,
    me: &str,
    bots: &[String],
) -> Result<Vec<String>, String> {
    let names = list_names(list);
    match want {
        Some(w) if names.iter().any(|n| n == w) => Ok(vec![w.to_string()]),
        Some(w) => Err(format!("player {w} is not online")),
        None => {
            let v: Vec<String> = names
                .into_iter()
                .filter(|n| n != me && !bots.contains(n))
                .collect();
            match v.len() {
                0 => Err("no player is online who is not a bot".into()),
                1 => Ok(v),
                _ => Err(format!(
                    "several players are online ({}): say which one",
                    v.join(", ")
                )),
            }
        }
    }
}

/// The first player of `replies` with a position (`bot_dim` when the dimension cannot be read).
pub fn pick(want: Option<&str>, replies: &[Reply], bot_dim: &str) -> Result<Seen, String> {
    for r in replies {
        let Some(pos) = pos_of(&r.pos) else { continue };
        let shown = r.dim.as_deref().and_then(dim_of);
        let dim = shown
            .as_deref()
            .and_then(|d| dimensions::canon(Some(d)))
            .unwrap_or_else(|| bot_dim.to_string());
        return Ok(Seen {
            name: r.name.clone(),
            pos,
            shown: shown.unwrap_or_else(|| dim.clone()),
            dim,
        });
    }
    Err(match want {
        Some(w) => format!("player {w} has no position (RCON data get entity)"),
        None => "no operator position (is the player online?)".into(),
    })
}

/// `go`'s target from its (checked) arguments and the RCON replies: coordinates need no RCON; else the player (None: no player
/// target). `list`: RCON `list`; `replies`: the candidates' answers in [`candidates`] order.
pub fn decide(
    args: &Json,
    bot_dim: &str,
    me: &str,
    bots: &[String],
    list: &str,
    replies: &[Reply],
) -> Result<(Option<Seen>, Plan), String> {
    if let Some(t) = xyz(args) {
        return Ok((None, plan_to(t, args.get("dim").str(), bot_dim)));
    }
    let want = args.get("player").str();
    candidates(list, want, me, bots)?;
    let s = pick(want, replies, bot_dim)?;
    let p = plan_to(s.pos, Some(&s.dim), bot_dim);
    Ok((Some(s), p))
}

/// Within [`NEAR_H`] horizontally and [`NEAR_V`] vertically of the player, in its dimension.
pub fn near(feet: [i32; 3], bot_dim: &str, p: &Seen) -> bool {
    bot_dim == p.dim
        && aipcore::jsmath::hypot2(f64::from(feet[0] - p.pos[0]), f64::from(feet[2] - p.pos[2]))
            <= NEAR_H
        && (feet[1] - p.pos[1]).abs() <= NEAR_V
}

/// The bot's distance to the player (None: another dimension).
pub fn dist(feet: [i32; 3], bot_dim: &str, p: &Seen) -> Option<f64> {
    (bot_dim == p.dim).then(|| {
        aipcore::jsmath::hypot([
            f64::from(feet[0] - p.pos[0]),
            f64::from(feet[1] - p.pos[1]),
            f64::from(feet[2] - p.pos[2]),
        ])
    })
}

/// After a walk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    /// at the player
    Done,
    /// the player moved on: walk again
    Again,
    /// not at the player, and walking again would not help (or the rounds are used up)
    Stop,
}

/// After round `rounds` (1-based) toward `went` (where the player was), with the player now at `now`.
pub fn next(feet: [i32; 3], bot_dim: &str, now: &Seen, went: &Seen, rounds: u32) -> Next {
    if near(feet, bot_dim, now) {
        return Next::Done;
    }
    if rounds >= ROUNDS {
        return Next::Stop;
    }
    let moved = now.dim != went.dim
        || aipcore::jsmath::hypot([
            f64::from(now.pos[0] - went.pos[0]),
            f64::from(now.pos[1] - went.pos[1]),
            f64::from(now.pos[2] - went.pos[2]),
        ]) > MOVED;
    if moved {
        Next::Again
    } else {
        Next::Stop
    }
}

/// journey's "no tagged portal" refusal of a player's dimension, named after the player.
pub fn gate_why(p: &Seen, why: &str) -> String {
    format!(
        "{} is in {} and no tagged gate leads there ({why})",
        p.name, p.shown
    )
}

fn invalid_target(why: &str) -> Json {
    res_json(
        false,
        Some("invalid_target"),
        j::o(vec![("why", j::s(why))]),
    )
}

/// Where a player is now (RCON `list`, then `data get entity` Pos and Dimension).
async fn locate(env: &mut BotEnv, want: Option<&str>) -> Result<Seen, Json> {
    let list = env.rcon_cmd("list").await.map_err(|e| {
        res_json(
            false,
            Some("refused"),
            j::o(vec![(
                "why",
                j::s(&format!("go needs RCON (the players' positions): {e}")),
            )]),
        )
    })?;
    let me = env.io.bot().session.state.username.clone();
    let bots: Vec<String> = env
        .work
        .others
        .as_ref()
        .map(|f| f(&me).into_iter().map(|s| s.name).collect())
        .unwrap_or_default();
    let cands = candidates(&list, want, &me, &bots).map_err(|e| invalid_target(&e))?;
    let mut replies = Vec::new();
    for n in cands {
        let pos = env
            .rcon_cmd(&format!("data get entity {n} Pos"))
            .await
            .unwrap_or_default();
        let has = pos_of(&pos).is_some();
        let dim = if has {
            env.rcon_cmd(&format!("data get entity {n} Dimension"))
                .await
                .ok()
        } else {
            None
        };
        replies.push(Reply { name: n, pos, dim });
        if has {
            break;
        }
    }
    let who = match want {
        Some(w) => j::o(vec![("player", j::s(w))]),
        None => j::o(vec![]),
    };
    match decide(&who, &env.dimension(), &me, &bots, &list, &replies) {
        Ok((Some(s), _)) => Ok(s),
        Ok((None, _)) => Err(invalid_target("no player target")),
        Err(e) => Err(invalid_target(&e)),
    }
}

async fn journey_to(env: &mut BotEnv, at: [i32; 3], dim: &str) -> Json {
    let a = j::o(vec![
        ("x", j::i(at[0].into())),
        ("y", j::i(at[1].into())),
        ("z", j::i(at[2].into())),
        ("dim", j::s(dim)),
    ]);
    let sites = super::brain::op_sites(env);
    crate::work::bot::journey::journey(env, &sites, &a).await
}

async fn run_plan(env: &mut BotEnv, p: Plan) -> Json {
    match p {
        Plan::Walk(t) => super::brain::walk_to(env, t).await,
        Plan::Journey { at, dim } => journey_to(env, at, &dim).await,
    }
}

fn ok_of(r: &Json) -> bool {
    r.get("ok").bool() == Some(true)
}

fn round1(v: f64) -> Json {
    j::n((v * 10.0).round() / 10.0)
}

/// The operator command `go` (arguments checked by operator::check_args).
pub async fn go(env: &mut BotEnv, args: &Json) -> Json {
    if xyz(args).is_some() {
        return match decide(args, &env.dimension(), "", &[], "", &[]) {
            Ok((_, p)) => run_plan(env, p).await,
            Err(e) => res_json(false, Some("invalid_args"), j::o(vec![("why", j::s(&e))])),
        };
    }
    let want = args.get("player").str().map(str::to_string);
    let mut went = match locate(env, want.as_deref()).await {
        Ok(s) => s,
        Err(r) => return r,
    };
    let mut rounds = 0;
    loop {
        rounds += 1;
        let plan = plan_to(went.pos, Some(&went.dim), &env.dimension());
        let journey = matches!(plan, Plan::Journey { .. });
        let r = run_plan(env, plan).await;
        if env.cancel.is_set() {
            return r;
        }
        if journey && !ok_of(&r) {
            let why = r.get("detail").get("why").str().unwrap_or("").to_string();
            if r.get("reason").str() == Some("invalid_target")
                && why.starts_with("no tagged portal")
            {
                return invalid_target(&gate_why(&went, &why));
            }
            return r;
        }
        let now = match locate(env, Some(&went.name)).await {
            Ok(s) => s,
            Err(e) => return e,
        };
        let (feet, bot_dim) = (env.feet(), env.dimension());
        let d = dist(feet, &bot_dim, &now);
        let info = |why: Option<String>| {
            let mut kv = vec![
                ("player", j::s(&now.name)),
                ("rounds", j::i(rounds.into())),
                ("dist", d.map_or(Json::Null, round1)),
                ("dim", j::s(&now.dim)),
            ];
            if let Some(w) = why {
                kv.push(("why", j::s(&w)));
            }
            j::o(kv)
        };
        match next(feet, &bot_dim, &now, &went, rounds) {
            Next::Done => return j::o(vec![("ok", j::b(true)), ("detail", info(None))]),
            Next::Again => went = now,
            Next::Stop => {
                let why = match d {
                    Some(d) => format!(
                        "{} is {:.1} blocks away after {rounds} round(s)",
                        now.name, d
                    ),
                    None => format!("{} is in {} after {rounds} round(s)", now.name, now.shown),
                };
                let reason = if ok_of(&r) {
                    "stuck"
                } else {
                    r.get("reason").str().unwrap_or("stuck")
                };
                let detail = j::merge(
                    info(Some(why)),
                    j::o(vec![("walk", r.get("detail").clone())]),
                );
                return res_json(false, Some(reason), detail);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Json {
        Json::parse(s).unwrap_or(Json::Null)
    }
    const LIST: &str = "There are 3 of a max of 20 players online: Bot_1, Bot_2, Seia_Y";
    fn rep(name: &str, x: f64, y: f64, z: f64, dim: &str) -> Reply {
        Reply {
            name: name.into(),
            pos: format!("{name} has the following entity data: [{x}d, {y}d, {z}d]"),
            dim: Some(format!(
                "{name} has the following entity data: \"minecraft:{dim}\""
            )),
        }
    }
    fn bots() -> Vec<String> {
        vec!["Bot_2".into()]
    }

    #[test]
    fn console_cmds_go_args() {
        use super::super::operator::check_args;
        for s in [
            r#"{}"#,
            r#"{"player":"Seia_Y"}"#,
            r#"{"x":1,"y":64,"z":-3}"#,
            r#"{"x":1,"y":64,"z":-3,"dim":"nether"}"#,
            r#"{"x":1,"y":64,"z":-3,"dim":"twilightforest:twilight_forest"}"#,
        ] {
            assert_eq!(check_args("go", &a(s)), Ok(()), "{s}");
        }
        for s in [
            r#"{"x":1,"y":64}"#,
            r#"{"x":1.5,"y":64,"z":3}"#,
            r#"{"x":30000000,"y":64,"z":3}"#,
            r#"{"player":"a b"}"#,
            r#"{"player":"Seia_Y","x":1,"y":2,"z":3}"#,
            r#"{"dim":"nether"}"#,
            r#"{"player":"Seia_Y","dim":"nether"}"#,
            r#"{"x":1,"y":64,"z":3,"dim":"mars"}"#,
            r#"{"x":1,"y":900,"z":3,"dim":"nether"}"#,
            r#"[1]"#,
            r#"{"site":"home"}"#,
        ] {
            assert!(check_args("go", &a(s)).is_err(), "{s}");
        }
    }

    #[test]
    fn console_cmds_go_target_choice() {
        // coordinates: no RCON; the bot's dimension walks, another one journeys
        assert_eq!(
            decide(
                &a(r#"{"x":1,"y":64,"z":-3}"#),
                "overworld",
                "Bot_1",
                &bots(),
                "",
                &[]
            ),
            Ok((None, Plan::Walk([1, 64, -3])))
        );
        assert_eq!(
            decide(
                &a(r#"{"x":1,"y":64,"z":-3,"dim":"overworld"}"#),
                "overworld",
                "Bot_1",
                &bots(),
                "",
                &[]
            ),
            Ok((None, Plan::Walk([1, 64, -3])))
        );
        assert_eq!(
            decide(
                &a(r#"{"x":1,"y":64,"z":-3,"dim":"the_nether"}"#),
                "overworld",
                "Bot_1",
                &bots(),
                "",
                &[]
            ),
            Ok((
                None,
                Plan::Journey {
                    at: [1, 64, -3],
                    dim: "nether".into()
                }
            ))
        );
        // several players and none named: refused with their names, never the first of the list
        let three = "There are 4 of a max of 20 players online: Ann_1, Bob_2, Bot_1, Cy_3";
        assert_eq!(
            candidates(three, None, "Bot_1", &bots()),
            Err("several players are online (Ann_1, Bob_2, Cy_3): say which one".into())
        );
        assert_eq!(
            candidates(three, Some("Cy_3"), "Bot_1", &bots()),
            Ok(vec!["Cy_3".to_string()])
        );
        // no player named: the only one on the server who is neither this bot nor another bot
        assert_eq!(
            candidates(LIST, None, "Bot_1", &bots()),
            Ok(vec!["Seia_Y".to_string()])
        );
        let r = [rep("Seia_Y", 12.5, 70.0, -0.5, "overworld")];
        let (s, p) = decide(&a("{}"), "overworld", "Bot_1", &bots(), LIST, &r)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(p, Plan::Walk([12, 70, -1]));
        assert_eq!(s.map(|s| s.name), Some("Seia_Y".into()));
        // a player in another dimension: journey into it
        let r = [rep("Seia_Y", -8.2, 40.0, 3.0, "the_nether")];
        let (s, p) = decide(
            &a(r#"{"player":"Seia_Y"}"#),
            "overworld",
            "Bot_1",
            &bots(),
            LIST,
            &r,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            p,
            Plan::Journey {
                at: [-9, 40, 3],
                dim: "nether".into()
            }
        );
        let s = s.unwrap_or_else(|| panic!("a player"));
        assert_eq!(gate_why(&s, "no tagged portal leads from overworld to nether"), "Seia_Y is in the_nether and no tagged gate leads there (no tagged portal leads from overworld to nether)");
        // the same dimension as the bot's (in the Nether): a walk
        assert_eq!(
            decide(&a("{}"), "nether", "Bot_1", &bots(), LIST, &r).map(|x| x.1),
            Ok(Plan::Walk([-9, 40, 3]))
        );
        // errors name the cause
        assert_eq!(
            decide(
                &a(r#"{"player":"Alex"}"#),
                "overworld",
                "Bot_1",
                &bots(),
                LIST,
                &[]
            ),
            Err("player Alex is not online".into())
        );
        assert_eq!(
            candidates(
                "There are 2 of a max of 20 players online: Bot_1, Bot_2",
                None,
                "Bot_1",
                &bots()
            ),
            Err("no player is online who is not a bot".into())
        );
        let none = [Reply {
            name: "Seia_Y".into(),
            pos: "No entity was found".into(),
            dim: None,
        }];
        assert!(decide(
            &a(r#"{"player":"Seia_Y"}"#),
            "overworld",
            "Bot_1",
            &bots(),
            LIST,
            &none
        )
        .is_err_and(|e| e.contains("Seia_Y")));
        // an unreadable dimension: taken as the bot's
        let nodim = [Reply {
            dim: None,
            ..rep("Seia_Y", 1.0, 2.0, 3.0, "overworld")
        }];
        assert_eq!(
            decide(&a("{}"), "end", "Bot_1", &bots(), LIST, &nodim).map(|x| x.1),
            Ok(Plan::Walk([1, 2, 3]))
        );
    }

    #[test]
    fn console_cmds_go_rounds() {
        let at = |x: i32, y: i32, z: i32, d: &str| Seen {
            name: "P".into(),
            pos: [x, y, z],
            dim: d.into(),
            shown: d.into(),
        };
        let went = at(100, 64, 100, "overworld");
        // within 3 horizontally and 2 vertically: done
        assert_eq!(
            next(
                [102, 65, 102],
                "overworld",
                &at(100, 64, 100, "overworld"),
                &went,
                1
            ),
            Next::Done
        );
        assert_eq!(
            next(
                [103, 64, 101],
                "overworld",
                &at(100, 64, 100, "overworld"),
                &went,
                1
            ),
            Next::Stop,
            "3.16 horizontally, the player did not move"
        );
        assert_eq!(
            next(
                [100, 67, 100],
                "overworld",
                &at(100, 64, 100, "overworld"),
                &went,
                1
            ),
            Next::Stop
        );
        // the player moved more than 4 blocks: again, up to 5 rounds
        assert_eq!(
            next(
                [100, 64, 100],
                "overworld",
                &at(110, 64, 100, "overworld"),
                &went,
                1
            ),
            Next::Again
        );
        assert_eq!(
            next(
                [100, 64, 100],
                "overworld",
                &at(110, 64, 100, "overworld"),
                &went,
                4
            ),
            Next::Again
        );
        assert_eq!(
            next(
                [100, 64, 100],
                "overworld",
                &at(110, 64, 100, "overworld"),
                &went,
                5
            ),
            Next::Stop
        );
        // moved 4 or less but the bot is not near: walking again would not help
        assert_eq!(
            next(
                [90, 64, 100],
                "overworld",
                &at(104, 64, 100, "overworld"),
                &went,
                1
            ),
            Next::Stop
        );
        // into another dimension: again (journey)
        assert_eq!(
            next(
                [100, 64, 100],
                "overworld",
                &at(12, 64, 12, "nether"),
                &went,
                2
            ),
            Next::Again
        );
        assert_eq!(
            dist([100, 64, 100], "overworld", &at(103, 68, 100, "overworld")),
            Some(5.0)
        );
        assert_eq!(
            dist([100, 64, 100], "overworld", &at(103, 68, 100, "nether")),
            None
        );
    }
}
