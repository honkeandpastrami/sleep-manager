#!/bin/sh
# deb-smoke.sh: install a built package on a Debian release and check it works.
#
#   packaging/tests/deb-smoke.sh DEB bookworm|trixie [VERSION]
#
# Installs the package with apt over a stand-in for 4.1, checks its files and
# what its scripts do, runs the service as its own user and its helper as root
# until /health answers, then purges it.
# An armhf or arm64 package needs qemu-user registered with binfmt_misc.
# Uses port 51339 on the host.
# Uses docker unless CONTAINER is set (e.g. CONTAINER=podman).

set -eu

deb=$(realpath "$1")
release=$2
version=${3:-}
run=${CONTAINER:-docker}
case $deb in
    *_amd64.deb) platform=linux/amd64 ;;
    *_armhf.deb) platform=linux/arm/v7 ;;
    *_arm64.deb) platform=linux/arm64 ;;
    *) echo "not an amd64, armhf or arm64 package: $deb" >&2; exit 2 ;;
esac

# shellcheck disable=SC2016 # the script runs in the container
$run run --rm --network host --platform "$platform" -e VERSION="$version" \
    -e DEBIAN_FRONTEND=noninteractive \
    -v "$deb:/tmp/$(basename "$deb"):ro" "docker.io/library/debian:$release" bash -euc '
    # Stand-ins for Homebridge, whose own package installs under /opt.
    mkdir -p /opt/homebridge/bin
    printf "#!/bin/sh\necho \"\$*\" > /tmp/npm-call\n" > /opt/homebridge/bin/npm
    printf "#!/bin/sh\n" | tee /opt/homebridge/bin/homebridge > /opt/homebridge/bin/node
    chmod +x /opt/homebridge/bin/*

    # Up to 4.1, the package had a sudoers file.
    mkdir -p /tmp/old/DEBIAN /tmp/old/etc/sudoers.d
    printf "Package: sleep-manager\nVersion: 4.1\nArchitecture: %s\nMaintainer: test\nDescription: test\n" \
        "$(dpkg --print-architecture)" > /tmp/old/DEBIAN/control
    echo /etc/sudoers.d/sleep-manager | tee /tmp/old/DEBIAN/conffiles > /tmp/old/etc/sudoers.d/sleep-manager
    dpkg-deb -b /tmp/old /old.deb
    dpkg -i /old.deb
    test -e /etc/sudoers.d/sleep-manager

    apt-get update -q
    apt-get install -yq --no-install-recommends /tmp/*.deb
    name=sleep-manager
    config=/etc/$name/$name-config.toml
    # The package does this itself where systemd runs.
    systemd-tmpfiles --create $name.conf
    test "$(stat -c "%a %U %G" $config)" = "640 root $name"
    test -z "$(ls /etc/sudoers.d/$name* 2> /dev/null)"
    test -e /etc/systemd/system/sockets.target.wants/$name-helper.socket
    grep -q "^hosts:.*mdns" /etc/nsswitch.conf
    plugin=/usr/lib/$name/homebridge-$name
    grep -q "^install --prefix /var/lib/homebridge $plugin$" /tmp/npm-call
    if [ -n "$VERSION" ]; then
        test "$(dpkg-query -W -f "\${Version}" $name)" = "$VERSION"
        test "$($name --version)" = "$name $VERSION"
        # npm needs three numbers, so X.Y is X.Y.0 there.
        numbers=${VERSION%%[^0-9.]*}
        case $numbers in *.*.*) ;; *) numbers=$numbers.0 ;; esac
        grep -q "\"version\": \"$numbers\"" $plugin/package.json
    fi

    # No curl in the image: ask with /dev/tcp.
    health() {
        exec 3<> /dev/tcp/127.0.0.1/51339 || return 1
        printf "GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n" >&3
        cat <&3
        exec 3<&-
    }
    sed -i "s/\"waker_url\"/\"$(hostname)\"/" $config
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 2 \
        -subj /CN=localhost -keyout /tmp/key.pem -out /tmp/cert.pem 2> /dev/null
    sed -i "/^\[common\]/a tls_cert = \"/tmp/cert.pem\"\ntls_key = \"/tmp/key.pem\"" $config
    chmod 600 /tmp/key.pem
    # systemd does this on a real machine.
    systemd-socket-activate --accept --inetd -l /run/$name-helper.sock $name helper &
    helper=$!
    for _ in $(seq 60); do
        test -S /run/$name-helper.sock && break
        sleep 1
    done
    chown $name /run/$name-helper.sock
    # It must not start without its key.
    mv /tmp/key.pem /tmp/moved.pem
    if timeout 60 runuser -u $name -- $name > /tmp/refused.log 2>&1; then exit 1; fi
    grep "cannot read /tmp/key.pem" /tmp/refused.log
    # Only root can read the key.
    mv /tmp/moved.pem /tmp/key.pem
    runuser -u $name -- $name &
    for _ in $(seq 60); do
        if health 2> /dev/null | grep -q "\"role\":\"waker\",\"status\":\"healthy\""; then
            ok=1
            break
        fi
        sleep 1
    done
    test "${ok:-}" = 1
    printf "GET /health HTTP/1.0\r\n\r\n" |
        openssl s_client -quiet -verify_return_error -CAfile /tmp/cert.pem \
            -connect localhost:51339 2> /dev/null | grep -q "\"status\":\"healthy\""
    kill $! $helper

    apt-get purge -yq $name
    test ! -e /usr/bin/$name
    test ! -e $config
'
echo "deb-smoke: ok"
