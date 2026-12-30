//! Model price table, built-in reference rates and custom `--pricing` loader.

use std::fs;

use crate::json::{parse as json_parse, py_float_repr, JsonError, JsonValue};
use crate::pytext::{decode_utf8_sig, os_error_message, py_repr_value, py_str_value, py_strip};

pub const PRICING_UPDATED_AT: &str = "2026-12-29";
pub const PRICING_NOTE: &str = "Reference list prices for illustration only - verify against the provider's official pricing page and override with --pricing FILE.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PricingError(pub String);

impl std::fmt::Display for PricingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// USD per 1M tokens for one model.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelPrice {
    pub input: f64,
    pub cached_input: f64,
    pub output: f64,
    pub provider: String,
}

impl ModelPrice {
    pub fn new(input: f64, cached_input: f64, output: f64, provider: &str) -> Self {
        ModelPrice {
            input,
            cached_input,
            output,
            provider: provider.to_string(),
        }
    }

    /// Cost in USD. `input_tokens` is the total input and already includes cached tokens.
    pub fn cost(&self, input_tokens: i128, cached_input_tokens: i128, output_tokens: i128) -> f64 {
        let uncached = (input_tokens - cached_input_tokens) as f64;
        let cached = cached_input_tokens as f64;
        let output = output_tokens as f64;
        ((uncached * self.input) + (cached * self.cached_input) + (output * self.output))
            / 1_000_000.0
    }

    /// USD saved by serving cached input tokens instead of paying the full input rate.
    pub fn cache_savings(&self, cached_input_tokens: i128) -> f64 {
        let discount = (self.input - self.cached_input).max(0.0);
        (cached_input_tokens as f64) * discount / 1_000_000.0
    }
}

/// (model id, provider, input $/1M, cached_input $/1M, output $/1M)
const BUILTIN_ROWS: [(&str, &str, f64, f64, f64); 25] = [
    // OpenAI
    ("gpt-5", "openai", 1.25, 0.125, 10.00),
    ("gpt-5-mini", "openai", 0.25, 0.025, 2.00),
    ("gpt-5-nano", "openai", 0.05, 0.005, 0.40),
    ("gpt-4.1", "openai", 2.00, 0.50, 8.00),
    ("gpt-4.1-mini", "openai", 0.40, 0.10, 1.60),
    ("gpt-4.1-nano", "openai", 0.10, 0.025, 0.40),
    ("gpt-4o", "openai", 2.50, 1.25, 10.00),
    ("gpt-4o-mini", "openai", 0.15, 0.075, 0.60),
    ("o3", "openai", 2.00, 0.50, 8.00),
    ("o3-mini", "openai", 1.10, 0.55, 4.40),
    ("o4-mini", "openai", 1.10, 0.275, 4.40),
    // Anthropic
    ("claude-opus-4-5", "anthropic", 5.00, 0.50, 25.00),
    ("claude-sonnet-4-5", "anthropic", 3.00, 0.30, 15.00),
    ("claude-haiku-4-5", "anthropic", 1.00, 0.10, 5.00),
    ("claude-opus-4-1", "anthropic", 15.00, 1.50, 75.00),
    ("claude-opus-4", "anthropic", 15.00, 1.50, 75.00),
    ("claude-sonnet-4", "anthropic", 3.00, 0.30, 15.00),
    ("claude-3-5-sonnet", "anthropic", 3.00, 0.30, 15.00),
    ("claude-3-5-haiku", "anthropic", 0.80, 0.08, 4.00),
    ("claude-3-haiku", "anthropic", 0.25, 0.03, 1.25),
    // Google
    ("gemini-2.5-pro", "google", 1.25, 0.31, 10.00),
    ("gemini-2.5-flash", "google", 0.30, 0.075, 2.50),
    ("gemini-2.5-flash-lite", "google", 0.10, 0.025, 0.40),
    ("gemini-2.0-flash", "google", 0.10, 0.025, 0.40),
    ("gemini-2.0-flash-lite", "google", 0.075, 0.01875, 0.30),
];

