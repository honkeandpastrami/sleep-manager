use serde_json::json;

use super::*;

#[test]
fn separators() {
    let value = json!({"b": [1, 2], "a": {}});
    assert_eq!(compact(&value), r#"{"a":{},"b":[1,2]}"#);
    assert_eq!(spaced(&value), r#"{"a": {}, "b": [1, 2]}"#);
}

#[test]
fn text_is_ascii() {
    assert_eq!(
        compact(&json!("é😀\u{7f}\u{1}/\"\\")),
        r#""\u00e9\ud83d\ude00\u007f\u0001/\"\\""#
    );
}

#[test]
fn floats_as_python_repr() {
    for (f, text) in [
        (0.0, "0.0"),
        (-0.0, "-0.0"),
        (4.0, "4.0"),
        (3.05, "3.05"),
        (1e15, "1000000000000000.0"),
        (1e16, "1e+16"),
        (1.5e-7, "1.5e-07"),
        (1e-4, "0.0001"),
        (1e-5, "1e-05"),
        (1e100, "1e+100"),
    ] {
        assert_eq!(compact(&json!(f)), text);
    }
}
