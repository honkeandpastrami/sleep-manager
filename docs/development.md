# Development

The service is one Rust binary. The Homebridge plugin, in `homebridge-sleep-manager/`, is JavaScript and ships in the same package.

## Commands

`just --list` shows them all, and CI runs the same recipes.

```bash
just check                      # format, lints, licenses, shell scripts, tests
just deb amd64                  # build a package: amd64, armhf or arm64
just deb-smoke armhf bookworm   # build one, install it and run it in a Debian container
just two-machines trixie        # upgrade a waker and a sleeper from 2.5.7 in containers
```

`just check` needs `cargo-deny` and `shellcheck`. The packages need `cargo-zigbuild`, `zig` and `cargo-deb`. The last two recipes also need docker, and qemu for armhf and arm64.

## Layout

| Path | What it is |
|---|---|
| `src/config.rs`, `src/host.rs` | The config file, its checksum, and the role this machine has |
| `src/pyjson.rs` | JSON written as Python writes it, which the checksum depends on |
| `src/state.rs` | The waker's state machine. Time is passed in |
| `src/peer.rs` | Requests to the other machine, with the `.local` fallback |
| `src/heartbeat.rs` | The sleeper's heartbeats |
| `src/commands.rs` | Runs `etherwake` and `systemctl` |
| `src/api.rs`, `src/api/` | The endpoints |
| `src/serve.rs` | Opens the port and runs the rest |
| `packaging/` | The systemd units, maintainer scripts, builds and package tests |
| `tests/fixtures/` | Requests and answers recorded from the last Python version, 2.5.7 |

The binary links against Debian 12's glibc. It isn't static: a static binary can't use `libnss-mdns`, so it wouldn't find `.local` names.
