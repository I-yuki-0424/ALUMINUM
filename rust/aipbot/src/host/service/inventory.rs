//! Inventories: a target's items, stack moves, the Ender Storage view and the kit (console port; docs/proposed/bot-rust/unit-console-inventory.md).
//!
//! Port of src/work/operator/inventory.js (`target`, `read`, `move`, `moveAll`), src/work/service/inventories.js (`inventory`, `moveStack`,
//! `moveAllStacks`, `_enderView`, `_isEnder`, `_durability`, `_botSlots`), src/work/service/ender.js (`enderStorage`) and src/work/service/operator.js
//! (`kitBot`). The first half of this file is pure: command text builders and reply parsers over a `run` function (one console command -> its reply),
//! the same shape as the JS `run`; the second half is the glue over the host's RCON ([`RconLink::command_if`] with [`console_allowed`], a closed list of
//! exactly the command forms written here) and the host's own state (sites, bot snapshots, registry, world folder, notes).
//!
//! A request runs on its connection's reader thread and waits for each reply (at most `RCON_WAIT`); a long `move_all_stacks` therefore holds that
//! connection's other requests for its duration (a few round trips per stack).

use super::operator::{item_ok, player_ok};
use super::proto::Error;
use super::{lock, wall, Service};
use crate::proto::json::Json;
use crate::proto::nbt::Nbt;
use crate::skills::runner::j;
use crate::work::js::{locale_cmp, num_str};
use crate::work::shared::read;
use crate::work::world::enderstorage as es;
use crate::work::world::snbt::{self, Snbt};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Res<T> = Result<T, String>;
/// One console command -> its reply text (the JS `run(cmd)`).
type Run<'a> = &'a mut dyn FnMut(&str) -> Res<String>;

/// How long one RCON reply may take.
const RCON_WAIT: Duration = Duration::from_secs(20);
/// inventory.js: coordinates and the height range a block target may name.
const COORD: i64 = 29_999_000;
const HEIGHT: i64 = 4096;
/// The kit a bot is brought up to (common.js DEFAULT_KIT: item, minimum, give). The request carries only the bot's name: the service option `kit` is not read here.
const DEFAULT_KIT: [(&str, i64, i64); 3] = [
    ("iron_pickaxe", 2, 3),
    ("cobblestone", 32, 64),
    ("bread", 8, 16),
];
const ENDER_MOVE: &str = "an Ender Storage chest cannot be filled or emptied from the console (its items belong to its colours): use a bot, deposit / withdraw on the Commands page";
const TARGET_MSG: &str = "target must be {type:\"entity\",name} or {type:\"block\",x,y,z}";

// ---- targets and slots ----------------------------------------------------------------------------------------------------------

/// inventory.js `target`: an entity (a player or a bot) or a block.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Entity(String),
    Block(i32, i32, i32),
}

fn coord(v: &Json, what: &str, lim: i64) -> Res<i32> {
    let n = v.int().ok_or(format!("{what} must be an integer"))?;
    if n.abs() > lim {
        return Err(format!("{what} out of range"));
    }
    Ok(n as i32)
}

/// inventory.js `target(t)` with closed validation: a name is 1-16 letters, digits or `_`; coordinates are integers within +-29,999,000 (y within +-4096).
pub fn target(t: &Json) -> Res<Target> {
    match t.get("type").str() {
        Some("entity") => match t.get("name").str() {
            Some(n) if player_ok(n) => Ok(Target::Entity(n.to_string())),
            _ => Err(TARGET_MSG.into()),
        },
        Some("block") => Ok(Target::Block(
            coord(t.get("x"), "x", COORD)?,
            coord(t.get("y"), "y", HEIGHT)?,
            coord(t.get("z"), "z", COORD)?,
        )),
        _ => Err(TARGET_MSG.into()),
    }
}

/// `entity NAME` / `block X Y Z`
fn refer(t: &Target) -> String {
    match t {
        Target::Entity(n) => format!("entity {n}"),
        Target::Block(x, y, z) => format!("block {x} {y} {z}"),
    }
}

fn int_arg(v: &Json, what: &str) -> Res<i64> {
    v.int().ok_or(format!("{what} must be an integer"))
}

/// inventory.js `slotName`: entity -> hotbar.N / inventory.N / armor.* / weapon.offhand; block -> container.N.
pub fn slot_name(t: &Target, n: i64) -> Res<String> {
    match t {
        Target::Block(..) => {
            if !(0..=53).contains(&n) {
                return Err("slot outside 0-53".into());
            }
            Ok(format!("container.{n}"))
        }
        Target::Entity(_) => match n {
            0..=8 => Ok(format!("hotbar.{n}")),
            9..=35 => Ok(format!("inventory.{}", n - 9)),
            100 => Ok("armor.feet".into()),
            101 => Ok("armor.legs".into()),
            102 => Ok("armor.chest".into()),
            103 => Ok("armor.head".into()),
            -106 => Ok("weapon.offhand".into()),
            _ => Err(format!("no such player slot {n}")),
        },
    }
}

// ---- the stacks of a reply ------------------------------------------------------------------------------------------------------

/// SNBT -> the JSON value JS would hold (numbers lose their suffix, compounds keep their order).
fn snbt_json(s: &Snbt) -> Json {
    match s {
        Snbt::Obj(o) => Json::Obj(o.iter().map(|(k, v)| (k.clone(), snbt_json(v))).collect()),
        Snbt::Arr(a) => Json::Arr(a.iter().map(snbt_json).collect()),
        Snbt::Str(x) => Json::Str(x.clone()),
        Snbt::Num(x) => Json::Num(*x),
        Snbt::Bool(b) => Json::Bool(*b),
    }
}

/// `String(v)` of a scalar of a reply.
fn text_of_scalar(s: &Snbt) -> String {
    match s {
        Snbt::Str(x) => x.clone(),
        Snbt::Num(x) => num_str(*x),
        Snbt::Bool(b) => b.to_string(),
        Snbt::Arr(_) => "[object Object]".into(),
        Snbt::Obj(_) => "[object Object]".into(),
    }
}

/// The first `n` UTF-16 units of a string (JS `slice(0, n)`).
fn slice16(s: &str, n: usize) -> String {
    let u: Vec<u16> = s.encode_utf16().take(n).collect();
    String::from_utf16_lossy(&u)
}

/// `s.tag && Object.keys(s.tag).length`
fn has_keys(v: &Json) -> bool {
    match v {
        Json::Obj(o) => !o.is_empty(),
        Json::Arr(a) => !a.is_empty(),
        Json::Str(s) => !s.is_empty(),
        _ => false,
    }
}

/// A stack of a reply (inventory.js `stack`).
#[derive(Clone, Debug)]
struct Stack {
    slot: i64,
    id: String,
    count: f64,
    /// 1.20: `tag`; 1.20.5 and later: `components` (both are read)
    tag: Option<Json>,
    components: Option<Json>,
}

fn stack_of(s: &Snbt) -> Option<Stack> {
    let Snbt::Obj(_) = s else { return None };
    let slot = match s.get("Slot") {
        Some(Snbt::Num(x)) if x.fract() == 0.0 => *x as i64,
        _ => return None,
    };
    let id = s
        .get("id")
        .map_or_else(|| "undefined".to_string(), text_of_scalar);
    let count = match s.get("Count").or_else(|| s.get("count")) {
        Some(Snbt::Num(x)) => *x,
        Some(_) => f64::NAN,
        None => 1.0,
    };
    let keep = |k: &str| s.get(k).map(snbt_json).filter(has_keys);
    Some(Stack {
        slot,
        id,
        count,
        tag: keep("tag"),
        components: keep("components"),
    })
}

/// inventory.js `textOf`: the text of a JSON text component (a string, or `{text}`); what does not parse is cut to 60 units.
fn text_of(json: &str) -> Option<String> {
    match Json::parse(json) {
        Ok(Json::Str(s)) => Some(s),
        Ok(v) => v
            .get("text")
            .str()
            .filter(|t| !t.is_empty())
            .map(str::to_string),
        Err(_) => Some(slice16(json, 60)),
    }
}

/// What the page shows of a stack (inventory.js `view`, then inventories.js `_durability`: `name`, `max`, `left`).
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub slot: i64,
    pub id: String,
    pub count: f64,
    pub label: Option<String>,
    pub damage: Option<f64>,
    pub max: Option<f64>,
    pub enchanted: bool,
    pub nbt: Option<String>,
    pub name: Option<String>,
    pub left: Option<f64>,
}

