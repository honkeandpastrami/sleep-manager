use std::path::PathBuf;

use axum::Router;
use axum::extract::ConnectInfo;

use super::*;
use crate::config::tests::minimal;
use crate::helper;
use crate::peer::{Failure, Peer};
use crate::tls::Files;
use crate::tls::tests::TestCertificate;

const HOST: &str = "127.0.0.1";

/// A helper that hands out these files.
fn helper_for(files: Files) -> Helper {
    let mut config = minimal("");
    config.common.tls_cert = Some(files.cert);
    config.common.tls_key = Some(files.key);
    helper::tests::start(config)
}

/// Serves whether each request was private. Returns the port.
async fn serve(tls: Option<Files>) -> u16 {
    let listener = TcpListener::bind((HOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let answer = |ConnectInfo(client): ConnectInfo<Client>| async move {
        assert!(client.address.ip().is_loopback());
        client.private.to_string()
    };
    let router = Router::new()
        .fallback(answer)
        .into_make_service_with_connect_info::<Client>();
    let connections = Connections::new(listener, tls.map(helper_for)).unwrap();
    tokio::spawn(axum::serve(connections, router).into_future());
    port
}

async fn ask(port: u16, ca_bundle: Option<PathBuf>) -> Result<String, Failure> {
    let (name, domain) = HOST.rsplit_once('.').unwrap();
    let peer = Peer {
        name: name.into(),
        domain: domain.into(),
        port,
        api_key: "k".into(),
        ca_bundle,
        timeout: Duration::from_secs(5),
    };
    tokio::task::spawn_blocking(move || peer.get("/").map(|answer| answer.text))
        .await
        .unwrap()
}

#[tokio::test]
async fn plain_http() {
    let port = serve(None).await;
    assert_eq!(ask(port, None).await, Ok("true".into()));
}

#[tokio::test]
async fn https_and_plain_http_from_this_machine() {
    let test = TestCertificate::new("https", HOST);
    let port = serve(Some(test.files.clone())).await;
    // Says nothing, and must not hold up the others.
    let _silent = TcpStream::connect((HOST, port)).await.unwrap();
    let ca_bundle = Some(test.ca_bundle.clone());
    assert_eq!(ask(port, ca_bundle).await, Ok("true".into()));
    assert_eq!(ask(port, None).await, Ok("true".into()));
}

#[tokio::test]
async fn the_certificate_must_be_right() {
    let test = TestCertificate::new("right", HOST);
    let other_name = TestCertificate::new("other-name", "example.com");
    let port = serve(Some(test.files.clone())).await;
    let untrusted = ask(port, Some(other_name.ca_bundle.clone())).await;
    assert_eq!(untrusted, Err(Failure::Garbled));

    let port = serve(Some(other_name.files.clone())).await;
    let misnamed = ask(port, Some(other_name.ca_bundle.clone())).await;
    assert_eq!(misnamed, Err(Failure::Garbled));
}

#[tokio::test]
async fn a_renewed_certificate_is_used_right_away() {
    let old = TestCertificate::new("old", HOST);
    let new = TestCertificate::new("new", HOST);
    let port = serve(Some(old.files.clone())).await;
    let ca_bundle = Some(new.ca_bundle.clone());
    assert_eq!(ask(port, ca_bundle.clone()).await, Err(Failure::Garbled));
    std::fs::copy(&new.files.cert, &old.files.cert).unwrap();
    std::fs::copy(&new.files.key, &old.files.key).unwrap();
    assert_eq!(ask(port, ca_bundle).await, Ok("true".into()));
}

/// A connection that sends plain HTTP, as if from `address`.
async fn plain_from(address: &str, tls: Option<&Helper>) -> Result<bool> {
    let listener = TcpListener::bind((HOST, 0)).await?;
    let client = TcpStream::connect(listener.local_addr()?).await?;
    client.try_write(b"GET / HTTP/1.1\r\n\r\n")?;
    let (stream, _) = listener.accept().await?;
    let connection = prepare(stream, address.parse()?, tls).await?;
    Ok(connection.1.private)
}

#[tokio::test]
async fn plain_http_from_other_machines() {
    let test = TestCertificate::new("others", HOST);
    let helper = helper_for(test.files.clone());
    let tls = Some(&helper);
    for other in ["192.0.2.1:1", "[::ffff:192.0.2.1]:1", "[2001:db8::1]:1"] {
        assert!(!plain_from(other, None).await.unwrap(), "{other}");
        assert!(plain_from(other, tls).await.is_err(), "{other}");
    }
    for local in ["127.0.0.1:1", "[::ffff:127.0.0.1]:1", "[::1]:1"] {
        assert!(plain_from(local, None).await.unwrap(), "{local}");
        assert!(plain_from(local, tls).await.unwrap(), "{local}");
    }
}
