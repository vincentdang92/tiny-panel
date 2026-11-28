#!/bin/sh
# TinyPanel installer.
#
#   curl -fsSL https://github.com/vincentdang92/tiny-panel/releases/latest/download/install.sh | sudo sh
#
# Options (after `sh -s --`):
#   --version vX.Y.Z   install a specific release (default: latest)
#   --with-docker      install Docker Engine (get.docker.com) if missing
#   --uninstall        remove service + binary (keeps data)
#   --purge            with --uninstall: also delete /var/lib/tinypanel
#
# Env overrides: TINY_REPO, TINY_VERSION, TINY_BASE_URL (mirror / testing).
set -eu

REPO="${TINY_REPO:-vincentdang92/tiny-panel}"
VERSION="${TINY_VERSION:-latest}"
BASE_URL="${TINY_BASE_URL:-}"
BIN_DIR="/usr/local/bin"
DATA_DIR="/var/lib/tinypanel"
SERVICE="tiny-agent"
UNIT_FILE="/etc/systemd/system/${SERVICE}.service"
BIND="127.0.0.1:7878"
PW_FILE="${DATA_DIR}/initial-admin-password"

ACTION="install"
PURGE=0
WITH_DOCKER=0

if [ -t 1 ]; then
    C_INFO='\033[1;36m'; C_WARN='\033[1;33m'; C_ERR='\033[1;31m'; C_OK='\033[1;32m'; C_END='\033[0m'
else
    C_INFO=''; C_WARN=''; C_ERR=''; C_OK=''; C_END=''
fi
info() { printf '%b==>%b %s\n' "$C_INFO" "$C_END" "$*"; }
ok()   { printf '%b✔%b  %s\n' "$C_OK" "$C_END" "$*"; }
warn() { printf '%b[!]%b %s\n' "$C_WARN" "$C_END" "$*" >&2; }
die()  { printf '%b[x]%b %s\n' "$C_ERR" "$C_END" "$*" >&2; exit 1; }

usage() {
    sed -n '2,13p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//' || true
}

while [ $# -gt 0 ]; do
    case "$1" in
        --version)     [ $# -ge 2 ] || die "--version cần giá trị, vd: --version v0.1.0"; VERSION="$2"; shift 2 ;;
        --with-docker) WITH_DOCKER=1; shift ;;
        --uninstall)   ACTION="uninstall"; shift ;;
        --purge)       PURGE=1; shift ;;
        -h|--help)     usage; exit 0 ;;
        *)             die "Tham số không hợp lệ: $1 (xem --help)" ;;
    esac
done

has() { command -v "$1" >/dev/null 2>&1; }

has_systemd() { has systemctl && [ -d /run/systemd/system ]; }

fetch() { # fetch <url> <dest>
    if has curl; then
        curl -fsSL --retry 3 --connect-timeout 15 -o "$2" "$1"
    elif has wget; then
        wget -q -T 15 -O "$2" "$1"
    else
        die "Cần curl hoặc wget"
    fi
}

probe() { # probe <url>: exit 0 if reachable
    if has curl; then curl -fsS -o /dev/null --max-time 2 "$1" 2>/dev/null
    else wget -q -T 2 -O /dev/null "$1" 2>/dev/null; fi
}

sha256_of() {
    if has sha256sum; then sha256sum "$1" | cut -d' ' -f1
    elif has shasum; then shasum -a 256 "$1" | cut -d' ' -f1
    else die "Cần sha256sum để kiểm tra file tải về"; fi
}

preflight() {
    [ "$(uname -s)" = "Linux" ] || die "TinyPanel chỉ chạy trên Linux"
    [ "$(id -u)" -eq 0 ] || die "Cần quyền root. Chạy lại: curl -fsSL <link> | sudo sh"
    case "$(uname -m)" in
        x86_64|amd64)  TARGET="x86_64-unknown-linux-musl" ;;
        aarch64|arm64) TARGET="aarch64-unknown-linux-musl" ;;
        *) die "Chưa hỗ trợ kiến trúc $(uname -m) (hỗ trợ: x86_64, aarch64)" ;;
    esac
    ASSET="tiny-${TARGET}.tar.gz"
    if [ -z "$BASE_URL" ]; then
        if [ "$VERSION" = "latest" ]; then
            BASE_URL="https://github.com/${REPO}/releases/latest/download"
        else
            BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
        fi
    fi
}

