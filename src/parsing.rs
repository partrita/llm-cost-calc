//! Read token-usage records from JSONL / NDJSON / CSV / JSON files and directories.
//!
//! Convention: `input_tokens` is the **total** input (prompt) tokens and already
//! includes `cached_input_tokens`. Every record becomes one `UsageRecord`
//! with the calendar date written in the timestamp (the first `YYYY-MM-DD`).

use std::fs;
use std::path::Path as FsPath;

use crate::csv::{norm_key, norm_key_ref, parse_csv};
use crate::isodate::{valid_date, valid_isoformat_tail};
use crate::json::{parse as json_parse, py_float_repr, JsonError, JsonValue};
use crate::pytext::{
    decode_utf8_sig, join_display, normalise_path, os_error_message, path_suffix, py_repr_str,
    py_strip, py_type_name,
};

pub const SUPPORTED_SUFFIXES: [&str; 4] = [".jsonl", ".ndjson", ".csv", ".json"];
const SKIP_DIR_NAMES: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".venv",
    "venv",
    "node_modules",
    "__pycache__",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
];

pub const FIELD_ALIASES: [(&str, &[&str]); 5] = [
    (
        "timestamp",
        &["timestamp", "ts", "time", "datetime", "created_at", "date"],
    ),
    ("model", &["model", "model_name", "model_id"]),
    (
        "input_tokens",
        &["input_tokens", "prompt_tokens", "input", "prompt"],
    ),
    (
        "output_tokens",
        &["output_tokens", "completion_tokens", "output", "completion"],
    ),
    (
        "cached_input_tokens",
        &[
            "cached_input_tokens",
            "cache_read_input_tokens",
            "cache_read_tokens",
            "cached_tokens",
            "cache_read",
            "cached_input",
        ],
    ),
];
const REQUIRED_FIELDS: [&str; 4] = ["timestamp", "model", "input_tokens", "output_tokens"];

