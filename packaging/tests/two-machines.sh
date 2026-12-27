#!/usr/bin/env bash
# two-machines.sh: a waker and a sleeper, as two containers that run systemd
# and Avahi, upgraded from the last Python version.
#
#   packaging/tests/two-machines.sh DEB bookworm|trixie
#
# Checks that the machines find each other over mDNS, since their configured
# domain resolves nowhere, that they sign their requests, that the upgrade takes port 51339 over from nginx and keeps the config, and that
# going back to the Python version works. For an amd64 package. Needs docker.

set -euo pipefail

deb=$(realpath "$1")
release=$2
old=2.5.7
work=$(mktemp -d)
id=sleep-manager-test-$$
image=$id
waker=$id-waker
sleeper=$id-sleeper

# shellcheck disable=SC2329 # called by the trap
cleanup() {
    status=$?
    if [ "$status" != 0 ]; then
        for machine in "$waker" "$sleeper"; do
            echo "--- $machine"
            docker exec "$machine" journalctl --no-pager -u sleep-manager -u nginx -u avahi-daemon 2>&1 | tail -n 40 || true
        done
    fi
    docker rm -f "$waker" "$sleeper" "$id-setup" > /dev/null 2>&1 || true
    docker network rm "$id" > /dev/null 2>&1 || true
    docker rmi -f "$image" > /dev/null 2>&1 || true
    rm -rf "$work"
    exit "$status"
}
trap cleanup EXIT

curl -fsSL -o "$work/old.deb" \
    "https://github.com/honkeandpastrami/sleep-manager/releases/download/v$old/sleep-manager_${old}_all.deb"
cp "$deb" "$work/new.deb"
# `suspend_verb` is harmless: a privileged container could suspend its host.
cat > "$work/config.toml" << 'TOML'
[common]
domain = "nowhere.invalid"
port = 51339
default_request_timeout = 4
api_key = "test-key"
heartbeat_interval = 1
[waker]
name = "waker"
wol_exec = "/usr/sbin/etherwake"
[sleeper]
name = "sleeper"
mac_address = "aa:bb:cc:dd:ee:ff"
systemctl_command = "/usr/bin/systemctl"
suspend_verb = "is-system-running"
status_verb = "is-system-running"
TOML

# Both packages' dependencies, but only the old package.
docker run --name "$id-setup" --network host -e DEBIAN_FRONTEND=noninteractive \
    -v "$work:/work:ro" "docker.io/library/debian:$release" bash -euc '
    apt-get update -q
    apt-get install -yq --no-install-recommends /work/new.deb curl dbus iproute2 systemd-sysv
    apt-get purge -yq sleep-manager
    apt-get install -yq --no-install-recommends /work/old.deb
    cp /work/config.toml /etc/sleep-manager/sleep-manager-config.toml
    systemctl mask suspend.target
    # The image keeps packages from restarting services.
    rm -f /usr/sbin/policy-rc.d
    # nginx does not start with IPv6 addresses on a host without IPv6.
    if [ ! -e /proc/net/if_inet6 ]; then
        rm -f /etc/nginx/sites-enabled/default
        sed -i "/\[::\]/d" /etc/nginx/sites-available/sleep-manager
    fi
' > "$work/setup.log" 2>&1 || { tail -n 40 "$work/setup.log"; exit 1; }
docker commit "$id-setup" "$image" > /dev/null

docker network create "$id" > /dev/null
for machine in waker sleeper; do
    docker run -d --privileged --cgroupns private --tmpfs /run --tmpfs /tmp \
        --name "$id-$machine" --hostname "$machine" --network "$id" \
        -v "$work:/work:ro" "$image" /sbin/init > /dev/null
done

# Asks a machine's own service.
ask() { docker exec "$1" curl -sS -m 20 -H "X-API-Key: test-key" "http://localhost:51339$2"; }
# Waits until the answer contains the text.
expect() {
    for _ in $(seq 40); do
        answer=$(ask "$1" "$2" 2>&1) || true
        if [[ $answer == *"$3"* ]]; then
            echo "ok: ${1#"$id-"} $2 has $3"
            return
        fi
        sleep 1
    done
    echo "${1#"$id-"} $2: expected $3, got $answer" >&2
    exit 1
}
install() { docker exec -e DEBIAN_FRONTEND=noninteractive "$1" dpkg -i "/work/$2.deb"; }
on='"config_compatible":true,"homekit":"on","op":"status","state":"ON"'

expect "$waker" /health '"role":"waker"'
expect "$sleeper" /health '"role":"sleeper"'

echo "--- both are upgraded"
install "$sleeper" new
install "$waker" new
docker exec "$sleeper" sh -euc '
    grep -q "^ExecStart=/usr/bin/sleep-manager$" /usr/lib/systemd/system/sleep-manager.service
    test ! -e /etc/nginx/sites-enabled/sleep-manager
    test ! -e /etc/nginx/sites-available/sleep-manager
    test ! -e /etc/sleep-manager/sleep-manager-config.toml.dpkg-dist
    cmp /work/config.toml /etc/sleep-manager/sleep-manager-config.toml
    nginx -t -q
    systemctl is-active nginx sleep-manager
    systemctl is-enabled sleep-manager sleep-manager-delay'
expect "$waker" /waker/status "$on"
expect "$waker" /waker/suspend '"url":"http://sleeper.local:51339/sleeper/suspend"'
expect "$waker" /waker/status '"state":"OFF"'
expect "$waker" /waker/wake '"returncode":0'
expect "$waker" /waker/status "$on"

echo "--- the API key alone doesn't work from another machine"
answer=$(docker exec "$sleeper" curl -sS -m 20 -H "X-API-Key: test-key" "http://waker.local:51339/waker/status")
[[ $answer == *"must be signed"* ]] || { echo "expected a refusal, got $answer" >&2; exit 1; }

echo "--- both go back to Python"
for machine in "$sleeper" "$waker"; do
    install "$machine" old
    docker exec "$machine" sh -euc '
        [ -e /proc/net/if_inet6 ] || sed -i "/\[::\]/d" /etc/nginx/sites-available/sleep-manager
        systemctl reload-or-restart nginx
        cmp /work/config.toml /etc/sleep-manager/sleep-manager-config.toml'
done
# Not whether they find each other: the Python version does not try .local.
expect "$waker" /health '"role":"waker"'
expect "$sleeper" /health '"role":"sleeper"'
echo "two-machines: ok"
