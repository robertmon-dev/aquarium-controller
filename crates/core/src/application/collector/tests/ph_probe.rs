use super::*;

#[tokio::test]
async fn publishes_ph_converted_from_the_probe_voltage() {
    let sink = RecordingSink::default();
    let reader = FakeReader {
        tank: Some(25.0),
        sump: Some(25.0),
        trigger_fails: false,
        conversions: 0,
        available: true,
    };

    analog_subject(
        &sink,
        reader,
        FakeAnalog::ph_at(CAL.acid_volts),
        FakeCalibration::standard(),
    )
    .sample()
    .await;

    let expected = ph::convert(CAL.acid_volts, 25.0, &CAL)
        .expect("valid")
        .value();
    assert_close(sink.last().co2.current_ph.expect("a reading"), expected);
}

#[tokio::test]
async fn an_unavailable_probe_reports_no_ph_rather_than_a_stand_in() {
    let sink = RecordingSink::default();

    analog_subject(
        &sink,
        FakeReader::healthy(),
        FakeAnalog::nothing_attached(),
        FakeCalibration::standard(),
    )
    .sample()
    .await;

    assert_eq!(sink.last().co2.current_ph, None);
}

#[tokio::test]
async fn ph_compensation_uses_the_sump_temperature_not_the_tank() {
    let sink = RecordingSink::default();
    let reader = FakeReader {
        tank: Some(60.0),
        sump: Some(25.0),
        trigger_fails: false,
        conversions: 0,
        available: true,
    };

    analog_subject(
        &sink,
        reader,
        FakeAnalog::ph_at(CAL.acid_volts),
        FakeCalibration::standard(),
    )
    .sample()
    .await;

    let from_sump = ph::convert(CAL.acid_volts, 25.0, &CAL)
        .expect("valid")
        .value();
    let from_tank = ph::convert(CAL.acid_volts, 60.0, &CAL)
        .expect("valid")
        .value();

    let reported = sink.last().co2.current_ph.expect("a reading");
    assert_close(reported, from_sump);
    assert!(
        (reported - from_tank).abs() > 0.1,
        "the pH probe sits in the sump, so the tank temperature must not drive compensation"
    );
}

#[tokio::test]
async fn without_a_sump_reading_ph_compensation_falls_back_to_the_target() {
    let sink = RecordingSink::default();
    let reader = FakeReader {
        tank: Some(26.0),
        sump: None,
        trigger_fails: false,
        conversions: 0,
        available: true,
    };

    analog_subject(
        &sink,
        reader,
        FakeAnalog::ph_at(CAL.acid_volts),
        FakeCalibration::standard(),
    )
    .sample()
    .await;

    let expected = ph::convert(CAL.acid_volts, config().target_celsius, &CAL)
        .expect("valid")
        .value();

    assert_close(sink.last().co2.current_ph.expect("a reading"), expected);
}

#[tokio::test]
async fn reports_electrode_wear_against_the_nominal_slope() {
    let sink = RecordingSink::default();

    analog_subject(
        &sink,
        FakeReader::healthy(),
        FakeAnalog::ph_at(CAL.neutral_volts),
        FakeCalibration::standard(),
    )
    .sample()
    .await;

    let health = sink.last().co2.ph_electrode_health.expect("a ratio");
    assert_close(health, 1.0);
}

#[tokio::test]
async fn a_worn_electrode_reports_a_ratio_below_one() {
    let sink = RecordingSink::default();
    let worn = PhCalibration {
        neutral_volts: 1.500,
        acid_volts: 1.650,
        calibrated_at_celsius: 25.0,
    };

    analog_subject(
        &sink,
        FakeReader::healthy(),
        FakeAnalog::ph_at(1.5),
        FakeCalibration::standard().with(|cal| cal.ph = worn),
    )
    .sample()
    .await;

    let health = sink.last().co2.ph_electrode_health.expect("a ratio");
    assert!(
        health > 0.8 && health < 0.9,
        "150 mV over three pH units is about 85% of nominal, got {health}"
    );
}

#[tokio::test]
async fn republish_keeps_the_last_ph_reading() {
    let sink = RecordingSink::default();
    let mut subject = analog_subject(
        &sink,
        FakeReader::healthy(),
        FakeAnalog::ph_at(CAL.acid_volts),
        FakeCalibration::standard(),
    );

    subject.sample().await;
    subject.republish();

    assert!(sink.last().co2.current_ph.is_some());
}

