#!/bin/sh
# TinyPanel installer.
#
#   curl -fsSL https://github.com/vincentdang92/tiny-panel/releases/latest/download/install.sh | sudo sh
#
# Options (after `sh -s --`):
#   --version vX.Y.Z   install a specific release (default: latest)
#   --standalone       force Standalone mode (swap, Docker, UFW, Caddy)
#   --sidecar          force Sidecar mode (observe only, keep existing proxy)
#   --with-docker      install Docker Engine in Sidecar mode if missing
#   --uninstall        remove service + binary (keeps data)
#   --purge            with --uninstall: also delete /var/lib/tinypanel
#
# Env overrides: TINY_REPO, TINY_VERSION, TINY_BASE_URL, TINY_MIRROR_URL, TINY_INSTALL_URL.
set -eu

REPO="${TINY_REPO:-vincentdang92/tiny-panel}"
VERSION="${TINY_VERSION:-latest}"
BASE_URL="${TINY_BASE_URL:-}"
MIRROR_URL="${TINY_MIRROR_URL:-}"
INSTALL_URL="${TINY_INSTALL_URL:-https://github.com/${REPO}/releases/latest/download/install.sh}"
BIN_DIR="/usr/local/bin"
DATA_DIR="/var/lib/tinypanel"
SERVICE="tiny-agent"
UNIT_FILE="/etc/systemd/system/${SERVICE}.service"
BIND="127.0.0.1:7878"
PW_FILE="${DATA_DIR}/initial-admin-password"

ACTION="install"
PURGE=0
WITH_DOCKER=0
MODE=""
EXPLICIT_MODE=0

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
    sed -n '2,15p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//' || true
}

while [ $# -gt 0 ]; do
    case "$1" in
        --version)     [ $# -ge 2 ] || die "--version cần giá trị, vd: --version v0.1.0"; VERSION="$2"; shift 2 ;;
        --standalone)  MODE="standalone"; EXPLICIT_MODE=1; shift ;;
        --sidecar)     MODE="sidecar"; EXPLICIT_MODE=1; shift ;;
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

port_busy() {
    has ss && ss -tln 2>/dev/null | grep -qE '(:80|:443)\s'
}

caddy_admin_up() {
    has caddy && probe "http://127.0.0.1:2019/config/"
}

detect_env() {
    PANELS=""
    [ -d /www/server/panel ] && PANELS="${PANELS} aaPanel"
    [ -d /data/coolify ] && PANELS="${PANELS} Coolify"
    [ -d /etc/dokploy ] && PANELS="${PANELS} Dokploy"
    [ -d /captain ] && PANELS="${PANELS} CapRover"
    has nginx && PANELS="${PANELS} Nginx"
    has apache2 && PANELS="${PANELS} Apache"

    if [ -z "$MODE" ]; then
        if grep -q '^# TINY_EXPLICIT_MODE=sidecar$' "$UNIT_FILE" 2>/dev/null; then
            MODE="sidecar"
        elif grep -q '^Environment=TINY_MODE=standalone$' "$UNIT_FILE" 2>/dev/null; then
            MODE="standalone"
        fi
    fi

    if [ -z "$MODE" ]; then
        if [ -n "$PANELS" ]; then
            MODE="sidecar"
        elif port_busy && ! caddy_admin_up; then
            MODE="sidecar"
        else
            MODE="standalone"
        fi
    fi

    if [ "$MODE" = "sidecar" ]; then
        ok "Chế độ Sidecar${PANELS:+ (phát hiện:${PANELS})} — chỉ giám sát, không đụng port 80/443"
    else
        ok "Chế độ Standalone (VPS trắng) — tự tối ưu Swap, Docker, Tường lửa, Caddy SSL"
    fi
}

setup_swap() {
    mem_kb="$(awk '/MemTotal:/ {print $2}' /proc/meminfo 2>/dev/null || echo 0)"
    has_swap="$(swapon --show --noheadings 2>/dev/null || true)"
    if [ "$mem_kb" -lt 2097152 ] && [ -z "$has_swap" ] && [ ! -f /swapfile ]; then
        info "VPS RAM < 2GB, đang tạo Swap 1GB..."
        if fallocate -l 1G /swapfile 2>/dev/null || dd if=/dev/zero of=/swapfile bs=1M count=1024 status=none; then
            chmod 600 /swapfile
            if mkswap /swapfile >/dev/null 2>&1 && swapon /swapfile 2>/dev/null; then
                grep -q '^/swapfile ' /etc/fstab || echo '/swapfile none swap sw 0 0' >> /etc/fstab
                mkdir -p /etc/sysctl.d
                echo 'vm.swappiness=10' > /etc/sysctl.d/99-tinypanel.conf
                sysctl -q vm.swappiness=10 2>/dev/null || true
                ok "Đã bật Swap 1GB (swappiness=10)"
            else
                rm -f /swapfile
                warn "VPS không hỗ trợ tạo Swap (có thể do ảo hoá LXC/OpenVZ)"
            fi
        fi
    fi
}

