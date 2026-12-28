//! The sleeper's heartbeats: a POST to the waker every `heartbeat_interval`.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::json;

use crate::api::App;
use crate::peer::Peer;

const TIMEOUT: Duration = Duration::from_secs(10);

/// Sends heartbeats for as long as the process runs, the first one after a
/// full interval.
pub fn start(app: &Arc<App>) {
    let interval = Duration::from_secs_f64(app.config.common.heartbeat_interval);
    let waker = app.peer(&app.config.waker.name, TIMEOUT);
    tracing::info!("sending a heartbeat to {} every {interval:?}", waker.name);
    thread::spawn(move || {
        loop {
            thread::sleep(interval);
            send(&waker, interval);
        }
    });
}

fn send(waker: &Peer, interval: Duration) {
    let body = json!({"interval": interval.as_secs_f64()}).to_string();
    match waker.post("/waker/heartbeat", &body) {
        Ok(answer) if answer.status == 401 => {
            tracing::error!("the waker refused the heartbeat: its log says why");
        }
        Ok(_) => {}
        Err(failure) => tracing::debug!("heartbeat not sent: {failure:?}"),
    }
}
