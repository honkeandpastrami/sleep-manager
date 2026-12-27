use std::io::{BufRead, BufReader, Write};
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
            assert!(
                lines
                    .take_while(|l| !l.is_empty())
                    .any(|l| { l.eq_ignore_ascii_case("x-api-key: test-key") })
            );
            let (status, body, location) = if first.contains(" /elsewhere ") {
                (json!(200), "{\"moved\": true}", None)
            } else {
                let body = answer["body"].as_str().unwrap();
                (answer["status"].clone(), body, answer["location"].as_str())
            };
            thread::sleep(Duration::from_secs(answer["delay"].as_u64().unwrap_or(0)));
            let location = location.map_or(String::new(), |l| format!("Location: {l}\r\n"));
            let length = body.len();
            // The client may have given up waiting.
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\n{location}Content-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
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
            api_key: header("x-api-key"),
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
