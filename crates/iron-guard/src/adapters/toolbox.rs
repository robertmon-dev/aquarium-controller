use std::path::{Path, PathBuf};

use anyhow::Result;

use super::{databases::Stores, disk::Scratch, process::Runner, restic::Restic};
use crate::application::Plan;
use crate::domain::Retention;
use crate::ports::{Databases, Dumps, Repository, Snapshot, Workspace};
use crate::settings::Config;

pub struct Toolbox {
    scratch: Scratch,
    stores: Stores,
    restic: Restic,
}

impl Toolbox {
    pub fn new(config: Config) -> (Self, Plan, std::time::Duration) {
        let runner = Runner {
            secrets: vec![config.password.clone(), config.influx.token.clone()],
        };
        let plan = Plan {
            keep: config.keep,
            min_free_mb: config.min_free_mb,
        };
        let toolbox = Self {
            restic: Restic {
                runner: runner.clone(),
                repository: config.repository,
                password: config.password,
                cache: config.work_dir.join("cache"),
            },
            scratch: Scratch::new(config.work_dir, runner.clone()),
            stores: Stores {
                runner,
                influx: config.influx,
                database: config.database,
            },
        };
        (toolbox, plan, config.every)
    }
}

impl Workspace for Toolbox {
    async fn free_mb(&self) -> Result<u64> {
        self.scratch.free_mb().await
    }
    async fn open(&self, name: &str) -> Result<PathBuf> {
        self.scratch.open(name).await
    }
    async fn close(&self) -> Result<()> {
        self.scratch.close().await
    }
    async fn find(&self, within: &Path, name: &str) -> Result<PathBuf> {
        self.scratch.find(within, name).await
    }
}

impl Dumps for Toolbox {
    async fn postgres(&self, into: &Path) -> Result<()> {
        self.stores.postgres(into).await
    }
    async fn influx(&self, into: &Path) -> Result<()> {
        Dumps::influx(&self.stores, into).await
    }
}

impl Repository for Toolbox {
    async fn init(&self) -> Result<()> {
        self.restic.init().await
    }
    async fn store(&self, directory: &Path) -> Result<()> {
        self.restic.store(directory).await
    }
    async fn snapshots(&self) -> Result<Vec<Snapshot>> {
        self.restic.snapshots().await
    }
    async fn prune(&self, keep: Retention) -> Result<()> {
        self.restic.prune(keep).await
    }
    async fn fetch(&self, id: &str, into: &Path) -> Result<()> {
        self.restic.fetch(id, into).await
    }
}

impl Databases for Toolbox {
    async fn influx_has_old_data(&self) -> Result<bool> {
        self.stores.influx_has_old_data().await
    }
    async fn restore_postgres(&self, dump: &Path) -> Result<()> {
        self.stores.restore_postgres(dump).await
    }
    async fn restore_influx(&self, backup: &Path) -> Result<()> {
        self.stores.restore_influx(backup).await
    }
}
