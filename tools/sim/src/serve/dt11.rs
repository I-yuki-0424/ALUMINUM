//! Unit DT11: the differential test's moving player (docs/proposed/fabric-engine/unit-DT11.md; the real side tools/dt-mod DtPlayer.java).
//! Steps: {"join": {"pos", "yaw", "pitch"}} (the player `dtp` joins with entity id 999, confirms the join's teleport, is teleported to `pos`
//! and confirms that too), {"move": [entry, ...]} (each entry the serverbound packets of one client tick, then one server tick: a teleport the
//! server sent is confirmed first unless "noconfirm", then the player commands "cmd", then one move packet (position, look, on-ground) unless
//! "still"; an entry is [x, y, z, ground] or {"pos", "ground", "yaw", "pitch", "cmd", "uses", "noconfirm", "still"}), {"leave": {}}. An entry's `uses`
//! (task t100) are clicks sent before its move packet, each a look packet, a held-slot packet and a use packet (`click`). The dump holds the
//! player as the entity `minecraft:player` with the saved keys of KEEP and "dt:events": the teleports (["tp", id, x, y, z, yaw, pitch]) and
//! kicks (["kick", key]) the server sent it since the last dump.
use super::Server;
use crate::json::J;
use std::cell::RefCell;

pub const NAME: &str = "dtp";
/// The saved keys compared (the real side's DtPlayer.KEEP).
pub const KEEP: [&str; 24] = ["Pos", "Motion", "Rotation", "FallDistance", "Fire", "Air", "OnGround", "Health", "HurtTime", "DeathTime", "AbsorptionAmount",
    "active_effects", "Inventory", "SelectedItemSlot", "XpP", "XpLevel", "XpTotal", "Score", "foodLevel", "foodTickTimer", "foodSaturationLevel",
    "foodExhaustionLevel", "abilities", "playerGameType"];

/// The scripted client: what the server sent since the last dump, the teleport to confirm, the look it sends.
#[derive(Default)]
pub struct Client { pub on: bool, pub events: Vec<J>, pub tp: Option<i32>, pub look: (f64, f64),
    /// the on-ground flag of the last move packet (a click's look packet repeats it) and the last block-change sequence number
    pub ground: bool, pub seq: i64 }
thread_local! { static C: RefCell<Client> = RefCell::new(Client::default()); }

