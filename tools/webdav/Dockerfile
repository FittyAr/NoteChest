# Apache and nginx with WebDAV, to test sync against them. See scripts/webdav-servers.sh.
FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends apache2 apache2-utils nginx-light \
        libnginx-mod-http-dav-ext openssl \
    && rm -rf /var/lib/apt/lists/*
RUN a2enmod -q dav dav_fs ssl auth_basic \
    && a2dissite -q 000-default \
    && openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -subj "/CN=Test authority" \
        -keyout /etc/ssl/ca.key -out /etc/ssl/ca.crt 2>/dev/null \
    && openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -subj /CN=localhost \
        -CA /etc/ssl/ca.crt -CAkey /etc/ssl/ca.key \
        -addext subjectAltName=DNS:localhost -addext basicConstraints=critical,CA:FALSE \
        -keyout /etc/ssl/dav.key -out /etc/ssl/dav.crt 2>/dev/null \
    && htpasswd -cbB /etc/dav-users tester tester-password \
    && mkdir -p /srv/apache /srv/nginx /var/lock/apache2 \
    && chown www-data /srv/apache /srv/nginx /var/lock/apache2
COPY apache.conf /etc/apache2/sites-enabled/dav.conf
COPY nginx.conf /etc/nginx/sites-enabled/default
CMD ["sh", "-c", "nginx && exec apachectl -D FOREGROUND"]
