//! `/sleeper/*`: suspends this machine and says how it's doing.

use serde_json::{Value, json};

use super::{App, Error, Request};

pub fn config(app: &App, _: &Request) -> Result<Value, Error> {
    let mut common = app.config.common.0.clone();
    if let Some(key) = common.get_mut("api_key") {
        *key = json!("***hidden***");
    }
    Ok(json!({
        "COMMON": common,
        "WAKER": app.config.waker.0,
        "SLEEPER": app.config.sleeper.0,
        "config_checksum": app.checksum,
    }))
}

/// Answers before the machine suspends: sleep-manager-delay.service holds the
/// suspend back for a few seconds.
pub fn suspend(app: &App, _: &Request) -> Result<Value, Error> {
    let systemctl = app.config.sleeper.text("systemctl_command")?;
    let verb = app.config.sleeper.text("suspend_verb")?;
    tracing::info!("suspending");
    let args = ["sudo", &systemctl, &verb];
    app.system.commands.start(&args).map_err(|e| {
        tracing::error!("cannot run sudo: {e}");
        Error::Command {
            message: "Failed to suspend system",
            command: format!("{systemctl} {verb}"),
            code: -1,
        }
    })?;
    Ok(json!({"op": "suspend", "subprocess": {"args": args}}))
}

/// An error for any state but `running`, because systemctl fails then.
pub fn status(app: &App, _: &Request) -> Result<Value, Error> {
    let systemctl = app.config.sleeper.text("systemctl_command")?;
    let verb = app.config.sleeper.text("status_verb")?;
    let failed = |message, code| Error::Command {
        message,
        command: format!("{systemctl} {verb}"),
        code,
    };
    let args = [systemctl.as_str(), &verb];
    let output = app.system.commands.run(&args).map_err(|e| {
        tracing::error!("cannot run systemctl: {e}");
        failed("Failed to get system status", -1)
    })?;
    if output.code != 0 {
        return Err(failed("Status command failed", output.code));
    }
    Ok(json!({
        "op": "status",
        "status": output.stdout,
        "subprocess": {
            "args": args,
            "returncode": output.code,
            "stdout": output.stdout,
            "stderr": output.stderr,
        },
    }))
}
