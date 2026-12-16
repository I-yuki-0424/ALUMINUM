//! The lane motor (TASK-20261215-100): the body sprints (or sprint-jumps) straight along an axis while a caller's list of precomputed uses
//! goes out in the same tick. It does not stop, search or sleep between blocks, and it does no ray tests: the caller worked the uses out.
//!
//! One tick, called from `Brain::tick` (after the physics step, before the position update; more calls in the same step do nothing):
//!
//! 1. the uses, in the caller's order ([`Bot::use_cell`]: look and hotbar slot only when they change, the use packet on the target cell
//!    itself, which the server fills because it is replaceable, so nothing is clicked open and no sneak is needed), then one swing;
//! 2. the keys and the running direction of the next step: the lane's centre held, a jump again at every landing, the brake;
//! 3. `Body::report` = [`Rush::held`]: the tick's position update carries that look, not the running direction. It is the yaw the server's
//!    HEAD has in the next tick, from which observers, pistons, droppers, barrels, crafters ... take their facing
//!    (docs/proposed/sim-real/unit-h-place.md), while the pitch counts as it is at the use.
//!
//! A use is dropped, and counted in [`Counts`], when the cell is no longer replaceable, the server would find it out of reach (it would not
//! answer, and the prediction would stay as a phantom block), the slot is empty, the block would stand in the body, or the use needs a head
//! yaw the server does not have yet. Offering a use again is harmless: a cell already placed counts as `occupied`.
//!
//! The server also sends back the cell in front of the clicked `face`. Choose a face whose neighbour is not laid in the next ticks, or on a
//! connection with latency that answer takes the prediction of the neighbour away for a moment (a floor is best clicked on its top face).

use super::facts::GameMode;
use super::fallguard::held;
use super::physics::Key;
use crate::bot::{game_mode, Bot};
use crate::build::survey::replaceable;
use aipcore::world::World;

/// One precomputed use: the target cell, the clicked face (0..5: down, up, north, south, west, east), the hit point in the cell, the look in
/// the game's degrees, the hotbar slot (0..8) and the state the server will make of it (the bot's prediction).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Use {
    pub cell: [i32; 3],
    pub face: u8,
    pub cursor: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub slot: u8,
    pub state: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Z,
}

