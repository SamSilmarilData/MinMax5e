//! The canonical form an Upstream record is hashed in (ADR-0031, spec #150): compact JSON
//! with every object's keys sorted, so the hash is the same however upstream lays a file
//! out, and changes when anything in the record does, metadata such as `page` included.

use std::fmt::Write as _;

use mm_core::ContentHash;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The sha256 digest of `bytes`.
pub fn sha256(bytes: &[u8]) -> ContentHash {
    ContentHash::from_bytes(Sha256::digest(bytes).into())
}

/// `value` as compact JSON, every object's keys in sorted (code point) order.
pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write_canonical(&mut out, value);
    out
}

fn write_canonical(out: &mut String, value: &Value) {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            // A scalar's compact JSON has no keys to order.
            let _ = write!(out, "{value}");
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            out.push('{');
            for (i, (key, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{}:", Value::String(key.clone()));
                write_canonical(out, item);
            }
            out.push('}');
        }
    }
}

/// The hash of a record together with the records it covers (a class's features): the
/// canonical form of the JSON array holding `record` and then the `covered` records, these
/// in sorted canonical order, so moving a feature within its file is not a change.
pub fn record_hash(record: &Value, covered: &[&Value]) -> ContentHash {
    let mut parts: Vec<String> = covered.iter().map(|v| canonical(v)).collect();
    parts.sort();
    let mut text = String::from("[");
    text.push_str(&canonical(record));
    for part in parts {
        text.push(',');
        text.push_str(&part);
    }
    text.push(']');
    sha256(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_sorted_at_every_depth_and_nothing_is_spaced() {
        let value: Value =
            serde_json::from_str(r#"{ "b": [ { "z": 1, "a": "x y" } ], "a": null }"#).unwrap();
        assert_eq!(canonical(&value), r#"{"a":null,"b":[{"a":"x y","z":1}]}"#);
    }

    #[test]
    fn sha256_of_abc_is_the_fips_180_2_example() {
        assert_eq!(
            sha256(b"abc").to_string(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
