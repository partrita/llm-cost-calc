//! Pricing table and custom `--pricing` loader tests (ported from pytest).

mod common;

use common::*;
use llm_cost_calc::pricing::{
    builtin_pricing, load_pricing_file, ModelPrice, PricingTable, PRICING_NOTE, PRICING_UPDATED_AT,
};

fn write_pricing(dir: &std::path::Path, name: &str, payload: &str) -> String {
    write_file(dir, name, payload).to_str().unwrap().to_string()
}

#[test]
fn test_builtin_table_has_reference_metadata() {
    let table = builtin_pricing();
    assert_eq!(table.source, "builtin");
    assert_eq!(table.updated_at, PRICING_UPDATED_AT);
    assert_eq!(table.note, PRICING_NOTE);
    assert!(table.note.to_lowercase().contains("reference"));
    assert!(table.note.contains("--pricing"));
    assert!(table.models.len() >= 20);
    assert_eq!(table.models.len(), 25);
}

#[test]
fn test_builtin_models_cover_major_providers() {
    let table = builtin_pricing();
    let mut providers: Vec<&str> = table
        .models
        .iter()
        .map(|(_, p)| p.provider.as_str())
        .collect();
    providers.sort();
    providers.dedup();
    assert_eq!(providers, vec!["anthropic", "google", "openai"]);
    for name in ["gpt-5", "gpt-4o", "claude-sonnet-4-5", "gemini-2.5-pro"] {
        assert!(table.get(name).is_some(), "{name}");
    }
}

#[test]
fn test_builtin_prices_are_sane() {
    for (name, price) in &builtin_pricing().models {
        assert!(price.input >= 0.0, "{name}");
        assert!(price.output >= 0.0, "{name}");
        assert!(
            price.cached_input >= 0.0 && price.cached_input <= price.input,
            "{name}"
        );
    }
}

#[test]
fn test_builtin_returns_fresh_copy() {
    let mut first = builtin_pricing();
    first.models.retain(|(k, _)| k != "gpt-5");
    assert!(builtin_pricing().get("gpt-5").is_some());
}

#[test]
fn test_resolve_exact_casefold_prefix_and_unknown() {
    let table = builtin_pricing();
    let resolve = |m: &str| {
        let (key, kind) = table.resolve(m);
        (key, kind)
    };
    assert_eq!(resolve("gpt-5"), (Some("gpt-5".to_string()), Some("exact")));
    assert_eq!(
        resolve("GPT-5"),
        (Some("gpt-5".to_string()), Some("casefold"))
    );
    assert_eq!(
        resolve("gpt-5-2026-01-01"),
        (Some("gpt-5".to_string()), Some("prefix"))
    );
    assert_eq!(
        resolve("gpt-4o-mini-2024-07-18"),
        (Some("gpt-4o-mini".to_string()), Some("prefix"))
    );
    assert_eq!(
        resolve("claude-sonnet-4-5-20250929"),
        (Some("claude-sonnet-4-5".to_string()), Some("prefix"))
    );
    assert_eq!(
        resolve("claude-opus-4-5@20251101"),
        (Some("claude-opus-4-5".to_string()), Some("prefix"))
    );
    assert_eq!(
        resolve("o3-mini-2025-01-31"),
        (Some("o3-mini".to_string()), Some("prefix"))
    );
    assert_eq!(
        resolve("o3-deep-research"),
        (Some("o3".to_string()), Some("prefix"))
    );
    assert_eq!(resolve("totally-unknown-model"), (None, None));
    assert_eq!(resolve("gpt-50"), (None, None));
}

#[test]
fn test_resolve_prefers_longest_prefix() {
    let table = PricingTable::empty(
        vec![
            (
                "claude".to_string(),
                ModelPrice::new(1.0, 0.1, 2.0, "custom"),
            ),
            (
                "claude-sonnet".to_string(),
                ModelPrice::new(3.0, 0.3, 15.0, "custom"),
            ),
            (
                "claude-sonnet-4".to_string(),
                ModelPrice::new(4.0, 0.4, 16.0, "custom"),
            ),
        ],
        "2026-01-01",
    );
    assert_eq!(
        table.resolve("claude-sonnet-4-20260101"),
        (Some("claude-sonnet-4".to_string()), Some("prefix"))
    );
    assert_eq!(
        table.resolve("claude-sonnet-20260101"),
        (Some("claude-sonnet".to_string()), Some("prefix"))
    );
    assert_eq!(
        table.resolve("claude:latest"),
        (Some("claude".to_string()), Some("prefix"))
    );
}

#[test]
fn test_model_price_cost_and_savings() {
    let price = ModelPrice::new(2.5, 1.25, 10.0, "custom");
    assert!((price.cost(1_000_000, 0, 0) - 2.5).abs() < 1e-12);
    let expected = 0.6 * 2.5 + 0.4 * 1.25 + 10.0;
    assert!((price.cost(1_000_000, 400_000, 1_000_000) - expected).abs() < 1e-9);
    assert!((price.cache_savings(400_000) - 0.5).abs() < 1e-12);
    assert_eq!(price.cache_savings(0), 0.0);
}

#[test]
fn test_model_price_savings_zero_when_no_discount() {
    let price = ModelPrice::new(1.0, 1.0, 2.0, "custom");
    assert_eq!(price.cache_savings(500_000), 0.0);
}

