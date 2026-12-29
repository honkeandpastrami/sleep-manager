//! HTTPS, when `common.tls_cert` and `common.tls_key` are set.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rustls::ServerConfig;
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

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

    /// Reads the files. Fails if they don't belong together.
    pub fn load(&self) -> Result<Arc<ServerConfig>> {
        let read = |path: &Path| format!("cannot read {}", path.display());
        let chain = CertificateDer::pem_file_iter(&self.cert)
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .with_context(|| read(&self.cert))?;
        let key = PrivateKeyDer::from_pem_file(&self.key).with_context(|| read(&self.key))?;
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
