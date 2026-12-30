//! Render reports and the pricing table as text, Markdown or JSON.

use crate::json::{dump_pretty, JsonValue};
use crate::pricing::PricingTable;
use crate::pyfmt::fmt_g;
use crate::pytext::{char_len, pad_right};
use crate::report::{r4, r6, Report};
use crate::VERSION;

pub fn json_int(value: i128) -> JsonValue {
    if let Ok(v) = i64::try_from(value) {
        JsonValue::Int(v)
    } else {
        JsonValue::BigInt(value.to_string())
    }
}

pub fn fmt_int(value: i128) -> String {
    let text = value.to_string();
    let (sign, digits) = if let Some(rest) = text.strip_prefix('-') {
        ("-", rest)
    } else {
        ("", text.as_str())
    };
    let mut out = String::with_capacity(text.len() + text.len() / 3);
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{sign}{out}")
}

fn group_fixed(formatted: &str) -> String {
    let (sign, rest) = if let Some(stripped) = formatted.strip_prefix('-') {
        ("-", stripped)
    } else if let Some(stripped) = formatted.strip_prefix('+') {
        ("+", stripped)
    } else {
        ("", formatted)
    };
    match rest.split_once('.') {
        Some((int_part, frac)) => {
            let grouped = fmt_int(int_part.parse::<i128>().unwrap_or(0));
            format!("{sign}{grouped}.{frac}")
        }
        None => format!("{sign}{}", fmt_int(rest.parse::<i128>().unwrap_or(0))),
    }
}

pub fn fmt_usd(value: f64, places: usize) -> String {
    group_fixed(&format!("{:.*}", places, value))
}

pub fn fmt_pct(value: f64) -> String {
    format!("{:.1}%", value * 100.0)
}

pub fn fmt_rate(value: f64) -> String {
    let mut text = format!("{:.5}", value);
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.push_str("00");
    } else if text.split('.').nth(1).map(|f| f.len()) == Some(1) {
        text.push('0');
    }
    text
}

fn rstrip_ws(text: &str) -> String {
    text.trim_end_matches(crate::pytext::is_py_space)
        .to_string()
}

pub fn table(headers: &[&str], rows: &[Vec<String>], align: &[&str]) -> Vec<String> {
    let mut widths: Vec<usize> = headers.iter().map(|h| char_len(h)).collect();
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            let w = char_len(cell);
            if w > widths[index] {
                widths[index] = w;
            }
        }
    }
    let fmt_row = |cells: &[String]| -> String {
        let parts: Vec<String> = cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                if align[i] == "l" {
                    pad_right(cell, widths[i])
                } else {
                    crate::pyfmt::rjust(cell, widths[i])
                }
            })
            .collect();
        rstrip_ws(&parts.join("  "))
    };
    let header_cells: Vec<String> = headers.iter().map(|h| h.to_string()).collect();
    let mut lines = vec![
        fmt_row(&header_cells),
        widths
            .iter()
            .map(|w| "-".repeat(*w))
            .collect::<Vec<_>>()
            .join("  "),
    ];
    for row in rows {
        lines.push(fmt_row(row));
    }
    lines
}

