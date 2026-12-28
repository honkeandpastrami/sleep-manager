# API

On the machine itself, send the API key:

```bash
curl -H "X-API-Key: your-api-key" http://localhost:51339/waker/status
```

From other machines, send the key over HTTPS if [TLS](setup.md#tls) is on, or [sign the request](#signatures). `/` and `/health` need neither. Each machine only has its own role's endpoints.

| Endpoint | What it does |
|---|---|
| `GET /` | Plain-text welcome |
| `GET /health` | Always 200. `status` is `healthy` or `unhealthy`, and `config.errors` says why |
| `GET /waker/wake` | Sends the Wake-on-LAN packet |
| `GET /waker/suspend` | Asks the sleeper to suspend |
| `GET /waker/status` | The sleeper's state, without contacting it |
| `GET /waker/config` | The `[waker]` settings and `config_checksum` |
| `POST /waker/heartbeat` | The sleeper reports it's awake: `{"checksum": "..."}` |
| `GET /sleeper/suspend` | Suspends the sleeper a few seconds after answering |
| `GET /sleeper/status` | `systemctl is-system-running`. A 500 for anything but `running` |
| `GET /sleeper/config` | All settings, with the API key hidden, and `config_checksum` |

## Status

```json
{"op": "status", "state": "ON", "homekit": "on", "config_compatible": true}
```

| `state` | `homekit` | Meaning |
|---|---|---|
| `OFF` | `off` | Suspended, or heartbeats stopped |
| `WAKING` | `on` | Packet sent, no heartbeat yet |
| `ON` | `on` | Heartbeats arrive |
| `FAILED` | `failed` | No heartbeat within `wake_timeout`. Waking again retries |

`config_compatible` says whether both machines have the same settings. It's `null` until the first heartbeat.

After a suspend, heartbeats are ignored for two `heartbeat_interval`s, so a late one doesn't turn the state back to `ON`.

## Suspend

`/waker/suspend` answers 200 even when the sleeper can't be reached. Check for `sleeper_status`, which is `down` (no answer) or `error` (a bad one):

```json
{"op": "suspend", "sleeper_status": "down", "error": "Sleeper machine is not reachable", "details": "Request to sleeper timed out"}
```

On success it has `sleeper_response` instead.

## Signatures

The waker, the sleeper and the Homebridge plugin send this header, so the key never crosses the network:

```text
X-Signature: v1:TIMESTAMP:ID:SIGNATURE
```

- `TIMESTAMP`: seconds since the epoch. The clocks may differ by 60 seconds.
- `ID`: up to 64 random characters, new for each request. Each signature works once.
- `SIGNATURE`: the hex HMAC-SHA256, with `api_key` as the key, of `v1`, `TIMESTAMP`, `ID`, the method and the path, each followed by a line feed, and then the body.

Answers aren't signed, and only [TLS](setup.md#tls) encrypts anything.

## Errors

```json
{"error": {"type": "SystemCommandError", "message": "Wake command failed", "details": {}}}
```

| `type` | HTTP status | Meaning |
|---|---|---|
| `SleepManagerError` | 401 | Missing or wrong API key or signature. The log has the cause |
| `NotFound` | 404 | No such endpoint on this machine |
| `ConfigurationError` | 500 | A setting is missing |
| `SystemCommandError` | 500 | `etherwake` or `systemctl` failed |
| `UnexpectedError` | 500 | Anything else, a wrong HTTP method included. The log has the cause |