#[test]
fn test_load_pricing_merge_overrides_and_adds() {
    let dir = TempDir::new("pricing_merge");
    let path = write_pricing(
        dir.path(),
        "pricing.json",
        r#"{"updated_at": "2026-12-30", "mode": "merge", "models": {"gpt-5": {"input": 1.0, "cached_input": 0.1, "output": 8.0}, "my-model": {"input": 0.2, "output": 0.6, "provider": "internal"}}}"#,
    );
    let table = load_pricing_file(&path).unwrap();
    assert_eq!(table.source, path);
    assert_eq!(table.updated_at, "2026-12-30");
    assert_eq!(table.get("gpt-5").unwrap().input, 1.0);
    assert_eq!(table.get("gpt-5").unwrap().provider, "openai");
    assert_eq!(table.get("my-model").unwrap().cached_input, 0.2);
    assert_eq!(table.get("my-model").unwrap().provider, "internal");
    assert!(table.get("claude-sonnet-4-5").is_some());
    assert_eq!(
        table.resolve("my-model-2026"),
        (Some("my-model".to_string()), Some("prefix"))
    );
}

#[test]
fn test_load_pricing_merge_keeps_base_updated_at_and_note() {
    let dir = TempDir::new("pricing_merge_min");
    let path = write_pricing(
        dir.path(),
        "pricing.json",
        r#"{"models": {"new-model": {"input": 1, "output": 2}}}"#,
    );
    let table = load_pricing_file(&path).unwrap();
    assert_eq!(table.updated_at, PRICING_UPDATED_AT);
    assert_eq!(table.note, PRICING_NOTE);
    assert_eq!(table.get("new-model").unwrap().provider, "custom");
}

#[test]
fn test_load_pricing_replace_mode_drops_builtin() {
    let dir = TempDir::new("pricing_replace");
    let path = write_pricing(
        dir.path(),
        "pricing.json",
        r#"{"mode": "replace", "models": {"only-model": {"input": 1, "cached_input": 0.5, "output": 2}}}"#,
    );
    let table = load_pricing_file(&path).unwrap();
    let names: Vec<&str> = table.models.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(names, vec!["only-model"]);
    assert_eq!(table.updated_at, "unknown");
    assert_eq!(table.note, PRICING_NOTE);
}

#[test]
fn test_load_pricing_rejects_invalid_files() {
    let dir = TempDir::new("pricing_bad");
    let cases: &[(&str, &str)] = &[
        ("not json", "invalid JSON"),
        ("[]", "top-level"),
        (r#"{"models": {}}"#, "non-empty"),
        (r#"{"models": {"x": 1}}"#, "must be an object"),
        (
            r#"{"models": {"x": {"input": 1}}}"#,
            "missing required key 'output'",
        ),
        (
            r#"{"models": {"x": {"output": 1}}}"#,
            "missing required key 'input'",
        ),
        (r#"{"models": {"x": {"input": -1, "output": 1}}}"#, ">= 0"),
        (
            r#"{"models": {"x": {"input": "1", "output": 1}}}"#,
            "must be a number",
        ),
        (
            r#"{"models": {"x": {"input": true, "output": 1}}}"#,
            "must be a number",
        ),
        (
            r#"{"models": {"x": {"input": 1, "output": 1, "cached_input": 2}}}"#,
            "cannot exceed input",
        ),
        (
            r#"{"mode": "weird", "models": {"x": {"input": 1, "output": 1}}}"#,
            "mode",
        ),
        (
            r#"{"mode": null, "models": {"x": {"input": 1, "output": 1}}}"#,
            "got None",
        ),
        (
            r#"{"models": {"x": {"input": 1, "output": 1, "provider": 5}}}"#,
            "provider",
        ),
        (
            r#"{"models": {" ": {"input": 1, "output": 1}}}"#,
            "non-empty strings",
        ),
        (
            r#"{"models": {"x": {"input": NaN, "output": 1}}}"#,
            "finite number",
        ),
        (
            r#"{"models": {"x": {"input": Infinity, "output": 1}}}"#,
            "finite number",
        ),
    ];
    for (i, (payload, fragment)) in cases.iter().enumerate() {
        let path = write_pricing(dir.path(), &format!("bad{i}.json"), payload);
        let err = load_pricing_file(&path).unwrap_err().to_string();
        assert!(err.contains(fragment), "{i}: {err}");
    }
}

#[test]
fn test_load_pricing_missing_file() {
    let dir = TempDir::new("pricing_missing");
    let path = dir.path().join("missing.json");
    let err = load_pricing_file(path.to_str().unwrap())
        .unwrap_err()
        .to_string();
    assert!(err.contains("cannot read pricing file"));
    assert!(err.contains("No such file or directory"));
}

#[test]
fn test_sorted_names_keeps_builtin_order_then_extras() {
    let dir = TempDir::new("pricing_sorted");
    let path = write_pricing(
        dir.path(),
        "pricing.json",
        r#"{"models": {"zeta-model": {"input": 1, "output": 1}, "alpha-model": {"input": 1, "output": 1}}}"#,
    );
    let names = load_pricing_file(&path).unwrap().sorted_names();
    assert_eq!(names[0], "gpt-5");
    assert_eq!(names[names.len() - 2..], ["alpha-model", "zeta-model"]);
}

#[test]
fn test_provider_inheritance_and_null_provider() {
    let dir = TempDir::new("pricing_provider");
    let path = write_pricing(
        dir.path(),
        "p.json",
        r#"{"models": {"gpt-5": {"input": 1, "output": 2, "provider": null}, "fresh": {"input": 1, "output": 2, "provider": null}}}"#,
    );
    let table = load_pricing_file(&path).unwrap();
    assert_eq!(table.get("gpt-5").unwrap().provider, "openai");
    assert_eq!(table.get("fresh").unwrap().provider, "custom");
}
