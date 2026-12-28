use std::os::unix::fs::{PermissionsExt, symlink};

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};

use super::*;
use crate::config::tests::{minimal, minimal_text};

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

    fn config(&self) -> PathBuf {
        let path = self.directory.join("config.toml");
        let (cert, key) = (self.files.cert.display(), self.files.key.display());
        let text = minimal_text(&format!("tls_cert = \"{cert}\"\ntls_key = \"{key}\""));
        fs::write(&path, text).unwrap();
        path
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

#[test]
fn copies_are_private_and_replaced() {
    let test = TestCertificate::new("copies", "example.com");
    let config = test.config();
    let runtime = test.directory.join("run");
    fs::create_dir(&runtime).unwrap();
    let copies = Files::copies(&runtime);

    // What the service's user could plant to have root overwrite a file.
    let victim = test.directory.join("victim");
    fs::write(&victim, "untouched").unwrap();
    symlink(&victim, copies.key.with_extension("new")).unwrap();
    symlink(&victim, &copies.key).unwrap();

    copy_certificates(&config, &runtime).unwrap();
    copies.load().unwrap();
    assert_eq!(fs::read_to_string(&victim).unwrap(), "untouched");
    let mode = fs::symlink_metadata(&copies.key).unwrap().permissions();
    assert_eq!(mode.mode() & 0o7777, 0o400);

    let renewed = TestCertificate::new("renewed", "example.com");
    copy_certificates(&renewed.config(), &runtime).unwrap();
    copies.load().unwrap();
    let read = |path| fs::read(path).unwrap();
    assert_eq!(read(&copies.cert), read(&renewed.files.cert));

    // Half a renewal: the key isn't this certificate's.
    fs::copy(&renewed.files.cert, &test.files.cert).unwrap();
    assert!(copy_certificates(&config, &runtime).is_err());
    copies.load().unwrap();
}

#[test]
fn nothing_to_copy_without_tls() {
    let test = TestCertificate::new("plain", "example.com");
    let config = test.directory.join("config.toml");
    fs::write(&config, minimal_text("")).unwrap();
    copy_certificates(&config, Path::new("/nonexistent")).unwrap();
}
