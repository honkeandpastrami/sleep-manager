use super::*;

#[test]
fn checksums_match_the_python_version() {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../tests/fixtures/checksums.json")).unwrap();
    assert!(!fixtures.is_empty());
    for f in fixtures {
        let text = f["config"].as_str().unwrap();
        let config = Config::parse(text).unwrap();
        assert_eq!(config.checksum(), f["checksum"], "{text}");
    }
}

#[test]
fn packaged_config_is_complete() {
    let text = include_str!("../../packaging/sleep-manager-config.toml");
    let config = Config::parse(text).unwrap();
    assert_eq!(config.port().unwrap(), DEFAULT_PORT);
    assert_eq!(
        config.waker.text("wol_exec").unwrap(),
        "/usr/sbin/etherwake"
    );
    assert_eq!(config.sleeper.text("suspend_verb").unwrap(), "suspend");
}

#[test]
fn uppercase_sections_and_keys() {
    let config = Config::parse("[COMMON]\nDOMAIN = 'example.com'").unwrap();
    assert_eq!(config.common.text("domain").unwrap(), "example.com");
}

#[test]
fn a_section_must_be_a_table() {
    let error = Config::parse("common = 'nope'").unwrap_err();
    assert_eq!(error.to_string(), "common config section must be a table");
}

#[test]
fn values_the_checksum_cannot_cover_are_refused() {
    for value in ["2026-01-01", "inf", "nan", "[2026-01-01]"] {
        assert!(
            Config::parse(&format!("[common]\nx = {value}")).is_err(),
            "{value}"
        );
    }
}

#[test]
fn port() {
    let port = |text: &str| Config::parse(text).unwrap().port();
    assert_eq!(port("").unwrap(), 51339);
    assert_eq!(port("[common]\nport = 8080").unwrap(), 8080);
    assert_eq!(port("[common]\nport = '8080'").unwrap(), 8080);
    assert!(port("[common]\nport = 70000").is_err());
}

#[test]
fn numbers() {
    let config = Config::parse("[common]\na = 5\nb = ' 1.5 '\nc = true\nd = 'x'").unwrap();
    let number = |key| config.common.number_or(key, 9.0).ok();
    assert_eq!(number("a"), Some(5.0));
    assert_eq!(number("b"), Some(1.5));
    assert_eq!(number("c"), Some(1.0));
    assert_eq!(number("d"), None);
    assert_eq!(number("missing"), Some(9.0));
}

#[test]
fn a_missing_key_is_named() {
    let config = Config::default();
    assert_eq!(config.waker.text("name"), Err(MissingKey("name")));
}

#[test]
fn weak_api_keys() {
    let packaged = include_str!("../../packaging/sleep-manager-config.toml");
    assert!(Config::parse(packaged).unwrap().weak_api_key());
    assert!(Config::default().weak_api_key());
    let with = |key: &str| Config::parse(&format!("[common]\napi_key = \"{key}\"")).unwrap();
    assert!(with("test-key").weak_api_key());
    assert!(!with(&"0123456789abcdef".repeat(4)).weak_api_key());
}

#[test]
fn certificate_paths_are_not_in_the_checksum() {
    let plain = Config::parse("[common]\nport = 1").unwrap();
    let tls = Config::parse("[common]\nport = 1\ntls_cert = \"a\"\ntls_key = \"b\"").unwrap();
    assert_eq!(plain.checksum(), tls.checksum());
}
