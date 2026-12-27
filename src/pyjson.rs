//! JSON text exactly as Python's `json.dumps(value, sort_keys=True)` writes it.
//!
//! The config checksum is a hash of this text. The two machines compare
//! checksums, and one of them may still run the Python version, so a single
//! byte of difference would report a config mismatch. API responses use the
//! compact form, as Flask did.

use std::fmt::Write;

use serde_json::{Number, Value};

/// `{"a":1}`: API responses.
pub fn compact(value: &Value) -> String {
    let mut out = String::new();
    write(&mut out, value, ",", ":");
    out
}

/// `{"a": 1}`: Python's default, for the checksum.
pub fn spaced(value: &Value) -> String {
    let mut out = String::new();
    write(&mut out, value, ", ", ": ");
    out
}

fn write(out: &mut String, value: &Value, comma: &str, colon: &str) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&number(n)),
        Value::String(s) => string(out, s),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(comma);
                }
                write(out, item, comma, colon);
            }
            out.push(']');
        }
        // serde_json's map is a BTreeMap, so the keys are already sorted.
        Value::Object(map) => {
            out.push('{');
            for (i, (key, item)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(comma);
                }
                string(out, key);
                out.push_str(colon);
                write(out, item, comma, colon);
            }
            out.push('}');
        }
    }
}

/// ASCII only: everything else is `\uXXXX`, as UTF-16 code units.
fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out.push('"');
}

/// A number as Python's `repr` writes it.
pub fn number(n: &Number) -> String {
    match n.as_f64() {
        Some(f) if n.is_f64() => float(f),
        _ => n.to_string(),
    }
}

/// The shortest digits that read back as `f`, with an exponent below 1e-4 and
/// from 1e16 on.
fn float(f: f64) -> String {
    let scientific = format!("{f:e}");
    let (digits, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..16).contains(&exponent) {
        let plain = format!("{f}");
        if plain.contains('.') {
            plain
        } else {
            plain + ".0"
        }
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{digits}e{sign}{:02}", exponent.abs())
    }
}

#[cfg(test)]
mod tests;
