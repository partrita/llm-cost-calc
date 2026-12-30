//! Rendering tests: text, Markdown, JSON and the pricing table (ported from pytest).

use llm_cost_calc::json;
use llm_cost_calc::parsing::UsageRecord;
use llm_cost_calc::pricing::{builtin_pricing, ModelPrice, PricingTable};
use llm_cost_calc::render::{
    fmt_int, fmt_rate, fmt_usd, render_json, render_markdown, render_models_json,
    render_models_markdown, render_models_text, render_text, report_to_dict,
};
use llm_cost_calc::report::{build_report, Report};

fn rec(
    date: &str,
    model: &str,
    input_tokens: i128,
    cached: i128,
    output_tokens: i128,
) -> UsageRecord {
    UsageRecord {
        timestamp: format!("{date}T10:00:00+09:00"),
        date: date.to_string(),
        model: model.to_string(),
        input_tokens,
        cached_input_tokens: cached,
        output_tokens,
        source: "synthetic.jsonl".to_string(),
        line: 1,
    }
}

fn sample_report(with_warning: bool, with_spike: bool) -> Report {
    let pricing = PricingTable::empty(
        vec![("m-a".to_string(), ModelPrice::new(10.0, 1.0, 20.0, "test"))],
        "2026-12-29",
    );
    let mut records = vec![
        rec("2026-12-01", "m-a", 1_000_000, 200_000, 100_000),
        rec("2026-12-02", "m-a", 1_000_000, 0, 100_000),
        rec("2026-12-03", "m-a", 1_000_000, 500_000, 100_000),
    ];
    if with_spike {
        records.push(rec("2026-12-04", "m-a", 8_000_000, 0, 100_000));
    }
    if with_warning {
        records.push(rec("2026-12-05", "mystery-1", 1000, 0, 100));
    }
    build_report(
        &records,
        &pricing,
        &["synthetic.jsonl".to_string()],
        2.0,
        7,
        2,
    )
}

#[test]
fn test_report_to_dict_structure() {
    let report = sample_report(true, true);
    let data = report_to_dict(&report);
    assert_eq!(data.get("tool").unwrap().as_str(), Some("llm-cost-calc"));
    assert_eq!(
        data.get("version").unwrap().as_str(),
        Some(report.version.as_str())
    );
    assert_eq!(
        data.get("pricing").unwrap().get("source").unwrap().as_str(),
        Some("builtin")
    );
    assert_eq!(
        data.get("pricing")
            .unwrap()
            .get("updated_at")
            .unwrap()
            .as_str(),
        Some("2026-12-29")
    );
    let inputs = data.get("inputs").unwrap();
    assert_eq!(inputs.get("files").unwrap().as_array().unwrap().len(), 1);
    assert_eq!(inputs.get("records").unwrap(), &json::JsonValue::Int(5));
    assert_eq!(
        inputs.get("first_date").unwrap().as_str(),
        Some("2026-12-01")
    );
    assert_eq!(
        inputs.get("last_date").unwrap().as_str(),
        Some("2026-12-05")
    );
    let options = data.get("options").unwrap();
    assert_eq!(options.get("spike_factor").unwrap().as_f64(), Some(2.0));
    assert_eq!(
        options.get("window_days").unwrap(),
        &json::JsonValue::Int(7)
    );
    assert_eq!(
        options.get("min_history").unwrap(),
        &json::JsonValue::Int(2)
    );
    let summary = data.get("summary").unwrap();
    assert_eq!(summary.get("models").unwrap(), &json::JsonValue::Int(2));
    assert_eq!(summary.get("days").unwrap(), &json::JsonValue::Int(5));
    assert_eq!(summary.get("spikes").unwrap(), &json::JsonValue::Int(1));
    assert_eq!(
        summary.get("input_tokens").unwrap(),
        &json::JsonValue::Int(11_001_000)
    );
    let models = data.get("models").unwrap().as_array().unwrap();
    assert_eq!(models[0].get("model").unwrap().as_str(), Some("m-a"));
    assert_eq!(models[0].get("pricing_key").unwrap().as_str(), Some("m-a"));
    assert_eq!(
        models[0].get("priced").unwrap(),
        &json::JsonValue::Bool(true)
    );
    assert_eq!(
        models[1].get("priced").unwrap(),
        &json::JsonValue::Bool(false)
    );
    assert_eq!(
        models[1].get("pricing_key").unwrap(),
        &json::JsonValue::Null
    );
    let spikes = data.get("spikes").unwrap().as_array().unwrap();
    assert_eq!(spikes[0].get("date").unwrap().as_str(), Some("2026-12-04"));
    let days = data.get("days").unwrap().as_array().unwrap();
    assert_eq!(
        days[3].get("is_spike").unwrap(),
        &json::JsonValue::Bool(true)
    );
    let warnings = data.get("warnings").unwrap().as_array().unwrap();
    assert_eq!(
        warnings[0].get("code").unwrap().as_str(),
        Some("unknown-model")
    );
    assert_eq!(warnings[0].get("line").unwrap(), &json::JsonValue::Int(1));
}

