use super::*;

fn commands() -> Commands {
    Commands::new("tests/fixtures/bin:/usr/bin:/bin".into())
}

#[test]
fn runs_what_is_on_its_path() {
    let output = commands().run(&["sudo", "etherwake", "aa"]).unwrap();
    assert_eq!((output.code, output.stdout.as_str()), (0, "sent to aa\n"));
}

#[test]
fn reports_failures() {
    let output = commands()
        .run(&["sh", "-c", "echo no >&2; exit 4"])
        .unwrap();
    assert_eq!((output.code, output.stderr.as_str()), (4, "no\n"));
    let output = commands().run(&["sh", "-c", "kill -9 $$"]).unwrap();
    assert_eq!(output.code, -9);
    assert!(commands().run(&["no-such-command"]).is_err());
    assert!(commands().start(&["no-such-command"]).is_err());
}

#[test]
fn finds_only_executables() {
    let found = commands().find("etherwake");
    assert_eq!(found.as_deref(), Some("tests/fixtures/bin/etherwake"));
    assert_eq!(commands().find("no-such-command"), None);
    assert_eq!(
        Commands::new("tests/fixtures".into()).find("api.json"),
        None
    );
    assert_eq!(Commands::new("tests/fixtures".into()).find("bin"), None);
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
