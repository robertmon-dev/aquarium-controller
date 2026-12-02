use std::time::Duration;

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
                leak: self.leak,
                tank_c: Some(self.tank_c),
                sump_c: None,
                ph_latched: false,
            }),
        })
    }
}

async fn every_ten_seconds(
    observer: &mut Observer,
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
