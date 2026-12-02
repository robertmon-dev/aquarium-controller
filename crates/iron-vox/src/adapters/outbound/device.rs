use anyhow::{ensure, Context, Result};
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;

use crate::domain::{Reading, Telemetry, Vitals};
use crate::ports::{DeviceFeed, Snapshot};

pub struct Device {
    pub client: Client,
    pub endpoint: Url,
    pub token: String,
}

#[derive(Deserialize)]
struct TelemetryDto {
    system_health: HealthDto,
    temperature: TemperatureDto,
    co2: Co2Dto,
    flood: Option<FloodDto>,
    leak_detected: bool,
}

#[derive(Deserialize)]
struct HealthDto {
    uptime_seconds: u64,
}

#[derive(Deserialize)]
struct TemperatureDto {
    tank_celsius: Option<f32>,
    sump_celsius: Option<f32>,
}

#[derive(Deserialize)]
struct Co2Dto {
    #[serde(default)]
    ph_latched: bool,
}

#[derive(Deserialize)]
struct FloodDto {
    latched: bool,
}

impl DeviceFeed for Device {
    async fn fetch(&self) -> Result<Snapshot> {
        let response = self
            .client
            .get(self.endpoint.clone())
            .bearer_auth(&self.token)
            .send()
            .await
            .context("reaching the controller")?;
        ensure!(
            response.status() == StatusCode::OK,
            "controller returned HTTP {}",
            response.status()
        );
        parse_snapshot(response.text().await?)
    }
}

fn parse_snapshot(payload: String) -> Result<Snapshot> {
    let dto: TelemetryDto =
        serde_json::from_str(&payload).context("unreadable controller telemetry")?;
    let reading = Reading {
        telemetry: Telemetry::Fresh {
            uptime_s: dto.system_health.uptime_seconds,
        },
        vitals: (dto.system_health.uptime_seconds > 0).then(|| Vitals {
            leak: dto.leak_detected || dto.flood.is_some_and(|flood| flood.latched),
            tank_c: dto.temperature.tank_celsius,
            sump_c: dto.temperature.sump_celsius,
            ph_latched: dto.co2.ph_latched,
        }),
    };
    Ok(Snapshot { reading, payload })
}

#[cfg(test)]
mod tests;
