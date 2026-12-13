//! The console's player list (operator.js `players()`; docs/proposed/bot-rust/unit-console-where.md): RCON `list`, then per name
//! `data get entity <name> Pos` and `... Dimension`. Names come only from the `list` reply and pass `operator::player_ok` before they go
//! into another command (no injection); the RCON link refuses every other form anyway (rcon_link::allowed).

use super::operator::{list_names, plain, player_ok, pos_of};
use super::proto::{args_of, Error};
use super::{lock, Service};
use crate::proto::json::Json;
use crate::skills::runner::j;
use std::sync::Arc;
use std::time::Duration;

/// How long one RCON command of the console may take (connect 8 s + the reply).
pub(super) const RCON_WAIT: Duration = Duration::from_secs(15);

/// One RCON command over the host's link, waited for on the calling thread (the socket runs these methods off its reader thread).
pub(super) fn rcon(svc: &Service, cmd: &str, need: &str) -> Result<String, Error> {
    let Some(l) = &svc.rcon else {
        return Err(Error::new("unavailable", need));
    };
    match l.command(cmd).recv_timeout(RCON_WAIT) {
        Ok(Ok(s)) => Ok(s),
        Ok(Err(e)) => Err(Error::new("unavailable", e)),
        Err(_) => Err(Error::new("unavailable", "rcon: no reply")),
    }
}

/// operator.js: `/"([a-z0-9_:]+)"/` over `data get entity NAME Dimension` (the full id, `minecraft:the_nether`).
pub fn dimension_of(reply: &str) -> Option<String> {
    let t = plain(reply);
    let b = t.as_bytes();
    let ok = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b':';
    for i in 0..b.len() {
        if b[i] != b'"' {
            continue;
        }
        let mut k = i + 1;
        while k < b.len() && ok(b[k]) {
            k += 1;
        }
        if k > i + 1 && k < b.len() && b[k] == b'"' {
            return Some(t[i + 1..k].to_string());
        }
    }
    None
}

/// The list from RCON replies (`rcon(cmd)`) and the host's own bots (`has_bot`): [{name, bot, pos, dimension}].
pub fn players_of(
    rcon: &mut dyn FnMut(&str) -> Result<String, Error>,
    has_bot: &dyn Fn(&str) -> bool,
) -> Result<Json, Error> {
    let names = list_names(&rcon("list")?);
    let mut out = Vec::new();
    for name in names.iter().filter(|n| player_ok(n)) {
        let mut pos = Json::Null;
        let mut dim = Json::Null;
        // operator.js: a failed read leaves the position unknown (the dimension read is skipped after a failed position read)
        if let Ok(r) = rcon(&format!("data get entity {name} Pos")) {
            if let Some([x, y, z]) = pos_of(&r) {
                pos = j::o(vec![
                    ("x", j::i(x.into())),
                    ("y", j::i(y.into())),
                    ("z", j::i(z.into())),
                ]);
            }
            if let Ok(r) = rcon(&format!("data get entity {name} Dimension")) {
                if let Some(d) = dimension_of(&r) {
                    dim = j::s(&d);
                }
            }
        }
        out.push(j::o(vec![
            ("name", j::s(name)),
            ("bot", j::b(has_bot(name))),
            ("pos", pos),
            ("dimension", dim),
        ]));
    }
    Ok(j::a(out))
}

pub fn players(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    args_of(args, &[])?;
    let need = "RCON is not configured (--rcon and AIPBOT_RCON_PASSWORD)";
    players_of(&mut |c| rcon(svc, c, need), &|n| {
        lock(&svc.inner).bots.contains_key(n)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake<'a>(
        replies: &'a [(&'a str, &'a str)],
    ) -> impl FnMut(&str) -> Result<String, Error> + 'a {
        move |c: &str| {
            replies
                .iter()
                .find(|(k, _)| *k == c)
                .map(|(_, v)| v.to_string())
                .ok_or_else(|| Error::new("unavailable", format!("no reply to {c}")))
        }
    }

    #[test]
    fn console_where_players_from_rcon_replies() {
        let mut r = fake(&[
            (
                "list",
                "\x1b[0mThere are 3 of a max of 20 players online: Seia_Y, Pit1, bad name",
            ),
            (
                "data get entity Seia_Y Pos",
                "Seia_Y has the following entity data: [12.7d, 64.0d, -3.2d]",
            ),
            (
                "data get entity Seia_Y Dimension",
                "Seia_Y has the following entity data: \"minecraft:the_nether\"",
            ),
            (
                "data get entity Pit1 Pos",
                "Pit1 has the following entity data: [-0.5d, -60.0d, 7.9d]",
            ),
            // Pit1's dimension read fails: null
        ]);
        let got = players_of(&mut r, &|n| n == "Pit1").expect("list");
        assert_eq!(
            got.to_string(),
            r#"[{"name":"Seia_Y","bot":false,"pos":{"x":12,"y":64,"z":-4},"dimension":"minecraft:the_nether"},{"name":"Pit1","bot":true,"pos":{"x":-1,"y":-60,"z":7},"dimension":null}]"#
        );
    }

    #[test]
    fn console_where_players_list_failure_and_bad_names() {
        let mut none = fake(&[]);
        assert_eq!(players_of(&mut none, &|_| false).unwrap_err().status, 503);
        // nothing after the colon, or only names that are no player names: an empty list, no further command
        let mut sent = Vec::new();
        let mut r = |c: &str| {
            sent.push(c.to_string());
            Ok::<String, Error>("There are 1 of a max of 20 players online: a;op b, @a".into())
        };
        assert_eq!(players_of(&mut r, &|_| false).unwrap().to_string(), "[]");
        assert_eq!(sent, vec!["list"]);
    }

    #[test]
    fn console_where_dimension_of_like_the_js_regex() {
        assert_eq!(
            dimension_of("X has the following entity data: \"twilightforest:twilight_forest\"")
                .as_deref(),
            Some("twilightforest:twilight_forest")
        );
        assert_eq!(
            dimension_of("\"Bad Name\" then \"minecraft:overworld\"").as_deref(),
            Some("minecraft:overworld")
        );
        assert_eq!(dimension_of("No entity was found"), None);
        assert_eq!(dimension_of("\"\""), None);
    }
}
