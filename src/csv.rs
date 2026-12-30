//! Port of Python's `csv.reader` (excel dialect, default options) as used by
//! `csv.reader(io.StringIO(text))`, including `line_num` semantics and the
//! lone-CR error message.

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    StartRecord,
    StartField,
    InField,
    InQuoted,
    QuoteInQuoted,
    EatCrnl,
}

/// Parse the full text. Returns rows as `(fields, line_num)` in order, or the
/// error `(message, line_num)` where `message` is `str(exc)` for `csv.Error`.
pub type CsvRow = (Vec<String>, usize);
pub type CsvError = (String, usize);

pub fn parse_csv(text: &str) -> Result<Vec<CsvRow>, CsvError> {
    let mut rows: Vec<CsvRow> = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut state = State::StartRecord;
    let mut line: usize = 0;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    let n = chars.len();
    let mut last_char: Option<char> = None;

    while i < n {
        let c = chars[i];
        last_char = Some(c);
        match state {
            State::EatCrnl => {
                if c == '\n' {
                    state = State::StartRecord;
                } else if c == '\r' {
                    // stay in EAT_CRNL
                } else {
                    return Err((
                        "new-line character seen in unquoted field - do you need to open the file with newline=''?".to_string(),
                        line,
                    ));
                }
            }
            State::StartRecord => {
                if c == '\n' {
                    line += 1;
                    rows.push((Vec::new(), line));
                } else if c == '\r' {
                    line += 1;
                    rows.push((Vec::new(), line));
                    state = State::EatCrnl;
                } else {
                    state = State::StartField;
                    continue; // reprocess this char in StartField
                }
            }
            State::StartField => {
                if c == '\n' {
                    line += 1;
                    fields.push(cur.clone());
                    cur.clear();
                    rows.push((fields.clone(), line));
                    fields.clear();
                    state = State::StartRecord;
                } else if c == '\r' {
                    line += 1;
                    fields.push(cur.clone());
                    cur.clear();
                    rows.push((fields.clone(), line));
                    fields.clear();
                    state = State::EatCrnl;
                } else if c == ',' {
                    fields.push(cur.clone());
                    cur.clear();
                } else if c == '"' {
                    state = State::InQuoted;
                } else {
                    cur.push(c);
                    state = State::InField;
                }
            }
            State::InField => {
                if c == ',' {
                    fields.push(cur.clone());
                    cur.clear();
                    state = State::StartField;
                } else if c == '\n' {
                    line += 1;
                    fields.push(cur.clone());
                    cur.clear();
                    rows.push((fields.clone(), line));
                    fields.clear();
                    state = State::StartRecord;
                } else if c == '\r' {
                    line += 1;
                    fields.push(cur.clone());
                    cur.clear();
                    rows.push((fields.clone(), line));
                    fields.clear();
                    state = State::EatCrnl;
                } else {
                    cur.push(c);
                }
            }
            State::InQuoted => {
                if c == '"' {
                    state = State::QuoteInQuoted;
                } else {
                    if c == '\n' {
                        line += 1;
                    }
                    cur.push(c);
                }
            }
            State::QuoteInQuoted => {
                if c == '"' {
                    cur.push('"');
                    state = State::InQuoted;
                } else if c == ',' {
                    fields.push(cur.clone());
                    cur.clear();
                    state = State::StartField;
                } else if c == '\n' {
                    line += 1;
                    fields.push(cur.clone());
                    cur.clear();
                    rows.push((fields.clone(), line));
                    fields.clear();
                    state = State::StartRecord;
                } else if c == '\r' {
                    line += 1;
                    fields.push(cur.clone());
                    cur.clear();
                    rows.push((fields.clone(), line));
                    fields.clear();
                    state = State::EatCrnl;
                } else {
                    cur.push(c);
                    state = State::InField;
                }
            }
        }
        i += 1;
    }

    // EOF: flush a pending record (lenient about an unterminated quote).
    if matches!(
        state,
        State::StartField | State::InField | State::InQuoted | State::QuoteInQuoted
    ) {
        fields.push(cur);
        let line_num = if matches!(last_char, Some('\n') | Some('\r')) {
            line
        } else {
            line + 1
        };
        rows.push((fields, line_num));
    }
    Ok(rows)
}

