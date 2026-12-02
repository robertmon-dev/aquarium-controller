use std::time::Duration;

use crate::application::Observer;
use crate::ports::{Notifications, TelemetrySource};

pub async fn run(source: impl TelemetrySource, notifications: impl Notifications) -> ! {
    let mut observer = Observer::default();
    loop {
        if let Err(error) = observer.poll(&source, &notifications).await {
            eprintln!("Iron Vox: {error:#}");
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}
