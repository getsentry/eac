use super::format::{format_duration, format_number, format_score, plural};
use super::{first_line, heading, paint, BOLD, DIM, GREEN, RED, YELLOW};
use crate::eac::{MetricStat, Status, Summary};
use crate::schema::{Score, ScoreConclusion, ScoreType};

/// Prints the results table, then any errors and the explanations for failed
/// scores.
pub fn print_summary(s: &Summary) {
    eprintln!("{}", summary(s).join("\n"));
}

/// One row per arm of a comparison.
pub fn print_comparison(title: &str, arms: &[(String, String, Summary)]) {
    eprintln!("{}", comparison(title, arms).join("\n"));
}

fn summary(s: &Summary) -> Vec<String> {
    let mut out = vec![heading("results")];
    if s.online {
        online(s, &mut out);
    } else {
        offline(s, &mut out);
    }
    out.push(dim_line(&format!("run {}", s.run_id)));
    out
}

fn offline(s: &Summary, out: &mut Vec<String>) {
    if s.results.is_empty() {
        out.push("  no cases judged".to_string());
        return;
    }
    let (mut rows, mut errors, mut misses) = (Vec::new(), Vec::new(), Vec::new());
    for r in &s.results {
        let name = format!("{}/{}", r.dataset, r.case);
        let status = paint(status_color(r.status), &r.status.as_str().to_uppercase());
        rows.push(vec![name.clone(), status, format_duration(r.duration_seconds)]);
        for sc in &r.judge_results {
            score_rows(sc, &mut rows);
            let explanation = sc.explanation.as_deref().unwrap_or_default();
            match sc.conclusion {
                Some(ScoreConclusion::Error) => {
                    // A judge that errors without raising says why in its
                    // explanation.
                    let why = sc.error.as_deref().unwrap_or(explanation);
                    errors.push(format!("{name} › {}: {}", sc.name, first_line(why)));
                }
                Some(ScoreConclusion::Failed) if !explanation.is_empty() => {
                    misses.push(format!("{name} › {}: {}", sc.name, first_line(explanation)));
                }
                _ => {}
            }
        }
        if !r.error.is_empty() {
            errors.push(format!("{name}: {}", first_line(&r.error)));
        }
    }
    out.push(table(&["Case", "Status / score", "Duration"], &rows));
    list("Errors", RED, &errors, out);
    list("Failures", DIM, &misses, out);

    let mut totals = vec![
        paint(BOLD, &format!("{} {}", s.total, plural(s.total, "case", "cases"))),
        paint(GREEN, &format!("{} passed", s.passed)),
        paint(RED, &format!("{} failed", s.failed)),
        paint(YELLOW, &format!("{} errored", s.errors)),
    ];
    if s.skipped > 0 {
        totals.push(paint(DIM, &format!("{} skipped", s.skipped)));
    }
    out.push(format!("\n  {}", totals.join("  ")));
    out.push(dim_line(&format!("judged in {}", format_duration(s.duration_seconds))));
}

/// A score's row under its case. A metric gets a row per item, so a long one
/// stays narrow, and shows every count, 0s dimmed. Its own row only says
/// whether it failed.
fn score_rows(sc: &Score, rows: &mut Vec<Vec<String>>) {
    let name = format!("  └ {}", sc.name);
    let failed = sc.conclusion == Some(ScoreConclusion::Failed);
    let value = match sc.kind {
        ScoreType::Metric if failed => paint(RED, "failed"),
        ScoreType::Metric if !sc.items.is_empty() => String::new(),
        _ if failed => paint(RED, &format_score(sc.score)),
        _ => format_score(sc.score),
    };
    rows.push(vec![name, value, String::new()]);
    if sc.kind == ScoreType::Metric {
        for item in &sc.items {
            let count = format_number(item.count);
            let count = if item.count == 0.0 { paint(DIM, &count) } else { count };
            rows.push(vec![format!("      {}", item.name), count, String::new()]);
        }
    }
}

