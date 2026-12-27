# Sleep Manager

Sleep Manager controls sleep/wake cycles between two machines on the same LAN. A **waker** sends Wake-on-LAN packets, and a **sleeper** suspends itself on demand. Both run the same service, a single binary. The active role is inferred from the hostname matching `waker.name` or `sleeper.name` in config.

## Requirements

- Two Debian machines (12 or 13, on amd64, armhf or arm64) on the same LAN
- Wake-on-LAN capable NIC on the sleeper

## Install (Debian)

Add the [honkeandpastrami apt repository](https://github.com/honkeandpastrami/debian-repo) and install. `apt upgrade` picks up new releases:

```bash
sudo curl -fsSLo /etc/apt/keyrings/honkeandpastrami.pgp https://honkeandpastrami.github.io/debian-repo/honkeandpastrami.pgp
printf 'Types: deb\nURIs: https://honkeandpastrami.github.io/debian-repo\nSuites: stable\nComponents: main\nSigned-By: /etc/apt/keyrings/honkeandpastrami.pgp\n' \
  | sudo tee /etc/apt/sources.list.d/honkeandpastrami.sources
sudo apt update && sudo apt install sleep-manager
```

## Documentation

Full installation, configuration, operations, troubleshooting, and API docs: [`docs/`](docs/README.md)

## HomeKit Integration

See [`homebridge-sleep-manager/`](homebridge-sleep-manager/README.md) for the custom Homebridge plugin (Homebridge ≥ 2.0).

## License

BSD 2-clause — see LICENSE.
