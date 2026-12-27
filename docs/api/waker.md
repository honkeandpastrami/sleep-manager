# Waker Endpoints

These endpoints are available on the waker machine. All of them require the `X-API-Key` header.

## GET /waker/config

Returns the `[waker]` section of the configuration, plus `config_checksum`.

```bash
curl -H "X-API-Key: your-api-key" http://waker_url:51339/waker/config
```

```json
{
    "name": "waker_url",
    "wol_exec": "/usr/sbin/etherwake",
    "config_checksum": "..."
}
```

## GET /waker/wake

Sends a Wake-on-LAN packet to the sleeper with `etherwake` and reports the resulting [state](../operations.md#state-machine).

```bash
curl -H "X-API-Key: your-api-key" http://waker_url:51339/waker/wake
```

```json
{
    "op": "wake",
    "state": "WAKING",
    "sleeper": {
        "name": "sleeper_url",
        "mac_address": "AA:BB:CC:DD:EE:FF"
    },
    "subprocess": {
        "args": ["sudo", "/usr/sbin/etherwake", "AA:BB:CC:DD:EE:FF"],
        "returncode": 0,
        "stdout": "",
        "stderr": ""
    }
}
```

If the command fails, the response is a `500` with a [`SystemCommandError`](errors.md).

## GET /waker/suspend

Asks the sleeper to suspend, by calling its [`/sleeper/suspend`](sleeper.md#get-sleepersuspend), and returns its answer.

```bash
curl -H "X-API-Key: your-api-key" http://waker_url:51339/waker/suspend
```

```json
{
    "op": "suspend",
    "sleeper_response": {
        "status_code": 200,
        "json": {"op": "suspend", "subprocess": {"args": ["sudo", "/usr/bin/systemctl", "suspend"]}},
        "text": "...",
        "url": "http://sleeper_url.localdomain:51339/sleeper/suspend"
    }
}
```

When the sleeper can't be reached or answers with an error, the status code is still `200`, and the response has these fields instead of `sleeper_response`:

```json
{
    "op": "suspend",
    "sleeper_status": "down",
    "error": "Sleeper machine is not reachable",
    "details": "Request to sleeper timed out"
}
```

`sleeper_status` is `down` when the sleeper can't be reached, and `error` when it answers with an error code or something unexpected happens.

## GET /waker/status

Returns the waker's view of the sleeper, which is driven by heartbeats. It does not contact the sleeper.

```bash
curl -H "X-API-Key: your-api-key" http://waker_url:51339/waker/status
```

```json
{
    "op": "status",
    "state": "ON",
    "homekit": "on",
    "config_compatible": true
}
```

- `state`: `OFF`, `WAKING`, `ON` or `FAILED` (see [state machine](../operations.md#state-machine)).
- `homekit`: `on` for `ON` and `WAKING`, `off` for `OFF`, `failed` for `FAILED`.
- `config_compatible`: whether the last heartbeat's config checksum matched the waker's, or `null` before the first heartbeat.

## POST /waker/heartbeat

Called by the sleeper every `heartbeat_interval` seconds. The body carries the sleeper's config checksum.

```bash
curl -H "X-API-Key: your-api-key" -H "Content-Type: application/json" \
     -d '{"checksum": "..."}' http://waker_url:51339/waker/heartbeat
```

```json
{
    "op": "heartbeat",
    "state": "ON",
    "config_compatible": true
}
```

When the checksums differ, `config_compatible` is `false` and the response also has `waker_checksum`.