setup_docker() {
    if has docker || [ -S /var/run/docker.sock ]; then
        if has docker; then
            docker_ver="$(docker --version 2>/dev/null | sed 's/^Docker version //')"
        else
            docker_ver="socket /var/run/docker.sock"
        fi
        ok "Docker: ${docker_ver}"
    elif [ "$MODE" = "standalone" ] || [ "$WITH_DOCKER" -eq 1 ]; then
        info "Đang cài Docker Engine (get.docker.com)..."
        tmp_docker="$(mktemp)"
        fetch https://get.docker.com "$tmp_docker"
        sh "$tmp_docker"
        rm -f "$tmp_docker"
        ok "Đã cài Docker"
    else
        warn "Chưa có Docker. TinyPanel vẫn giám sát VPS, nhưng phần container sẽ trống."
        warn "Cài Docker kèm TinyPanel: curl -fsSL <link> | sudo sh -s -- --with-docker"
        return 0
    fi

    if [ "$MODE" = "standalone" ] && [ ! -f /etc/docker/daemon.json ] && has docker; then
        mkdir -p /etc/docker
        cat > /etc/docker/daemon.json <<'EOF'
{
  "log-driver": "json-file",
  "log-opts": { "max-size": "10m", "max-file": "3" },
  "ip": "127.0.0.1"
}
EOF
        has_systemd && systemctl restart docker 2>/dev/null || true
        ok "Đã cấu hình Docker log rotation (10MB x 3) + bind 127.0.0.1"
    fi
}

setup_firewall() {
    if has ufw; then
        ufw allow 22/tcp >/dev/null 2>&1 || true
        ufw allow 80/tcp >/dev/null 2>&1 || true
        ufw allow 443/tcp >/dev/null 2>&1 || true
        ufw route deny to 169.254.169.254 >/dev/null 2>&1 || true
        ufw --force enable >/dev/null 2>&1 || true
        ok "Đã cấu hình UFW: chỉ mở port 22, 80, 443 + chặn Cloud Metadata SSRF"
    fi
}

setup_caddy() {
    if has caddy; then
        ok "Caddy đã có sẵn"
    elif has apt-get; then
        info "Đang cài Caddy (reverse proxy + SSL tự động)..."
        if apt-get update -qq >/dev/null 2>&1 && apt-get install -y -qq caddy >/dev/null 2>&1; then
            ok "Đã cài Caddy"
        else
            warn "Không cài được Caddy qua apt (bạn có thể cài thủ công sau để dùng tính năng Domain/SSL)"
            return 0
        fi
    elif has apk; then
        if apk add --no-cache caddy >/dev/null 2>&1; then
            ok "Đã cài Caddy"
        else
            warn "Không cài được Caddy"
        fi
    else
        warn "Chưa hỗ trợ tự cài Caddy trên distro này"
        return 0
    fi
    if has_systemd && has caddy; then
        systemctl enable --now caddy >/dev/null 2>&1 || true
    fi
}

download_release_file() { # download_release_file <filename> <dest>
    name="$1"
    dest="$2"
    if fetch "${BASE_URL}/${name}" "$dest" 2>/dev/null; then
        return 0
    fi
    if [ -n "$MIRROR_URL" ]; then
        mirror_base="${MIRROR_URL%/}/${VERSION}"
        warn "Đang thử tải ${name} từ mirror dự phòng..."
        if fetch "${mirror_base}/${name}" "$dest" 2>/dev/null; then
            return 0
        fi
    fi
    return 1
}

install_binary() {
    TMP="$(mktemp -d)"
    trap 'rm -rf "$TMP"' EXIT INT TERM
    info "Tải ${ASSET} (${VERSION})..."
    download_release_file "${ASSET}" "${TMP}/${ASSET}" || die "Không tải được ${BASE_URL}/${ASSET}"
    download_release_file "SHA256SUMS" "${TMP}/SHA256SUMS" || die "Không tải được SHA256SUMS"

    expected="$(awk -v f="$ASSET" '$2 == f || $2 == "*"f { print $1 }' "${TMP}/SHA256SUMS")"
    [ -n "$expected" ] || die "SHA256SUMS không có ${ASSET}"
    actual="$(sha256_of "${TMP}/${ASSET}")"
    [ "$expected" = "$actual" ] || die "Sai checksum! mong đợi ${expected}, nhận ${actual}. Đã huỷ cài đặt."
    ok "Checksum SHA-256 hợp lệ"

    tar -xzf "${TMP}/${ASSET}" -C "$TMP"
    [ -f "${TMP}/tiny" ] || die "Gói tải về không có binary 'tiny'"
    mkdir -p "$BIN_DIR"
    cp "${TMP}/tiny" "${BIN_DIR}/tiny.new"
    chmod 0755 "${BIN_DIR}/tiny.new"
    mv -f "${BIN_DIR}/tiny.new" "${BIN_DIR}/tiny"
    ok "Đã cài $("${BIN_DIR}/tiny" version) vào ${BIN_DIR}/tiny"
}

