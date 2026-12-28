use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use super::*;

/// A sleeper that gives every request the same answer, except on `/elsewhere`.
/// Returns its port.
fn upstream(answer: Value) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
            let first = lines.next().unwrap_or_default();
            let headers: Vec<String> = lines
                .take_while(|l| !l.is_empty())
                .map(|l| l.to_lowercase())
                .collect();
            assert!(headers.iter().any(|h| h.starts_with("x-signature: v1:")));
            assert!(!headers.iter().any(|h| h.contains("test-key")));
            let (status, body, location) = if first.contains(" /elsewhere ") {
                (json!(200), "{\"moved\": true}", None)
            } else {
                let body = answer["body"].as_str().unwrap();
                (answer["status"].clone(), body, answer["location"].as_str())
            };
            if answer["delay"].is_u64() {
                // Too slow to answer: it waits until the client gives up.
                let _ = stream.read_to_end(&mut Vec::new());
                continue;
            }
            let location = location.map_or(String::new(), |l| format!("Location: {l}\r\n"));
            let length = body.len();
            write!(
                stream,
                "HTTP/1.1 {status} X\r\n{location}Content-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            )
            .unwrap();
        }
    });
    port
}

fn replay(scenario: &Value) {
    let name = scenario["name"].as_str().unwrap();
    let port = match &scenario["upstream"] {
        Value::Null => String::new(),
        answer => upstream(answer.clone()).to_string(),
    };
    let config = scenario["config"]
        .as_str()
        .unwrap()
        .replace("{PORT}", &port);
    let role = scenario["role"].as_str().unwrap().to_owned();
    let path = if scenario["commands"] == true {
        "tests/fixtures/bin:/usr/bin:/bin"
    } else {
        "tests/fixtures"
    };
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let time = clock.clone();
    let app = App::new(
        Config::parse(&config).unwrap(),
        System {
            commands: Commands::new(path.into()),
            names: Box::new(move || Names {
                hostname: role.clone(),
                fqdn: format!("{role}.example.com"),
            }),
            #[allow(clippy::cast_precision_loss)]
            now: Box::new(move || time.load(Ordering::Relaxed) as f64),
        },
    )
    .unwrap();

    for step in scenario["steps"].as_array().unwrap() {
        if let Some(seconds) = step["advance"].as_u64() {
            clock.fetch_add(seconds, Ordering::Relaxed);
            app.check_timeouts();
            continue;
        }
        let method = step["method"].as_str().unwrap();
        let header = |name: &str| {
            let headers = step["headers"].as_object().unwrap();
            let found = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name));
            found.and_then(|(_, v)| v.as_str())
        };
        let reply = app.handle(&Request {
            method,
            path: step["path"].as_str().unwrap(),
            private: true,
            api_key: header("x-api-key"),
            signature: None,
            content_type: header("content-type"),
            body: step["body"].as_str().unwrap_or_default().as_bytes(),
        });

        let expected = &step["answer"];
        let context = format!("{name}: {method} {} {}", step["path"], step["body"]);
        assert_eq!(expected["status"], reply.status, "{context}");
        assert_eq!(expected["content_type"], reply.content_type, "{context}");
        let allow = reply.allow.map(|a| a.split(", ").collect::<Vec<_>>());
        assert_eq!(expected["allow"], json!(allow), "{context}");
        // The server leaves out the body of a HEAD reply.
        if method != "HEAD" {
            let body = expected["body"].as_str().unwrap().replace("{PORT}", &port);
            assert_eq!(reply.body, body, "{context}");
        }
    }
}

#[test]
fn answers_match_the_python_version() {
    let scenarios: Vec<Value> =
        serde_json::from_str(include_str!("../../tests/fixtures/api.json")).unwrap();
    assert!(!scenarios.is_empty());
    thread::scope(|scope| {
        for scenario in &scenarios {
            scope.spawn(|| replay(scenario));
        }
    });
}

#[test]
fn other_machines_must_sign() {
    const KEY: &str = "test-key";
    const NOW: u64 = 1_000_000;
    let config = "[common]\napi_key = \"test-key\"\n[waker]\nname = \"waker\"";
    let app = App::new(
        Config::parse(config).unwrap(),
        System {
            commands: Commands::new("".into()),
            names: Box::new(|| Names {
                hostname: "waker".into(),
                fqdn: "waker.example.com".into(),
            }),
            now: Box::new(|| 1_000_000.9),
        },
    )
    .unwrap();
    let ask = |path, private, api_key, signature: Option<&str>| {
        let request = Request {
            method: "GET",
            path,
            private,
            api_key,
            signature,
            content_type: None,
            body: b"",
        };
        app.handle(&request).status
    };
    let status = "/waker/status";
    let sign = |key, path| crate::auth::sign(key, NOW, "GET", path, b"");

    assert_eq!(ask("/health", false, None, None), 200);
    assert_eq!(ask(status, true, Some(KEY), None), 200);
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
