use super::*;

fn peer(name: &str, domain: &str) -> Peer {
    Peer {
        name: name.into(),
        domain: domain.into(),
        port: 1,
        api_key: "k".into(),
        ca_bundle: None,
        timeout: Duration::from_secs(1),
    }
}

#[test]
fn the_configured_name_comes_first() {
    let host = peer("box", "example.com").host(|_| true);
    assert_eq!(host.as_deref(), Some("box.example.com"));
}

#[test]
fn falls_back_to_mdns() {
    let host = peer("box", "example.com").host(|h| h.ends_with(".local"));
    assert_eq!(host.as_deref(), Some("box.local"));
}

#[test]
fn neither_name_resolves() {
    assert_eq!(peer("box", "example.com").host(|_| false), None);
    let failure = peer("no-such-host", "invalid").get("/").err();
    assert_eq!(failure, Some(Failure::Unreachable));
}

#[test]
fn nothing_listens() {
    let failure = peer("127.0.0", "1").post("/", "{}").err();
    assert_eq!(failure, Some(Failure::Unreachable));
}

#[test]
fn a_timeout_is_told_apart() {
    let timeout = ureq::Error::Timeout(ureq::Timeout::RecvResponse);
    assert_eq!(failure(timeout), Failure::TimedOut);
}
