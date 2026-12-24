#!/bin/sh
# Test sync over WebDAV against real servers, in Docker: Apache, nginx and Nextcloud.
# They only listen on this computer, and their data goes away with them.
#
#   scripts/webdav-servers.sh test   start them and run the tests
#   scripts/webdav-servers.sh up     only start them
#   scripts/webdav-servers.sh down   remove them
set -eu
cd "$(dirname "$0")/.."

NAME=notechest-webdav
CLOUD=notechest-nextcloud
# Only for these throwaway servers.
WHO=tester
PASS=tester-password

up() {
    if ! docker container inspect "$NAME" >/dev/null 2>&1; then
        docker build -q -t "$NAME" tools/webdav >/dev/null
        docker run -d --rm --name "$NAME" -p 127.0.0.1:8081:8081 -p 127.0.0.1:8082:8082 \
            -p 127.0.0.1:8443:8443 "$NAME" >/dev/null
    fi
    if ! docker container inspect "$CLOUD" >/dev/null 2>&1; then
        docker run -d --rm --name "$CLOUD" -p 127.0.0.1:8083:80 -e SQLITE_DATABASE=nextcloud \
            -e NEXTCLOUD_ADMIN_USER="$WHO" -e NEXTCLOUD_ADMIN_PASSWORD="$PASS" \
            nextcloud:stable-apache >/dev/null
    fi
    i=0
    until curl -fs http://127.0.0.1:8083/status.php 2>/dev/null | grep -q '"installed":true' \
        && curl -s -o /dev/null http://127.0.0.1:8081/; do
        i=$((i + 1))
        [ "$i" -lt 120 ] || { echo "the servers did not start" >&2; exit 1; }
        sleep 1
    done
}

case "${1:-}" in
    up) up ;;
    test)
        up
        export NOTECHEST_WEBDAV="$WHO:$PASS"
        cargo test -p notechest-transport --test webdav -- --include-ignored \
            --skip own_certificate
        # Once more, as if its authority had been added to this computer.
        cert=$(mktemp)
        trap 'rm -f "$cert"' EXIT
        docker cp "$NAME":/etc/ssl/ca.crt - | tar -xO >"$cert"
        SSL_CERT_FILE="$cert" cargo test -p notechest-transport --test webdav -- \
            --include-ignored own_certificate
        ;;
    down) docker rm -f "$NAME" "$CLOUD" >/dev/null 2>&1 || true ;;
    *) sed -n '2,8s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
