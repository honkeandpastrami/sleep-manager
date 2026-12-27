# Setup

## Install

On both machines, Debian 12 or 13 (amd64, armhf, arm64), from the [honkeandpastrami apt repository](https://github.com/honkeandpastrami/debian-repo):

```bash
sudo curl -fsSLo /etc/apt/keyrings/honkeandpastrami.pgp https://honkeandpastrami.github.io/debian-repo/honkeandpastrami.pgp
printf 'Types: deb\nURIs: https://honkeandpastrami.github.io/debian-repo\nSuites: stable\nComponents: main\nSigned-By: /etc/apt/keyrings/honkeandpastrami.pgp\n' \
  | sudo tee /etc/apt/sources.list.d/honkeandpastrami.sources
sudo apt update && sudo apt install sleep-manager
```

On the sleeper, enable Wake-on-LAN in the BIOS and on the network card:

```bash
nmcli connection modify <connection> 802-3-ethernet.wake-on-lan magic   # with NetworkManager
sudo ethtool -s <interface> wol g                                       # without, until the next boot
```

## Configure

Edit `/etc/sleep-manager/sleep-manager-config.toml`, then `sudo systemctl restart sleep-manager`. Use the same file on both machines: each one finds its role by its hostname.

| Key | Meaning |
|---|---|
| **`[common]`** | |
| `api_key` | Secret that signs requests between the machines. Create one with `openssl rand -hex 32` |
| `domain` | The machines call each other `name.domain`, or `name.local` (mDNS) if that doesn't resolve |
| `port` | HTTP port, normally `51339` |
| `default_request_timeout` | Seconds the waker waits for the sleeper to answer |
| `heartbeat_interval` | Seconds between the sleeper's heartbeats (default 60) |
| `heartbeat_miss_threshold` | Missed heartbeats before the sleeper counts as off (default 3) |
| `wake_timeout` | Seconds to wait for a heartbeat after a wake (default 120) |
| **`[waker]`** | |
| `name` | The waker's hostname |
| `wol_exec` | Path to `etherwake` |
| **`[sleeper]`** | |
| `name` | The sleeper's hostname |
| `mac_address` | Where to send the Wake-on-LAN packet |
| `systemctl_command` | Path to `systemctl` |
| `suspend_verb`, `status_verb` | `systemctl` commands that suspend and report status |

Requests between the machines are signed but not encrypted, so keep them on a trusted LAN. Both clocks must be right to within a minute, which NTP takes care of.

## Upgrade from 2.x

Upgrade both machines, and restart Homebridge. A 3.x machine doesn't work with a 2.x one. Scripts that call the API from other machines have to [sign their requests](api.md#signatures).

## Troubleshoot

```bash
journalctl -u sleep-manager -f            # logs
curl http://localhost:51339/health        # config and role problems
getent hosts sleeper.local                # does mDNS find the other machine?
sudo ethtool <interface> | grep Wake-on   # on the sleeper, should say "g"
```

- **Always `OFF`, or a wake ends in `FAILED`, with the sleeper running:** its heartbeats don't reach the waker, or the waker refuses them. Check both logs.
- **`config_compatible` is `false`:** the two config files differ.
