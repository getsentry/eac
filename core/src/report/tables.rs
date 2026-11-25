use super::format::{format_duration, format_score, plural};
use super::{first_line, paint, phase, BOLD, DIM, GREEN, RED, YELLOW};
use crate::eac::Summary;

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
    for r in &s.results {
        let name = format!("{}/{}", r.dataset, r.case);
        let status = r.status.as_str().to_uppercase();
        rows.push(vec![name.clone(), status, format_duration(r.duration_seconds)]);
        for sc in &r.judge_results {
            rows.push(vec![format!("  └ {}", sc.name), format_score(sc.score), String::new()]);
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
    print_table(&["Case", "Status / score", "Duration"], &rows, Some(1));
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
    if s.judges.is_empty() {
        info!("no cases scored");
        return;
    }
    let rows: Vec<Vec<String>> = (s.judges.iter())
        .map(|j| vec![j.name.clone(), format_score(Some(j.mean)), j.count.to_string()])
        .collect();
    print_table(&["Judge", "Mean score", "Cases"], &rows, None);

    let cases = paint(BOLD, &format!("{} {}", s.total, plural(s.total, "case", "cases")));
    let below = paint(DIM, &format!("{} below 1 or errored; see results/", s.failed + s.errors));
    eprintln!("\n  {cases}  {below}");
    detail!("judged in {}", format_duration(s.duration_seconds));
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
    print_table(&["Arm", "Passed", "Failed", "Errored", "Mean score", "Run"], &rows, None);
}

/// Prints a bordered table. Cells in `status_col` that hold a status, like
/// PASSED, are colored by it.
fn print_table(headers: &[&str], rows: &[Vec<String>], status_col: Option<usize>) {
    let width = |s: &str| s.chars().count();
    let widths: Vec<usize> = (0..headers.len())
        .map(|i| rows.iter().map(|row| width(&row[i])).fold(width(headers[i]), usize::max))
        .collect();
    let separator = |fill: &str| {
        let parts: Vec<String> = widths.iter().map(|w| fill.repeat(w + 2)).collect();
        format!("  +{}+", parts.join("+"))
    };
    let render = |row: &[&str]| {
        let cells: Vec<String> = (row.iter().enumerate())
            .map(|(i, v)| {
                let cell = format!("{v:<width$}", width = widths[i]);
                match status_color(v).filter(|_| Some(i) == status_col) {
                    Some(color) => format!(" {} ", paint(color, &cell)),
                    None => format!(" {cell} "),
                }
            })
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

fn status_color(cell: &str) -> Option<&'static str> {
    match cell {
        "PASSED" => Some(GREEN),
        "FAILED" => Some(RED),
        "ERROR" => Some(YELLOW),
        "SKIPPED" => Some(DIM),
        _ => None,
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
