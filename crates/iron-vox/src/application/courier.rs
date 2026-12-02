use anyhow::Context;
use tokio::sync::watch;

use crate::ports::Notifications;

pub struct Courier {
    news: watch::Receiver<()>,
}

impl Courier {
    pub(super) fn new(news: watch::Receiver<()>) -> Self {
        Self { news }
    }

    pub async fn arrival(&mut self) -> bool {
        self.news.changed().await.is_ok()
    }

    pub async fn flush(&mut self, notifications: &impl Notifications) -> anyhow::Result<()> {
        while let Some(next) = notifications
            .waiting()
            .await
            .context("reading unsent notifications")?
        {
            notifications
                .publish(next)
                .await
                .context("publishing notification")?;
        }
        Ok(())
    }
}
