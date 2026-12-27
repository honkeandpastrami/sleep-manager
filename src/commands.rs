//! Running system commands.

use std::ffi::OsString;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};

/// Runs commands found on `path`, in the form of the `PATH` variable.
pub struct Commands {
    path: OsString,
}

pub struct Output {
    /// The exit code, or minus the signal that ended the command.
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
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

    /// Runs a command to its end.
    pub fn run(&self, args: &[&str]) -> io::Result<Output> {
        let output = self.command(args).output()?;
        let status = output.status;
        Ok(Output {
            code: status
                .code()
                .unwrap_or_else(|| -status.signal().unwrap_or(1)),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    /// Starts a command and doesn't wait for it; its result is only logged.
    pub fn start(&self, args: &[&str]) -> io::Result<()> {
        let mut child = self.command(args).spawn()?;
        let name = args.join(" ");
        std::thread::spawn(move || match child.wait() {
            Ok(status) if status.success() => {}
            Ok(status) => tracing::error!("{name}: {status}"),
            Err(e) => tracing::error!("{name}: {e}"),
        });
        Ok(())
    }

    /// The path of an executable, as `which` finds it.
    pub fn find(&self, name: &str) -> Option<String> {
        std::env::split_paths(&self.path)
            .map(|dir| dir.join(name))
            .find(|file| {
                file.metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
            .map(|file| file.to_string_lossy().into_owned())
    }
}

/// Hides MAC addresses in text that goes to logs or error responses.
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
