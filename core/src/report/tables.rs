use std::collections::HashSet;

use super::format::{format_duration, format_items, format_number, format_score, plural};
use super::{first_line, paint, phase, BOLD, DIM, GREEN, RED, YELLOW};
use crate::eac::{MetricStat, Status, Summary};
use crate::schema::ScoreType;

/// Prints the results table, then any errors and the explanations for
/// scores below 1.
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
    let (mut rows, mut errors, mut misses) = (Vec::new(), Vec::new(), Vec::new());
    // Metrics with a count other than 0 or 1 anywhere in the run show their
    // counts. The rest, like an outcome, show which items they counted.
    let with_counts: HashSet<&str> = (s.results.iter().flat_map(|r| &r.judge_results))
        .filter(|sc| sc.items.iter().any(|i| i.count != 0.0 && i.count != 1.0))
        .map(|sc| sc.name.as_str())
        .collect();
    for r in &s.results {
        let name = format!("{}/{}", r.dataset, r.case);
        let status = paint(status_color(r.status), &r.status.as_str().to_uppercase());
        rows.push(vec![name.clone(), status, format_duration(r.duration_seconds)]);
        for sc in &r.judge_results {
            let value = match sc.kind {
                ScoreType::Standard if sc.score.is_some_and(|v| v < 1.0) => {
                    paint(RED, &format_score(sc.score))
                }
                ScoreType::Standard => format_score(sc.score),
                ScoreType::Metric => {
                    format_items(&sc.items, with_counts.contains(sc.name.as_str()))
                }
            };
            rows.push(vec![format!("  └ {}", sc.name), value, String::new()]);
            if let Some(error) = &sc.error {
                errors.push(format!("{name} › {}: {}", sc.name, first_line(error)));
            }
            let explanation = sc.explanation.as_deref().unwrap_or_default();
            if sc.score.is_some_and(|v| v < 1.0) && !explanation.is_empty() {
                misses.push(format!("{name} › {}: {}", sc.name, first_line(explanation)));
            }
        }
        if !r.error.is_empty() {
            errors.push(format!("{name}: {}", first_line(&r.error)));
        }
    }
    print_table(&["Case", "Status / score", "Duration"], &rows);
    print_list("Errors", RED, &errors);
    print_list("Below 1", DIM, &misses);

    let mut totals = vec![
        paint(BOLD, &format!("{} {}", s.total, plural(s.total, "case", "cases"))),
        paint(GREEN, &format!("{} passed", s.passed)),
        paint(RED, &format!("{} failed", s.failed)),
        paint(YELLOW, &format!("{} errored", s.errors)),
    ];
    if s.skipped > 0 {
        totals.push(paint(DIM, &format!("{} skipped", s.skipped)));
    }
    eprintln!("\n  {}", totals.join("  "));
    detail!("judged in {}", format_duration(s.duration_seconds));
}

fn print_online(s: &Summary) {
    if s.judges.is_empty() && s.metrics.is_empty() {
        info!("no cases scored");
        return;
    }
    if !s.judges.is_empty() {
        let rows: Vec<Vec<String>> = (s.judges.iter())
            .map(|j| vec![j.name.clone(), format_score(Some(j.mean)), j.count.to_string()])
            .collect();
        print_table(&["Judge", "Mean score", "Cases"], &rows);
    }
    if !s.metrics.is_empty() {
        if !s.judges.is_empty() {
            eprintln!();
        }
        let rows: Vec<Vec<String>> = (s.metrics.iter())
            .map(|m| vec![m.metric.clone(), m.item.clone(), metric_mean(m), m.count.to_string()])
            .collect();
        print_table(&["Metric", "Item", "Mean", "Cases"], &rows);
    }

    let cases = paint(BOLD, &format!("{} {}", s.total, plural(s.total, "case", "cases")));
    let below = paint(DIM, &format!("{} below 1 or errored; see results/", s.failed + s.errors));
    eprintln!("\n  {cases}  {below}");
    detail!("judged in {}", format_duration(s.duration_seconds));
}

/// The share of cases an item happened in, like "25%", when every count is 0
/// or 1, otherwise its mean count.
fn metric_mean(m: &MetricStat) -> String {
    if m.binary {
        format!("{:.0}%", m.mean * 100.0)
    } else {
        format_number(m.mean)
    }
}

/// One row per arm of a comparison.
pub fn print_comparison(title: &str, arms: &[(String, String, Summary)]) {
    phase(title);
    let rows: Vec<Vec<String>> = (arms.iter())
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
    print_table(&["Arm", "Passed", "Failed", "Errored", "Mean score", "Run"], &rows);
}

/// Prints a bordered table, whose cells may be painted.
fn print_table(headers: &[&str], rows: &[Vec<String>]) {
    let widths: Vec<usize> = (0..headers.len())
        .map(|i| {
            rows.iter().map(|row| shown_width(&row[i])).fold(shown_width(headers[i]), usize::max)
        })
        .collect();
    let separator = |fill: &str| {
        let parts: Vec<String> = widths.iter().map(|w| fill.repeat(w + 2)).collect();
        format!("  +{}+", parts.join("+"))
    };
    let render = |row: &[&str]| {
        let cells: Vec<String> = (row.iter().enumerate())
            .map(|(i, v)| format!(" {v}{} ", " ".repeat(widths[i] - shown_width(v))))
            .collect();
        format!("  |{}|", cells.join("|"))
    };

    let mut lines = vec![separator("-"), render(headers), separator("=")];
    for row in rows {
        lines.push(render(&row.iter().map(String::as_str).collect::<Vec<_>>()));
    }
    lines.push(separator("-"));
    eprintln!("{}", lines.join("\n"));
}

/// How many columns `s` takes in a terminal, without its color codes.
fn shown_width(s: &str) -> usize {
    let mut in_code = false;
    s.chars()
        .filter(|&c| {
            let shown = !in_code && c != '\x1b';
            in_code = (in_code || c == '\x1b') && c != 'm';
            shown
        })
        .count()
}

fn status_color(status: Status) -> &'static str {
    match status {
        Status::Passed => GREEN,
        Status::Failed => RED,
        Status::Error => YELLOW,
        Status::Skipped => DIM,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_widths_leave_out_color_codes() {
        assert_eq!(shown_width("0.5"), 3);
        assert_eq!(shown_width("\x1b[31m0.5\x1b[0m"), 3);
        assert_eq!(shown_width("  └ found_issue"), 15);
    }
}