impl View {
    fn json(&self) -> Json {
        let num = |v: Option<f64>| v.map_or(Json::Null, j::n);
        let mut o = vec![
            ("slot", j::i(self.slot)),
            ("id", j::s(&self.id)),
            ("count", j::n(self.count)),
            ("label", j::opt_s(self.label.as_deref())),
            ("damage", num(self.damage)),
        ];
        if let Some(m) = self.max {
            o.push(("max", j::n(m)));
        }
        o.push(("enchanted", j::b(self.enchanted)));
        o.push(("nbt", j::opt_s(self.nbt.as_deref())));
        if let Some(n) = &self.name {
            o.push(("name", j::s(n)));
        }
        if let Some(l) = self.left {
            o.push(("left", j::n(l)));
        }
        j::o(o)
    }
}

fn view(s: &Stack) -> View {
    let none = Json::Null;
    let t = s.tag.as_ref().unwrap_or(&none);
    let c = s.components.as_ref().unwrap_or(&none);
    let label = match (
        t.get("display").get("Name").str(),
        c.get("minecraft:custom_name").str(),
    ) {
        (Some(n), _) => text_of(n),
        (None, Some(n)) => text_of(n),
        _ => None,
    };
    let damage = t
        .get("Damage")
        .num()
        .or_else(|| c.get("minecraft:damage").num());
    let ench = c.get("minecraft:enchantments").get("levels");
    let enchanted = !t.get("Enchantments").items().is_empty()
        || ench.obj().iter().next().is_some()
        || c.get("minecraft:enchantment_glint_override").num() == Some(1.0);
    let extra = s.tag.as_ref().or(s.components.as_ref());
    View {
        slot: s.slot,
        id: s.id.clone(),
        count: s.count,
        label,
        damage,
        max: c.get("minecraft:max_damage").num(),
        enchanted,
        nbt: extra.map(|e| slice16(&e.to_string(), 400)),
        name: None,
        left: None,
    }
}

/// A read target: `{ kind, id?, size, slots }`.
#[derive(Clone, Debug, PartialEq)]
pub struct Contents {
    pub kind: &'static str,
    pub id: Option<String>,
    pub size: i64,
    pub slots: Vec<View>,
    pub read_only: Option<String>,
}

impl Contents {
    fn json(&self) -> Json {
        let mut o = vec![("kind", j::s(self.kind))];
        if let Some(id) = &self.id {
            o.push(("id", j::s(id)));
        }
        o.push(("size", j::i(self.size)));
        o.push(("slots", j::a(self.slots.iter().map(View::json).collect())));
        if let Some(note) = &self.read_only {
            o.push(("readOnly", j::b(true)));
            o.push(("note", j::s(note)));
        }
        j::o(o)
    }
}

fn container_size(base: &str) -> i64 {
    match base {
        "chest" | "trapped_chest" | "barrel" | "shulker_box" | "ender_chest" => 27,
        "hopper" | "brewing_stand" => 5,
        "dropper" | "dispenser" => 9,
        "furnace" | "blast_furnace" | "smoker" => 3,
        _ => 27,
    }
}

fn strip_ansi(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '\x1b' && cs.get(i + 1) == Some(&'[') {
            let mut k = i + 2;
            while k < cs.len() && (cs[k].is_ascii_digit() || cs[k] == ';') {
                k += 1;
            }
            if cs.get(k) == Some(&'m') {
                i = k + 1;
                continue;
            }
        }
        out.push(cs[i]);
        i += 1;
    }
    out
}

/// inventory.js `read`: a player's (or bot's) inventory with `data get entity`, a container's items with `data get block`.
pub fn read_target(run: Run, t: &Target) -> Res<Contents> {
    match t {
        Target::Entity(n) => {
            let r = run(&format!("data get entity {n} Inventory"))?;
            let items = match snbt::from_reply(&r)? {
                Snbt::Arr(a) => a,
                _ => Vec::new(),
            };
            Ok(Contents {
                kind: "player",
                id: None,
                size: 36,
                slots: items
                    .iter()
                    .filter_map(stack_of)
                    .map(|s| view(&s))
                    .collect(),
                read_only: None,
            })
        }
        Target::Block(x, y, z) => {
            let id = run(&format!("data get block {x} {y} {z} id"))
                .and_then(|r| snbt::from_reply(&r))
                .map(|v| text_of_scalar(&v))
                .map_err(|_| format!("no block entity at {x} {y} {z}"))?;
            // an empty container: the server says it has no Items
            let items = match run(&format!("data get block {x} {y} {z} Items"))
                .and_then(|r| snbt::from_reply(&r))
            {
                Ok(Snbt::Arr(a)) => a,
                _ => Vec::new(),
            };
            let stacks: Vec<Stack> = items.iter().filter_map(stack_of).collect();
            let base = id.strip_prefix("minecraft:").unwrap_or(&id);
            let highest = stacks.iter().map(|s| s.slot + 1).fold(0, i64::max);
            Ok(Contents {
                kind: "container",
                size: container_size(base).max(highest),
                id: Some(id.clone()),
                slots: stacks.iter().map(view).collect(),
                read_only: None,
            })
        }
    }
}

/// The slots of a target a stack may move into, in order of preference (inventory.js `freeSlots`).
fn free_slots(t: &Target, st: &Contents) -> Vec<i64> {
    let used: Vec<i64> = st.slots.iter().map(|s| s.slot).collect();
    let order: Vec<i64> = match t {
        Target::Entity(_) => (0..36).collect(),
        Target::Block(..) => (0..st.size).collect(),
    };
    order.into_iter().filter(|n| !used.contains(n)).collect()
}

/// A moved stack: what the page and the note show.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub id: String,
    pub count: f64,
    pub from: i64,
    pub to: i64,
}

/// `Replaced ...` is the server's answer to a good `item replace`.
fn replaced(r: &str) -> (bool, String) {
    let t = strip_ansi(r);
    let t = t.trim().to_string();
    (t.to_ascii_lowercase().starts_with("replaced"), t)
}

/// inventory.js `move`: copy one stack to the destination slot (refused unless that slot is empty, read fresh), then clear the source slot.
/// `dst_slot` None = the first free slot.
pub fn move_one(
    run: Run,
    src: &Target,
    src_slot: i64,
    dst: &Target,
    dst_slot: Option<i64>,
) -> Res<Moved> {
    let s = read_target(run, src)?;
    let d = read_target(run, dst)?;
    let item = s
        .slots
        .iter()
        .find(|x| x.slot == src_slot)
        .ok_or("the source slot is empty")?;
    let dst_slot = match dst_slot {
        None => *free_slots(dst, &d)
            .first()
            .ok_or("no free slot in the destination")?,
        Some(n) => {
            if d.slots.iter().any(|x| x.slot == n) {
                return Err(
                    "the destination slot is occupied (drop on an empty slot, or use quick move)"
                        .into(),
                );
            }
            n
        }
    };
    let from = slot_name(src, src_slot)?;
    let to = slot_name(dst, dst_slot)?;
    let (ok, r) = replaced(&run(&format!(
        "item replace {} {to} from {} {from}",
        refer(dst),
        refer(src)
    ))?);
    if !ok {
        return Err(if r.is_empty() {
            "the server refused the move".to_string()
        } else {
            slice16(&r, 160)
        });
    }
    let (ok, c) = replaced(&run(&format!(
        "item replace {} {from} with minecraft:air",
        refer(src)
    ))?);
    if !ok {
        return Err(format!(
            "copied, but the source was not cleared: {}",
            slice16(&c, 120)
        ));
    }
    Ok(Moved {
        id: item.id.clone(),
        count: item.count,
        from: src_slot,
        to: dst_slot,
    })
}

/// inventory.js `moveAll`: every stack of `src` that fits into `dst`; stops at the first failure and reports what was moved.
pub fn move_all(run: Run, src: &Target, dst: &Target) -> Res<(Vec<Moved>, Option<String>)> {
    let s = read_target(run, src)?;
    let block = matches!(src, Target::Block(..));
    let mut moved = Vec::new();
    for item in s
        .slots
        .iter()
        .filter(|x| (0..36).contains(&x.slot) || block)
    {
        match move_one(run, src, item.slot, dst, None) {
            Ok(m) => moved.push(m),
            Err(e) => return Ok((moved, Some(e))),
        }
    }
    Ok((moved, None))
}

// ---- a bot's own view, durability ------------------------------------------------------------------------------------------------

/// inventories.js `_botSlots`: a bot's snapshot (window slot, name, count, damage, max durability) in the game's slot numbers.
pub fn bot_slots(items: &[(i64, String, i64, i64, Option<u32>)]) -> Contents {
    let game = |w: i64| match w {
        36..=44 => Some(w - 36),
        9..=35 => Some(w),
        5 => Some(103),
        6 => Some(102),
        7 => Some(101),
        8 => Some(100),
        45 => Some(-106),
        _ => None,
    };
    let slots = items
        .iter()
        .filter_map(|(w, name, count, damage, max)| {
            let slot = game(*w)?;
            Some(View {
                slot,
                id: if name.contains(':') {
                    name.clone()
                } else {
                    format!("minecraft:{name}")
                },
                count: *count as f64,
                label: None,
                damage: max.filter(|m| *m > 0).map(|_| *damage as f64),
                max: None,
                enchanted: false,
                nbt: None,
                name: None,
                left: None,
            })
        })
        .collect();
    Contents {
        kind: "player",
        id: None,
        size: 36,
        slots,
        read_only: None,
    }
}

