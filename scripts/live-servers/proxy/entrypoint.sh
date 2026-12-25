#!/bin/sh
# One role per container, in the foreground with its log on stdout or stderr: `ssh`, `socks` or
# `http`; `socks-login` and `http-login` want the user and password of the Dockerfile.
set -eu
socks() {
    sed -i "s/^socksmethod: .*/socksmethod: $1/" /etc/rc-live/sockd.conf
    exec /usr/sbin/sockd -f /etc/rc-live/sockd.conf
}
case "${1:?a role}" in
    ssh)
        ssh-keygen -q -t ed25519 -N '' -f /etc/ssh/ssh_host_ed25519_key
        exec /usr/sbin/sshd -D -e -h /etc/ssh/ssh_host_ed25519_key \
            -o PasswordAuthentication=yes -o UseDNS=no -o PerSourcePenalties=no
        ;;
    socks) socks none ;;
    socks-login) socks username ;;
    http) exec /usr/local/bin/rc-live-tinyproxy -d -c /etc/rc-live/tinyproxy.conf ;;
    http-login)
        echo 'BasicAuth tester rc-live-dummy' >> /etc/rc-live/tinyproxy.conf
        exec /usr/local/bin/rc-live-tinyproxy -d -c /etc/rc-live/tinyproxy.conf
        ;;
    *)
        echo "entrypoint.sh: no role '$1'" >&2
        exit 2
        ;;
esac