/// A model -> price lookup with fuzzy matching for dated model ids.
#[derive(Debug, Clone, PartialEq)]
pub struct PricingTable {
    pub models: Vec<(String, ModelPrice)>,
    pub updated_at: String,
    pub source: String,
    pub note: String,
}

impl PricingTable {
    pub fn empty(models: Vec<(String, ModelPrice)>, updated_at: &str) -> Self {
        PricingTable {
            models,
            updated_at: updated_at.to_string(),
            source: "builtin".to_string(),
            note: PRICING_NOTE.to_string(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&ModelPrice> {
        self.models.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    /// Resolve `model` to a pricing key.
    ///
    /// Returns `(key, kind)` where `kind` is `"exact"`, `"casefold"` or `"prefix"`.
    pub fn resolve(&self, model: &str) -> (Option<String>, Option<&'static str>) {
        if self.get(model).is_some() {
            return (Some(model.to_string()), Some("exact"));
        }
        let lowered = model.to_lowercase();
        for (key, _) in &self.models {
            if key.to_lowercase() == lowered {
                return (Some(key.clone()), Some("casefold"));
            }
        }
        let mut best_key: Option<String> = None;
        let mut best_len: i64 = -1;
        for (key, _) in &self.models {
            let k = key.to_lowercase();
            let klen = k.chars().count() as i64;
            if klen <= best_len {
                continue;
            }
            if lowered.starts_with(&format!("{k}-"))
                || lowered.starts_with(&format!("{k}@"))
                || lowered.starts_with(&format!("{k}:"))
            {
                best_key = Some(key.clone());
                best_len = klen;
            }
        }
        if best_key.is_some() {
            return (best_key, Some("prefix"));
        }
        (None, None)
    }

    /// Built-in rows stay in provider order; extra rows follow alphabetically.
    pub fn sorted_names(&self) -> Vec<String> {
        let mut order: Vec<String> = Vec::new();
        for (name, _, _, _, _) in BUILTIN_ROWS.iter() {
            if self.get(name).is_some() {
                order.push((*name).to_string());
            }
        }
        let mut extras: Vec<String> = self
            .models
            .iter()
            .map(|(k, _)| k.clone())
            .filter(|name| !order.contains(name))
            .collect();
        extras.sort();
        order.extend(extras);
        order
    }
}

/// Return a fresh copy of the built-in reference pricing table.
pub fn builtin_pricing() -> PricingTable {
    let models = BUILTIN_ROWS
        .iter()
        .map(|(name, provider, inp, cached, out)| {
            (
                (*name).to_string(),
                ModelPrice::new(*inp, *cached, *out, provider),
            )
        })
        .collect();
    PricingTable {
        models,
        updated_at: PRICING_UPDATED_AT.to_string(),
        source: "builtin".to_string(),
        note: PRICING_NOTE.to_string(),
    }
}

fn price_number(
    entry: &[(String, JsonValue)],
    key: &str,
    model: &str,
    required: bool,
) -> Result<Option<f64>, PricingError> {
    let Some((_, value)) = entry.iter().find(|(k, _)| k == key) else {
        if required {
            return Err(PricingError(format!(
                "model '{model}': missing required key '{key}'"
            )));
        }
        return Ok(None);
    };
    let number = match value {
        JsonValue::Bool(_) => {
            return Err(PricingError(format!(
                "model '{model}': '{key}' must be a number"
            )))
        }
        JsonValue::Int(v) => *v as f64,
        JsonValue::BigInt(digits) => digits.parse::<f64>().unwrap_or(f64::INFINITY),
        JsonValue::Float(v) => *v,
        _ => {
            return Err(PricingError(format!(
                "model '{model}': '{key}' must be a number"
            )))
        }
    };
    if !number.is_finite() || number < 0.0 {
        return Err(PricingError(format!(
            "model '{model}': '{key}' must be a finite number >= 0"
        )));
    }
    Ok(Some(number))
}

/// Load a custom pricing JSON file and merge it over the built-in table.
pub fn load_pricing_file(path: &str) -> Result<PricingTable, PricingError> {
    let fs_path = crate::pytext::normalise_path(path);
    let bytes = fs::read(&fs_path).map_err(|e| {
        PricingError(format!(
            "cannot read pricing file {path}: {}",
            os_error_message(&e, &fs_path)
        ))
    })?;
    let text = decode_utf8_sig(&bytes)
        .map_err(|_| PricingError(format!("{path}: file is not valid UTF-8 text")))?;
    let data = match json_parse(&text) {
        Ok(v) => v,
        Err(JsonError { msg, line, col, .. }) => {
            return Err(PricingError(format!(
                "{path}: invalid JSON at line {line} column {col}: {msg}"
            )))
        }
    };
    let JsonValue::Object(_entries) = &data else {
        return Err(PricingError(format!(
            "{path}: top-level JSON value must be an object"
        )));
    };
    let base_table = builtin_pricing();
    let mode_value = data.get("mode");
    let mode = match mode_value {
        None => "merge",
        Some(JsonValue::Str(s)) if s == "merge" || s == "replace" => s.as_str(),
        Some(other) => {
            return Err(PricingError(format!(
                "{path}: 'mode' must be \"merge\" or \"replace\", got {}",
                py_repr_value(other)
            )))
        }
    };
    let raw_models = match data.get("models") {
        Some(JsonValue::Object(list)) if !list.is_empty() => list,
        _ => {
            return Err(PricingError(format!(
                "{path}: 'models' must be a non-empty object"
            )))
        }
    };
    let mut parsed: Vec<(String, ModelPrice)> = Vec::new();
    for (name, entry) in raw_models {
        if py_strip(name).is_empty() {
            return Err(PricingError(format!(
                "{path}: model names must be non-empty strings"
            )));
        }
        let JsonValue::Object(entry_fields) = entry else {
            return Err(PricingError(format!(
                "{path}: model '{name}' must be an object"
            )));
        };
        let inp = price_number(entry_fields, "input", name, true)?.unwrap();
        let out = price_number(entry_fields, "output", name, true)?.unwrap();
        let cached = match price_number(entry_fields, "cached_input", name, false)? {
            Some(v) => v,
            None => inp,
        };
        if cached > inp {
            return Err(PricingError(format!(
                "{path}: model '{name}': cached_input ({}) cannot exceed input ({})",
                py_float_repr(cached),
                py_float_repr(inp)
            )));
        }
        let provider_value = entry_fields
            .iter()
            .find(|(k, _)| k == "provider")
            .map(|(_, v)| v);
        let provider: String = match provider_value {
            Some(JsonValue::Null) | None => {
                let inherited = if mode == "merge" {
                    base_table.get(name).map(|p| p.provider.clone())
                } else {
                    None
                };
                inherited.unwrap_or_else(|| "custom".to_string())
            }
            Some(JsonValue::Str(s)) => s.clone(),
            Some(_) => {
                return Err(PricingError(format!(
                    "{path}: model '{name}': 'provider' must be a string"
                )))
            }
        };
        let key = py_strip(name).to_string();
        let price = ModelPrice {
            input: inp,
            cached_input: cached,
            output: out,
            provider,
        };
        if let Some(slot) = parsed.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = price;
        } else {
            parsed.push((key, price));
        }
    }

    let mut models: Vec<(String, ModelPrice)>;
    let updated_at: String;
    let note: String;
    if mode == "replace" {
        models = parsed;
        updated_at = data
            .get("updated_at")
            .map(py_str_value)
            .unwrap_or_else(|| "unknown".to_string());
        note = data
            .get("note")
            .map(py_str_value)
            .unwrap_or_else(|| PRICING_NOTE.to_string());
    } else {
        models = base_table.models.clone();
        for (k, v) in parsed {
            if let Some(slot) = models.iter_mut().find(|(name, _)| *name == k) {
                slot.1 = v;
            } else {
                models.push((k, v));
            }
        }
        updated_at = data
            .get("updated_at")
            .map(py_str_value)
            .unwrap_or_else(|| base_table.updated_at.clone());
        note = data
            .get("note")
            .map(py_str_value)
            .unwrap_or_else(|| base_table.note.clone());
    }
    Ok(PricingTable {
        models,
        updated_at,
        source: path.to_string(),
        note,
    })
}