detect_env() {
    PANELS=""
    [ -d /www/server/panel ] && PANELS="${PANELS} aaPanel"
    [ -d /data/coolify ] && PANELS="${PANELS} Coolify"
    [ -d /etc/dokploy ] && PANELS="${PANELS} Dokploy"
    [ -d /captain ] && PANELS="${PANELS} CapRover"
    if has docker || [ -S /var/run/docker.sock ]; then
        if has docker; then
            docker_ver="$(docker --version 2>/dev/null | sed 's/^Docker version //')"
        else
            docker_ver="socket /var/run/docker.sock"
        fi
        ok "Docker: ${docker_ver}"
    else
        if [ "$WITH_DOCKER" -eq 1 ]; then
            info "Đang cài Docker Engine (get.docker.com)..."
            tmp_docker="$(mktemp)"
            fetch https://get.docker.com "$tmp_docker"
            sh "$tmp_docker"
            rm -f "$tmp_docker"
            ok "Đã cài Docker"
        else
            warn "Chưa có Docker. TinyPanel vẫn giám sát VPS, nhưng phần container sẽ trống."
            warn "Cài Docker kèm TinyPanel: curl -fsSL <link> | sudo sh -s -- --with-docker"
        fi
    fi
    if [ -n "$PANELS" ]; then
        ok "Phát hiện panel có sẵn:${PANELS} → chạy chế độ Sidecar (chỉ giám sát, không đụng cấu hình)"
    fi
}

install_binary() {
    TMP="$(mktemp -d)"
    trap 'rm -rf "$TMP"' EXIT INT TERM
    info "Tải ${ASSET} (${VERSION})..."
    fetch "${BASE_URL}/${ASSET}" "${TMP}/${ASSET}" || die "Không tải được ${BASE_URL}/${ASSET}"
    fetch "${BASE_URL}/SHA256SUMS" "${TMP}/SHA256SUMS" || die "Không tải được SHA256SUMS"

    expected="$(awk -v f="$ASSET" '$2 == f || $2 == "*"f { print $1 }' "${TMP}/SHA256SUMS")"
    [ -n "$expected" ] || die "SHA256SUMS không có ${ASSET}"
    actual="$(sha256_of "${TMP}/${ASSET}")"
    [ "$expected" = "$actual" ] || die "Sai checksum! mong đợi ${expected}, nhận ${actual}. Đã huỷ cài đặt."
    ok "Checksum SHA-256 hợp lệ"

    tar -xzf "${TMP}/${ASSET}" -C "$TMP"
    [ -f "${TMP}/tiny" ] || die "Gói tải về không có binary 'tiny'"
    mkdir -p "$BIN_DIR"
    # Copy then rename: atomic even while the old binary is running.
    cp "${TMP}/tiny" "${BIN_DIR}/tiny.new"
    chmod 0755 "${BIN_DIR}/tiny.new"
    mv -f "${BIN_DIR}/tiny.new" "${BIN_DIR}/tiny"
    ok "Đã cài $("${BIN_DIR}/tiny" version) vào ${BIN_DIR}/tiny"
}

write_unit() {
    cat > "$UNIT_FILE" <<EOF
[Unit]
Description=TinyPanel agent
Documentation=https://github.com/${REPO}
After=network-online.target docker.service
Wants=network-online.target

[Service]
Type=simple
Environment=TINY_DATA_DIR=${DATA_DIR}
Environment=RUST_LOG=info
ExecStart=${BIN_DIR}/tiny serve --bind ${BIND}
Restart=always
RestartSec=3
MemoryMax=64M
OOMScoreAdjust=-500
NoNewPrivileges=yes
ProtectSystem=full
ProtectHome=read-only
PrivateTmp=yes
ReadWritePaths=${DATA_DIR}

[Install]
WantedBy=multi-user.target
EOF
}

