#!/usr/bin/env bash
# two-machines.sh: a waker and a sleeper, as two containers that run systemd
# and Avahi.
#
#   packaging/tests/two-machines.sh DEB bookworm|trixie
#
# Checks that the machines find each other over mDNS, since their configured
# domain resolves nowhere, that they sign their requests, that they use TLS and
# pick up renewed certificates, and that the sleeper may do what needs root.
# For an amd64 package. Needs docker.

set -euo pipefail

deb=$(realpath "$1")
release=$2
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
            docker exec "$machine" journalctl --no-pager -u 'sleep-manager*' -u avahi-daemon 2>&1 | tail -n 40 || true
        done
    fi
    docker rm -f "$waker" "$sleeper" "$id-setup" > /dev/null 2>&1 || true
    docker network rm "$id" > /dev/null 2>&1 || true
    docker rmi -f "$image" > /dev/null 2>&1 || true
    rm -rf "$work"
    exit "$status"
}
trap cleanup EXIT

cp "$deb" "$work/sleep-manager.deb"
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

# TLS: an authority, and certificates that only root can read.
sed '/^\[common\]/a tls_cert = "/etc/sleep-manager-tls/cert.pem"\ntls_key = "/etc/sleep-manager-tls/key.pem"' "$work/config.toml" > "$work/config-tls.toml"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 2 \
    -subj "/CN=Test CA" -keyout "$work/ca.key" -out "$work/ca.crt" 2> /dev/null
certificate() {
    mkdir -p "$work/$2"
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 2 \
        -CA "$work/ca.crt" -CAkey "$work/ca.key" -subj "/CN=$1" \
        -addext "subjectAltName=DNS:$1.nowhere.invalid" -addext "basicConstraints=critical,CA:FALSE" \
        -keyout "$work/$2/key.pem" -out "$work/$2/cert.pem" 2> /dev/null
}
certificate waker waker
certificate sleeper sleeper
certificate sleeper renewed

docker run --name "$id-setup" --network host -e DEBIAN_FRONTEND=noninteractive \
    -v "$work:/work:ro" "docker.io/library/debian:$release" bash -euc '
    apt-get update -q
    apt-get install -yq --no-install-recommends /work/sleep-manager.deb curl dbus iproute2 systemd-sysv
    cp /work/config.toml /etc/sleep-manager/sleep-manager-config.toml
    systemctl mask suspend.target
    cp /work/ca.crt /usr/local/share/ca-certificates/
    update-ca-certificates
    # The image keeps packages from restarting services.
    rm -f /usr/sbin/policy-rc.d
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
# Waits until the waker's log has the text.
expect_log() {
    for _ in $(seq 40); do
        if docker exec "$waker" sh -c "journalctl -u sleep-manager -o cat | grep -qF '$1'"; then
            echo "ok: waker log has $1"
            return
        fi
        sleep 1
    done
    echo "waker log: expected $1" >&2
    exit 1
}
on='"homekit":"on","op":"status","state":"ON"'

expect "$waker" /health '"role":"waker"'
expect "$sleeper" /health '"role":"sleeper"'
docker exec "$sleeper" systemctl is-enabled sleep-manager sleep-manager-delay sleep-manager-helper.socket
[ "$(docker exec "$sleeper" stat -c "%a %U %G" /etc/sleep-manager/sleep-manager-config.toml)" = "640 root sleep-manager" ]

echo "--- installs and upgrades while systemd runs"
docker exec -e DEBIAN_FRONTEND=noninteractive "$sleeper" bash -euc '
    config=/etc/sleep-manager/sleep-manager-config.toml
    cp $config /tmp/config.toml
    uid=$(id -u sleep-manager)
    dpkg -i /work/sleep-manager.deb
    test "$(id -u sleep-manager)" = "$uid"
    dpkg -P sleep-manager
    userdel sleep-manager
    dpkg -i /work/sleep-manager.deb
    test "$(stat -c "%a %U %G" $config)" = "640 root sleep-manager"
    test "$(stat -c "%a %U" /run/sleep-manager-helper.sock)" = "600 sleep-manager"
    cat /tmp/config.toml > $config
    systemctl restart sleep-manager'
expect "$sleeper" /health '"role":"sleeper"'

expect "$waker" /waker/status "$on"
expect "$waker" /waker/suspend '"url":"http://sleeper.local:51339/sleeper/suspend"'
# From the log, because heartbeats soon turn the state back to ON.
expect_log "ON -> OFF (suspend requested)"
expect "$waker" /waker/wake '"op":"wake"'
expect "$waker" /waker/status "$on"

echo "--- the API key alone doesn't work from another machine"
answer=$(docker exec "$sleeper" curl -sS -m 20 -H "X-API-Key: test-key" "http://waker.local:51339/waker/status")
[[ $answer == *"must be signed"* ]] || { echo "expected a refusal, got $answer" >&2; exit 1; }

echo "--- both use TLS"
# Gives a machine the certificate in that directory.
use_certificate() {
    docker exec "$1" sh -euc "install -d /etc/sleep-manager-tls && install -m 600 /work/$2/*.pem /etc/sleep-manager-tls/"
}
for machine in sleeper waker; do
    use_certificate "$id-$machine" "$machine"
    docker exec "$id-$machine" sh -euc '
        cp /work/config-tls.toml /etc/sleep-manager/sleep-manager-config.toml
        systemctl restart sleep-manager
        systemctl is-active sleep-manager'
done
expect "$waker" /waker/status "$on"
expect "$waker" /waker/suspend '"url":"https://sleeper.nowhere.invalid:51339/sleeper/suspend"'
expect "$waker" /waker/wake '"op":"wake"'
address=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$waker")
answer=$(docker exec "$sleeper" curl -sS -m 20 -H "X-API-Key: test-key" \
    --resolve "waker.nowhere.invalid:51339:$address" https://waker.nowhere.invalid:51339/waker/status)
[[ $answer == *'"op":"status"'* ]] || { echo "expected the status, got $answer" >&2; exit 1; }
if docker exec "$sleeper" curl -sS -m 20 "http://waker.local:51339/health"; then
    echo "plain HTTP from another machine was accepted" >&2
    exit 1
fi

echo "--- a renewed certificate"
use_certificate "$sleeper" renewed
# The pipe is in the container's shell, which has no pipefail: x509 stops reading
# after the certificate, and that may kill s_client.
served=$(docker exec "$sleeper" sh -c \
    'openssl s_client -connect localhost:51339 < /dev/null 2> /dev/null | openssl x509 -noout -serial')
[ "$served" = "$(openssl x509 -noout -serial -in "$work/renewed/cert.pem")" ] ||
    { echo "not the renewed certificate: $served" >&2; exit 1; }
expect "$waker" /waker/suspend '"json":{"op":"suspend"}'

echo "--- the sleeper has the privileges to suspend"
# Powering off needs them too, and only stops the container.
docker exec "$sleeper" sed -i 's/^suspend_verb = .*/suspend_verb = "poweroff"/' /etc/sleep-manager/sleep-manager-config.toml
expect "$waker" /waker/suspend '"json":{"op":"suspend"}'
timeout 60 docker wait "$sleeper" > /dev/null || { echo "the sleeper is still on" >&2; exit 1; }

echo "two-machines: ok"
