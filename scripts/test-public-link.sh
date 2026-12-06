#!/bin/sh
# Installs from the REAL public link (no TINY_BASE_URL override).
set -u
command -v curl >/dev/null || { apt-get update -qq >/dev/null && apt-get install -y -qq curl ca-certificates >/dev/null; }
uname -m
INSTALL_URL="${TINY_INSTALL_URL:-https://github.com/${TINY_REPO:-vincentdang92/tiny-panel}/releases/latest/download/install.sh}"
curl -fsSL "${INSTALL_URL}" | sh
echo "exit=$?"
tiny version
if [ -d /run/systemd/system ]; then
  systemctl is-active tiny-agent
  grep VmRSS "/proc/$(systemctl show -p MainPID --value tiny-agent)/status"
else
  TINY_DATA_DIR=/tmp/tp tiny serve >/tmp/s.log 2>&1 &
  sleep 3
  curl -fsS http://127.0.0.1:7878/api/health; echo
fi
