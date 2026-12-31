# homebridge-sleep-manager

Shows the sleeper as a switch in Apple Home. Needs Homebridge 2.0 or newer.

## Install

The sleep-manager package installs the plugin when Homebridge's own Debian package (`/opt/homebridge`) is there. Restart Homebridge afterwards. For other setups:

```bash
npm install -g /usr/lib/sleep-manager/homebridge-sleep-manager
```

## Configure

Add to `accessories` in Homebridge's `config.json`:

```json
{
  "accessory": "SleepManagerSwitch",
  "name": "My PC",
  "waker_url": "http://waker:51339",
  "api_key": "your-api-key"
}
```

`api_key` is `common.api_key` from the sleep-manager config. The plugin signs requests with it, so this machine needs NTP.

With [TLS](../docs/setup.md#tls), `waker_url` is `https://name.domain:51339`, or still `http://localhost:51339` on the waker itself.

Optional:

- `poll_interval`: seconds between status checks (default 30).
- `waker_name`: used in the serial number. Set it when `waker_url` is `localhost`.

The switch is on while the sleeper wakes or runs. A failed wake turns it off with a fault, and turning it on again retries. The Homebridge log has every change of [state](../docs/api.md#status), and why a wake or suspend failed.
