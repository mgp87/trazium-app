//! Canonical JSON and content addressing — the `trazium-canon` module.
//!
//! Everything the product promises about evidence rests here: two spellings of
//! the same content must produce the same bytes, and therefore the same hash,
//! no matter who serialised them. A definition written by hand, the same one
//! round-tripped through the editor, and the same one replayed out of an export
//! all have to agree, or a customer's deploy history rewrites itself silently.
//!
//! The rules (mirrored by `frontend/app/src/lib/canon.ts`, pinned by the shared
//! vectors in `packages/canon-vectors.json`):
//!
//!   - object keys sort by UTF-16 code unit, which is what `Object.keys().sort()`
//!     does in the browser and what RFC 8785 (JCS) specifies;
//!   - numbers render exactly as ECMAScript `Number::toString` renders them, so
//!     `1`, `1.0` and `1.00` are one number with one spelling;
//!   - strings and keys are normalised to NFC, so `café` composed and decomposed
//!     are one string;
//!   - no insignificant whitespace survives.
//!
//! BLAKE3 is the hash of record. SHA-256 is computed alongside it for export
//! manifests only, because auditors' tooling expects to see it.

use std::fmt::Write as _;

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CanonError {
    /// `NaN` and the infinities have no JSON spelling, so they can never be
    /// part of a hashed artifact. Reaching this means a bug upstream, not a
    /// user typo — no JSON document can contain one.
    #[error("non-finite number cannot be canonicalised")]
    NonFinite,

    /// Two keys of the same object normalise to the same string.
    #[error("duplicate object key after NFC: {0}")]
    DuplicateKey(String),
}

/// The canonical byte sequence a value hashes over.
pub fn canonicalise(value: &Value) -> Result<String, CanonError> {
    let mut out = String::new();
    write_value(value, &mut out)?;
    Ok(out)
}

/// The content address of a value: BLAKE3 over its canonical form, hex.
pub fn hash(value: &Value) -> Result<String, CanonError> {
    Ok(hash_bytes(canonicalise(value)?.as_bytes()))
}

/// BLAKE3 over arbitrary bytes, hex. Payloads are addressed with this too.
pub fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// SHA-256 over arbitrary bytes, hex — export manifests only (F-090).
pub fn sha256_bytes(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut acc, b| {
            let _ = write!(acc, "{b:02x}");
            acc
        })
}

