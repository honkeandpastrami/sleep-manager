use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use super::*;
use crate::config::tests::minimal;

const KEY: &str = "test-key";

/// A machine whose clock only moves when told to.
struct Machine {
    app: App,
    clock: Arc<AtomicU64>,
}

impl Machine {
    /// Its commands are the stand-ins in tests/fixtures/bin.
    fn new(name: &str, change: impl FnOnce(&mut Config)) -> Self {
        let mut config = minimal("");
        config.waker.wol_exec = "etherwake".into();
        config.sleeper.systemctl_command = "systemctl".into();
        change(&mut config);
        let names = Names {
            hostname: name.into(),
            fqdn: format!("{name}.example.com"),
        };
        let clock = Arc::new(AtomicU64::new(1_000_000));
        let time = clock.clone();
        let system = System {
            commands: Commands::new("tests/fixtures/bin:/usr/bin:/bin".into()),
            #[allow(clippy::cast_precision_loss)]
            now: Box::new(move || time.load(Ordering::Relaxed) as f64),
        };
        let app = App::new(config, &names, system).unwrap();
        Self { app, clock }
    }

    fn ask(&self, method: &str, path: &str, body: &str) -> Reply {
        self.app.handle(&Request {
            method,
            path,
            private: true,
            api_key: Some(KEY),
            signature: None,
            body: body.as_bytes(),
        })
    }

    /// The body of a successful answer.
    fn get(&self, path: &str) -> Value {
        let reply = self.ask("GET", path, "");
        assert_eq!(reply.status, 200, "{path}: {}", reply.body);
        reply.body
    }

    fn heartbeat(&self, body: &str) -> Value {
        let reply = self.ask("POST", "/waker/heartbeat", body);
        assert_eq!(reply.status, 200, "{body}: {}", reply.body);
        reply.body
    }

    fn state(&self) -> Value {
        self.get("/waker/status")["state"].clone()
    }

    fn advance(&self, seconds: u64) {
        self.clock.fetch_add(seconds, Ordering::Relaxed);
        self.app.check_timeouts();
    }
}

fn waker() -> Machine {
    Machine::new("waker", |_| {})
}

fn sleeper() -> Machine {
    Machine::new("sleeper", |_| {})
}

/// A waker whose sleeper is this address.
fn waker_for(port: u16) -> Machine {
    Machine::new("waker", |config| {
        config.common.port = port;
        config.common.domain = "1".into();
        config.sleeper.name = "127.0.0".into();
    })
}

/// A sleeper that answers one request. Returns its port.
fn upstream(status: u16, body: &'static str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        let lines = BufReader::new(&stream).lines().map_while(Result::ok);
        let head: Vec<String> = lines
            .take_while(|l| !l.is_empty())
            .map(|l| l.to_lowercase())
            .collect();
        // An unsigned request, or one with the key in it, gets no answer.
        assert!(head.iter().any(|h| h.starts_with("x-signature: v1:")));
        assert!(!head.iter().any(|h| h.contains(KEY)));
        let length = body.len();
        write!(
            stream,
            "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
        )
        .unwrap();
    });
    port
}

#[test]
fn each_role_has_its_endpoints() {
    let (waker, sleeper) = (waker(), sleeper());
    for path in ["/waker/config", "/waker/status", "/waker/wake"] {
        waker.get(path);
        assert_eq!(sleeper.ask("GET", path, "").status, 404, "{path}");
    }
    for path in ["/sleeper/config", "/sleeper/status", "/sleeper/suspend"] {
        sleeper.get(path);
        assert_eq!(waker.ask("GET", path, "").status, 404, "{path}");
    }
    let reply = waker.ask("GET", "/nope", "");
    assert_eq!(reply.status, 404);
    assert_eq!(reply.body["error"]["type"], "NotFound");
}

#[test]
fn a_wrong_method_does_nothing() {
    let waker = waker();
    for method in ["HEAD", "POST", "OPTIONS"] {
        let reply = waker.ask(method, "/waker/wake", "");
        assert_eq!((reply.status, reply.allow), (405, Some("GET")), "{method}");
    }
    assert_eq!(waker.state(), "OFF");
    let reply = waker.ask("GET", "/waker/heartbeat", "");
    assert_eq!((reply.status, reply.allow), (405, Some("POST")));
}

#[test]
fn health() {
    assert_eq!(
        waker().get("/health"),
        json!({"status": "healthy", "role": "waker"})
    );
    let broken = Machine::new("sleeper", |config| {
        config.sleeper.systemctl_command = "/nonexistent/systemctl".into();
    });
    assert_eq!(
        broken.get("/health"),
        json!({
            "status": "unhealthy",
            "role": "sleeper",
            "error": "/nonexistent/systemctl not found",
        })
    );
}

#[test]
fn the_config_has_no_secrets() {
    let machine = Machine::new("sleeper", |config| {
        config.common.tls_key = Some("/secret/key.pem".into());
    });
    let config = machine.get("/sleeper/config");
    assert_eq!(config["common"]["port"], 51339);
    assert_eq!(config["sleeper"]["name"], "sleeper");
    assert_eq!(config["config_checksum"], machine.app.checksum());
    let text = config.to_string();
    assert!(!text.contains(KEY) && !text.contains("secret"), "{text}");
}

