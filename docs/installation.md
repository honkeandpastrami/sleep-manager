# Installation

## Prerequisites

- Debian 12 (bookworm) or 13 (trixie) on both machines: amd64, armhf (Raspberry Pi 2 or newer) or arm64
- Root/sudo access on both machines
- Wake-on-LAN capable NIC on the sleeper machine

## Debian Package Installation

Add the [honkeandpastrami apt repository](https://github.com/honkeandpastrami/debian-repo) and install. `apt upgrade` picks up new releases:

```bash
sudo curl -fsSLo /etc/apt/keyrings/honkeandpastrami.pgp https://honkeandpastrami.github.io/debian-repo/honkeandpastrami.pgp
printf 'Types: deb\nURIs: https://honkeandpastrami.github.io/debian-repo\nSuites: stable\nComponents: main\nSigned-By: /etc/apt/keyrings/honkeandpastrami.pgp\n' \
  | sudo tee /etc/apt/sources.list.d/honkeandpastrami.sources
sudo apt update && sudo apt install sleep-manager
```

Edit the config file (see [configuration](configuration.md) for all options):

```bash
sudo nano /etc/sleep-manager/sleep-manager-config.toml
```

Restart the service to apply it:

```bash
sudo systemctl restart sleep-manager
```

### Upgrading from 2.x

`apt` keeps the config file, and a 2.x machine and a 3.x machine work together, so upgrade them in any order. The service opens port 51339 itself now: the upgrade removes the nginx site that did. If nothing else uses nginx, `sudo apt autoremove` removes it, along with the Python packages.

### Trying a pull request's package

Every CI run keeps the packages it built. Open the pull request's `ci` run on GitHub, download `deb-amd64`, `deb-armhf` or `deb-arm64` from the run's artifacts, unzip it, and install it with `sudo apt install ./sleep-manager_*.deb`.

## Wake-on-LAN setup (sleeper)

1. Enter BIOS/UEFI during boot (often F2, F10, or Del).
2. Enable Wake-on-LAN (may be labeled "Power on by PCI-E").
3. Save and reboot.

Enable WoL on the NIC via NetworkManager:

```bash
nmcli connection modify <connection-name> 802-3-ethernet.wake-on-lan magic
```

Or manually with ethtool:

```bash
sudo ethtool -s <iface> wol g
```

To build the package, see [development](development.md). For operations and troubleshooting, see [operations](operations.md) and [troubleshooting](troubleshooting.md).
