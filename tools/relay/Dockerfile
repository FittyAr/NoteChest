# Routers of two separate networks and a relay's certificate, to test direct connections.
# See scripts/relay-networks.sh.
FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends iproute2 nftables openssl tcpdump \
    && rm -rf /var/lib/apt/lists/*
RUN mkdir /relay \
    && openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -subj "/CN=Test authority" \
        -keyout /etc/ssl/ca.key -out /relay/ca.crt 2>/dev/null \
    && openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -subj /CN=relay.test \
        -CA /relay/ca.crt -CAkey /etc/ssl/ca.key \
        -addext subjectAltName=DNS:relay.test -addext basicConstraints=critical,CA:FALSE \
        -keyout /relay/default.key -out /relay/default.crt 2>/dev/null
COPY relay.toml /relay/relay.toml
COPY router.sh /usr/local/bin/router
