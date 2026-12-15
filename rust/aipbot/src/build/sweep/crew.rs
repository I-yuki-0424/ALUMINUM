//! The crew's board: which stroke is free, taken or done, and who waits for whom (stub).

use super::types::Plan;

/// The strokes of a plan and who runs which.
#[derive(Clone, Debug)]
pub struct Board {
    pub plan: Plan,
    /// blueprint minimum corner in the world
    pub off: [i32; 3],
    pub members: Vec<String>,
}

impl Board {
    pub fn new(plan: Plan, off: [i32; 3], members: Vec<String>) -> Board {
        Board { plan, off, members }
    }
}
