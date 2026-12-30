//! Usage-log parsing tests ported from the v0.1.0 pytest suite.

mod common;

use common::*;
use llm_cost_calc::parsing::load_usage;
use llm_cost_calc::pytext::normalise_path;

fn record_line(overrides: serde_like::Overrides) -> String {
    serde_like::record_line(overrides)
}

/// Tiny JSON-object builder so tests do not need serde.
mod serde_like {
    use llm_cost_calc::json::{dump_compact, obj_set, parse, JsonValue};

    pub type Overrides = Vec<(&'static str, String)>;

    pub fn record_line(overrides: Overrides) -> String {
        let base = vec![
            ("timestamp", "\"2026-12-20T10:00:00+09:00\"".to_string()),
            ("model", "\"gpt-5\"".to_string()),
            ("input_tokens", "1000".to_string()),
            ("cached_input_tokens", "200".to_string()),
            ("output_tokens", "300".to_string()),
        ];
        let mut obj: Vec<(String, JsonValue)> = base
            .into_iter()
            .map(|(k, v)| (k.to_string(), parse(&v).unwrap()))
            .collect();
        for (key, value_text) in overrides {
            obj_set(&mut obj, key, parse(&value_text).unwrap());
        }
        dump_compact(&JsonValue::Object(obj))
    }
}

fn write_usage(dir: &std::path::Path, name: &str, content: &str) -> String {
    let path = write_file(dir, name, content);
    path.to_str().unwrap().to_string()
}

#[test]
fn test_jsonl_canonical_record() {
    let dir = TempDir::new("parse_canonical");
    let path = write_usage(dir.path(), "usage.jsonl", &(record_line(vec![]) + "\n"));
    let usage = load_usage(std::slice::from_ref(&path)).unwrap();
    assert_eq!(usage.records.len(), 1);
    let rec = &usage.records[0];
    assert_eq!(rec.date, "2026-12-20");
    assert_eq!(rec.model, "gpt-5");
    assert_eq!(rec.input_tokens, 1000);
    assert_eq!(rec.cached_input_tokens, 200);
    assert_eq!(rec.output_tokens, 300);
    assert_eq!(rec.line, 1);
    assert_eq!(rec.source, normalise_path(&path));
    assert_eq!(usage.files, vec![normalise_path(&path)]);
}

#[test]
fn test_jsonl_aliases_and_extra_fields() {
    let dir = TempDir::new("parse_aliases");
    let line = r#"{"ts": "2026-12-21", "model_name": " claude-sonnet-4-5 ", "prompt_tokens": "12,000", "cache_read_input_tokens": 4000, "completion_tokens": 500.0, "request_id": "abc", "metadata": {"ignored": true}}"#;
    let path = write_usage(dir.path(), "aliases.jsonl", &format!("\n{line}\n\n"));
    let rec = &load_usage(&[path]).unwrap().records[0];
    assert_eq!(rec.date, "2026-12-21");
    assert_eq!(rec.timestamp, "2026-12-21");
    assert_eq!(rec.model, "claude-sonnet-4-5");
    assert_eq!(rec.input_tokens, 12000);
    assert_eq!(rec.cached_input_tokens, 4000);
    assert_eq!(rec.output_tokens, 500);
    assert_eq!(rec.line, 2);
}

#[test]
fn test_jsonl_missing_cached_defaults_to_zero() {
    let dir = TempDir::new("parse_cached_default");
    let line = r#"{"timestamp": "2026-12-21T00:00:00Z", "model": "o3", "input": 10, "output": 5}"#;
    let path = write_usage(dir.path(), "a.jsonl", line);
    let rec = &load_usage(&[path]).unwrap().records[0];
    assert_eq!(rec.cached_input_tokens, 0);
    assert_eq!(rec.timestamp, "2026-12-21T00:00:00Z");
}

#[test]
fn test_timestamp_variants() {
    let dir = TempDir::new("parse_ts");
    let cases: &[(&str, &str)] = &[
        ("2026-12-20", "2026-12-20"),
        ("2026-12-20 09:30:00", "2026-12-20"),
        ("2026-12-20T23:59:59+09:00", "2026-12-20"),
        ("2026-12-20T23:59:59Z", "2026-12-20"),
        ("2026-12-20T23:59:59.123456-05:00", "2026-12-20"),
        ("2026-12-20T10:30:05 +09:00", "2026-12-20"),
        ("2026-12-20T1030", "2026-12-20"),
        ("2026-12-20t10:30", "2026-12-20"),
        ("2026-12-20T10:30:05z", "2026-12-20"),
    ];
    for (i, (ts, expected)) in cases.iter().enumerate() {
        let path = write_usage(
            dir.path(),
            &format!("t{i}.jsonl"),
            &record_line(vec![("timestamp", format!("\"{ts}\""))]),
        );
        let usage = load_usage(&[path]).unwrap();
        assert_eq!(usage.records[0].date, *expected, "{ts}");
    }
}

#[test]
fn test_jsonl_invalid_values() {
    let dir = TempDir::new("parse_invalid");
    let cases: Vec<(Vec<(&'static str, String)>, &str)> = vec![
        (vec![("input_tokens", "-1".to_string())], ">= 0"),
        (
            vec![("output_tokens", "\"abc\"".to_string())],
            "must be an integer",
        ),
        (vec![("input_tokens", "true".to_string())], "boolean"),
        (
            vec![("input_tokens", "1.5".to_string())],
            "must be an integer",
        ),
        (
            vec![("cached_input_tokens", "2000".to_string())],
            "exceeds input_tokens",
        ),
        (
            vec![("timestamp", "\"20-12-2026\"".to_string())],
            "YYYY-MM-DD",
        ),
        (
            vec![("timestamp", "\"2026-02-30\"".to_string())],
            "invalid calendar date",
        ),
        (
            vec![("timestamp", "\"2026-12-20T25:00:00\"".to_string())],
            "invalid timestamp",
        ),
        (
            vec![("model", "\"\"".to_string())],
            "missing required field(s): model",
        ),
        (vec![("model", "123".to_string())], "non-empty string"),
    ];
    for (i, (overrides, fragment)) in cases.into_iter().enumerate() {
        let path = write_usage(
            dir.path(),
            &format!("bad{i}.jsonl"),
            &record_line(overrides),
        );
        let err = load_usage(&[path]).unwrap_err().to_string();
        assert!(err.contains(fragment), "{i}: {err}");
        assert!(err.contains(":1:"), "{i}: {err}");
    }
}

#[test]
fn test_jsonl_missing_required_fields_lists_names() {
    let dir = TempDir::new("parse_missing_fields");
    let path = write_usage(
        dir.path(),
        "bad.jsonl",
        r#"{"timestamp": "2026-12-20", "model": "gpt-5"}"#,
    );
    let err = load_usage(&[path]).unwrap_err().to_string();
    assert!(err.contains("input_tokens"));
    assert!(err.contains("output_tokens"));
    assert!(err.contains(
        "accepted aliases: input_tokens=['input_tokens', 'prompt_tokens', 'input', 'prompt']"
    ));
}

#[test]
fn test_jsonl_invalid_json_reports_line() {
    let dir = TempDir::new("parse_bad_json");
    let path = write_usage(
        dir.path(),
        "bad.jsonl",
        &format!("{}\n{{not json}}\n", record_line(vec![])),
    );
    let err = load_usage(&[path]).unwrap_err().to_string();
    assert!(err.contains(":2: invalid JSON"));
}

#[test]
fn test_jsonl_non_object_line() {
    let dir = TempDir::new("parse_non_object");
    let path = write_usage(dir.path(), "bad.jsonl", "[1, 2, 3]\n");
    let err = load_usage(&[path]).unwrap_err().to_string();
    assert!(err.contains("must be a JSON object"));
}

#[test]
fn test_ndjson_supported() {
    let dir = TempDir::new("parse_ndjson");
    let path = write_usage(dir.path(), "usage.ndjson", &(record_line(vec![]) + "\n"));
    assert_eq!(load_usage(&[path]).unwrap().records.len(), 1);
}

#[test]
fn test_csv_with_aliases_and_quoted_numbers() {
    let dir = TempDir::new("parse_csv");
    let content = "date,model,prompt_tokens,cached_tokens,completion_tokens,note\n\
        \"2026-12-27 09:00:00\",gpt-4.1,\"12,000\",3000,500,first\n\
        \n\
        \"2026-12-28 10:00:00\",claude-haiku-4-5,2000,,300,second\n";
    let path = write_usage(dir.path(), "usage.csv", content);
    let records = load_usage(&[path]).unwrap().records;
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].date, "2026-12-27");
    assert_eq!(records[0].input_tokens, 12000);
    assert_eq!(records[0].cached_input_tokens, 3000);
    assert_eq!(records[0].output_tokens, 500);
    assert_eq!(records[1].cached_input_tokens, 0);
    assert_eq!(records[1].line, 4);
}

