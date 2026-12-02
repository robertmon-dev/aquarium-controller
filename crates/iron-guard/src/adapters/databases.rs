use std::path::Path;

use anyhow::Result;
use tokio::process::Command;

use super::process::Runner;
use crate::ports::{Databases, Dumps};
use crate::settings::InfluxSettings;

const SCOPE_VARIABLES: [&str; 5] = [
    "INFLUX_ORG",
    "INFLUX_ORG_ID",
    "INFLUX_BUCKET",
    "INFLUX_BUCKET_ID",
    "INFLUX_BUCKET_NAME",
];

pub struct Stores {
    pub runner: Runner,
    pub influx: InfluxSettings,
    pub database: String,
}

impl Stores {
    fn influx_command(&self) -> Command {
        let mut command = Command::new("influx");
        for inherited in SCOPE_VARIABLES {
            command.env_remove(inherited);
        }
        command
            .env("INFLUX_HOST", &self.influx.url)
            .env("INFLUX_TOKEN", self.influx.token.expose());
        command
    }
}

impl Dumps for Stores {
    async fn postgres(&self, into: &Path) -> Result<()> {
        let mut command = Command::new("pg_dump");
        command
            .args(["--format=custom", "--no-owner", "--file"])
            .arg(into);
        self.runner.run("pg_dump", &mut command).await.map(drop)
    }

    async fn influx(&self, into: &Path) -> Result<()> {
        let mut command = self.influx_command();
        command.arg("backup").arg(into);
        self.runner
            .run("influx backup", &mut command)
            .await
            .map(drop)
    }
}

impl Databases for Stores {
    async fn influx_has_old_data(&self) -> Result<bool> {
        let query = format!(
            "from(bucket: {}) |> range(start: 0, stop: -1h) |> first() |> limit(n: 1)",
            serde_json::to_string(&self.influx.bucket)?
        );
        let mut command = self.influx_command();
        command
            .args(["query", "--raw", "--org", &self.influx.org])
            .arg(query);
        let output = self.runner.run("influx query", &mut command).await?;
        Ok(has_rows(&String::from_utf8_lossy(&output)))
    }

    async fn restore_postgres(&self, dump: &Path) -> Result<()> {
        let mut command = Command::new("pg_restore");
        command
            .args(["--clean", "--if-exists", "--no-owner", "--exit-on-error"])
            .args(["--dbname", &self.database])
            .arg(dump);
        self.runner.run("pg_restore", &mut command).await.map(drop)
    }

    async fn restore_influx(&self, backup: &Path) -> Result<()> {
        let mut command = self.influx_command();
        command.args(["restore", "--full"]).arg(backup);
        self.runner
            .run("influx restore", &mut command)
            .await
            .map(drop)
    }
}

fn has_rows(raw: &str) -> bool {
    raw.lines().any(|line| {
        !line.trim().is_empty() && !line.starts_with('#') && !line.starts_with(",result")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::Secret;

    #[test]
    fn the_influx_cli_does_not_inherit_a_scope_that_would_narrow_the_copy() {
        let stores = Stores {
            runner: Runner {
                secrets: Vec::new(),
            },
            influx: InfluxSettings {
                url: "http://influxdb:8086".into(),
                token: Secret::new("token"),
                org: "home".into(),
                bucket: "aquarium".into(),
            },
            database: "iron_vox".into(),
        };
        let command = stores.influx_command();
        let removed: Vec<_> = command
            .as_std()
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .filter_map(|(name, _)| name.to_str())
            .collect();
        for name in [
            "INFLUX_ORG",
            "INFLUX_ORG_ID",
            "INFLUX_BUCKET",
            "INFLUX_BUCKET_ID",
            "INFLUX_BUCKET_NAME",
        ] {
            assert!(removed.contains(&name), "{name} is inherited");
        }
    }

    #[test]
    fn only_a_data_line_counts_as_old_history() {
        assert!(!has_rows("\r\n"));
        assert!(!has_rows(
            "#datatype,string\r\n,result,table,_value\r\n\r\n"
        ));
        assert!(has_rows(
            "#datatype,string\r\n,result,table,_value\r\n,,0,5\r\n"
        ));
    }
}
