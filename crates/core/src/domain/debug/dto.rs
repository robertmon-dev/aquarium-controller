use serde::Serialize;

use super::{DebugBlocker, DebugGroup};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct DebugOutputDto {
    pub group: DebugGroup,
    pub id: &'static str,
    pub on: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub duty_percent: Option<u8>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub remaining_s: Option<u32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub fault: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct DebugBlockedDto {
    pub group: DebugGroup,
    pub id: &'static str,
    pub reason: DebugBlocker,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct DebugInterlocksDto {
    pub enabled: bool,
    pub blocked: Vec<DebugBlockedDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub struct DebugStateDto {
    pub interlocks: DebugInterlocksDto,
    pub outputs: Vec<DebugOutputDto>,
}