/// `re.sub(r"[\s\-]+", "_", key.strip().lower())`, borrowed when the key is already
/// in canonical lower-case snake form (the common case for JSON logs).
pub fn norm_key_ref(key: &str) -> std::borrow::Cow<'_, str> {
    let trimmed = crate::pytext::py_strip(key);
    if !trimmed.is_empty()
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return std::borrow::Cow::Borrowed(trimmed);
    }
    std::borrow::Cow::Owned(norm_key_owned(trimmed))
}

/// `re.sub(r"[\s\-]+", "_", key.strip().lower())`
pub fn norm_key(key: &str) -> String {
    norm_key_ref(key).into_owned()
}

fn norm_key_owned(key: &str) -> String {
    let lowered: String = key.chars().flat_map(|c| c.to_lowercase()).collect();
    let mut out = String::with_capacity(lowered.len());
    let mut pending = false;
    for ch in lowered.chars() {
        if crate::pytext::is_py_space(ch) || ch == '-' {
            pending = true;
            continue;
        }
        if pending {
            out.push('_');
            pending = false;
        }
        out.push(ch);
    }
    if pending {
        out.push('_');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<(Vec<String>, usize)> {
        parse_csv(text).unwrap()
    }

    #[test]
    fn parses_excel_dialect_rows_and_line_numbers() {
        assert_eq!(
            rows("a,b\n1,2\n"),
            vec![
                (vec!["a".to_string(), "b".to_string()], 1),
                (vec!["1".to_string(), "2".to_string()], 2),
            ]
        );
        assert_eq!(
            rows("a,b\r\n1,2\r\n"),
            vec![
                (vec!["a".to_string(), "b".to_string()], 1),
                (vec!["1".to_string(), "2".to_string()], 2),
            ]
        );
        assert_eq!(
            rows("a,b\n\n1,2\n"),
            vec![
                (vec!["a".to_string(), "b".to_string()], 1),
                (vec![], 2),
                (vec!["1".to_string(), "2".to_string()], 3),
            ]
        );
    }

    #[test]
    fn handles_quotes_newlines_and_lenient_trailing_text() {
        assert_eq!(
            rows("a,\"b\nc\",d\n1,2,3\n")[0],
            (
                vec!["a".to_string(), "b\nc".to_string(), "d".to_string()],
                2
            )
        );
        assert_eq!(rows("a,\"unterminated\n")[0].0, vec!["a", "unterminated\n"]);
        assert_eq!(rows("a,\"x\"\"y\",z\n")[0].0, vec!["a", "x\"y", "z"]);
        assert_eq!(rows("a,\"x\"y,z\n")[0].0, vec!["a", "xy", "z"]);
        assert_eq!(rows("a,b,\n")[0].0, vec!["a", "b", ""]);
        assert_eq!(rows("a, \"b\",c\n")[0].0, vec!["a", " \"b\"", "c"]);
        assert_eq!(rows(" a ,b\n")[0].0, vec![" a ", "b"]);
    }

    #[test]
    fn eof_flushes_pending_record_with_right_line_number() {
        assert_eq!(
            rows("a,b"),
            vec![(vec!["a".to_string(), "b".to_string()], 1)]
        );
        assert_eq!(rows("a,b,")[0].0, vec!["a", "b", ""]);
        assert_eq!(rows("\"a\nb\"")[0], (vec!["a\nb".to_string()], 2));
        assert_eq!(rows("\"a\nb\n\"")[0].1, 3);
        assert_eq!(rows("\"a\nb\n")[0].1, 2);
        assert!(rows("").is_empty());
    }

    #[test]
    fn lone_cr_error_matches_python_csv() {
        let err = parse_csv("a,b\r1,2\r").unwrap_err();
        assert_eq!(
            err.0,
            "new-line character seen in unquoted field - do you need to open the file with newline=''?"
        );
        assert_eq!(err.1, 1);
        // CR inside a quoted field is data, not a terminator.
        assert_eq!(rows("\"a\rb\",c\n")[0].0, vec!["a\rb", "c"]);
    }

    #[test]
    fn norm_key_matches_python() {
        assert_eq!(norm_key("  Input-Tokens "), "input_tokens");
        assert_eq!(norm_key("Completion  Tokens"), "completion_tokens");
        assert_eq!(norm_key("Cache-Read"), "cache_read");
        assert_eq!(norm_key("A--b"), "a_b");
        assert_eq!(norm_key("-lead-"), "_lead_");
    }
}
