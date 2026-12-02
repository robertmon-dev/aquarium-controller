use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tokio::process::Command;

use super::process::Runner;
use crate::domain::Retention;
use crate::ports::{Repository, Snapshot};
use crate::secret::Secret;

const TAG: &str = "iron-guard";
const OURS: [&str; 4] = ["--tag", TAG, "--host", TAG];

pub struct Restic {
    pub runner: Runner,
    pub repository: String,
    pub password: Secret,
    pub cache: PathBuf,
}

#[derive(Deserialize)]
struct ListedDto {
    short_id: String,
    time: String,
}

impl Restic {
    fn command(&self) -> Command {
        let mut command = Command::new("restic");
        command
            .env("RESTIC_REPOSITORY", &self.repository)
            .env("RESTIC_PASSWORD", self.password.expose())
            .env("RESTIC_CACHE_DIR", &self.cache);
        command
    }
}

impl Repository for Restic {
    async fn init(&self) -> Result<()> {
        self.runner
            .run("restic init", self.command().arg("init"))
            .await
            .map(drop)
    }

    async fn store(&self, directory: &Path) -> Result<()> {
        let mut command = self.command();
        command
            .current_dir(directory)
            .arg("backup")
            .args(OURS)
            .arg(".");
        self.runner
            .run("restic backup", &mut command)
            .await
            .map(drop)
    }

    async fn snapshots(&self) -> Result<Vec<Snapshot>> {
        let mut command = self.command();
        command.args(["snapshots", "--json"]).args(OURS);
        let listing = self.runner.run("restic snapshots", &mut command).await?;
        parse_snapshots(&listing)
    }

    async fn prune(&self, keep: Retention) -> Result<()> {
        let mut command = self.command();
        command.args(forget_arguments(keep));
        self.runner
            .run("restic forget", &mut command)
            .await
            .map(drop)
    }

    async fn fetch(&self, id: &str, into: &Path) -> Result<()> {
        let mut command = self.command();
        command
            .args(["restore", id, "--target"])
            .arg(into)
            .args(OURS);
        self.runner
            .run("restic restore", &mut command)
            .await
            .map(drop)
    }
}

fn forget_arguments(keep: Retention) -> Vec<String> {
    let mut arguments: Vec<String> = ["forget", "--prune", "--group-by", "host"]
        .into_iter()
        .chain(OURS)
        .map(str::to_owned)
        .collect();
    for (flag, count) in [("--keep-daily", keep.daily), ("--keep-weekly", keep.weekly)] {
        if count > 0 {
            arguments.extend([flag.to_owned(), count.to_string()]);
        }
    }
    arguments
}

fn parse_snapshots(listing: &[u8]) -> Result<Vec<Snapshot>> {
    let listed: Option<Vec<ListedDto>> =
        serde_json::from_slice(listing).context("unreadable snapshot list")?;
    listed
        .unwrap_or_default()
        .into_iter()
        .map(|snapshot| {
            let taken = OffsetDateTime::parse(&snapshot.time, &Rfc3339)
                .with_context(|| format!("unreadable snapshot time {}", snapshot.time))?;
            Ok(Snapshot {
                id: snapshot.short_id,
                taken: taken.into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
