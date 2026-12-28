//! HTTP to the other machine.

use std::net::ToSocketAddrs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ureq::config::Config;
use ureq::http::{Response, Uri};
use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig, parse_pem};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, Body, ResponseExt};

use crate::{auth, tls};

/// The other machine, by its name in the config.
pub struct Peer {
    pub name: String,
    pub domain: String,
    pub port: String,
    pub api_key: String,
    /// Whom to trust to vouch for the peer over HTTPS. `None` for plain HTTP.
    pub ca_bundle: Option<PathBuf>,
    /// Longest wait to connect, and between two reads.
    pub timeout: Duration,
}

pub struct Answer {
    pub status: u16,
    pub text: String,
    /// The URL that answered, after any redirects.
    pub url: String,
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    TimedOut,
    /// Nothing answers at that address, or neither name resolves.
    Unreachable,
    /// It answered, but not with usable HTTP.
    Garbled,
}

impl Peer {
    pub fn get(&self, path: &str) -> Result<Answer, Failure> {
        let (agent, url) = self.connect(path)?;
        let request = agent.get(url);
        answer(
            request
                .header(auth::HEADER, self.sign("GET", path, ""))
                .call(),
        )
    }

    pub fn post(&self, path: &str, json: &str) -> Result<Answer, Failure> {
        let (agent, url) = self.connect(path)?;
        let request = agent.post(url);
        answer(
            request
                .header(auth::HEADER, self.sign("POST", path, json))
                .header("Content-Type", "application/json")
                .send(json),
        )
    }

    fn sign(&self, method: &str, path: &str, body: &str) -> String {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let now = now.unwrap_or_default().as_secs();
        auth::sign(&self.api_key, now, method, path, body.as_bytes())
    }

    /// Over HTTPS, the certificate must be for `name.domain`, even when the
    /// address comes from `name.local`: anyone can claim a `.local` name.
    fn connect(&self, path: &str) -> Result<(Agent, String), Failure> {
        let host = self.host(resolves).ok_or(Failure::Unreachable)?;
        let config = Agent::config_builder()
            .http_status_as_error(false)
            .proxy(None)
            .timeout_connect(Some(self.timeout))
            .timeout_per_read(Some(self.timeout));
        let Some(ca_bundle) = &self.ca_bundle else {
            let url = format!("http://{host}:{}{path}", self.port);
            return Ok((config.build().new_agent(), url));
        };
        let roots = roots(ca_bundle).map_err(|e| {
            tracing::error!("cannot read {}: {e}", ca_bundle.display());
            Failure::Garbled
        })?;
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::new_with_certs(&roots))
            .unversioned_rustls_crypto_provider(tls::provider())
            .build();
        let resolver = At(format!("https://{host}:{}", self.port));
        let config = config.tls_config(tls).build();
        let agent = Agent::with_parts(config, DefaultConnector::default(), resolver);
        let url = format!("https://{}.{}:{}{path}", self.name, self.domain, self.port);
        Ok((agent, url))
    }

    /// `name.domain`, or `name.local` over mDNS when that doesn't resolve.
    fn host(&self, resolves: impl Fn(&str) -> bool) -> Option<String> {
        let configured = format!("{}.{}", self.name, self.domain);
        let mdns = format!("{}.local", self.name);
        [configured, mdns].into_iter().find(|host| resolves(host))
    }
}

fn roots(bundle: &Path) -> Result<Vec<Certificate<'static>>, ureq::Error> {
    let pem = std::fs::read(bundle)?;
    let items = parse_pem(&pem).map(|item| {
        Ok(match item? {
            PemItem::Certificate(certificate) => Some(certificate),
            _ => None,
        })
    });
    items.filter_map(Result::transpose).collect()
}

/// Connects to this URL's host, whatever host the request names.
#[derive(Debug)]
struct At(String);

impl Resolver for At {
    fn resolve(
        &self,
        _: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let uri = self.0.parse().map_err(|_| ureq::Error::HostNotFound)?;
        DefaultResolver::default().resolve(&uri, config, timeout)
    }
}

/// Whether the system finds an address: /etc/hosts, DNS, and mDNS for
/// `.local` names when libnss-mdns is installed.
fn resolves(host: &str) -> bool {
    (host, 0)
        .to_socket_addrs()
        .is_ok_and(|mut addresses| addresses.next().is_some())
}

fn answer(result: Result<Response<Body>, ureq::Error>) -> Result<Answer, Failure> {
    let mut response = result.map_err(failure)?;
    let body = response.body_mut().read_to_vec().map_err(failure)?;
    Ok(Answer {
        status: response.status().as_u16(),
        text: String::from_utf8_lossy(&body).into_owned(),
        url: response.get_uri().to_string(),
    })
}

fn failure(error: ureq::Error) -> Failure {
    tracing::debug!("request failed: {error}");
    if let Some(reason) = tls_failure(&error) {
        tracing::error!("TLS to the other machine failed: {reason}");
        return Failure::Garbled;
    }
    match error {
        ureq::Error::Timeout(_) => Failure::TimedOut,
        ureq::Error::Io(_) | ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => {
            Failure::Unreachable
        }
        _ => Failure::Garbled,
    }
}

fn tls_failure(error: &ureq::Error) -> Option<String> {
    match error {
        ureq::Error::Rustls(e) => Some(e.to_string()),
        ureq::Error::Io(e) => {
            let inner = e.get_ref()?.downcast_ref::<rustls::Error>()?;
            Some(inner.to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
