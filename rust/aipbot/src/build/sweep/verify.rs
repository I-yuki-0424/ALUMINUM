//! Verify: a dry build of a plan against the blueprint (stub).

use super::types::Plan;
use crate::work::jobs::blueprint::Blueprint;

/// What a check found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// cells the plan places wrongly or not at all
    pub wrong: usize,
    pub notes: Vec<String>,
}

/// Checks a plan (not built yet: reports the check as missing).
pub fn check(_bp: &Blueprint, _p: &Plan) -> Report {
    Report { wrong: 0, notes: vec!["not built yet".into()] }
}
