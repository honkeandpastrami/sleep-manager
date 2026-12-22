# Sleeper Endpoints

These endpoints are available on the sleeper machine. All of them require the `X-API-Key` header.

## GET /sleeper/config

Returns the app's configuration, with `common.api_key` hidden, plus `config_checksum`.

```bash
curl -H "X-API-Key: your-api-key" http://sleeper_url:51339/sleeper/config
```

## GET /sleeper/status

Runs `systemctl is-system-running` and returns its output.

```bash
curl -H "X-API-Key: your-api-key" http://sleeper_url:51339/sleeper/status
```

```json
{
    "op": "status",
    "status": "running\n",
    "subprocess": {
        "args": ["/usr/bin/systemctl", "is-system-running"],
        "returncode": 0,
        "stdout": "running\n",
        "stderr": ""
    }
}
```

If the command exits with a non-zero code, which `systemctl` does for any state other than `running`, the response is a `500` with a [`SystemCommandError`](errors.md).

## GET /sleeper/suspend

Starts `sudo systemctl suspend` and returns without waiting for it. The systemd delay service holds the suspend for a few seconds so the response can be sent.

```bash
curl -H "X-API-Key: your-api-key" http://sleeper_url:51339/sleeper/suspend
```

```json
{
    "op": "suspend",
    "subprocess": {
        "args": ["sudo", "/usr/bin/systemctl", "suspend"]
    }
}
```

If the command can't be started, the response is a `500` with a [`SystemCommandError`](errors.md).
