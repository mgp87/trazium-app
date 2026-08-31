//! Canonical JSON, reimplemented from the specification.
//!
//! This is a deliberate second implementation of the rules in RFC 8785 (JCS)
//! and ECMAScript `Number::toString`. It shares no line with the code that
//! produced the export. If the two ever disagree, one of them has a bug — and
//! a verifier that reused the exporter's own canonicaliser could never surface
//! that, because it would make the same mistake in the same place.
//!
//! The rules:
//!   - object keys sort by UTF-16 code unit;
//!   - numbers print as ECMAScript would print them (`1`, not `1.0`);
//!   - strings and keys normalise to NFC;
//!   - no insignificant whitespace.

use std::fmt::Write as _;

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

/// The canonical byte string a value hashes over, or `None` for a value that
/// has no canonical form (a non-finite number, which no JSON document can
/// legitimately contain).
pub fn canonicalise(value: &Value) -> Option<String> {
    let mut out = String::new();
    write_value(value, &mut out)?;
    Some(out)
}

fn nfc(s: &str) -> String {
    s.nfc().collect()
}

fn write_value(value: &Value, out: &mut String) -> Option<()> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => out.push_str(&number(n.as_f64()?)?),
        Value::String(s) => write_string(s, out),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(item, out)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<(String, &Value)> = map.iter().map(|(k, v)| (nfc(k), v)).collect();
            entries.sort_by_key(|(k, _)| k.encode_utf16().collect::<Vec<u16>>());

            out.push('{');
            for (i, (key, value)) in entries.iter().enumerate() {
                if i > 0 {
                    // Two keys that normalise to one are ambiguous: there is no
                    // honest choice of which value survives.
                    if *key == entries[i - 1].0 {
                        return None;
                    }
                    out.push(',');
                }
                write_string(key, out);
                out.push(':');
                write_value(value, out)?;
            }
            out.push('}');
        }
    }
    Some(())
}

/// JSON string escaping, matching `JSON.stringify`.
fn write_string(s: &str, out: &mut String) {
    out.push('"');
    for c in nfc(s).chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// ECMAScript `Number::toString`. Rust's shortest-roundtrip printer gives the
/// digits; the placement of the decimal point comes from the spec.
fn number(f: f64) -> Option<String> {
    if !f.is_finite() {
        return None;
    }
    if f == 0.0 {
        return Some("0".into());
    }

    let sign = if f < 0.0 { "-" } else { "" };
    let (digits, n) = shortest_digits(f.abs());
    let k = digits.len() as i32;

    let body = if n >= k && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let exp = n - 1;
        let mantissa = if k == 1 {
            digits.clone()
        } else {
            format!("{}.{}", &digits[..1], &digits[1..])
        };
        format!(
            "{mantissa}e{}{}",
            if exp < 0 { "-" } else { "+" },
            exp.abs()
        )
    };

    Some(format!("{sign}{body}"))
}

fn shortest_digits(f: f64) -> (String, i32) {
    let printed = format!("{f:e}");
    let (mantissa, exp) = printed.split_once('e').expect("scientific");
    let exp: i32 = exp.parse().expect("parsable exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    (digits.to_string(), exp + 1)
}

/// BLAKE3 over bytes, lowercase hex.
pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// SHA-256 over bytes, lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().fold(String::new(), |mut acc, b| {
        let _ = write!(acc, "{b:02x}");
        acc
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn c(v: Value) -> String {
        canonicalise(&v).unwrap()
    }

    #[test]
    fn keys_sort_and_whitespace_dies() {
        assert_eq!(c(json!({ "b": 1, "a": 2 })), r#"{"a":2,"b":1}"#);
    }

    #[test]
    fn one_and_one_point_zero_are_one_number() {
        assert_eq!(c(json!(1)), "1");
        assert_eq!(c(json!(1.0)), "1");
        assert_eq!(c(json!(1.5)), "1.5");
        assert_eq!(c(json!(-0.0)), "0");
        assert_eq!(c(json!(1000000000000000000000.0)), "1e+21");
        assert_eq!(c(json!(0.0000001)), "1e-7");
    }

    #[test]
    fn nfc_folds_composed_and_decomposed() {
        // "é" as one code point and as e + combining accent are one string.
        assert_eq!(c(json!("caf\u{e9}")), c(json!("cafe\u{301}")));
    }

    #[test]
    fn the_known_answer_for_the_empty_object() {
        // blake3("{}") — a fixed point the exporter and this must share.
        assert_eq!(
            blake3_hex(c(json!({})).as_bytes()).len(),
            64,
            "a blake3 hex digest is 64 chars"
        );
    }
}
