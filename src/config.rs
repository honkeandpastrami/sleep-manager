//! Service configuration: the TOML file both machines share.
//!
//! Values stay as they are in the file instead of going into typed structs:
//! `/waker/config` and `/sleeper/config` return them, keys nobody reads
//! included, and the checksum covers them all. Each is checked where it's used,
//! so a machine doesn't need the settings of the other role.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::pyjson;

/// Where the package installs the configuration file.
pub const DEFAULT_PATH: &str = "/etc/sleep-manager/sleep-manager-config.toml";

/// The port when `common.port` is missing.
pub const DEFAULT_PORT: u16 = 51339;

/// The API key in the packaged configuration file.
const EXAMPLE_API_KEY: &str = "your-secure-api-key-here";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub common: Section,
    pub waker: Section,
    pub sleeper: Section,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("invalid config {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let table: toml::Table = text.parse()?;
        Ok(Self {
            common: Section::from_table(&table, "common")?,
            waker: Section::from_table(&table, "waker")?,
            sleeper: Section::from_table(&table, "sleeper")?,
        })
    }

    /// Identifies this configuration to the other machine: two machines with
    /// the same settings have the same checksum, whatever the key order. The
    /// certificate's paths don't count: each machine may have its own.
    pub fn checksum(&self) -> String {
        let mut common = self.common.0.clone();
        common.retain(|key, _| !matches!(key.as_str(), "tls_cert" | "tls_key"));
        let all = json!({
            "common": common,
            "waker": self.waker.0,
            "sleeper": self.sleeper.0,
        });
        let hash = Sha256::digest(pyjson::spaced(&all));
        hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
    }

    /// Whether signatures made with the API key could give it away: a short
    /// one can be found by trial, and the packaged example is public.
    pub fn weak_api_key(&self) -> bool {
        let key = self.common.text("api_key").unwrap_or_default();
        key.len() < 16 || key == EXAMPLE_API_KEY
    }

    /// The port to listen on.
    pub fn port(&self) -> Result<u16> {
        match self.common.get("port") {
            None => Ok(DEFAULT_PORT),
            Some(port) => plain(port).parse().context("invalid common.port"),
        }
    }
}

/// One table of the file, with lowercase keys.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Section(pub Map<String, Value>);

impl Section {
    /// `name` or `NAME`, or empty when the file has neither.
    fn from_table(table: &toml::Table, name: &str) -> Result<Self> {
        let Some(section) = table.get(name).or_else(|| table.get(&name.to_uppercase())) else {
            return Ok(Self::default());
        };
        let toml::Value::Table(section) = section else {
            bail!("{name} config section must be a table");
        };
        let mut map = Map::new();
        for (key, value) in section {
            let value = to_json(value).with_context(|| format!("{name}.{key}"))?;
            map.insert(key.to_lowercase(), value);
        }
        Ok(Self(map))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// The value as text, or the missing key.
    pub fn text(&self, key: &'static str) -> Result<String, MissingKey> {
        self.get(key).map(plain).ok_or(MissingKey(key))
    }

    /// The value as a number, which may be written as text, or `default` when
    /// it's missing.
    pub fn number_or(&self, key: &str, default: f64) -> Result<f64> {
        match self.get(key) {
            None => Ok(default),
            Some(value) => {
                as_number(value).with_context(|| format!("invalid {key}: must be numeric"))
            }
        }
    }
}

/// A key that an operation needs and the file doesn't have.
#[derive(Debug, PartialEq)]
pub struct MissingKey(pub &'static str);

pub fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// The value without quotes, to build names and URLs from.
fn plain(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => pyjson::compact(other),
    }
}

fn to_json(value: &toml::Value) -> Result<Value> {
    Ok(match value {
        toml::Value::String(s) => json!(s),
        toml::Value::Integer(i) => json!(i),
        toml::Value::Boolean(b) => json!(b),
        toml::Value::Float(f) if f.is_finite() => json!(f),
        toml::Value::Float(_) => bail!("infinity and NaN are not supported"),
        toml::Value::Datetime(_) => bail!("dates are not supported"),
        toml::Value::Array(items) => items.iter().map(to_json).collect::<Result<_>>()?,
        toml::Value::Table(table) => {
            let entries = table.iter().map(|(k, v)| Ok((k.clone(), to_json(v)?)));
            Value::Object(entries.collect::<Result<_>>()?)
        }
    })
}

#[cfg(test)]
mod tests;
