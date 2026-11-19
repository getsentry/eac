/// Three significant digits, like Go's %.3g: "1", "0.5", "0.667".
pub fn format_score(score: Option<f64>) -> String {
    let Some(x) = score else {
        return "—".to_string();
    };
    if x == 0.0 || !x.is_finite() {
        return x.to_string();
    }
    // Rounds to three significant digits, e.g. "6.67e-1".
    let sci = format!("{x:.2e}");
    let (mantissa, exp) = sci.split_once('e').expect("exponent format");
    let exp: i32 = exp.parse().expect("integer exponent");
    if !(-4..3).contains(&exp) {
        let sign = if exp < 0 { '-' } else { '+' };
        return format!("{}e{sign}{:02}", trim_zeros(mantissa), exp.abs());
    }
    trim_zeros(&format!("{x:.*}", (2 - exp) as usize)).to_string()
}

fn trim_zeros(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

/// "4.21s" under a minute, otherwise "2m 30s".
pub fn format_duration(seconds: f64) -> String {
    if seconds < 60.0 {
        return format!("{:.2}s", seconds.max(0.0));
    }
    let total = (seconds + 0.5) as u64;
    if total.is_multiple_of(60) {
        format!("{}m", total / 60)
    } else {
        format!("{}m {}s", total / 60, total % 60)
    }
}

pub fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 {
        one
    } else {
        many
    }
}

/// "a, b, c", or "(none)" for no items, for listing what's available.
pub fn join_or_none<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> String {
    let items: Vec<S> = items.into_iter().collect();
    if items.is_empty() {
        return "(none)".to_string();
    }
    items.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores() {
        assert_eq!(format_score(None), "—");
        assert_eq!(format_score(Some(0.0)), "0");
        assert_eq!(format_score(Some(1.0)), "1");
        assert_eq!(format_score(Some(0.5)), "0.5");
        assert_eq!(format_score(Some(2.0 / 3.0)), "0.667");
        assert_eq!(format_score(Some(0.9999)), "1");
        assert_eq!(format_score(Some(0.00012345)), "0.000123");
        assert_eq!(format_score(Some(0.0000123)), "1.23e-05");
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(4.214), "4.21s");
        assert_eq!(format_duration(-1.0), "0.00s");
        assert_eq!(format_duration(120.2), "2m");
        assert_eq!(format_duration(150.0), "2m 30s");
    }
}