#[tokio::test]
async fn ph_calibration_comes_from_the_port_not_the_static_config() {
    let sink = RecordingSink::default();
    let shifted = PhCalibration {
        neutral_volts: 1.400,
        acid_volts: 1.57748,
        calibrated_at_celsius: 25.0,
    };

    let reader = FakeReader {
        tank: Some(25.0),
        sump: Some(25.0),
        trigger_fails: false,
        conversions: 0,
        available: true,
    };

    analog_subject(
        &sink,
        reader,
        FakeAnalog::ph_at(shifted.neutral_volts),
        FakeCalibration::standard().with(|cal| cal.ph = shifted),
    )
    .sample()
    .await;

    assert_close(sink.last().co2.current_ph.expect("a reading"), 7.0);
}

#[tokio::test(start_paused = true)]
async fn a_sample_publishes_the_ph_reading_with_its_measurement_time() {
    let sink = RecordingSink::default();
    let mut subject = analog_subject(
        &sink,
        FakeReader::healthy(),
        FakeAnalog::ph_at(CAL.acid_volts),
        FakeCalibration::standard(),
    );
    let before = Instant::now();

    subject.sample().await;
    tokio::time::advance(Duration::from_secs(5)).await;
    subject.republish();

    let samples = sink.ph.lock().unwrap().clone();
    assert_eq!(
        samples.len(),
        1,
        "a republish must not refresh the pH sample"
    );
    let published = sink.snapshots.lock().unwrap()[0].co2.current_ph;
    assert!(published.is_some());
    assert_eq!(samples[0].ph, published);
    assert!(samples[0].measured_at >= before);
    assert!(samples[0].measured_at <= before + Duration::from_secs(1));
}

#[tokio::test]
async fn a_missing_ph_probe_publishes_an_empty_sample() {
    let sink = RecordingSink::default();

    analog_subject(
        &sink,
        FakeReader::healthy(),
        FakeAnalog::nothing_attached(),
        FakeCalibration::standard(),
    )
    .sample()
    .await;

    assert_eq!(sink.ph.lock().unwrap()[0].ph, None);
}

#[tokio::test]
async fn only_trusted_probes_publish_calibrated_samples() {
    for (ph_trusted, tds_trusted) in [(false, false), (true, false), (false, true)] {
        let sink = RecordingSink::default();
        let mut calibration = FakeCalibration::standard();
        calibration.0.ph_trusted = ph_trusted;
        calibration.0.tds_trusted = tds_trusted;
        let mut subject = analog_subject(
            &sink,
            FakeReader::healthy(),
            FakeAnalog {
                ph_volts: Some(CAL.neutral_volts),
                tds_volts: Some(1.0),
            },
            calibration,
        );
        subject.sample().await;

        let snapshot = sink.last();
        assert_eq!(snapshot.co2.current_ph.is_some(), ph_trusted);
        assert_eq!(snapshot.co2.ph_electrode_health.is_some(), ph_trusted);
        assert_eq!(snapshot.tds.ppm.is_some(), tds_trusted);
        assert_eq!(snapshot.tds.ec_us_cm.is_some(), tds_trusted);
        assert_eq!(sink.ph.lock().unwrap()[0].ph, snapshot.co2.current_ph);
        assert_eq!(sink.tds.lock().unwrap()[0].ppm, snapshot.tds.ppm);
        let volts = sink.last_volts();
        assert_eq!(volts.ph, Some(CAL.neutral_volts));
        assert_eq!(volts.tds, Some(1.0));
        let reference = tds::convert(1.0, 25.0, 1.0).unwrap().ppm.as_ppm();
        assert_eq!(volts.tds_reference_ppm, (!tds_trusted).then_some(reference));
    }
}

#[tokio::test]
async fn ph_reported_unavailable_while_drained() {
    let sink = RecordingSink::default();
    let drained = DrainedFeed::default();
    let mut subject = analog_subject(
        &sink,
        FakeReader::healthy(),
        FakeAnalog::ph_at(CAL.acid_volts),
        FakeCalibration::standard(),
    )
    .with_drained(drained.clone());

    subject.sample().await;
    assert!(sink.last().co2.current_ph.is_some());

    drained.set(true);
    subject.sample().await;
    assert_eq!(sink.last().co2.current_ph, None);
    assert_eq!(sink.ph.lock().unwrap().last().expect("a sample").ph, None);
    assert_eq!(sink.last_volts().ph, Some(CAL.acid_volts));

    subject.republish();
    assert_eq!(sink.last().co2.current_ph, None);

    drained.set(false);
    subject.sample().await;
    assert!(sink.last().co2.current_ph.is_some());
}
