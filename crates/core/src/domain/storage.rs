use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-export", ts(export))]
pub enum RecordFault {
    Unreadable,
    Damaged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageFault {
    pub record: &'static str,
    pub fault: RecordFault,
}
