use std::time::Duration;

use anyhow::{ensure, Context, Result};
use reqwest::{Client, Url};
use serde_json::json;

use crate::domain::{Reading, Telemetry};
use crate::ports::TelemetrySource;

pub struct Influx {
    pub client: Client,
    pub endpoint: Url,
    pub org: String,
    pub bucket: String,
    pub token: String,
    pub window: Duration,
}

impl TelemetrySource for Influx {
    async fn observe(&self) -> Result<Reading> {
        let query = flux_query(&self.bucket, self.window)?;
        let response = self
            .client
            .post(self.endpoint.clone())
            .query(&[("org", &self.org)])
            .header("Authorization", format!("Token {}", self.token))
            .header("Accept", "application/csv")
            .json(&json!({"query": query, "dialect": {"annotations": [], "header": true}}))
            .send()
            .await?;
        ensure!(
            response.status() == reqwest::StatusCode::OK,
            "InfluxDB returned HTTP {}",
            response.status()
        );
        parse_telemetry(&response.bytes().await?).map(Reading::from)
    }
}

fn flux_query(bucket: &str, window: Duration) -> Result<String> {
    let bucket = serde_json::to_string(bucket)?.replace("${", "\\${");
    let seconds = window.as_secs();
    Ok(format!(
        r#"from(bucket: {bucket})
            |> range(start: -{seconds}s)
            |> filter(fn: (r) => r._measurement == "aquarium_health" and r._field == "uptime_s")
            |> last()
            |> keep(columns: ["_value"])"#
    ))
}

fn parse_telemetry(body: &[u8]) -> Result<Telemetry> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Telemetry::Missing);
    }
    let mut csv = csv::Reader::from_reader(body);
    let value = csv
        .headers()?
        .iter()
        .position(|column| column == "_value")
        .context("InfluxDB response is missing _value")?;
    let mut newest = None;
    for row in csv.records() {
        let row = row?;
        let uptime = row.get(value).context("InfluxDB row is missing uptime")?;
        let uptime = uptime
            .parse::<u64>()
            .context("invalid uptime in InfluxDB response")?;
        newest = newest.max(Some(uptime));
    }
    Ok(newest.map_or(Telemetry::Missing, |uptime_s| Telemetry::Fresh { uptime_s }))
}

#[cfg(test)]
mod tests;