/// An item of the registry: display name, maximum durability.
pub type ItemInfo = (String, Option<u32>);

/// inventories.js `_durability`: each stack's name and durability from the item registry (`lookup(name)` = display name, max durability).
pub fn durability(c: &mut Contents, lookup: &dyn Fn(&str) -> Option<ItemInfo>) {
    for sl in c.slots.iter_mut() {
        let bare = sl.id.strip_prefix("minecraft:").unwrap_or(&sl.id);
        if sl.id.contains(':') && bare == sl.id {
            continue;
        }
        let it = lookup(bare);
        if let Some((disp, _)) = &it {
            if !disp.is_empty() {
                sl.name = Some(disp.clone());
            }
        }
        let max = sl.max.filter(|m| *m != 0.0).or_else(|| {
            it.as_ref()
                .and_then(|(_, m)| m.map(f64::from))
                .filter(|m| *m != 0.0)
        });
        if let Some(m) = max {
            let used = sl.damage.filter(|d| !d.is_nan()).unwrap_or(0.0);
            sl.max = Some(m);
            sl.damage = Some(used);
            sl.left = Some(m - used);
        }
    }
}

// ---- the RCON forms --------------------------------------------------------------------------------------------------------------

fn digits(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}
fn cell(s: &str, lim: i64) -> bool {
    let d = s.strip_prefix('-').unwrap_or(s);
    digits(d, 8) && s.parse::<i64>().is_ok_and(|n| n.abs() <= lim)
}
fn slot_ok(s: &str) -> bool {
    let upto = |p: &str, hi: u32| {
        s.strip_prefix(p).is_some_and(|n| {
            digits(n, 2)
                && !(n.len() > 1 && n.starts_with('0'))
                && n.parse::<u32>().is_ok_and(|v| v <= hi)
        })
    };
    upto("hotbar.", 8)
        || upto("inventory.", 26)
        || upto("container.", 53)
        || matches!(
            s,
            "armor.feet" | "armor.legs" | "armor.chest" | "armor.head" | "weapon.offhand"
        )
}
/// `entity NAME` or `block X Y Z` at the start of `w`: the words it takes.
fn ref_len(w: &[&str]) -> Option<usize> {
    match w {
        ["entity", n, ..] if player_ok(n) => Some(2),
        ["block", x, y, z, ..] if cell(x, COORD) && cell(y, HEIGHT) && cell(z, COORD) => Some(4),
        _ => None,
    }
}

/// The command forms the console writes, and no other: the reads of [`read_target`], the two `item replace` forms of [`move_one`], `give` of the kit,
/// the Ender Storage's `Frequency` read and the `save-all flush` before it. Every word is a validated token (an item id after `give` only as
/// `minecraft:<id>` that passes [`item_ok`]).
pub fn console_allowed(cmd: &str) -> bool {
    if cmd.len() > 200 || cmd.bytes().any(|b| b.is_ascii_control()) {
        return false;
    }
    let w: Vec<&str> = cmd.split(' ').collect();
    match w.as_slice() {
        ["save-all", "flush"] => true,
        ["give", b, id, n] => {
            player_ok(b)
                && id.starts_with("minecraft:")
                && item_ok(id)
                && digits(n, 4)
                && n.parse::<u32>().is_ok_and(|v| (1..=2304).contains(&v))
        }
        ["data", "get", "entity", p, "Inventory"] => player_ok(p),
        ["data", "get", "block", x, y, z, k] => {
            cell(x, COORD)
                && cell(y, HEIGHT)
                && cell(z, COORD)
                && matches!(*k, "id" | "Items" | "Frequency")
        }
        ["item", "replace", rest @ ..] => {
            let Some(a) = ref_len(rest) else { return false };
            let rest = &rest[a..];
            match rest {
                [slot, "with", "minecraft:air"] => slot_ok(slot),
                [slot, "from", more @ ..] => {
                    let Some(b) = ref_len(more) else { return false };
                    slot_ok(slot) && more.len() == b + 1 && slot_ok(more[b])
                }
                _ => false,
            }
        }
        _ => false,
    }
}

// ---- the Ender Storage chest ------------------------------------------------------------------------------------------------------

/// The colours of a `data get block ... Frequency` reply (`left: 3, middle: 4, right: 5` in either order of the first two).
pub fn parse_frequency(r: &str) -> Option<[u32; 3]> {
    let r = strip_ansi(r);
    let find = |k: &str| -> Option<(usize, u32)> {
        let i = r.find(k)?;
        let rest = &r[i + k.len()..];
        let d: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some((i, d.parse().ok()?))
    };
    let (l, m, rt) = (find("left: ")?, find("middle: ")?, find("right: ")?);
    ((l.0 < m.0 && m.0 < rt.0) || (m.0 < l.0 && l.0 < rt.0)).then_some([l.1, m.1, rt.1])
}

/// Whether the 8 s throttle of the `save-all flush` before reading the store has passed.
pub fn flush_due(now: f64, saved: f64) -> bool {
    now - saved > 8000.0
}
static ENDER_SAVED: Mutex<f64> = Mutex::new(0.0);

/// An NBT value as the JS `nbt.simplify` gives it (a long is `[hi, lo]`, lists and arrays are arrays).
fn nbt_json(n: &Nbt) -> Json {
    match n {
        Nbt::End => Json::Null,
        Nbt::Byte(v) => j::i((*v).into()),
        Nbt::Short(v) => j::i((*v).into()),
        Nbt::Int(v) => j::i((*v).into()),
        Nbt::Long(v) => j::a(vec![j::i(v >> 32), j::i(i64::from(*v as i32))]),
        Nbt::Float(v) => j::n(f64::from(*v)),
        Nbt::Double(v) => j::n(*v),
        Nbt::ByteArray(a) => j::a(a.iter().map(|v| j::i((*v).into())).collect()),
        Nbt::IntArray(a) => j::a(a.iter().map(|v| j::i((*v).into())).collect()),
        Nbt::LongArray(a) => j::a(
            a.iter()
                .map(|v| j::a(vec![j::i(v >> 32), j::i(i64::from(*v as i32))]))
                .collect(),
        ),
        Nbt::String(s) => j::s(s),
        Nbt::List(_, v) => j::a(v.iter().map(nbt_json).collect()),
        Nbt::Compound(_) => Json::Obj(
            crate::work::nbtfile::entries(n)
                .into_iter()
                .map(|(k, v)| (k.to_string(), nbt_json(v)))
                .collect(),
        ),
    }
}

fn freq_fields(f: &es::Frequency) -> Vec<(&'static str, Json)> {
    let mut o = vec![
        ("left", j::s(&f.left)),
        ("middle", j::s(&f.middle)),
        ("right", j::s(&f.right)),
    ];
    if let Some(ow) = &f.owner {
        o.push(("owner", j::s(ow)));
    }
    o
}

/// One saved stack as `_enderView` shows it.
fn ender_stack_view(s: &es::Stack) -> Json {
    let tag = s.tag.as_ref().map(nbt_json);
    let t = tag.as_ref().unwrap_or(&Json::Null);
    j::o(vec![
        ("slot", j::n(s.slot)),
        ("id", j::s(&s.id)),
        ("count", j::n(s.count)),
        ("label", Json::Null),
        ("damage", t.get("Damage").num().map_or(Json::Null, j::n)),
        ("enchanted", j::b(!t.get("Enchantments").items().is_empty())),
        (
            "nbt",
            tag.as_ref()
                .map_or(Json::Null, |t| j::s(&slice16(&t.to_string(), 400))),
        ),
    ])
}

/// A stack of a saved frequency as the Ender Storage page lists it (`readStore`'s slots).
fn ender_slot_json(s: &es::Stack) -> Json {
    let mut o = vec![
        ("slot", j::n(s.slot)),
        ("id", j::s(&s.id)),
        ("count", j::n(s.count)),
    ];
    if let Some(t) = &s.tag {
        o.push(("tag", nbt_json(t)));
    }
    j::o(o)
}

/// `readStore`: (file, mtime ms, frequencies).
type Store = (Option<String>, f64, Vec<es::Saved>);
/// A tagged block: name, purpose, x, y, z, its Ender Storage colours.
type SiteRow = (String, String, i32, i32, i32, Option<es::Frequency>);

