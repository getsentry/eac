use super::format::{format_duration, format_number, format_score, plural};
use super::{first_line, heading, paint, BOLD, DIM, GREEN, RED, YELLOW};
use crate::eac::{JudgeStat, MetricStat, Summary};
use crate::schema::{Score, ScoreConclusion, ScoreType};

/// Prints the results table, then any errors and the explanations for failed
/// scores.
pub fn print_summary(s: &Summary) {
    eprintln!("{}", summary(s).join("\n"));
}

/// Each arm of a comparison, with a row for each of its judges.
pub fn print_comparison(title: &str, arms: &[(String, String, Vec<JudgeStat>)]) {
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
    let (mut rows, mut errors, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    for r in &s.results {
        let name = format!("{}/{}", r.dataset, r.case);
        rows.push(vec![
            name.clone(),
            String::new(),
            String::new(),
            format_duration(r.duration_seconds),
        ]);
        for sc in &r.judge_results {
            score_rows(sc, &mut rows);
            let line = |why: &str| format!("{name} › {}: {}", sc.name, first_line(why));
            let explanation = sc.explanation.as_deref().unwrap_or_default();
            match sc.conclusion {
                Some(ScoreConclusion::Error) => errors.push(line(explanation)),
                Some(ScoreConclusion::Failed) if !explanation.is_empty() => {
                    failures.push(line(explanation))
                }
                _ => {}
            }
        }
        if !r.error.is_empty() {
            errors.push(format!("{name}: {}", first_line(&r.error)));
        }
    }
    out.push(table(&["Case", "Score", "Conclusion", "Duration"], &rows));
    list("Errors", RED, &errors, out);
    list("Failures", DIM, &failures, out);
    totals(s, out);
}

/// A score's row under its case, with its conclusion. A metric gets a row per
/// item, so a long one stays narrow, and shows every count, 0s dimmed.
fn score_rows(sc: &Score, rows: &mut Vec<Vec<String>>) {
    let name = format!("  └ {}", sc.name);
    let value = match sc.kind {
        ScoreType::Metric if !sc.items.is_empty() => String::new(),
        _ => format_score(sc.score),
    };
    rows.push(vec![name, value, conclusion(sc.conclusion), String::new()]);
    if sc.kind == ScoreType::Metric {
        for item in &sc.items {
            let count = format_number(item.count);
            let count = if item.count == 0.0 { paint(DIM, &count) } else { count };
            rows.push(vec![format!("      {}", item.name), count, String::new(), String::new()]);
        }
    }
}

fn conclusion(conclusion: Option<ScoreConclusion>) -> String {
    match conclusion {
        Some(ScoreConclusion::Passed) => paint(GREEN, "passed"),
        Some(ScoreConclusion::Failed) => paint(RED, "failed"),
        Some(ScoreConclusion::Error) => paint(YELLOW, "error"),
        None => String::new(),
    }
}

fn online(s: &Summary, out: &mut Vec<String>) {
    let mut tables = Vec::new();
    let rows: Vec<Vec<String>> = (s.judges.iter())
        .filter(|j| j.count > 0)
        .map(|j| vec![j.name.clone(), format_score(j.mean), j.count.to_string()])
        .collect();
    if !rows.is_empty() {
        tables.push(table(&["Judge", "Mean score", "Cases"], &rows));
    }
    if !s.metrics.is_empty() {
        let rows: Vec<Vec<String>> = (s.metrics.iter())
            .map(|m| vec![m.metric.clone(), m.item.clone(), metric_mean(m), m.count.to_string()])
            .collect();
        tables.push(table(&["Metric", "Item", "Mean", "Cases"], &rows));
    }
    if tables.is_empty() {
        out.push("  no cases scored".to_string());
        return;
    }
    out.push(tables.join("\n\n"));
    totals(s, out);
}

/// The cases judged, and how many errored.
fn totals(s: &Summary, out: &mut Vec<String>) {
    let (cases, errors) = (s.results.len(), s.errors());
    let mut totals = vec![paint(BOLD, &format!("{cases} {}", plural(cases, "case", "cases")))];
    if errors > 0 {
        totals.push(paint(YELLOW, &format!("{errors} errored")));
    }
    out.push(format!("\n  {}", totals.join("  ")));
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

fn comparison(title: &str, arms: &[(String, String, Vec<JudgeStat>)]) -> Vec<String> {
    let mut rows = Vec::new();
    for (arm, run_id, judges) in arms {
        let blank = String::new;
        rows.push(vec![arm.clone(), blank(), blank(), blank(), blank(), run_id.clone()]);
        rows.extend(judges.iter().map(judge_row));
    }
    let headers = ["Arm / judge", "Passed", "Failed", "Errored", "Mean score", "Run"];
    vec![heading(title), table(&headers, &rows)]
}

/// A judge's row under its arm.
fn judge_row(j: &JudgeStat) -> Vec<String> {
    let count =
        |n: usize, color: &str| if n > 0 { paint(color, &n.to_string()) } else { n.to_string() };
    vec![
        format!("  └ {}", j.name),
        count(j.passed, GREEN),
        count(j.failed, RED),
        count(j.errored, YELLOW),
        format_score(j.mean),
        String::new(),
    ]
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
    use crate::eac::Scored;
    use crate::schema::MetricItem;
    use ScoreConclusion::{Error, Failed, Passed};

    /// What a terminal shows, without colors, which are on when the tests'
    /// stderr is a terminal.
    fn shown(lines: Vec<String>) -> String {
        without_colors(&lines.join("\n"))
    }

    fn score(name: &str, value: f64, conclusion: ScoreConclusion) -> Score {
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

    fn case(name: &str, judge_results: Vec<Score>) -> Scored {
        Scored {
            dataset: "product_questions".into(),
            case: name.into(),
            judge_results,
            duration_seconds: 28.81,
            ..Scored::default()
        }
    }

    fn summary_of(online: bool, results: Vec<Scored>) -> Summary {
        Summary::new("20261229-101500-a1b2".into(), online, results, 95.2)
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
        // Passed, so its explanation isn't listed.
        let rubric = Score {
            explanation: Some("missed the sampling caveat".into()),
            ..score("rubric", 0.75, Passed)
        };
        let all_passed = case(
            "explain_trace_explorer",
            vec![
                score("no_sentry_tools", 1.0, Passed),
                rubric,
                metric("read_linked_page", &[("read", 1.0)]),
                metric("facts", &facts),
                metric("tools", &[("search_docs", 3.0), ("fetch_page", 0.0)]),
            ],
        );
        let failed_metric = Score {
            conclusion: Some(Failed),
            explanation: Some("didn't read the linked page".into()),
            ..metric("read_linked_page", &[("read", 0.0)])
        };
        let mut with_failures = case(
            "explain_trace_explorer_sampling",
            vec![score("no_sentry_tools", 0.5, Failed), failed_metric],
        );
        with_failures.judge_results[0].explanation = Some("called sentry_search\nthen more".into());
        let mut with_errors = case(
            "explain_trace_explorer_connected_data",
            vec![Score {
                name: "facts".into(),
                kind: ScoreType::Metric,
                conclusion: Some(Error),
                explanation: Some("TimeoutError: the LLM timed out".into()),
                ..Score::default()
            }],
        );
        with_errors.error = "RuntimeError: the agent crashed".into();
        let unjudged = case("explain_alerts", vec![]);

        let s = summary_of(false, vec![all_passed, with_failures, with_errors, unjudged]);
        insta::assert_snapshot!(shown(summary(&s)));
    }

    #[test]
    fn offline_without_cases() {
        insta::assert_snapshot!(shown(summary(&summary_of(false, vec![]))));
    }

    #[test]
    fn online_results() {
        let reply = |thanked: f64, characters: f64| {
            metric("reply", &[("thanked", thanked), ("characters", characters)])
        };
        let s = summary_of(
            true,
            vec![
                case(
                    "run_0",
                    vec![
                        score("nonempty", 1.0, Passed),
                        score("polite", 1.0, Passed),
                        reply(1.0, 7.0),
                    ],
                ),
                case(
                    "run_1",
                    vec![
                        score("nonempty", 0.0, Failed),
                        score("polite", 1.0, Passed),
                        reply(0.0, 0.0),
                    ],
                ),
            ],
        );
        insta::assert_snapshot!(shown(summary(&s)));
    }

    #[test]
    fn comparison_of_arms() {
        let arm = |name: &str, run_id: &str, value: f64, conclusion| {
            let s =
                summary_of(false, vec![case("greets", vec![score("matches", value, conclusion)])]);
            (name.to_string(), run_id.to_string(), s.judges)
        };
        let arms = [
            arm("small", "20261229-101500-a1b2", 0.5, Failed),
            arm("big", "20261229-101501-c3d4", 1.0, Passed),
        ];
        insta::assert_snapshot!(shown(comparison("compare models", &arms)));
    }

    #[test]
    fn shown_widths_leave_out_color_codes() {
        assert_eq!(shown_width("0.5"), 3);
        assert_eq!(shown_width("\x1b[31m0.5\x1b[0m"), 3);
        assert_eq!(shown_width("  └ found_issue"), 15);
    }
}