fn online(s: &Summary, out: &mut Vec<String>) {
    if s.judges.is_empty() && s.metrics.is_empty() {
        out.push("  no cases scored".to_string());
        return;
    }
    if !s.judges.is_empty() {
        let rows: Vec<Vec<String>> = (s.judges.iter())
            .map(|j| vec![j.name.clone(), format_score(Some(j.mean)), j.count.to_string()])
            .collect();
        out.push(table(&["Judge", "Mean score", "Cases"], &rows));
    }
    if !s.metrics.is_empty() {
        if !s.judges.is_empty() {
            out.push(String::new());
        }
        let rows: Vec<Vec<String>> = (s.metrics.iter())
            .map(|m| vec![m.metric.clone(), m.item.clone(), metric_mean(m), m.count.to_string()])
            .collect();
        out.push(table(&["Metric", "Item", "Mean", "Cases"], &rows));
    }

    let cases = paint(BOLD, &format!("{} {}", s.total, plural(s.total, "case", "cases")));
    let below = paint(DIM, &format!("{} failed or errored; see results/", s.failed + s.errors));
    out.push(format!("\n  {cases}  {below}"));
    out.push(dim_line(&format!("judged in {}", format_duration(s.duration_seconds))));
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

fn comparison(title: &str, arms: &[(String, String, Summary)]) -> Vec<String> {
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
    let headers = ["Arm", "Passed", "Failed", "Errored", "Mean score", "Run"];
    vec![heading(title), table(&headers, &rows)]
}

/// A bordered table, whose cells may be painted.
fn table(headers: &[&str], rows: &[Vec<String>]) -> String {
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
    lines.join("\n")
}

/// How many columns `s` takes in a terminal.
fn shown_width(s: &str) -> usize {
    without_colors(s).chars().count()
}

fn without_colors(s: &str) -> String {
    let mut in_code = false;
    s.chars()
        .filter(|&c| {
            let shown = !in_code && c != '\x1b';
            in_code = (in_code || c == '\x1b') && c != 'm';
            shown
        })
        .collect()
}

fn dim_line(s: &str) -> String {
    format!("  {}", paint(DIM, s))
}

fn status_color(status: Status) -> &'static str {
    match status {
        Status::Passed => GREEN,
        Status::Failed => RED,
        Status::Error => YELLOW,
        Status::Skipped => DIM,
    }
}