write_unit() {
    MODE_MARKER=""
    if [ "$EXPLICIT_MODE" -eq 1 ]; then
        MODE_MARKER="# TINY_EXPLICIT_MODE=${MODE}"
    fi
    cat > "$UNIT_FILE" <<EOF
${MODE_MARKER:+${MODE_MARKER}
}[Unit]
Description=TinyPanel agent
Documentation=https://github.com/${REPO}
After=network-online.target docker.service caddy.service
Wants=network-online.target

[Service]
Type=simple
Environment=TINY_DATA_DIR=${DATA_DIR}
Environment=TINY_MODE=${MODE}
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
        warn "Không thấy systemd. Chạy thủ công: TINY_DATA_DIR=${DATA_DIR} TINY_MODE=${MODE} ${BIN_DIR}/tiny serve"
        return 1
    fi
    if [ "$MODE" = "standalone" ] && caddy_admin_up; then
        PANEL_DOMAIN="$("${BIN_DIR}/tiny" --data-dir "${DATA_DIR}" --mode "${MODE}" panel-domain --show --quiet 2>/dev/null || true)"
        if [ -z "$PANEL_DOMAIN" ]; then
            PANEL_DOMAIN="$("${BIN_DIR}/tiny" --data-dir "${DATA_DIR}" --mode "${MODE}" panel-domain --auto --quiet 2>/dev/null || true)"
            [ -n "$PANEL_DOMAIN" ] && ok "Đã bật Auto-HTTPS cho Web UI: https://${PANEL_DOMAIN}"
        fi
        "${BIN_DIR}/tiny" --data-dir "${DATA_DIR}" entrance --quiet >/dev/null 2>&1 || true
    fi
    write_unit
    systemctl daemon-reload
    systemctl enable "$SERVICE" >/dev/null 2>&1
    systemctl restart "$SERVICE"
    i=0
    while [ "$i" -lt 20 ]; do
        if probe "http://${BIND}/api/health"; then
            ok "Service ${SERVICE} đang chạy (${BIND}, chế độ ${MODE})"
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
    echo "    sudo tiny doctor <container>     # chẩn đoán lỗi bằng AI"
    echo "    sudo tiny clean                  # dọn ổ đĩa Docker"
    echo
    PD=""
    if [ -x "${BIN_DIR}/tiny" ]; then
        PD="$("${BIN_DIR}/tiny" --data-dir "${DATA_DIR}" panel-domain --show --quiet 2>/dev/null || true)"
    fi
    if [ -n "$PD" ] && [ -f "$PW_FILE" ]; then
        ONBOARD_URL="$("${BIN_DIR}/tiny" --data-dir "${DATA_DIR}" onboarding-link --minutes 15 --quiet 2>/dev/null || true)"
        if [ -n "$ONBOARD_URL" ]; then
            echo "  Link kích hoạt 1 lần (hết hạn sau 15 phút — mở thẳng trên trình duyệt / điện thoại):"
            echo "    ${ONBOARD_URL}"
            echo "    (Hết 15 phút chưa kích hoạt sẽ tự khoá 404; cấp lại bằng: sudo tiny onboarding-link)"
            echo
        fi
        echo "  Kết nối AI Agent (Antigravity / Cursor / Claude / n8n) không cần SSH:"
        echo "    sudo tiny mcp-setup"
        echo
    elif [ -n "$PD" ]; then
        ENTRANCE_URL="$("${BIN_DIR}/tiny" --data-dir "${DATA_DIR}" entrance --quiet 2>/dev/null || true)"
        echo "  Mở Web UI qua cổng bí mật (Stealth 404 Gate):"
        echo "    ${ENTRANCE_URL:-https://${PD}}"
        echo "    (Đổi cổng bí mật bất kỳ lúc nào: sudo tiny entrance --rotate)"
        echo
        echo "  Kết nối AI Agent (Antigravity / Cursor / Claude / n8n) không cần SSH:"
        echo "    sudo tiny mcp-setup"
        echo
    else
        echo "  Mở Web UI từ máy bạn qua SSH tunnel (giữ kết nối ổn định):"
        echo "    ssh -N -o ServerAliveInterval=60 -o ServerAliveCountMax=3 -o ExitOnForwardFailure=yes -L 7878:${BIND} root@<IP-VPS>"
        echo "    → Sau đó mở http://localhost:7878 (in nhanh lệnh: sudo tiny tunnel-cmd)"
        echo
    fi
    echo "  Gỡ cài đặt:"
    echo "    curl -fsSL ${INSTALL_URL} | sudo sh -s -- --uninstall"
    echo
    echo "  Ủng hộ dự án: https://github.com/${REPO}#sponsor"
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
    if [ "$MODE" = "standalone" ]; then
        setup_swap
        setup_docker
        setup_firewall
        setup_caddy
    else
        setup_docker
    fi
    install_binary
    if start_service; then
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