start_service() {
    mkdir -p "$DATA_DIR"
    chmod 0700 "$DATA_DIR"
    if ! has_systemd; then
        warn "Không thấy systemd. Chạy thủ công: TINY_DATA_DIR=${DATA_DIR} ${BIN_DIR}/tiny serve"
        return 1
    fi
    write_unit
    systemctl daemon-reload
    systemctl enable "$SERVICE" >/dev/null 2>&1
    systemctl restart "$SERVICE"
    i=0
    while [ "$i" -lt 20 ]; do
        if probe "http://${BIND}/api/health"; then
            ok "Service ${SERVICE} đang chạy (${BIND})"
            return 0
        fi
        sleep 1
        i=$((i + 1))
    done
    warn "Service chưa phản hồi. Xem log: journalctl -u ${SERVICE} -n 50"
    return 1
}

print_summary() {
    running="$1"
    echo
    printf '%bTinyPanel đã sẵn sàng!%b\n' "$C_OK" "$C_END"
    echo
    if [ -f "$PW_FILE" ]; then
        echo "  Tài khoản admin (lần đầu):"
        sed 's/^/    /' "$PW_FILE"
        echo "    (lưu tại ${PW_FILE}; tự xoá sau khi bạn đổi mật khẩu)"
        echo
    elif [ "$running" -eq 1 ]; then
        echo "  Đã nâng cấp — tài khoản và dữ liệu được giữ nguyên."
        echo "  Quên mật khẩu: sudo tiny reset-password"
        echo
    fi
    echo "  Dùng ngay:"
    echo "    sudo tiny status                 # tình trạng VPS + container"
    echo "    sudo tiny logs <container> -f    # xem log realtime"
    echo
    echo "  Panel web đang phát triển (bản alpha có API + CLI)."
    echo "  Truy cập API từ máy bạn qua SSH tunnel:"
    echo "    ssh -L 7878:${BIND} root@<IP-VPS>   →  http://localhost:7878/api/health"
    echo
    echo "  Gỡ cài đặt:"
    echo "    curl -fsSL https://github.com/${REPO}/releases/latest/download/install.sh | sudo sh -s -- --uninstall"
    echo
    echo "  Ủng hộ dự án: https://github.com/${REPO}#ủng-hộ"
}

uninstall() {
    [ "$(id -u)" -eq 0 ] || die "Cần quyền root"
    if has_systemd && [ -f "$UNIT_FILE" ]; then
        systemctl disable --now "$SERVICE" >/dev/null 2>&1 || true
        rm -f "$UNIT_FILE"
        systemctl daemon-reload
        ok "Đã gỡ service ${SERVICE}"
    fi
    rm -f "${BIN_DIR}/tiny"
    ok "Đã xoá ${BIN_DIR}/tiny"
    if [ "$PURGE" -eq 1 ]; then
        rm -rf "$DATA_DIR"
        ok "Đã xoá dữ liệu ${DATA_DIR}"
    elif [ -d "$DATA_DIR" ]; then
        info "Giữ lại dữ liệu ở ${DATA_DIR} (xoá hẳn: thêm --purge)"
    fi
}

main() {
    if [ "$ACTION" = "uninstall" ]; then
        uninstall
        return
    fi
    preflight
    info "Cài TinyPanel cho ${TARGET}"
    detect_env
    install_binary
    if start_service; then
        # First run writes the initial password right after startup.
        i=0
        while [ ! -f "$PW_FILE" ] && [ "$i" -lt 3 ] && [ ! -s "${DATA_DIR}/tinypanel.db" ]; do
            sleep 1
            i=$((i + 1))
        done
        print_summary 1
    else
        print_summary 0
    fi
}

main
