//! Aggregate usage records into per-model, per-day and spike summaries.

use crate::parsing::UsageRecord;
use crate::pricing::PricingTable;
use crate::pyfmt::{py_sum, round_ndigits};
use crate::VERSION;

pub fn r6(value: f64) -> f64 {
    let rounded = round_ndigits(value + 0.0, 6);
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

pub fn r4(value: f64) -> f64 {
    let rounded = round_ndigits(value + 0.0, 4);
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelRow {
    pub model: String,
    pub pricing_key: Option<String>,
    pub provider: String,
    pub priced: bool,
    pub records: i128,
    pub input_tokens: i128,
    pub cached_input_tokens: i128,
    pub output_tokens: i128,
    pub cost_usd: f64,
    pub cache_savings_usd: f64,
}

impl ModelRow {
    pub fn cache_hit_rate(&self) -> f64 {
        if self.input_tokens != 0 {
            self.cached_input_tokens as f64 / self.input_tokens as f64
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DayRow {
    pub date: String,
    pub records: i128,
    pub input_tokens: i128,
    pub cached_input_tokens: i128,
    pub output_tokens: i128,
    pub cost_usd: f64,
    pub cache_savings_usd: f64,
    pub baseline_usd: Option<f64>,
    pub ratio: Option<f64>,
    pub is_spike: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spike {
    pub date: String,
    pub cost_usd: f64,
    pub baseline_usd: f64,
    pub ratio: f64,
    pub excess_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarningItem {
    pub code: String,
    pub message: String,
    pub source: Option<String>,
    pub line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub version: String,
    pub pricing_source: String,
    pub pricing_updated_at: String,
    pub pricing_note: String,
    pub pricing_model_count: usize,
    pub files: Vec<String>,
    pub record_count: usize,
    pub first_date: String,
    pub last_date: String,
    pub spike_factor: f64,
    pub window_days: i64,
    pub min_history: i64,
    pub total_cost_usd: f64,
    pub total_cache_savings_usd: f64,
    pub cost_without_cache_usd: f64,
    pub input_tokens: i128,
    pub cached_input_tokens: i128,
    pub output_tokens: i128,
    pub total_excess_usd: f64,
    pub models: Vec<ModelRow>,
    pub days: Vec<DayRow>,
    pub spikes: Vec<Spike>,
    pub warnings: Vec<WarningItem>,
}

impl Report {
    pub fn cache_hit_rate(&self) -> f64 {
        if self.input_tokens != 0 {
            self.cached_input_tokens as f64 / self.input_tokens as f64
        } else {
            0.0
        }
    }
}

fn median(history: &[f64]) -> f64 {
    let mut sorted: Vec<f64> = history.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

/// Return (baseline, ratio, is_spike) for each day in ascending date order.
fn detect_spikes(
    ordered_days: &[(String, f64)],
    factor: f64,
    window_days: i64,
    min_history: i64,
) -> Vec<(Option<f64>, Option<f64>, bool)> {
    let mut result: Vec<(Option<f64>, Option<f64>, bool)> = Vec::new();
    for (index, (_, cost)) in ordered_days.iter().enumerate() {
        let start = std::cmp::max(0, index as i64 - window_days) as usize;
        let history: Vec<f64> = ordered_days[start..index].iter().map(|(_, c)| *c).collect();
        let mut baseline: Option<f64> = None;
        let mut ratio: Option<f64> = None;
        let mut is_spike = false;
        if history.len() as i64 >= min_history {
            let med = median(&history);
            if med > 0.0 {
                baseline = Some(med);
                ratio = Some(cost / med);
                if *cost > 0.0 && *cost >= factor * med {
                    is_spike = true;
                }
            }
        }
        result.push((baseline, ratio, is_spike));
    }
    result
}

struct ModelAcc {
    pricing_key: Option<String>,
    provider: String,
    priced: bool,
    records: i128,
    input_tokens: i128,
    cached_input_tokens: i128,
    output_tokens: i128,
    cost: f64,
    savings: f64,
}

struct DayAcc {
    records: i128,
    input_tokens: i128,
    cached_input_tokens: i128,
    output_tokens: i128,
    cost: f64,
    savings: f64,
}

/// Build a full report from parsed usage records.
pub fn build_report(
    records: &[UsageRecord],
    pricing: &PricingTable,
    files: &[String],
    spike_factor: f64,
    window_days: i64,
    min_history: i64,
) -> Report {
    let mut model_acc: Vec<(String, ModelAcc)> = Vec::new();
    let mut day_acc: Vec<(String, DayAcc)> = Vec::new();
    let mut unknown_counts: Vec<(String, i128)> = Vec::new();
    let mut unknown_first: Vec<(String, &UsageRecord)> = Vec::new();

    for record in records {
        let (key, _kind) = pricing.resolve(&record.model);
        let price = match &key {
            Some(k) => pricing.get(k),
            None => None,
        };
        if key.is_none() {
            if let Some(slot) = unknown_counts.iter_mut().find(|(k, _)| *k == record.model) {
                slot.1 += 1;
            } else {
                unknown_counts.push((record.model.clone(), 1));
            }
            if !unknown_first.iter().any(|(k, _)| *k == record.model) {
                unknown_first.push((record.model.clone(), record));
            }
        }

        let cost = match price {
            Some(p) => p.cost(
                record.input_tokens,
                record.cached_input_tokens,
                record.output_tokens,
            ),
            None => 0.0,
        };
        let savings = match price {
            Some(p) => p.cache_savings(record.cached_input_tokens),
            None => 0.0,
        };

        if let Some((_, m)) = model_acc.iter_mut().find(|(k, _)| *k == record.model) {
            m.records += 1;
            m.input_tokens += record.input_tokens;
            m.cached_input_tokens += record.cached_input_tokens;
            m.output_tokens += record.output_tokens;
            m.cost += cost;
            m.savings += savings;
        } else {
            model_acc.push((
                record.model.clone(),
                ModelAcc {
                    pricing_key: key.clone(),
                    provider: price.map(|p| p.provider.clone()).unwrap_or_default(),
                    priced: price.is_some(),
                    records: 1,
                    input_tokens: record.input_tokens,
                    cached_input_tokens: record.cached_input_tokens,
                    output_tokens: record.output_tokens,
                    cost: 0.0 + cost,
                    savings: 0.0 + savings,
                },
            ));
        }

        if let Some((_, d)) = day_acc.iter_mut().find(|(k, _)| *k == record.date) {
            d.records += 1;
            d.input_tokens += record.input_tokens;
            d.cached_input_tokens += record.cached_input_tokens;
            d.output_tokens += record.output_tokens;
            d.cost += cost;
            d.savings += savings;
        } else {
            day_acc.push((
                record.date.clone(),
                DayAcc {
                    records: 1,
                    input_tokens: record.input_tokens,
                    cached_input_tokens: record.cached_input_tokens,
                    output_tokens: record.output_tokens,
                    cost: 0.0 + cost,
                    savings: 0.0 + savings,
                },
            ));
        }
    }

    let mut models: Vec<ModelRow> = model_acc
        .iter()
        .map(|(name, m)| ModelRow {
            model: name.clone(),
            pricing_key: m.pricing_key.clone(),
            provider: m.provider.clone(),
            priced: m.priced,
            records: m.records,
            input_tokens: m.input_tokens,
            cached_input_tokens: m.cached_input_tokens,
            output_tokens: m.output_tokens,
            cost_usd: r6(m.cost),
            cache_savings_usd: r6(m.savings),
        })
        .collect();
    models.sort_by(|a, b| {
        b.cost_usd
            .partial_cmp(&a.cost_usd)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.model.cmp(&b.model))
    });

    let mut day_names: Vec<String> = day_acc.iter().map(|(k, _)| k.clone()).collect();
    day_names.sort();
    let ordered: Vec<(String, f64)> = day_names
        .iter()
        .map(|day| {
            let d = &day_acc.iter().find(|(k, _)| k == day).unwrap().1;
            (day.clone(), d.cost)
        })
        .collect();
    let spike_results = detect_spikes(&ordered, spike_factor, window_days, min_history);

    let mut days: Vec<DayRow> = Vec::new();
    let mut spikes: Vec<Spike> = Vec::new();
    for (day, (baseline, ratio, is_spike)) in day_names.iter().zip(spike_results) {
        let d = &day_acc.iter().find(|(k, _)| k == day).unwrap().1;
        let cost = r6(d.cost);
        let baseline_r = baseline.map(r6);
        let ratio_r = ratio.map(r4);
        days.push(DayRow {
            date: day.clone(),
            records: d.records,
            input_tokens: d.input_tokens,
            cached_input_tokens: d.cached_input_tokens,
            output_tokens: d.output_tokens,
            cost_usd: cost,
            cache_savings_usd: r6(d.savings),
            baseline_usd: baseline_r,
            ratio: ratio_r,
            is_spike,
        });
        if is_spike {
            if let (Some(b), Some(r)) = (baseline_r, ratio_r) {
                spikes.push(Spike {
                    date: day.clone(),
                    cost_usd: cost,
                    baseline_usd: b,
                    ratio: r,
                    excess_usd: r6(cost - b),
                });
            }
        }
    }

    let mut warnings: Vec<WarningItem> = Vec::new();
    let mut unknown_names: Vec<&String> = unknown_counts.iter().map(|(k, _)| k).collect();
    unknown_names.sort();
    for name in unknown_names {
        let count = unknown_counts
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, c)| *c)
            .unwrap_or(0);
        let first = unknown_first
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, r)| *r);
        warnings.push(WarningItem {
            code: "unknown-model".to_string(),
            message: format!(
                "no price for model '{name}' ({count} record(s)); its tokens are reported but cost and cache savings are $0 - add it with --pricing FILE"
            ),
            source: first.map(|r| r.source.clone()),
            line: first.map(|r| r.line),
        });
    }

    let total_cost = r6(py_sum(
        &models.iter().map(|r| r.cost_usd).collect::<Vec<_>>(),
    ));
    let total_savings = r6(py_sum(
        &models
            .iter()
            .map(|r| r.cache_savings_usd)
            .collect::<Vec<_>>(),
    ));
    let total_input: i128 = models.iter().map(|r| r.input_tokens).sum();
    let total_cached: i128 = models.iter().map(|r| r.cached_input_tokens).sum();
    let total_output: i128 = models.iter().map(|r| r.output_tokens).sum();
    let total_excess = r6(py_sum(
        &spikes.iter().map(|s| s.excess_usd).collect::<Vec<_>>(),
    ));

    Report {
        version: VERSION.to_string(),
        pricing_source: pricing.source.clone(),
        pricing_updated_at: pricing.updated_at.clone(),
        pricing_note: pricing.note.clone(),
        pricing_model_count: pricing.models.len(),
        files: files.to_vec(),
        record_count: records.len(),
        first_date: day_names[0].clone(),
        last_date: day_names[day_names.len() - 1].clone(),
        spike_factor,
        window_days,
        min_history,
        total_cost_usd: total_cost,
        total_cache_savings_usd: total_savings,
        cost_without_cache_usd: r6(total_cost + total_savings),
        input_tokens: total_input,
        cached_input_tokens: total_cached,
        output_tokens: total_output,
        total_excess_usd: total_excess,
        models,
        days,
        spikes,
        warnings,
    }
}
