//! Reads: nearby entities and containers, survey, dimensions, range checks, leaving a pit, tick query (console port stubs: each answers `not_ported` until its task lands; docs/proposed/bot-rust/service.md section 6).

use super::proto::Error;
use super::Service;
use crate::proto::json::Json;
use std::sync::Arc;

pub fn nearby_entities(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "nearby_entities: not ported yet (host/service/reads.rs)",
    ))
}

pub fn containers_near(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "containers_near: not ported yet (host/service/reads.rs)",
    ))
}

pub fn survey(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "survey: not ported yet (host/service/reads.rs)",
    ))
}

pub fn dimensions_list(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "dimensions_list: not ported yet (host/service/reads.rs)",
    ))
}

pub fn check_range(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "check_range: not ported yet (host/service/reads.rs)",
    ))
}

pub fn bots_in_range(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "bots_in_range: not ported yet (host/service/reads.rs)",
    ))
}

pub fn leave_pit(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "leave_pit: not ported yet (host/service/reads.rs)",
    ))
}

pub fn tick_query(_svc: &Arc<Service>, _args: &Json) -> Result<Json, Error> {
    Err(Error::new(
        "not_ported",
        "tick_query: not ported yet (host/service/reads.rs)",
    ))
}
