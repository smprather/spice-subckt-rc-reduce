const SUFFIXES: &[(&str, f64)] = &[
    ("MEG", 1e6),
    ("MIL", 25.4e-6),
    ("T", 1e12),
    ("G", 1e9),
    ("K", 1e3),
    ("M", 1e-3),
    ("U", 1e-6),
    ("N", 1e-9),
    ("P", 1e-12),
    ("F", 1e-15),
];

const FORMAT_TABLE: &[(f64, &str)] = &[
    (1e12, "T"),
    (1e9, "G"),
    (1e6, "MEG"),
    (1e3, "K"),
    (1e0, ""),
    (1e-3, "M"),
    (1e-6, "U"),
    (1e-9, "N"),
    (1e-12, "P"),
    (1e-15, "F"),
];

pub fn parse_value(input: &str) -> Result<f64, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err(format!("Cannot parse SPICE value: {input:?}"));
    }

    let upper = s.to_ascii_uppercase();
    for (suffix, multiplier) in SUFFIXES {
        if upper.ends_with(suffix) {
            let number_part = &s[..s.len() - suffix.len()].trim();
            if number_part.is_empty() {
                break;
            }
            return number_part
                .parse::<f64>()
                .map(|number| number * multiplier)
                .map_err(|_| format!("Cannot parse SPICE value: {input:?}"));
        }
    }

    s.parse::<f64>()
        .map_err(|_| format!("Cannot parse SPICE value: {input:?}"))
}

pub fn format_value(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }

    let abs_value = value.abs();
    for (threshold, suffix) in FORMAT_TABLE {
        if abs_value >= threshold * 0.9999 {
            let scaled = value / threshold;
            if scaled == scaled.trunc() {
                return format!("{}{}", scaled as i64, suffix);
            }
            return format!("{}{}", format_significant(scaled, 4), suffix);
        }
    }

    format!("{value:.6e}")
}

fn trim_float(mut s: String) -> String {
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

fn format_significant(value: f64, digits: i32) -> String {
    if value == 0.0 {
        return "0".to_string();
    }

    let abs_value = value.abs();
    let digits_before_decimal = if abs_value >= 1.0 {
        abs_value.log10().floor() as i32 + 1
    } else {
        0
    };
    let decimals = (digits - digits_before_decimal).max(0) as usize;
    trim_float(format!("{value:.decimals$}"))
}
