# Setup

## Install

On both machines, Debian 12 or 13 (amd64, armhf, arm64), from the [honkeandpastrami apt repository](https://github.com/honkeandpastrami/debian-repo):

```bash
sudo curl -fsSLo /etc/apt/keyrings/honkeandpastrami.pgp https://honkeandpastrami.github.io/debian-repo/honkeandpastrami.pgp
printf 'Types: deb\nURIs: https://honkeandpastrami.github.io/debian-repo\nSuites: stable\nComponents: main\nSigned-By: /etc/apt/keyrings/honkeandpastrami.pgp\n' \
  | sudo tee /etc/apt/sources.list.d/honkeandpastrami.sources
sudo apt update && sudo apt install sleep-manager
```

Both machines, and the one that runs Homebridge, need NTP: requests are refused when the clocks are more than 60 seconds apart.

On the sleeper, enable Wake-on-LAN in the BIOS and on the network card:

```bash
nmcli connection modify <connection> 802-3-ethernet.wake-on-lan magic   # with NetworkManager
sudo ethtool -s <interface> wol g                                       # without, until the next boot
```

## Configure

Edit `/etc/sleep-manager/sleep-manager-config.toml`, then `sudo systemctl restart sleep-manager`. Use the same file on both machines: each one finds its role by its hostname.

Settings with a default can be left out.

| Key | Meaning |
|---|---|
| **`[common]`** | |
| `api_key` | Secret that signs requests between the machines. Create one with `openssl rand -hex 32` |
| `domain` | The machines call each other `name.domain`, or `name.local` (mDNS) if that doesn't resolve |
| `port` | HTTP port (default 51339) |
| `default_request_timeout` | Seconds the waker waits for the sleeper to answer (default 4) |
| `heartbeat_interval` | Seconds between the sleeper's heartbeats (default 5). The waker learns it from them |
| `heartbeat_miss_threshold` | Missed heartbeats before the sleeper counts as off (default 3) |
| `wake_timeout` | Seconds to wait for a heartbeat after a wake (default 30). A later one still turns the state to `ON` |
| **`[waker]`** | |
| `name` | The waker's hostname |
| `wol_exec` | Path to `etherwake` (default `/usr/sbin/etherwake`) |
| **`[sleeper]`** | |
| `name` | The sleeper's hostname |
| `mac_address` | Where to send the Wake-on-LAN packet |
| `systemctl_command` | Path to `systemctl` (default `/usr/bin/systemctl`) |
| `suspend_verb`, `status_verb` | `systemctl` commands that suspend and report status (default `suspend`, `is-system-running`) |

Without [TLS](#tls), requests are signed but not encrypted, so keep the machines on a trusted LAN.

### Privileges

The service runs as the `sleep-manager` user. For what needs root (suspending, sending the Wake-on-LAN packet and reading the TLS files), it connects to `sleep-manager-helper.socket`, and systemd starts a root process that does that one thing and exits. Commands and paths come from the config file.

### TLS

Optional, and off by default. It encrypts requests and proves which machine answers. `api_key` is still what authorizes the caller. To turn it on, add to `[common]` on both machines, then restart both:

```toml
tls_cert = "/etc/letsencrypt/live/example.com/fullchain.pem"
tls_key = "/etc/letsencrypt/live/example.com/privkey.pem"
```

- Turn it on at both machines or at neither. They don't need the same certificate: each can have its own, or they can share one, such as a wildcard.
- Each certificate must cover its machine's `name.domain` and come from an authority the other machine trusts, such as Let's Encrypt.
- The paths may differ between the machines.
- If the service can't read the files, it logs an error and exits.
- mDNS still works between the machines: `name.local` only gives the IP address, and the certificate is checked against `name.domain`. In `curl` and Homebridge, use `https://name.domain`, because no certificate covers `name.local`.
- Renewed certificates are used right away.
- Other machines must use `https://`. Plain HTTP still works through `localhost`.

## Troubleshoot

```bash
journalctl -u sleep-manager -f            # logs
systemctl status sleep-manager-helper.socket  # should say "listening"
curl http://localhost:51339/health        # the role, and a missing command
getent hosts sleeper.local                # does mDNS find the other machine?
sudo ethtool <interface> | grep Wake-on   # on the sleeper, should say "g"
```

- **The service doesn't start:** the log names the wrong or missing setting.
- **The log says "cannot reach the helper":** `sudo systemctl enable --now sleep-manager-helper.socket`.
- **Always `OFF`, or a wake ends in `FAILED`, with the sleeper running:** its heartbeats don't reach the waker, or the waker refuses them. Check both logs.
- **`curl` gets a 401 "Requests from other machines must be signed":** `X-API-Key` works only over HTTPS or through `localhost`. Use [TLS](#tls), run `curl` on the machine itself (`ssh waker curl ... http://localhost:51339/...`), or [sign the request](api.md#signatures). Its own LAN address doesn't count as `localhost`.
- **401 "Invalid signature":** the `api_key`s differ, or the clocks are more than 60 seconds apart. The log of the machine that refused says which. Check the clock with `timedatectl`.
- **`curl` gets "Empty reply from server":** TLS is on. Use `https://name.domain:51339`.
- **The log says "TLS to the other machine failed":** its certificate expired, doesn't cover its `name.domain`, or comes from an authority this machine doesn't trust. The message says which.
