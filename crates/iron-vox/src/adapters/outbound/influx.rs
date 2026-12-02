use anyhow::{ensure, Context, Result};
use reqwest::{Client, Url};
use serde_json::json;

use crate::domain::Telemetry;
use crate::ports::TelemetrySource;

pub struct Influx {
    pub client: Client,
    pub endpoint: Url,
    pub org: String,
    pub bucket: String,
    pub token: String,
}

impl TelemetrySource for Influx {
    async fn observe(&self) -> Result<Telemetry> {
        let bucket = serde_json::to_string(&self.bucket)?.replace("${", "\\${");
        let query = format!(
            r#"from(bucket: {bucket})
                |> range(start: -5m)
                |> filter(fn: (r) => r._measurement == "aquarium_health" and r._field == "uptime_s")
                |> last()
                |> keep(columns: ["_value"])"#
        );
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
        parse_telemetry(&response.bytes().await?)
    }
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
    let mut telemetry = Telemetry::Missing;
    for row in csv.records() {
        let row = row?;
        let uptime = row.get(value).context("InfluxDB row is missing uptime")?;
        ensure!(
            uptime.parse::<u64>().is_ok(),
            "invalid uptime in InfluxDB response"
        );
        telemetry = Telemetry::Fresh;
    }
    Ok(telemetry)
}

#[cfg(test)]
mod tests;
