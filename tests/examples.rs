//! The committed example reports must reproduce byte-for-byte from fresh runs.

mod common;

use common::*;
use llm_cost_calc::json;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn test_committed_reports_match_fresh_runs() {
    let root = repo_root();
    let cases: &[(&[&str], &str)] = &[
        (
            &["report", "examples/usage.jsonl", "--format", "text"],
            "report.txt",
        ),
        (
            &["report", "examples/usage.jsonl", "--format", "markdown"],
            "report.md",
        ),
        (
            &["report", "examples/usage.jsonl", "--format", "json"],
            "report.json",
        ),
        (
            &["report", "examples/usage.csv", "--format", "text"],
            "report-csv.txt",
        ),
        (
            &["models", "--pricing", "examples/pricing-custom.json"],
            "models-custom.txt",
        ),
    ];
    for (argv, filename) in cases {
        let out = run_cli(argv, &root);
        assert_eq!(out.status.code(), Some(0), "{filename}");
        let committed = fs::read_to_string(root.join("examples").join(filename)).unwrap();
        assert_eq!(
            stdout_text(&out),
            committed,
            "examples/{filename} is stale - run examples/run_demo.sh"
        );
    }
}

#[test]
fn test_jsonl_example_report_numbers() {
    let root = repo_root();
    let out = run_cli(
        &[
            "report",
            "examples/usage.jsonl",
            "--format",
            "json",
            "--output",
            "report-out.json",
        ],
        &root,
    );
    assert_eq!(out.status.code(), Some(0));
    let data = json::parse(&fs::read_to_string(root.join("report-out.json")).unwrap()).unwrap();
    let _ = fs::remove_file(root.join("report-out.json"));
    let inputs = data.get("inputs").unwrap();
    assert_eq!(inputs.get("records").unwrap(), &json::JsonValue::Int(238));
    assert_eq!(
        inputs.get("first_date").unwrap().as_str(),
        Some("2026-12-15")
    );
    assert_eq!(
        inputs.get("last_date").unwrap().as_str(),
        Some("2026-12-26")
    );
    assert_eq!(data.get("models").unwrap().as_array().unwrap().len(), 6);
    let summary = data.get("summary").unwrap();
    assert_eq!(
        summary.get("total_cost_usd").unwrap().as_f64(),
        Some(14.853854)
    );
    assert_eq!(
        summary.get("total_cache_savings_usd").unwrap().as_f64(),
        Some(3.080825)
    );
    assert_eq!(summary.get("spikes").unwrap(), &json::JsonValue::Int(1));
    let spikes = data.get("spikes").unwrap().as_array().unwrap();
    assert_eq!(spikes[0].get("date").unwrap().as_str(), Some("2026-12-22"));
    assert_eq!(data.get("warnings").unwrap().as_array().unwrap().len(), 0);
    let days = data.get("days").unwrap().as_array().unwrap();
    for day in days {
        let is_spike = day.get("is_spike").unwrap() == &json::JsonValue::Bool(true);
        assert_eq!(
            is_spike,
            day.get("date").unwrap().as_str() == Some("2026-12-22")
        );
    }
    let cached_sum: i64 = days
        .iter()
        .map(|d| d.get("cached_input_tokens").unwrap().as_f64().unwrap() as i64)
        .sum();
    assert_eq!(
        cached_sum,
        summary
            .get("cached_input_tokens")
            .unwrap()
            .as_f64()
            .unwrap() as i64
    );
}

#[test]
fn test_csv_example_report_numbers() {
    let root = repo_root();
    let out = run_cli(
        &[
            "report",
            "examples/usage.csv",
            "--format",
            "json",
            "--output",
            "report-csv-out.json",
        ],
        &root,
    );
    assert_eq!(out.status.code(), Some(0));
    let data = json::parse(&fs::read_to_string(root.join("report-csv-out.json")).unwrap()).unwrap();
    let _ = fs::remove_file(root.join("report-csv-out.json"));
    let inputs = data.get("inputs").unwrap();
    assert_eq!(inputs.get("records").unwrap(), &json::JsonValue::Int(16));
    assert_eq!(
        inputs.get("first_date").unwrap().as_str(),
        Some("2026-12-27")
    );
    assert_eq!(
        inputs.get("last_date").unwrap().as_str(),
        Some("2026-12-28")
    );
    assert_eq!(data.get("models").unwrap().as_array().unwrap().len(), 4);
    let summary = data.get("summary").unwrap();
    assert_eq!(summary.get("spikes").unwrap(), &json::JsonValue::Int(0));
    assert!(
        summary
            .get("cached_input_tokens")
            .unwrap()
            .as_f64()
            .unwrap()
            > 0.0
    );
}

#[test]
fn test_fail_over_on_example() {
    let root = repo_root();
    let out = run_cli(
        &["report", "examples/usage.jsonl", "--fail-over", "10"],
        &root,
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_text(&out).contains("exceeds --fail-over"));
}

#[test]
fn test_run_demo_script_is_executable_and_deterministic() {
    let root = repo_root();
    let script = root.join("examples/run_demo.sh");
    assert!(script.exists());
    let out = Command::new("bash")
        .arg(&script)
        .current_dir(&root)
        .env("LLM_COST_CALC_BIN", bin())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout_text(&out).contains("examples regenerated"));
}
