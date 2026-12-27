//! The sleeper's heartbeats: a POST to the waker every `heartbeat_interval`.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};

use crate::api::App;
use crate::peer::Peer;

const TIMEOUT: Duration = Duration::from_secs(10);

/// Sends heartbeats for as long as the process runs, the first one after a
/// full interval. A config without what they need stops only the heartbeats.
pub fn start(app: &Arc<App>) {
    let (interval, waker) = match settings(app) {
        Ok(settings) => settings,
        Err(e) => {
            tracing::error!("no heartbeats: {e:#}");
            return;
        }
    };
    tracing::info!("sending a heartbeat to {} every {interval:?}", waker.name);
    let checksum = app.checksum().to_owned();
    thread::spawn(move || {
        loop {
            thread::sleep(interval);
            send(&waker, &checksum);
        }
    });
}

fn settings(app: &App) -> Result<(Duration, Peer)> {
    let interval = app.config.common.number_or("heartbeat_interval", 60.0)?;
    let interval = Duration::try_from_secs_f64(interval).context("invalid heartbeat_interval")?;
    let waker = app
        .peer(&app.config.waker, TIMEOUT)
        .map_err(|missing| anyhow!("missing {}", missing.0))?;
    Ok((interval, waker))
}

fn send(waker: &Peer, checksum: &str) {
    let body = json!({"checksum": checksum}).to_string();
    let answer = match waker.post("/waker/heartbeat", &body) {
        Ok(answer) => answer,
        Err(failure) => {
            tracing::debug!("heartbeat not sent: {failure:?}");
            return;
        }
    };
    if answer.status == 401 {
        tracing::error!("the waker refused the heartbeat: its log says why");
        return;
    }
    let reply: Value = serde_json::from_str(&answer.text).unwrap_or_default();
    if reply["config_compatible"] == false {
        let theirs = &reply["waker_checksum"];
        tracing::error!("the waker's config differs: checksum {theirs}, ours \"{checksum}\"");
    }
}