/// Why the body does not run on. The motor keeps trying: it runs again on the tick the way is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// no floor in front of the body (not laid yet)
    NoFloor,
    /// something in the two cells the body needs
    Wall,
    /// a cell in front is not loaded, or there is no world
    Unloaded,
    /// debug builds: a use of this cell needs a head yaw that was not reported in the previous tick (nothing was sent)
    HeadYaw([i32; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RushState {
    Running,
    /// stands still in the lane's last cell (uses still go out; end with [`Rush::finish`])
    Arrived,
    Blocked(Why),
    /// more than half a block below the lane
    Fell,
}

/// What became of the uses offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub sent: u64,
    pub occupied: u64,
    pub far: u64,
    pub in_body: u64,
    pub no_item: u64,
    pub head_yaw: u64,
}

/// Cells in front that a jump passes over: 12 ticks at sprint-jump speed and the front of the body.
const JUMP_LEN: f64 = 5.0;
/// No jump is started closer than this to the end: it must land and brake on the ground.
const JUMP_STOP: f64 = 6.0;
/// What stays of the horizontal speed per tick without keys (ground of slipperiness 0.6; air).
const GROUND: f64 = 0.6 * 0.91;
const AIR: f64 = 0.91;
const HALF: f64 = 0.3;

#[derive(Clone, Debug)]
pub struct Rush {
    pub axis: Axis,
    /// +1 or -1 along the axis
    pub dir: i32,
    /// the lane's cell on the other horizontal axis (the body runs on its centre)
    pub cross: i32,
    /// the feet's height (the top of the floor)
    pub y: i32,
    /// the lane's last cell along the axis
    pub end: i32,
    /// sprint-jump where three cells are free above the floor
    pub jump: bool,
    /// the look reported at the end of each tick (the game's degrees: yaw, pitch)
    pub held: (f32, f32),
    pub counts: Counts,
    last: Option<(u64, RushState)>,
}

/// Blocks whose placement reads the server's head yaw (`BlockPlaceContext.getNearestLookingDirection(s)`).
pub fn reads_head(name: &str) -> bool {
    matches!(
        name,
        "observer"
            | "piston"
            | "sticky_piston"
            | "dispenser"
            | "dropper"
            | "barrel"
            | "crafter"
            | "lever"
            | "grindstone"
            | "lantern"
            | "soul_lantern"
            | "tripwire_hook"
            | "ladder"
    ) || [
        "torch",
        "_button",
        "_sign",
        "_banner",
        "_skull",
        "_head",
        "_coral_fan",
        "_coral_wall_fan",
    ]
    .iter()
    .any(|e| name.ends_with(e))
}

fn same_yaw(a: f32, b: f32) -> bool {
    let d = (a - b).rem_euclid(360.0);
    !(1e-3..=360.0 - 1e-3).contains(&d)
}

impl Rush {
    /// A lane along `axis` in direction `dir` to the cell `end`; reports the direction it runs in until `held` is set.
    pub fn new(axis: Axis, dir: i32, cross: i32, y: i32, end: i32, jump: bool) -> Rush {
        let dir = if dir < 0 { -1 } else { 1 };
        let yaw = match (axis, dir) {
            (Axis::Z, 1) => 0.0,
            (Axis::X, -1) => 90.0,
            (Axis::Z, _) => 180.0,
            (Axis::X, _) => -90.0,
        };
        Rush {
            axis,
            dir,
            cross,
            y,
            end,
            jump,
            held: (yaw, 0.0),
            counts: Counts::default(),
            last: None,
        }
    }

    /// (along the lane, across it) of a world vector.
    fn split(&self, v: [f64; 3]) -> (f64, f64) {
        match self.axis {
            Axis::X => (v[0] * f64::from(self.dir), v[2]),
            Axis::Z => (v[2] * f64::from(self.dir), v[0]),
        }
    }
    /// The world (x, z) of (along, across).
    fn join(&self, along: f64, cross: f64) -> (f64, f64) {
        let a = along * f64::from(self.dir);
        match self.axis {
            Axis::X => (a, cross),
            Axis::Z => (cross, a),
        }
    }

    /// The body's distance from the lane's centre, sideways.
    pub fn off_centre(&self, bot: &Bot) -> f64 {
        self.split(bot.act.body.entity.pos).1 - f64::from(self.cross) - 0.5
    }

    /// One tick (module doc). `seq` is the bot's use sequence.
    pub fn tick(&mut self, bot: &mut Bot, uses: &[Use], seq: &mut i32) -> RushState {
        let step = bot.stats.stepped;
        if let Some((s, r)) = self.last {
            if s == step {
                return r;
            }
        }
        let r = match self.place(bot, uses, seq) {
            Ok(()) => self.steer(bot),
            Err(cell) => {
                self.keys(bot, false, false, false);
                RushState::Blocked(Why::HeadYaw(cell))
            }
        };
        bot.act.body.report = Some(self.held);
        self.last = Some((step, r));
        r
    }

    /// Releases the keys and gives the reported look back to the physics.
    pub fn finish(&mut self, bot: &mut Bot) {
        self.keys(bot, false, false, false);
        bot.act.body.report = None;
    }

    fn keys(&self, bot: &mut Bot, run: bool, jump: bool, back: bool) {
        bot.set_control(Key::Left, false);
        bot.set_control(Key::Right, false);
        bot.set_control(Key::Sneak, false);
        bot.set_control(Key::Back, back);
        bot.set_control(Key::Forward, run);
        bot.set_control(Key::Sprint, run);
        bot.set_control(Key::Jump, jump);
    }

    /// The tick's uses. Err (debug builds only): the first use whose head yaw the server does not have; nothing was sent.
    fn place(&mut self, bot: &mut Bot, uses: &[Use], seq: &mut i32) -> Result<(), [i32; 3]> {
        if uses.is_empty() {
            return Ok(());
        }
        let reg = bot.kit.reg.clone();
        let head = bot.act.body.head_yaw();
        let turned = |u: &Use| {
            reads_head(reg.state_name(u.state)) && !head.is_some_and(|h| same_yaw(h, u.yaw))
        };
        if cfg!(debug_assertions) {
            if let Some(u) = uses.iter().find(|u| turned(u)) {
                return Err(u.cell);
            }
        }
        // the server measures from where the last position packet left the body
        let sent = *bot.act.body.last_sent();
        let eye = [sent.x, sent.y + bot.act.body.eye_height, sent.z];
        let reach = match game_mode(bot.session.state.game.game_mode.as_deref()) {
            GameMode::Creative => 6.0,
            _ => 5.5,
        };
        let pos = bot.act.body.entity.pos;
        let mut n = 0;
        for u in uses {
            let lo = u.cell.map(f64::from);
            let d2: f64 = (0..3)
                .map(|k| (lo[k] - eye[k]).max(eye[k] - lo[k] - 1.0).max(0.0).powi(2))
                .sum();
            // the body where the server has it and where it is now
            let in_body = [[sent.x, sent.y, sent.z], pos].iter().any(|p| {
                p[0] + HALF > lo[0]
                    && p[0] - HALF < lo[0] + 1.0
                    && p[2] + HALF > lo[2]
                    && p[2] - HALF < lo[2] + 1.0
                    && p[1] + 1.8 > lo[1]
                    && p[1] < lo[1] + 1.0
            }) && reg.shapes(u.state).is_some_and(|s| !s.is_empty());
            let c = &mut self.counts;
            if turned(u) {
                c.head_yaw += 1;
            } else if d2 >= reach * reach {
                c.far += 1;
            } else if in_body {
                c.in_body += 1;
            } else if u.slot > 8 || bot.inv.inventory.slot(36 + i64::from(u.slot)).is_none() {
                c.no_item += 1;
            } else if !free(bot, u.cell) {
                c.occupied += 1;
            } else {
                c.sent += 1;
                n += 1;
                bot.use_cell(u, seq);
            }
        }
        if n > 0 {
            bot.swing_arm();
        }
        Ok(())
    }

    /// The keys and the running direction of the next step.
    fn steer(&mut self, bot: &mut Bot) -> RushState {
        let e = bot.act.body.entity;
        let y = f64::from(self.y);
        if e.pos[1] < y - 0.55 {
            self.keys(bot, false, false, false);
            return RushState::Fell;
        }
        let (a, c) = self.split(e.pos);
        let (va, vc) = self.split(e.vel);
        let left = f64::from(self.dir) * (f64::from(self.end) + 0.5) - a;
        if left.abs() < 0.45 && e.on_ground && va.abs() < 0.02 {
            self.keys(bot, false, false, false);
            return RushState::Arrived;
        }
        // the running direction: along the lane, leaning to its centre
        let lean = (1.2 * (f64::from(self.cross) + 0.5 - c) - 3.0 * vc).clamp(-0.5, 0.5);
        let (dx, dz) = self.join(1.0, lean);
        bot.act.body.set_look((-dx).atan2(-dz), 0.0, false);

        // past the stop, or sliding on without keys: brake
        let slide = va / (1.0 - if e.on_ground { GROUND } else { AIR });
        if left <= slide.max(0.0) {
            // in the air the keys have little grip and the landing brakes; behind the stop the back key walks back
            let back = left < -0.1 || (!e.on_ground && va > 0.05);
            self.keys(bot, false, false, back);
            return RushState::Running;
        }
        let want_jump = self.jump && left >= JUMP_STOP;
        match ahead(self, bot, a, c, va.max(0.0), want_jump) {
            Ok(jump) => {
                self.keys(bot, true, jump, false);
                RushState::Running
            }
            Err(why) => {
                self.keys(bot, false, false, va > 0.05);
                RushState::Blocked(why)
            }
        }
    }
}

fn free(bot: &Bot, c: [i32; 3]) -> bool {
    bot.session.world().is_some_and(|w| {
        bot.act
            .overlay
            .over(w.snapshot_for(bot.session.bot))
            .state(c[0], c[1], c[2])
            .is_some_and(|s| replaceable(bot.kit.reg.state_name(s)))
    })
}

/// Can the body at (a, c) along / across the lane run on (Ok), and may it jump (Ok(true))? The floor and two free cells where the next steps
/// take it; for a jump three free cells over the jump's length.
fn ahead(r: &Rush, bot: &Bot, a: f64, c: f64, v: f64, want_jump: bool) -> Result<bool, Why> {
    let w = bot.session.world().ok_or(Why::Unloaded)?;
    let reg = &bot.kit.reg;
    let mut view = bot.act.overlay.over(w.snapshot_for(bot.session.bot));
    // the floor under the body's middle two steps on
    let (x, z) = r.join(a + HALF + 2.0 * v, c);
    if !held(reg, &mut view, x, f64::from(r.y), z, 0.6) {
        return Err(Why::NoFloor);
    }
    let mut clear = |along: f64, dy: i32| -> Option<bool> {
        for side in [c - HALF + 1e-3, c + HALF - 1e-3] {
            let (x, z) = r.join(along, side);
            let s = view.state(x.floor() as i32, r.y + dy, z.floor() as i32)?;
            if reg.shapes(s).is_some_and(|b| !b.is_empty()) {
                return Some(false);
            }
        }
        Some(true)
    };
    let front = a + HALF + 0.05 + v;
    for dy in 0..2 {
        match clear(front, dy) {
            None => return Err(Why::Unloaded),
            Some(false) => return Err(Why::Wall),
            Some(true) => {}
        }
    }
    if !want_jump {
        return Ok(false);
    }
    // the cells the jump passes: from the body's back to the landing
    let mut d = -HALF;
    while d <= JUMP_LEN {
        for dy in 0..3 {
            if clear(a + d, dy) != Some(true) {
                return Ok(false);
            }
        }
        d += 0.9;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lane_vectors_and_yaws() {
        for (axis, dir, yaw, v) in [
            (Axis::X, 1, -90.0, [1.0, 0.0, 0.0]),
            (Axis::X, -1, 90.0, [-1.0, 0.0, 0.0]),
            (Axis::Z, 1, 0.0, [0.0, 0.0, 1.0]),
            (Axis::Z, -1, 180.0, [0.0, 0.0, -1.0]),
        ] {
            let r = Rush::new(axis, dir, 3, 64, 9, true);
            assert_eq!(r.held, (yaw, 0.0));
            assert_eq!(r.split(v), (1.0, 0.0));
            assert_eq!(r.join(1.0, 0.0), (v[0], v[2]));
        }
        assert!(same_yaw(-90.0, 270.0) && same_yaw(0.0, 360.0) && !same_yaw(0.0, 90.0));
        assert!(reads_head("observer") && reads_head("wall_torch") && !reads_head("stone"));
    }

    /// An observer offered before its yaw was reported in an earlier tick: refused in a debug build, skipped and counted in a release build;
    /// nothing is sent either way, and the tick reports the held look.
    #[test]
    fn a_use_without_its_head_yaw_is_not_sent() {
        use crate::bot::{Kit, Options};
        use crate::client::Shared;
        use std::sync::Arc;
        let reg = Arc::new(crate::data::Registry::vanilla());
        let kit = Arc::new(Kit::new(reg.clone()).expect("kit"));
        let shared = Arc::new(Shared::with_vanilla(reg.clone()));
        let mut b = Bot::offline(shared, kit, 1, "T", Options::default(), 0.0);
        let u = Use {
            cell: [1, 0, 1],
            face: 1,
            cursor: [0.5; 3],
            yaw: 0.0,
            pitch: 0.0,
            slot: 0,
            state: reg.block_by_name("observer").expect("block").default_state,
        };
        let mut r = Rush::new(Axis::X, 1, 0, 0, 9, false);
        r.held = (0.0, 0.0);
        let mut seq = 0;
        let st = r.tick(&mut b, &[u], &mut seq);
        if cfg!(debug_assertions) {
            assert_eq!(st, RushState::Blocked(Why::HeadYaw(u.cell)));
        } else {
            assert_eq!(r.counts.head_yaw, 1);
        }
        assert_eq!((seq, r.counts.sent, b.out.len()), (0, 0, 0));
        assert_eq!(b.act.body.report, Some((0.0, 0.0)));
        r.finish(&mut b);
        assert_eq!(b.act.body.report, None);
    }
}
