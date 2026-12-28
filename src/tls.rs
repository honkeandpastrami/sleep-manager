//! HTTPS, when `common.tls_cert` and `common.tls_key` are set.
//!
//! Only root can read the key, usually. So systemd runs `copy_certificates` as
//! root when it starts or reloads the service, and the service uses the copies.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, fchown};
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
        let path = |key| config.common.text(key).ok().map(PathBuf::from);
        match (path("tls_cert"), path("tls_key")) {
            (Some(cert), Some(key)) => Ok(Some(Self { cert, key })),
            (None, None) => Ok(None),
            _ => bail!("common.tls_cert and common.tls_key need each other"),
        }
    }

    /// The copies in the service's runtime directory.
    pub fn copies(directory: &Path) -> Self {
        Self {
            cert: directory.join("cert.pem"),
            key: directory.join("key.pem"),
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

/// Copies the configured certificate and key into the runtime directory, for
/// its owner only. Files that can't be used leave the last copies in place.
pub fn copy_certificates(config: &Path, directory: &Path) -> Result<()> {
    let Some(files) = Files::configured(&Config::load(config)?)? else {
        return Ok(());
    };
    files.load()?;
    let copies = Files::copies(directory);
    copy(&files.key, &copies.key)?;
    copy(&files.cert, &copies.cert)
}

/// Runs as root in a directory that the service can write to. So the new file
/// must really be new: a link planted there must not be followed.
fn copy(from: &Path, to: &Path) -> Result<()> {
    let owner = fs::metadata(to.parent().context("no directory")?)?;
    let content = fs::read(from).with_context(|| format!("cannot read {}", from.display()))?;
    let new = to.with_extension("new");
    match fs::remove_file(&new) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o400)
        .open(&new)
        .with_context(|| format!("cannot create {}", new.display()))?;
    fchown(&file, Some(owner.uid()), Some(owner.gid()))?;
    file.write_all(&content)?;
    fs::rename(&new, to)?;
    Ok(())
}

#[cfg(test)]
pub mod tests;
