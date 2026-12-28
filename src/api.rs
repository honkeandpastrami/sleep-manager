//! The HTTP API, apart from the HTTP server: a request in, a reply out.

mod sleeper;
mod waker;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};

use crate::auth::Verifier;
use crate::commands::Commands;
use crate::config::Config;
use crate::host::{self, Names, Role};
use crate::peer::Peer;
use crate::state::{Settings, Sleeper};
use crate::tls;

/// What the API needs from the machine it runs on.
pub struct System {
    pub commands: Commands,
    /// Seconds since the epoch.
    pub now: Box<dyn Fn() -> f64 + Send + Sync>,
}

pub struct App {
    pub config: Config,
    pub role: Role,
    checksum: String,
    system: System,
    sleeper: Mutex<Sleeper>,
    verifier: Verifier,
}

pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    /// Whether it comes from this machine or over TLS.
    pub private: bool,
    pub api_key: Option<&'a str>,
    pub signature: Option<&'a str>,
    pub body: &'a [u8],
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    /// The method to use instead, after a wrong one.
    pub allow: Option<&'static str>,
    pub body: Value,
}

enum Error {
    Unauthorized(&'static str),
    NotFound,
    MethodNotAllowed(&'static str),
    CommandFailed,
}

type Handler = fn(&App, &Request) -> Result<Value, Error>;

impl App {
    pub fn new(config: Config, names: &Names, system: System) -> Result<Self> {
        let common = &config.common;
        let settings = Settings {
            wake_timeout: common.wake_timeout,
            heartbeat_interval: common.heartbeat_interval,
            miss_threshold: common.heartbeat_miss_threshold,
        };
        Ok(Self {
            role: host::role(&config, names)?,
            checksum: config.checksum(),
            config,
            system,
            sleeper: Mutex::new(Sleeper::new(settings)),
            verifier: Verifier::default(),
        })
    }

    /// Answers one request. Runs commands and calls the other machine, so it
    /// can take seconds.
    pub fn handle(&self, request: &Request) -> Reply {
        match self.route(request) {
            Ok(body) => Reply {
                status: 200,
                allow: None,
                body,
            },
            Err(e) => e.reply(),
        }
    }

    /// The timeout transitions of the waker's view of the sleeper.
    pub fn check_timeouts(&self) {
        self.sleeper().check_timeouts((self.system.now)());
    }

    /// Identifies this machine's config to the other one.
    pub fn checksum(&self) -> &str {
        &self.checksum
    }

    /// The machine called `name` in the config.
    pub fn peer(&self, name: &str, timeout: Duration) -> Peer {
        let common = &self.config.common;
        Peer {
            name: name.to_owned(),
            domain: common.domain.clone(),
            port: common.port,
            api_key: common.api_key.clone(),
            ca_bundle: common.tls_cert.as_ref().map(|_| tls::CA_BUNDLE.into()),
            timeout,
        }
    }

    fn route(&self, request: &Request) -> Result<Value, Error> {
        let (method, handler): (_, Handler) = match (self.role, request.path) {
            (_, "/health") => ("GET", health),
            (Role::Waker, "/waker/config") => ("GET", config),
            (Role::Waker, "/waker/wake") => ("GET", waker::wake),
            (Role::Waker, "/waker/suspend") => ("GET", waker::suspend),
            (Role::Waker, "/waker/status") => ("GET", waker::status),
            (Role::Waker, "/waker/heartbeat") => ("POST", waker::heartbeat),
            (Role::Sleeper, "/sleeper/config") => ("GET", config),
            (Role::Sleeper, "/sleeper/suspend") => ("GET", sleeper::suspend),
            (Role::Sleeper, "/sleeper/status") => ("GET", sleeper::status),
            _ => return Err(Error::NotFound),
        };
        if request.method != method {
            return Err(Error::MethodNotAllowed(method));
        }
        if request.path != "/health" {
            self.authorize(request)?;
        }
        handler(self, request)
    }

    /// A signature, or the API key itself when nobody can read it on the way.
    fn authorize(&self, request: &Request) -> Result<(), Error> {
        let key = &self.config.common.api_key;
        if let Some(signature) = request.signature {
            let Request {
                method, path, body, ..
            } = request;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let now = (self.system.now)() as u64;
            return self
                .verifier
                .check(key, signature, now, method, path, body)
                .map_err(|reason| {
                    tracing::warn!("refused {path}: {reason}");
                    Error::Unauthorized("Invalid signature")
                });
        }
        if !request.private {
            return Err(Error::Unauthorized(
                "Requests from other machines must be signed",
            ));
        }
        if request.api_key != Some(key) {
            return Err(Error::Unauthorized("Invalid or missing API key"));
        }
        Ok(())
    }

    /// The state is replaced in single steps, so a panic elsewhere can't
    /// leave it half changed.
    fn sleeper(&self) -> MutexGuard<'_, Sleeper> {
        self.sleeper.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs a command to its end and returns its output. The log says why it
    /// failed.
    fn run(&self, args: &[&str]) -> Result<String, Error> {
        self.system.commands.run(args).map_err(|e| {
            tracing::error!("{e:#}");
            Error::CommandFailed
        })
    }
}

impl Error {
    fn reply(self) -> Reply {
        let (status, kind, message, allow) = match self {
            Self::Unauthorized(message) => (401, "Unauthorized", message, None),
            Self::NotFound => (404, "NotFound", "No such endpoint on this machine", None),
            Self::MethodNotAllowed(allow) => {
                (405, "MethodNotAllowed", "Wrong HTTP method", Some(allow))
            }
            Self::CommandFailed => (500, "CommandFailed", "Command failed", None),
        };
        tracing::warn!("{status}: {message}");
        Reply {
            status,
            allow,
            body: json!({"error": {"type": kind, "message": message}}),
        }
    }
}

/// Always a 200. `status` says whether the command this role needs is there.
fn health(app: &App, _: &Request) -> Result<Value, Error> {
    let command = match app.role {
        Role::Waker => &app.config.waker.wol_exec,
        Role::Sleeper => &app.config.sleeper.systemctl_command,
    };
    let mut reply = json!({"status": "healthy", "role": app.role.as_str()});
    if !app.system.commands.exists(command) {
        reply["status"] = json!("unhealthy");
        reply["error"] = json!(format!("{command} not found"));
    }
    Ok(reply)
}

fn config(app: &App, _: &Request) -> Result<Value, Error> {
    let mut reply = json!(app.config);
    reply["config_checksum"] = json!(app.checksum);
    Ok(reply)
}

#[cfg(test)]
mod tests;
