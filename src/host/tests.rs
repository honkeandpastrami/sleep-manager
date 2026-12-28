use super::*;
use crate::config::tests::minimal;

/// The role with these names in the config, which has the domain example.com.
fn role_of(hostname: &str, fqdn: &str, waker: &str, sleeper: &str) -> Result<Role> {
    let mut config = minimal("");
    config.waker.name = waker.into();
    config.sleeper.name = sleeper.into();
    let names = Names {
        hostname: hostname.into(),
        fqdn: fqdn.into(),
    };
    role(&config, &names)
}

#[test]
fn the_hostname_picks_the_role() {
    let role = |hostname, fqdn| role_of(hostname, fqdn, "alpha", "Beta").ok();
    assert_eq!(role("alpha", "alpha"), Some(Role::Waker));
    assert_eq!(role("beta", "beta"), Some(Role::Sleeper));
    assert_eq!(role("ALPHA", "alpha.example.com"), Some(Role::Waker));
    assert_eq!(role("beta.example.com", "localhost"), Some(Role::Sleeper));
    assert_eq!(role("other", "beta.example.com"), Some(Role::Sleeper));
    assert_eq!(role("other", "other.example.com"), None);
}

#[test]
fn names_may_include_the_domain() {
    let role =
        |hostname, fqdn| role_of(hostname, fqdn, "alpha.example.com", "beta.example.com").ok();
    assert_eq!(role("alpha", "alpha.example.com"), Some(Role::Waker));
    assert_eq!(role("beta.example.com", "beta"), Some(Role::Sleeper));
    // Nothing says that this one is in example.com.
    assert_eq!(role("alpha", "alpha"), None);
}

#[test]
fn a_mismatch_says_what_was_compared() {
    let error = |waker, sleeper| {
        let role = role_of("box", "box.example.com", waker, sleeper);
        role.unwrap_err().to_string()
    };
    let neither = error("alpha", "beta");
    assert!(
        neither.contains("hostname box, full name box.example.com"),
        "{neither}"
    );
    assert!(neither.contains("neither"), "{neither}");
    assert!(error("box", "box").contains("both"));
    assert!(error("", "").contains("neither"));
}

#[test]
fn this_machine_has_a_name() {
    assert!(!Names::current().hostname.is_empty());
}
