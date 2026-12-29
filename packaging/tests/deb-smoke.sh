#!/bin/sh
# deb-smoke.sh: install a built package on a Debian release and check it works.
#
#   packaging/tests/deb-smoke.sh DEB bookworm|trixie [VERSION]
#
# Installs the package with apt, checks its files and what its postinst does,
# runs the service as its own user until /health answers, then purges it.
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

    apt-get update -q
    apt-get install -yq --no-install-recommends /tmp/*.deb
    name=sleep-manager
    config=/etc/$name/$name-config.toml
    test "$(stat -c "%a %U %G" $config)" = "640 root $name"
    test "$(stat -c %a /etc/sudoers.d/$name)" = 440
    visudo -c > /dev/null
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
    # It must not start with a key that it cannot read.
    chown root:root /tmp/key.pem
    chmod 600 /tmp/key.pem
    if timeout 60 runuser -u $name -- $name > /tmp/refused.log 2>&1; then exit 1; fi
    grep "cannot read /tmp/key.pem" /tmp/refused.log
    chown $name /tmp/key.pem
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
    kill $!

    apt-get purge -yq $name
    test ! -e /usr/bin/$name
    test ! -e $config
'
echo "deb-smoke: ok"
