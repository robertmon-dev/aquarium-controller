use crate::domain::calibration::{Calibration, CalibrationPatch};
use crate::domain::metrics::ProbeVoltagesDto;

#[utoipa::path(
    get,
    path = "/api/calibration",
    tag = "calibration",
    summary = "Stored calibration",
    description = "pH buffer points, top-up tank temperature and TDS factor.",
    responses((status = 200, description = "Stored calibration", body = Calibration))
)]
pub(super) fn get_calibration() {}

#[utoipa::path(
    patch,
    path = "/api/calibration",
    tag = "calibration",
    summary = "Update the calibration",
    description = "Partial update merged onto the stored values. The three pH points travel together: send all of them or none, because the device validates them as one unit.",
    request_body = CalibrationPatch,
    responses(
        (status = 200, description = "Stored calibration", body = Calibration),
        (status = 400, description = "A value the device rejects", content_type = "text/plain", body = String),
        (status = 500, description = "The values could not be written to NVS", content_type = "text/plain", body = String)
    )
)]
pub(super) fn patch_calibration() {}

#[utoipa::path(
    get,
    path = "/api/probe",
    tag = "calibration",
    summary = "Raw probe voltages",
    description = "pH and TDS probe voltages with the epoch second they were sampled; `sampled_at_epoch_s` 0 means nothing has been sampled yet. Diagnostics for the calibration screen, not exported to InfluxDB.",
    responses((status = 200, description = "Probe voltages", body = ProbeVoltagesDto))
)]
pub(super) fn get_probe_voltages() {}
