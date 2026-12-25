# The proxies of rCommander's live tests (RC-130-76) and the SSH server behind them, one image, a
# role per container (entrypoint.sh): Dante for SOCKS5, Tinyproxy for HTTP CONNECT, OpenSSH. The
# user and its password, the same for all three, are dummy values for containers whose ports are
# bound to 127.0.0.1 only. The SSH server makes its host key when it starts.
FROM alpine:3.25.0@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc

# Tinyproxy runs under another path: a host with an AppArmor profile for /usr/bin/tinyproxy (Ubuntu)
# applies it in the container too, where it neither reads this configuration nor can be stopped.
RUN apk add --no-cache openssh-server dante-server tinyproxy \
    && adduser -D -s /bin/sh tester \
    && echo 'tester:rc-live-dummy' | chpasswd \
    && rm -f /etc/ssh/ssh_host_* \
    && mv /usr/bin/tinyproxy /usr/local/bin/rc-live-tinyproxy

COPY sockd.conf tinyproxy.conf /etc/rc-live/
COPY entrypoint.sh /entrypoint.sh

EXPOSE 22 1080 8080
ENTRYPOINT ["/bin/sh", "/entrypoint.sh"]
