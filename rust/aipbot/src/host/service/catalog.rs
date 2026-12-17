//! The console's command catalog on the Rust host (docs/proposed/bot-rust/unit-console-commands.md): the one list the Command panel
//! shows, its hidden aliases (old names the harness still sends) and the names that were removed.
//!
//! The JSON shape is src/work/operator/catalog.js `catalog()`'s: `[{name, group, doc, args: [{name, type, optional, hint}], oneOf,
//! allOrNone}]` for an action-layer command (its arguments from [`crate::skills`]' own schemas), `{name, group, meta: true, doc, args,
//! rcon?, label?}` for an operator command; sorted by group, then name. `label` (optional) is the text the dropdown shows instead of
//! the name. The doc texts are catalog.js's (which stays the BOT_RUNTIME=js list, frozen).

use super::proto::Error;
use super::Service;
use crate::proto::json::Json;
use crate::skills::runner::j;
use std::sync::Arc;

/// The visible commands with their group: exactly what the dropdown lists.
pub const VISIBLE: [(&str, &str); 22] = [
    ("go", "Movement"),
    ("surface", "Movement"),
    ("stop", "Movement"),
    ("mine", "Blocks"),
    ("place", "Blocks"),
    ("pour", "Blocks"),
    ("activate", "Blocks"),
    ("build_bridge", "Blocks"),
    ("obtain", "Items"),
    ("craft", "Items"),
    ("smelt", "Items"),
    ("deposit", "Items"),
    ("withdraw", "Items"),
    ("set_contents", "Items"),
    ("equip", "Items"),
    ("eat", "Items"),
    ("toss", "Items"),
    ("pickup", "Items"),
    ("attack", "Combat"),
    ("say", "Chat"),
    ("teleport", "Operator"),
    ("set_spawn", "Operator"),
];

/// Accepted by run_command but not listed: the harness scripts and old clients send them. `come`, `expert_walk` and `expert_escape`
/// become another command ([`canonical`]); the rest run as they are.
pub const HIDDEN: [&str; 9] = [
    "come",
    "expert_walk",
    "expert_escape",
    "move_to",
    "journey",
    "gather",
    "bridge",
    "look_at",
    "tunnel",
];

/// Removed from the Rust console (they were 501 here: never ported), with why.
pub const REMOVED: [(&str, &str); 3] = [
    (
        "trades",
        "the villager's merchant window (bot/trade.js) was never ported to the Rust client",
    ),
    (
        "trade",
        "the villager's merchant window and trade state machine (bot/trade.js) were never ported to the Rust client",
    ),
    (
        "break_bedrock",
        "the bedrock exploit (bot/bedrock.js) was only a frame and is not ported",
    ),
];

/// A name of the list or one of its hidden aliases (proto.rs CATALOG is exactly these).
pub fn listed_or_hidden(command: &str) -> bool {
    VISIBLE.iter().any(|(n, _)| *n == command) || HIDDEN.contains(&command)
}

/// The refusal of a removed command (None: not removed).
pub fn removed(command: &str) -> Option<String> {
    REMOVED.iter().find(|(n, _)| *n == command).map(|(n, why)| {
        format!("command {n} was removed from the console on BOT_RUNTIME=rust: {why} (docs/proposed/bot-rust/unit-console-commands.md)")
    })
}

/// A hidden alias as the command it runs (args already checked under the old name): come -> go {player}, expert_walk -> go {x, y, z},
/// expert_escape -> surface; anything else unchanged. Only the alias's own keys are carried over.
pub fn canonical(command: &str, args: &Json) -> (String, Json) {
    let keep = |keys: &[&str]| {
        j::o(
            keys.iter()
                .filter(|k| !args.get(k).absent())
                .map(|k| (*k, args.get(k).clone()))
                .collect(),
        )
    };
    match command {
        "come" => ("go".into(), keep(&["player"])),
        "expert_walk" => ("go".into(), keep(&["x", "y", "z"])),
        "expert_escape" => ("surface".into(), j::o(vec![])),
        c => (c.to_string(), args.clone()),
    }
}

