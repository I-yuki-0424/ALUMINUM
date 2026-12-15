//! From a wanted state to a click: the clicked face, the hit point, the look. Every click goes into the target cell itself (the server fills a
//! replaceable cell), so no neighbour is opened and nothing has to be in sight. `build::vanilla::predict` is the judge: an aim counts only when
//! the state it predicts holds every property the blueprint decides.

use crate::build::state::{self as S, St};
use crate::build::vanilla::{self, Click as Ctx};

/// One way to click a state into a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub face: u8,
    pub cursor: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

/// Properties only a later click on the standing block sets, with the value the placement gives.
const LATER: [(&str, &str); 5] = [
    ("delay", "1"),
    ("mode", "compare"),
    ("note", "0"),
    ("open", "false"),
    ("candles", "1"),
];

/// What one click can give of `want`, and whether a later click has to finish it.
pub fn one_click(want: &St) -> (St, bool) {
    let mut later = false;
    let mut s = want.clone();
    for (k, v) in &mut s.props {
        if !S::decided(&want.name, k) {
            continue;
        }
        if let Some((_, d)) = LATER.iter().find(|(n, _)| n == k) {
            if v != d {
                later = true;
                *v = (*d).to_string();
            }
        }
    }
    (s, later)
}

/// Properties that come from the click: a prediction that does not name one of them proves nothing.
const FROM_CLICK: [&str; 11] = [
    "facing",
    "axis",
    "half",
    "type",
    "face",
    "rotation",
    "hanging",
    "shape",
    "orientation",
    "vertical_direction",
    "attachment",
];

/// Families that go by the looking directions, and by the clicked face only when a neighbour was clicked: the two must agree here.
fn by_looking(n: &str) -> bool {
    n.ends_with("torch")
        || n.ends_with("_sign")
        || n.ends_with("_banner")
        || n.ends_with("_button")
        || n.ends_with("lantern")
        || n.ends_with("_skull")
        || n.ends_with("_head")
        || n.ends_with("_coral_fan")
        || matches!(n, "lever" | "grindstone" | "ladder")
}

/// The look vector of protocol degrees.
pub fn look(yaw: f32, pitch: f32) -> [f64; 3] {
    let (y, p) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    [-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos()]
}

/// The neighbourhood of the cell at the time of the click.
pub struct Near<'a> {
    pub at: &'a dyn Fn(i32, i32, i32) -> Option<St>,
    pub solid: &'a dyn Fn(i32, i32, i32) -> bool,
}

/// Does the server make `want` (a state one click can give) of this click?
pub fn gives(want: &St, item: &str, a: &Aim, near: &Near) -> bool {
    let face = vanilla::DIRS[usize::from(a.face.min(5))];
    let dir = look(a.yaw, a.pitch);
    if by_looking(item) {
        let first = vanilla::ordered_by_nearest(dir[0], dir[1], dir[2])[0];
        if crate::build::rules::opp(face) != Some(first) {
            return false;
        }
    }
    let got = vanilla::predict(
        item,
        &Ctx {
            face,
            hit_y: f64::from(a.cursor[1]),
            hit_xz: [f64::from(a.cursor[0]), f64::from(a.cursor[2])],
            look: dir,
            sneak: false,
            at: near.at,
            solid: near.solid,
        },
    );
    let Some(got) = got else { return false };
    let chest = matches!(want.name.as_str(), "chest" | "trapped_chest");
    if got.name != want.name {
        return false;
    }
    want.props.iter().all(|(k, v)| {
        if !S::decided(&want.name, k) || k == "waterlogged" {
            return true;
        }
        let g = got.prop(k);
        if chest && k == "type" {
            // the first half of a pair stands single until the second one joins it
            return g == Some(v)
                || (g == Some("single")
                    && partner(want).is_some_and(|d| (near.at)(d[0], d[1], d[2]).is_none()));
        }
        match g {
            Some(g) => g == v,
            None => !FROM_CLICK.contains(&k.as_str()),
        }
    })
}

/// A neighbour as it stands now: half a pair is a single chest until the other half is there.
pub fn now(s: &St, partner_stands: &dyn Fn([i32; 3]) -> bool) -> St {
    let mut s = s.clone();
    if matches!(s.name.as_str(), "chest" | "trapped_chest") {
        if let Some(d) = partner(&s) {
            if !partner_stands(d) {
                for (k, v) in &mut s.props {
                    if k == "type" {
                        *v = "single".into();
                    }
                }
            }
        }
    }
    s
}

/// Where the other half of a paired chest stands.
pub fn partner(s: &St) -> Option<[i32; 3]> {
    let f = s.prop("facing")?;
    let d = match s.prop("type")? {
        "left" => crate::build::rules::cw(f)?,
        "right" => crate::build::rules::ccw(f)?,
        _ => return None,
    };
    crate::build::rules::vec_of(d)
}

/// The first aim that does (`good` judges), the preferred yaw first. None: one click cannot give `want` here.
pub fn aims(want: &St, prefer: f32, good: &dyn Fn(&Aim) -> bool) -> Option<Aim> {
    let mut yaws = vec![prefer, 0.0, 90.0, 180.0, -90.0];
    if let Some(r) = want.prop("rotation").and_then(|r| r.parse::<f32>().ok()) {
        yaws.push(r * 22.5 - 180.0);
        yaws.push(if r >= 8.0 { r * 22.5 - 360.0 } else { r * 22.5 });
    }
    // the hit point: a slab's half goes by its height, a door's hinge by its side
    let spots: &[[f32; 3]] = if want.prop("hinge").is_some() {
        &[
            [0.25, 0.5, 0.25],
            [0.75, 0.5, 0.75],
            [0.25, 0.5, 0.75],
            [0.75, 0.5, 0.25],
        ]
    } else {
        &[[0.5, 0.5, 0.5], [0.5, 0.75, 0.5]]
    };
    for cursor in spots {
        for yaw in &yaws {
            for pitch in [0.0f32, 80.0, -80.0] {
                for face in [1u8, 2, 3, 4, 5, 0] {
                    let a = Aim {
                        face,
                        cursor: *cursor,
                        yaw: *yaw,
                        pitch,
                    };
                    if good(&a) {
                        return Some(a);
                    }
                }
            }
        }
    }
    None
}
