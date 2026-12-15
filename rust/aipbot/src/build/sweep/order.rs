//! Order: features into strokes and a plan for `bots` bodies (stub).

use super::types::{Features, Plan};
use crate::work::jobs::blueprint::Blueprint;

/// The plan (not built yet).
pub fn plan(_bp: &Blueprint, _f: &Features, _bots: usize, _temp: &str) -> Result<Plan, String> {
    Err("not built yet".into())
}