fn write_value(value: &Value, out: &mut String) -> Result<(), CanonError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => {
            let f = n.as_f64().ok_or(CanonError::NonFinite)?;
            out.push_str(&number(f)?);
        }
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
            /* serde_json hands back either insertion order or byte order
            depending on its features, and neither is the contract — sort
            here, always, over the NFC-normalised keys that actually get
            written. */
            let mut entries: Vec<(String, &Value)> = map.iter().map(|(k, v)| (nfc(k), v)).collect();
            entries.sort_by_key(|(k, _)| k.encode_utf16().collect::<Vec<u16>>());

            out.push('{');
            for (i, (key, value)) in entries.iter().enumerate() {
                if i > 0 {
                    /* Two keys that differ only in normalisation are one key
                    here, and there is no honest way to choose which value
                    survives — refuse rather than hash something nobody
                    wrote. */
                    if *key == entries[i - 1].0 {
                        return Err(CanonError::DuplicateKey(key.clone()));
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
    Ok(())
}

fn nfc(s: &str) -> String {
    s.nfc().collect()
}

/// JSON string escaping, matching `JSON.stringify`: the two mandatory escapes,
/// the five short forms, `\u00XX` for the remaining controls, and every other
/// code point verbatim.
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

/// ECMAScript `Number::toString` (ECMA-262 §6.1.6.1.20), which is also what
/// RFC 8785 mandates. Rust's own shortest-roundtrip printer disagrees with it
/// on integers (`1.0` vs `1`) and on where scientific notation begins, so the
/// digits come from Rust and the *placement* of the decimal point comes from
/// the spec.
fn number(f: f64) -> Result<String, CanonError> {
    if !f.is_finite() {
        return Err(CanonError::NonFinite);
    }
    if f == 0.0 {
        return Ok("0".into()); // -0 and 0 are the same number.
    }

    let sign = if f < 0.0 { "-" } else { "" };
    // digits `s` and exponent `n` such that the value is `0.s * 10^n`.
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

    Ok(format!("{sign}{body}"))
}

/// The shortest decimal digit string that round-trips, plus the exponent that
/// places the decimal point before it. Rust's `{}` for f64 is already shortest-
/// roundtrip; this only re-reads where it put the point.
fn shortest_digits(f: f64) -> (String, i32) {
    let printed = format!("{f:e}"); // always `d.dddde±dd`, one digit before the point
    let (mantissa, exp) = printed
        .split_once('e')
        .expect("{:e} always emits an exponent");
    let exp: i32 = exp.parse().expect("{:e} always emits a parsable exponent");

    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };

    // mantissa is `d.ddd`, i.e. value = 0.digits * 10^(exp + 1).
    (digits.to_string(), exp + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn canon(v: Value) -> String {
        canonicalise(&v).expect("finite")
    }

    #[test]
    fn key_order_is_not_content() {
        assert_eq!(
            canon(json!({"b": 1, "a": 2})),
            canon(json!({"a": 2, "b": 1}))
        );
        assert_eq!(canon(json!({"b": 1, "a": 2})), r#"{"a":2,"b":1}"#);
    }

    #[test]
    fn array_order_is_content() {
        assert_ne!(canon(json!([1, 2])), canon(json!([2, 1])));
    }

    #[test]
    fn number_spelling_is_not_content() {
        assert_eq!(canon(json!(1)), "1");
        assert_eq!(canon(json!(1.0)), "1");
        assert_eq!(canon(json!(-0.0)), "0");
        assert_eq!(canon(json!(1.5)), "1.5");
        assert_eq!(canon(json!(1e21)), "1e+21");
        assert_eq!(canon(json!(1e-7)), "1e-7");
        assert_eq!(canon(json!(0.000001)), "0.000001");
        assert_eq!(canon(json!(1e20)), "100000000000000000000");
        assert_eq!(canon(json!(-1.25e-9)), "-1.25e-9");
        assert_eq!(canon(json!(9007199254740991u64)), "9007199254740991");
    }

    #[test]
    fn strings_are_nfc_and_escaped() {
        // e-acute as one code point, and as e + combining acute.
        assert_eq!(canon(json!("caf\u{e9}")), canon(json!("cafe\u{301}")));
        assert_eq!(canon(json!({"cafe\u{301}": 1})), r#"{"café":1}"#);
        assert_eq!(canon(json!("a\"b\\c\nd\u{1}")), r#""a\"b\\c\nd\u0001""#);
    }

    #[test]
    fn keys_sort_by_utf16_code_unit() {
        /* U+10000 (linear B) sorts after U+FF3A (fullwidth Z) in UTF-8 byte
        order, but before it in UTF-16: the astral character encodes as a
        surrogate pair starting at 0xD800, below 0xFF3A. The browser sorts by
        UTF-16, so this is the case where a byte-order sort — Rust's natural
        one — would silently disagree with the editor. */
        let v = json!({"\u{ff3a}": 2, "\u{10000}": 1});
        assert_eq!(canon(v), "{\"\u{10000}\":1,\"\u{ff3a}\":2}");
    }

    #[test]
    fn keys_colliding_under_nfc_are_refused() {
        let v = json!({"caf\u{e9}": 1, "cafe\u{301}": 2});
        assert!(matches!(
            canonicalise(&v),
            Err(CanonError::DuplicateKey(k)) if k == "caf\u{e9}"
        ));
    }

    #[test]
    fn canonicalising_is_idempotent() {
        // serialize ∘ parse ∘ serialize = serialize, over shapes that exercise
        // every branch above.
        for v in [
            json!(null),
            json!({"z": [1, {"b": true, "a": "café"}], "a": 1.0}),
            json!([[], {}, "", 0, -0.0, 1e21]),
            json!({"nested": {"deep": {"deeper": [1e-7, "\n"]}}}),
        ] {
            let once = canon(v.clone());
            let twice = canon(serde_json::from_str(&once).expect("canon form is JSON"));
            assert_eq!(once, twice, "canonicalisation must be a fixed point");
        }
    }

    #[test]
    fn non_finite_is_refused() {
        assert_eq!(number(f64::NAN), Err(CanonError::NonFinite));
        assert_eq!(number(f64::INFINITY), Err(CanonError::NonFinite));
    }

    #[test]
    fn hashes_are_stable_and_move_on_real_change() {
        let a = json!({"name": "demo", "steps": [1, 2]});
        let reordered = json!({"steps": [1, 2], "name": "demo"});
        assert_eq!(hash(&a).unwrap(), hash(&reordered).unwrap());
        assert_ne!(hash(&a).unwrap(), hash(&json!({"name": "demo2"})).unwrap());

        // The empty object, pinned so a refactor cannot move every hash unseen.
        assert_eq!(
            hash(&json!({})).unwrap(),
            hash_bytes(b"{}"),
            "the hash is BLAKE3 of the canonical bytes and nothing else"
        );
    }

    #[test]
    fn sha256_matches_the_reference_vector() {
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
