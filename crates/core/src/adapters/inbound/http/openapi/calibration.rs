use crate::domain::calibration::{Calibration, CalibrationPatch};
use crate::domain::metrics::ProbeVoltagesDto;

#[utoipa::path(
    get,
    path = "/api/calibration",
    tag = "calibration",
    summary = "Stored calibration",
    description = "pH buffer points, top-up tank temperature and TDS factor, with defaults for values that could not be loaded. Telemetry omits readings from a probe until its calibration is trusted again.",
    responses((status = 200, description = "Stored calibration", body = Calibration))
)]
pub(super) fn get_calibration() {}

#[utoipa::path(
    patch,
    path = "/api/calibration",
    tag = "calibration",
    summary = "Update the calibration",
    description = "Partial update merged onto the stored values. The device validates the pH calibration as one unit. If the record is damaged, sending the pH calibration or `tds_factor` restores the corresponding measurement after a successful write.",
    request_body = CalibrationPatch,
    responses(
        (status = 200, description = "Stored calibration", body = Calibration),
        (status = 400, description = "A value the device rejects", content_type = "text/plain", body = String),
        (status = 423, description = "The system is drained, so the electrodes are not wet; refill it first", content_type = "text/plain", body = String),
        (status = 500, description = "The existing calibration still could not be read from NVS, or the update could not be written", content_type = "text/plain", body = String)
    )
)]
pub(super) fn patch_calibration() {}

#[utoipa::path(
    get,
    path = "/api/probe",
    tag = "calibration",
    summary = "Raw probe voltages",
    description = "pH and TDS probe voltages with the epoch second they were sampled. A `sampled_at_epoch_s` of 0 means nothing has been sampled yet. When the TDS calibration is untrusted, a usable voltage also provides `tds_reference_ppm` at factor 1 for computing a new factor. These diagnostics are separate from telemetry and InfluxDB.",
    responses((status = 200, description = "Probe voltages", body = ProbeVoltagesDto))
)]
pub(super) fn get_probe_voltages() {}
