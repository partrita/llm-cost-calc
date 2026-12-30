//! End-to-end CLI tests ported from the pytest suite (run the compiled binary).

mod common;

use common::*;
use llm_cost_calc::json;
use llm_cost_calc::VERSION;

fn write_usage(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let content = "{\"timestamp\": \"2026-12-01T10:00:00+09:00\", \"model\": \"gpt-5\", \"input_tokens\": 1000000, \"cached_input_tokens\": 0, \"output_tokens\": 100000}\n\
{\"timestamp\": \"2026-12-02T10:00:00+09:00\", \"model\": \"gpt-5\", \"input_tokens\": 1000000, \"cached_input_tokens\": 500000, \"output_tokens\": 100000}\n";
    write_file(dir, name, content)
}

#[test]
fn test_version_command() {
    let dir = TempDir::new("cli_version");
    let out = run_cli(&["version"], dir.path());
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdout_text(&out), format!("llm-cost-calc {VERSION}\n"));
}

#[test]
fn test_version_flag() {
    let dir = TempDir::new("cli_version_flag");
    let out = run_cli(&["--version"], dir.path());
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout_text(&out).contains(VERSION));
}

#[test]
fn test_help_exits_zero() {
    let dir = TempDir::new("cli_help");
    let out = run_cli(&["--help"], dir.path());
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    assert!(text.contains("report"));
    assert!(text.contains("models"));
    for sub in ["report", "models", "version"] {
        let out = run_cli(&[sub, "--help"], dir.path());
        assert_eq!(out.status.code(), Some(0), "{sub}");
    }
}

#[test]
fn test_no_arguments_is_usage_error() {
    let dir = TempDir::new("cli_no_args");
    let out = run_cli(&[], dir.path());
    assert_eq!(out.status.code(), Some(2));
    let err = stderr_text(&out);
    assert!(err.contains("the following arguments are required: COMMAND"));
    assert!(err.starts_with("usage: llm-cost-calc"));
    assert!(stdout_text(&out).is_empty());
}

#[test]
fn test_unknown_command_is_usage_error() {
    let dir = TempDir::new("cli_unknown");
    let out = run_cli(&["frobnicate"], dir.path());
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr_text(&out).contains(
        "argument COMMAND: invalid choice: 'frobnicate' (choose from report, models, version)"
    ));
}

#[test]
fn test_models_text_json_markdown() {
    let dir = TempDir::new("cli_models");
    let out = run_cli(&["models"], dir.path());
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    assert!(text.contains("gpt-5"));
    assert!(text.contains("gemini-2.5-pro"));
    assert!(text.contains("updated 2026-12-29"));

    let out = run_cli(&["models", "--format", "json"], dir.path());
    let data = json::parse(&stdout_text(&out)).unwrap();
    assert_eq!(data.get("tool").unwrap().as_str(), Some("llm-cost-calc"));
    let models = data.get("models").unwrap().as_array().unwrap();
    assert!(models
        .iter()
        .any(|m| m.get("model").unwrap().as_str() == Some("claude-opus-4-5")));

    let out = run_cli(&["models", "--format", "markdown"], dir.path());
    assert!(stdout_text(&out).starts_with("# llm-cost-calc pricing table"));
}

#[test]
fn test_models_custom_pricing_and_bad_pricing() {
    let dir = TempDir::new("cli_models_pricing");
    write_file(
        dir.path(),
        "pricing.json",
        r#"{"models": {"custom-model-x": {"input": 1, "output": 2}}}"#,
    );
    let out = run_cli(
        &["models", "--pricing", "pricing.json", "--format", "json"],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(0));
    let data = json::parse(&stdout_text(&out)).unwrap();
    let names: Vec<String> = data
        .get("models")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m.get("model").unwrap().as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"custom-model-x".to_string()));
    assert!(names.contains(&"gpt-5".to_string()));

    write_file(dir.path(), "bad.json", "{");
    let out = run_cli(&["models", "--pricing", "bad.json"], dir.path());
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_text(&out).contains("error"));
}

#[test]
fn test_report_text_stdout() {
    let dir = TempDir::new("cli_report_text");
    write_usage(dir.path(), "usage.jsonl");
    let out = run_cli(&["report", "usage.jsonl"], dir.path());
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    for needle in ["llm-cost-calc", "Summary", "gpt-5", "2026-12-01"] {
        assert!(text.contains(needle), "{needle}");
    }
    assert!(stderr_text(&out).is_empty());
}

#[test]
fn test_report_json_format_numbers() {
    let dir = TempDir::new("cli_report_json");
    write_usage(dir.path(), "usage.jsonl");
    let out = run_cli(&["report", "usage.jsonl", "--format", "json"], dir.path());
    assert_eq!(out.status.code(), Some(0));
    let data = json::parse(&stdout_text(&out)).unwrap();
    assert_eq!(
        data.get("inputs").unwrap().get("records").unwrap(),
        &json::JsonValue::Int(2)
    );
    let summary = data.get("summary").unwrap();
    assert_eq!(
        summary.get("total_cost_usd").unwrap().as_f64(),
        Some(3.9375)
    );
    assert_eq!(
        summary.get("total_cache_savings_usd").unwrap().as_f64(),
        Some(0.5625)
    );
}