/// One frequency of the listing: its key, its fields, the tagged blocks that use it.
type Row = (String, Vec<(&'static str, Json)>, Vec<Json>);

/// ender.js `enderStorage`: every saved frequency next to the tagged blocks that use it.
pub fn ender_listing(store: Option<&Store>, sites: &[SiteRow]) -> Json {
    // (key, json fields, sites)
    let mut rows: Vec<Row> = Vec::new();
    for f in store.map_or(&[][..], |s| &s.2[..]) {
        let mut o = vec![("key", j::s(&f.key)), ("type", j::s(&f.ty))];
        o.extend(freq_fields(&f.freq));
        o.push(("size", j::n(f.size)));
        o.push(("used", j::i(f.used as i64)));
        o.push((
            "items",
            j::a(
                f.items
                    .iter()
                    .map(|(i, c)| j::o(vec![("item", j::s(i)), ("count", j::n(*c))]))
                    .collect(),
            ),
        ));
        o.push(("slots", j::a(f.slots.iter().map(ender_slot_json).collect())));
        o.push(("label", j::s(&es::label(&f.freq))));
        rows.push((f.key.clone(), o, Vec::new()));
    }
    for (name, purpose, x, y, z, ender) in sites {
        let Some(e) = ender else { continue };
        let key = es::key_of(e, "item");
        let at = match rows.iter().position(|r| r.0 == key) {
            Some(i) => i,
            None => {
                let mut o = vec![("key", j::s(&key)), ("type", j::s("item"))];
                o.extend(freq_fields(e));
                o.push(("label", j::s(&es::label(e))));
                o.push(("size", j::i(27)));
                o.push(("used", j::i(0)));
                o.push(("items", j::a(Vec::new())));
                rows.push((key.clone(), o, Vec::new()));
                rows.len() - 1
            }
        };
        rows[at].2.push(j::o(vec![
            ("name", j::s(name)),
            ("purpose", j::s(purpose)),
            ("x", j::i((*x).into())),
            ("y", j::i((*y).into())),
            ("z", j::i((*z).into())),
        ]));
    }
    rows.sort_by(|a, b| locale_cmp(&a.0, &b.0));
    j::o(vec![
        (
            "colours",
            j::a(es::COLOURS.iter().map(|c| j::s(c)).collect()),
        ),
        ("available", j::b(store.is_some())),
        ("savedAt", store.map_or(Json::Null, |s| j::n(s.1.floor()))),
        (
            "frequencies",
            j::a(
                rows.into_iter()
                    .map(|(_, mut o, sites)| {
                        o.push(("sites", j::a(sites)));
                        j::o(o)
                    })
                    .collect(),
            ),
        ),
    ])
}

// ---- the glue ----------------------------------------------------------------------------------------------------------------------

fn conflict(e: String) -> Error {
    if e.contains("not configured") {
        Error::new("unavailable", e)
    } else {
        Error::new("conflict", e)
    }
}

/// The host's RCON as a `run` function: only the forms of [`console_allowed`], one reply at a time.
fn rcon_run(svc: &Service) -> impl FnMut(&str) -> Res<String> + '_ {
    move |cmd| {
        let Some(l) = &svc.rcon else {
            return Err("RCON is not configured".into());
        };
        match l.command_if(cmd, console_allowed).recv_timeout(RCON_WAIT) {
            Ok(r) => r,
            Err(_) => Err("rcon: no answer".into()),
        }
    }
}

/// links.js `_linkTarget`: a tagged machine shows and moves through the container its links lead to.
fn linked(svc: &Service, t: Target) -> Result<Target, Error> {
    let Target::Block(x, y, z) = t else {
        return Ok(t);
    };
    match read(&svc.ws.sites).through(x, y, z) {
        Err(e) => Err(Error::invalid(e)),
        Ok(Some((x, y, z, _))) => Ok(Target::Block(x, y, z)),
        Ok(None) => Ok(Target::Block(x, y, z)),
    }
}

/// inventories.js `_isEnder`: a tagged Ender Storage chest, or the mod's chest in the bots' chunks.
fn is_ender(svc: &Service, t: &Target) -> bool {
    let Target::Block(x, y, z) = t else {
        return false;
    };
    read(&svc.ws.sites)
        .at(*x, *y, *z)
        .is_some_and(|s| s.ender.is_some())
        || svc.block_name(*x, *y, *z).is_some_and(|n| es::is_mod(&n))
}

/// inventories.js `_who`
fn who(t: &Result<Target, String>) -> String {
    match t {
        Ok(Target::Entity(n)) => n.clone(),
        Ok(Target::Block(x, y, z)) => format!("{x},{y},{z}"),
        Err(_) => "?".into(),
    }
}

/// An Ender Storage chest as the operator sees it (`_enderView`): read from the world's saved storage; None when the target is not such a chest.
fn ender_view(svc: &Service, run: Run, rcon: bool, t: &Target) -> Result<Option<Json>, Error> {
    let Target::Block(x, y, z) = t else {
        return Ok(None);
    };
    let site_freq = read(&svc.ws.sites)
        .at(*x, *y, *z)
        .and_then(|s| s.ender.clone());
    let mod_chest = svc.block_name(*x, *y, *z).is_some_and(|n| es::is_mod(&n));
    if site_freq.is_none() && !mod_chest {
        return Ok(None);
    }
    let mut freq = site_freq;
    if freq.is_none() && rcon {
        let r = run(&format!("data get block {x} {y} {z} Frequency")).unwrap_or_default();
        if let Some([l, m, r]) = parse_frequency(&r) {
            let c = |v: u32| es::ColourArg::Index(f64::from(v));
            freq = Some(es::frequency(&c(l), &c(m), &c(r), None).map_err(Error::invalid)?);
        }
    }
    let Some(freq) = freq else {
        return Err(Error::new(
            "conflict",
            "cannot tell which colours this Ender Storage chest has (tag it with its colours on the Tags page)",
        ));
    };
    if rcon {
        let due = {
            let mut s = lock(&ENDER_SAVED);
            let due = flush_due(wall(), *s);
            if due {
                *s = wall();
            }
            due
        };
        if due {
            let _ = run("save-all flush");
        }
    }
    let store = svc.cfg.world.as_deref().and_then(es::read_store);
    let key = es::key_of(&freq, "item");
    let f = store
        .as_ref()
        .and_then(|s| s.2.iter().find(|q| q.key == key));
    Ok(Some(j::o(vec![
        ("kind", j::s("container")),
        ("id", j::s("enderstorage:ender_chest")),
        ("size", f.map_or(j::i(27), |f| j::n(f.size))),
        (
            "slots",
            j::a(f.map_or(Vec::new(), |f| f.slots.iter().map(ender_stack_view).collect())),
        ),
        ("readOnly", j::b(true)),
        (
            "note",
            j::s(&format!(
                "colours {}; read from the world's saved storage{}; stacks are moved by a bot (deposit / withdraw), not here",
                es::label(&freq),
                if store.is_some() {
                    ""
                } else {
                    " (world folder not mounted: unknown)"
                }
            )),
        ),
    ])))
}

/// The registry's names and durabilities for [`durability`], when some bot is online (inventories.js `_durability` needs a bot's registry).
fn with_durability(svc: &Service, mut c: Contents) -> Contents {
    let online = lock(&svc.inner).bots.values().any(|r| r.state == "online");
    if online {
        let reg = &svc.kit.reg;
        durability(&mut c, &|n| {
            reg.item_by_name(n)
                .map(|d| (d.display_name.clone(), d.max_durability))
        });
    }
    c
}

fn inventory_with(svc: &Service, run: Run, rcon: bool, a: &Json) -> Result<Json, Error> {
    let t = target(a.get("target")).map_err(Error::invalid)?;
    let t = linked(svc, t)?;
    if let Some(v) = ender_view(svc, run, rcon, &t)? {
        return Ok(v);
    }
    if !rcon {
        let snap = match &t {
            Target::Entity(n) => lock(&svc.inner)
                .bots
                .get(n)
                .filter(|r| r.state == "online")
                .map(|r| r.ctl.snap()),
            Target::Block(..) => None,
        };
        let Some(snap) = snap else {
            return Err(Error::new(
                "unavailable",
                "RCON is not configured: only bots can be read (no stack details)",
            ));
        };
        return Ok(with_durability(svc, bot_slots(&snap.items)).json());
    }
    read_target(run, &t)
        .map(|c| with_durability(svc, c).json())
        .map_err(conflict)
}

pub fn inventory(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    inventory_with(svc, &mut rcon_run(svc), svc.rcon.is_some(), args)
}

/// The checks of `moveStack` / `moveAllStacks`: RCON, and no Ender Storage chest on either end (judged on the targets as sent, before any link).
fn move_checks(svc: &Service, rcon: bool, a: &Json) -> Result<(Res<Target>, Res<Target>), Error> {
    if !rcon {
        return Err(Error::new("unavailable", "moving items needs RCON"));
    }
    let (s, d) = (target(a.get("src")), target(a.get("dst")));
    let ender = |t: &Res<Target>| t.as_ref().is_ok_and(|t| is_ender(svc, t));
    if ender(&s) || ender(&d) {
        return Err(Error::new("conflict", ENDER_MOVE));
    }
    Ok((s, d))
}

fn move_stack_with(svc: &Service, run: Run, rcon: bool, a: &Json) -> Result<Json, Error> {
    let (s, d) = move_checks(svc, rcon, a)?;
    let src_slot = int_arg(a.get("srcSlot"), "source slot");
    let dst_slot = match a.get("dstSlot") {
        Json::Null => Ok(None),
        v => int_arg(v, "slot").map(Some),
    };
    let (st, dt) = (
        linked(svc, s.clone().map_err(conflict)?)?,
        linked(svc, d.clone().map_err(conflict)?)?,
    );
    let r = move_one(
        run,
        &st,
        src_slot.map_err(conflict)?,
        &dt,
        dst_slot.map_err(conflict)?,
    )
    .map_err(conflict)?;
    svc.note(
        "info",
        &format!(
            "moved {} {}: {}[{}] -> {}[{}]",
            num_str(r.count),
            r.id.replacen("minecraft:", "", 1),
            who(&s),
            r.from,
            who(&d),
            r.to
        ),
    );
    Ok(j::o(vec![
        (
            "moved",
            j::o(vec![("id", j::s(&r.id)), ("count", j::n(r.count))]),
        ),
        ("from", j::i(r.from)),
        ("to", j::i(r.to)),
    ]))
}

pub fn move_stack(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    move_stack_with(svc, &mut rcon_run(svc), svc.rcon.is_some(), args)
}

fn move_all_with(svc: &Service, run: Run, rcon: bool, a: &Json) -> Result<Json, Error> {
    let (s, d) = move_checks(svc, rcon, a)?;
    let (st, dt) = (
        linked(svc, s.clone().map_err(conflict)?)?,
        linked(svc, d.clone().map_err(conflict)?)?,
    );
    let (moved, stopped) = move_all(run, &st, &dt).map_err(conflict)?;
    svc.note(
        "info",
        &format!(
            "moved {} stacks {} -> {}{}",
            moved.len(),
            who(&s),
            who(&d),
            stopped
                .as_ref()
                .map_or(String::new(), |e| format!(" (stopped: {e})"))
        ),
    );
    Ok(j::o(vec![
        (
            "moved",
            j::a(
                moved
                    .iter()
                    .map(|m| j::o(vec![("id", j::s(&m.id)), ("count", j::n(m.count))]))
                    .collect(),
            ),
        ),
        ("stopped", j::opt_s(stopped.as_deref())),
    ]))
}

pub fn move_all_stacks(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    move_all_with(svc, &mut rcon_run(svc), svc.rcon.is_some(), args)
}

pub fn ender_storage(svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    let store = svc.cfg.world.as_deref().and_then(es::read_store);
    let sites: Vec<_> = read(&svc.ws.sites)
        .list()
        .into_iter()
        .map(|s| {
            (
                s.name.clone(),
                s.purpose.clone(),
                s.x,
                s.y,
                s.z,
                s.ender.clone(),
            )
        })
        .collect();
    Ok(ender_listing(store.as_ref(), &sites))
}

/// operator.js `kitBot`: what a bot with `have(item)` of each kit item is given (`give` count, as shown in the note).
pub fn kit_plan(have: &dyn Fn(&str) -> i64) -> Vec<(&'static str, i64)> {
    DEFAULT_KIT
        .iter()
        .filter(|(item, min, _)| have(item) < *min)
        .map(|(item, _, give)| (*item, *give))
        .collect()
}

fn kit_with(svc: &Service, run: Run, rcon: bool, a: &Json) -> Result<Json, Error> {
    if !rcon {
        return Err(Error::new(
            "unavailable",
            "RCON is not configured (RCON_PASSWORD)",
        ));
    }
    let name = a
        .get("name")
        .str()
        .filter(|n| super::proto::bot_name_ok(n))
        .ok_or_else(|| Error::invalid("name: 3-16 letters, digits or _"))?;
    let (state, items, job) = {
        let g = lock(&svc.inner);
        let r = g
            .bots
            .get(name)
            .ok_or_else(|| Error::new("not_found", format!("no bot {name}")))?;
        (r.state, r.ctl.snap().items, !r.job.is_null())
    };
    if state != "online" {
        return Err(Error::new("conflict", format!("bot {name} is {state}")));
    }
    // mineflayer `inventory.items()`: the window slots 9-44
    let have = |item: &str| -> i64 {
        items
            .iter()
            .filter(|(w, n, ..)| (9..45).contains(w) && n == item)
            .map(|(_, _, c, ..)| *c)
            .sum()
    };
    let mut given = Vec::new();
    for (item, give) in kit_plan(&have) {
        let id = format!("minecraft:{item}");
        if !item_ok(&id) {
            return Err(Error::invalid("kit item id"));
        }
        run(&format!("give {name} {id} {}", give.clamp(1, 2304)))
            .map_err(|e| Error::new("unavailable", e))?;
        given.push(format!("{item} x{give}"));
    }
    if !given.is_empty() {
        svc.note("info", &format!("kit for {name}: {}", given.join(", ")));
    }
    if job {
        let _ = svc.resume_bot(name);
    }
    Ok(j::o(vec![(
        "given",
        j::a(given.iter().map(|g| j::s(g)).collect()),
    )]))
}

pub fn kit_bot(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    kit_with(svc, &mut rcon_run(svc), svc.rcon.is_some(), args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::service::Config;

    fn json(s: &str) -> Json {
        Json::parse(s).expect("json")
    }
    fn ent(n: &str) -> Target {
        Target::Entity(n.into())
    }
    fn blk(x: i32, y: i32, z: i32) -> Target {
        Target::Block(x, y, z)
    }

    /// A fake server: `(command prefix, reply)` pairs answered in order of the table, every command logged.
    struct Fake {
        log: Vec<String>,
        table: Vec<(String, String)>,
    }
    impl Fake {
        fn new(table: &[(&str, &str)]) -> Fake {
            Fake {
                log: Vec::new(),
                table: table
                    .iter()
                    .map(|(a, b)| (a.to_string(), b.to_string()))
                    .collect(),
            }
        }
        fn run(&mut self, c: &str) -> Res<String> {
            assert!(console_allowed(c), "refused form: {c}");
            self.log.push(c.to_string());
            match self.table.iter().find(|(p, _)| c.starts_with(p.as_str())) {
                Some((_, r)) => Ok(r.clone()),
                None => Err(format!("unexpected command {c}")),
            }
        }
    }

    const INV: &str = "Bot_1 has the following entity data: [{Slot: 0b, id: \"minecraft:iron_pickaxe\", count: 1, components: {\"minecraft:damage\": 12, \"minecraft:max_damage\": 250, \"minecraft:custom_name\": '{\"text\":\"Fast\"}', \"minecraft:enchantments\": {levels: {\"minecraft:efficiency\": 3}, show_in_tooltip: 1b}}}, {Slot: 9b, id: \"minecraft:cobblestone\", count: 64}, {Slot: 100b, id: \"minecraft:iron_boots\", count: 1, tag: {Damage: 3, display: {Name: '{\"text\":\"Boots\"}'}, Enchantments: [{id: \"minecraft:protection\", lvl: 1s}]}}]";

    #[test]
    fn console_inv_targets_are_closed() {
        let ok = |s: &str| target(&json(s));
        assert_eq!(ok(r#"{"type":"entity","name":"Bot_1"}"#), Ok(ent("Bot_1")));
        assert_eq!(
            ok(r#"{"type":"block","x":-5,"y":64,"z":29999000}"#),
            Ok(blk(-5, 64, 29_999_000))
        );
        for bad in [
            r#"{"type":"entity","name":"a b"}"#,
            r#"{"type":"entity","name":"x\ny"}"#,
            r#"{"type":"entity","name":"12345678901234567"}"#,
            r#"{"type":"entity"}"#,
            r#"{"type":"mob","name":"Bot_1"}"#,
            r#"{"type":"block","x":1.5,"y":64,"z":0}"#,
            r#"{"type":"block","x":"1","y":64,"z":0}"#,
            r#"{"type":"block","x":30000000,"y":64,"z":0}"#,
            r#"{"type":"block","x":0,"y":4097,"z":0}"#,
            r#"{"type":"block","x":0,"y":-4097,"z":0}"#,
            r#"{"type":"block","x":0,"y":0}"#,
            r#""Bot_1""#,
            "null",
        ] {
            assert!(ok(bad).is_err(), "{bad}");
        }
        assert_eq!(
            ok(r#"{"type":"block","x":1.5,"y":0,"z":0}"#),
            Err("x must be an integer".into())
        );
    }

    #[test]
    fn console_inv_slot_names() {
        let p = ent("Bot_1");
        let b = blk(1, 2, 3);
        assert_eq!(slot_name(&p, 0).as_deref(), Ok("hotbar.0"));
        assert_eq!(slot_name(&p, 8).as_deref(), Ok("hotbar.8"));
        assert_eq!(slot_name(&p, 9).as_deref(), Ok("inventory.0"));
        assert_eq!(slot_name(&p, 35).as_deref(), Ok("inventory.26"));
        assert_eq!(slot_name(&p, 100).as_deref(), Ok("armor.feet"));
        assert_eq!(slot_name(&p, 103).as_deref(), Ok("armor.head"));
        assert_eq!(slot_name(&p, -106).as_deref(), Ok("weapon.offhand"));
        assert_eq!(slot_name(&p, 36), Err("no such player slot 36".into()));
        assert_eq!(slot_name(&b, 53).as_deref(), Ok("container.53"));
        assert_eq!(slot_name(&b, 54), Err("slot outside 0-53".into()));
        assert_eq!(slot_name(&b, -1), Err("slot outside 0-53".into()));
    }

    #[test]
    fn console_inv_reads_a_player_on_both_nbt_layouts() {
        let mut f = Fake::new(&[("data get entity Bot_1 Inventory", INV)]);
        let c = read_target(&mut |c| f.run(c), &ent("Bot_1")).expect("read");
        assert_eq!((c.kind, c.size, c.slots.len()), ("player", 36, 3));
        let pick = &c.slots[0];
        assert_eq!(
            (pick.slot, pick.id.as_str(), pick.count),
            (0, "minecraft:iron_pickaxe", 1.0)
        );
        assert_eq!(pick.label.as_deref(), Some("Fast"));
        assert_eq!(
            (pick.damage, pick.max, pick.enchanted),
            (Some(12.0), Some(250.0), true)
        );
        assert!(pick
            .nbt
            .as_deref()
            .is_some_and(|n| n.starts_with("{\"minecraft:damage\":12,")));
        let cobble = &c.slots[1];
        assert_eq!(
            (
                cobble.label.clone(),
                cobble.damage,
                cobble.enchanted,
                cobble.nbt.clone()
            ),
            (None, None, false, None)
        );
        let boots = &c.slots[2];
        assert_eq!(boots.label.as_deref(), Some("Boots"));
        assert_eq!((boots.damage, boots.enchanted), (Some(3.0), true));
        // the page's JSON: the keys of the JS view
        let v = c.slots[1].json();
        assert_eq!(
            v.to_string(),
            r#"{"slot":9,"id":"minecraft:cobblestone","count":64,"label":null,"damage":null,"enchanted":false,"nbt":null}"#
        );
    }

    #[test]
    fn console_inv_nbt_text_is_cut_at_400_units() {
        let long = "x".repeat(600);
        let s = Snbt::Obj(vec![
            ("Slot".into(), Snbt::Num(0.0)),
            ("id".into(), Snbt::Str("minecraft:book".into())),
            (
                "tag".into(),
                Snbt::Obj(vec![("pages".into(), Snbt::Str(long))]),
            ),
        ]);
        let v = view(&stack_of(&s).expect("stack"));
        assert_eq!(v.nbt.map(|n| n.encode_utf16().count()), Some(400));
        assert_eq!(v.count, 1.0, "no count: one");
    }

    #[test]
    fn console_inv_reads_a_container() {
        let mut f = Fake::new(&[
            ("data get block 1 2 3 id", "1, 2, 3 has the following block data: \"minecraft:hopper\""),
            (
                "data get block 1 2 3 Items",
                "1, 2, 3 has the following block data: [{Slot: 0b, id: \"minecraft:stone\", count: 3}, {Slot: 7b, id: \"minecraft:glass\", count: 1}]",
            ),
        ]);
        let c = read_target(&mut |c| f.run(c), &blk(1, 2, 3)).expect("read");
        // a hopper has 5 slots, but a stack in slot 7 widens it
        assert_eq!(
            (c.kind, c.id.as_deref(), c.size),
            ("container", Some("minecraft:hopper"), 8)
        );
        assert_eq!(c.slots.len(), 2);
        // empty: the server has no Items to print
        let mut f = Fake::new(&[
            (
                "data get block 4 5 6 id",
                "4, 5, 6 has the following block data: \"minecraft:chest\"",
            ),
            (
                "data get block 4 5 6 Items",
                "Found no elements matching Items",
            ),
        ]);
        let c = read_target(&mut |c| f.run(c), &blk(4, 5, 6)).expect("read");
        assert_eq!((c.size, c.slots.len()), (27, 0));
        // no block entity
        let mut f = Fake::new(&[("data get block 7 8 9 id", "Found no elements matching id")]);
        assert_eq!(
            read_target(&mut |c| f.run(c), &blk(7, 8, 9)),
            Err("no block entity at 7 8 9".into())
        );
        // the server's own refusal of an entity read is the message
        let mut f = Fake::new(&[("data get entity Gone Inventory", "No entity was found")]);
        assert_eq!(
            read_target(&mut |c| f.run(c), &ent("Gone")),
            Err("No entity was found".into())
        );
    }

    fn two_reads(extra: &[(&str, &str)]) -> Fake {
        let mut t = vec![
            ("data get entity Bot_1 Inventory", "Bot_1 has the following entity data: [{Slot: 0b, id: \"minecraft:stone\", count: 5}, {Slot: 1b, id: \"minecraft:glass\", count: 2}]"),
            ("data get block 1 2 3 id", "1, 2, 3 has the following block data: \"minecraft:chest\""),
            ("data get block 1 2 3 Items", "1, 2, 3 has the following block data: [{Slot: 0b, id: \"minecraft:dirt\", count: 9}]"),
        ];
        t.extend_from_slice(extra);
        Fake::new(&t)
    }

    #[test]
    fn console_inv_a_move_copies_then_clears() {
        let mut f = two_reads(&[("item replace", "Replaced a slot on Bot_1 with 5 [Stone]")]);
        let r = move_one(&mut |c| f.run(c), &ent("Bot_1"), 0, &blk(1, 2, 3), None).expect("move");
        assert_eq!(
            r,
            Moved {
                id: "minecraft:stone".into(),
                count: 5.0,
                from: 0,
                to: 1
            }
        );
        let n = f.log.len();
        assert_eq!(
            f.log[n - 2..],
            [
                "item replace block 1 2 3 container.1 from entity Bot_1 hotbar.0",
                "item replace entity Bot_1 hotbar.0 with minecraft:air"
            ]
        );
        // a named slot that is taken is refused before anything is written
        let mut f = two_reads(&[("item replace", "Replaced")]);
        let e = move_one(&mut |c| f.run(c), &ent("Bot_1"), 0, &blk(1, 2, 3), Some(0))
            .expect_err("occupied");
        assert_eq!(
            e,
            "the destination slot is occupied (drop on an empty slot, or use quick move)"
        );
        assert!(f.log.iter().all(|c| !c.starts_with("item replace")));
        // an empty source slot
        let mut f = two_reads(&[]);
        assert_eq!(
            move_one(&mut |c| f.run(c), &ent("Bot_1"), 5, &blk(1, 2, 3), None),
            Err("the source slot is empty".into())
        );
        // the server refuses the copy: its words (ANSI colours stripped, cut to 160)
        let mut f = two_reads(&[("item replace", "\x1b[31mCould not put the item\x1b[0m")]);
        assert_eq!(
            move_one(&mut |c| f.run(c), &ent("Bot_1"), 0, &blk(1, 2, 3), None),
            Err("Could not put the item".into())
        );
        // the copy worked, the clear did not
        let mut n = 0;
        let mut f = two_reads(&[]);
        let e = move_one(
            &mut |c| {
                if c.starts_with("item replace") {
                    n += 1;
                    return Ok(if n == 1 { "Replaced ok" } else { "Nope" }.into());
                }
                f.run(c)
            },
            &ent("Bot_1"),
            0,
            &blk(1, 2, 3),
            None,
        )
        .expect_err("not cleared");
        assert_eq!(e, "copied, but the source was not cleared: Nope");
        // a slot outside the container range never reaches a command
        let mut f = two_reads(&[("item replace", "Replaced")]);
        assert!(move_one(&mut |c| f.run(c), &ent("Bot_1"), 0, &blk(1, 2, 3), Some(60)).is_err());
        assert!(f.log.iter().all(|c| !c.starts_with("item replace")));
    }

    #[test]
    fn console_inv_move_all_reports_what_it_moved_and_why_it_stopped() {
        let mut f = two_reads(&[("item replace", "Replaced")]);
        let (m, stopped) = move_all(&mut |c| f.run(c), &ent("Bot_1"), &blk(1, 2, 3)).expect("all");
        assert_eq!(m.len(), 2);
        assert_eq!(stopped, None);
        // the chest of the test holds one stack: it fills slot 0 only; a failing second move stops the run
        let mut calls = 0;
        let mut f = two_reads(&[]);
        let (m, stopped) = move_all(
            &mut |c| {
                if c.starts_with("item replace entity") {
                    return Ok("Replaced".into());
                }
                if c.starts_with("item replace block") {
                    calls += 1;
                    return Ok(if calls == 1 { "Replaced" } else { "Full" }.into());
                }
                f.run(c)
            },
            &ent("Bot_1"),
            &blk(1, 2, 3),
        )
        .expect("all");
        assert_eq!((m.len(), stopped.as_deref()), (1, Some("Full")));
    }

    #[test]
    fn console_inv_only_the_console_forms_pass() {
        for ok in [
            "data get entity Bot_1 Inventory",
            "data get block 1 -2 3 id",
            "data get block -29999000 4096 29999000 Items",
            "data get block 1 2 3 Frequency",
            "item replace block 1 2 3 container.53 from entity Bot_1 armor.head",
            "item replace entity Bot_1 weapon.offhand from block 1 2 3 container.0",
            "item replace entity Bot_1 inventory.26 with minecraft:air",
            "item replace block 1 2 3 container.0 with minecraft:air",
            "give Bot_1 minecraft:iron_pickaxe 3",
            "give Bot_1 minecraft:cobblestone 2304",
            "save-all flush",
        ] {
            assert!(console_allowed(ok), "{ok}");
        }
        for bad in [
            "",
            "op Bot_1",
            "data get entity @a Inventory",
            "data get entity Bot_1 Inventory\nop Bot_1",
            "data get entity Bot_1 Pos",
            "data get entity Bot_1  Inventory",
            "data get block 1 2 3 Items[0]",
            "data get block 1.5 2 3 id",
            "data get block 30000000 2 3 id",
            "data get block 1 5000 3 id",
            "data get block ~ ~ ~ id",
            "item replace entity @s hotbar.0 with minecraft:air",
            "item replace entity Bot_1 hotbar.9 with minecraft:air",
            "item replace entity Bot_1 hotbar.01 with minecraft:air",
            "item replace entity Bot_1 inventory.27 with minecraft:air",
            "item replace block 1 2 3 container.54 with minecraft:air",
            "item replace entity Bot_1 hotbar.0 with minecraft:diamond",
            "item replace entity Bot_1 hotbar.0 with minecraft:air 5",
            "item replace entity Bot_1 hotbar.0 from entity @a hotbar.0",
            "item replace entity Bot_1 hotbar.0 from entity Bot_2 hotbar.0 x",
            "item replace entity Bot_1 hotbar.0 from block 1 2 hotbar.0",
            "give Bot_1 iron_pickaxe 3",
            "give Bot_1 minecraft:iron_pickaxe{Enchantments:[]} 3",
            "give Bot_1 minecraft:stone 0",
            "give Bot_1 minecraft:stone 2305",
            "give Bot_1 minecraft:stone -1",
            "give @a minecraft:stone 1",
            "save-all",
            "stop",
        ] {
            assert!(!console_allowed(bad), "{bad:?}");
        }
    }

    #[test]
    fn console_inv_a_bot_without_rcon_is_read_from_its_snapshot() {
        let items = vec![
            (5, "iron_helmet".to_string(), 1, 10, Some(165)),
            (9, "cobblestone".to_string(), 64, 0, None),
            (36, "iron_pickaxe".to_string(), 1, 30, Some(250)),
            (45, "shield".to_string(), 1, 0, Some(336)),
            (3, "stone".to_string(), 1, 0, None),
        ];
        let mut c = bot_slots(&items);
        let slots: Vec<(i64, &str, Option<f64>)> = c
            .slots
            .iter()
            .map(|s| (s.slot, s.id.as_str(), s.damage))
            .collect();
        assert_eq!(
            slots,
            [
                (103, "minecraft:iron_helmet", Some(10.0)),
                (9, "minecraft:cobblestone", None),
                (0, "minecraft:iron_pickaxe", Some(30.0)),
                (-106, "minecraft:shield", Some(0.0)),
            ]
        );
        durability(&mut c, &|n| match n {
            "iron_pickaxe" => Some(("Iron Pickaxe".to_string(), Some(250))),
            "cobblestone" => Some(("Cobblestone".to_string(), None)),
            _ => None,
        });
        let p = &c.slots[2];
        assert_eq!(
            (p.name.as_deref(), p.max, p.damage, p.left),
            (Some("Iron Pickaxe"), Some(250.0), Some(30.0), Some(220.0))
        );
        let s = &c.slots[1];
        assert_eq!(
            (s.name.as_deref(), s.max, s.left),
            (Some("Cobblestone"), None, None)
        );
        assert_eq!(
            c.json().get("slots").at(2).to_string(),
            r#"{"slot":0,"id":"minecraft:iron_pickaxe","count":1,"label":null,"damage":30,"max":250,"enchanted":false,"nbt":null,"name":"Iron Pickaxe","left":220}"#
        );
    }

    #[test]
    fn console_inv_a_unit_used_up_to_the_max_keeps_a_zero_left() {
        let mut c = bot_slots(&[(36, "iron_pickaxe".to_string(), 1, 250, Some(250))]);
        durability(&mut c, &|_| Some(("Iron Pickaxe".to_string(), Some(250))));
        assert_eq!(c.slots[0].left, Some(0.0));
        // a modded id keeps what the page has
        let mut c = bot_slots(&[(36, "create:wrench".to_string(), 1, 0, None)]);
        durability(&mut c, &|_| panic!("no lookup for a modded id"));
        assert_eq!(c.slots[0].name, None);
    }

    #[test]
    fn console_inv_the_kit_gives_what_is_missing() {
        let have = |item: &str| match item {
            "iron_pickaxe" => 2,
            "cobblestone" => 31,
            _ => 0,
        };
        assert_eq!(kit_plan(&have), [("cobblestone", 64), ("bread", 16)]);
        assert!(kit_plan(&|_| 1000).is_empty());
        // the commands it writes are on the list
        for (item, give) in kit_plan(&|_| 0) {
            assert!(console_allowed(&format!(
                "give Bd1 minecraft:{item} {give}"
            )));
        }
    }

    #[test]
    fn console_inv_frequency_reply_and_flush_throttle() {
        assert_eq!(
            parse_frequency(
                "1, 2, 3 has the following block data: {Frequency: {left: 1, middle: 2, right: 3}}"
            ),
            Some([1, 2, 3])
        );
        assert_eq!(
            parse_frequency("{middle: 4, left: 5, right: 6}"),
            Some([5, 4, 6])
        );
        assert_eq!(parse_frequency("{right: 1, left: 2, middle: 3}"), None);
        assert_eq!(
            parse_frequency("Found no elements matching Frequency"),
            None
        );
        assert!(!flush_due(10_000.0, 5_000.0));
        assert!(flush_due(13_001.0, 5_000.0));
    }

    fn temp_world(tag: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("aipbot-console-inv-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("EnderStorage")).expect("world dir");
        d
    }

    fn stored(count: i32) -> Nbt {
        Nbt::Compound(vec![
            (
                "left=red,middle=blue,right=lime,type=item".into(),
                Nbt::Compound(vec![
                    ("size".into(), Nbt::Int(1)),
                    (
                        "Items".into(),
                        Nbt::List(
                            10,
                            vec![Nbt::Compound(vec![
                                ("Slot".into(), Nbt::Byte(2)),
                                ("id".into(), Nbt::String("minecraft:diamond_pickaxe".into())),
                                ("Count".into(), Nbt::Int(count)),
                                (
                                    "tag".into(),
                                    Nbt::Compound(vec![("Damage".into(), Nbt::Int(7))]),
                                ),
                            ])],
                        ),
                    ),
                ]),
            ),
            (
                "not a key".into(),
                Nbt::Compound(vec![("size".into(), Nbt::Int(0))]),
            ),
        ])
    }

    fn svc_in(tag: &str, world: Option<&std::path::Path>) -> Arc<Service> {
        let d = std::env::temp_dir().join(format!(
            "aipbot-console-inv-svc-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("data dir");
        let mut a: Vec<String> = vec![
            "--socket".into(),
            d.join("h.sock").display().to_string(),
            "--data".into(),
            d.display().to_string(),
            "--server".into(),
            "127.0.0.1:1".into(),
        ];
        if let Some(w) = world {
            a.push("--world".into());
            a.push(w.display().to_string());
        }
        Service::new(Config::from_args(&a).expect("config")).expect("service")
    }

    fn add_site(svc: &Arc<Service>, spec: &str) {
        svc.handle(
            super::super::proto::parse_line(&format!(
                r#"{{"v":1,"id":1,"m":"add_site","a":{{"site":{spec}}}}}"#
            ))
            .expect("request")
            .m,
        )
        .expect("site");
    }

    #[test]
    fn console_inv_ender_storage_lists_saved_and_tagged_frequencies() {
        let w = temp_world("list");
        std::fs::write(
            w.join("EnderStorage").join("data1.dat"),
            crate::work::nbtfile::write_file(&stored(3)),
        )
        .expect("data file");
        let svc = svc_in("list", Some(&w));
        add_site(
            &svc,
            r#"{"name":"vault","x":1,"y":2,"z":3,"purpose":"any","ender":{"left":"red","middle":"blue","right":"lime"}}"#,
        );
        add_site(
            &svc,
            r#"{"name":"spare","x":4,"y":5,"z":6,"purpose":"any","ender":{"left":"white","middle":"white","right":"white"}}"#,
        );
        let r = ender_storage(&svc, &Json::Null).expect("listing");
        assert_eq!(r.get("available").bool(), Some(true));
        assert!(r.get("savedAt").num().is_some_and(|t| t > 0.0));
        assert_eq!(r.get("colours").items().len(), 16);
        let f = r.get("frequencies").items();
        assert_eq!(f.len(), 2);
        // sorted by key: left=red... before left=white...
        assert_eq!(
            f[0].get("key").str(),
            Some("left=red,middle=blue,right=lime,type=item")
        );
        assert_eq!(
            (f[0].get("size").num(), f[0].get("used").num()),
            (Some(27.0), Some(1.0))
        );
        assert_eq!(f[0].get("label").str(), Some("red / blue / lime"));
        assert_eq!(
            f[0].get("items").at(0).to_string(),
            r#"{"item":"minecraft:diamond_pickaxe","count":3}"#
        );
        assert_eq!(
            f[0].get("slots").at(0).to_string(),
            r#"{"slot":2,"id":"minecraft:diamond_pickaxe","count":3,"tag":{"Damage":7}}"#
        );
        assert_eq!(
            f[0].get("sites").at(0).to_string(),
            r#"{"name":"vault","purpose":"any","x":1,"y":2,"z":3}"#
        );
        // a frequency only a tag names: nothing saved in it
        assert_eq!(f[1].get("used").num(), Some(0.0));
        assert!(f[1].get("slots").absent());
        assert_eq!(f[1].get("sites").items().len(), 1);
        // no world folder: nothing available
        let svc = svc_in("list0", None);
        let r = ender_storage(&svc, &Json::Null).expect("listing");
        assert_eq!(
            (r.get("available").bool(), r.get("savedAt").is_null()),
            (Some(false), true)
        );
        assert!(r.get("frequencies").items().is_empty());
    }

    #[test]
    fn console_inv_an_ender_chest_is_read_only_and_never_moved() {
        let w = temp_world("view");
        std::fs::write(
            w.join("EnderStorage").join("data1.dat"),
            crate::work::nbtfile::write_file(&stored(3)),
        )
        .expect("data file");
        let svc = svc_in("view", Some(&w));
        add_site(
            &svc,
            r#"{"name":"vault","x":1,"y":2,"z":3,"purpose":"any","ender":{"left":"red","middle":"blue","right":"lime"}}"#,
        );
        let mut none = Fake::new(&[]);
        let a = json(r#"{"target":{"type":"block","x":1,"y":2,"z":3}}"#);
        // read without RCON: the saved storage, as the JS view
        let v = inventory_with(&svc, &mut |c| none.run(c), false, &a).expect("view");
        assert_eq!(v.get("readOnly").bool(), Some(true));
        assert_eq!(v.get("id").str(), Some("enderstorage:ender_chest"));
        assert_eq!(v.get("size").num(), Some(27.0));
        assert_eq!(
            v.get("slots").at(0).to_string(),
            r#"{"slot":2,"id":"minecraft:diamond_pickaxe","count":3,"label":null,"damage":7,"enchanted":false,"nbt":"{\"Damage\":7}"}"#
        );
        assert_eq!(
            v.get("note").str(),
            Some("colours red / blue / lime; read from the world's saved storage; stacks are moved by a bot (deposit / withdraw), not here")
        );
        // a move with RCON from or to it: 409 with the JS words; without RCON: 503 first
        let mv = json(
            r#"{"src":{"type":"block","x":1,"y":2,"z":3},"srcSlot":2,"dst":{"type":"entity","name":"Bot_1"},"dstSlot":null}"#,
        );
        let e = move_stack_with(&svc, &mut |c| none.run(c), true, &mv).expect_err("ender");
        assert_eq!((e.status, e.msg.as_str()), (409, ENDER_MOVE));
        let all = json(
            r#"{"src":{"type":"entity","name":"Bot_1"},"dst":{"type":"block","x":1,"y":2,"z":3}}"#,
        );
        let e = move_all_with(&svc, &mut |c| none.run(c), true, &all).expect_err("ender");
        assert_eq!((e.status, e.msg.as_str()), (409, ENDER_MOVE));
        let e = move_stack_with(&svc, &mut |c| none.run(c), false, &mv).expect_err("rcon");
        assert_eq!((e.status, e.msg.as_str()), (503, "moving items needs RCON"));
        assert!(none.log.is_empty(), "nothing was sent");
    }

    #[test]
    fn console_inv_reads_without_rcon_answer_503_and_bad_targets_400() {
        let svc = svc_in("noread", None);
        let mut none = Fake::new(&[]);
        let a = json(r#"{"target":{"type":"entity","name":"Nobody"}}"#);
        let e = inventory_with(&svc, &mut |c| none.run(c), false, &a).expect_err("rcon");
        assert_eq!(
            (e.status, e.msg.as_str()),
            (
                503,
                "RCON is not configured: only bots can be read (no stack details)"
            )
        );
        let a = json(r#"{"target":{"type":"block","x":1,"y":2,"z":3}}"#);
        assert_eq!(
            inventory_with(&svc, &mut |c| none.run(c), false, &a)
                .expect_err("block")
                .status,
            503
        );
        let e = inventory_with(
            &svc,
            &mut |c| none.run(c),
            true,
            &json(r#"{"target":{"type":"entity","name":"x y"}}"#),
        )
        .expect_err("bad");
        assert_eq!((e.status, e.msg.as_str()), (400, TARGET_MSG));
        let e = inventory_with(&svc, &mut |c| none.run(c), true, &json("{}")).expect_err("none");
        assert_eq!(e.status, 400);
        // the server's refusal is a 409 with its words
        let mut f = Fake::new(&[("data get entity Gone Inventory", "No entity was found")]);
        let e = inventory_with(
            &svc,
            &mut |c| f.run(c),
            true,
            &json(r#"{"target":{"type":"entity","name":"Gone"}}"#),
        )
        .expect_err("gone");
        assert_eq!((e.status, e.msg.as_str()), (409, "No entity was found"));
        // the kit: RCON, then the bot
        let k = json(r#"{"name":"Bd1"}"#);
        assert_eq!(
            kit_with(&svc, &mut |c| none.run(c), false, &k)
                .expect_err("rcon")
                .status,
            503
        );
        assert_eq!(
            kit_with(&svc, &mut |c| none.run(c), true, &k)
                .expect_err("no bot")
                .status,
            404
        );
        assert_eq!(
            kit_with(&svc, &mut |c| none.run(c), true, &json(r#"{"name":"a b"}"#))
                .expect_err("name")
                .status,
            400
        );
    }

    #[test]
    fn console_inv_a_linked_machine_is_read_through_its_container() {
        let svc = svc_in("link", None);
        add_site(
            &svc,
            r#"{"name":"chest","x":10,"y":64,"z":10,"purpose":"any"}"#,
        );
        add_site(
            &svc,
            r#"{"name":"machine","x":20,"y":64,"z":20,"purpose":"furnace","via":"chest"}"#,
        );
        let mut f = Fake::new(&[
            (
                "data get block 10 64 10 id",
                "has the following block data: \"minecraft:barrel\"",
            ),
            (
                "data get block 10 64 10 Items",
                "Found no elements matching Items",
            ),
        ]);
        let a = json(r#"{"target":{"type":"block","x":20,"y":64,"z":20}}"#);
        let v = inventory_with(&svc, &mut |c| f.run(c), true, &a).expect("through");
        assert_eq!(v.get("id").str(), Some("minecraft:barrel"));
        assert!(f.log.iter().all(|c| c.contains("10 64 10")), "{:?}", f.log);
    }
}
