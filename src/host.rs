//! This machine's names, and the role they give it.

use std::collections::BTreeSet;
use std::net::{IpAddr, ToSocketAddrs};

use anyhow::{Result, bail};

use crate::config::{Config, Section};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    Waker,
    Sleeper,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waker => "waker",
            Self::Sleeper => "sleeper",
        }
    }
}

/// The hostname, and the full name that the system resolves it to.
#[derive(Debug, Clone)]
pub struct Names {
    pub hostname: String,
    pub fqdn: String,
}

impl Names {
    /// Asks the system, so it can take as long as a DNS lookup.
    pub fn current() -> Self {
        let hostname = dns_lookup::get_hostname().unwrap_or_default();
        let fqdn = full_name(&hostname).unwrap_or_else(|| hostname.clone());
        Self { hostname, fqdn }
    }

    /// Lowercase, each with and without its domain.
    fn all(&self) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        for name in [&self.hostname, &self.fqdn] {
            let name = name.to_lowercase();
            if let Some((short, _)) = name.split_once('.') {
                names.insert(short.to_owned());
            }
            names.insert(name);
        }
        names
    }
}

/// The name that the hostname's own address resolves back to, which on Debian
/// is the first name on its /etc/hosts line.
fn full_name(hostname: &str) -> Option<String> {
    let address = (hostname, 0).to_socket_addrs().ok()?.next()?;
    let name = dns_lookup::lookup_addr(&address.ip()).ok()?;
    // An address without a name comes back as the address.
    (name.contains('.') && name.parse::<IpAddr>().is_err()).then_some(name)
}

/// The role whose `name`, alone or with `common.domain`, is one of ours.
pub fn role(config: &Config, names: &Names) -> Result<Role> {
    let ours = names.all();
    let matches = |section: &Section| {
        let Some(name) = section.text("name").ok().filter(|n| !n.is_empty()) else {
            return false;
        };
        let name = name.to_lowercase();
        let domain = config.common.text("domain").unwrap_or_default();
        ours.contains(&name)
            || (!domain.is_empty() && ours.contains(&format!("{name}.{}", domain.to_lowercase())))
    };
    match (matches(&config.waker), matches(&config.sleeper)) {
        (true, false) => Ok(Role::Waker),
        (false, true) => Ok(Role::Sleeper),
        (both, _) => bail!(
            "this machine's name (hostname {}, full name {}) matches {}",
            names.hostname,
            names.fqdn,
            if both {
                "both waker.name and sleeper.name"
            } else {
                "neither waker.name nor sleeper.name"
            },
        ),
    }
}

#[cfg(test)]
mod tests;
