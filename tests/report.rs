//! Report aggregation, cache savings and spike detection tests (ported from pytest).

use llm_cost_calc::parsing::UsageRecord;
use llm_cost_calc::pricing::{builtin_pricing, ModelPrice, PricingTable};
use llm_cost_calc::report::{build_report, Report};

fn rec(
    date: &str,
    model: &str,
    input_tokens: i128,
    cached: i128,
    output_tokens: i128,
    line: usize,
) -> UsageRecord {
    UsageRecord {
        timestamp: format!("{date}T10:00:00+09:00"),
        date: date.to_string(),
        model: model.to_string(),
        input_tokens,
        cached_input_tokens: cached,
        output_tokens,
        source: "test.jsonl".to_string(),
        line,
    }
}

fn r(
    date: &str,
    model: &str,
    input_tokens: i128,
    cached: i128,
    output_tokens: i128,
) -> UsageRecord {
    rec(date, model, input_tokens, cached, output_tokens, 1)
}

fn flat_pricing() -> PricingTable {
    PricingTable::empty(
        vec![("m-a".to_string(), ModelPrice::new(10.0, 1.0, 20.0, "test"))],
        "2026-12-29",
    )
}

fn build(records: &[UsageRecord], pricing: &PricingTable) -> Report {
    build_report(records, pricing, &["x".to_string()], 2.0, 7, 2)
}

fn build_with(
    records: &[UsageRecord],
    pricing: &PricingTable,
    factor: f64,
    window: i64,
    min_history: i64,
) -> Report {
    build_report(
        records,
        pricing,
        &["x".to_string()],
        factor,
        window,
        min_history,
    )
}

fn approx(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} != {b}");
}

#[test]
fn test_per_model_aggregation_and_totals() {
    let records = vec![
        r("2026-12-01", "m-a", 1_000_000, 200_000, 100_000),
        r("2026-12-02", "m-a", 500_000, 0, 100_000),
    ];
    let report = build(&records, &flat_pricing());
    assert_eq!(report.record_count, 2);
    assert_eq!(report.models.len(), 1);
    let row = &report.models[0];
    assert_eq!(row.model, "m-a");
    assert_eq!(row.pricing_key.as_deref(), Some("m-a"));
    assert_eq!(row.provider, "test");
    assert!(row.priced);
    assert_eq!(row.records, 2);
    assert_eq!(row.input_tokens, 1_500_000);
    assert_eq!(row.cached_input_tokens, 200_000);
    assert_eq!(row.output_tokens, 200_000);
    approx(row.cost_usd, 17.2);
    approx(row.cache_savings_usd, 0.2 * 9.0);
    approx(row.cache_hit_rate(), 200_000.0 / 1_500_000.0);
    approx(report.total_cost_usd, 17.2);
    approx(report.total_cache_savings_usd, 1.8);
    approx(report.cost_without_cache_usd, 19.0);
    assert_eq!(report.input_tokens, 1_500_000);
    assert_eq!(report.cached_input_tokens, 200_000);
    assert_eq!(report.output_tokens, 200_000);
    approx(report.cache_hit_rate(), 200_000.0 / 1_500_000.0);
    assert_eq!(report.first_date, "2026-12-01");
    assert_eq!(report.last_date, "2026-12-02");
    assert_eq!(report.days.len(), 2);
    approx(report.days[0].cost_usd, 10.2);
    approx(report.days[1].cost_usd, 7.0);
    assert!(report.spikes.is_empty());
    assert!(report.warnings.is_empty());
}

#[test]
fn test_models_sorted_by_cost_then_name() {
    let pricing = PricingTable::empty(
        vec![
            (
                "cheap".to_string(),
                ModelPrice::new(1.0, 1.0, 1.0, "custom"),
            ),
            (
                "pricey".to_string(),
                ModelPrice::new(10.0, 10.0, 10.0, "custom"),
            ),
            (
                "equal-b".to_string(),
                ModelPrice::new(5.0, 5.0, 5.0, "custom"),
            ),
            (
                "equal-a".to_string(),
                ModelPrice::new(5.0, 5.0, 5.0, "custom"),
            ),
        ],
        "2026-12-29",
    );
    let records = vec![
        r("2026-12-01", "cheap", 1000, 0, 0),
        r("2026-12-01", "pricey", 1000, 0, 0),
        r("2026-12-01", "equal-b", 1000, 0, 0),
        r("2026-12-01", "equal-a", 1000, 0, 0),
    ];
    let report = build(&records, &pricing);
    let names: Vec<&str> = report.models.iter().map(|m| m.model.as_str()).collect();
    assert_eq!(names, vec!["pricey", "equal-a", "equal-b", "cheap"]);
}

