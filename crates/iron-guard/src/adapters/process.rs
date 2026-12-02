use anyhow::{bail, Context, Result};
use tokio::process::Command;

use crate::secret::Secret;

const REPORTED_BYTES: usize = 2000;

#[derive(Clone)]
pub struct Runner {
    pub secrets: Vec<Secret>,
}

impl Runner {
    pub async fn run(&self, name: &str, command: &mut Command) -> Result<Vec<u8>> {
        let output = command
            .kill_on_drop(true)
            .output()
            .await
            .with_context(|| format!("starting {name}"))?;
        if !output.status.success() {
            let report = self.redact(&String::from_utf8_lossy(&output.stderr));
            bail!("{name} failed ({}): {}", output.status, tail(&report));
        }
        Ok(output.stdout)
    }

    fn redact(&self, text: &str) -> String {
        self.secrets
            .iter()
            .map(Secret::expose)
            .filter(|secret| !secret.is_empty())
            .fold(text.to_owned(), |text, secret| text.replace(secret, "***"))
    }
}

fn tail(text: &str) -> &str {
    let mut start = text.len().saturating_sub(REPORTED_BYTES);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failure_is_reported_without_its_secrets() {
        let runner = Runner {
            secrets: vec![Secret::new("hunter2")],
        };
        let error = runner
            .run(
                "sh",
                Command::new("sh").args(["-c", "echo token hunter2 >&2; exit 3"]),
            )
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("token ***"), "{error}");
        assert!(!error.contains("hunter2"), "{error}");
    }
}
