use std::time::{Duration, SystemTime};

use super::*;

struct Sample {
    uptime_s: u64,
    leak: bool,
    tank_c: f32,
}

impl TelemetrySource for Sample {
    async fn observe(&self) -> Result<Reading> {
        Ok(Reading {
            telemetry: Telemetry::Fresh {
                uptime_s: self.uptime_s,
            },
            vitals: Some(Vitals {
                flood: Flood {
                    under_reservoir: self.leak,
                    ..Flood::default()
                },
                tank_c: Some(self.tank_c),
                sump_c: None,
                ph_latched: false,
                faults: Vec::new(),
                debug: false,
            }),
            boot: None,
        })
    }
}

async fn every_ten_seconds(
    observer: &mut Station,
    sink: &Sink,
    seconds: std::ops::RangeInclusive<u64>,
    source: impl Fn(u64) -> Option<Sample>,
) {
    for at in seconds.step_by(10) {
        match source(at) {
            Some(sample) => observer.poll(&sample, sink).await.unwrap(),
            None => assert!(observer.poll(&Source(None), sink).await.is_err()),
        }
        tokio::time::advance(Duration::from_secs(10)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_controller_repeating_one_sample_is_reported_missing() {
    let mut observer = observer();
    let sink = Sink::default();
    every_ten_seconds(&mut observer, &sink, 0..=400, |_| {
        Some(Sample {
            uptime_s: 100,
            leak: false,
            tank_c: 26.0,
        })
    })
    .await;
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::TelemetryMissing]);
}

#[tokio::test(start_paused = true)]
async fn a_repeated_sample_cannot_clear_a_leak() {
    let mut observer = observer_recovering_after(Duration::from_secs(120));
    let sink = Sink::default();
    every_ten_seconds(&mut observer, &sink, 0..=200, |at| {
        Some(Sample {
            uptime_s: if at == 0 { 100 } else { 110 },
            leak: at == 0,
            tank_c: 26.0,
        })
    })
    .await;
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::LeakDetected]);
}

#[tokio::test(start_paused = true)]
async fn an_occasional_failed_poll_does_not_silence_a_hot_tank() {
    let mut observer = observer();
    let sink = Sink::default();
    every_ten_seconds(&mut observer, &sink, 0..=600, |at| {
        (at % 60 != 50).then_some(Sample {
            uptime_s: at,
            leak: false,
            tank_c: 33.0,
        })
    })
    .await;
    assert_eq!(*sink.delivered.lock().unwrap(), [Notice::TemperatureHigh]);
}

#[tokio::test]
async fn history_receives_new_alerts_while_publishing_keeps_failing() {
    let mut observer = observer();
    let sink = Sink::default();
    sink.fail_next.store(true, Ordering::Relaxed);
    assert!(observer
        .poll(&Source(Some(Telemetry::Missing)), &sink)
        .await
        .is_err());
    sink.fail_next.store(true, Ordering::Relaxed);
    assert!(observer.poll(&Wet, &sink).await.is_err());
    assert!(sink
        .recorded
        .lock()
        .unwrap()
        .contains(&Notice::LeakDetected));
    observer.poll(&Wet, &sink).await.unwrap();
    assert_eq!(
        *sink.recorded.lock().unwrap(),
        *sink.delivered.lock().unwrap()
    );
}

#[tokio::test]
async fn history_keeps_the_time_an_alert_was_raised() {
    let mut observer = observer();
    let sink = Sink::default();
    let missing = Source(Some(Telemetry::Missing));
    sink.fail_next_record.store(true, Ordering::Relaxed);
    assert!(observer.poll(&missing, &sink).await.is_err());
    let failed_at = SystemTime::now();
    std::thread::sleep(Duration::from_millis(20));
    observer.poll(&missing, &sink).await.unwrap();
    assert!(sink.raised.lock().unwrap()[0] <= failed_at);
}
