use std::collections::BTreeSet;
use std::env;
use std::fmt::Display;
use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::Url;

use crate::domain::{AlarmLimits, Thresholds};
use crate::dto::Availability;
use crate::secret::Secret;

const API_LISTEN: &str = "0.0.0.0:8081";
const WORKER_HEALTH_LISTEN: &str = "0.0.0.0:8083";
const VAPID_KEY_BYTES: usize = 32;
const DEFAULT_CONCURRENCY: usize = 1;
const DEFAULT_DELIVERY_ATTEMPTS: u32 = 12;
const DEFAULT_INFLUX_POLL_S: u64 = 30;
const DEFAULT_DEVICE_POLL_S: u64 = 10;
const DEFAULT_SNAPSHOT_EVERY_S: u64 = 60;
const DEFAULT_SNAPSHOT_KEEP_DAYS: u32 = 30;
const DEFAULT_TEMP_MIN_C: f32 = 24.0;
const DEFAULT_TEMP_MAX_C: f32 = 29.0;
const MIN_TEMP_SPAN_C: f32 = 1.0;
const DEFAULT_ALERT_AFTER_S: u64 = 60;
const DEFAULT_DEBUG_REMIND_AFTER_H: u64 = 2;
const SECONDS_PER_HOUR: u64 = 3_600;
const SECONDS_PER_DAY: u64 = 86_400;
const DEFAULT_OUTAGE_AFTER_S: u64 = 300;
const DEFAULT_RECOVERY_AFTER_S: u64 = 120;
const MIN_STALL_AFTER: Duration = Duration::from_secs(60);
const STALL_POLLS: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkerKind {
    Mail,
    Sms,
    Push,
}

#[derive(Debug)]
pub struct ObserverSettings {
    pub redis_url: Secret,
    pub source: SourceSettings,
    pub api: ApiSettings,
    pub monitor: MonitorSettings,
    pub delivery_attempts: u32,
    pub available: Availability,
}

#[derive(Debug)]
pub enum SourceSettings {
    Influx(InfluxSettings),
    Device(DeviceSettings),
}

#[derive(Debug)]
pub struct DeviceSettings {
    pub endpoint: Url,
    pub token: Secret,
    pub snapshot_every: Duration,
    pub snapshot_keep: Duration,
}

#[derive(Debug)]
pub struct InfluxSettings {
    pub endpoint: Url,
    pub org: String,
    pub bucket: String,
    pub token: Secret,
}

#[derive(Debug)]
pub struct ApiSettings {
    pub listen: &'static str,
    pub token: Secret,
    pub vapid_public_key: String,
}

#[derive(Debug)]
pub struct MonitorSettings {
    pub poll_interval: Duration,
    pub thresholds: Thresholds,
    pub alarms: AlarmLimits,
}

#[derive(Debug)]
pub struct WorkerSettings {
    pub health_listen: &'static str,
    pub redis_url: Secret,
    pub mail: Option<MailSettings>,
    pub sms: Option<SmsSettings>,
    pub push: Option<PushSettings>,
}

#[derive(Debug)]
pub struct MailSettings {
    pub api_key: Secret,
    pub from: String,
    pub to: String,
    pub concurrency: usize,
}

#[derive(Debug)]
pub struct SmsSettings {
    pub account: String,
    pub auth_token: Secret,
    pub from: String,
    pub to: String,
    pub concurrency: usize,
}

#[derive(Debug)]
pub struct PushSettings {
    pub expo_access_token: Option<Secret>,
    pub vapid: Option<VapidSettings>,
    pub concurrency: usize,
}

#[derive(Debug)]
pub struct VapidSettings {
    pub private_key: Secret,
    pub subject: String,
}

impl ObserverSettings {
    pub fn from_env() -> Result<Self> {
        Self::from_vars(|name| env::var(name).ok())
    }

