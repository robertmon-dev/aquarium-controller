use std::env;
use std::fmt::Display;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use anyhow::Result;

use crate::domain::Retention;
use crate::secret::Secret;

const DEFAULT_REPOSITORY: &str = "/backups";
const DEFAULT_WORK_DIR: &str = "/work";
const DEFAULT_EVERY_H: u64 = 24;
const DEFAULT_KEEP_DAILY: u32 = 7;
const DEFAULT_KEEP_WEEKLY: u32 = 4;
const DEFAULT_MIN_FREE_MB: u64 = 500;

#[derive(Debug)]
pub enum Settings {
    Unconfigured,
    Configured(Box<Config>),
}

#[derive(Debug)]
pub struct Config {
    pub repository: String,
    pub password: Secret,
    pub work_dir: PathBuf,
    pub every: Duration,
    pub keep: Retention,
    pub min_free_mb: u64,
    pub influx: InfluxSettings,
    pub database: String,
}

#[derive(Debug)]
pub struct InfluxSettings {
    pub url: String,
    pub token: Secret,
    pub org: String,
    pub bucket: String,
}

impl Settings {
    pub fn from_env() -> Result<Self> {
        Self::from_vars(|name| env::var(name).ok())
    }

    pub fn from_vars(lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let mut vars = Vars {
            lookup,
            problems: Vec::new(),
        };
        let Some(password) = vars.optional("RESTIC_PASSWORD") else {
            return Ok(Self::Unconfigured);
        };
        let influx = InfluxSettings {
            url: vars.required("INFLUX_URL"),
            token: Secret::new(vars.required("INFLUX_ADMIN_TOKEN")),
            org: vars.required("INFLUX_ORG"),
            bucket: vars.required("INFLUX_BUCKET"),
        };
        vars.required("PGHOST");
        vars.required("PGUSER");
        let database = vars.required("PGDATABASE");
        let hours: u64 = vars.number("BACKUP_EVERY_H", DEFAULT_EVERY_H, 1);
        let config = Config {
            repository: vars
                .optional("RESTIC_REPOSITORY")
                .unwrap_or_else(|| DEFAULT_REPOSITORY.to_owned()),
            password: Secret::new(password),
            work_dir: vars
                .optional("WORK_DIR")
                .unwrap_or_else(|| DEFAULT_WORK_DIR.to_owned())
                .into(),
            every: Duration::from_secs(hours.saturating_mul(3600)),
            keep: Retention {
                daily: vars.number("BACKUP_KEEP_DAILY", DEFAULT_KEEP_DAILY, 1),
                weekly: vars.number("BACKUP_KEEP_WEEKLY", DEFAULT_KEEP_WEEKLY, 0),
            },
            min_free_mb: vars.number("WORK_MIN_FREE_MB", DEFAULT_MIN_FREE_MB, 0),
            influx,
            database,
        };
        anyhow::ensure!(vars.problems.is_empty(), "{}", vars.problems.join("; "));
        Ok(Self::Configured(Box::new(config)))
    }
}

struct Vars<F> {
    lookup: F,
    problems: Vec<String>,
}

impl<F: Fn(&str) -> Option<String>> Vars<F> {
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
        let Some(value) = self.optional(name) else {
            return default;
        };
        match value.trim().parse() {
            Ok(value) if value >= min => value,
            _ => {
                self.problems
                    .push(format!("{name} must be a number of at least {min}"));
                default
            }
        }
    }
}

#[cfg(test)]
mod tests;