/// catalog.js DOC (the action-layer commands that are listed).
fn skill_doc(name: &str) -> &'static str {
    match name {
        "mine" => "Walk up to a block, pick the right tool, dig it and collect the drop.",
        "place" => "Place a block item into a cell, against any solid neighbour. Mod items use their full name (create:cogwheel).",
        "pour" => "Empty a water or lava bucket: a source in the (empty) cell, or, with waterlog, the water of the stairs, slab or trapdoor in the cell.",
        "activate" => "Right-click a block (door, lever, chest, ...), optionally holding an item, optionally sneaking.",
        "pickup" => "Walk to a dropped item (by entity, or by item name) and pick it up.",
        "attack" => "Fight an entity until it is dead (pick it from the nearby list).",
        "equip" => "Hold an item or put it on (hand, off hand, armour slot).",
        "eat" => "Eat food from the inventory (any food, or a chosen one).",
        "toss" => "Drop items on the ground.",
        "craft" => "Craft an item (at a crafting table if x y z is given, otherwise in the 2x2 grid).",
        "smelt" => "Smelt in a furnace (x y z) with fuel from the inventory.",
        "deposit" => "Walk to a chest and put items into it.",
        "withdraw" => "Walk to a chest and take items out.",
        "set_contents" => "Make a container (chest, barrel, hopper, dropper, shulker box) hold given items in given slots, from the pack (a sorter's filter hopper), or the fewest of an item that make a comparator read a strength 0-15; exact empties every other slot.",
        _ => "",
    }
}

/// catalog.js HIDDEN: work-layer arguments of `place` (a placement recipe, the block an item makes): not for a form.
const HIDE_ARGS: [&str; 3] = ["recipe", "block", "partial"];

/// catalog.js HINT
fn hint(a: &str) -> &str {
    match a {
        "contents" => "slots: [{slot, item, count}]",
        "signal" => "comparator strength 0-15",
        "exact" => "empty the other slots",
        "waterlog" => "water the block itself",
        "x" => "x",
        "y" => "y (feet level)",
        "z" => "z",
        "entity" => "nearby entity",
        "item" => "item",
        "count" => "count",
        "dest" => "where",
        "dir" => "direction",
        "dy" => "slope",
        "fluid" => "fill water or lava",
        "sneak" => "sneak",
        "collect" => "pick up the drop (default yes)",
        "blind" => "dig without line of sight",
        other => other,
    }
}

fn arg(name: &str, ty: &str, optional: bool, hint: &str) -> Json {
    j::o(vec![
        ("name", j::s(name)),
        ("type", j::s(ty)),
        ("optional", j::b(optional)),
        ("hint", j::s(hint)),
    ])
}

fn names(v: &[&str]) -> Json {
    j::a(v.iter().map(|s| j::s(s)).collect())
}

/// An action-layer command's entry: its arguments from the skills' schema.
fn skill_entry(name: &str, group: &str) -> Json {
    let (fields, one_of, all_or_none) = crate::skills::schema(name).unwrap_or_default();
    let args = fields
        .iter()
        .filter(|(a, _, _)| !HIDE_ARGS.contains(a))
        .map(|(a, t, opt)| arg(a, t, *opt, hint(a)))
        .collect();
    j::o(vec![
        ("name", j::s(name)),
        ("group", j::s(group)),
        ("doc", j::s(skill_doc(name))),
        ("args", j::a(args)),
        (
            "oneOf",
            if one_of.is_empty() {
                Json::Null
            } else {
                j::a(one_of.iter().map(|g| names(g)).collect())
            },
        ),
        (
            "allOrNone",
            if all_or_none.is_empty() {
                Json::Null
            } else {
                names(&all_or_none)
            },
        ),
    ])
}