fn aliases_of(field: &str) -> &'static [&'static str] {
    FIELD_ALIASES
        .iter()
        .find(|(f, _)| *f == field)
        .map(|(_, a)| *a)
        .unwrap_or(&[])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputError(pub String);

impl std::fmt::Display for InputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageRecord {
    pub timestamp: String,
    pub date: String,
    pub model: String,
    pub input_tokens: i128,
    pub cached_input_tokens: i128,
    pub output_tokens: i128,
    pub source: String,
    pub line: usize,
}

#[derive(Debug, Clone, Default)]
pub struct LoadedUsage {
    pub records: Vec<UsageRecord>,
    pub files: Vec<String>,
}

fn py_list_repr(items: &[&str]) -> String {
    let parts: Vec<String> = items.iter().map(|s| py_repr_str(s)).collect();
    format!("[{}]", parts.join(", "))
}

fn parse_py_int_i128(cleaned: &str) -> Option<i128> {
    let s = py_strip(cleaned);
    if s.is_empty() {
        return None;
    }
    let (neg, body) = if let Some(rest) = s.strip_prefix('+') {
        (false, rest)
    } else if let Some(rest) = s.strip_prefix('-') {
        (true, rest)
    } else {
        (false, s)
    };
    if body.is_empty() {
        return None;
    }
    let mut digits = String::with_capacity(body.len());
    for ch in body.chars() {
        let d = ch.to_digit(10)?;
        digits.push(char::from_digit(d, 10)?);
    }
    // Python ints are unbounded; saturate to i128 for absurdly large inputs.
    match digits.parse::<i128>() {
        Ok(v) => Some(if neg { -v } else { v }),
        Err(_) => Some(if neg { i128::MIN } else { i128::MAX }),
    }
}

fn parse_int(value: &JsonValue, field: &str, where_str: &str) -> Result<i128, InputError> {
    let number: i128 = match value {
        JsonValue::Bool(_) => {
            return Err(InputError(format!(
                "{where_str}: '{field}' must be an integer, got a boolean"
            )))
        }
        JsonValue::Int(v) => *v as i128,
        JsonValue::BigInt(digits) => digits.parse::<i128>().map_err(|_| {
            InputError(format!(
                "{where_str}: '{field}' must be an integer, got {digits}"
            ))
        })?,
        JsonValue::Float(v) => {
            if !v.is_finite() || v.fract() != 0.0 {
                return Err(InputError(format!(
                    "{where_str}: '{field}' must be an integer, got {}",
                    py_float_repr(*v)
                )));
            }
            *v as i128
        }
        JsonValue::Str(s) => {
            let cleaned: String = py_strip(s)
                .chars()
                .filter(|c| *c != ',' && *c != '_')
                .collect();
            if cleaned.is_empty() {
                return Err(InputError(format!("{where_str}: '{field}' is empty")));
            }
            match parse_py_int_i128(&cleaned) {
                Some(n) => n,
                None => {
                    return Err(InputError(format!(
                        "{where_str}: '{field}' must be an integer, got {}",
                        py_repr_str(s)
                    )))
                }
            }
        }
        other => {
            return Err(InputError(format!(
                "{where_str}: '{field}' must be an integer, got {}",
                py_type_name(other)
            )))
        }
    };
    if number < 0 {
        return Err(InputError(format!(
            "{where_str}: '{field}' must be >= 0, got {number}"
        )));
    }
    Ok(number)
}

fn parse_timestamp(value: &JsonValue, where_str: &str) -> Result<(String, String), InputError> {
    let JsonValue::Str(raw) = value else {
        return Err(InputError(format!(
            "{where_str}: 'timestamp' must be an ISO-8601 string, got {}",
            py_type_name(value)
        )));
    };
    let text = py_strip(raw).to_string();
    let bytes = text.as_bytes();
    let prefix_ok = !text.contains('\n')
        && bytes.len() >= 10
        && bytes[0..4].iter().all(|b| b.is_ascii_digit())
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(|b| b.is_ascii_digit())
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(|b| b.is_ascii_digit());
    if !prefix_ok {
        return Err(InputError(format!(
            "{where_str}: timestamp must start with YYYY-MM-DD, got {}",
            py_repr_str(raw)
        )));
    }
    let year: i64 = text[0..4].parse().unwrap_or(0);
    let month: i64 = text[5..7].parse().unwrap_or(0);
    let day: i64 = text[8..10].parse().unwrap_or(0);
    if !valid_date(year, month, day) {
        return Err(InputError(format!(
            "{where_str}: invalid calendar date in timestamp {}",
            py_repr_str(raw)
        )));
    }
    let rest = &text[10..];
    if !rest.is_empty() {
        // Python: `iso = text[:-1] + "+00:00" if text.endswith(("Z", "z")) else text`
        let ok = if text.ends_with('Z') || text.ends_with('z') {
            let iso = format!("{}+00:00", &text[..text.len() - 1]);
            valid_isoformat_tail(&iso[10..])
        } else {
            valid_isoformat_tail(rest)
        };
        if !ok {
            return Err(InputError(format!(
                "{where_str}: invalid timestamp {}",
                py_repr_str(raw)
            )));
        }
    }
    Ok((format!("{year:04}-{month:02}-{day:02}"), text))
}

fn build_record(
    row: &[(String, JsonValue)],
    source: &str,
    line: usize,
) -> Result<UsageRecord, InputError> {
    let mut normalized: Vec<(std::borrow::Cow<'_, str>, &JsonValue)> = Vec::new();
    for (raw_key, value) in row {
        let key = norm_key_ref(raw_key);
        if !normalized.iter().any(|(k, _)| k.as_ref() == key.as_ref()) {
            normalized.push((key, value));
        }
    }
    let mut picked: Vec<(&str, Option<&JsonValue>)> = Vec::new();
    for (canonical, aliases) in FIELD_ALIASES.iter() {
        let mut chosen: Option<&JsonValue> = None;
        for alias in *aliases {
            if let Some((_, value)) = normalized.iter().find(|(k, _)| k.as_ref() == *alias) {
                let is_empty_str = matches!(value, JsonValue::Str(s) if s.is_empty());
                if !matches!(value, JsonValue::Null) && !is_empty_str {
                    chosen = Some(value);
                    break;
                }
            }
        }
        picked.push((canonical, chosen));
    }
    let get = |name: &str| -> Option<&JsonValue> {
        picked
            .iter()
            .find(|(f, _)| *f == name)
            .and_then(|(_, v)| *v)
    };

    let where_str = format!("{source}:{line}");
    let missing: Vec<&str> = REQUIRED_FIELDS
        .iter()
        .copied()
        .filter(|f| get(f).is_none())
        .collect();
    if !missing.is_empty() {
        let missing_text = missing.join(", ");
        let alias_parts: Vec<String> = missing
            .iter()
            .map(|f| format!("{f}={}", py_list_repr(aliases_of(f))))
            .collect();
        return Err(InputError(format!(
            "{where_str}: missing required field(s): {missing_text} (accepted aliases: {})",
            alias_parts.join("; ")
        )));
    }

    let (day, timestamp) = parse_timestamp(get("timestamp").unwrap(), &where_str)?;

    let model_raw = get("model").unwrap();
    let JsonValue::Str(model_str) = model_raw else {
        return Err(InputError(format!(
            "{where_str}: 'model' must be a non-empty string"
        )));
    };
    let model_trimmed = py_strip(model_str);
    if model_trimmed.is_empty() {
        return Err(InputError(format!(
            "{where_str}: 'model' must be a non-empty string"
        )));
    }
    let model = model_trimmed.to_string();

    let input_tokens = parse_int(get("input_tokens").unwrap(), "input_tokens", &where_str)?;
    let output_tokens = parse_int(get("output_tokens").unwrap(), "output_tokens", &where_str)?;
    let cached = match get("cached_input_tokens") {
        None => 0,
        Some(v) => parse_int(v, "cached_input_tokens", &where_str)?,
    };
    if cached > input_tokens {
        return Err(InputError(format!(
            "{where_str}: cached_input_tokens ({cached}) exceeds input_tokens ({input_tokens}); input_tokens must include cached tokens"
        )));
    }
    Ok(UsageRecord {
        timestamp,
        date: day,
        model,
        input_tokens,
        cached_input_tokens: cached,
        output_tokens,
        source: source.to_string(),
        line,
    })
}

fn read_text(path: &str, display: &str) -> Result<String, InputError> {
    let bytes = fs::read(path).map_err(|e| {
        InputError(format!(
            "cannot read {display}: {}",
            os_error_message(&e, display)
        ))
    })?;
    let text = decode_utf8_sig(&bytes)
        .map_err(|_| InputError(format!("{display}: file is not valid UTF-8 text")))?;
    // Path.read_text() uses universal newlines: CRLF and lone CR become LF.
    Ok(crate::pytext::universal_newlines(&text))
}

fn load_jsonl(path: &str, display: &str) -> Result<Vec<UsageRecord>, InputError> {
    let text = read_text(path, display)?;
    let mut records = Vec::new();
    for (idx, raw) in crate::pytext::py_splitlines(&text).iter().enumerate() {
        let lineno = idx + 1;
        let line = py_strip(raw);
        if line.is_empty() {
            continue;
        }
        let obj = match json_parse(line) {
            Ok(v) => v,
            Err(JsonError { msg, .. }) => {
                return Err(InputError(format!(
                    "{display}:{lineno}: invalid JSON: {msg}"
                )))
            }
        };
        let JsonValue::Object(entries) = &obj else {
            return Err(InputError(format!(
                "{display}:{lineno}: each JSONL line must be a JSON object"
            )));
        };
        records.push(build_record(entries, display, lineno)?);
    }
    Ok(records)
}

fn load_csv(path: &str, display: &str) -> Result<Vec<UsageRecord>, InputError> {
    let text = read_text(path, display)?;
    if py_strip(&text).is_empty() {
        return Err(InputError(format!("{display}: empty CSV file")));
    }
    let rows = parse_csv(&text).map_err(|(msg, line_num)| {
        InputError(format!("{display}:{line_num}: CSV parse error: {msg}"))
    })?;
    let mut header: Option<Vec<String>> = None;
    let mut records: Vec<UsageRecord> = Vec::new();
    for (row, line_num) in rows {
        if row.is_empty() || row.iter().all(|cell| py_strip(cell).is_empty()) {
            continue;
        }
        if header.is_none() {
            let header_norm: Vec<String> = row.iter().map(|cell| norm_key(cell)).collect();
            let mut missing_columns: Vec<String> = Vec::new();
            for field in REQUIRED_FIELDS {
                let aliases = aliases_of(field);
                if !aliases
                    .iter()
                    .any(|alias| header_norm.iter().any(|h| h == alias))
                {
                    missing_columns.push(format!("{field} (one of {})", aliases.join(", ")));
                }
            }
            if !missing_columns.is_empty() {
                return Err(InputError(format!(
                    "{display}: CSV header is missing required column(s): {}",
                    missing_columns.join("; ")
                )));
            }
            header = Some(header_norm);
            continue;
        }
        let header_ref = header.as_ref().unwrap();
        if row.len() != header_ref.len() {
            return Err(InputError(format!(
                "{display}:{line_num}: expected {} columns, got {}",
                header_ref.len(),
                row.len()
            )));
        }
        // dict(zip(header, row)): duplicate header names keep the first position, last value.
        let mut mapping: Vec<(String, JsonValue)> = Vec::new();
        for (name, cell) in header_ref.iter().zip(row.iter()) {
            let value = JsonValue::Str(cell.clone());
            if let Some(slot) = mapping.iter_mut().find(|(k, _)| k == name) {
                slot.1 = value;
            } else {
                mapping.push((name.clone(), value));
            }
        }
        records.push(build_record(&mapping, display, line_num)?);
    }
    if header.is_none() {
        return Err(InputError(format!("{display}: CSV file has no header row")));
    }
    Ok(records)
}

fn load_json(path: &str, display: &str) -> Result<Vec<UsageRecord>, InputError> {
    let text = read_text(path, display)?;
    let data = match json_parse(&text) {
        Ok(v) => v,
        Err(JsonError { msg, line, col, .. }) => {
            return Err(InputError(format!(
                "{display}: invalid JSON at line {line} column {col}: {msg}"
            )))
        }
    };
    let items: &Vec<JsonValue> = match &data {
        JsonValue::Object(_) => {
            if let Some(JsonValue::Array(list)) = data.get("records") {
                list
            } else {
                return Err(InputError(format!(
                    "{display}: JSON input must be an array of records or {{\"records\": [...]}}"
                )));
            }
        }
        JsonValue::Array(list) => list,
        _ => {
            return Err(InputError(format!(
                "{display}: JSON input must be an array of records or {{\"records\": [...]}}"
            )))
        }
    };
    let mut records = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let JsonValue::Object(entries) = item else {
            return Err(InputError(format!(
                "{display}: record #{} must be a JSON object",
                idx + 1
            )));
        };
        records.push(build_record(entries, display, idx + 1)?);
    }
    Ok(records)
}

fn load_file(path: &str, display: &str) -> Result<Vec<UsageRecord>, InputError> {
    let suffix = path_suffix(path).to_lowercase();
    match suffix.as_str() {
        ".jsonl" | ".ndjson" => load_jsonl(path, display),
        ".csv" => load_csv(path, display),
        ".json" => load_json(path, display),
        _ => {
            let normalised = normalise_path(path);
            let name = normalised
                .rsplit('/')
                .next()
                .unwrap_or(normalised.as_str())
                .to_string();
            let shown = if suffix.is_empty() { name } else { suffix };
            Err(InputError(format!(
                "unsupported file type '{shown}' for {display} (supported: {})",
                SUPPORTED_SUFFIXES.join(", ")
            )))
        }
    }
}

fn has_supported_suffix(path: &str) -> bool {
    SUPPORTED_SUFFIXES.contains(&path_suffix(path).to_lowercase().as_str())
}

fn walk_dir(dir_display: &str, rel_prefix: &str, out: &mut Vec<(String, String)>) {
    let Ok(rd) = fs::read_dir(dir_display) else {
        return;
    };
    let mut dirs: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let child = join_display(dir_display, &name);
        let ft = entry.file_type().ok();
        let is_symlink = ft.map(|t| t.is_symlink()).unwrap_or(false);
        let is_dir = if is_symlink {
            fs::metadata(&child).map(|m| m.is_dir()).unwrap_or(false)
        } else {
            ft.map(|t| t.is_dir()).unwrap_or(false)
        };
        if is_dir {
            if !is_symlink {
                dirs.push(name);
            }
        } else {
            files.push(name);
        }
    }
    dirs.sort();
    files.sort();
    for name in files {
        let child = join_display(dir_display, &name);
        if has_supported_suffix(&child)
            && fs::metadata(&child).map(|m| m.is_file()).unwrap_or(false)
        {
            let rel = if rel_prefix.is_empty() {
                name.clone()
            } else {
                format!("{rel_prefix}/{name}")
            };
            out.push((rel, child));
        }
    }
    for name in dirs {
        if SKIP_DIR_NAMES.contains(&name.as_str()) {
            continue;
        }
        let child = join_display(dir_display, &name);
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{rel_prefix}/{name}")
        };
        walk_dir(&child, &rel, out);
    }
}

