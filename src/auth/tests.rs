use super::*;

const NOW: u64 = 1_000_000;

fn check(verifier: &Verifier, header: &str, now: u64) -> Result<(), String> {
    verifier.check("key", header, now, "POST", "/path", b"body")
}

#[test]
fn matches_the_example() {
    let example: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/fixtures/signature.json")).unwrap();
    let text = |name: &str| example[name].as_str().unwrap();
    let ours = header(
        text("api_key"),
        example["timestamp"].as_u64().unwrap(),
        text("id"),
        text("method"),
        text("path"),
        text("body").as_bytes(),
    );
    assert_eq!(ours, text("header"));
}

#[test]
fn a_signature_works_once() {
    let verifier = Verifier::default();
    let signed = sign("key", NOW, "POST", "/path", b"body");
    assert_eq!(check(&verifier, &signed, NOW), Ok(()));
    assert!(check(&verifier, &signed, NOW + 1).is_err());
    let another = sign("key", NOW, "POST", "/path", b"body");
    assert_eq!(check(&verifier, &another, NOW), Ok(()));
}

#[test]
fn never_works_again_at_the_edge_of_the_window() {
    let verifier = Verifier::default();
    // The sender's clock is ahead, so its signature stays valid the longest.
    let signed = sign("key", NOW + MAX_SKEW, "POST", "/path", b"body");
    assert_eq!(check(&verifier, &signed, NOW), Ok(()));
    for later in [NOW + MAX_SKEW, NOW + 2 * MAX_SKEW, NOW + 2 * MAX_SKEW + 1] {
        // Other requests make it forget old IDs.
        let other = sign("key", later, "POST", "/path", b"body");
        assert_eq!(check(&verifier, &other, later), Ok(()));
        assert!(check(&verifier, &signed, later).is_err(), "{later}");
    }
}

#[test]
fn everything_is_signed() {
    let verifier = Verifier::default();
    let signed = sign("key", NOW, "POST", "/path", b"body");
    let refused = |key, method, path, body| {
        verifier
            .check(key, &signed, NOW, method, path, body)
            .is_err()
    };
    assert!(refused("other", "POST", "/path", b"body"));
    assert!(refused("key", "GET", "/path", b"body"));
    assert!(refused("key", "POST", "/other", b"body"));
    assert!(refused("key", "POST", "/path", b"other"));
    let (head, signature) = signed.rsplit_once(':').unwrap();
    let id = head.rsplit_once(':').unwrap().1;
    assert!(check(&verifier, &format!("v1:{}:{id}:{signature}", NOW + 1), NOW).is_err());
    assert!(check(&verifier, &format!("v1:{NOW}:00:{signature}"), NOW).is_err());
    assert_eq!(check(&verifier, &signed, NOW), Ok(()));
}

#[test]
fn the_clocks_may_differ_a_little() {
    for (skew, accepted) in [(MAX_SKEW, true), (MAX_SKEW + 1, false)] {
        for now in [NOW - skew, NOW + skew] {
            let signed = sign("key", NOW, "POST", "/path", b"body");
            let result = check(&Verifier::default(), &signed, now);
            assert_eq!(result.is_ok(), accepted, "{now}: {result:?}");
        }
    }
}

#[test]
fn malformed_headers() {
    let long = format!("v1:{NOW}:{}:00", "a".repeat(MAX_ID + 1));
    for header in [
        "",
        "v1",
        "v1:1:2",
        "v1:1:2:3:4",
        "v2:1:2:00",
        "v1:1::00",
        "v1:1:2:0",
        "v1:1:2:é",
        &long,
    ] {
        let refused = check(&Verifier::default(), header, NOW);
        assert_eq!(refused, Err("malformed signature".into()), "{header}");
    }
}
