//! The map methods: surface heights and region maps read from the mounted world folder (`--world`) (console port stubs: each answers `not_ported` until its task lands; docs/proposed/bot-rust/service.md section 6).

use super::proto::Error;
use super::Service;
use crate::proto::json::Json;
use std::sync::Arc;

pub fn surface(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "surface: not ported yet (host/service/world_view.rs)",
    ))
}

pub fn map_index(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "map_index: not ported yet (host/service/world_view.rs)",
    ))
}

pub fn map_region(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "map_region: not ported yet (host/service/world_view.rs)",
    ))
}

pub fn map_refresh(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "map_refresh: not ported yet (host/service/world_view.rs)",
    ))
}