    pub fn from_vars(lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let mut vars = Vars::new(lookup);
        let workers = vars.workers();
        let vapid_public_key = vars.optional("VAPID_PUBLIC_KEY").unwrap_or_default();
        let available = availability(&workers, !vapid_public_key.is_empty());
        let redis_url = Secret::new(vars.required("REDIS_URL"));
        let api_token = Secret::new(vars.optional("IRON_VOX_TOKEN").unwrap_or_default());
        let device = vars.optional("DEVICE_URL").is_some();
        let source = if device {
            vars.device_source()
        } else {
            vars.influx_source()
        };
        let default_poll = if device {
            DEFAULT_DEVICE_POLL_S
        } else {
            DEFAULT_INFLUX_POLL_S
        };
        let poll_interval = vars.seconds("POLL_INTERVAL_S", default_poll, 1);
        let thresholds = Thresholds {
            outage_after: vars.seconds("OUTAGE_AFTER_S", DEFAULT_OUTAGE_AFTER_S, 1),
            recovery_after: vars.seconds("RECOVERY_AFTER_S", DEFAULT_RECOVERY_AFTER_S, 0),
            stall_after: poll_interval
                .saturating_mul(STALL_POLLS)
                .max(MIN_STALL_AFTER),
        };
        let monitor = MonitorSettings {
            poll_interval,
            thresholds,
            alarms: vars.alarm_limits(thresholds),
        };
        let delivery_attempts = vars.number("DELIVERY_ATTEMPTS", DEFAULT_DELIVERY_ATTEMPTS, 1);
        vars.finish()?;
        Ok(Self {
            redis_url,
            source: source.context("telemetry source")?,
            api: ApiSettings {
                listen: API_LISTEN,
                token: api_token,
                vapid_public_key,
            },
            monitor,
            delivery_attempts,
            available,
        })
    }
}

impl WorkerSettings {
    pub fn from_env() -> Result<Self> {
        Self::from_vars(|name| env::var(name).ok())
    }

    pub fn from_vars(lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let mut vars = Vars::new(lookup);
        let workers = vars.workers();
        let redis_url = Secret::new(vars.required("REDIS_URL"));
        let mail = if workers.contains(&WorkerKind::Mail) {
            Some(MailSettings {
                api_key: Secret::new(vars.required("SENDGRID_API_KEY")),
                from: vars.required("MAIL_FROM"),
                to: vars.required("MAIL_TO"),
                concurrency: vars.concurrency("MAIL_CONCURRENCY"),
            })
        } else {
            None
        };
        let sms = if workers.contains(&WorkerKind::Sms) {
            Some(SmsSettings {
                account: vars.required("TWILIO_ACCOUNT_SID"),
                auth_token: Secret::new(vars.required("TWILIO_AUTH_TOKEN")),
                from: vars.required("SMS_FROM"),
                to: vars.required("SMS_TO"),
                concurrency: vars.concurrency("SMS_CONCURRENCY"),
            })
        } else {
            None
        };
        let push = if workers.contains(&WorkerKind::Push) {
            Some(PushSettings {
                expo_access_token: vars.optional("EXPO_ACCESS_TOKEN").map(Secret::new),
                vapid: vars.vapid(),
                concurrency: vars.concurrency("PUSH_CONCURRENCY"),
            })
        } else {
            None
        };
        vars.finish()?;
        Ok(Self {
            health_listen: WORKER_HEALTH_LISTEN,
            redis_url,
            mail,
            sms,
            push,
        })
    }
}

fn availability(workers: &BTreeSet<WorkerKind>, browser_key: bool) -> Availability {
    let push = workers.contains(&WorkerKind::Push);
    Availability {
        email: workers.contains(&WorkerKind::Mail),
        sms: workers.contains(&WorkerKind::Sms),
        mobile_push: push,
        web_push: push && browser_key,
    }
}

struct Vars<F> {
    lookup: F,
    problems: Vec<String>,
}

impl<F: Fn(&str) -> Option<String>> Vars<F> {
    fn new(lookup: F) -> Self {
        Self {
            lookup,
            problems: Vec::new(),
        }
    }

    fn optional(&self, name: &str) -> Option<String> {
        (self.lookup)(name).filter(|value| !value.trim().is_empty())
    }

    fn required(&mut self, name: &str) -> String {
        self.optional(name).unwrap_or_else(|| {
            self.problems.push(format!("missing {name}"));
            String::new()
        })
    }

    fn number<T: Copy + PartialOrd + FromStr + Display>(
        &mut self,
        name: &str,
        default: T,
        min: T,
    ) -> T {
        let Some(raw) = self.optional(name) else {
            return default;
        };
        match raw.trim().parse::<T>() {
            Ok(value) if value >= min => value,
            _ => {
                self.problems
                    .push(format!("{name} must be a number of at least {min}"));
                default
            }
        }
    }

    fn seconds(&mut self, name: &str, default: u64, min: u64) -> Duration {
        Duration::from_secs(self.number(name, default, min))
    }

    fn debug_reminder(&mut self) -> Option<Duration> {
        let hours = self.number("DEBUG_REMIND_AFTER_H", DEFAULT_DEBUG_REMIND_AFTER_H, 0);
        (hours > 0).then(|| Duration::from_secs(hours.saturating_mul(SECONDS_PER_HOUR)))
    }