#[test]
fn wakes_and_gives_up_at_the_timeout() {
    let waker = waker();
    assert_eq!(
        waker.get("/waker/wake"),
        json!({"op": "wake", "state": "WAKING"})
    );
    assert_eq!(waker.get("/waker/status")["homekit"], "on");
    waker.advance(119);
    assert_eq!(waker.state(), "WAKING");
    waker.advance(1);
    assert_eq!(
        waker.get("/waker/status"),
        json!({
            "op": "status",
            "state": "FAILED",
            "homekit": "failed",
            "config_compatible": null,
        })
    );
}

#[test]
fn a_failed_command_is_an_error() {
    let waker = Machine::new("waker", |config| {
        config.sleeper.mac_address = "ff:ff:ff:ff:ff:ff".into();
    });
    let reply = waker.ask("GET", "/waker/wake", "");
    assert_eq!(reply.status, 500);
    assert_eq!(
        reply.body,
        json!({"error": {"type": "CommandFailed", "message": "Command failed"}})
    );
    assert_eq!(waker.state(), "OFF");
}

#[test]
fn heartbeats_compare_the_configs() {
    let waker = waker();
    let ours = waker.app.checksum();
    // What the sleeper sends.
    let same = json!({"checksum": sleeper().app.checksum()}).to_string();
    assert_eq!(
        waker.heartbeat(&same),
        json!({"op": "heartbeat", "state": "ON", "config_compatible": true})
    );
    assert_eq!(waker.get("/waker/status")["config_compatible"], true);
    for other in ["{\"checksum\": \"x\"}", "{}", "[1]", "", "{bad"] {
        let reply = waker.heartbeat(other);
        assert_eq!(reply["state"], "ON", "{other}");
        assert_eq!(reply["config_compatible"], false, "{other}");
        assert_eq!(reply["waker_checksum"], ours, "{other}");
    }
}

#[test]
fn off_when_heartbeats_stop() {
    let waker = waker();
    waker.heartbeat("");
    waker.advance(180);
    assert_eq!(waker.state(), "ON");
    waker.advance(1);
    assert_eq!(waker.state(), "OFF");
}

#[test]
fn suspends_the_sleeper() {
    let waker = waker_for(upstream(200, "{\"op\": \"suspend\"}"));
    waker.heartbeat("");
    let reply = waker.get("/waker/suspend");
    let port = waker.app.config.common.port;
    assert_eq!(
        reply["sleeper_response"],
        json!({
            "url": format!("http://127.0.0.1:{port}/sleeper/suspend"),
            "json": {"op": "suspend"},
        })
    );
    assert_eq!(waker.state(), "OFF");
    // Late heartbeats don't count, until it has had time to suspend.
    waker.advance(119);
    assert_eq!(waker.heartbeat("")["state"], "OFF");
    waker.advance(1);
    assert_eq!(waker.heartbeat("")["state"], "ON");
}

#[test]
fn a_sleeper_that_refuses_to_suspend() {
    for (status, body, sleeper_status, details) in [
        (500, "boom", "error", "boom"),
        (200, "<html>", "down", "Network error"),
    ] {
        let waker = waker_for(upstream(status, body));
        waker.heartbeat("");
        let reply = waker.get("/waker/suspend");
        assert_eq!(reply["sleeper_status"], sleeper_status, "{reply}");
        assert_eq!(reply["details"], details, "{reply}");
        assert_eq!(waker.state(), "OFF");
    }
}

#[test]
fn a_sleeper_that_is_already_down() {
    // Nothing can listen on port 0.
    let reply = waker_for(0).get("/waker/suspend");
    assert_eq!(reply["sleeper_status"], "down", "{reply}");
}

#[test]
fn the_sleeper_answers() {
    assert_eq!(sleeper().get("/sleeper/suspend"), json!({"op": "suspend"}));
    assert_eq!(
        sleeper().get("/sleeper/status"),
        json!({"op": "status", "status": "running"})
    );
    let degraded = Machine::new("sleeper", |config| {
        config.sleeper.status_verb = "degraded".into();
    });
    assert_eq!(degraded.ask("GET", "/sleeper/status", "").status, 500);
}

#[test]
fn other_machines_must_sign() {
    let waker = waker();
    let ask = |path, private, api_key, signature: Option<&str>| {
        let request = Request {
            method: "GET",
            path,
            private,
            api_key,
            signature,
            body: b"",
        };
        waker.app.handle(&request).status
    };
    let status = "/waker/status";
    let sign = |key, path| crate::auth::sign(key, 1_000_000, "GET", path, b"");

    assert_eq!(ask("/health", false, None, None), 200);
    assert_eq!(ask(status, true, Some(KEY), None), 200);
    assert_eq!(ask(status, true, Some("wrong"), None), 401);
    assert_eq!(ask(status, true, Some(""), None), 401);
    assert_eq!(ask(status, true, None, None), 401);
    assert_eq!(ask(status, false, Some(KEY), None), 401);
    assert_eq!(ask(status, false, None, None), 401);
    let signed = sign(KEY, status);
    assert_eq!(ask(status, false, None, Some(&signed)), 200);
    assert_eq!(ask(status, false, None, Some(&signed)), 401);
    assert_eq!(ask(status, false, None, Some(&sign("other", status))), 401);
    assert_eq!(ask(status, false, None, Some(&sign(KEY, "/other"))), 401);
    // A bad signature isn't saved by the right key.
    assert_eq!(ask(status, true, Some(KEY), Some("v1")), 401);
}