#[test]
fn test_report_markdown_format() {
    let dir = TempDir::new("cli_report_md");
    write_usage(dir.path(), "usage.jsonl");
    let out = run_cli(
        &["report", "usage.jsonl", "--format", "markdown"],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    assert!(text.contains("# llm-cost-calc report"));
    assert!(text.contains("| Total cost (USD) |"));
}

#[test]
fn test_report_output_file_and_unwritable() {
    let dir = TempDir::new("cli_report_output");
    write_usage(dir.path(), "usage.jsonl");
    std::fs::create_dir_all(dir.path().join("out")).unwrap();
    let out = run_cli(
        &[
            "report",
            "usage.jsonl",
            "--format",
            "markdown",
            "--output",
            "out/report.md",
        ],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout_text(&out).is_empty());
    assert!(stderr_text(&out).contains("wrote markdown report"));
    let written = std::fs::read_to_string(dir.path().join("out/report.md")).unwrap();
    assert!(written.starts_with("# llm-cost-calc report"));

    let out = run_cli(
        &[
            "report",
            "usage.jsonl",
            "--output",
            "missing-dir/report.txt",
        ],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr_text(&out).contains("cannot write"));
}

#[test]
fn test_report_directory_input() {
    let dir = TempDir::new("cli_report_dir");
    std::fs::create_dir_all(dir.path().join("logs")).unwrap();
    write_usage(&dir.path().join("logs"), "a.jsonl");
    let out = run_cli(&["report", "logs", "--format", "json"], dir.path());
    assert_eq!(out.status.code(), Some(0));
    let data = json::parse(&stdout_text(&out)).unwrap();
    let inputs = data.get("inputs").unwrap();
    assert_eq!(inputs.get("records").unwrap(), &json::JsonValue::Int(2));
    assert_eq!(inputs.get("files").unwrap().as_array().unwrap().len(), 1);
}

#[test]
fn test_fail_over_threshold() {
    let dir = TempDir::new("cli_failover");
    write_usage(dir.path(), "usage.jsonl");
    let out = run_cli(&["report", "usage.jsonl", "--fail-over", "2"], dir.path());
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_text(&out).contains("exceeds --fail-over"));
    assert!(stdout_text(&out).contains("Summary"));

    let out = run_cli(
        &["report", "usage.jsonl", "--fail-over", "3.9375"],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(stderr_text(&out).is_empty());

    let out = run_cli(&["report", "usage.jsonl", "--fail-over", "10"], dir.path());
    assert_eq!(out.status.code(), Some(0));
    assert!(stderr_text(&out).is_empty());
}

#[test]
fn test_report_custom_pricing() {
    let dir = TempDir::new("cli_custom_pricing");
    write_usage(dir.path(), "usage.jsonl");
    write_file(
        dir.path(),
        "pricing.json",
        r#"{"mode": "replace", "models": {"gpt-5": {"input": 10, "cached_input": 1, "output": 20}}}"#,
    );
    let out = run_cli(
        &[
            "report",
            "usage.jsonl",
            "--pricing",
            "pricing.json",
            "--format",
            "json",
        ],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(0));
    let data = json::parse(&stdout_text(&out)).unwrap();
    assert_eq!(
        data.get("summary")
            .unwrap()
            .get("total_cost_usd")
            .unwrap()
            .as_f64(),
        Some(19.5)
    );
    assert_eq!(
        data.get("pricing").unwrap().get("source").unwrap().as_str(),
        Some("pricing.json")
    );
}

#[test]
fn test_report_spike_flags_cli() {
    let dir = TempDir::new("cli_spikes");
    write_usage(dir.path(), "usage.jsonl");
    let out = run_cli(
        &[
            "report",
            "usage.jsonl",
            "--format",
            "json",
            "--spike-factor",
            "1.2",
            "--min-history",
            "1",
        ],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(0));
    let data = json::parse(&stdout_text(&out)).unwrap();
    assert_eq!(
        data.get("summary").unwrap().get("spikes").unwrap(),
        &json::JsonValue::Int(0)
    );

    write_file(
        dir.path(),
        "spike.jsonl",
        "{\"timestamp\": \"2026-12-01\", \"model\": \"gpt-5\", \"input_tokens\": 100000, \"output_tokens\": 0}\n\
{\"timestamp\": \"2026-12-02\", \"model\": \"gpt-5\", \"input_tokens\": 100000, \"output_tokens\": 0}\n\
{\"timestamp\": \"2026-12-03\", \"model\": \"gpt-5\", \"input_tokens\": 500000, \"output_tokens\": 0}\n",
    );
    let out = run_cli(
        &[
            "report",
            "spike.jsonl",
            "--format",
            "json",
            "--min-history",
            "2",
        ],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(0));
    let data = json::parse(&stdout_text(&out)).unwrap();
    assert_eq!(
        data.get("summary").unwrap().get("spikes").unwrap(),
        &json::JsonValue::Int(1)
    );
    assert_eq!(
        data.get("spikes").unwrap().as_array().unwrap()[0]
            .get("date")
            .unwrap()
            .as_str(),
        Some("2026-12-03")
    );
}

#[test]
fn test_invalid_option_values_exit_2() {
    let dir = TempDir::new("cli_invalid_options");
    write_usage(dir.path(), "usage.jsonl");
    let extras: &[&[&str]] = &[
        &["--spike-factor", "1.0"],
        &["--spike-factor", "0.5"],
        &["--spike-factor", "nan"],
        &["--spike-factor", "inf"],
        &["--window-days", "0"],
        &["--min-history", "0"],
        &["--window-days", "3", "--min-history", "5"],
        &["--fail-over", "-1"],
        &["--fail-over", "nan"],
        &["--format", "yaml"],
        &["--spike-factor", "abc"],
        &["--window-days", "1.5"],
    ];
    for extra in extras {
        let mut args = vec!["report", "usage.jsonl"];
        args.extend_from_slice(extra);
        let out = run_cli(&args, dir.path());
        assert_eq!(out.status.code(), Some(2), "{extra:?}");
        assert!(stderr_text(&out).contains("error"), "{extra:?}");
    }
}

#[test]
fn test_report_input_errors_exit_1() {
    let dir = TempDir::new("cli_input_errors");
    let out = run_cli(&["report", "missing.jsonl"], dir.path());
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_text(&out).contains("input not found"));

    write_file(dir.path(), "bad.jsonl", "{broken\n");
    let out = run_cli(&["report", "bad.jsonl"], dir.path());
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_text(&out).contains("invalid JSON"));

    write_file(dir.path(), "usage.txt", "x");
    let out = run_cli(&["report", "usage.txt"], dir.path());
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_text(&out).contains("unsupported file type"));
}

