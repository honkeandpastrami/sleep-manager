use serde_json::Value;

use super::*;

#[test]
fn roles_match_the_python_version() {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../tests/fixtures/roles.json")).unwrap();
    assert!(!fixtures.is_empty());
    for f in fixtures {
        let mut config = Config::default();
        for (section, key, field) in [
            (&mut config.common, "domain", "domain"),
            (&mut config.waker, "name", "waker"),
            (&mut config.sleeper, "name", "sleeper"),
        ] {
            if !f[field].is_null() {
                section.0.insert(key.into(), f[field].clone());
            }
        }
        let names = Names {
            hostname: f["hostname"].as_str().unwrap().into(),
            fqdn: f["fqdn"].as_str().unwrap().into(),
        };
        let role = role(&config, &names).ok().map(Role::as_str);
        assert_eq!(role, f["role"].as_str(), "{f}");
    }
}

#[test]
fn a_mismatch_says_what_was_compared() {
    let names = Names {
        hostname: "box".into(),
        fqdn: "box.example.com".into(),
    };
    let error = role(&Config::default(), &names).unwrap_err().to_string();
    assert!(
        error.contains("hostname box, full name box.example.com"),
        "{error}"
    );
    assert!(error.contains("neither"), "{error}");
}

#[test]
fn this_machine_has_a_name() {
    assert!(!Names::current().hostname.is_empty());
}
