use super::*;

/// The least a config needs, with `common` added to that section.
pub fn minimal(common: &str) -> Config {
    Config::parse(&minimal_text(common)).unwrap()
}

pub fn minimal_text(common: &str) -> String {
    format!(
        "[common]\ndomain = \"example.com\"\napi_key = \"test-key\"\n{common}\n\
         [waker]\nname = \"waker\"\n\
         [sleeper]\nname = \"sleeper\"\nmac_address = \"aa:bb:cc:dd:ee:ff\"\n"
    )
}

fn error(text: &str) -> String {
    Config::parse(text).unwrap_err().to_string()
}

const PACKAGED: &str = include_str!("../../packaging/sleep-manager-config.toml");

#[test]
fn defaults_are_the_packaged_values() {
    let mut packaged = Config::parse(PACKAGED).unwrap();
    let minimal = minimal("");
    packaged.common.domain.clone_from(&minimal.common.domain);
    packaged.waker.name.clone_from(&minimal.waker.name);
    packaged.sleeper.name.clone_from(&minimal.sleeper.name);
    assert_eq!(packaged.checksum(), minimal.checksum());
}

#[test]
fn unknown_settings_are_ignored() {
    let config = Config::parse(&format!("a = 1\n{}\n[b]", minimal_text("c = 2026-01-01")));
    assert_eq!(config.unwrap().checksum(), minimal("").checksum());
}

#[test]
fn the_checksum_covers_the_settings() {
    let checksum = minimal("").checksum();
    assert_eq!(checksum.len(), 16);
    assert_ne!(minimal("port = 1").checksum(), checksum);
    assert_ne!(minimal("wake_timeout = 1").checksum(), checksum);
    // The same value, written another way.
    assert_eq!(minimal("wake_timeout = 120.0").checksum(), checksum);
    // Each machine may have its own certificate.
    let tls = minimal("tls_cert = \"a\"\ntls_key = \"b\"");
    assert_eq!(tls.checksum(), checksum);
}

#[test]
fn errors_say_where() {
    let missing = minimal_text("").replace("name = \"waker\"", "");
    assert!(error(&missing).contains("missing field `name`"));
    let wrong = error(&minimal_text("port = 70000"));
    assert!(wrong.starts_with("line 4: "), "{wrong}");
    for value in ["-1", "inf", "nan", "\"soon\""] {
        let text = minimal_text(&format!("heartbeat_interval = {value}"));
        assert!(Config::parse(&text).is_err(), "{value}");
    }
}

#[test]
fn errors_never_show_the_api_key() {
    for value in ["12345", "\"12345", "[\"12345\"]", "\"\""] {
        let text = minimal_text("").replace("\"test-key\"", value);
        let error = error(&text);
        assert!(!error.contains("12345"), "{error}");
        assert!(error.starts_with("line 3: "), "{error}");
    }
}

#[test]
fn weak_api_keys() {
    assert!(Config::parse(PACKAGED).unwrap().weak_api_key());
    assert!(minimal("").weak_api_key());
    let long = minimal_text("").replace("test-key", &"0123456789abcdef".repeat(4));
    assert!(!Config::parse(&long).unwrap().weak_api_key());
}
