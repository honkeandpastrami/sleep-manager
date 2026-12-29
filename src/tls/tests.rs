use std::fs;

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};

use super::*;
use crate::config::tests::minimal;

/// A directory of its own for each test, with a certificate for `name`, its
/// key, and the authority that vouches for it.
pub struct TestCertificate {
    pub directory: PathBuf,
    pub files: Files,
    pub ca_bundle: PathBuf,
}

impl TestCertificate {
    pub fn new(test: &str, name: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("sleep-manager-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir(&directory).unwrap();

        let mut authority = CertificateParams::default();
        authority.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let authority =
            CertifiedIssuer::self_signed(authority, KeyPair::generate().unwrap()).unwrap();
        let key = KeyPair::generate().unwrap();
        let certificate = CertificateParams::new([name.to_owned()])
            .unwrap()
            .signed_by(&key, &authority)
            .unwrap();

        let write = |file: &str, content: String| {
            let path = directory.join(file);
            fs::write(&path, content).unwrap();
            path
        };
        Self {
            files: Files {
                cert: write("fullchain.pem", certificate.pem()),
                key: write("privkey.pem", key.serialize_pem()),
            },
            ca_bundle: write("ca.pem", authority.pem()),
            directory,
        }
    }
}

impl Drop for TestCertificate {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn both_settings_or_none() {
    let files = |text: &str| Files::configured(&minimal(text));
    assert_eq!(files("").unwrap(), None);
    assert!(files("tls_cert = \"a\"").is_err());
    assert!(files("tls_key = \"b\"").is_err());
    let both = files("tls_cert = \"a\"\ntls_key = \"b\"").unwrap();
    assert_eq!(both.unwrap().cert, Path::new("a"));
}
