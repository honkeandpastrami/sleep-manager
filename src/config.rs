//! Service configuration: the TOML file both machines share.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};

/// Where the package installs the configuration file.
pub const DEFAULT_PATH: &str = "/etc/sleep-manager/sleep-manager-config.toml";

/// The API key in the packaged configuration file.
const EXAMPLE_API_KEY: &str = "your-secure-api-key-here";

/// Serialized for the checksum and the API, without what is secret or may
/// differ between the machines.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub common: Common,
    pub waker: Waker,
    pub sleeper: Sleeper,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Common {
    pub domain: String,
    #[serde(default = "defaults::port")]
    pub port: u16,
    #[serde(deserialize_with = "api_key", skip_serializing)]
    pub api_key: String,
    #[serde(default = "defaults::request_timeout", deserialize_with = "seconds")]
    pub default_request_timeout: f64,
    #[serde(default = "defaults::heartbeat_interval", deserialize_with = "seconds")]
    pub heartbeat_interval: f64,
    #[serde(default = "defaults::heartbeat_miss_threshold")]
    pub heartbeat_miss_threshold: f64,
    #[serde(default = "defaults::wake_timeout", deserialize_with = "seconds")]
    pub wake_timeout: f64,
    #[serde(skip_serializing)]
    pub tls_cert: Option<PathBuf>,
    #[serde(skip_serializing)]
    pub tls_key: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Waker {
    pub name: String,
    #[serde(default = "defaults::wol_exec")]
    pub wol_exec: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Sleeper {
    pub name: String,
    pub mac_address: String,
    #[serde(default = "defaults::systemctl_command")]
    pub systemctl_command: String,
    #[serde(default = "defaults::suspend_verb")]
    pub suspend_verb: String,
    #[serde(default = "defaults::status_verb")]
    pub status_verb: String,
}

/// The values in the packaged configuration file.
mod defaults {
    pub fn port() -> u16 {
        51339
    }
    pub fn request_timeout() -> f64 {
        4.0
    }
    pub fn heartbeat_interval() -> f64 {
        60.0
    }
    pub fn heartbeat_miss_threshold() -> f64 {
        3.0
    }
    pub fn wake_timeout() -> f64 {
        120.0
    }
    pub fn wol_exec() -> String {
        "/usr/sbin/etherwake".into()
    }
    pub fn systemctl_command() -> String {
        "/usr/bin/systemctl".into()
    }
    pub fn suspend_verb() -> String {
        "suspend".into()
    }
    pub fn status_verb() -> String {
        "is-system-running".into()
    }
}

/// The usual error for a wrong type would have the key in it.
fn api_key<'de, D: Deserializer<'de>>(value: D) -> Result<String, D::Error> {
    let key = String::deserialize(value).ok().filter(|k| !k.is_empty());
    key.ok_or_else(|| D::Error::custom("api_key must be text in quotes, and not empty"))
}

/// A number that `Duration` can hold.
fn seconds<'de, D: Deserializer<'de>>(value: D) -> Result<f64, D::Error> {
    let seconds = f64::deserialize(value)?;
    Duration::try_from_secs_f64(seconds).map_err(D::Error::custom)?;
    Ok(seconds)
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("invalid config {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        // Not the error's own text: it quotes the line, which can be the key's.
        toml::from_str(text).map_err(|e| {
            let before = e.span().and_then(|span| text.get(..span.start));
            let line = before.unwrap_or_default().matches('\n').count() + 1;
            anyhow!("line {line}: {}", e.message())
        })
    }

    /// Two machines with the same settings have the same checksum.
    pub fn checksum(&self) -> String {
        let settings = serde_json::to_vec(self).expect("plain data");
        let hash = Sha256::digest(settings);
        hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
    }

    /// Whether signatures made with the API key could give it away: a short
    /// one can be found by trial, and the packaged example is public.
    pub fn weak_api_key(&self) -> bool {
        let key = &self.common.api_key;
        key.len() < 16 || key == EXAMPLE_API_KEY
    }
}

#[cfg(test)]
pub mod tests;
