//! Running system commands.

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// Runs commands found on `path`, in the form of the `PATH` variable.
pub struct Commands {
    path: OsString,
}

impl Commands {
    pub fn new(path: OsString) -> Self {
        Self { path }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(args[0]);
        command
            .args(&args[1..])
            .env("PATH", &self.path)
            .stdin(Stdio::null());
        command
    }

    /// Runs a command to its end and returns what it printed. Errors have no
    /// MAC addresses in them.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        let name = redact(&args.join(" "));
        let output = self.command(args).output();
        let output = output.with_context(|| format!("cannot run {name}"))?;
        if !output.status.success() {
            let stderr = redact(&String::from_utf8_lossy(&output.stderr));
            bail!("{name}: {}: {}", output.status, stderr.trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Starts a command and doesn't wait for it. Its result is only logged.
    pub fn start(&self, args: &[&str]) -> Result<()> {
        let name = redact(&args.join(" "));
        let child = self.command(args).spawn();
        let mut child = child.with_context(|| format!("cannot run {name}"))?;
        std::thread::spawn(move || match child.wait() {
            Ok(status) if status.success() => {}
            Ok(status) => tracing::error!("{name}: {status}"),
            Err(e) => tracing::error!("{name}: {e}"),
        });
        Ok(())
    }

    /// Whether this is an executable, by its path or its name on `path`.
    pub fn exists(&self, command: &str) -> bool {
        std::env::split_paths(&self.path).any(|directory| {
            // An absolute path replaces the directory.
            let file = directory.join(command).metadata();
            file.is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    }
}

/// Hides MAC addresses in text that goes to logs.
pub fn redact(text: &str) -> String {
    const MAC: usize = "aa:bb:cc:dd:ee:ff".len();
    let bytes = text.as_bytes();
    let is_mac = |at: usize| {
        bytes.get(at..at + MAC).is_some_and(|b| {
            b.iter().enumerate().all(|(i, c)| match i % 3 {
                2 => *c == b':',
                _ => c.is_ascii_hexdigit(),
            })
        })
    };
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        if is_mac(at) {
            out.push_str("xx:xx:xx:xx:xx:xx");
            at += MAC;
        } else {
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

#[cfg(test)]
mod tests;