#[test]
fn test_report_bad_pricing_exit_1() {
    let dir = TempDir::new("cli_bad_pricing");
    write_usage(dir.path(), "usage.jsonl");
    write_file(
        dir.path(),
        "pricing.json",
        r#"{"models": {"x": {"input": 1}}}"#,
    );
    let out = run_cli(
        &["report", "usage.jsonl", "--pricing", "pricing.json"],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_text(&out).contains("output"));
}

#[test]
fn test_unknown_model_warning_still_exit_0() {
    let dir = TempDir::new("cli_unknown_model");
    write_file(
        dir.path(),
        "u.jsonl",
        "{\"timestamp\": \"2026-12-01\", \"model\": \"mystery\", \"input_tokens\": 1000, \"output_tokens\": 10}\n",
    );
    let out = run_cli(&["report", "u.jsonl", "--format", "json"], dir.path());
    assert_eq!(out.status.code(), Some(0));
    let data = json::parse(&stdout_text(&out)).unwrap();
    let warnings = data.get("warnings").unwrap().as_array().unwrap();
    assert_eq!(
        warnings[0].get("code").unwrap().as_str(),
        Some("unknown-model")
    );
}

#[test]
fn test_argparse_errors_exit_2() {
    let dir = TempDir::new("cli_argparse");
    write_usage(dir.path(), "usage.jsonl");
    let cases: &[(&[&str], &str)] = &[
        (
            &["report"],
            "the following arguments are required: FILE_OR_DIR",
        ),
        (
            &["report", "usage.jsonl", "--bogus"],
            "unrecognized arguments: --bogus",
        ),
        (
            &["report", "usage.jsonl", "--format"],
            "argument --format: expected one argument",
        ),
        (
            &["report", "usage.jsonl", "--spike-factor"],
            "argument --spike-factor: expected one argument",
        ),
        (
            &["report", "usage.jsonl", "-o"],
            "argument -o/--output: expected one argument",
        ),
        (&["models", "extra"], "unrecognized arguments: extra"),
        (&["version", "x"], "unrecognized arguments: x"),
        (
            &["--help=1"],
            "argument -h/--help: ignored explicit argument '1'",
        ),
    ];
    for (args, fragment) in cases {
        let out = run_cli(args, dir.path());
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(
            stderr_text(&out).contains(fragment),
            "{args:?} -> {}",
            stderr_text(&out)
        );
    }
}

#[test]
fn test_short_option_attached_values() {
    let dir = TempDir::new("cli_short_o");
    write_usage(dir.path(), "usage.jsonl");
    for arg in ["-oout1.txt", "-o=out2.txt", "--output=out3.txt"] {
        let out = run_cli(&["report", "usage.jsonl", arg], dir.path());
        assert_eq!(out.status.code(), Some(0), "{arg}");
    }
    for name in ["out1.txt", "out2.txt", "out3.txt"] {
        assert!(dir.path().join(name).exists(), "{name}");
    }
}