fn list(title: &str, color: &str, items: &[String], out: &mut Vec<String>) {
    if items.is_empty() {
        return;
    }
    out.push(format!("\n  {}", paint(BOLD, title)));
    out.extend(items.iter().map(|item| format!("    {}", paint(color, item))));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eac::{JudgeStat, Scored};
    use crate::schema::MetricItem;

    /// What a terminal shows, without colors, which are on when the tests'
    /// stderr is a terminal.
    fn shown(lines: Vec<String>) -> String {
        without_colors(&lines.join("\n"))
    }

    /// Passed at 1 and failed below, as judges do by default.
    fn score(name: &str, value: f64) -> Score {
        let conclusion =
            if value >= 1.0 { ScoreConclusion::Passed } else { ScoreConclusion::Failed };
        Score {
            name: name.into(),
            score: Some(value),
            conclusion: Some(conclusion),
            ..Score::default()
        }
    }

    fn metric(name: &str, counts: &[(&str, f64)]) -> Score {
        let items = (counts.iter())
            .map(|(name, count)| MetricItem { name: name.to_string(), count: *count })
            .collect();
        Score { name: name.into(), kind: ScoreType::Metric, items, ..Score::default() }
    }

    fn case(name: &str, status: Status, judge_results: Vec<Score>) -> Scored {
        Scored {
            dataset: "product_questions".into(),
            case: name.into(),
            status,
            judge_results,
            error: String::new(),
            duration_seconds: 28.81,
        }
    }

    fn summary_of(results: Vec<Scored>) -> Summary {
        let mut s = Summary {
            run_id: "20261229-101500-a1b2".into(),
            duration_seconds: 95.2,
            ..Summary::default()
        };
        for r in results {
            s.add(r);
        }
        s
    }

    #[test]
    fn offline_results() {
        let facts = [
            ("search-spans", 1.0),
            ("find-failures", 1.0),
            ("aggregate-attributes", 0.0),
            ("compare-attributes", 1.0),
            ("save-query", 0.0),
            ("sampled-data", 1.0),
        ];
        // Its judge passes it below 1, so it isn't listed below the table.
        let rubric = Score {
            conclusion: Some(ScoreConclusion::Passed),
            explanation: Some("missed the sampling caveat".into()),
            ..score("rubric", 0.75)
        };
        let passed = case(
            "explain_trace_explorer",
            Status::Passed,
            vec![
                score("no_sentry_tools", 1.0),
                rubric,
                metric("read_linked_page", &[("read", 1.0)]),
                metric("facts", &facts),
                metric("tools", &[("search_docs", 3.0), ("fetch_page", 0.0)]),
            ],
        );
        // Its judge fails it for not reading the page.
        let unread = Score {
            conclusion: Some(ScoreConclusion::Failed),
            explanation: Some("didn't read the linked page".into()),
            ..metric("read_linked_page", &[("read", 0.0)])
        };
        let mut failed = case(
            "explain_trace_explorer_sampling",
            Status::Failed,
            vec![score("no_sentry_tools", 0.5), unread],
        );
        failed.judge_results[0].explanation = Some("called sentry_search\nthen more".into());
        let mut errored = case(
            "explain_trace_explorer_connected_data",
            Status::Error,
            vec![Score {
                name: "facts".into(),
                kind: ScoreType::Metric,
                conclusion: Some(ScoreConclusion::Error),
                error: Some("TimeoutError: the LLM timed out".into()),
                ..Score::default()
            }],
        );
        errored.error = "RuntimeError: the agent crashed".into();
        let skipped = case("explain_alerts", Status::Skipped, vec![]);

        let s = summary_of(vec![passed, failed, errored, skipped]);
        insta::assert_snapshot!(shown(summary(&s)));
    }

    #[test]
    fn offline_without_cases() {
        insta::assert_snapshot!(shown(summary(&summary_of(vec![]))));
    }

    #[test]
    fn online_results() {
        let mut s = summary_of(vec![
            case("run_0", Status::Passed, vec![]),
            case("run_1", Status::Failed, vec![]),
        ]);
        s.online = true;
        s.judges = vec![
            JudgeStat { name: "nonempty".into(), mean: 0.5, count: 2 },
            JudgeStat { name: "polite".into(), mean: 1.0, count: 2 },
        ];
        let stat = |item: &str, mean: f64, binary: bool| MetricStat {
            metric: "reply".into(),
            item: item.into(),
            mean,
            count: 2,
            binary,
        };
        s.metrics = vec![stat("thanked", 0.5, true), stat("characters", 3.5, false)];
        insta::assert_snapshot!(shown(summary(&s)));
    }

    #[test]
    fn comparison_of_arms() {
        let arm = |name: &str, run_id: &str, value: f64| {
            let status = if value < 1.0 { Status::Failed } else { Status::Passed };
            let s = summary_of(vec![case("greets", status, vec![score("matches", value)])]);
            (name.to_string(), run_id.to_string(), s)
        };
        let arms =
            [arm("small", "20261229-101500-a1b2", 0.5), arm("big", "20261229-101501-c3d4", 1.0)];
        insta::assert_snapshot!(shown(comparison("compare models", &arms)));
    }

    #[test]
    fn shown_widths_leave_out_color_codes() {
        assert_eq!(shown_width("0.5"), 3);
        assert_eq!(shown_width("\x1b[31m0.5\x1b[0m"), 3);
        assert_eq!(shown_width("  └ found_issue"), 15);
    }
}
