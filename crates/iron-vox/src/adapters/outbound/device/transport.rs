use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use anyhow::{anyhow, bail, ensure, Context, Result};
use request_signing::{
    decode_hex, digest, format_authorization, format_digest, open_response, response_key, sign,
    Authorization, Request, ResponseKey, BOOT_LEN, NONCE_LEN, SEAL_NONCE_LEN, TAG_LEN,
};
use reqwest::{Client, Response, StatusCode, Url};
use serde::Deserialize;

const CLOCK_PATH: &str = "/api/auth/clock";
const MAX_PLAINTEXT: usize = 16 * 1024 + 2;
const MAX_SEALED: usize = MAX_PLAINTEXT + SEAL_NONCE_LEN + TAG_LEN;
const MAX_CLOCK: usize = 1024;
const MAX_REASON: usize = 64;

pub struct Transport {
    client: Client,
    endpoint: Url,
    token: String,
    response_key: ResponseKey,
    clock: Mutex<Option<KnownClock>>,
}

#[derive(Clone, Copy)]
struct KnownClock {
    boot: [u8; BOOT_LEN],
    device_now: u32,
    synced_at: Instant,
}

impl KnownClock {
    fn now(&self) -> ([u8; BOOT_LEN], u32) {
        let elapsed = u32::try_from(self.synced_at.elapsed().as_secs()).unwrap_or(u32::MAX);
        (self.boot, self.device_now.saturating_add(elapsed))
    }
}

#[derive(Deserialize)]
struct ClockDto {
    boot: String,
    now: u32,
}

enum Attempt {
    Body(Vec<u8>),
    Stale,
}

impl Transport {
    pub fn new(client: Client, endpoint: Url, token: String) -> Self {
        let response_key = response_key(token.as_bytes());
        Self {
            client,
            endpoint,
            token,
            response_key,
            clock: Mutex::new(None),
        }
    }

    pub async fn get(&self) -> Result<Vec<u8>> {
        if let Attempt::Body(body) = self.attempt(false).await? {
            return Ok(body);
        }
        match self.attempt(true).await? {
            Attempt::Body(body) => Ok(body),
            Attempt::Stale => bail!("controller keeps calling the clock stale"),
        }
    }

    async fn device_time(&self, refresh: bool) -> Result<([u8; BOOT_LEN], u32)> {
        if !refresh {
            if let Some(known) = *self.clock.lock().unwrap_or_else(PoisonError::into_inner) {
                return Ok(known.now());
            }
        }
        let response = self
            .client
            .get(self.endpoint.join(CLOCK_PATH)?)
            .send()
            .await
            .context("reaching the controller clock")?;
        ensure!(
            response.status() == StatusCode::OK,
            "controller clock returned HTTP {}",
            response.status()
        );
        let raw = read_capped(response, MAX_CLOCK).await?;
        let dto: ClockDto = serde_json::from_slice(&raw).context("unreadable controller clock")?;
        let known = KnownClock {
            boot: decode_hex(&dto.boot).context("controller boot id is not 16 hex digits")?,
            device_now: dto.now,
            synced_at: Instant::now(),
        };
        *self.clock.lock().unwrap_or_else(PoisonError::into_inner) = Some(known);
        Ok(known.now())
    }

    async fn attempt(&self, refresh: bool) -> Result<Attempt> {
        let (boot, ts) = self.device_time(refresh).await?;
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce)
            .map_err(|error| anyhow!("no randomness for the request nonce: {error}"))?;
        let target = match self.endpoint.query() {
            Some(query) => format!("{}?{query}", self.endpoint.path()),
            None => self.endpoint.path().to_owned(),
        };
        let request = Request {
            method: "GET",
            target: &target,
            boot,
            ts,
            nonce,
            digest: digest(b""),
        };
        let auth = Authorization {
            boot,
            ts,
            nonce,
            sig: sign(self.token.as_bytes(), &request),
        };
        let response = self
            .client
            .get(self.endpoint.clone())
            .header("Authorization", format_authorization(&auth))
            .header("Content-Digest", format_digest(&request.digest))
            .send()
            .await
            .context("reaching the controller")?;
        let http = response.status();
        let sealed = read_capped(response, MAX_SEALED).await?;
        let Some((status, body)) = open_response(&self.response_key, &nonce, &sealed) else {
            ensure!(
                http != StatusCode::UNAUTHORIZED,
                "controller rejected the signed request (check DEVICE_READ_TOKEN)"
            );
            bail!("controller answer (HTTP {http}) did not decrypt");
        };
        if status == 401 && body.trim_ascii() == b"stale" {
            return Ok(Attempt::Stale);
        }
        ensure!(
            status == 200,
            "controller returned HTTP {status}: {}",
            reason(&body)
        );
        Ok(Attempt::Body(body))
    }
}

fn reason(body: &[u8]) -> String {
    String::from_utf8_lossy(body)
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_REASON)
        .collect()
}

async fn read_capped(mut response: Response, limit: usize) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .context("reading the controller answer")?
    {
        ensure!(
            body.len() + chunk.len() <= limit,
            "controller answer exceeds {limit} bytes"
        );
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests;
