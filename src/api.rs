//! The HTTP API, apart from the HTTP server: a request in, a reply out.
//!
//! Its answers are the Python version's, byte for byte. `tests/fixtures/api.json`
//! holds the recordings. That includes the odd ones: a wrong method is a 500,
//! and HEAD does what GET does. Only authentication changed: a request from
//! another machine must be signed (`auth.rs`) or use TLS.

mod sleeper;
mod waker;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};

use crate::auth::Verifier;
use crate::commands::{Commands, redact};
use crate::config::{Config, MissingKey, Section, as_number};
use crate::host::{self, Names, Role};
use crate::peer::Peer;
use crate::pyjson;
use crate::state::{Settings, Sleeper};
use crate::tls;

/// What the API needs from the machine it runs on.
pub struct System {
    pub commands: Commands,
    pub names: Box<dyn Fn() -> Names + Send + Sync>,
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
    pub content_type: Option<&'a str>,
    pub body: &'a [u8],
}

#[derive(Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    pub allow: Option<&'static str>,
    pub body: String,
}

const HTML: &str = "text/html; charset=utf-8";

enum Error {
    NotFound,
    Unauthorized(&'static str),
    MissingConfig(&'static str),
    Command {
        message: &'static str,
        command: String,
        code: i32,
    },
    Unexpected(&'static str),
}

impl From<MissingKey> for Error {
    fn from(MissingKey(key): MissingKey) -> Self {
        Self::MissingConfig(key)
    }
}

type Handler = fn(&App, &Request) -> Result<Value, Error>;

impl App {
    pub fn new(config: Config, system: System) -> Result<Self> {
        let role = host::role(&config, &(system.names)())?;
        // Only the waker uses these, so a bad value doesn't stop the sleeper.
        let number = |key, default| match role {
            Role::Waker => config.common.number_or(key, default),
            Role::Sleeper => Ok(default),
        };
        let settings = Settings {
            wake_timeout: number("wake_timeout", 120.0)?,
            heartbeat_interval: number("heartbeat_interval", 60.0)?,
            miss_threshold: number("heartbeat_miss_threshold", 3.0)?.trunc(),
        };
        Ok(Self {
            checksum: config.checksum(),
            role,
            config,
            system,
            sleeper: Mutex::new(Sleeper::new(settings)),
            verifier: Verifier::default(),
        })
    }

    /// Answers one request. Runs commands and calls the other machine, so it
    /// can take seconds.
    pub fn handle(&self, request: &Request) -> Reply {
        self.route(request).unwrap_or_else(|e| e.reply())
    }

    /// The timeout transitions of the waker's view of the sleeper.
    pub fn check_timeouts(&self) {
        self.sleeper().check_timeouts((self.system.now)());
    }

    /// Identifies this machine's config to the other one.
    pub fn checksum(&self) -> &str {
        &self.checksum
    }

    /// The machine that `section` names.
    pub fn peer(&self, section: &Section, timeout: Duration) -> Result<Peer, MissingKey> {
        let common = &self.config.common;
        Ok(Peer {
            name: section.text("name")?,
            domain: common.text("domain")?,
            port: common.text("port")?,
            api_key: common.text("api_key")?,
            ca_bundle: common.get("tls_cert").map(|_| tls::CA_BUNDLE.into()),
            timeout,
        })
    }

    fn route(&self, request: &Request) -> Result<Reply, Error> {
        if request.path == "/" {
            return match request.method {
                "GET" | "HEAD" => Ok(html("Welcome to sleep manager!", None)),
                "OPTIONS" => Ok(html("", Some("GET, HEAD, OPTIONS"))),
                _ => Err(Error::Unexpected("method not allowed")),
            };
        }
        let (post, public, handler): (bool, bool, Handler) = match (self.role, request.path) {
            (_, "/health") => (false, true, health),
            (Role::Waker, "/waker/config") => (false, false, waker::config),
            (Role::Waker, "/waker/wake") => (false, false, waker::wake),
            (Role::Waker, "/waker/suspend") => (false, false, waker::suspend),
            (Role::Waker, "/waker/status") => (false, false, waker::status),
            (Role::Waker, "/waker/heartbeat") => (true, false, waker::heartbeat),
            (Role::Sleeper, "/sleeper/config") => (false, false, sleeper::config),
            (Role::Sleeper, "/sleeper/suspend") => (false, false, sleeper::suspend),
            (Role::Sleeper, "/sleeper/status") => (false, false, sleeper::status),
            _ => return Err(Error::NotFound),
        };
        match (request.method, post) {
            ("OPTIONS", false) => return Ok(html("", Some("GET, HEAD, OPTIONS"))),
            ("OPTIONS", true) => return Ok(html("", Some("OPTIONS, POST"))),
            ("GET" | "HEAD", false) | ("POST", true) => {}
            _ => return Err(Error::Unexpected("method not allowed")),
        }
        if !public {
            self.authorize(request)?;
        }
        Ok(json_reply(200, &handler(self, request)?))
    }

    /// A signature, or the API key itself when nobody can read it on the way.
    fn authorize(&self, request: &Request) -> Result<(), Error> {
        let key = self.config.common.get("api_key").and_then(Value::as_str);
        let key = key.filter(|key| !key.is_empty());
        if let Some(signature) = request.signature {
            let key = key.ok_or(Error::Unauthorized("Invalid signature"))?;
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
        if key.is_none() || request.api_key != key {
            return Err(Error::Unauthorized("Invalid or missing API key"));
        }
        Ok(())
    }

    /// The state is replaced in single steps, so a panic elsewhere can't
    /// leave it half changed.
    fn sleeper(&self) -> MutexGuard<'_, Sleeper> {
        self.sleeper.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Error {
    fn reply(self) -> Reply {
        let (status, kind, message, details) = match self {
            Self::NotFound => {
                let message = "The requested URL was not found on the server.";
                let error = json!({"type": "NotFound", "message": message});
                return json_reply(404, &json!({"error": error}));
            }
            Self::Unauthorized(message) => {
                (401, "SleepManagerError", message.to_owned(), json!({}))
            }
            Self::MissingConfig(key) => (
                500,
                "ConfigurationError",
                format!("Missing configuration: {key}"),
                json!({}),
            ),
            Self::Command {
                message,
                command,
                code,
            } => (
                500,
                "SystemCommandError",
                message.to_owned(),
                json!({
                    "command": redact(&command),
                    "return_code": code,
                    "stderr": "[redacted]",
                }),
            ),
            Self::Unexpected(reason) => {
                tracing::error!("{reason}");
                (
                    500,
                    "UnexpectedError",
                    "An unexpected error occurred".to_owned(),
                    json!({"error": "Unexpected error"}),
                )
            }
        };
        tracing::error!("{kind}: {message}");
        let error = json!({"type": kind, "message": message, "details": details});
        json_reply(status, &json!({"error": error}))
    }
}

fn json_reply(status: u16, value: &Value) -> Reply {
    Reply {
        status,
        content_type: "application/json",
        allow: None,
        body: pyjson::compact(value) + "\n",
    }
}

fn html(body: &str, allow: Option<&'static str>) -> Reply {
    Reply {
        status: 200,
        content_type: HTML,
        allow,
        body: body.to_owned(),
    }
}

/// Always a 200. `status` says whether the config and the command this role
/// needs are fine.
fn health(app: &App, _: &Request) -> Result<Value, Error> {
    let config = &app.config;
    // Asked again each time: the hostname may have changed since the start.
    let role = host::role(config, &(app.system.names)()).ok();
    let mut errors: Vec<String> = Vec::new();
    let require = |errors: &mut Vec<String>, name: &str, section: &Section, keys: &[&str]| {
        let missing = keys.iter().filter(|key| section.get(key).is_none());
        errors.extend(missing.map(|key| format!("Missing {name}.{key}")));
    };
    let command = match role {
        Some(Role::Waker) => {
            require(&mut errors, "waker", &config.waker, &["name", "wol_exec"]);
            if config.sleeper.is_empty() {
                errors.push("Missing sleeper".into());
            } else {
                require(
                    &mut errors,
                    "sleeper",
                    &config.sleeper,
                    &["name", "mac_address"],
                );
            }
            Some("etherwake")
        }
        Some(Role::Sleeper) => {
            let keys = ["systemctl_command", "suspend_verb", "status_verb"];
            require(&mut errors, "sleeper", &config.sleeper, &keys);
            Some("systemctl")
        }
        None => None,
    };
    if role.is_none() {
        errors.push("Configuration error".into());
    } else {
        if config.common.get("api_key").is_none() {
            errors.push("Missing common.api_key".into());
        }
        for key in [
            "heartbeat_interval",
            "wake_timeout",
            "heartbeat_miss_threshold",
        ] {
            if config
                .common
                .get(key)
                .is_some_and(|v| as_number(v).is_none())
            {
                errors.push(format!("Invalid common.{key}: must be numeric"));
            }
        }
    }

    let found = command.map(|name| (name, app.system.commands.find(name)));
    let healthy = errors.is_empty() && found.as_ref().is_none_or(|(_, path)| path.is_some());
    let commands: Value = found
        .into_iter()
        .map(|(name, path)| {
            let result = match path {
                Some(path) => json!({"available": true, "path": path, "error": null}),
                None => json!({"available": false, "error": format!("Command {name} not found")}),
            };
            (name.to_owned(), result)
        })
        .collect();
    Ok(json!({
        "status": if healthy { "healthy" } else { "unhealthy" },
        "config": {
            "valid": errors.is_empty(),
            "role": role.map(Role::as_str),
            "errors": errors,
        },
        "commands": commands,
    }))
}

#[cfg(test)]
mod tests;
