//! The sweep builder: a build as a list of commands "in this direction, on this axis, with this option, place up to here"; a slice is calculated
//! once and repeated, nothing is searched while placing. The types, the text format and the executor; the planner stages are stubs that later units fill in.
//!
//! - `types`, `text`: the shared types and the `AIPSWEEP 1` file; `cli`: `aipbot sweep show <plan.txt>`
//! - `analyze` (features and repetition), `levels`, `scaffold`, `order` (strokes, plan), `verify`: the planner
//! - `exec`, `crew` (the board of strokes), `kit` (items a crew needs): the executor; `drive`: the sweep inside a build job (the default; BUILD_SWEEP=0 = off)

pub mod analyze;
pub mod cli;
pub mod crew;
pub mod drive;
pub mod exec;
pub mod kit;
pub mod levels;
pub mod order;
pub mod scaffold;
pub mod text;
pub mod types;
pub mod verify;

pub use cli::main;
