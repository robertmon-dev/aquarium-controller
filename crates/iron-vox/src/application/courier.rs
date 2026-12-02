use std::collections::VecDeque;
use std::time::SystemTime;

use anyhow::Context;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::domain::Alert;
use crate::ports::Notifications;

#[derive(Clone, Copy)]
pub(super) struct Raised {
    pub(super) alert: Alert,
    pub(super) at: SystemTime,
}

impl From<Alert> for Raised {
    fn from(alert: Alert) -> Self {
        Self {
            alert,
            at: SystemTime::now(),
        }
    }
}

pub struct Courier {
    inbox: UnboundedReceiver<Raised>,
    waiting: VecDeque<Raised>,
}

impl Courier {
    pub(super) fn new(inbox: UnboundedReceiver<Raised>) -> Self {
        Self {
            inbox,
            waiting: VecDeque::new(),
        }
    }

    pub async fn arrival(&mut self) -> bool {
        if self.waiting.is_empty() {
            self.waiting.extend(self.inbox.recv().await);
        }
        !self.waiting.is_empty()
    }

    pub async fn flush(&mut self, notifications: &impl Notifications) -> anyhow::Result<()> {
        while let Ok(next) = self.inbox.try_recv() {
            self.waiting.push_back(next);
        }
        while let Some(&next) = self.waiting.front() {
            notifications
                .publish(next.alert, next.at)
                .await
                .context("publishing notification")?;
            self.waiting.pop_front();
        }
        Ok(())
    }
}
