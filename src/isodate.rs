//! Calendar-date validation and a port of CPython 3.12 `datetime.fromisoformat`
//! acceptance for timestamps whose date prefix is already `YYYY-MM-DD`.
//!
//! `parse_isoformat` mirrors the permissive grammar CPython accepts (extended and
//! basic time forms, `.`/`,`/`:` fractional separators, a single arbitrary
//! separator character before an optional offset, offsets with `|offset| < 24h`).

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Number of days in `month` of `year` (0 when the month is out of range).
pub fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// True for a valid Python `date(year, month, day)` (years 1..=9999).
pub fn valid_date(year: i64, month: i64, day: i64) -> bool {
    (1..=9999).contains(&year)
        && (1..=12).contains(&month)
        && day >= 1
        && day <= days_in_month(year, month)
}

fn two_digits(chars: &[char], pos: usize) -> Option<i64> {
    let a = chars.get(pos)?;
    let b = chars.get(pos + 1)?;
    if !a.is_ascii_digit() || !b.is_ascii_digit() {
        return None;
    }
    Some(((a.to_digit(10).unwrap()) * 10 + b.to_digit(10).unwrap()) as i64)
}

struct Hms {
    h: i64,
    m: i64,
    s: i64,
    us: i64,
    end: usize,
    had_fraction: bool,
}

/// Port of CPython's `parse_hh_mm_ss_ff`.
fn parse_hh_mm_ss_ff(chars: &[char], start: usize) -> Option<Hms> {
    let n = chars.len();
    let h = two_digits(chars, start)?;
    let mut i = start + 2;
    if i >= n {
        return Some(Hms {
            h,
            m: 0,
            s: 0,
            us: 0,
            end: i,
            had_fraction: false,
        });
    }
    let m;
    let s;
    let mut us = 0i64;
    let mut had_fraction = false;

    let parse_fraction = |chars: &[char], mut j: usize| -> Option<(i64, usize)> {
        // chars[j] is '.' ',' or ':' and chars[j+1] is a digit.
        j += 1;
        let mut digits = String::new();
        while j < chars.len() && chars[j].is_ascii_digit() {
            if digits.len() < 6 {
                digits.push(chars[j]);
            }
            j += 1;
        }
        while digits.len() < 6 {
            digits.push('0');
        }
        let value: i64 = digits.parse().unwrap_or(0);
        Some((value, j))
    };

    let c = chars[i];
    if c == ':' {
        if let Some(mm) = two_digits(chars, i + 1) {
            m = mm;
            i += 3;
            if i >= n {
                return Some(Hms {
                    h,
                    m,
                    s: 0,
                    us: 0,
                    end: i,
                    had_fraction: false,
                });
            }
            let c2 = chars[i];
            if c2 == ':' {
                if let Some(ss) = two_digits(chars, i + 1) {
                    s = ss;
                    i += 3;
                    if i < n && matches!(chars[i], '.' | ',' | ':') {
                        if let Some(&next) = chars.get(i + 1) {
                            if next.is_ascii_digit() {
                                let (val, j) = parse_fraction(chars, i)?;
                                us = val;
                                had_fraction = true;
                                i = j;
                            }
                        }
                    }
                    return Some(Hms {
                        h,
                        m,
                        s,
                        us,
                        end: i,
                        had_fraction,
                    });
                }
                return Some(Hms {
                    h,
                    m,
                    s: 0,
                    us: 0,
                    end: i,
                    had_fraction: false,
                });
            }
            if matches!(c2, '.' | ',') {
                if let Some(&next) = chars.get(i + 1) {
                    if next.is_ascii_digit() {
                        let (val, j) = parse_fraction(chars, i)?;
                        us = val;
                        had_fraction = true;
                        i = j;
                    }
                }
            }
            return Some(Hms {
                h,
                m,
                s: 0,
                us,
                end: i,
                had_fraction,
            });
        }
        // ':' not followed by two digits: leave it for the caller.
        return Some(Hms {
            h,
            m: 0,
            s: 0,
            us: 0,
            end: i,
            had_fraction: false,
        });
    }
    if matches!(c, '.' | ',') {
        if let Some(&next) = chars.get(i + 1) {
            if next.is_ascii_digit() {
                let (val, j) = parse_fraction(chars, i)?;
                us = val;
                had_fraction = true;
                i = j;
            }
        }
        return Some(Hms {
            h,
            m: 0,
            s: 0,
            us,
            end: i,
            had_fraction,
        });
    }
    // Basic form: optional MM then SS directly after the hour.
    if let Some(mm) = two_digits(chars, i) {
        m = mm;
        i += 2;
        if i >= n {
            return Some(Hms {
                h,
                m,
                s: 0,
                us: 0,
                end: i,
                had_fraction: false,
            });
        }
        let c2 = chars[i];
        if let Some(ss) = two_digits(chars, i) {
            s = ss;
            i += 2;
            if i < n && matches!(chars[i], '.' | ',') {
                if let Some(&next) = chars.get(i + 1) {
                    if next.is_ascii_digit() {
                        let (val, j) = parse_fraction(chars, i)?;
                        us = val;
                        had_fraction = true;
                        i = j;
                    }
                }
            }
            return Some(Hms {
                h,
                m,
                s,
                us,
                end: i,
                had_fraction,
            });
        }
        if matches!(c2, '.' | ',') {
            if let Some(&next) = chars.get(i + 1) {
                if next.is_ascii_digit() {
                    let (val, j) = parse_fraction(chars, i)?;
                    us = val;
                    had_fraction = true;
                    i = j;
                }
            }
        }
        return Some(Hms {
            h,
            m,
            s: 0,
            us,
            end: i,
            had_fraction,
        });
    }
    Some(Hms {
        h,
        m: 0,
        s: 0,
        us: 0,
        end: i,
        had_fraction: false,
    })
}