/// A new scenario: no player.
pub fn reset() { C.with(|c| *c.borrow_mut() = Client::default()); }
/// Every answer of the server (dt.rs `q`): the teleports and kicks sent to the moving player.
pub fn seen(a: &J) {
    C.with(|c| {
        let mut c = c.borrow_mut();
        if !c.on { return; }
        for p in a.get("out").arr() {
            if p.at(0).s() != NAME { continue; }
            let b = p.at(2);
            match p.at(1).s() {
                "position" => { let id = b.get("teleportId").i() as i32; c.tp = Some(id);
                    c.events.push(J::Arr(vec![J::st("tp"), J::n(id), J::Num(b.get("x").f()), J::Num(b.get("y").f()), J::Num(b.get("z").f()), J::Num(b.get("yaw").f() as f32 as f64), J::Num(b.get("pitch").f() as f32 as f64)])); }
                "kick" => c.events.push(J::Arr(vec![J::st("kick"), J::st(b.get("translate").s())])),
                _ => {}
            }
        }
    })
}
fn q(srv: &mut Server, line: String) { super::dt::q(srv, line); }
fn confirm(srv: &mut Server) {
    let Some(id) = C.with(|c| c.borrow_mut().tp.take()) else { return };
    if srv.pidx(NAME).is_some() { q(srv, format!(r#"{{"op":"confirm","p":"{}","tp":{}}}"#, NAME, id)); }
}

/// {"join": ...}: see the module comment (the real side: PlayerList.placeNewPlayer, then ServerGamePacketListenerImpl.teleport).
pub fn join(srv: &mut Server, a: &J) {
    if srv.pidx(NAME).is_some() { leave(srv); }
    C.with(|c| { let mut c = c.borrow_mut(); c.on = true; c.tp = None; });
    let (eid, nid) = (srv.next_eid, srv.s.next_id);
    srv.next_eid = 999; srv.s.next_id = 999;
    q(srv, format!(r#"{{"op":"join","p":"{}"}}"#, NAME));
    srv.next_eid = eid; srv.s.next_id = nid;
    confirm(srv);
    let p = a.get("pos").arr();
    let p = if p.len() == 3 { [p[0].f(), p[1].f(), p[2].f()] } else { [0.5, 0.0, 0.5] };
    let (yaw, pitch) = (a.get("yaw").f() as f32 as f64, a.get("pitch").f() as f32 as f64);
    if let Some(pi) = srv.pidx(NAME) { srv.conn_teleport(pi, p[0], p[1], p[2], yaw, pitch); }
    let a = J::o(vec![("out", J::Arr(std::mem::take(&mut srv.out)))]); seen(&a);
    confirm(srv);
    C.with(|c| { let mut c = c.borrow_mut(); c.look = (yaw, pitch); c.ground = false; c.seq = 0; });
}

/// Task t100: one of an entry's `uses`, {"slot", "pos", "face", "cursor", "yaw", "pitch"} (the real side: DtPlayer.use): the look packet (the
/// entry's look where yaw or pitch is absent), the held-slot packet (when `slot` is there), the use packet with the cursor as floats.
fn click(srv: &mut Server, u: &J) {
    if srv.pidx(NAME).is_none() { return; }
    let (look, ground, seq) = C.with(|c| { let mut c = c.borrow_mut(); c.seq += 1; (c.look, c.ground, c.seq) });
    let or = |k: &str, d: f64| if u.get(k).is_null() { d } else { u.get(k).f() as f32 as f64 };
    q(srv, J::o(vec![("op", J::st("move")), ("p", J::st(NAME)), ("yaw", J::Num(or("yaw", look.0))), ("pitch", J::Num(or("pitch", look.1))), ("ground", J::Bool(ground))]).dump());
    if srv.pidx(NAME).is_some() && !u.get("slot").is_null() { q(srv, format!(r#"{{"op":"held","p":"{}","slot":{}}}"#, NAME, u.get("slot").i())); }
    if srv.pidx(NAME).is_none() { return; }
    let face = if u.get("face").s().is_empty() { "up" } else { u.get("face").s() };
    let fi = super::dt::DIRS.iter().position(|&f| f == face).unwrap_or(1);
    let cell = u.get("pos").arr();
    let cur = u.get("cursor").arr();
    let h = if cur.len() == 3 { [cur[0].f(), cur[1].f(), cur[2].f()] } else { [[0.5, 0.0, 0.5], [0.5, 1.0, 0.5], [0.5, 0.5, 0.0], [0.5, 0.5, 1.0], [0.0, 0.5, 0.5], [1.0, 0.5, 0.5]][fi] };
    let (c, h) = ([0, 1, 2].map(|k| cell[k].f().floor()), h.map(|v| J::Num(v as f32 as f64)));
    let [hx, hy, hz] = h;
    q(srv, J::o(vec![("op", J::st("use_on")), ("p", J::st(NAME)), ("hand", J::n(0)), ("x", J::Num(c[0])), ("y", J::Num(c[1])), ("z", J::Num(c[2])), ("face", J::n(fi as f64)),
        ("cx", hx), ("cy", hy), ("cz", hz), ("seq", J::Num(seq as f64))]).dump());
}

/// One entry of a `move` step (the packets only; the runner ticks after it).
pub fn entry(srv: &mut Server, e: &J) {
    if srv.pidx(NAME).is_none() { return; }
    let get = |k: &str| match e { J::Arr(v) => match k { "pos" => J::Arr(v.iter().take(3).cloned().collect()), "ground" => v.get(3).cloned().unwrap_or(J::Bool(false)), _ => J::Null }, o => o.get(k).clone() };
    if get("noconfirm") != J::Bool(true) { confirm(srv); }
    for c in get("cmd").arr() {
        let a = match c.s() { "press_shift_key" => 0, "release_shift_key" => 1, "stop_sleeping" => 2, "start_sprinting" => 3, "stop_sprinting" => 4, "start_riding_jump" => 5, "stop_riding_jump" => 6, "open_inventory" => 7, "start_fall_flying" => 8, _ => continue };
        if srv.pidx(NAME).is_some() { q(srv, format!(r#"{{"op":"action","p":"{}","a":{}}}"#, NAME, a)); }
    }
    let (y, p) = (get("yaw"), get("pitch"));
    C.with(|c| { let mut c = c.borrow_mut(); if !y.is_null() { c.look.0 = y.f() as f32 as f64; } if !p.is_null() { c.look.1 = p.f() as f32 as f64; } });
    for u in get("uses").arr() { click(srv, u); }
    let pos = get("pos").arr().to_vec();
    if get("still") == J::Bool(true) || pos.len() != 3 || srv.pidx(NAME).is_none() { return; }
    let (yaw, pitch) = C.with(|c| c.borrow().look);
    let ground = get("ground") == J::Bool(true);
    C.with(|c| c.borrow_mut().ground = ground);
    q(srv, J::o(vec![("op", J::st("move")), ("p", J::st(NAME)), ("x", J::Num(pos[0].f())), ("y", J::Num(pos[1].f())), ("z", J::Num(pos[2].f())), ("yaw", J::Num(yaw)), ("pitch", J::Num(pitch)), ("ground", J::Bool(ground))]).dump());
}

/// {"leave": {}}: the player disconnects.
pub fn leave(srv: &mut Server) {
    if srv.pidx(NAME).is_some() { q(srv, format!(r#"{{"op":"leave","p":"{}"}}"#, NAME)); }
    C.with(|c| { let mut c = c.borrow_mut(); c.on = false; c.tp = None; });
}

/// The player as an entity of the dump (dt.rs `dump`), None when none joined; a kicked or gone player shows once as {"gone": 1}.
pub fn entity(srv: &Server) -> Option<J> {
    if !C.with(|c| c.borrow().on) { return None; }
    let ev = C.with(|c| std::mem::take(&mut c.borrow_mut().events));
    let mut nbt = match srv.pidx(NAME) {
        Some(pi) => match super::dt::nj(&srv.player_tag(&srv.players[pi], 0)) { J::Obj(v) => v.into_iter().filter(|(k, _)| KEEP.contains(&k.as_str())).collect(), _ => vec![] },
        None => { C.with(|c| c.borrow_mut().on = false); vec![("gone".to_string(), J::n(1))] }
    };
    nbt.push(("dt:events".to_string(), J::Arr(ev)));
    nbt.sort_by(|a, b| a.0.cmp(&b.0));
    Some(J::o(vec![("type", J::st("minecraft:player")), ("k", J::n(-1)), ("nbt", J::Obj(nbt))]))
}

impl Server {
    /// `summon minecraft:experience_orb x y z {Value:n}`: ExperienceOrb(EntityType, Level) draws nothing (no yaw, no motion; its random from the
    /// item counter, as the DT mod's EntitySeed), then readAdditionalSaveData: the tag's Value, Count at least 1, Health the tag's (0 when absent).
    pub(super) fn summon_orb(&mut self, pos: [f64; 3], tag: &str) -> String {
        let value = super::items::parse_snbt(tag).and_then(|t| t.get("Value").map(|v| if let super::items::Nbt::Num(x) = v { *x as i32 } else { 0 })).unwrap_or(0);
        let id = self.add_orb(pos, value);
        let seed = self.s.rt.item_seed;
        if let Some(o) = self.ents.thrown.orbs.iter_mut().find(|o| o.id == id) { o.yaw = 0.0; o.vel = [0.0; 3]; o.health = 0; o.rng = crate::jrand::JRandom::new(seed); }
        "Summoned new Experience Orb".into()
    }
}
