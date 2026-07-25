use rcreduce::value::{format_value, parse_value};

fn approx(left: f64, right: f64) {
    let tol = right.abs().max(1.0) * 1e-9;
    assert!((left - right).abs() <= tol, "{left} != {right}");
}

#[test]
fn parses_plain_numbers_and_suffixes() {
    approx(parse_value("100").unwrap(), 100.0);
    approx(parse_value("2.5").unwrap(), 2.5);
    approx(parse_value("1e-12").unwrap(), 1e-12);
    approx(parse_value("10K").unwrap(), 10e3);
    approx(parse_value("10k").unwrap(), 10e3);
    approx(parse_value("1.5MEG").unwrap(), 1.5e6);
    approx(parse_value("1.5meg").unwrap(), 1.5e6);
    approx(parse_value("10M").unwrap(), 10e-3);
    approx(parse_value("4.7P").unwrap(), 4.7e-12);
    approx(parse_value("100N").unwrap(), 100e-9);
    approx(parse_value("1U").unwrap(), 1e-6);
    approx(parse_value("10F").unwrap(), 10e-15);
    approx(parse_value("1T").unwrap(), 1e12);
    approx(parse_value("2.5G").unwrap(), 2.5e9);
    approx(parse_value("1MIL").unwrap(), 25.4e-6);
    approx(parse_value("1MEG").unwrap(), 1e6);
    approx(parse_value("2MIL").unwrap(), 2.0 * 25.4e-6);
    approx(parse_value("  10K  ").unwrap(), 10e3);
    approx(parse_value("-5K").unwrap(), -5e3);
    approx(parse_value(".5K").unwrap(), 500.0);
    approx(parse_value("1e2K").unwrap(), 100e3);
}

#[test]
fn rejects_bad_values() {
    assert!(parse_value("abc").is_err());
    assert!(parse_value("").is_err());
}

#[test]
fn formats_values() {
    assert_eq!(format_value(0.0), "0");
    assert_eq!(format_value(10000.0), "10K");
    assert_eq!(format_value(1e-12), "1P");
    assert_eq!(format_value(100e-9), "100N");
    assert_eq!(format_value(1e6), "1MEG");

    let result = format_value(4.7e-12);
    assert!(result.contains("4.7"));
    assert!(result.ends_with('P'));

    for value in [100.0, 1e3, 4.7e-12, 1e6, 0.001, 1e-15] {
        let result = parse_value(&format_value(value)).unwrap();
        let tol = value.abs().max(1.0) * 1e-3;
        assert!((result - value).abs() <= tol);
    }
}