#[test]
fn test_render_json_is_valid_deterministic_json() {
    let report = sample_report(false, true);
    let first = render_json(&report);
    let second = render_json(&report);
    assert_eq!(first, second);
    assert!(first.ends_with('\n'));
    let parsed = json::parse(&first).unwrap();
    assert_eq!(parsed, report_to_dict(&report));
}

#[test]
fn test_render_text_contains_summary_and_tables() {
    let report = sample_report(true, true);
    let text = render_text(&report);
    assert!(text.starts_with(&format!(
        "llm-cost-calc {} · 1 file(s) · 5 record(s) · 2026-12-01 → 2026-12-05",
        report.version
    )));
    for needle in [
        "Summary",
        "Total cost",
        "Cache savings",
        "Models (2)",
        "m-a",
        "mystery-1",
        "Daily cost (5 day(s))",
        "SPIKE",
        "Spikes (>= 2x",
        "Warnings (1)",
        "[unknown-model] synthetic.jsonl:1:",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
    assert!(text.ends_with('\n'));
}

#[test]
fn test_render_text_without_spikes_or_warnings() {
    let pricing = PricingTable::empty(
        vec![("m-a".to_string(), ModelPrice::new(1.0, 1.0, 1.0, "custom"))],
        "2026-12-29",
    );
    let report = build_report(
        &[rec("2026-12-01", "m-a", 1000, 0, 100)],
        &pricing,
        &["x.jsonl".to_string()],
        2.0,
        7,
        2,
    );
    let text = render_text(&report);
    assert!(text.contains("Spikes (>= 2x"));
    assert!(text.contains("  none"));
    assert!(!text.contains("Warnings"));
    assert!(!text.contains("SPIKE"));
}

#[test]
fn test_render_markdown_sections() {
    let report = sample_report(true, true);
    let markdown = render_markdown(&report);
    assert!(markdown.starts_with("# llm-cost-calc report"));
    for needle in [
        "## Summary",
        "| Total cost (USD) |",
        "## Cost by model (2)",
        "## Daily cost (5 day(s))",
        "## Spikes",
        "| 2026-12-04 |",
        "## Warnings (1)",
        "**unknown-model**",
        "`synthetic.jsonl:1`",
    ] {
        assert!(markdown.contains(needle), "{needle}");
    }
    assert!(markdown.ends_with('\n'));
}

#[test]
fn test_render_markdown_without_spikes_or_warnings() {
    let pricing = PricingTable::empty(
        vec![("m-a".to_string(), ModelPrice::new(1.0, 1.0, 1.0, "custom"))],
        "2026-12-29",
    );
    let report = build_report(
        &[rec("2026-12-01", "m-a", 1000, 0, 100)],
        &pricing,
        &["x.jsonl".to_string()],
        2.0,
        7,
        2,
    );
    let markdown = render_markdown(&report);
    assert!(markdown.contains("No daily cost reaches the spike threshold."));
    assert!(!markdown.contains("## Warnings"));
}

#[test]
fn test_models_rendering() {
    let pricing = builtin_pricing();
    let text = render_models_text(&pricing);
    for needle in [
        "pricing: builtin",
        "MODEL",
        "INPUT $/1M",
        "gpt-5",
        "anthropic",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
    let markdown = render_models_markdown(&pricing);
    assert!(markdown.starts_with("# llm-cost-calc pricing table"));
    assert!(markdown.contains("| `gpt-5` | openai | 1.25 | 0.125 | 10.00 |"));
    let data = json::parse(&render_models_json(&pricing)).unwrap();
    assert_eq!(data.get("tool").unwrap().as_str(), Some("llm-cost-calc"));
    assert_eq!(
        data.get("pricing").unwrap().get("models").unwrap(),
        &json::JsonValue::Int(pricing.models.len() as i64)
    );
    let first = &data.get("models").unwrap().as_array().unwrap()[0];
    assert_eq!(
        first,
        &json::JsonValue::obj(vec![
            ("model", json::JsonValue::str("gpt-5")),
            ("provider", json::JsonValue::str("openai")),
            ("input_per_1m", json::JsonValue::Float(1.25)),
            ("cached_input_per_1m", json::JsonValue::Float(0.125)),
            ("output_per_1m", json::JsonValue::Float(10.0)),
        ])
    );
}

#[test]
fn test_number_formatters_match_python() {
    assert_eq!(fmt_int(7_666_644), "7,666,644");
    assert_eq!(fmt_int(-1_234), "-1,234");
    assert_eq!(fmt_int(0), "0");
    assert_eq!(fmt_usd(14.853854, 4), "14.8539");
    assert_eq!(fmt_usd(1234.5, 4), "1,234.5000");
    assert_eq!(fmt_usd(0.0, 4), "0.0000");
    assert_eq!(fmt_rate(1.25), "1.25");
    assert_eq!(fmt_rate(0.125), "0.125");
    assert_eq!(fmt_rate(10.0), "10.00");
    assert_eq!(fmt_rate(1.5), "1.50");
    assert_eq!(fmt_rate(0.01875), "0.01875");
}
