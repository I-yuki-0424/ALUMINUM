//! The console's player list (console port stubs: each answers `not_ported` until its task lands; docs/proposed/bot-rust/service.md section 6).

use super::proto::Error;
use super::Service;
use crate::proto::json::Json;
use std::sync::Arc;

pub fn players(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "players: not ported yet (host/service/players.rs)",
    ))
}
