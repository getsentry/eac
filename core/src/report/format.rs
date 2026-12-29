/// A score to three decimals, without trailing zeros: "1", "0.5", "0.667".
pub fn format_score(score: Option<f64>) -> String {
    score.map_or_else(|| "—".to_string(), format_number)
}

/// A number to three decimals, without trailing zeros.
pub fn format_number(x: f64) -> String {
    format!("{x:.3}").trim_end_matches('0').trim_end_matches('.').to_string()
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
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(4.214), "4.21s");
        assert_eq!(format_duration(-1.0), "0.00s");
        assert_eq!(format_duration(120.2), "2m");
        assert_eq!(format_duration(150.0), "2m 30s");
    }
}
