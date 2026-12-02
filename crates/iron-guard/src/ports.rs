use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;

use crate::domain::Retention;

pub struct Snapshot {
    pub id: String,
    pub taken: SystemTime,
}

pub trait Workspace {
    async fn free_mb(&self) -> Result<u64>;
    async fn open(&self, name: &str) -> Result<PathBuf>;
    async fn close(&self) -> Result<()>;
    async fn find(&self, within: &Path, name: &str) -> Result<PathBuf>;
}

pub trait Dumps {
    async fn postgres(&self, into: &Path) -> Result<()>;
    async fn influx(&self, into: &Path) -> Result<()>;
}

pub trait Repository {
    async fn init(&self) -> Result<()>;
    async fn store(&self, directory: &Path) -> Result<()>;
    async fn snapshots(&self) -> Result<Vec<Snapshot>>;
    async fn prune(&self, keep: Retention) -> Result<()>;
    async fn fetch(&self, id: &str, into: &Path) -> Result<()>;
}

pub trait Databases {
    async fn influx_has_old_data(&self) -> Result<bool>;
    async fn restore_postgres(&self, dump: &Path) -> Result<()>;
    async fn restore_influx(&self, backup: &Path) -> Result<()>;
}
