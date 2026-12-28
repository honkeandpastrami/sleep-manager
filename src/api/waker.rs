//! `/waker/*`: wakes the sleeper, forwards suspends, and tracks its state.

use std::time::Duration;

use serde_json::{Value, json};

use super::{App, Error, Request};
use crate::peer::Failure;
use crate::state::State;

/// How much of an unexpected checksum goes to the log.
const LOGGED_CHECKSUM: usize = 64;

pub fn wake(app: &App, _: &Request) -> Result<Value, Error> {
    let sleeper = &app.config.sleeper;
    tracing::info!("waking {}", sleeper.name);
    app.run(&["sudo", &app.config.waker.wol_exec, &sleeper.mac_address])?;
    let state = app.sleeper().wake_requested((app.system.now)());
    Ok(json!({"op": "wake", "state": state.as_str()}))
}

/// Off from here on, even if the sleeper can't be reached.
pub fn suspend(app: &App, _: &Request) -> Result<Value, Error> {
    app.sleeper().suspend_requested((app.system.now)());

    let timeout = Duration::from_secs_f64(app.config.common.default_request_timeout);
    let sleeper = app.peer(&app.config.sleeper.name, timeout);
    let down = |details| unreachable("down", "Sleeper machine is not reachable", details);
    let answer = match sleeper.get("/sleeper/suspend") {
        Ok(answer) => answer,
        Err(failure) => {
            tracing::warn!("cannot reach the sleeper: {failure:?}");
            return Ok(down(match failure {
                Failure::TimedOut => "Request to sleeper timed out",
                Failure::Unreachable => "Connection refused - sleeper may be down or sleeping",
                Failure::Garbled => "Network error",
            }));
        }
    };
    if answer.status >= 400 {
        let error = format!("Sleeper responded with error code {}", answer.status);
        tracing::warn!("{error}");
        return Ok(unreachable("error", &error, &answer.text));
    }
    let Ok(body) = serde_json::from_str::<Value>(&answer.text) else {
        tracing::warn!("the sleeper's answer is not JSON");
        return Ok(down("Network error"));
    };
    Ok(json!({
        "op": "suspend",
        "sleeper_response": {"url": answer.url, "json": body},
    }))
}

fn unreachable(status: &str, error: &str, details: &str) -> Value {
    json!({
        "op": "suspend",
        "sleeper_status": status,
        "error": error,
        "details": details,
    })
}

pub fn status(app: &App, _: &Request) -> Result<Value, Error> {
    let sleeper = app.sleeper();
    let state = sleeper.state();
    Ok(json!({
        "op": "status",
        "state": state.as_str(),
        "homekit": match state {
            State::On | State::Waking => "on",
            State::Off => "off",
            State::Failed => "failed",
        },
        "config_compatible": sleeper.config_compatible,
    }))
}

/// Counts whatever the body says: the body only carries the config checksum.
pub fn heartbeat(app: &App, request: &Request) -> Result<Value, Error> {
    let body: Value = serde_json::from_slice(request.body).unwrap_or_default();
    let theirs = &body["checksum"];
    let compatible = *theirs == app.checksum;

    let mut sleeper = app.sleeper();
    let state = sleeper.heartbeat((app.system.now)());
    sleeper.config_compatible = Some(compatible);
    let mut reply = json!({
        "op": "heartbeat",
        "state": state.as_str(),
        "config_compatible": compatible,
    });
    if !compatible {
        // JSON text has no raw line breaks, so it can't forge log lines.
        let theirs: String = theirs.to_string().chars().take(LOGGED_CHECKSUM).collect();
        tracing::error!(
            "the sleeper's config differs: checksum {theirs}, ours {}",
            app.checksum
        );
        reply["waker_checksum"] = json!(app.checksum);
    }
    Ok(reply)
}