    fn concurrency(&mut self, name: &str) -> usize {
        self.number(name, DEFAULT_CONCURRENCY, 1)
    }

    fn workers(&mut self) -> BTreeSet<WorkerKind> {
        let mut workers = BTreeSet::new();
        for name in self.optional("WORKERS").unwrap_or_default().split(',') {
            match name.trim() {
                "" => {}
                "mail" => {
                    workers.insert(WorkerKind::Mail);
                }
                "sms" => {
                    workers.insert(WorkerKind::Sms);
                }
                "push" => {
                    workers.insert(WorkerKind::Push);
                }
                other => self
                    .problems
                    .push(format!("unknown worker {other} in WORKERS")),
            }
        }
        workers
    }

    fn influx_source(&mut self) -> Option<SourceSettings> {
        let endpoint = self.endpoint("INFLUX_URL", "/api/v2/query");
        let org = self.required("INFLUX_ORG");
        let bucket = self.required("INFLUX_BUCKET");
        let token = Secret::new(self.optional("INFLUX_READ_TOKEN").unwrap_or_default());
        Some(SourceSettings::Influx(InfluxSettings {
            endpoint: endpoint?,
            org,
            bucket,
            token,
        }))
    }

    fn device_source(&mut self) -> Option<SourceSettings> {
        let endpoint = self.endpoint("DEVICE_URL", "/api/telemetry");
        let token = Secret::new(self.required("DEVICE_READ_TOKEN"));
        let snapshot_every = self.seconds("SNAPSHOT_EVERY_S", DEFAULT_SNAPSHOT_EVERY_S, 1);
        let keep_days = self.number("SNAPSHOT_KEEP_DAYS", DEFAULT_SNAPSHOT_KEEP_DAYS, 1);
        Some(SourceSettings::Device(DeviceSettings {
            endpoint: endpoint?,
            token,
            snapshot_every,
            snapshot_keep: Duration::from_secs(u64::from(keep_days) * SECONDS_PER_DAY),
        }))
    }

    fn alarm_limits(&mut self, thresholds: Thresholds) -> AlarmLimits {
        let min_c = self.number("TEMP_MIN_C", DEFAULT_TEMP_MIN_C, 0.0);
        let max_c = self.number("TEMP_MAX_C", DEFAULT_TEMP_MAX_C, 0.0);
        if max_c - min_c < MIN_TEMP_SPAN_C {
            self.problems.push(format!(
                "TEMP_MAX_C must be at least {MIN_TEMP_SPAN_C} above TEMP_MIN_C"
            ));
        }
        AlarmLimits {
            min_c,
            max_c,
            alert_after: self.seconds("ALERT_AFTER_S", DEFAULT_ALERT_AFTER_S, 0),
            recovery_after: thresholds.recovery_after,
            stall_after: thresholds.stall_after,
            remind_every: self.debug_reminder(),
        }
    }

    fn endpoint(&mut self, name: &str, path: &str) -> Option<Url> {
        let value = self.required(name);
        if value.is_empty() {
            return None;
        }
        match Url::parse(&value).and_then(|url| url.join(path)) {
            Ok(url) => Some(url),
            Err(error) => {
                self.problems.push(format!("invalid {name}: {error}"));
                None
            }
        }
    }

    fn vapid(&mut self) -> Option<VapidSettings> {
        let public = self.optional("VAPID_PUBLIC_KEY");
        let key = self.optional("VAPID_PRIVATE_KEY");
        let malformed = key.as_deref().is_some_and(|key| {
            !URL_SAFE_NO_PAD
                .decode(key)
                .is_ok_and(|bytes| bytes.len() == VAPID_KEY_BYTES)
        });
        if malformed {
            self.problems.push(format!(
                "VAPID_PRIVATE_KEY must be {VAPID_KEY_BYTES} bytes in unpadded base64url"
            ));
        }
        match (public, key, self.optional("VAPID_SUBJECT")) {
            (Some(_), Some(key), Some(subject)) => Some(VapidSettings {
                private_key: Secret::new(key),
                subject,
            }),
            (None, None, None) => None,
            _ => {
                self.problems.push(
                    "VAPID_PUBLIC_KEY, VAPID_PRIVATE_KEY and VAPID_SUBJECT must be set together"
                        .into(),
                );
                None
            }
        }
    }

    fn finish(self) -> Result<()> {
        anyhow::ensure!(
            self.problems.is_empty(),
            "invalid configuration: {}",
            self.problems.join(", ")
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests;
