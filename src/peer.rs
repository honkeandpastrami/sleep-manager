//! HTTP to the other machine.

use std::net::ToSocketAddrs;
use std::time::{Duration, SystemTime};

use ureq::http::Response;
use ureq::{Agent, Body, ResponseExt};

use crate::auth;

/// The other machine, by its name in the config.
pub struct Peer {
    pub name: String,
    pub domain: String,
    pub port: String,
    pub api_key: String,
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
        let request = self.agent().get(self.url(path)?);
        answer(
            request
                .header(auth::HEADER, self.sign("GET", path, ""))
                .call(),
        )
    }

    pub fn post(&self, path: &str, json: &str) -> Result<Answer, Failure> {
        let request = self.agent().post(self.url(path)?);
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

    fn agent(&self) -> Agent {
        Agent::config_builder()
            .http_status_as_error(false)
            .proxy(None)
            .timeout_connect(Some(self.timeout))
            .timeout_per_read(Some(self.timeout))
            .build()
            .new_agent()
    }

    fn url(&self, path: &str) -> Result<String, Failure> {
        let host = self.host(resolves).ok_or(Failure::Unreachable)?;
        Ok(format!("http://{host}:{}{path}", self.port))
    }

    /// `name.domain`, or `name.local` over mDNS when that doesn't resolve.
    fn host(&self, resolves: impl Fn(&str) -> bool) -> Option<String> {
        let configured = format!("{}.{}", self.name, self.domain);
        let mdns = format!("{}.local", self.name);
        [configured, mdns].into_iter().find(|host| resolves(host))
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
    match error {
        ureq::Error::Timeout(_) => Failure::TimedOut,
        ureq::Error::Io(_) | ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => {
            Failure::Unreachable
        }
        _ => Failure::Garbled,
    }
}

#[cfg(test)]
mod tests;
