use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{ensure, Context, Result};
use serde::Serialize;

use crate::domain::{History, Retention, Schedule, Stage};
use crate::ports::{Databases, Dumps, Repository, Workspace};

pub const REFRESH: Duration = Duration::from_secs(300);
pub const POSTGRES_DUMP: &str = "postgres.dump";
pub const INFLUX_DUMP: &str = "influx";
const BACKUP_DIRECTORY: &str = "current";
const RESTORE_DIRECTORY: &str = "restore";

#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub keep: Retention,
    pub min_free_mb: u64,
}

#[derive(Debug)]
pub struct Failure {
    pub stage: Stage,
    pub error: anyhow::Error,
}

trait At<T> {
    fn at(self, stage: Stage) -> Result<T, Failure>;
}

impl<T> At<T> for Result<T> {
    fn at(self, stage: Stage) -> Result<T, Failure> {
        self.map_err(|error| Failure { stage, error })
    }
}

pub async fn back_up(
    tools: &(impl Workspace + Dumps + Repository),
    plan: Plan,
) -> Result<(), Failure> {
    let free = tools.free_mb().await.at(Stage::Space)?;
    if free < plan.min_free_mb {
        let error = anyhow::anyhow!("{free} MB free, {} MB needed", plan.min_free_mb);
        return Err(error).at(Stage::Space);
    }
    let directory = tools.open(BACKUP_DIRECTORY).await.at(Stage::Space)?;
    let done = async {
        tools
            .postgres(&directory.join(POSTGRES_DUMP))
            .await
            .at(Stage::PostgresDump)?;
        tools
            .influx(&directory.join(INFLUX_DUMP))
            .await
            .at(Stage::InfluxDump)?;
        tools.store(&directory).await.at(Stage::Repository)?;
        tools.prune(plan.keep).await.at(Stage::Retention)
    }
    .await;
    if let Err(error) = tools.close().await {
        eprintln!("Iron Guard working files not removed: {error:#}");
    }
    done
}

pub async fn restore(
    tools: &(impl Workspace + Repository + Databases),
    snapshot: &str,
) -> Result<()> {
    let occupied = tools.influx_has_old_data().await?;
    ensure!(
        !occupied,
        "InfluxDB already holds history; restore only onto a fresh volume"
    );
    let directory = tools.open(RESTORE_DIRECTORY).await?;
    let done = async {
        tools.fetch(snapshot, &directory).await?;
        let dump = tools.find(&directory, POSTGRES_DUMP).await?;
        let influx = tools.find(&directory, INFLUX_DUMP).await?;
        tools
            .restore_postgres(&dump)
            .await
            .context("restoring PostgreSQL")?;
        tools
            .restore_influx(&influx)
            .await
            .context("restoring InfluxDB")
    }
    .await;
    if let Err(error) = tools.close().await {
        eprintln!("Iron Guard working files not removed: {error:#}");
    }
    done
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub configured: bool,
    pub last_success_epoch_s: Option<u64>,
    pub last_attempt_epoch_s: Option<u64>,
    pub last_failure: Option<&'static str>,
    pub snapshots: usize,
}

pub struct Keeper {
    schedule: Schedule,
    plan: Plan,
    history: History,
    snapshots: usize,
}

impl Keeper {
    pub fn new(schedule: Schedule, plan: Plan) -> Self {
        Self {
            schedule,
            plan,
            history: History::default(),
            snapshots: 0,
        }
    }

    pub fn status(&self) -> Status {
        let epoch = |at: SystemTime| at.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs());
        Status {
            configured: true,
            last_success_epoch_s: self.history.last_success.and_then(epoch),
            last_attempt_epoch_s: self.history.last_attempt.and_then(epoch),
            last_failure: self.history.failure().map(Stage::as_str),
            snapshots: self.snapshots,
        }
    }

    pub async fn tick(
        &mut self,
        tools: &(impl Workspace + Dumps + Repository),
        now: SystemTime,
    ) -> Duration {
        if !self.list(tools).await {
            return REFRESH;
        }
        if self.schedule.wait(&self.history, now).is_zero() {
            match back_up(tools, self.plan).await {
                Ok(()) => {
                    self.history = self.history.succeeded(now);
                    println!("Iron Guard backup stored");
                }
                Err(failure) => {
                    self.history = self.history.failed(failure.stage, now);
                    eprintln!(
                        "Iron Guard backup failed at {}: {:#}",
                        failure.stage.as_str(),
                        failure.error
                    );
                }
            }
            self.count(tools).await;
        }
        self.schedule
            .wait(&self.history, now)
            .clamp(Duration::from_secs(1), REFRESH)
    }

    async fn list(&mut self, tools: &impl Repository) -> bool {
        match tools.snapshots().await {
            Ok(snapshots) => {
                self.snapshots = snapshots.len();
                let newest = snapshots.iter().map(|snapshot| snapshot.taken).max();
                self.history = self.history.listed(newest);
                true
            }
            Err(error) => {
                eprintln!("Iron Guard repository unreadable: {error:#}");
                self.history = self.history.unreadable();
                false
            }
        }
    }

    async fn count(&mut self, tools: &impl Repository) {
        if let Ok(snapshots) = tools.snapshots().await {
            self.snapshots = snapshots.len();
        }
    }
}

#[cfg(test)]
mod tests;
