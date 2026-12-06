use std::sync::mpsc::sync_channel;

use super::*;

#[test]
fn a_beat_sends_the_loop_name() {
    let (sender, beats) = sync_channel(4);
    let heartbeat = Heartbeat::new(LoopName::Lighting, sender);
    heartbeat.beat();
    heartbeat.clone().beat();
    assert_eq!(
        beats.try_iter().collect::<Vec<_>>(),
        [LoopName::Lighting; 2]
    );
}

#[test]
fn a_full_queue_drops_the_beat_instead_of_blocking() {
    let (sender, beats) = sync_channel(1);
    let heartbeat = Heartbeat::new(LoopName::Flood, sender);
    heartbeat.beat();
    heartbeat.beat();
    assert_eq!(beats.try_iter().count(), 1);
}

#[test]
fn a_beat_without_a_listener_is_ignored() {
    let (sender, beats) = sync_channel(1);
    drop(beats);
    Heartbeat::new(LoopName::Pumps, sender).beat();
}

#[test]
fn the_probe_counts_every_beat() {
    let (heartbeat, probe) = BeatProbe::heartbeat(LoopName::Co2);
    heartbeat.beat();
    assert_eq!(probe.count(), 1);
    heartbeat.beat();
    heartbeat.beat();
    assert_eq!(probe.count(), 3);
}