#[test]
fn test_unknown_model_warns_and_costs_zero() {
    let records = vec![
        rec("2026-12-01", "m-a", 1_000_000, 0, 0, 3),
        rec("2026-12-01", "mystery-1", 1_000_000, 100_000, 500_000, 7),
        rec("2026-12-02", "mystery-1", 1_000_000, 0, 0, 9),
    ];
    let report = build(&records, &flat_pricing());
    assert_eq!(report.warnings.len(), 1);
    let warning = &report.warnings[0];
    assert_eq!(warning.code, "unknown-model");
    assert!(warning.message.contains("mystery-1"));
    assert!(warning.message.contains("2 record(s)"));
    assert_eq!(warning.source.as_deref(), Some("test.jsonl"));
    assert_eq!(warning.line, Some(7));
    let row = report
        .models
        .iter()
        .find(|m| m.model == "mystery-1")
        .unwrap();
    assert!(!row.priced);
    assert_eq!(row.pricing_key, None);
    assert_eq!(row.provider, "");
    assert_eq!(row.cost_usd, 0.0);
    assert_eq!(row.cache_savings_usd, 0.0);
    assert_eq!(row.input_tokens, 2_000_000);
    approx(report.total_cost_usd, 10.0);
    assert_eq!(report.input_tokens, 3_000_000);
}

#[test]
fn test_prefix_dated_model_uses_prefix_price() {
    let records = vec![r("2026-12-01", "m-a-2026-01-01", 1_000_000, 0, 0)];
    let report = build(&records, &flat_pricing());
    let row = &report.models[0];
    assert_eq!(row.model, "m-a-2026-01-01");
    assert_eq!(row.pricing_key.as_deref(), Some("m-a"));
    assert!(row.priced);
    approx(row.cost_usd, 10.0);
}

fn make_daily(costs: &[f64]) -> Vec<UsageRecord> {
    costs
        .iter()
        .enumerate()
        .map(|(i, cost)| {
            let tokens = (cost / 10.0 * 1_000_000.0).round() as i128;
            r(&format!("2026-12-{:02}", i + 1), "m-a", tokens, 0, 0)
        })
        .collect()
}

#[test]
fn test_spike_detection_with_median_baseline() {
    let records = make_daily(&[10.0, 10.0, 10.0, 50.0, 10.0]);
    let report = build(&records, &flat_pricing());
    let day = |d: &str| report.days.iter().find(|x| x.date == d).unwrap();
    assert_eq!(day("2026-12-01").baseline_usd, None);
    assert_eq!(day("2026-12-02").baseline_usd, None);
    approx(day("2026-12-03").baseline_usd.unwrap(), 10.0);
    assert!(!day("2026-12-03").is_spike);
    let spike_day = day("2026-12-04");
    assert!(spike_day.is_spike);
    approx(spike_day.baseline_usd.unwrap(), 10.0);
    approx(spike_day.ratio.unwrap(), 5.0);
    assert_eq!(report.spikes.len(), 1);
    let spike = &report.spikes[0];
    assert_eq!(spike.date, "2026-12-04");
    approx(spike.cost_usd, 50.0);
    approx(spike.baseline_usd, 10.0);
    approx(spike.ratio, 5.0);
    approx(spike.excess_usd, 40.0);
    approx(report.total_excess_usd, 40.0);
    approx(day("2026-12-05").baseline_usd.unwrap(), 10.0);
    assert!(!day("2026-12-05").is_spike);
}

