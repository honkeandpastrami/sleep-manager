//! `/sleeper/*`: suspends this machine and says how it's doing.

use serde_json::{Value, json};

use super::{App, Error, Request};

/// Answers before the machine suspends: sleep-manager-delay.service holds the
/// suspend back for a few seconds.
pub fn suspend(app: &App, _: &Request) -> Result<Value, Error> {
    let sleeper = &app.config.sleeper;
    tracing::info!("suspending");
    let args = ["sudo", &sleeper.systemctl_command, &sleeper.suspend_verb];
    app.system.commands.start(&args).map_err(|e| {
        tracing::error!("{e:#}");
        Error::CommandFailed
    })?;
    Ok(json!({"op": "suspend"}))
}

/// An error for any state but `running`, because systemctl fails then.
pub fn status(app: &App, _: &Request) -> Result<Value, Error> {
    let sleeper = &app.config.sleeper;
    let output = app.run(&[&sleeper.systemctl_command, &sleeper.status_verb])?;
    Ok(json!({"op": "status", "status": output.trim()}))
}
