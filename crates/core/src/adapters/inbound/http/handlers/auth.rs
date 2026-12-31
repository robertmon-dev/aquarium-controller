use picoserve::response::Json;

use crate::adapters::inbound::http::clock::{ClockDto, DeviceClock};

pub async fn clock(clock: DeviceClock) -> Json<ClockDto> {
    Json(clock.dto())
}
