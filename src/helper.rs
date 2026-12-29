//! The operations that need root. systemd runs `sleep-manager helper` as root
//! for each connection to a socket that only the service can open
//! (packaging/helper/sleep-manager-helper.socket).
//!
//! The service sends the operation's name and a line feed, and gets an `Answer`
//! as JSON. It can't say more: paths and the MAC address come from the config,
//! which only root can change.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::commands::Commands;
use crate::config::Config;
use crate::tls::{Files, Pem};

/// `ListenStream` in packaging/helper/sleep-manager-helper.socket.
pub const SOCKET: &str = "/run/sleep-manager-helper.sock";

/// Longest request that is read. The longest operation has 7 letters.
const MAX_REQUEST: u64 = 16;

const SUSPEND: &str = "suspend";
const WAKE: &str = "wake";
const CERTS: &str = "certs";

/// Not `Debug`, because it can have the TLS key in it.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    Done,
    Certs(Pem),
    Failed(String),
}

/// The service's side.
#[derive(Debug, Clone)]
pub struct Helper {
    socket: PathBuf,
}

impl Helper {
    pub fn new(socket: PathBuf) -> Self {
        Self { socket }
    }

    /// Sends the Wake-on-LAN packet.
    pub fn wake(&self) -> Result<()> {
        done(WAKE, self.send(WAKE)?)
    }

    /// Asks for a suspend and doesn't wait for it. Its result is only logged.
    pub fn suspend(&self) -> Result<()> {
        let stream = self.send(SUSPEND)?;
        std::thread::spawn(move || {
            if let Err(e) = done(SUSPEND, stream) {
                tracing::error!("{e:#}");
            }
        });
        Ok(())
    }

    /// The certificate and key, as they are in the files now.
    pub fn certs(&self) -> Result<Pem> {
        match receive(CERTS, self.send(CERTS)?)? {
            Answer::Certs(pem) => Ok(pem),
            _ => bail!("unexpected answer from the helper to {CERTS}"),
        }
    }

    fn send(&self, operation: &str) -> Result<UnixStream> {
        let mut stream = UnixStream::connect(&self.socket)
            .with_context(|| format!("cannot reach the helper at {}", self.socket.display()))?;
        writeln!(stream, "{operation}").context("cannot ask the helper")?;
        Ok(stream)
    }
}

fn receive(operation: &str, stream: UnixStream) -> Result<Answer> {
    // Up to the end of the answer, not of the connection.
    let mut json = serde_json::Deserializer::from_reader(BufReader::new(stream));
    let answer = Answer::deserialize(&mut json)
        .map_err(|_| anyhow!("no usable answer from the helper to {operation}"))?;
    match answer {
        Answer::Failed(why) => bail!(why),
        answer => Ok(answer),
    }
}

fn done(operation: &str, stream: UnixStream) -> Result<()> {
    match receive(operation, stream)? {
        Answer::Done => Ok(()),
        _ => bail!("unexpected answer from the helper to {operation}"),
    }
}

/// The helper's side: answers the one request on a connection.
pub fn answer(
    input: impl Read,
    mut output: impl Write,
    config: impl FnOnce() -> Result<Config>,
    commands: &Commands,
) -> Result<()> {
    let mut request = String::new();
    BufReader::new(input.take(MAX_REQUEST))
        .read_line(&mut request)
        .context("cannot read the request")?;
    let answer = config()
        .and_then(|config| perform(request.trim_end(), &config, commands))
        .unwrap_or_else(|e| Answer::Failed(format!("{e:#}")));
    output
        .write_all(&serde_json::to_vec(&answer)?)
        .context("cannot answer")
}

fn perform(operation: &str, config: &Config, commands: &Commands) -> Result<Answer> {
    let sleeper = &config.sleeper;
    match operation {
        SUSPEND => commands.run(&[&sleeper.systemctl_command, &sleeper.suspend_verb])?,
        WAKE => commands.run(&[&config.waker.wol_exec, &sleeper.mac_address])?,
        CERTS => {
            let files = Files::configured(config)?.context("TLS is not configured")?;
            return Ok(Answer::Certs(files.read()?));
        }
        _ => bail!("unknown operation"),
    };
    Ok(Answer::Done)
}

#[cfg(test)]
pub mod tests;
