//! The data side of src/native/inventory/contents.js the build target reads: `fromBlockEntity` (a block entity's `Items`) and
//! `blueprintContainers` (the containers of a blueprint whose block entity holds items, as set_contents goals; a double chest is one goal of
//! 54 slots at its right half). The click planning (`planClicks`, `compare`, `signalOf`) is the inventory's and is not here.

use crate::proto::nbt::Nbt;
use crate::work::jobs::blueprint::{Blueprint, BpBlock};
use crate::work::js;
use crate::work::nbtfile::{js_string, list, simple_is_empty, simple_number, simple_truthy};
use crate::work::pat::{bare, shulker};
use std::collections::{HashMap, HashSet};

/// One stack of a goal: slot, item (bare), count.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub slot: f64,
    pub item: String,
    pub count: f64,
}

/// A stack's `components` (1.21) or `tag` (1.20 and older) that makes it no different from a fresh stack of its item: only a zero damage
/// or repair cost (`{Damage: 0}`, `{"minecraft:damage": 0}`). Litematica saves every unused tool that way: the 2x Speed SSI filter's four shears
/// (bp-survey `contents_wrong`). A fresh stack from the supply is such a stack, so it is a goal like a plain one.
pub fn plain_extra(e: &Nbt) -> bool {
    match e {
        Nbt::Compound(m) => m.iter().all(|(k, v)| {
            matches!(
                k.as_str(),
                "Damage" | "RepairCost" | "minecraft:damage" | "minecraft:repair_cost"
            ) && simple_number(v) == 0.0
        }),
        _ => simple_is_empty(e),
    }
}

/// `fromBlockEntity(be)` as (stacks without components, how many had components). A stack whose components are only a zero damage counts
/// as plain (`plain_extra`); renamed stacks, filled boxes and the rest are skipped (no named or filled stock in the supply).
pub fn from_block_entity(be: &Nbt) -> (Vec<Slot>, usize) {
    let items = match be.get("Items") {
        Some(l @ Nbt::List(..)) => list(l),
        _ => &[],
    };
    let mut keep: Vec<Slot> = Vec::new();
    let mut skipped = 0usize;
    for it in items {
        let Some(id) = it.get("id").filter(|v| simple_truthy(v)) else {
            continue;
        };
        let slot = it.get("Slot").map(simple_number).unwrap_or(f64::NAN);
        let count = match it.get("count").or_else(|| it.get("Count")) {
            Some(c) => simple_number(c),
            None => 1.0,
        };
        if !(slot.fract() == 0.0 && slot.is_finite())
            || slot < 0.0
            || count.is_nan()
            || count <= 0.0
        {
            continue;
        }
        let extra = it.get("components").or_else(|| it.get("tag"));
        if extra.is_some_and(|e| !plain_extra(e)) {
            skipped += 1;
            continue;
        }
        keep.push(Slot {
            slot,
            item: bare(&js_string(id)).to_string(),
            count,
        });
    }
    keep.sort_by(|a, b| a.slot.total_cmp(&b.slot));
    (keep, skipped)
}

/// `CONTAINER`: the screens set_contents can fill.
pub fn is_container(n: &str) -> bool {
    matches!(
        n,
        "chest" | "trapped_chest" | "barrel" | "hopper" | "dropper" | "dispenser"
    ) || shulker(n)
}

/// Blocks a hopper pushes into or pulls out of.
pub fn has_inventory(n: &str) -> bool {
    is_container(n)
        || matches!(
            n,
            "furnace"
                | "blast_furnace"
                | "smoker"
                | "brewing_stand"
                | "crafter"
                | "composter"
                | "chiseled_bookshelf"
                | "decorated_pot"
                | "jukebox"
        )
}

fn step(d: &str) -> Option<(i32, i32)> {
    Some(match d {
        "north" => (0, -1),
        "east" => (1, 0),
        "south" => (0, 1),
        "west" => (-1, 0),
        _ => return None,
    })
}

/// `chestHalf(b, p)`: (is the first = right half, the partner's cell).
fn chest_half(
    b: &BpBlock,
    name: &str,
    props: &[(String, String)],
) -> Option<(bool, (i32, i32, i32))> {
    let t = js::get(props, "type")?;
    let f = js::get(props, "facing")?;
    if !matches!(bare(name), "chest" | "trapped_chest") || (t != "left" && t != "right") {
        return None;
    }
    step(f)?;
    let turn = if t == "left" {
        super::rules::cw(f)
    } else {
        super::rules::ccw(f)
    };
    let (dx, dz) = step(turn?)?;
    Some((t == "right", (b.x + dx, b.y, b.z + dz)))
}

