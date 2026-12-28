use super::*;

fn commands() -> Commands {
    Commands::new("tests/fixtures/bin:/usr/bin:/bin".into())
}

#[test]
fn runs_what_is_on_its_path() {
    let output = commands().run(&["sudo", "etherwake", "aa"]).unwrap();
    assert_eq!(output, "sent to aa\n");
}

#[test]
fn failures_say_why() {
    let error = |args: &[&str]| format!("{:#}", commands().run(args).unwrap_err());
    let failed = error(&["etherwake", "ff:ff:ff:ff:ff:ff"]);
    assert_eq!(
        failed,
        "etherwake xx:xx:xx:xx:xx:xx: exit status: 3: SIOCGIFHWADDR on eth0 failed"
    );
    assert!(error(&["sh", "-c", "kill -9 $$"]).contains("signal: 9"));
    assert!(error(&["no-such-command"]).starts_with("cannot run no-such-command: "));
    assert!(commands().start(&["no-such-command"]).is_err());
}

#[test]
fn only_executables_exist() {
    let full = std::env::current_dir().unwrap().join("tests/fixtures/bin");
    let full = full.join("etherwake");
    assert!(commands().exists("etherwake"));
    assert!(commands().exists(full.to_str().unwrap()));
    assert!(!commands().exists("no-such-command"));
    assert!(!commands().exists("/no/such/command"));
    let fixtures = Commands::new("tests/fixtures".into());
    assert!(!fixtures.exists("signature.json"));
    assert!(!fixtures.exists("bin"));
}

#[test]
fn redacts_mac_addresses() {
    assert_eq!(
        redact("wake AA:bb:0c:dd:ee:ff now"),
        "wake xx:xx:xx:xx:xx:xx now"
    );
    assert_eq!(redact("aa:bb:cc:dd:ee"), "aa:bb:cc:dd:ee");
    assert_eq!(redact("é aa-bb-cc-dd-ee-ff"), "é aa-bb-cc-dd-ee-ff");
}
