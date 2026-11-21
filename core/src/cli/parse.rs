//! Value parsers for clap flags.

use std::time::Duration;

use crate::schema::Object;

pub fn parse_object(s: &str) -> Result<Object, String> {
    serde_json::from_str(s).map_err(|e| format!("expected a JSON object: {e}"))
}

pub fn parse_meta(s: &str) -> Result<(String, String), String> {
    match s.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key.to_string(), value.to_string())),
        _ => Err("expected KEY=VALUE".to_string()),
    }
}

pub fn parse_count(s: &str) -> Result<usize, String> {
    match s.parse() {
        Ok(0) | Err(_) => Err("expected a whole number of at least 1".to_string()),
        Ok(n) => Ok(n),
    }
}

/// Parses a fraction more than 0 and at most 1.
pub fn parse_sample_rate(s: &str) -> Result<f64, String> {
    match s.parse::<f64>() {
        Ok(rate) if rate > 0.0 && rate <= 1.0 => Ok(rate),
        _ => Err("expected a fraction more than 0 and at most 1, e.g. 0.1".to_string()),
    }
}

/// Parses a duration such as "30m", "1h30m", "1.5h" or "1d".
pub fn parse_duration(s: &str) -> Result<Duration, String> {
    humantime::parse_duration(s)
        .map_err(|e| format!("invalid duration {s:?} ({e}), e.g. 30m, 1h, 24h"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("30m"), Ok(Duration::from_secs(1800)));
        assert_eq!(parse_duration("1h30m"), Ok(Duration::from_secs(5400)));
        assert_eq!(parse_duration("1.5h"), Ok(Duration::from_secs(5400)));
        assert_eq!(parse_duration("0"), Ok(Duration::ZERO));
        assert!(parse_duration("").is_err());
        assert!(parse_duration("10").is_err());
        assert!(parse_duration("h").is_err());
        assert_eq!(parse_duration("1d"), Ok(Duration::from_secs(86400)));
        assert!(parse_duration("-1h").is_err());
    }

    #[test]
    fn sample_rates() {
        assert_eq!(parse_sample_rate("0.1"), Ok(0.1));
        assert_eq!(parse_sample_rate("1"), Ok(1.0));
        for bad in ["0", "-0.5", "1.5", "NaN", "inf", "", "half"] {
            assert!(parse_sample_rate(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn meta_and_args() {
        assert_eq!(parse_meta("team=evals=x"), Ok(("team".into(), "evals=x".into())));
        assert!(parse_meta("=x").is_err());
        assert!(parse_meta("nope").is_err());
        assert!(parse_object(r#"{"model": "big"}"#).is_ok());
        assert!(parse_object("[1]").is_err());
    }
}