fn collect_directory(directory: &str, given: &str) -> Result<Vec<String>, InputError> {
    let mut found: Vec<(String, String)> = Vec::new();
    walk_dir(directory, "", &mut found);
    found.sort_by(|a, b| a.0.cmp(&b.0));
    if found.is_empty() {
        return Err(InputError(format!(
            "no usage files ({}) found under {given}",
            SUPPORTED_SUFFIXES.join(", ")
        )));
    }
    Ok(found.into_iter().map(|(_, display)| display).collect())
}

/// Load all usage records from the given files and directories.
pub fn load_usage(paths: &[String]) -> Result<LoadedUsage, InputError> {
    let mut records: Vec<UsageRecord> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for given in paths {
        let norm = normalise_path(given);
        let exists = FsPath::new(&norm).exists();
        if !exists {
            return Err(InputError(format!("input not found: {given}")));
        }
        let is_dir = fs::metadata(&norm).map(|m| m.is_dir()).unwrap_or(false);
        let is_file = fs::metadata(&norm).map(|m| m.is_file()).unwrap_or(false);
        if is_dir {
            let directory = norm.clone();
            for candidate in collect_directory(&directory, given)? {
                let display = candidate.clone();
                records.extend(load_file(&candidate, &display)?);
                files.push(display);
            }
        } else if is_file {
            let display = norm.clone();
            records.extend(load_file(&display, &display)?);
            files.push(display);
        } else {
            return Err(InputError(format!(
                "input is neither a file nor a directory: {given}"
            )));
        }
    }
    if records.is_empty() {
        return Err(InputError(format!(
            "no usage records found in: {}",
            paths.join(", ")
        )));
    }
    Ok(LoadedUsage { records, files })
}
