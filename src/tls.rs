//! HTTPS, when `common.tls_cert` and `common.tls_key` are set.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rustls::ServerConfig;
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::{Deserialize, Serialize};

use crate::config::Config;

/// The certificate authorities this machine trusts.
pub const CA_BUNDLE: &str = "/etc/ssl/certs/ca-certificates.crt";

pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(aws_lc_rs::default_provider())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Files {
    /// The certificate and the intermediate ones, in PEM format.
    pub cert: PathBuf,
    pub key: PathBuf,
}

/// What the files hold. Not `Debug`, to keep the key out of logs.
#[derive(Deserialize, Serialize)]
pub struct Pem {
    cert: String,
    key: String,
}

impl Files {
    /// The files the config names, or `None` for plain HTTP.
    pub fn configured(config: &Config) -> Result<Option<Self>> {
        let common = &config.common;
        match (common.tls_cert.clone(), common.tls_key.clone()) {
            (Some(cert), Some(key)) => Ok(Some(Self { cert, key })),
            (None, None) => Ok(None),
            _ => bail!("common.tls_cert and common.tls_key need each other"),
        }
    }

    /// Only the helper can count on being allowed to.
    pub fn read(&self) -> Result<Pem> {
        let read = |path: &Path| {
            std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
        };
        Ok(Pem {
            cert: read(&self.cert)?,
            key: read(&self.key)?,
        })
    }
}

impl Pem {
    /// Fails if the certificate and the key don't belong together.
    pub fn server_config(&self) -> Result<Arc<ServerConfig>> {
        let chain = CertificateDer::pem_slice_iter(self.cert.as_bytes())
            .collect::<Result<Vec<_>, _>>()
            .context("common.tls_cert is not a PEM certificate")?;
        let key = PrivateKeyDer::from_pem_slice(self.key.as_bytes())
            .context("common.tls_key is not a PEM key")?;
        let config = ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .context("unusable TLS certificate or key")?;
        Ok(Arc::new(config))
    }
}

#[cfg(test)]
pub mod tests;
