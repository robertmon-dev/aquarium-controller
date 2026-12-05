use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{anyhow, Context, Result};
use tokio::fs;
use tokio::process::Command;

use super::process::Runner;
use crate::ports::Workspace;

const LOCK_FILE: &str = "lock";

pub struct Scratch {
    pub root: PathBuf,
    runner: Runner,
    held: Mutex<Option<(File, PathBuf)>>,
}

impl Scratch {
    pub fn new(root: PathBuf, runner: Runner) -> Self {
        Self {
            root,
            runner,
            held: Mutex::default(),
        }
    }

    fn lock(&self) -> Result<File> {
        let file = File::create(self.root.join(LOCK_FILE)).context("creating the lock file")?;
        file.try_lock()
            .map_err(|_| anyhow!("another iron-guard operation is running"))?;
        Ok(file)
    }
}

async fn clear(directory: &Path) -> Result<()> {
    match fs::remove_dir_all(directory).await {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).with_context(|| format!("removing {}", directory.display()))
        }
        _ => Ok(()),
    }
}

impl Workspace for Scratch {
    async fn free_mb(&self) -> Result<u64> {
        fs::create_dir_all(&self.root).await?;
        let mut command = Command::new("df");
        command.arg("-Pk").arg(&self.root);
        let report = self.runner.run("df", &mut command).await?;
        parse_free_mb(&String::from_utf8_lossy(&report))
    }

    async fn open(&self, name: &str) -> Result<PathBuf> {
        fs::create_dir_all(&self.root).await?;
        let lock = self.lock()?;
        let directory = self.root.join(name);
        clear(&directory).await?;
        fs::create_dir(&directory).await?;
        *self.held.lock().unwrap_or_else(|e| e.into_inner()) = Some((lock, directory.clone()));
        Ok(directory)
    }

    async fn close(&self) -> Result<()> {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner()).take();
        match held {
            Some((lock, directory)) => {
                let cleared = clear(&directory).await;
                let released = lock.unlock().context("releasing the lock file");
                cleared.and(released)
            }
            None => Ok(()),
        }
    }

    async fn find(&self, within: &Path, name: &str) -> Result<PathBuf> {
        let mut pending = vec![within.to_path_buf()];
        while let Some(directory) = pending.pop() {
            let mut entries = fs::read_dir(&directory).await?;
            while let Some(entry) = entries.next_entry().await? {
                if entry.file_name() == name {
                    return Ok(entry.path());
                }
                if entry.file_type().await?.is_dir() {
                    pending.push(entry.path());
                }
            }
        }
        Err(anyhow!("the snapshot holds no {name}"))
    }
}

fn parse_free_mb(report: &str) -> Result<u64> {
    let kilobytes: u64 = report
        .lines()
        .nth(1)
        .and_then(|line| line.split_whitespace().nth(3))
        .and_then(|column| column.parse().ok())
        .context("unreadable df report")?;
    Ok(kilobytes / 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!("iron-guard-{name}-{}", std::process::id()));
        Scratch::new(
            root,
            Runner {
                secrets: Vec::new(),
            },
        )
    }

    #[test]
    fn reads_the_available_column_of_df() {
        let report = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda2 1000 1 2048000 1% /\n";
        assert_eq!(parse_free_mb(report).unwrap(), 2000);
    }

    #[tokio::test]
    async fn one_operation_at_a_time_and_nothing_left_behind() {
        let first = scratch("lock");
        let second = Scratch::new(
            first.root.clone(),
            Runner {
                secrets: Vec::new(),
            },
        );
        let directory = first.open("current").await.unwrap();
        fs::create_dir(directory.join("inner")).await.unwrap();
        fs::write(directory.join("inner/postgres.dump"), "x")
            .await
            .unwrap();
        assert!(second.open("current").await.is_err());
        assert!(directory.join("inner/postgres.dump").exists());
        assert!(first
            .find(&directory, "postgres.dump")
            .await
            .unwrap()
            .ends_with("inner/postgres.dump"));
        first.close().await.unwrap();
        assert!(!directory.exists());
        second.open("current").await.unwrap();
        second.close().await.unwrap();
        fs::remove_dir_all(&first.root).await.unwrap();
    }

    #[tokio::test]
    async fn closing_releases_the_lock_while_a_child_still_holds_a_copy() {
        let first = scratch("inherited");
        let second = Scratch::new(
            first.root.clone(),
            Runner {
                secrets: Vec::new(),
            },
        );
        first.open("current").await.unwrap();
        let inherited = first
            .held
            .lock()
            .unwrap()
            .as_ref()
            .map(|(lock, _)| lock.try_clone().unwrap())
            .unwrap();
        first.close().await.unwrap();
        second.open("current").await.unwrap();
        second.close().await.unwrap();
        drop(inherited);
        fs::remove_dir_all(&first.root).await.unwrap();
    }
}
