use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{ensure, Result};

use super::*;
use crate::domain::{Retention, Schedule, Stage};
use crate::ports::{Databases, Dumps, Repository, Snapshot, Workspace};

#[derive(Default)]
struct World {
    log: Mutex<Vec<String>>,
    broken: Mutex<Option<&'static str>>,
    free_mb: Mutex<u64>,
    snapshots: Mutex<Vec<SystemTime>>,
    old_data: Mutex<bool>,
}

impl World {
    fn healthy() -> Self {
        let world = Self::default();
        *world.free_mb.lock().unwrap() = 10_000;
        world
    }

    fn step(&self, name: &str) -> Result<()> {
        self.log.lock().unwrap().push(name.to_owned());
        ensure!(*self.broken.lock().unwrap() != Some(name), "{name} broke");
        Ok(())
    }

    fn done(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
}

impl Workspace for World {
    async fn free_mb(&self) -> Result<u64> {
        Ok(*self.free_mb.lock().unwrap())
    }
    async fn open(&self, name: &str) -> Result<PathBuf> {
        self.step("open")?;
        Ok(PathBuf::from(name))
    }
    async fn close(&self) -> Result<()> {
        self.step("close")
    }
    async fn find(&self, within: &Path, name: &str) -> Result<PathBuf> {
        Ok(within.join(name))
    }
}

impl Dumps for World {
    async fn postgres(&self, _into: &Path) -> Result<()> {
        self.step("postgres")
    }
    async fn influx(&self, _into: &Path) -> Result<()> {
        self.step("influx")
    }
}

impl Repository for World {
    async fn init(&self) -> Result<()> {
        self.step("init")
    }
    async fn store(&self, _directory: &Path) -> Result<()> {
        self.step("store")?;
        self.snapshots.lock().unwrap().push(now());
        Ok(())
    }
    async fn snapshots(&self) -> Result<Vec<Snapshot>> {
        ensure!(*self.broken.lock().unwrap() != Some("list"), "list broke");
        let taken = self.snapshots.lock().unwrap();
        Ok(taken
            .iter()
            .map(|&taken| Snapshot {
                id: "a".into(),
                taken,
            })
            .collect())
    }
    async fn prune(&self, _keep: Retention) -> Result<()> {
        self.step("prune")
    }
    async fn fetch(&self, _id: &str, _into: &Path) -> Result<()> {
        self.step("fetch")
    }
}

impl Databases for World {
    async fn influx_has_old_data(&self) -> Result<bool> {
        Ok(*self.old_data.lock().unwrap())
    }
    async fn restore_postgres(&self, _dump: &Path) -> Result<()> {
        self.step("restore postgres")
    }
    async fn restore_influx(&self, _backup: &Path) -> Result<()> {
        self.step("restore influx")
    }
}

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

const PLAN: Plan = Plan {
    keep: Retention {
        daily: 7,
        weekly: 4,
    },
    min_free_mb: 500,
};

fn keeper() -> Keeper {
    Keeper::new(
        Schedule {
            every: Duration::from_secs(86_400),
            retry: Duration::from_secs(3600),
        },
        PLAN,
    )
}

#[tokio::test]
async fn a_backup_dumps_stores_prunes_and_cleans_up() {
    let world = World::healthy();
    back_up(&world, PLAN).await.unwrap();
    assert_eq!(
        world.done(),
        ["open", "postgres", "influx", "store", "prune", "close"]
    );
}

#[tokio::test]
async fn a_failed_step_is_named_and_the_working_files_are_still_removed() {
    for (broken, stage, reached) in [
        (
            "postgres",
            Stage::PostgresDump,
            vec!["open", "postgres", "close"],
        ),
        (
            "influx",
            Stage::InfluxDump,
            vec!["open", "postgres", "influx", "close"],
        ),
        (
            "store",
            Stage::Repository,
            vec!["open", "postgres", "influx", "store", "close"],
        ),
        (
            "prune",
            Stage::Retention,
            vec!["open", "postgres", "influx", "store", "prune", "close"],
        ),
    ] {
        let world = World::healthy();
        *world.broken.lock().unwrap() = Some(broken);
        let failure = back_up(&world, PLAN).await.unwrap_err();
        assert_eq!(failure.stage, stage);
        assert_eq!(world.done(), reached);
    }
}

#[tokio::test]
async fn too_little_space_stops_before_anything_is_written() {
    let world = World::healthy();
    *world.free_mb.lock().unwrap() = 499;
    assert_eq!(back_up(&world, PLAN).await.unwrap_err().stage, Stage::Space);
    assert!(world.done().is_empty());
}

#[tokio::test]
async fn the_keeper_backs_up_when_due_and_then_waits() {
    let world = World::healthy();
    let mut keeper = keeper();
    assert_eq!(keeper.tick(&world, now()).await, REFRESH);
    assert!(world.done().contains(&"store".to_owned()));
    assert_eq!(keeper.status().snapshots, 1);
    assert_eq!(keeper.status().last_failure, None);
    keeper.tick(&world, now() + Duration::from_secs(600)).await;
    assert!(world.done().is_empty(), "not due again for a day");
}

#[tokio::test]
async fn the_keeper_never_creates_a_repository_it_cannot_list() {
    let world = World::healthy();
    *world.broken.lock().unwrap() = Some("list");
    let mut keeper = keeper();
    keeper.tick(&world, now()).await;
    assert!(world.done().is_empty());
    assert_eq!(keeper.status().last_failure, Some("repository"));
}

#[tokio::test]
async fn a_restore_brings_back_both_databases() {
    let world = World::healthy();
    restore(&world, "latest").await.unwrap();
    assert_eq!(
        world.done(),
        [
            "open",
            "fetch",
            "restore postgres",
            "restore influx",
            "close"
        ]
    );
}

#[tokio::test]
async fn a_restore_refuses_an_influx_that_already_holds_history() {
    let world = World::healthy();
    *world.old_data.lock().unwrap() = true;
    assert!(restore(&world, "latest").await.is_err());
    assert!(world.done().is_empty());
}
