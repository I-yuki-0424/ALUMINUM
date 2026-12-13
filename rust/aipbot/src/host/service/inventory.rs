//! Inventories: a target's items, stack moves, the ender chest, the kit (console port stubs: each answers `not_ported` until its task lands; docs/proposed/bot-rust/service.md section 6).

use super::proto::Error;
use super::Service;
use crate::proto::json::Json;
use std::sync::Arc;

pub fn inventory(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "inventory: not ported yet (host/service/inventory.rs)",
    ))
}

pub fn move_stack(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "move_stack: not ported yet (host/service/inventory.rs)",
    ))
}

pub fn move_all_stacks(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "move_all_stacks: not ported yet (host/service/inventory.rs)",
    ))
}

pub fn ender_storage(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "ender_storage: not ported yet (host/service/inventory.rs)",
    ))
}

pub fn kit_bot(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "kit_bot: not ported yet (host/service/inventory.rs)",
    ))
}