pub fn report_to_dict(report: &Report) -> JsonValue {
    JsonValue::obj(vec![
        ("tool", JsonValue::str("llm-cost-calc")),
        ("version", JsonValue::str(&report.version)),
        (
            "pricing",
            JsonValue::obj(vec![
                ("source", JsonValue::str(&report.pricing_source)),
                ("updated_at", JsonValue::str(&report.pricing_updated_at)),
                ("models", json_int(report.pricing_model_count as i128)),
                ("note", JsonValue::str(&report.pricing_note)),
            ]),
        ),
        (
            "inputs",
            JsonValue::obj(vec![
                (
                    "files",
                    JsonValue::Array(report.files.iter().map(|f| JsonValue::str(f)).collect()),
                ),
                ("records", json_int(report.record_count as i128)),
                ("first_date", JsonValue::str(&report.first_date)),
                ("last_date", JsonValue::str(&report.last_date)),
            ]),
        ),
        (
            "options",
            JsonValue::obj(vec![
                ("spike_factor", JsonValue::Float(report.spike_factor)),
                ("window_days", json_int(report.window_days as i128)),
                ("min_history", json_int(report.min_history as i128)),
            ]),
        ),
        (
            "summary",
            JsonValue::obj(vec![
                (
                    "total_cost_usd",
                    JsonValue::Float(r6(report.total_cost_usd)),
                ),
                (
                    "total_cache_savings_usd",
                    JsonValue::Float(r6(report.total_cache_savings_usd)),
                ),
                (
                    "cost_without_cache_usd",
                    JsonValue::Float(r6(report.cost_without_cache_usd)),
                ),
                ("input_tokens", json_int(report.input_tokens)),
                ("cached_input_tokens", json_int(report.cached_input_tokens)),
                ("output_tokens", json_int(report.output_tokens)),
                (
                    "cache_hit_rate",
                    JsonValue::Float(r6(report.cache_hit_rate())),
                ),
                ("models", json_int(report.models.len() as i128)),
                ("days", json_int(report.days.len() as i128)),
                ("spikes", json_int(report.spikes.len() as i128)),
                (
                    "spike_excess_usd",
                    JsonValue::Float(r6(report.total_excess_usd)),
                ),
            ]),
        ),
        (
            "models",
            JsonValue::Array(
                report
                    .models
                    .iter()
                    .map(|row| {
                        JsonValue::obj(vec![
                            ("model", JsonValue::str(&row.model)),
                            (
                                "pricing_key",
                                match &row.pricing_key {
                                    Some(k) => JsonValue::str(k),
                                    None => JsonValue::Null,
                                },
                            ),
                            ("provider", JsonValue::str(&row.provider)),
                            ("priced", JsonValue::Bool(row.priced)),
                            ("records", json_int(row.records)),
                            ("input_tokens", json_int(row.input_tokens)),
                            ("cached_input_tokens", json_int(row.cached_input_tokens)),
                            ("output_tokens", json_int(row.output_tokens)),
                            ("cache_hit_rate", JsonValue::Float(r6(row.cache_hit_rate()))),
                            ("cost_usd", JsonValue::Float(r6(row.cost_usd))),
                            (
                                "cache_savings_usd",
                                JsonValue::Float(r6(row.cache_savings_usd)),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "days",
            JsonValue::Array(
                report
                    .days
                    .iter()
                    .map(|day| {
                        JsonValue::obj(vec![
                            ("date", JsonValue::str(&day.date)),
                            ("records", json_int(day.records)),
                            ("input_tokens", json_int(day.input_tokens)),
                            ("cached_input_tokens", json_int(day.cached_input_tokens)),
                            ("output_tokens", json_int(day.output_tokens)),
                            ("cost_usd", JsonValue::Float(r6(day.cost_usd))),
                            (
                                "cache_savings_usd",
                                JsonValue::Float(r6(day.cache_savings_usd)),
                            ),
                            (
                                "baseline_usd",
                                match day.baseline_usd {
                                    Some(v) => JsonValue::Float(r6(v)),
                                    None => JsonValue::Null,
                                },
                            ),
                            (
                                "ratio",
                                match day.ratio {
                                    Some(v) => JsonValue::Float(r4(v)),
                                    None => JsonValue::Null,
                                },
                            ),
                            ("is_spike", JsonValue::Bool(day.is_spike)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "spikes",
            JsonValue::Array(
                report
                    .spikes
                    .iter()
                    .map(|spike| {
                        JsonValue::obj(vec![
                            ("date", JsonValue::str(&spike.date)),
                            ("cost_usd", JsonValue::Float(r6(spike.cost_usd))),
                            ("baseline_usd", JsonValue::Float(r6(spike.baseline_usd))),
                            ("ratio", JsonValue::Float(r4(spike.ratio))),
                            ("excess_usd", JsonValue::Float(r6(spike.excess_usd))),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "warnings",
            JsonValue::Array(
                report
                    .warnings
                    .iter()
                    .map(|warning| {
                        JsonValue::obj(vec![
                            ("code", JsonValue::str(&warning.code)),
                            ("message", JsonValue::str(&warning.message)),
                            (
                                "source",
                                match &warning.source {
                                    Some(s) => JsonValue::str(s),
                                    None => JsonValue::Null,
                                },
                            ),
                            (
                                "line",
                                match warning.line {
                                    Some(l) => json_int(l as i128),
                                    None => JsonValue::Null,
                                },
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

pub fn render_json(report: &Report) -> String {
    dump_pretty(&report_to_dict(report)) + "\n"
}

pub fn render_text(report: &Report) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "llm-cost-calc {} · {} file(s) · {} record(s) · {} → {}",
        report.version,
        report.files.len(),
        report.record_count,
        report.first_date,
        report.last_date
    ));
    lines.push(format!(
        "Pricing: {} · updated {} · {} models (override with --pricing FILE)",
        report.pricing_source, report.pricing_updated_at, report.pricing_model_count
    ));
    lines.push(format!("Note: {}", report.pricing_note));
    lines.push(String::new());

    lines.push("Summary".to_string());
    lines.push(format!(
        "  Total cost                ${}",
        fmt_usd(report.total_cost_usd, 4)
    ));
    lines.push(format!(
        "  Cost without caching      ${}",
        fmt_usd(report.cost_without_cache_usd, 4)
    ));
    lines.push(format!(
        "  Cache savings             ${}  (cache hit rate {} · {} of {} input tokens)",
        fmt_usd(report.total_cache_savings_usd, 4),
        fmt_pct(report.cache_hit_rate()),
        fmt_int(report.cached_input_tokens),
        fmt_int(report.input_tokens)
    ));
    lines.push(format!(
        "  Tokens                    input {} · cached {} · output {}",
        fmt_int(report.input_tokens),
        fmt_int(report.cached_input_tokens),
        fmt_int(report.output_tokens)
    ));
    lines.push(format!(
        "  Spikes                    {} day(s) at >= {}x (window {}, min history {}) · excess ${}",
        report.spikes.len(),
        fmt_g(report.spike_factor),
        report.window_days,
        report.min_history,
        fmt_usd(report.total_excess_usd, 4)
    ));
    lines.push(String::new());

    lines.push(format!("Models ({})", report.models.len()));
    let header = [
        "MODEL",
        "RECORDS",
        "INPUT",
        "CACHED",
        "OUTPUT",
        "HIT%",
        "COST USD",
        "SAVED USD",
    ];
    let align = ["l", "r", "r", "r", "r", "r", "r", "r"];
    let rows: Vec<Vec<String>> = report
        .models
        .iter()
        .map(|row| {
            vec![
                row.model.clone(),
                fmt_int(row.records),
                fmt_int(row.input_tokens),
                fmt_int(row.cached_input_tokens),
                fmt_int(row.output_tokens),
                fmt_pct(row.cache_hit_rate()),
                fmt_usd(row.cost_usd, 4),
                fmt_usd(row.cache_savings_usd, 4),
            ]
        })
        .collect();
    lines.extend(
        table(&header, &rows, &align)
            .into_iter()
            .map(|l| format!("  {l}")),
    );
    lines.push(String::new());

    lines.push(format!("Daily cost ({} day(s))", report.days.len()));
    let header = [
        "DATE", "REC", "INPUT", "CACHED", "OUTPUT", "COST USD", "BASELINE", "RATIO", "FLAG",
    ];
    let align = ["l", "r", "r", "r", "r", "r", "r", "r", "l"];
    let rows: Vec<Vec<String>> = report
        .days
        .iter()
        .map(|day| {
            vec![
                day.date.clone(),
                fmt_int(day.records),
                fmt_int(day.input_tokens),
                fmt_int(day.cached_input_tokens),
                fmt_int(day.output_tokens),
                fmt_usd(day.cost_usd, 4),
                match day.baseline_usd {
                    None => "-".to_string(),
                    Some(v) => fmt_usd(v, 4),
                },
                match day.ratio {
                    None => "-".to_string(),
                    Some(v) => format!("{v:.2}x"),
                },
                if day.is_spike {
                    "SPIKE".to_string()
                } else {
                    String::new()
                },
            ]
        })
        .collect();
    lines.extend(
        table(&header, &rows, &align)
            .into_iter()
            .map(|l| format!("  {l}")),
    );
    lines.push(String::new());

    lines.push(format!(
        "Spikes (>= {}x the median of the previous up to {} active days, min history {})",
        fmt_g(report.spike_factor),
        report.window_days,
        report.min_history
    ));
    if !report.spikes.is_empty() {
        let header = ["DATE", "COST USD", "BASELINE", "RATIO", "EXCESS USD"];
        let align = ["l", "r", "r", "r", "r"];
        let rows: Vec<Vec<String>> = report
            .spikes
            .iter()
            .map(|spike| {
                vec![
                    spike.date.clone(),
                    fmt_usd(spike.cost_usd, 4),
                    fmt_usd(spike.baseline_usd, 4),
                    format!("{:.2}x", spike.ratio),
                    fmt_usd(spike.excess_usd, 4),
                ]
            })
            .collect();
        lines.extend(
            table(&header, &rows, &align)
                .into_iter()
                .map(|l| format!("  {l}")),
        );
    } else {
        lines.push("  none".to_string());
    }
    lines.push(String::new());

    if !report.warnings.is_empty() {
        lines.push(format!("Warnings ({})", report.warnings.len()));
        for warning in &report.warnings {
            let mut location = String::new();
            if let Some(source) = &warning.source {
                if !source.is_empty() {
                    location = match warning.line {
                        Some(line) if line != 0 => format!("{source}:{line}: "),
                        _ => format!("{source}: "),
                    };
                }
            }
            lines.push(format!(
                "  [{}] {}{}",
                warning.code, location, warning.message
            ));
        }
        lines.push(String::new());
    }

    lines.join("\n").trim_end_matches('\n').to_string() + "\n"
}

pub fn render_markdown(report: &Report) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push("# llm-cost-calc report".to_string());
    lines.push(String::new());
    lines.push(format!("- **Tool**: llm-cost-calc {}", report.version));
    let files = report
        .files
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ");
    lines.push(format!(
        "- **Inputs**: {} — {} record(s), {} → {}",
        files, report.record_count, report.first_date, report.last_date
    ));
    lines.push(format!(
        "- **Pricing**: {}, updated {} — {}",
        report.pricing_source, report.pricing_updated_at, report.pricing_note
    ));
    lines.push(String::new());
    lines.push("## Summary".to_string());
    lines.push(String::new());
    lines.push("| Metric | Value |".to_string());
    lines.push("|---|---:|".to_string());
    lines.push(format!(
        "| Total cost (USD) | ${} |",
        fmt_usd(report.total_cost_usd, 4)
    ));
    lines.push(format!(
        "| Cost without caching (USD) | ${} |",
        fmt_usd(report.cost_without_cache_usd, 4)
    ));
    lines.push(format!(
        "| Prompt-cache savings (USD) | ${} |",
        fmt_usd(report.total_cache_savings_usd, 4)
    ));
    lines.push(format!(
        "| Cache hit rate | {} ({} / {} input tokens) |",
        fmt_pct(report.cache_hit_rate()),
        fmt_int(report.cached_input_tokens),
        fmt_int(report.input_tokens)
    ));
    lines.push(format!(
        "| Tokens | input {} · cached {} · output {} |",
        fmt_int(report.input_tokens),
        fmt_int(report.cached_input_tokens),
        fmt_int(report.output_tokens)
    ));
    lines.push(format!(
        "| Spike days | {} (>= {}x median of previous up to {} active days, min history {}) |",
        report.spikes.len(),
        fmt_g(report.spike_factor),
        report.window_days,
        report.min_history
    ));
    lines.push(format!(
        "| Spike excess cost (USD) | ${} |",
        fmt_usd(report.total_excess_usd, 4)
    ));
    lines.push(String::new());
    lines.push(format!("## Cost by model ({})", report.models.len()));
    lines.push(String::new());
    lines.push("| Model | Records | Input tokens | Cached input | Output tokens | Cache hit rate | Cost (USD) | Cache savings (USD) |".to_string());
    lines.push("|---|---:|---:|---:|---:|---:|---:|---:|".to_string());
    for row in &report.models {
        lines.push(format!(
            "| `{}` | {} | {} | {} | {} | {} | {} | {} |",
            row.model,
            fmt_int(row.records),
            fmt_int(row.input_tokens),
            fmt_int(row.cached_input_tokens),
            fmt_int(row.output_tokens),
            fmt_pct(row.cache_hit_rate()),
            fmt_usd(row.cost_usd, 4),
            fmt_usd(row.cache_savings_usd, 4)
        ));
    }
    lines.push(String::new());
    lines.push(format!("## Daily cost ({} day(s))", report.days.len()));
    lines.push(String::new());
    lines.push("| Date | Records | Input tokens | Cached input | Output tokens | Cost (USD) | Baseline (USD) | Ratio | Spike |".to_string());
    lines.push("|---|---:|---:|---:|---:|---:|---:|---:|---|".to_string());
    for day in &report.days {
        let baseline = match day.baseline_usd {
            None => "-".to_string(),
            Some(v) => fmt_usd(v, 4),
        };
        let ratio = match day.ratio {
            None => "-".to_string(),
            Some(v) => format!("{v:.2}x"),
        };
        lines.push(format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            day.date,
            fmt_int(day.records),
            fmt_int(day.input_tokens),
            fmt_int(day.cached_input_tokens),
            fmt_int(day.output_tokens),
            fmt_usd(day.cost_usd, 4),
            baseline,
            ratio,
            if day.is_spike { "SPIKE" } else { "" }
        ));
    }
    lines.push(String::new());
    lines.push("## Spikes".to_string());
    lines.push(String::new());
    if !report.spikes.is_empty() {
        lines.push("| Date | Cost (USD) | Baseline (USD) | Ratio | Excess (USD) |".to_string());
        lines.push("|---|---:|---:|---:|---:|".to_string());
        for spike in &report.spikes {
            lines.push(format!(
                "| {} | {} | {} | {:.2}x | {} |",
                spike.date,
                fmt_usd(spike.cost_usd, 4),
                fmt_usd(spike.baseline_usd, 4),
                spike.ratio,
                fmt_usd(spike.excess_usd, 4)
            ));
        }
    } else {
        lines.push("No daily cost reaches the spike threshold.".to_string());
    }
    lines.push(String::new());
    if !report.warnings.is_empty() {
        lines.push(format!("## Warnings ({})", report.warnings.len()));
        lines.push(String::new());
        for warning in &report.warnings {
            let where_text = match (&warning.source, warning.line) {
                (Some(source), Some(line)) if !source.is_empty() && line != 0 => {
                    format!(" (`{source}:{line}`)")
                }
                _ => String::new(),
            };
            lines.push(format!(
                "- **{}**{} — {}",
                warning.code, where_text, warning.message
            ));
        }
        lines.push(String::new());
    }
    lines.join("\n").trim_end_matches('\n').to_string() + "\n"
}

pub fn models_to_dict(pricing: &PricingTable) -> JsonValue {
    JsonValue::obj(vec![
        ("tool", JsonValue::str("llm-cost-calc")),
        ("version", JsonValue::str(VERSION)),
        (
            "pricing",
            JsonValue::obj(vec![
                ("source", JsonValue::str(&pricing.source)),
                ("updated_at", JsonValue::str(&pricing.updated_at)),
                ("models", json_int(pricing.models.len() as i128)),
                ("note", JsonValue::str(&pricing.note)),
            ]),
        ),
        (
            "models",
            JsonValue::Array(
                pricing
                    .sorted_names()
                    .iter()
                    .map(|name| {
                        let price = pricing.get(name).unwrap();
                        JsonValue::obj(vec![
                            ("model", JsonValue::str(name)),
                            ("provider", JsonValue::str(&price.provider)),
                            ("input_per_1m", JsonValue::Float(price.input)),
                            ("cached_input_per_1m", JsonValue::Float(price.cached_input)),
                            ("output_per_1m", JsonValue::Float(price.output)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

pub fn render_models_text(pricing: &PricingTable) -> String {
    let names = pricing.sorted_names();
    let mut lines: Vec<String> = vec![
        format!(
            "llm-cost-calc {} · pricing: {} · updated {} · {} models",
            VERSION,
            pricing.source,
            pricing.updated_at,
            names.len()
        ),
        format!("Note: {}", pricing.note),
        String::new(),
    ];
    let header = [
        "MODEL",
        "PROVIDER",
        "INPUT $/1M",
        "CACHED $/1M",
        "OUTPUT $/1M",
    ];
    let align = ["l", "l", "r", "r", "r"];
    let rows: Vec<Vec<String>> = names
        .iter()
        .map(|name| {
            let price = pricing.get(name).unwrap();
            vec![
                name.clone(),
                price.provider.clone(),
                fmt_rate(price.input),
                fmt_rate(price.cached_input),
                fmt_rate(price.output),
            ]
        })
        .collect();
    lines.extend(table(&header, &rows, &align));
    lines.join("\n").trim_end_matches('\n').to_string() + "\n"
}

pub fn render_models_markdown(pricing: &PricingTable) -> String {
    let names = pricing.sorted_names();
    let mut lines: Vec<String> = vec![
        "# llm-cost-calc pricing table".to_string(),
        String::new(),
        format!("- **Source**: {}", pricing.source),
        format!("- **Updated**: {}", pricing.updated_at),
        format!("- **Models**: {}", names.len()),
        format!("- **Note**: {}", pricing.note),
        String::new(),
        "| Model | Provider | Input $/1M | Cached input $/1M | Output $/1M |".to_string(),
        "|---|---|---:|---:|---:|".to_string(),
    ];
    for name in &names {
        let price = pricing.get(name).unwrap();
        lines.push(format!(
            "| `{}` | {} | {} | {} | {} |",
            name,
            price.provider,
            fmt_rate(price.input),
            fmt_rate(price.cached_input),
            fmt_rate(price.output)
        ));
    }
    lines.join("\n").trim_end_matches('\n').to_string() + "\n"
}

pub fn render_models_json(pricing: &PricingTable) -> String {
    dump_pretty(&models_to_dict(pricing)) + "\n"
}