#[test]
fn test_csv_errors() {
    let dir = TempDir::new("parse_csv_errors");
    let path = write_usage(
        dir.path(),
        "bad.csv",
        "date,model,prompt_tokens\n2026-12-27,gpt-4.1,100\n",
    );
    assert!(load_usage(&[path])
        .unwrap_err()
        .to_string()
        .contains("completion_tokens"));
    let path = write_usage(
        dir.path(),
        "cols.csv",
        "date,model,prompt_tokens,cached_tokens,completion_tokens\n2026-12-27,gpt-4.1,100,10\n",
    );
    assert!(load_usage(&[path])
        .unwrap_err()
        .to_string()
        .contains("expected 5 columns, got 4"));
    let path = write_usage(dir.path(), "empty.csv", "  \n");
    assert!(load_usage(&[path])
        .unwrap_err()
        .to_string()
        .contains("empty CSV"));
    let path = write_usage(dir.path(), "only_commas.csv", ",,\n,,\n");
    assert!(load_usage(&[path])
        .unwrap_err()
        .to_string()
        .contains("CSV file has no header row"));
}

#[test]
fn test_csv_crlf_and_multiline_are_normalised() {
    let dir = TempDir::new("parse_csv_crlf");
    let path = write_usage(
        dir.path(),
        "crlf.csv",
        "date,model,input_tokens,output_tokens\r\n2026-12-27,gpt-5,100,10\r\n",
    );
    let rec = &load_usage(&[path]).unwrap().records[0];
    assert_eq!(rec.date, "2026-12-27");
    let path = write_usage(
        dir.path(),
        "multi.csv",
        "date,model,input_tokens,output_tokens,note\n2026-12-27,gpt-5,100,10,\"line1\nline2\"\n2026-12-28,gpt-5,200,20,plain\n",
    );
    let records = load_usage(&[path]).unwrap().records;
    assert_eq!(records.len(), 2);
    assert_eq!(records[1].line, 4);
}