/// The containers of a blueprint (world cells) with stacks `from_block_entity` skips. The halves of a double chest count apart.
pub fn unset_containers(bp: &Blueprint, origin: [i32; 3]) -> Vec<(i32, i32, i32)> {
    bp.blocks
        .iter()
        .filter(|b| {
            bp.palette
                .get(b.s as usize)
                .is_some_and(|p| is_container(bare(&p.name)))
                && b.nbt.as_ref().is_some_and(|n| from_block_entity(n).1 > 0)
        })
        .map(|b| (origin[0] + b.x, origin[1] + b.y, origin[2] + b.z))
        .collect()
}

/// A container goal of a blueprint, in world cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Container {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block: String,
    pub double: bool,
    pub skipped: usize,
    pub contents: Vec<Slot>,
}

/// `blueprintContainers(bp, origin)`.
pub fn blueprint_containers(bp: &Blueprint, origin: [i32; 3]) -> Vec<Container> {
    let mut at: HashMap<(i32, i32, i32), &BpBlock> = HashMap::new();
    for b in &bp.blocks {
        at.insert((b.x, b.y, b.z), b);
    }
    let items_of = |b: &BpBlock| match &b.nbt {
        Some(n) => from_block_entity(n),
        None => (Vec::new(), 0),
    };
    let mut done: HashSet<(i32, i32, i32)> = HashSet::new();
    let mut out = Vec::new();
    for b in &bp.blocks {
        let key = (b.x, b.y, b.z);
        if done.contains(&key) {
            continue;
        }
        let Some(p) = bp.palette.get(b.s as usize) else {
            continue;
        };
        let name = bare(&p.name);
        if !is_container(name) {
            continue;
        }
        let half = chest_half(b, &p.name, &p.props);
        let mut cell = b;
        let (contents, skipped, double);
        let other = half.and_then(|(_, partner)| at.get(&partner).copied());
        let pair = match (half, other) {
            (Some((first, partner)), Some(o)) => {
                let op = bp.palette.get(o.s as usize);
                let oh = op.and_then(|op| chest_half(o, &op.name, &op.props));
                match (op, oh) {
                    (Some(op), Some((ofirst, opartner)))
                        if bare(&op.name) == name && ofirst != first && opartner == key =>
                    {
                        Some((first, partner, o))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some((first, partner, o)) = pair {
            done.insert(partner);
            double = true;
            let (fb, sb) = if first { (b, o) } else { (o, b) };
            let (a, sa) = items_of(fb);
            let (c, sc) = items_of(sb);
            cell = fb;
            let mut all = a;
            all.extend(c.into_iter().map(|s| Slot {
                slot: s.slot + 27.0,
                ..s
            }));
            contents = all;
            skipped = sa + sc;
        } else {
            let (k, s) = items_of(b);
            contents = k;
            skipped = s;
            double = false;
        }
        if contents.is_empty() {
            continue;
        }
        out.push(Container {
            x: origin[0] + cell.x,
            y: origin[1] + cell.y,
            z: origin[2] + cell.z,
            block: name.to_string(),
            double,
            skipped,
            contents,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(slot: i8, id: &str, extra: Option<(&str, Nbt)>) -> Nbt {
        let mut m = vec![
            ("Slot".to_string(), Nbt::Byte(slot)),
            ("id".to_string(), Nbt::String(id.to_string())),
            ("Count".to_string(), Nbt::Byte(1)),
        ];
        if let Some((k, v)) = extra {
            m.push((k.to_string(), v));
        }
        Nbt::Compound(m)
    }

    fn c(kv: &[(&str, Nbt)]) -> Nbt {
        Nbt::Compound(kv.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
    }

    /// bp-survey contents_wrong: the 2x Speed SSI filter's lower hopper (redstone, four shears saved as `tag: {Damage: 0}`) and its upper one
    /// (redstone, renamed structure voids). Unused tools are goals; renamed and damaged stacks are skipped and counted.
    #[test]
    fn contents_zero_damage_is_plain() {
        let named = c(&[("display", c(&[("Name", Nbt::String("\"Dummy\"".into()))]))]);
        let be = c(&[(
            "Items",
            Nbt::List(
                10,
                vec![
                    stack(0, "minecraft:redstone", None),
                    stack(
                        1,
                        "minecraft:shears",
                        Some(("tag", c(&[("Damage", Nbt::Int(0))]))),
                    ),
                    stack(
                        2,
                        "minecraft:shears",
                        Some(("components", c(&[("minecraft:damage", Nbt::Int(0))]))),
                    ),
                    stack(
                        3,
                        "minecraft:shears",
                        Some(("tag", c(&[("Damage", Nbt::Int(7))]))),
                    ),
                    stack(4, "minecraft:structure_void", Some(("tag", named))),
                    stack(5, "minecraft:stone", Some(("tag", c(&[])))),
                ],
            ),
        )]);
        let (keep, skipped) = from_block_entity(&be);
        let got: Vec<(f64, &str)> = keep.iter().map(|s| (s.slot, s.item.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (0.0, "redstone"),
                (1.0, "shears"),
                (2.0, "shears"),
                (5.0, "stone")
            ]
        );
        assert_eq!(skipped, 2);
    }
}
