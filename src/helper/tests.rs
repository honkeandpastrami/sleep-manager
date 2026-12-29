use std::os::unix::net::UnixListener;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::config::tests::minimal;

const MISSING: &str = "/nonexistent/key.pem";

/// The real helper, on a thread instead of in a process that systemd starts.
/// Its commands are the stand-ins in tests/fixtures/bin.
pub fn start(config: Config) -> Helper {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let name = format!("sleep-manager-helper-{}-{count}.sock", std::process::id());
    let socket = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let commands = Commands::new("tests/fixtures/bin:/usr/bin:/bin".into());
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            // Fails only when the client has gone.
            let _ = answer(&stream, &stream, || Ok(config.clone()), &commands);
        }
    });
    Helper::new(socket)
}

fn config() -> Config {
    let mut config = minimal("");
    config.waker.wol_exec = "etherwake".into();
    config.sleeper.systemctl_command = "systemctl".into();
    config
}

/// What the helper answers to these bytes.
fn ask(request: &[u8], config: Result<Config>) -> String {
    let commands = Commands::new("tests/fixtures/bin:/usr/bin:/bin".into());
    let mut output = Vec::new();
    answer(request, &mut output, || config, &commands).unwrap();
    String::from_utf8(output).unwrap()
}

#[test]
fn does_only_what_it_knows() {
    for operation in ["suspend\n", "wake\n", "wake"] {
        assert_eq!(ask(operation.as_bytes(), Ok(config())), "\"done\"");
    }
    let long = "wake".repeat(100);
    for operation in ["", "\n", "reboot\n", "wake ff:ff\n", "Wake\n", &long] {
        assert_eq!(
            ask(operation.as_bytes(), Ok(config())),
            "{\"failed\":\"unknown operation\"}",
            "{operation}"
        );
    }
}

#[test]
fn failures_reach_the_service() {
    let mut broken = config();
    broken.sleeper.mac_address = "ff:ff:ff:ff:ff:ff".into();
    let error = format!("{:#}", start(broken).wake().unwrap_err());
    assert!(error.contains("exit status: 3"), "{error}");
    assert!(!error.contains("ff:ff"), "{error}");

    let unreadable = ask(b"wake\n", Err(anyhow!("cannot read the config")));
    assert_eq!(unreadable, "{\"failed\":\"cannot read the config\"}");

    let nobody = Helper::new("/nonexistent/helper.sock".into());
    assert!(nobody.wake().is_err());
    assert!(nobody.suspend().is_err());
}

#[test]
fn certs_need_tls_and_readable_files() {
    let error = |config| format!("{:#}", start(config).certs().err().unwrap());
    assert_eq!(error(config()), "TLS is not configured");
    let mut missing = config();
    missing.common.tls_cert = Some(MISSING.into());
    missing.common.tls_key = Some(MISSING.into());
    assert!(error(missing).starts_with(&format!("cannot read {MISSING}: ")));
}