#[test]
fn test_json_array_input() {
    let dir = TempDir::new("parse_json_array");
    let data = r#"[{"timestamp": "2026-12-20", "model": "gpt-5", "input_tokens": 10, "output_tokens": 5}, {"timestamp": "2026-12-21", "model": "gpt-5", "input_tokens": 20, "output_tokens": 6}]"#;
    let path = write_usage(dir.path(), "usage.json", data);
    let records = load_usage(&[path]).unwrap().records;
    let lines: Vec<usize> = records.iter().map(|r| r.line).collect();
    assert_eq!(lines, vec![1, 2]);
    let dates: Vec<&str> = records.iter().map(|r| r.date.as_str()).collect();
    assert_eq!(dates, vec!["2026-12-20", "2026-12-21"]);
}

#[test]
fn test_json_records_wrapper() {
    let dir = TempDir::new("parse_json_records");
    let data = r#"{"records": [{"timestamp": "2026-12-20", "model": "gpt-5", "input_tokens": 10, "output_tokens": 5}]}"#;
    let path = write_usage(dir.path(), "usage.json", data);
    assert_eq!(load_usage(&[path]).unwrap().records.len(), 1);
}

#[test]
fn test_json_invalid_shapes() {
    let dir = TempDir::new("parse_json_bad");
    let path = write_usage(dir.path(), "bad.json", r#"{"foo": 1}"#);
    assert!(load_usage(&[path])
        .unwrap_err()
        .to_string()
        .contains("array of records"));
    let path = write_usage(dir.path(), "bad2.json", "[1, 2]");
    assert!(load_usage(&[path])
        .unwrap_err()
        .to_string()
        .contains("record #1"));
    let path = write_usage(dir.path(), "bad3.json", "{oops");
    let err = load_usage(&[path]).unwrap_err().to_string();
    assert!(err.contains("invalid JSON at line 1 column 2"));
}

#[test]
fn test_directory_recursive_collects_sorted_and_skips_noise() {
    let dir = TempDir::new("parse_dir");
    let logdir = dir.path().join("logs");
    write_file(
        &logdir,
        "b.jsonl",
        &record_line(vec![("timestamp", "\"2026-12-22\"".to_string())]),
    );
    write_file(
        &logdir,
        "nested/a.csv",
        "date,model,input_tokens,output_tokens\n2026-12-21,gpt-5,100,10\n",
    );
    write_file(&logdir, ".venv/skip.jsonl", &record_line(vec![]));
    write_file(&logdir, "__pycache__/skip.jsonl", &record_line(vec![]));
    write_file(&logdir, "notes.txt", "ignore me");
    let usage = load_usage(&[logdir.to_str().unwrap().to_string()]).unwrap();
    let dates: Vec<&str> = usage.records.iter().map(|r| r.date.as_str()).collect();
    assert_eq!(dates, vec!["2026-12-22", "2026-12-21"]);
    assert_eq!(usage.files.len(), 2);
    assert!(usage.files[0].ends_with("b.jsonl"));
    assert!(usage.files[1].ends_with("nested/a.csv"));
}

#[test]
fn test_directory_without_usage_files() {
    let dir = TempDir::new("parse_dir_empty");
    write_file(dir.path(), "readme.txt", "hi");
    let err = load_usage(&[dir.path().to_str().unwrap().to_string()]).unwrap_err();
    assert!(err.to_string().contains("no usage files"));
}

#[test]
fn test_multiple_inputs_and_missing_path() {
    let dir = TempDir::new("parse_multi");
    let a = write_usage(dir.path(), "a.jsonl", &record_line(vec![]));
    let b = write_usage(
        dir.path(),
        "b.jsonl",
        &record_line(vec![("timestamp", "\"2026-12-25\"".to_string())]),
    );
    let usage = load_usage(&[a.clone(), b]).unwrap();
    assert_eq!(usage.records.len(), 2);
    assert_eq!(usage.files.len(), 2);
    let missing = dir.path().join("nope.jsonl");
    let err = load_usage(&[a, missing.to_str().unwrap().to_string()]).unwrap_err();
    assert!(err.to_string().contains("input not found"));
}

#[test]
fn test_unsupported_suffix() {
    let dir = TempDir::new("parse_suffix");
    let path = write_usage(dir.path(), "usage.txt", "hello");
    assert!(load_usage(&[path])
        .unwrap_err()
        .to_string()
        .contains("unsupported file type"));
}

#[test]
fn test_empty_jsonl_yields_no_records_error() {
    let dir = TempDir::new("parse_empty");
    let path = write_usage(dir.path(), "empty.jsonl", "\n\n");
    assert!(load_usage(&[path])
        .unwrap_err()
        .to_string()
        .contains("no usage records"));
}

#[test]
fn test_bom_and_invalid_utf8_and_bigint() {
    let dir = TempDir::new("parse_bom");
    let path = write_usage(
        dir.path(),
        "bom.jsonl",
        &format!("\u{feff}{}\n", record_line(vec![])),
    );
    assert_eq!(load_usage(&[path]).unwrap().records.len(), 1);
    let bad = write_bytes(
        dir.path(),
        "latin1.jsonl",
        b"{\"timestamp\": \"2026-12-20\", \"model\": \"gpt-5 \xff\", \"input_tokens\": 1, \"output_tokens\": 2}\n",
    );
    assert!(load_usage(&[bad.to_str().unwrap().to_string()])
        .unwrap_err()
        .to_string()
        .contains("not valid UTF-8"));
    let big = write_usage(
        dir.path(),
        "big.jsonl",
        "{\"timestamp\": \"2026-12-20\", \"model\": \"gpt-5\", \"input_tokens\": 123456789012345678901234567890, \"output_tokens\": 5}\n",
    );
    let rec = &load_usage(&[big]).unwrap().records[0];
    assert_eq!(rec.input_tokens, 123456789012345678901234567890_i128);
}

#[test]
fn test_alias_normalisation_and_first_wins() {
    let dir = TempDir::new("parse_norm");
    let path = write_usage(
        dir.path(),
        "n.jsonl",
        "{\"Date\": \"2026-12-22\", \"Model\": \"o3\", \"Prompt-Tokens\": 1, \"Completion Tokens\": 2}\n\
         {\"timestamp\": \"2026-12-22\", \"model\": \"o3\", \"input_tokens\": 1, \"input tokens\": 99, \"output_tokens\": 2}\n",
    );
    let records = load_usage(&[path]).unwrap().records;
    assert_eq!(records[0].input_tokens, 1);
    assert_eq!(records[0].output_tokens, 2);
    assert_eq!(records[1].input_tokens, 1);
}
