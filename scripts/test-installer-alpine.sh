#!/bin/sh
# Installer test without systemd (Alpine/busybox, POSIX sh). Expects /dist from build-musl.sh.
set -u
export TINY_BASE_URL=file:///dist
echo "== install (no systemd)"
sh /dist/install.sh; echo "exit=$?"
echo "== tiny version"; tiny version
echo "== run serve manually"
TINY_DATA_DIR=/var/lib/tinypanel tiny serve >/tmp/serve.log 2>&1 &
sleep 2
curl -fsS http://127.0.0.1:7878/api/health; echo
ls -l /var/lib/tinypanel
echo "== tiny status (docker socket)"; tiny status | head -n 12
echo "== tampered checksum must abort"
mkdir -p /bad && cp /dist/*.tar.gz /dist/SHA256SUMS /bad/ && echo "garbage" >> /bad/tiny-x86_64-unknown-linux-musl.tar.gz
TINY_BASE_URL=file:///bad sh /dist/install.sh; echo "exit=$?"
echo "== bad flag"; sh /dist/install.sh --nope; echo "exit=$?"
echo "== uninstall (keep data)"; sh /dist/install.sh --uninstall; ls /usr/local/bin/tiny 2>&1; ls /var/lib/tinypanel
echo "== uninstall --purge"; sh /dist/install.sh --uninstall --purge; ls /var/lib/tinypanel 2>&1