fn parse_offset(chars: &[char], start: usize) -> bool {
    // start points at '+' or '-'.
    let sign = if chars[start] == '-' { -1i64 } else { 1i64 };
    let Some(hms) = parse_hh_mm_ss_ff(chars, start + 1) else {
        return false;
    };
    if hms.end != chars.len() {
        return false;
    }
    let total_us = (hms.h * 3600 + hms.m * 60 + hms.s) * 1_000_000 + hms.us;
    let signed = sign * total_us;
    signed > -86_400_000_000 && signed < 86_400_000_000
}

fn valid_time_and_tz(chars: &[char]) -> bool {
    // chars starts right after the date-time separator.
    let Some(hms) = parse_hh_mm_ss_ff(chars, 0) else {
        return false;
    };
    if hms.h > 23 || hms.m > 59 || hms.s > 59 {
        return false;
    }
    let i = hms.end;
    if i >= chars.len() {
        return true;
    }
    let c = chars[i];
    if c == 'Z' {
        return i + 1 == chars.len();
    }
    if c == '+' || c == '-' {
        return parse_offset(chars, i);
    }
    if hms.had_fraction {
        return false;
    }
    // One arbitrary separator character is allowed before the offset.
    let j = i + 1;
    if j >= chars.len() {
        return false;
    }
    let c2 = chars[j];
    if c2 == 'Z' {
        return j + 1 == chars.len();
    }
    if c2 == '+' || c2 == '-' {
        return parse_offset(chars, j);
    }
    false
}

/// Check the remainder of a timestamp after a valid `YYYY-MM-DD` prefix.
/// An empty remainder is accepted; otherwise it must parse like
/// `datetime.fromisoformat` does.
pub fn valid_isoformat_tail(tail: &str) -> bool {
    if tail.is_empty() {
        return true;
    }
    let chars: Vec<char> = tail.chars().collect();
    if chars.len() < 2 {
        // A separator alone leaves an empty time part.
        return false;
    }
    // chars[0] is the date/time separator (any single character).
    valid_time_and_tz(&chars[1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_validation() {
        assert!(valid_date(2020, 2, 29));
        assert!(!valid_date(2021, 2, 29));
        assert!(!valid_date(1900, 2, 29));
        assert!(valid_date(2000, 2, 29));
        assert!(!valid_date(0, 1, 1));
        assert!(!valid_date(2026, 13, 1));
        assert!(!valid_date(2026, 0, 10));
        assert!(valid_date(9999, 12, 31));
    }

    #[test]
    fn accepts_cpython_fromisoformat_forms() {
        for tail in [
            "",
            "T10",
            "T10:30",
            "T10:30:05",
            " 09:30:00",
            "_09:30:00",
            "：09:30:00",
            "T10:30:05.1234567",
            "T10:30:05,5",
            "T103005",
            "T1030",
            "T10:30:05Z",
            "T10:30:05+09:00",
            "T10:30:05+0900",
            "T10:30:05+09",
            "T10:30:05+09:00:30.5",
            "T10:30:05 +09:00",
            "T10:30:05\t+09:00",
            "T10:30:05x+09:00",
            "T10:30:05:+09:00",
            "T10:30:+09:00",
            "T10:Z",
            "T10:30:45:12",
            "T10:30.5",
            "T10.5",
            "T10:30:05+00:60",
            "T10:30:05+00:00:60",
            "T10:30:05-2359",
            "T10:30:05+23:59:59.999999",
            "T10:30:05+090030.5",
        ] {
            assert!(valid_isoformat_tail(tail), "expected valid: {tail:?}");
        }
    }

    #[test]
    fn rejects_invalid_forms() {
        for tail in [
            "T",
            "T24:00:00",
            "T23:60:00",
            "T23:59:60",
            "T10:30:05+24:00",
            "T10:30:05+23:59:60",
            "T10:30:05.",
            "T10:30:05,",
            "T1:30",
            "T10:3",
            "T10:30:5",
            "T10:30:05UTC",
            "T10:30:05+09:00Z",
            "T10:30:05  +09:00",
            "T10:30:05.5 +09:00",
            "T10:30:05.5z",
            "T10:30z",
            "T10:30:05ZZ",
            "T10:30:05 +09:00 ",
            "T10:30:.5",
            "T10:30::5",
            "T10:30:",
            "T10:30:45.",
            "T10.5:6",
            "T10:30:05+",
            "T10:30:05+0",
            "T10:30:05+09:0",
            "T10:30:05+0900:30",
            "T10:30:05+09:00:30.5:6",
            "T10:30:05+0930:5",
            "T10:30:05x",
            "T10x",
            "T10:30:05xx+09:00",
            "T103045:12",
            "T10:3045",
            "T1030:45",
            "T10-30-45",
            "T10:30-45x",
            "T103",
            "T1030456",
            "T10:",
            "T",
        ] {
            assert!(!valid_isoformat_tail(tail), "expected invalid: {tail:?}");
        }
    }
}
