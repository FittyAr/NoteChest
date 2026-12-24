#!/bin/sh
# Test sync through the internet, in Docker: two networks, each behind its own router, and a
# relay between them. Everything happens in internal networks of Docker; nothing goes outside.
# It runs with routers that allow a direct connection, with others that do not, and without
# the relay for a device that has a public address.
#
#   scripts/relay-networks.sh test   build them and run the tests
#   scripts/relay-networks.sh down   remove what a run left
set -eu
cd "$(dirname "$0")/.."

IMAGE=notechest-relay-test
RELAY=n0computer/iroh-relay:v1.7.0
NAME=notechest-relay
# 203.0.113.0/24 is for documentation: it plays the part of the internet.
WAN=203.0.113

down() {
    docker rm -f "$NAME" "$NAME-router-a" "$NAME-router-b" "$NAME-host" "$NAME-guest" \
        >/dev/null 2>&1 || true
    docker network rm "$NAME-wan" "$NAME-a" "$NAME-b" >/dev/null 2>&1 || true
    docker volume rm "$NAME" >/dev/null 2>&1 || true
}

# side <host|guest> <a|b|wan> <gateway> <direct?> <relay>
side() {
    docker run -d --name "$NAME-$1" --network "$NAME-$2" --cap-add NET_ADMIN \
        --add-host "relay.test:$WAN.10" -v "$BIN:/test:ro" -v "$NAME:/shared" \
        -e SSL_CERT_FILE=/relay/ca.crt -e NOTECHEST_SHARED=/shared -e NOTECHEST_DIRECT="$4" \
        -e NOTECHEST_RELAY="$5" "$IMAGE" \
        sh -c "ip route replace default via $3 && exec /test --ignored --exact $1 --nocapture" \
        >/dev/null
}

run() { # <easy|hard|open> <direct?>
    down
    docker volume create "$NAME" >/dev/null
    docker network create --internal --subnet "$WAN.0/24" "$NAME-wan" >/dev/null
    docker network create --internal --subnet 10.77.1.0/24 "$NAME-a" >/dev/null
    docker network create --internal --subnet 10.77.2.0/24 "$NAME-b" >/dev/null
    docker create --name "$NAME" --network "$NAME-wan" --ip "$WAN.10" "$RELAY" \
        --config-path /relay/relay.toml >/dev/null
    docker run --rm "$IMAGE" tar -cC / relay | docker cp - "$NAME":/ >/dev/null
    docker start "$NAME" >/dev/null
    for n in 1 2; do
        side=$([ "$n" = 1 ] && echo a || echo b)
        docker create --name "$NAME-router-$side" --cap-add NET_ADMIN \
            --sysctl net.ipv4.ip_forward=1 --network "$NAME-wan" --ip "$WAN.10$n" \
            "$IMAGE" sh /usr/local/bin/router "$1" >/dev/null
        docker network connect --ip "10.77.$n.2" "$NAME-$side" "$NAME-router-$side"
        docker start "$NAME-router-$side" >/dev/null
    done
    if [ "$1" = open ]; then
        side host wan "$WAN.10" "$2" ""
        side guest b 10.77.2.2 "$2" ""
    else
        side host a 10.77.1.2 "$2" https://relay.test
        side guest b 10.77.2.2 "$2" https://relay.test
    fi
    failed=0
    for who in guest host; do
        code=$(timeout 90 docker wait "$NAME-$who" || echo timeout)
        docker logs "$NAME-$who" 2>&1 | grep -E 'public|relayed|panicked|assert|left|right|waited|test result' || true
        [ "$code" = 0 ] || failed=1
    done
    [ "$failed" = 0 ] || { docker logs "$NAME" 2>&1 | tail -20; echo "failed: $1" >&2; exit 1; }
}

case "${1:-}" in
    test)
        docker build -q -t "$IMAGE" tools/relay >/dev/null
        cargo test -p notechest-transport --test internet
        BIN=$(cargo test -p notechest-transport --test internet --no-run --message-format=json \
            2>/dev/null | sed -n 's/.*"executable":"\([^"]*internet-[^"]*\)".*/\1/p' | tail -1)
        [ -z "${KEEP:-}" ] && trap down EXIT
        echo "Routers that allow a direct connection"
        run easy yes
        echo "Routers that do not: all goes through the relay"
        run hard no
        echo "A public address, and no relay"
        run open yes
        ;;
    down) down ;;
    *) sed -n '2,9s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