#[test]
fn test_spike_threshold_boundary_is_inclusive() {
    let records = make_daily(&[10.0, 10.0, 20.0]);
    let report = build(&records, &flat_pricing());
    assert!(report.days.last().unwrap().is_spike);
    approx(report.days.last().unwrap().ratio.unwrap(), 2.0);
    let higher = build_with(&records, &flat_pricing(), 2.01, 7, 2);
    assert!(!higher.days.last().unwrap().is_spike);
    assert!(higher.spikes.is_empty());
}

#[test]
fn test_min_history_prevents_early_flags() {
    let records = make_daily(&[10.0, 100.0]);
    let report = build(&records, &flat_pricing());
    assert_eq!(report.days[1].baseline_usd, None);
    assert!(!report.days[1].is_spike);
    let one = build_with(&records, &flat_pricing(), 2.0, 7, 1);
    approx(one.days[1].baseline_usd.unwrap(), 10.0);
    assert!(one.days[1].is_spike);
}

#[test]
fn test_window_days_limits_history() {
    let records = make_daily(&[100.0, 10.0, 10.0, 10.0, 15.0]);
    let narrow = build_with(&records, &flat_pricing(), 1.4, 3, 2);
    let wide = build_with(&records, &flat_pricing(), 1.4, 7, 2);
    assert!(narrow.days.last().unwrap().is_spike);
    approx(wide.days.last().unwrap().baseline_usd.unwrap(), 10.0);
    approx(narrow.days.last().unwrap().baseline_usd.unwrap(), 10.0);
    let tiny = build_with(&records, &flat_pricing(), 1.4, 2, 2);
    approx(tiny.days[2].baseline_usd.unwrap(), 55.0);
    assert!(!tiny.days[2].is_spike);
}

#[test]
fn test_zero_cost_baseline_never_spikes() {
    let records = vec![
        r("2026-12-01", "mystery", 1000, 0, 10),
        r("2026-12-02", "mystery", 1000, 0, 10),
        r("2026-12-03", "mystery", 1000, 0, 10),
    ];
    let report = build(&records, &flat_pricing());
    for day in &report.days {
        assert!(!day.is_spike);
        assert_eq!(day.baseline_usd, None);
        assert_eq!(day.ratio, None);
    }
    assert!(report.spikes.is_empty());
}

#[test]
fn test_days_sorted_and_aggregated_across_models() {
    let records = vec![
        r("2026-12-03", "m-a", 1_000_000, 0, 0),
        r("2026-12-01", "m-a", 1_000_000, 0, 0),
        r("2026-12-01", "unknown-x", 50, 0, 5),
        r("2026-12-02", "m-a", 500_000, 100_000, 0),
    ];
    let report = build(&records, &flat_pricing());
    let dates: Vec<&str> = report.days.iter().map(|d| d.date.as_str()).collect();
    assert_eq!(dates, vec!["2026-12-01", "2026-12-02", "2026-12-03"]);
    assert_eq!(report.days[0].records, 2);
    assert_eq!(report.days[0].input_tokens, 1_000_050);
    approx(report.days[1].cost_usd, 4.1);
}

#[test]
fn test_builtin_pricing_report_smoke() {
    let records = vec![
        r("2026-12-01", "gpt-5", 1_000_000, 0, 200_000),
        r(
            "2026-12-01",
            "claude-sonnet-4-5-20250929",
            1_000_000,
            1_000_000,
            0,
        ),
    ];
    let report = build(&records, &builtin_pricing());
    assert_eq!(report.models.len(), 2);
    assert!(report.warnings.is_empty());
    let by_name = |n: &str| report.models.iter().find(|m| m.model == n).unwrap();
    approx(by_name("gpt-5").cost_usd, 1.25 + 2.0);
    approx(by_name("claude-sonnet-4-5-20250929").cost_usd, 0.30);
    approx(
        by_name("claude-sonnet-4-5-20250929").cache_savings_usd,
        2.70,
    );
    approx(report.cache_hit_rate(), 0.5);
}

#[test]
fn test_zero_tokens_and_zero_input_rate() {
    let records = vec![r("2026-12-01", "gpt-5", 0, 0, 0)];
    let report = build(&records, &builtin_pricing());
    assert_eq!(report.cache_hit_rate(), 0.0);
    assert_eq!(report.total_cost_usd, 0.0);
    assert_eq!(report.models[0].cache_hit_rate(), 0.0);
}
