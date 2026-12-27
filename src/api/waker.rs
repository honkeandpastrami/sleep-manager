//! `/waker/*`: wakes the sleeper, forwards suspends, and tracks its state.

use std::time::Duration;

use serde_json::{Value, json};

use super::{App, Error, Request};
use crate::config::MissingKey;
use crate::peer::{Failure, Peer};
use crate::state::State;

/// The shortest timeout for requests to the sleeper: a little over the 3 s
/// that TCP waits before it sends a lost packet again.
const MIN_TIMEOUT: f64 = 3.05;

/// How much of an unexpected checksum goes to the log.
const LOGGED_CHECKSUM: usize = 64;

pub fn config(app: &App, _: &Request) -> Result<Value, Error> {
    let mut config = app.config.waker.0.clone();
    config.insert("config_checksum".into(), json!(app.checksum));
    Ok(Value::Object(config))
}

pub fn wake(app: &App, _: &Request) -> Result<Value, Error> {
    let name = app.config.sleeper.get("name").ok_or(MissingKey("name"))?;
    let mac = app.config.sleeper.text("mac_address")?;
    let wol_exec = app.config.waker.text("wol_exec")?;
    let failed = |message, code| Error::Command {
        message,
        command: format!("{wol_exec} {mac}"),
        code,
    };

    tracing::info!("waking {name}");
    let args = ["sudo", &wol_exec, &mac];
    let output = app.system.commands.run(&args).map_err(|e| {
        tracing::error!("cannot run sudo: {e}");
        failed("Failed to wake sleeper", -1)
    })?;
    if output.code != 0 {
        return Err(failed("Wake command failed", output.code));
    }
    let state = app.sleeper().wake_requested((app.system.now)());
    Ok(json!({
        "op": "wake",
        "state": state.as_str(),
        "sleeper": {"name": name, "mac_address": mac},
        "subprocess": {
            "args": args,
            "returncode": output.code,
            "stdout": output.stdout,
            "stderr": output.stderr,
        },
    }))
}

/// Off from here on, even if the sleeper can't be reached.
pub fn suspend(app: &App, _: &Request) -> Result<Value, Error> {
    app.sleeper().suspend_requested((app.system.now)());

    let Some(sleeper) = sleeper(app) else {
        tracing::error!("cannot reach the sleeper: incomplete config");
        return Ok(unreachable(
            "error",
            "Unexpected error occurred",
            "Unexpected error",
        ));
    };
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
    if answer.status == 408 {
        return Ok(down("Request to sleeper timed out"));
    }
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
        "sleeper_response": {
            "status_code": answer.status,
            "json": body,
            "text": answer.text,
            "url": answer.url,
        },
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

/// `None` when the config lacks something needed to reach it.
fn sleeper(app: &App) -> Option<Peer> {
    let timeout = app.config.common.get("default_request_timeout")?.as_f64()?;
    let timeout = Duration::try_from_secs_f64(timeout.max(MIN_TIMEOUT)).ok()?;
    app.peer(&app.config.sleeper, timeout).ok()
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
    let mut sleeper = app.sleeper();
    let state = sleeper.heartbeat((app.system.now)());

    let body = json_body(request);
    if !matches!(body, Value::Object(_)) && !is_empty(&body) {
        return Err(Error::Unexpected("heartbeat body is not an object"));
    }
    let theirs = &body["checksum"];
    let compatible = *theirs == app.checksum;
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

/// The body if it is declared as JSON and is, or null.
fn json_body(request: &Request) -> Value {
    let content_type = request.content_type.unwrap_or_default();
    let mime = content_type.split(';').next().unwrap_or_default();
    let mime = mime.trim().to_lowercase();
    let declared =
        mime == "application/json" || (mime.starts_with("application/") && mime.ends_with("+json"));
    let parsed = declared.then(|| serde_json::from_slice(request.body).ok());
    parsed.flatten().unwrap_or_default()
}

/// Values that count as no body at all.
fn is_empty(body: &Value) -> bool {
    match body {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
    }
}