/// An operator command's entry (catalog.js META).
fn meta_entry(name: &str, group: &str) -> Json {
    let xyz_opt = || {
        vec![
            arg("x", "int", true, "x"),
            arg("y", "int", true, "y (feet level)"),
            arg("z", "int", true, "z"),
        ]
    };
    let (doc, args, extra): (&str, Vec<Json>, Vec<(&str, Json)>) = match name {
        "go" => (
            "Go to a block (x, y, z), or to a player: the one chosen, else the only player on the server who is not a bot (with several, say which one). Far targets are walked in legs; a target in another dimension (dim, or the player's) is reached through a tagged gate (portal) that leads there, never by a server move. Following a player, the bot walks again when the player has moved on (up to 5 rounds) and stops within 3 blocks.",
            {
                let mut v = xyz_opt();
                v.push(arg("player", "player", true, "player (default: the operator)"));
                v.push(arg(
                    "dim",
                    "dim",
                    true,
                    "another dimension (with x, y, z): overworld, nether, end or an id",
                ));
                v
            },
            vec![("allOrNone", names(&["x", "y", "z"]))],
        ),
        "surface" => (
            "Get out to the surface: the nearest cell under the open sky (out of a cave, a shaft, a pit), walking, digging and, where nothing else works, climbing on temporary blocks that are taken away again.",
            vec![],
            vec![("label", j::s("get out to the surface"))],
        ),
        "stop" => ("Cancel what the bot is doing right now.", vec![], vec![]),
        "build_bridge" => (
            "Build a bridge of `length` blocks (default 30) from where the bot stands, level, toward east, west, south or north. The bridge is the work: it stays (no temporary block). The bot sneaks to each edge, places the block against the side face and steps on; it ends standing on the last block.",
            vec![
                arg("dir", "text", false, "east, west, south or north"),
                arg("length", "int", true, "1..64 (default 30)"),
            ],
            vec![],
        ),
        "obtain" => (
            "Have this many of an item in the pack: it is mined, smelted or crafted as the item needs (a crafting table or furnace is made and put down when none is near, fuel is found). wood, stone (smelted), iron (ingots) are accepted names.",
            vec![
                arg(
                    "item",
                    "item",
                    false,
                    "oak_log, cobblestone, stone, iron_ingot, iron_block, crafting_table ... (wood = any log)",
                ),
                arg("count", "count", false, "how many to have in the pack"),
            ],
            vec![],
        ),
        "say" => (
            "Say something in chat (not a command: text starting with / is refused).",
            vec![arg("text", "text", false, "text")],
            vec![],
        ),
        "teleport" => (
            "Teleport the bot (server command): to a player, or to coordinates. Refused while \"Server moves\" on the Automation page is off (the default since 2026-11-10).",
            {
                let mut v = vec![arg("player", "player", true, "player")];
                v.extend(vec![
                    arg("x", "int", true, "x"),
                    arg("y", "int", true, "y"),
                    arg("z", "int", true, "z"),
                ]);
                v.push(arg(
                    "dim",
                    "dim",
                    true,
                    "another dimension (with x, y, z): overworld, nether, end or an id",
                ));
                v
            },
            vec![("rcon", j::b(true))],
        ),
        "set_spawn" => (
            "Set the respawn point at a bed (touch it; at night the bot lies down and gets up at once). Bots sent together line up at the bed in name order, one at a time, each with a time limit; one that fails is sent away and the next goes. Give the bed's x y z, or none for the nearest bed.",
            xyz_opt(),
            vec![],
        ),
        _ => ("", vec![], vec![]),
    };
    let mut kv = vec![
        ("name", j::s(name)),
        ("group", j::s(group)),
        ("meta", j::b(true)),
        ("doc", j::s(doc)),
        ("args", j::a(args)),
    ];
    kv.extend(extra);
    j::o(kv)
}

/// The catalog: the [`VISIBLE`] commands, sorted by group, then name.
pub fn entries() -> Vec<Json> {
    let mut v: Vec<(&str, &str)> = VISIBLE.to_vec();
    v.sort_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(b.0)));
    v.into_iter()
        .map(|(n, g)| {
            if crate::skills::COMMANDS.contains(&n) {
                skill_entry(n, g)
            } else {
                meta_entry(n, g)
            }
        })
        .collect()
}

