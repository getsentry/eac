//! Terminal output goes to stderr so stdout stays clean for piping.

use std::fmt;
use std::io::IsTerminal;
use std::sync::LazyLock;

use super::Summary;

static COLOR: LazyLock<bool> = LazyLock::new(|| {
    std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()) && std::io::stderr().is_terminal()
});

const RESET: &str = "\x1b[0m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const YELLOW: &str = "\x1b[33m";

macro_rules! info {
    ($($arg:tt)*) => { $crate::eval::report::info(format_args!($($arg)*)) };
}

macro_rules! detail {
    ($($arg:tt)*) => { $crate::eval::report::detail(format_args!($($arg)*)) };
}

macro_rules! warning {
    ($($arg:tt)*) => { $crate::eval::report::warning(format_args!($($arg)*)) };
}

fn paint(color: &str, s: &str) -> String {
    if *COLOR {
        format!("{color}{s}{RESET}")
    } else {
        s.to_string()
    }
}

pub fn phase(name: &str) {
    eprintln!("\n{}", paint(BOLD, &name.to_uppercase()));
}

pub fn info(args: fmt::Arguments) {
    eprintln!("  {args}");
}

pub fn detail(args: fmt::Arguments) {
    eprintln!("  {}", paint(DIM, &args.to_string()));
}

pub fn warning(args: fmt::Arguments) {
    eprintln!("  {}", paint(YELLOW, &args.to_string()));
}

pub fn worker_log(level: &str, line: &str) {
    let color = if level == "warn" { YELLOW } else { DIM };
    eprintln!("    {}", paint(color, line));
}

pub fn first_line(s: &str) -> &str {
    s.split('\n').next().unwrap_or_default()
}

fn status_color(cell: &str) -> Option<&'static str> {
    match cell {
        "PASSED" => Some(GREEN),
        "FAILED" => Some(RED),
        "ERROR" => Some(YELLOW),
        _ => None,
    }
}

/// Prints the run's results as a table, followed by any errors and the
/// explanations of scores below 1.
pub fn print_summary(s: &Summary) {
    phase("results");
    if s.online {
        print_online(s);
    } else {
        print_offline(s);
    }
    detail!("run {}", s.run_id);
}

fn print_offline(s: &Summary) {
    if s.results.is_empty() {
        info!("no cases judged");
        return;
    }
    let mut rows = Vec::new();
    let (mut errors, mut misses) = (Vec::new(), Vec::new());
    for r in &s.results {
        let name = format!("{}/{}", r.dataset, r.case);
        rows.push(vec![
            name.clone(),
            r.status.as_str().to_uppercase(),
            format_duration(r.duration_seconds),
        ]);
        for sc in &r.scores {
            let judge = match sc.label.as_deref().filter(|l| !l.is_empty()) {
                Some(label) => format!("{} ({label})", sc.name),
                None => sc.name.clone(),
            };
            rows.push(vec![
                format!("  └ {judge}"),
                format_score(sc.score),
                String::new(),
            ]);
            let explanation = sc.explanation.as_deref().unwrap_or_default();
            if sc.score.is_some_and(|v| v < 1.0) && !explanation.is_empty() {
                misses.push(format!("{name} › {}: {}", sc.name, first_line(explanation)));
            }
        }
        if !r.error.is_empty() {
            errors.push(format!("{name}: {}", first_line(&r.error)));
        }
    }
    print_table(&["Case", "Status / score", "Duration"], &rows, Some(1));
    print_list("Errors", RED, &errors);
    print_list("Below 1", DIM, &misses);

    eprintln!(
        "\n  {}  {}  {}  {}",
        paint(
            BOLD,
            &format!("{} {}", s.total, plural(s.total, "case", "cases"))
        ),
        paint(GREEN, &format!("{} passed", s.passed)),
        paint(RED, &format!("{} failed", s.failed)),
        paint(YELLOW, &format!("{} errored", s.errors)),
    );
    detail!("judged in {}", format_duration(s.duration_seconds));
}

fn print_online(s: &Summary) {
    if s.judges.is_empty() {
        info!("no records scored");
        return;
    }
    let rows: Vec<Vec<String>> = s
        .judges
        .iter()
        .map(|j| {
            vec![
                j.name.clone(),
                format_score(Some(j.mean)),
                j.count.to_string(),
            ]
        })
        .collect();
    print_table(&["Judge", "Mean score", "Records"], &rows, None);

    let below = s.failed + s.errors;
    eprintln!(
        "\n  {}  {}",
        paint(
            BOLD,
            &format!("{} {}", s.total, plural(s.total, "record", "records"))
        ),
        paint(DIM, &format!("{below} below 1 or errored; see scores/")),
    );
    detail!("judged in {}", format_duration(s.duration_seconds));
}

/// Renders a bordered table. Cells in status_col that name a status are
/// colored.
fn print_table(headers: &[&str], rows: &[Vec<String>], status_col: Option<usize>) {
    let width = |s: &str| s.chars().count();
    let widths: Vec<usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| {
            rows.iter()
                .map(|row| width(&row[i]))
                .fold(width(h), usize::max)
        })
        .collect();
    let separator = |fill: &str| {
        let parts: Vec<String> = widths.iter().map(|w| fill.repeat(w + 2)).collect();
        format!("  +{}+", parts.join("+"))
    };
    let render = |row: &[&str]| {
        let cells: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let mut cell = format!("{v}{}", " ".repeat(widths[i] - width(v)));
                if let Some(color) = status_color(v).filter(|_| Some(i) == status_col) {
                    cell = paint(color, &cell);
                }
                format!(" {cell} ")
            })
            .collect();
        format!("  |{}|", cells.join("|"))
    };

    let mut lines = vec![separator("-"), render(headers), separator("=")];
    for row in rows {
        let row: Vec<&str> = row.iter().map(String::as_str).collect();
        lines.push(render(&row));
    }
    lines.push(separator("-"));
    eprintln!("{}", lines.join("\n"));
}

/// Prints one row per comparison arm: (arm, run id, summary).
pub fn print_comparison(title: &str, arms: &[(String, String, Summary)]) {
    phase(title);
    let rows: Vec<Vec<String>> = arms
        .iter()
        .map(|(arm, run_id, s)| {
            vec![
                arm.clone(),
                format!("{}/{}", s.passed, s.total),
                s.failed.to_string(),
                s.errors.to_string(),
                format_score(s.mean_score()),
                run_id.clone(),
            ]
        })
        .collect();
    print_table(
        &["Arm", "Passed", "Failed", "Errored", "Mean score", "Run"],
        &rows,
        None,
    );
}

fn print_list(title: &str, color: &str, items: &[String]) {
    if items.is_empty() {
        return;
    }
    eprintln!("\n  {}", paint(BOLD, title));
    for item in items {
        eprintln!("    {}", paint(color, item));
    }
}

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

fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 {
        one
    } else {
        many
    }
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
