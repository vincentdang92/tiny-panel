#!/bin/sh
# Installer test with real systemd (run inside a systemd container, as PID 1 = systemd).
set -u
export TINY_BASE_URL=file:///dist
command -v curl >/dev/null || { apt-get update -qq >/dev/null && apt-get install -y -qq curl ca-certificates >/dev/null; }
echo "== first install"; sh /dist/install.sh; echo "exit=$?"
echo "== systemd status"; systemctl is-active tiny-agent; systemctl show tiny-agent -p MemoryMax -p OOMScoreAdjust -p NoNewPrivileges
echo "== health"; curl -fsS http://127.0.0.1:7878/api/health; echo
echo "== RSS (release)"; grep VmRSS "/proc/$(systemctl show -p MainPID --value tiny-agent)/status"
echo "== login with initial password"
PW=$(sed -n 's/^password: //p' /var/lib/tinypanel/initial-admin-password)
curl -fsS -c /tmp/c -H 'Content-Type: application/json' -d "{\"username\":\"admin\",\"password\":\"$PW\"}" http://127.0.0.1:7878/api/auth/login; echo
curl -fsS -b /tmp/c http://127.0.0.1:7878/api/metrics/history >/dev/null && echo "authenticated API ok"
echo "== RSS after login"; grep VmRSS "/proc/$(systemctl show -p MainPID --value tiny-agent)/status"
echo "== re-run installer (upgrade path)"; sh /dist/install.sh | tail -n 14
echo "== reset-password"; tiny reset-password | head -n 2
echo "== uninstall"; sh /dist/install.sh --uninstall; systemctl is-active tiny-agent; ls /usr/local/bin/tiny 2>&1