/// Method `catalog`: the console's command list.
pub fn catalog(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Ok(j::a(entries()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Json {
        Json::parse(s).unwrap_or(Json::Null)
    }

    #[test]
    fn console_cmds_catalog_lists_exactly_the_22() {
        let e = entries();
        let got: Vec<(String, String)> = e
            .iter()
            .map(|x| {
                (
                    x.get("name").str().unwrap_or("").to_string(),
                    x.get("group").str().unwrap_or("").to_string(),
                )
            })
            .collect();
        assert_eq!(got.len(), 22);
        let mut want: Vec<(String, String)> = VISIBLE
            .iter()
            .map(|(n, g)| (n.to_string(), g.to_string()))
            .collect();
        want.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        assert_eq!(got, want, "sorted by group, then name");
        let groups = |g: &str| -> Vec<&str> {
            let mut v: Vec<&str> = VISIBLE
                .iter()
                .filter(|(_, x)| *x == g)
                .map(|(n, _)| *n)
                .collect();
            v.sort_unstable();
            v
        };
        assert_eq!(groups("Movement"), ["go", "stop", "surface"]);
        assert_eq!(
            groups("Blocks"),
            ["activate", "build_bridge", "mine", "place", "pour"]
        );
        assert_eq!(
            groups("Items"),
            [
                "craft",
                "deposit",
                "eat",
                "equip",
                "obtain",
                "pickup",
                "set_contents",
                "smelt",
                "toss",
                "withdraw"
            ]
        );
        assert_eq!(groups("Combat"), ["attack"]);
        assert_eq!(groups("Chat"), ["say"]);
        assert_eq!(groups("Operator"), ["set_spawn", "teleport"]);
        for x in &e {
            let n = x.get("name").str().unwrap_or("");
            assert!(
                !x.get("doc").str().unwrap_or("").is_empty(),
                "{n} has a doc"
            );
            for g in x.get("args").items() {
                assert!(g.get("name").str().is_some() && g.get("type").str().is_some());
                assert!(g.get("optional").bool().is_some() && g.get("hint").str().is_some());
            }
            // every listed name is accepted by the protocol; none of the hidden or removed ones is listed
            assert!(super::super::proto::CATALOG.contains(&n), "{n}");
            assert!(!HIDDEN.contains(&n) && removed(n).is_none(), "{n}");
        }
        let by = |n: &str| e.iter().find(|x| x.get("name").str() == Some(n)).cloned();
        let go = by("go").unwrap_or(Json::Null);
        let gn: Vec<&str> = go
            .get("args")
            .items()
            .iter()
            .filter_map(|g| g.get("name").str())
            .collect();
        assert_eq!(gn, ["x", "y", "z", "player", "dim"]);
        assert_eq!(go.get("meta").bool(), Some(true));
        assert_eq!(go.get("allOrNone").items().len(), 3);
        assert_eq!(
            by("surface").unwrap_or(Json::Null).get("label").str(),
            Some("get out to the surface")
        );
        assert_eq!(
            by("teleport").unwrap_or(Json::Null).get("rcon").bool(),
            Some(true)
        );
        // action-layer arguments come from the skills' schemas; place's work-layer arguments are hidden
        let place = by("place").unwrap_or(Json::Null);
        let pn: Vec<&str> = place
            .get("args")
            .items()
            .iter()
            .filter_map(|g| g.get("name").str())
            .collect();
        assert_eq!(pn, ["x", "y", "z", "item", "fluid", "temp", "blind"]);
        assert!(place.get("oneOf").is_null() && place.get("meta").absent());
        assert_eq!(
            by("pickup")
                .unwrap_or(Json::Null)
                .get("oneOf")
                .items()
                .len(),
            2
        );
        assert_eq!(
            by("craft")
                .unwrap_or(Json::Null)
                .get("allOrNone")
                .items()
                .len(),
            3
        );
    }

    #[test]
    fn console_cmds_aliases_and_removed() {
        assert_eq!(
            canonical("come", &a(r#"{"player":"Steve"}"#)),
            ("go".to_string(), a(r#"{"player":"Steve"}"#))
        );
        assert_eq!(canonical("come", &a("{}")), ("go".to_string(), a("{}")));
        assert_eq!(
            canonical("expert_walk", &a(r#"{"x":1,"y":2,"z":3}"#)),
            ("go".to_string(), a(r#"{"x":1,"y":2,"z":3}"#))
        );
        assert_eq!(
            canonical("expert_escape", &a(r#"{"x":1,"y":2,"z":3}"#)),
            ("surface".to_string(), a("{}"))
        );
        for c in [
            "move_to", "journey", "gather", "bridge", "look_at", "tunnel",
        ] {
            let x = a(r#"{"x":1,"z":3}"#);
            assert_eq!(canonical(c, &x), (c.to_string(), x.clone()));
            assert!(
                super::super::proto::CATALOG.contains(&c),
                "{c} stays accepted"
            );
        }
        for (c, _) in REMOVED {
            assert!(removed(c).is_some_and(|m| m.contains(c) && m.contains("removed")));
            assert!(!super::super::proto::CATALOG.contains(&c));
        }
        assert_eq!(removed("go"), None);
        assert_eq!(
            super::super::proto::CATALOG.len(),
            VISIBLE.len() + HIDDEN.len()
        );
    }
}
