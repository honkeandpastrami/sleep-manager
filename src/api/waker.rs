//! `/waker/*`: wakes the sleeper, forwards suspends, and tracks its state.

use std::time::Duration;

use serde_json::{Value, json};

use super::{App, Error, Request};
use crate::peer::Failure;
use crate::state::State;

pub fn wake(app: &App, _: &Request) -> Result<Value, Error> {
    tracing::info!("waking {}", app.config.sleeper.name);
    app.system.helper.wake().map_err(Error::failed)?;
    let state = app.sleeper().wake_requested((app.system.now)());
    Ok(json!({"op": "wake", "state": state.as_str()}))
}

/// Off from here on, even if the sleeper can't be reached. One that refuses is
/// still on.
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
        app.sleeper().suspend_refused((app.system.now)());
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
    let state = app.sleeper().state();
    Ok(json!({
        "op": "status",
        "state": state.as_str(),
        "homekit": match state {
            State::On | State::Waking => "on",
            State::Off => "off",
            State::Failed => "failed",
        },
    }))
}

/// Any body counts as a heartbeat. `interval` is the seconds to the next one.
pub fn heartbeat(app: &App, request: &Request) -> Result<Value, Error> {
    let body: Value = serde_json::from_slice(request.body).unwrap_or_default();
    let interval = body["interval"].as_f64().filter(|i| *i > 0.0);
    let state = app.sleeper().heartbeat((app.system.now)(), interval);
    Ok(json!({"op": "heartbeat", "state": state.as_str()}))
}
