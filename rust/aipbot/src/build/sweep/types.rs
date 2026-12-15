//! The shared types of the sweep builder: a build is a list of commands "in this direction, on this axis, with this option, place up to here".
//! A slice is calculated once and repeated; nothing is searched while placing. All coordinates are blueprint coordinates (x y z from the box's minimum corner).

use crate::build::state::St;

/// The axis a stroke runs along.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Axis {
    X,
    Z,
}

/// Which standing neighbour makes a click legal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    /// the relative offset of a face neighbour that must be solid
    Face([i32; 3]),
    /// only an edge or corner neighbour exists
    Edge,
}

/// One click of the repeated slice.
#[derive(Clone, Debug, PartialEq)]
pub struct Click {
    /// position along the axis modulo the stroke's period
    pub phase: u16,
    /// when it is clicked: cells ahead (+) or behind (-) of the body along the travel direction
    pub lead: i16,
    /// the cell's height
    pub y: i32,
    /// the cell's cross coordinate (z when the axis is X, x when it is Z)
    pub c: i32,
    /// index into `Stroke.items` (= hotbar slot 0..8)
    pub item: u8,
    /// index into `Stroke.states`
    pub state: u16,
    /// clicked face: 0 down 1 up 2 north 3 south 4 west 5 east
    pub face: u8,
    /// the click point inside the cell
    pub cursor: [f32; 3],
    /// protocol degrees
    pub yaw: f32,
    /// protocol degrees
    pub pitch: f32,
    /// the block family reads the head yaw (observer, piston, sticky_piston, dropper, dispenser, barrel, crafter)
    pub head: bool,
    pub touch: Touch,
}

/// What the running lane stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Floor {
    /// the ground
    Ground,
    /// blocks of earlier strokes
    Built,
    /// blocks this stroke lays ahead of itself
    Own,
    /// a temporary strip
    Temp,
}

/// An ordering constraint between strokes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct After {
    pub stroke: u32,
    /// None: the other stroke is finished; Some(n): this body stays at least n cells behind the other one on the same axis
    pub gap: Option<u16>,
}

/// One command of the build: a body running along an axis, repeating its clicks every `period` cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub id: u32,
    pub bundle: u32,
    pub level: u16,
    pub axis: Axis,
    /// +1 or -1 along the axis
    pub dir: i8,
    /// the running range along the axis, from where to where (inclusive)
    pub from: i32,
    pub to: i32,
    /// y and c of the running lane
    pub feet: [i32; 2],
    /// the body jumps while running
    pub jump: bool,
    pub period: u16,
    /// block names; the index is the hotbar slot (at most 9)
    pub items: Vec<String>,
    pub states: Vec<St>,
    pub clicks: Vec<Click>,
    pub floor: Floor,
    pub after: Vec<After>,
}

/// One lane of a bundle.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub y: i32,
    pub c: i32,
    pub state: u16,
}

/// Parallel lanes with the same repeating pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct Bundle {
    pub id: u32,
    pub axis: Axis,
    pub from: i32,
    pub to: i32,
    pub period: u16,
    pub lanes: Vec<Lane>,
    pub states: Vec<St>,
    pub level: u16,
    /// (y, c) cells of scaffold the bundle needs
    pub scaffold: Vec<[i32; 2]>,
    pub targets: Vec<[i32; 2]>,
    /// phase -> lane -> state index (None: nothing at that phase)
    pub cells: Vec<Vec<Option<u16>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub place: String,
    pub axis: Option<Axis>,
    pub count: usize,
    pub from: [i32; 3],
    pub to: [i32; 3],
    /// the group this one continues
    pub continues: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub name: String,
    pub count: usize,
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Features {
    pub features: Vec<Feature>,
    pub bundles: Vec<Bundle>,
    /// cells no feature covers
    pub rest: Vec<[i32; 3]>,
}

/// The whole build.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub size: [i32; 3],
    pub bots: usize,
    pub temp_block: String,
    pub strokes: Vec<Stroke>,
    /// cells of temporary blocks
    pub temps: Vec<[i32; 3]>,
    pub rest: Vec<[i32; 3]>,
}
