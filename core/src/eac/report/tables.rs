//! Tables: a run's results, and a comparison's arms side by side.

use super::color::{paint, BOLD, DIM, GREEN, RED, YELLOW};
use super::format::{format_duration, format_score, plural};
use super::lines::{first_line, phase};
use crate::eac::Summary;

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
