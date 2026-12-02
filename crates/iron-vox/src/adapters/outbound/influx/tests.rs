use super::*;

#[test]
fn distinguishes_recent_samples_from_empty_results() {
    assert!(matches!(
        parse_telemetry(b",result,table,_value\r\n,_result,0,4242\r\n"),
        Ok(Telemetry::Fresh { uptime_s: 4242 })
    ));
    for body in [b"\r\n".as_slice(), b",result,table,_value\r\n"] {
        assert!(matches!(parse_telemetry(body), Ok(Telemetry::Missing)));
    }
}

#[test]
fn rejects_flux_error_tables_and_malformed_samples() {
    assert!(parse_telemetry(b",error,reference\r\n,query failed,\r\n").is_err());
    assert!(parse_telemetry(b",result,table,_value\r\n,_result,0,broken\r\n").is_err());
}

#[test]
fn asks_for_the_configured_window() {
    let query = flux_query("aqua${x}", std::time::Duration::from_secs(90)).unwrap();
    assert!(query.contains("range(start: -90s)"));
    assert!(query.contains(r#"from(bucket: "aqua\${x}")"#));
}
