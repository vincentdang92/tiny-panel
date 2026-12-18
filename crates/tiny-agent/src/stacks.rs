//! Compose stacks, 1-click app catalog and quick deploy.
//!
//! Security:
//! - Stack names restricted to `[a-z0-9][a-z0-9_-]{0,47}`.
//! - All file paths verified with `canonicalize()` + `starts_with(stacks_root)`.
//! - Calls `docker compose` directly with argument array (no `sh -c`).
//! - Removing a stack runs `docker compose down` WITHOUT `-v` (never deletes volumes).

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::auth;
use crate::caddy;
use crate::docker::DockerService;
use crate::store::{set_mode, Db};

const STACKS_DIR: &str = "stacks";
const MAX_COMPOSE_BYTES: usize = 256 * 1024;
const MAX_ENV_BYTES: usize = 64 * 1024;

/// Static definition of a catalog app. Placeholders replaced at render time:
/// `{{PORT}}`, `{{PORT2}}` (free localhost ports), `{{URL}}` (public or local URL),
/// `{{HTTPS}}` (true/false), `{{PW1}}`, `{{PW2}}`, `{{SECRET}}` (generated secrets).
pub struct TplDef {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub icon: &'static str,
    pub desc_vi: &'static str,
    pub desc_en: &'static str,
    /// Container port to proxy a domain to.
    pub port: u16,
    /// Compose service that serves the web UI.
    pub service: &'static str,
    pub ram: &'static str,
    /// Whether it makes sense to attach a domain (false for databases).
    pub web: bool,
    pub compose: &'static str,
    pub env: &'static str,
}

pub const DEFS: &[TplDef] = &[
    TplDef {
        id: "wordpress",
        name: "WordPress + MariaDB",
        category: "website",
        icon: "📝",
        desc_vi: "Blog / website WordPress kèm database riêng",
        desc_en: "WordPress blog / website with its own database",
        port: 80,
        service: "wordpress",
        ram: "512 MB",
        web: true,
        compose: r#"services:
  db:
    image: mariadb:11
    restart: unless-stopped
    mem_limit: 256m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    networks:
      - db_net
    environment:
      MYSQL_ROOT_PASSWORD: ${DB_ROOT_PASSWORD}
      MYSQL_DATABASE: wordpress
      MYSQL_USER: wp
      MYSQL_PASSWORD: ${DB_PASSWORD}
    volumes:
      - wp_db:/var/lib/mysql
  wordpress:
    image: wordpress:php8.3-apache
    restart: unless-stopped
    mem_limit: 256m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    networks:
      - app_net
      - db_net
    depends_on:
      - db
    ports:
      - "127.0.0.1:{{PORT}}:80"
    environment:
      WORDPRESS_DB_HOST: db
      WORDPRESS_DB_USER: wp
      WORDPRESS_DB_PASSWORD: ${DB_PASSWORD}
      WORDPRESS_DB_NAME: wordpress
      WORDPRESS_CONFIG_EXTRA: "if (isset($$_SERVER['HTTP_X_FORWARDED_PROTO']) && $$_SERVER['HTTP_X_FORWARDED_PROTO'] === 'https') { $$_SERVER['HTTPS'] = 'on'; }"
    volumes:
      - wp_html:/var/www/html
networks:
  app_net:
  db_net:
    internal: true
volumes:
  wp_db:
  wp_html:
"#,
        env: "DB_ROOT_PASSWORD={{PW1}}\nDB_PASSWORD={{PW2}}\n",
    },
    TplDef {
        id: "ghost",
        name: "Ghost Blog",
        category: "website",
        icon: "👻",
        desc_vi: "Nền tảng blog / newsletter hiện đại, nhẹ hơn WordPress",
        desc_en: "Modern blog / newsletter platform, lighter than WordPress",
        port: 2368,
        service: "ghost",
        ram: "384 MB",
        web: true,
        compose: r#"services:
  ghost:
    image: ghost:6-alpine
    restart: unless-stopped
    mem_limit: 384m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:2368"
    environment:
      url: {{URL}}
      NODE_ENV: production
      database__client: sqlite3
      database__connection__filename: /var/lib/ghost/content/data/ghost.db
    volumes:
      - ghost_data:/var/lib/ghost/content
volumes:
  ghost_data:
"#,
        env: "",
    },
    TplDef {
        id: "php-site",
        name: "PHP Website + File Manager",
        category: "website",
        icon: "🌐",
        desc_vi:
            "Chạy web PHP/HTML thuần, upload file bằng giao diện web (cổng quản lý file riêng)",
        desc_en: "Plain PHP/HTML site with a web file manager for uploads (separate port)",
        port: 80,
        service: "web",
        ram: "192 MB",
        web: true,
        compose: r#"services:
  web:
    image: php:8.3-apache
    restart: unless-stopped
    mem_limit: 128m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:80"
    volumes:
      - site_files:/var/www/html
  files:
    image: filebrowser/filebrowser:v2
    restart: unless-stopped
    mem_limit: 64m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT2}}:80"
    environment:
      FB_DATABASE: /database/filebrowser.db
    volumes:
      - site_files:/srv
      - files_db:/database
volumes:
  site_files:
  files_db:
"#,
        env: "",
    },
    TplDef {
        id: "nginx",
        name: "Nginx Web Mẫu",
        category: "website",
        icon: "🧪",
        desc_vi: "Trang web mẫu siêu nhẹ để thử Domain + SSL ngay",
        desc_en: "Tiny sample site to try Domain + SSL right away",
        port: 80,
        service: "web",
        ram: "64 MB",
        web: true,
        compose: r#"services:
  web:
    image: nginx:alpine
    restart: unless-stopped
    mem_limit: 64m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:80"
    volumes:
      - nginx_html:/usr/share/nginx/html
volumes:
  nginx_html:
"#,
        env: "",
    },
    TplDef {
        id: "n8n",
        name: "n8n Tự động hoá",
        category: "automation",
        icon: "⚡",
        desc_vi: "Tự động hoá quy trình kiểu Zapier (nên có Swap trên VPS 1GB)",
        desc_en: "Zapier-style workflow automation (add Swap on a 1GB VPS)",
        port: 5678,
        service: "n8n",
        ram: "512 MB",
        web: true,
        // Pinned (not :latest) so a major upgrade never lands silently on a 1GB VPS.
        // Heap is capped below mem_limit so V8 GCs early instead of being OOM-killed.
        compose: r#"services:
  n8n:
    image: docker.n8n.io/n8nio/n8n:3.5.6
    restart: unless-stopped
    mem_limit: 384m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:5678"
    environment:
      - GENERIC_TIMEZONE=Asia/Ho_Chi_Minh
      - TZ=Asia/Ho_Chi_Minh
      - WEBHOOK_URL={{URL}}/
      - N8N_SECURE_COOKIE={{HTTPS}}
      - NODE_OPTIONS=--max-old-space-size=256
      - EXECUTIONS_DATA_PRUNE=true
      - EXECUTIONS_DATA_MAX_AGE=168
      - N8N_DIAGNOSTICS_ENABLED=false
    volumes:
      - n8n_data:/home/node/.n8n
volumes:
  n8n_data:
"#,
        env: "",
    },
    TplDef {
        id: "node-red",
        name: "Node-RED",
        category: "automation",
        icon: "🔀",
        desc_vi: "Kéo thả luồng xử lý cho IoT, webhook, API",
        desc_en: "Drag-and-drop flows for IoT, webhooks and APIs",
        port: 1880,
        service: "node-red",
        ram: "256 MB",
        web: true,
        compose: r#"services:
  node-red:
    image: nodered/node-red:5
    restart: unless-stopped
    mem_limit: 256m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:1880"
    environment:
      - TZ=Asia/Ho_Chi_Minh
    volumes:
      - nr_data:/data
volumes:
  nr_data:
"#,
        env: "",
    },
    TplDef {
        id: "nocodb",
        name: "NocoDB",
        category: "tools",
        icon: "🗂️",
        desc_vi: "Biến database thành bảng tính kiểu Airtable",
        desc_en: "Turn a database into an Airtable-like spreadsheet",
        port: 8080,
        service: "nocodb",
        ram: "384 MB",
        web: true,
        compose: r#"services:
  nocodb:
    image: nocodb/nocodb:2026.11.0
    restart: unless-stopped
    mem_limit: 384m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:8080"
    volumes:
      - nc_data:/usr/app/data
volumes:
  nc_data:
"#,
        env: "",
    },
    TplDef {
        id: "uptime-kuma",
        name: "Uptime Kuma",
        category: "tools",
        icon: "📈",
        desc_vi: "Theo dõi website còn sống không, báo qua Telegram/email",
        desc_en: "Monitor whether your sites are up, notify via Telegram/email",
        port: 3001,
        service: "uptime-kuma",
        ram: "192 MB",
        web: true,
        compose: r#"services:
  uptime-kuma:
    image: louislam/uptime-kuma:2
    restart: unless-stopped
    mem_limit: 192m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:3001"
    volumes:
      - kuma_data:/app/data
volumes:
  kuma_data:
"#,
        env: "",
    },
    TplDef {
        id: "vaultwarden",
        name: "Vaultwarden",
        category: "tools",
        icon: "🔐",
        desc_vi: "Két mật khẩu cá nhân (tương thích Bitwarden), nên tắt SIGNUPS_ALLOWED sau khi tạo tài khoản",
        desc_en: "Personal password vault (Bitwarden compatible); set SIGNUPS_ALLOWED=false after signup",
        port: 80,
        service: "vaultwarden",
        ram: "64 MB",
        web: true,
        compose: r#"services:
  vaultwarden:
    image: vaultwarden/server:1.37.5
    restart: unless-stopped
    mem_limit: 64m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:80"
    environment:
      DOMAIN: {{URL}}
      SIGNUPS_ALLOWED: ${SIGNUPS_ALLOWED}
      ADMIN_TOKEN: ${ADMIN_TOKEN}
    volumes:
      - vw_data:/data
volumes:
  vw_data:
"#,
        env: "SIGNUPS_ALLOWED=true\nADMIN_TOKEN={{PW1}}\n",
    },
    TplDef {
        id: "umami",
        name: "Umami Analytics",
        category: "tools",
        icon: "📊",
        desc_vi:
            "Thống kê truy cập web tôn trọng quyền riêng tư (đăng nhập mặc định admin / umami)",
        desc_en: "Privacy-friendly web analytics (default login admin / umami)",
        port: 3000,
        service: "umami",
        ram: "576 MB",
        web: true,
        compose: r#"services:
  db:
    image: postgres:16-alpine
    restart: unless-stopped
    mem_limit: 192m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    networks:
      - db_net
    environment:
      POSTGRES_DB: umami
      POSTGRES_USER: umami
      POSTGRES_PASSWORD: ${DB_PASSWORD}
    volumes:
      - umami_db:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U umami -d umami"]
      interval: 5s
      timeout: 5s
      retries: 10
  umami:
    image: ghcr.io/umami-software/umami:3.5.1
    restart: unless-stopped
    mem_limit: 384m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    networks:
      - app_net
      - db_net
    depends_on:
      db:
        condition: service_healthy
    ports:
      - "127.0.0.1:{{PORT}}:3000"
    environment:
      DATABASE_URL: postgresql://umami:${DB_PASSWORD}@db:5432/umami
      DATABASE_TYPE: postgresql
      APP_SECRET: ${APP_SECRET}
networks:
  app_net:
  db_net:
    internal: true
volumes:
  umami_db:
"#,
        env: "DB_PASSWORD={{PW1}}\nAPP_SECRET={{SECRET}}\n",
    },
    TplDef {
        id: "stirling-pdf",
        name: "Stirling PDF",
        category: "tools",
        icon: "📄",
        desc_vi: "Gộp, tách, nén, chuyển đổi PDF ngay trên web của bạn",
        desc_en: "Merge, split, compress and convert PDFs on your own server",
        port: 8080,
        service: "stirling-pdf",
        ram: "512 MB",
        web: true,
        compose: r#"services:
  stirling-pdf:
    image: stirlingtools/stirling-pdf:3.6.1-ultra-lite
    restart: unless-stopped
    mem_limit: 512m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:8080"
    environment:
      - DOCKER_ENABLE_SECURITY=false
    volumes:
      - pdf_configs:/configs
volumes:
  pdf_configs:
"#,
        env: "",
    },
    TplDef {
        id: "filebrowser",
        name: "FileBrowser",
        category: "tools",
        icon: "📁",
        desc_vi: "Quản lý, upload, tải file qua web (xem log lấy mật khẩu admin lần đầu)",
        desc_en:
            "Manage, upload and download files in the browser (see logs for first admin password)",
        port: 80,
        service: "filebrowser",
        ram: "64 MB",
        web: true,
        compose: r#"services:
  filebrowser:
    image: filebrowser/filebrowser:v2
    restart: unless-stopped
    mem_limit: 64m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:80"
    environment:
      FB_DATABASE: /database/filebrowser.db
    volumes:
      - fb_files:/srv
      - fb_db:/database
volumes:
  fb_files:
  fb_db:
"#,
        env: "",
    },
    TplDef {
        id: "memos",
        name: "Memos",
        category: "tools",
        icon: "🗒️",
        desc_vi: "Ghi chú nhanh kiểu mạng xã hội riêng tư",
        desc_en: "Quick private notes in a microblog style",
        port: 5230,
        service: "memos",
        ram: "128 MB",
        web: true,
        compose: r#"services:
  memos:
    image: neosmemo/memos:26.11.3
    restart: unless-stopped
    mem_limit: 128m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:5230"
    volumes:
      - memos_data:/var/opt/memos
volumes:
  memos_data:
"#,
        env: "",
    },
    TplDef {
        id: "gitea",
        name: "Gitea",
        category: "dev",
        icon: "🐙",
        desc_vi: "Git server riêng giống GitHub, rất nhẹ (dùng SQLite)",
        desc_en: "Self-hosted GitHub-like Git server, very light (SQLite)",
        port: 3000,
        service: "gitea",
        ram: "256 MB",
        web: true,
        compose: r#"services:
  gitea:
    image: gitea/gitea:1
    restart: unless-stopped
    mem_limit: 256m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:3000"
    environment:
      - USER_UID=1000
      - USER_GID=1000
      - GITEA__server__ROOT_URL={{URL}}/
    volumes:
      - gitea_data:/data
volumes:
  gitea_data:
"#,
        env: "",
    },
    TplDef {
        id: "postgres",
        name: "PostgreSQL 16",
        category: "database",
        icon: "🐘",
        desc_vi: "Database Postgres, chỉ mở nội bộ trên 127.0.0.1",
        desc_en: "PostgreSQL database, bound to 127.0.0.1 only",
        port: 5432,
        service: "postgres",
        ram: "256 MB",
        web: false,
        compose: r#"services:
  postgres:
    image: postgres:16-alpine
    restart: unless-stopped
    mem_limit: 256m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:5432"
    environment:
      POSTGRES_PASSWORD: ${POSTGRES_PASSWORD}
    volumes:
      - pg_data:/var/lib/postgresql/data
volumes:
  pg_data:
"#,
        env: "POSTGRES_PASSWORD={{PW1}}\n",
    },
    TplDef {
        id: "mariadb",
        name: "MariaDB 11",
        category: "database",
        icon: "🦭",
        desc_vi: "Database MySQL tương thích, chỉ mở nội bộ trên 127.0.0.1",
        desc_en: "MySQL-compatible database, bound to 127.0.0.1 only",
        port: 3306,
        service: "mariadb",
        ram: "256 MB",
        web: false,
        compose: r#"services:
  mariadb:
    image: mariadb:11
    restart: unless-stopped
    mem_limit: 256m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:3306"
    environment:
      MARIADB_ROOT_PASSWORD: ${MARIADB_ROOT_PASSWORD}
    volumes:
      - maria_data:/var/lib/mysql
volumes:
  maria_data:
"#,
        env: "MARIADB_ROOT_PASSWORD={{PW1}}\n",
    },
    TplDef {
        id: "mongodb",
        name: "MongoDB 7",
        category: "database",
        icon: "🍃",
        desc_vi: "Database NoSQL dạng document, chỉ mở nội bộ trên 127.0.0.1",
        desc_en: "Document NoSQL database, bound to 127.0.0.1 only",
        port: 27017,
        service: "mongodb",
        ram: "384 MB",
        web: false,
        compose: r#"services:
  mongodb:
    image: mongo:7
    restart: unless-stopped
    mem_limit: 384m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:27017"
    environment:
      MONGO_INITDB_ROOT_USERNAME: admin
      MONGO_INITDB_ROOT_PASSWORD: ${MONGO_PASSWORD}
    volumes:
      - mongo_data:/data/db
volumes:
  mongo_data:
"#,
        env: "MONGO_PASSWORD={{PW1}}\n",
    },
    TplDef {
        id: "redis",
        name: "Redis 7",
        category: "database",
        icon: "🧱",
        desc_vi: "Cache / hàng đợi nhẹ, chỉ mở nội bộ trên 127.0.0.1",
        desc_en: "Light cache / queue, bound to 127.0.0.1 only",
        port: 6379,
        service: "redis",
        ram: "128 MB",
        web: false,
        compose: r#"services:
  redis:
    image: redis:7-alpine
    restart: unless-stopped
    mem_limit: 128m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:6379"
    command: ["redis-server", "--appendonly", "yes"]
    volumes:
      - redis_data:/data
volumes:
  redis_data:
"#,
        env: "",
    },
    TplDef {
        id: "linkding",
        name: "Linkding",
        category: "tools",
        icon: "🔖",
        desc_vi: "Quản lý bookmark cá nhân, tìm kiếm nhanh, rất nhẹ (đăng nhập admin, mật khẩu trong .env)",
        desc_en: "Lightweight personal bookmark manager with fast search (admin login, password in .env)",
        port: 9090,
        service: "linkding",
        ram: "128 MB",
        web: true,
        compose: r#"services:
  linkding:
    image: sissbruecker/linkding:1.47.0
    restart: unless-stopped
    mem_limit: 128m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:9090"
    environment:
      LD_SUPERUSER_NAME: admin
      LD_SUPERUSER_PASSWORD: ${LD_PW}
    volumes:
      - linkding_data:/etc/linkding/data
volumes:
  linkding_data:
"#,
        env: "LD_PW={{PW1}}\n",
    },
    TplDef {
        id: "gotify",
        name: "Gotify",
        category: "tools",
        icon: "🔔",
        desc_vi: "Máy chủ gửi thông báo đẩy tới điện thoại qua API đơn giản (admin, mật khẩu trong .env)",
        desc_en: "Self-hosted push notification server with a simple API (admin login, password in .env)",
        port: 80,
        service: "gotify",
        ram: "64 MB",
        web: true,
        compose: r#"services:
  gotify:
    image: gotify/server:3
    restart: unless-stopped
    mem_limit: 64m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:80"
    environment:
      TZ: Asia/Ho_Chi_Minh
      GOTIFY_DEFAULTUSER_NAME: admin
      GOTIFY_DEFAULTUSER_PASS: ${GOTIFY_PW}
    volumes:
      - gotify_data:/app/data
volumes:
  gotify_data:
"#,
        env: "GOTIFY_PW={{PW1}}\n",
    },
    TplDef {
        id: "wallos",
        name: "Wallos",
        category: "tools",
        icon: "💳",
        desc_vi: "Theo dõi các khoản đăng ký định kỳ (subscription) và chi phí hàng tháng",
        desc_en: "Track recurring subscriptions and monthly spending",
        port: 80,
        service: "wallos",
        ram: "128 MB",
        web: true,
        compose: r#"services:
  wallos:
    image: bellamy/wallos:6.2.0
    restart: unless-stopped
    mem_limit: 128m
    pids_limit: 200
    cap_drop:
      - NET_RAW
    security_opt:
      - no-new-privileges:true
    ports:
      - "127.0.0.1:{{PORT}}:80"
    environment:
      TZ: Asia/Ho_Chi_Minh
    volumes:
      - wallos_db:/var/www/html/db
      - wallos_logos:/var/www/html/images/uploads/logos
volumes:
  wallos_db:
  wallos_logos:
"#,
        env: "",
    },
];

pub fn find_def(id: &str) -> Option<&'static TplDef> {
    DEFS.iter().find(|d| d.id == id)
}

#[derive(Debug, Clone, Serialize)]
pub struct AppTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub icon: &'static str,
    pub description: &'static str,
    pub description_en: &'static str,
    pub default_port: u16,
    pub service: &'static str,
    pub ram_hint: &'static str,
    pub web: bool,
    pub compose_yml: String,
    pub env_text: String,
}

#[derive(Debug, Clone)]
pub struct RenderCtx {
    pub port: u16,
    pub port2: u16,
    pub url: String,
    pub https: bool,
}

/// Picks free localhost ports in 18080..19080 (not bound by anything right now).
pub fn pick_ports(n: usize) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::new();
    for p in 18080u16..19080 {
        if out.len() >= n {
            break;
        }
        if std::net::TcpListener::bind(("127.0.0.1", p)).is_ok() {
            out.push(p);
        }
    }
    let mut next = 18080u16;
    while out.len() < n {
        out.push(next);
        next += 1;
    }
    out
}

pub fn render(def: &TplDef, ctx: &RenderCtx) -> Result<(String, String)> {
    let pw1 = auth::generate_password()?;
    let pw2 = auth::generate_password()?;
    let secret = auth::hex(&auth::random_bytes::<16>()?);
    let sub = |s: &str| {
        s.replace("{{PORT2}}", &ctx.port2.to_string())
            .replace("{{PORT}}", &ctx.port.to_string())
            .replace("{{URL}}", &ctx.url)
            .replace("{{HTTPS}}", if ctx.https { "true" } else { "false" })
            .replace("{{PW1}}", &pw1)
            .replace("{{PW2}}", &pw2)
            .replace("{{SECRET}}", &secret)
    };
    Ok((sub(def.compose), sub(def.env)))
}

pub fn templates() -> Vec<AppTemplate> {
    let ports = pick_ports(2);
    let ctx = RenderCtx {
        port: ports[0],
        port2: ports[1],
        url: format!("http://localhost:{}", ports[0]),
        https: false,
    };
    DEFS.iter()
        .filter_map(|d| {
            let (compose_yml, env_text) = render(d, &ctx).ok()?;
            Some(AppTemplate {
                id: d.id,
                name: d.name,
                category: d.category,
                icon: d.icon,
                description: d.desc_vi,
                description_en: d.desc_en,
                default_port: d.port,
                service: d.service,
                ram_hint: d.ram,
                web: d.web,
                compose_yml,
                env_text,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackEnvItem {
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub secret: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct StackInfo {
    pub name: String,
    pub compose_yml: String,
    pub env_text: String,
    pub env_items: Vec<StackEnvItem>,
    pub mem_limit: Option<String>,
    pub has_rollback: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct StackUpdateResult {
    pub ok: bool,
    pub healthy: bool,
    pub can_rollback: bool,
    pub output: String,
    /// Pre-update backup archive name (set by [`safe_update_stack`]).
    #[serde(default)]
    pub backup: Option<String>,
    /// True when the new version failed verification and was rolled back.
    #[serde(default)]
    pub rolled_back: bool,
}

pub fn parse_env_items(env_text: &str) -> Vec<StackEnvItem> {
    let mut items = Vec::new();
    for line in env_text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            let secret = tiny_core::redact::is_sensitive_key(&key);
            items.push(StackEnvItem {
                key,
                value: val,
                secret,
            });
        }
    }
    items
}

pub fn extract_first_mem_limit(compose_yml: &str) -> Option<String> {
    for line in compose_yml.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("mem_limit:") {
            let v = rest.trim().trim_matches('"').trim_matches('\'');
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

pub fn validate_env_key(key: &str) -> Result<String> {
    let k = key.trim();
    let mut chars = k.chars();
    let ok = !k.is_empty()
        && k.len() <= 64
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok {
        bail!("Tên biến '{k}' không hợp lệ (chỉ dùng A-Z, 0-9, _)");
    }
    Ok(k.to_string())
}

pub fn validate_mem_limit(raw: &str) -> Result<String> {
    let m = raw.trim().to_ascii_lowercase();
    let ok = m.len() >= 2
        && m.len() <= 6
        && (m.ends_with('m') || m.ends_with('g'))
        && m[..m.len() - 1].chars().all(|c| c.is_ascii_digit())
        && !m.starts_with('0');
    if !ok {
        bail!("Giới hạn RAM không hợp lệ (vd: 256m, 512m, 1g)");
    }
    Ok(m)
}

fn rewrite_mem_limit(compose_yml: &str, mem: &str) -> String {
    let mut out = Vec::new();
    let mut found = false;
    for line in compose_yml.lines() {
        let trimmed = line.trim();
        if trimmed.to_ascii_lowercase().starts_with("mem_limit:") {
            let indent: String = line.chars().take_while(|c| *c == ' ').collect();
            out.push(format!("{indent}mem_limit: {mem}"));
            found = true;
        } else {
            out.push(line.to_string());
        }
    }
    let joined = out.join("\n");
    let mut res = if compose_yml.ends_with('\n') {
        format!("{joined}\n")
    } else {
        joined
    };
    if !found {
        res = tiny_core::compose::harden_compose(&res);
    }
    res
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeployStackRequest {
    pub name: String,
    pub compose_yml: String,
    #[serde(default)]
    pub env_text: String,
}

pub fn validate_stack_name(raw: &str) -> Result<String> {
    let name = raw.trim().to_ascii_lowercase();
    let mut chars = name.chars();
    let ok = !name.is_empty()
        && name.len() <= 48
        && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !ok {
        bail!("Tên stack chỉ gồm chữ thường, số, '-', '_' (1–48 ký tự)");
    }
    Ok(name)
}

fn stacks_root(data_dir: &Path) -> Result<PathBuf> {
    let dir = data_dir.join(STACKS_DIR);
    std::fs::create_dir_all(&dir)?;
    set_mode(&dir, 0o700).ok();
    dir.canonicalize()
        .with_context(|| format!("không truy cập được {}", dir.display()))
}

fn stack_dir(data_dir: &Path, name: &str) -> Result<PathBuf> {
    let valid = validate_stack_name(name)?;
    let root = stacks_root(data_dir)?;
    let target = root.join(&valid);
    if !target.starts_with(&root) || target == root {
        bail!("Đường dẫn stack không hợp lệ");
    }
    Ok(target)
}

pub fn stack_dir_for(data_dir: &Path, name: &str) -> Result<PathBuf> {
    stack_dir(data_dir, name)
}

fn pin_compose_images(
    compose_yml: &str,
    digests: &std::collections::HashMap<String, String>,
) -> String {
    if digests.is_empty() {
        return compose_yml.to_string();
    }
    let mut out = Vec::new();
    for line in compose_yml.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("image:") {
            let raw_img = rest.trim().trim_matches('"').trim_matches('\'');
            if let Some(pinned) = digests.get(raw_img) {
                let indent: String = line.chars().take_while(|c| *c == ' ').collect();
                out.push(format!("{indent}image: {pinned}"));
                continue;
            }
        }
        out.push(line.to_string());
    }
    let mut joined = out.join("\n");
    if compose_yml.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

fn snapshot_prev(dir: &Path, digests: Option<&std::collections::HashMap<String, String>>) {
    let compose_path = dir.join("compose.yml");
    if !compose_path.is_file() {
        return;
    }
    if let Ok(cur) = std::fs::read_to_string(&compose_path) {
        let pinned = match digests {
            Some(d) => pin_compose_images(&cur, d),
            None => cur,
        };
        let _ = std::fs::write(dir.join("compose.prev.yml"), pinned);
    }
    let env_path = dir.join(".env");
    if let Ok(cur_env) = std::fs::read_to_string(&env_path) {
        let prev_env = dir.join(".env.prev");
        let _ = std::fs::write(&prev_env, cur_env);
        set_mode(&prev_env, 0o600).ok();
    }
}

pub fn stack_exists(data_dir: &Path, name: &str) -> bool {
    stack_dir(data_dir, name)
        .map(|d| d.join("compose.yml").exists())
        .unwrap_or(false)
}

pub fn list_stacks(data_dir: &Path) -> Result<Vec<StackInfo>> {
    let root = stacks_root(data_dir)?;
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let compose_path = entry.path().join("compose.yml");
        if !compose_path.is_file() {
            continue;
        }
        let compose_yml = std::fs::read_to_string(&compose_path).unwrap_or_default();
        let env_text = std::fs::read_to_string(entry.path().join(".env")).unwrap_or_default();
        let env_items = parse_env_items(&env_text);
        let mem_limit = extract_first_mem_limit(&compose_yml);
        let has_rollback = entry.path().join("compose.prev.yml").is_file();
        out.push(StackInfo {
            name,
            compose_yml,
            env_text,
            env_items,
            mem_limit,
            has_rollback,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub async fn deploy_stack(data_dir: &Path, req: DeployStackRequest) -> Result<String> {
    let name = validate_stack_name(&req.name)?;
    if req.compose_yml.trim().is_empty() || req.compose_yml.len() > MAX_COMPOSE_BYTES {
        bail!("Nội dung compose.yml không hợp lệ hoặc quá lớn");
    }
    if req.env_text.len() > MAX_ENV_BYTES {
        bail!("Nội dung .env quá lớn");
    }
    let sec = tiny_core::compose::inspect_compose_security(&req.compose_yml);
    if !sec.blockers.is_empty() {
        bail!(
            "Chặn cấu hình không an toàn:\n- {}",
            sec.blockers.join("\n- ")
        );
    }

    let dir = stack_dir(data_dir, &name)?;
    std::fs::create_dir_all(&dir)?;
    set_mode(&dir, 0o700).ok();
    snapshot_prev(&dir, None);

    let compose_path = dir.join("compose.yml");
    let env_path = dir.join(".env");
    std::fs::write(&compose_path, &req.compose_yml)?;
    std::fs::write(&env_path, &req.env_text)?;
    set_mode(&env_path, 0o600).ok();

    let out = Command::new("docker")
        .args([
            "compose",
            "-f",
            "compose.yml",
            "-p",
            &name,
            "up",
            "-d",
            "--remove-orphans",
        ])
        .current_dir(&dir)
        .output()
        .await
        .context("không chạy được lệnh `docker compose` (kiểm tra Docker đã cài chưa)")?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();

    if !out.status.success() {
        return Err(anyhow!("Deploy stack '{name}' thất bại:\n{combined}"));
    }
    Ok(combined)
}

pub async fn update_stack_config(
    data_dir: &Path,
    name: &str,
    env_items: Vec<StackEnvItem>,
    mem_limit: Option<String>,
) -> Result<String> {
    let name = validate_stack_name(name)?;
    let dir = stack_dir(data_dir, &name)?;
    let compose_path = dir.join("compose.yml");
    if !compose_path.is_file() {
        bail!("Không tìm thấy stack '{name}'");
    }
    let mut compose_yml = std::fs::read_to_string(&compose_path)?;
    if let Some(m) = mem_limit
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let valid_m = validate_mem_limit(m)?;
        compose_yml = rewrite_mem_limit(&compose_yml, &valid_m);
    }

    let mut env_lines = Vec::with_capacity(env_items.len());
    for item in env_items {
        let key = validate_env_key(&item.key)?;
        if item.value.contains('\n') || item.value.contains('\r') {
            bail!("Giá trị của biến '{key}' không được chứa ký tự xuống dòng");
        }
        env_lines.push(format!("{key}={}", item.value));
    }
    let mut env_text = env_lines.join("\n");
    if !env_text.is_empty() {
        env_text.push('\n');
    }

    deploy_stack(
        data_dir,
        DeployStackRequest {
            name,
            compose_yml,
            env_text,
        },
    )
    .await
}

pub async fn pull_and_update_stack(
    data_dir: &Path,
    docker: &DockerService,
    name: &str,
) -> Result<StackUpdateResult> {
    let name = validate_stack_name(name)?;
    let dir = stack_dir(data_dir, &name)?;
    if !dir.join("compose.yml").is_file() {
        bail!("Không tìm thấy stack '{name}'");
    }
    let digests = docker.stack_image_digests(&name).await;
    snapshot_prev(&dir, Some(&digests));

    let pull = Command::new("docker")
        .args(["compose", "-f", "compose.yml", "-p", &name, "pull"])
        .current_dir(&dir)
        .output()
        .await
        .context("không chạy được `docker compose pull`")?;
    let pull_out = format!(
        "{}\n{}",
        String::from_utf8_lossy(&pull.stdout),
        String::from_utf8_lossy(&pull.stderr)
    );
    if !pull.status.success() {
        return Err(anyhow!("Pull image mới thất bại:\n{}", pull_out.trim()));
    }

    let up = Command::new("docker")
        .args([
            "compose",
            "-f",
            "compose.yml",
            "-p",
            &name,
            "up",
            "-d",
            "--remove-orphans",
        ])
        .current_dir(&dir)
        .output()
        .await
        .context("không chạy được `docker compose up`")?;
    let up_out = format!(
        "{pull_out}\n{}\n{}",
        String::from_utf8_lossy(&up.stdout),
        String::from_utf8_lossy(&up.stderr)
    )
    .trim()
    .to_string();
    if !up.status.success() {
        return Err(anyhow!("Khởi động bản mới thất bại:\n{up_out}"));
    }

    tokio::time::sleep(Duration::from_secs(3)).await;
    let healthy = stack_is_running(docker, &name).await;

    Ok(StackUpdateResult {
        ok: true,
        healthy,
        can_rollback: dir.join("compose.prev.yml").is_file(),
        output: up_out,
        backup: None,
        rolled_back: false,
    })
}

/// True when the stack has at least one container and all of them are running.
async fn stack_is_running(docker: &DockerService, name: &str) -> bool {
    docker
        .list(false)
        .await
        .map(|list| {
            let mut count = 0usize;
            let mut ok = true;
            for c in list {
                if c.compose_project.as_deref() == Some(name) {
                    count += 1;
                    if !c.is_running() {
                        ok = false;
                    }
                }
            }
            count > 0 && ok
        })
        .unwrap_or(false)
}

/// Poll until the stack is running for two consecutive checks, or `timeout` passes.
async fn wait_stack_running(docker: &DockerService, name: &str, timeout: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    let mut streak = 0u8;
    loop {
        if stack_is_running(docker, name).await {
            streak += 1;
            if streak >= 2 {
                return true;
            }
        } else {
            streak = 0;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// Safe update chain: backup → pull & update → verify → auto-rollback on failure.
///
/// - A backup is taken first; if it fails the update is aborted (nothing changed).
/// - The new version must stay running (two consecutive checks within ~30 s).
/// - Otherwise the previous compose/images are restored automatically.
pub async fn safe_update_stack(
    data_dir: &Path,
    docker: &DockerService,
    name: &str,
) -> Result<StackUpdateResult> {
    let name = validate_stack_name(name)?;
    let backup = crate::backup::create_backup(data_dir, docker, &name)
        .await
        .map_err(|e| anyhow!("Backup trước khi cập nhật thất bại, đã huỷ cập nhật: {e}"))?;

    let mut res = match pull_and_update_stack(data_dir, docker, &name).await {
        Ok(r) => r,
        Err(e) => {
            // Pull failures leave the old version running; `up` failures may not.
            if !stack_is_running(docker, &name).await
                && stack_dir(data_dir, &name)
                    .map(|d| d.join("compose.prev.yml").is_file())
                    .unwrap_or(false)
            {
                let rb = rollback_stack(data_dir, &name).await;
                return Err(anyhow!(
                    "{e}\n\nĐã tự hoàn tác về bản trước ({}). Backup: {}",
                    if rb.is_ok() {
                        "thành công"
                    } else {
                        "thất bại"
                    },
                    backup.filename
                ));
            }
            return Err(e);
        }
    };
    res.backup = Some(backup.filename.clone());

    if !res.healthy {
        res.healthy = wait_stack_running(docker, &name, Duration::from_secs(30)).await;
    }
    if res.healthy {
        return Ok(res);
    }

    // New version is not healthy: roll back automatically.
    let rb = rollback_stack(data_dir, &name).await;
    res.rolled_back = rb.is_ok();
    res.healthy = if rb.is_ok() {
        wait_stack_running(docker, &name, Duration::from_secs(30)).await
    } else {
        false
    };
    res.output = match rb {
        Ok(_) => format!(
            "{}\n\n[tiny] Bản mới không ổn định, đã tự hoàn tác. Backup: {}",
            res.output, backup.filename
        ),
        Err(e) => format!(
            "{}\n\n[tiny] Bản mới không ổn định và hoàn tác thất bại: {e}. Backup: {}",
            res.output, backup.filename
        ),
    };
    Ok(res)
}

pub async fn rollback_stack(data_dir: &Path, name: &str) -> Result<String> {
    let name = validate_stack_name(name)?;
    let dir = stack_dir(data_dir, &name)?;
    let prev_compose = dir.join("compose.prev.yml");
    if !prev_compose.is_file() {
        bail!("Stack '{name}' chưa có bản trước đó để hoàn tác");
    }
    let compose_yml = std::fs::read_to_string(&prev_compose)?;
    let sec = tiny_core::compose::inspect_compose_security(&compose_yml);
    if !sec.blockers.is_empty() {
        bail!("Bản cũ chứa cấu hình bị chặn");
    }
    std::fs::write(dir.join("compose.yml"), &compose_yml)?;
    let prev_env = dir.join(".env.prev");
    if prev_env.is_file() {
        if let Ok(env_text) = std::fs::read_to_string(&prev_env) {
            let env_path = dir.join(".env");
            std::fs::write(&env_path, env_text)?;
            set_mode(&env_path, 0o600).ok();
        }
    }

    let out = Command::new("docker")
        .args([
            "compose",
            "-f",
            "compose.yml",
            "-p",
            &name,
            "up",
            "-d",
            "--remove-orphans",
        ])
        .current_dir(&dir)
        .output()
        .await
        .context("không chạy được `docker compose up` khi hoàn tác")?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();
    if !out.status.success() {
        return Err(anyhow!("Hoàn tác stack '{name}' thất bại:\n{combined}"));
    }
    Ok(combined)
}

pub async fn remove_stack(data_dir: &Path, name: &str) -> Result<String> {
    let name = validate_stack_name(name)?;
    let dir = stack_dir(data_dir, &name)?;
    if !dir.exists() {
        bail!("Không tìm thấy stack '{name}'");
    }
    // Never pass -v: preserve named volumes so user data is safe.
    let out = Command::new("docker")
        .args(["compose", "-f", "compose.yml", "-p", &name, "down"])
        .current_dir(&dir)
        .output()
        .await
        .context("không chạy được `docker compose down`")?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();

    if !out.status.success() {
        return Err(anyhow!("Gỡ stack '{name}' thất bại:\n{combined}"));
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(combined)
}

// ---- quick deploy ----

#[derive(Debug, Clone, Deserialize)]
pub struct QuickDeployRequest {
    pub template: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub force_dns: bool,
    #[serde(default)]
    pub lang: Option<String>,
    /// Deploy even when free RAM is below the template's needs.
    #[serde(default)]
    pub force_ram: bool,
}

/// Parses strings such as `"192 MB"` or `"1 GB"` into megabytes.
pub fn parse_ram_mb(ram_str: &str) -> Option<u64> {
    let digits: String = ram_str.chars().filter(|c| c.is_ascii_digit()).collect();
    let n: u64 = digits.parse().ok()?;
    if ram_str.to_ascii_uppercase().contains("GB") {
        Some(n * 1024)
    } else {
        Some(n)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RamLevel {
    Ok,
    Tight,
    Low,
}

#[derive(Debug, Clone, Serialize)]
pub struct RamPreflight {
    pub level: RamLevel,
    pub required_mb: u64,
    pub available_mb: Option<u64>,
}

/// Compares free RAM with what a catalog app needs (+128 MB headroom for "tight").
pub fn ram_preflight(def: &TplDef, avail_bytes: Option<u64>) -> RamPreflight {
    let required_mb = parse_ram_mb(def.ram).unwrap_or(128);
    let available_mb = avail_bytes.map(|b| b / (1024 * 1024));
    let level = match available_mb {
        Some(a) if a < required_mb => RamLevel::Low,
        Some(a) if a < required_mb + 128 => RamLevel::Tight,
        _ => RamLevel::Ok,
    };
    RamPreflight {
        level,
        required_mb,
        available_mb,
    }
}

/// Refuses a deploy that would likely OOM unless `force` is set.
pub fn enforce_ram(def: &TplDef, avail_bytes: Option<u64>, force: bool, lang: &str) -> Result<()> {
    let pf = ram_preflight(def, avail_bytes);
    if pf.level != RamLevel::Low || force {
        return Ok(());
    }
    let avail = pf.available_mb.unwrap_or(0);
    if lang == "en" {
        bail!(
            "Not enough free RAM: ~{avail} MB free, {} needs ~{} MB (OOM risk). Free memory, add Swap, or confirm to deploy anyway.",
            def.name,
            pf.required_mb
        )
    }
    bail!(
        "Không đủ RAM trống: còn ~{avail} MB, {} cần ~{} MB (dễ OOM). Hãy giải phóng bộ nhớ, thêm Swap, hoặc xác nhận để vẫn cài.",
        def.name,
        pf.required_mb
    )
}

#[derive(Debug, Clone, Serialize)]
pub struct QuickDeployResult {
    pub stack: String,
    pub template: String,
    pub container: Option<String>,
    /// Public https URL when a domain was attached, otherwise None.
    pub url: Option<String>,
    pub local_port: u16,
    pub domain_error: Option<String>,
    pub playbook: Option<tiny_core::kb::KbPlaybookView>,
}

async fn find_service_container(
    docker: &DockerService,
    stack: &str,
    service: &str,
) -> Option<String> {
    let list = docker.list(false).await.ok()?;
    list.into_iter()
        .find(|c| c.compose_project.as_deref() == Some(stack) && c.name.contains(service))
        .map(|c| c.name)
}

/// Deploys a catalog app in one step (optionally attaching a domain with SSL).
pub async fn quick_deploy(
    db: &Db,
    docker: &DockerService,
    data_dir: &Path,
    mode: &str,
    req: QuickDeployRequest,
) -> Result<QuickDeployResult> {
    let def =
        find_def(&req.template).ok_or_else(|| anyhow!("Không có template '{}'", req.template))?;
    let stack = match req.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => validate_stack_name(n)?,
        None => def.id.to_string(),
    };
    if stack_exists(data_dir, &stack) {
        bail!("Stack '{stack}' đã tồn tại, hãy chọn tên khác");
    }

    let domain = match req
        .domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(d) => {
            if !def.web {
                bail!(
                    "Ứng dụng '{}' không có giao diện web để gắn domain",
                    def.name
                );
            }
            if mode != "standalone" {
                bail!("Gắn domain chỉ khả dụng ở chế độ Standalone");
            }
            let d = caddy::validate_domain(d)?;
            caddy::check_dns(&d, req.force_dns).await?;
            Some(d)
        }
        None => None,
    };

    let ports = pick_ports(2);
    let ctx = RenderCtx {
        port: ports[0],
        port2: ports[1],
        url: match &domain {
            Some(d) => format!("https://{d}"),
            None => format!("http://localhost:{}", ports[0]),
        },
        https: domain.is_some(),
    };
    let (compose_yml, env_text) = render(def, &ctx)?;
    deploy_stack(
        data_dir,
        DeployStackRequest {
            name: stack.clone(),
            compose_yml,
            env_text,
        },
    )
    .await?;

    // Wait (up to ~30s) for the service container to appear.
    let mut container = None;
    for _ in 0..30 {
        container = find_service_container(docker, &stack, def.service).await;
        if container.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    let mut url = None;
    let mut domain_error = None;
    if let Some(d) = &domain {
        match &container {
            Some(c) => {
                match caddy::add_domain(caddy::DEFAULT_ADMIN_URL, db, docker, d, c, def.port, true)
                    .await
                {
                    Ok(rec) => url = Some(format!("https://{}", rec.domain)),
                    Err(e) => domain_error = Some(e.to_string()),
                }
            }
            None => domain_error = Some("Container chưa sẵn sàng để gắn domain".into()),
        }
    }

    let playbook = tiny_core::kb::playbook_view(def.id, req.lang.as_deref().unwrap_or("vi"));

    Ok(QuickDeployResult {
        stack,
        template: def.id.to_string(),
        container,
        url,
        local_port: ports[0],
        domain_error,
        playbook,
    })
}

// ---- Source-to-HTTPS deploy (MCP / Agent) ----

const MAX_SOURCE_FILES: usize = 200;
const MAX_SOURCE_INLINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_SOURCE_ARCHIVE_BYTES: usize = 32 * 1024 * 1024;
const MAX_SOURCE_ARCHIVE_B64_BYTES: usize = 45 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
pub struct SourceFile {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeploySourceRequest {
    pub name: String,
    #[serde(default)]
    pub files: Vec<SourceFile>,
    #[serde(default)]
    pub archive_base64: Option<String>,
    #[serde(default)]
    pub compose_yml: Option<String>,
    #[serde(default)]
    pub env_text: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub mem_limit: Option<String>,
    #[serde(default)]
    pub volume_mount: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub force_dns: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeploySourceResult {
    pub stack: String,
    pub container: Option<String>,
    pub url: Option<String>,
    pub local_port: u16,
    pub domain_error: Option<String>,
    pub warnings: Vec<String>,
    pub stateless: bool,
    pub output: String,
}

/// Validates a relative source path to block traversal, drive prefixes, and special segments.
pub fn validate_rel_source_path(raw: &str) -> Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 180 {
        bail!("Đường dẫn file mã nguồn trống hoặc quá dài");
    }
    if trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || trimmed.contains(':')
        || trimmed.contains('\0')
    {
        bail!("Đường dẫn mã nguồn không hợp lệ: '{trimmed}'");
    }
    let clean = trimmed.strip_prefix("./").unwrap_or(trimmed);
    let mut pb = PathBuf::new();
    for seg in clean.split(['/', '\\']) {
        if seg.is_empty() || seg == "." || seg == ".." {
            bail!("Đường dẫn mã nguồn không an toàn: '{trimmed}'");
        }
        pb.push(seg);
    }
    if pb.as_os_str().is_empty() {
        bail!("Đường dẫn mã nguồn không hợp lệ");
    }
    Ok(pb)
}

/// Verifies a `.tar.gz` source bundle has no ZipSlip paths and no symlinks/hardlinks/devices.
pub async fn verify_source_tar_safe(archive: &Path) -> Result<()> {
    let verbose = Command::new("tar")
        .arg("-tvzf")
        .arg(archive)
        .output()
        .await
        .context("không chạy được `tar -tvzf`")?;
    if !verbose.status.success() {
        bail!("File mã nguồn không phải định dạng .tar.gz hợp lệ");
    }
    for line in String::from_utf8_lossy(&verbose.stdout).lines() {
        let t = line.trim_start();
        if let Some(ftype) = t.chars().next() {
            if matches!(ftype, 'l' | 'h' | 'b' | 'c' | 'p') {
                bail!("Từ chối gói mã nguồn chứa symlink/hardlink hoặc device node");
            }
        }
    }

    let list = Command::new("tar")
        .arg("-tzf")
        .arg(archive)
        .output()
        .await
        .context("không chạy được `tar -tzf`")?;
    if !list.status.success() {
        bail!("Không đọc được danh sách file trong .tar.gz");
    }
    let mut count = 0usize;
    for entry in String::from_utf8_lossy(&list.stdout).lines() {
        let mut clean = entry.trim();
        clean = clean.strip_prefix("./").unwrap_or(clean);
        clean = clean.trim_end_matches('/');
        if clean.is_empty() || clean == "." {
            continue;
        }
        let _ = validate_rel_source_path(clean)?;
        count += 1;
    }
    if count == 0 {
        bail!("Gói mã nguồn .tar.gz trống");
    }
    Ok(())
}

pub async fn deploy_source(
    db: &Db,
    docker: &DockerService,
    data_dir: &Path,
    mode: &str,
    req: DeploySourceRequest,
) -> Result<DeploySourceResult> {
    let stack = validate_stack_name(&req.name)?;
    let has_b64 = req
        .archive_base64
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());
    if req.files.is_empty() && !has_b64 {
        bail!("Cần truyền danh sách `files` hoặc `archive_base64` (.tar.gz) chứa mã nguồn");
    }
    if req.files.len() > MAX_SOURCE_FILES {
        bail!("Tối đa {MAX_SOURCE_FILES} file khi gửi inline; với dự án lớn hãy dùng `archive_base64`");
    }

    let internal_port = req.port.unwrap_or(3000);
    if internal_port == 0 {
        bail!("Cổng container không hợp lệ (1–65535)");
    }
    let mem_limit = validate_mem_limit(req.mem_limit.as_deref().unwrap_or("384m"))?;
    let env_text = req.env_text.clone().unwrap_or_default();
    if env_text.len() > MAX_ENV_BYTES {
        bail!("Nội dung .env quá lớn");
    }
    let vol_mount = match req
        .volume_mount
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(m) => {
            if !m.starts_with('/') || m == "/" || m.contains("..") || m.contains(':') {
                bail!("Đường dẫn `volume_mount` không hợp lệ (vd: /app/data)");
            }
            Some(m.to_string())
        }
        None => None,
    };

    let domain = match req
        .domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(d) => {
            if mode != "standalone" {
                bail!("Gắn domain tự động chỉ khả dụng ở chế độ Standalone");
            }
            let d = caddy::validate_domain(d)?;
            caddy::check_dns(&d, req.force_dns).await?;
            Some(d)
        }
        None => None,
    };

    let dir = stack_dir(data_dir, &stack)?;
    std::fs::create_dir_all(&dir)?;
    set_mode(&dir, 0o700).ok();
    if dir.join("compose.yml").is_file() {
        let digests = docker.stack_image_digests(&stack).await;
        snapshot_prev(&dir, Some(&digests));
    }

    let rand_hex = auth::hex(&auth::random_bytes::<6>()?);
    let staging = dir.join(format!(".src-tmp-{rand_hex}"));
    let tmp_tar = dir.join(format!(".src-{rand_hex}.tar.gz"));
    std::fs::create_dir_all(&staging)?;
    set_mode(&staging, 0o700).ok();

    let stage_res: Result<()> = async {
        if let Some(b64) = req
            .archive_base64
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if b64.len() > MAX_SOURCE_ARCHIVE_B64_BYTES {
                bail!("Gói archive_base64 vượt quá giới hạn 32 MiB");
            }
            let bytes = tiny_core::base64::decode(b64).map_err(|e| anyhow!(e))?;
            if bytes.len() > MAX_SOURCE_ARCHIVE_BYTES {
                bail!("Gói mã nguồn sau giải mã vượt quá 32 MiB");
            }
            std::fs::write(&tmp_tar, &bytes)?;
            verify_source_tar_safe(&tmp_tar).await?;
            let ext = Command::new("tar")
                .arg("-xzf")
                .arg(&tmp_tar)
                .args(["--no-same-owner", "--no-same-permissions", "-C"])
                .arg(&staging)
                .output()
                .await
                .context("không giải nén được mã nguồn bằng tar")?;
            if !ext.status.success() {
                bail!(
                    "Giải nén mã nguồn thất bại: {}",
                    String::from_utf8_lossy(&ext.stderr).trim()
                );
            }
        }

        let mut total_bytes = 0usize;
        for f in &req.files {
            if f.path.trim().ends_with('/') || f.path.trim().ends_with('\\') {
                bail!("Đường dẫn file không hợp lệ: '{}'", f.path);
            }
            total_bytes += f.content.len();
            if total_bytes > MAX_SOURCE_INLINE_BYTES {
                bail!("Tổng kích thước các file inline vượt quá 8 MiB");
            }
            let rel = validate_rel_source_path(&f.path)?;
            let dest = staging.join(&rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&dest, f.content.as_bytes())?;
        }
        Ok(())
    }
    .await;

    let _ = std::fs::remove_file(&tmp_tar);
    if let Err(e) = stage_res {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }

    let src_dir = dir.join("src");
    if src_dir.exists() {
        let _ = std::fs::remove_dir_all(&src_dir);
    }
    if let Err(e) = std::fs::rename(&staging, &src_dir) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e.into());
    }

    let local_port = pick_ports(1)[0];
    let compose_yml = if let Some(raw_yaml) = req
        .compose_yml
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if raw_yaml.len() > MAX_COMPOSE_BYTES {
            bail!("Nội dung compose_yml quá lớn");
        }
        let replaced = raw_yaml.replace("{{PORT}}", &local_port.to_string());
        tiny_core::compose::harden_compose(&replaced)
    } else {
        if !src_dir.join("Dockerfile").is_file() && !src_dir.join("dockerfile").is_file() {
            bail!("Thiếu `Dockerfile` trong mã nguồn (hãy gửi kèm `Dockerfile` hoặc truyền `compose_yml`)");
        }
        let vol_name = format!("{}_data", stack.replace('-', "_"));
        let env_block = if env_text.trim().is_empty() {
            String::new()
        } else {
            "    env_file:\n      - .env\n".to_string()
        };
        let (svc_vol, top_vol) = match &vol_mount {
            Some(m) => (
                format!("    volumes:\n      - {vol_name}:{m}\n"),
                format!("volumes:\n  {vol_name}:\n"),
            ),
            None => (String::new(), String::new()),
        };
        format!(
            "services:\n\
  app:\n\
    build: ./src\n\
    image: tinypanel-{stack}:latest\n\
    restart: unless-stopped\n\
    mem_limit: {mem_limit}\n\
    pids_limit: 200\n\
    cap_drop:\n\
      - NET_RAW\n\
    security_opt:\n\
      - no-new-privileges:true\n\
    ports:\n\
      - \"127.0.0.1:{local_port}:{internal_port}\"\n\
{env_block}{svc_vol}{top_vol}"
        )
    };

    let sec = tiny_core::compose::inspect_compose_security(&compose_yml);
    if !sec.blockers.is_empty() {
        bail!(
            "Chặn cấu hình không an toàn:\n- {}",
            sec.blockers.join("\n- ")
        );
    }

    std::fs::write(dir.join("compose.yml"), &compose_yml)?;
    let env_path = dir.join(".env");
    std::fs::write(&env_path, &env_text)?;
    set_mode(&env_path, 0o600).ok();

    let out = Command::new("docker")
        .args([
            "compose",
            "-f",
            "compose.yml",
            "-p",
            &stack,
            "up",
            "-d",
            "--build",
            "--remove-orphans",
        ])
        .current_dir(&dir)
        .output()
        .await
        .context("không chạy được `docker compose up --build`")?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();

    if !out.status.success() {
        return Err(anyhow!("Build & deploy '{stack}' thất bại:\n{combined}"));
    }

    let mut container = None;
    for _ in 0..20 {
        container = docker.list(false).await.ok().and_then(|list| {
            list.into_iter()
                .find(|c| c.compose_project.as_deref() == Some(stack.as_str()) && c.is_running())
                .map(|c| c.name)
        });
        if container.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    let mut url = None;
    let mut domain_error = None;
    if let Some(d) = &domain {
        match &container {
            Some(c) => {
                match caddy::add_domain(
                    caddy::DEFAULT_ADMIN_URL,
                    db,
                    docker,
                    d,
                    c,
                    internal_port,
                    true,
                )
                .await
                {
                    Ok(rec) => url = Some(format!("https://{}", rec.domain)),
                    Err(e) => domain_error = Some(e.to_string()),
                }
            }
            None => domain_error = Some("Container chưa chạy để gắn domain".into()),
        }
    }

    Ok(DeploySourceResult {
        stack,
        container,
        url,
        local_port,
        domain_error,
        warnings: sec.warnings,
        stateless: sec.stateless,
        output: combined,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_name_validation_blocks_traversal() {
        assert_eq!(validate_stack_name("My_App-1").unwrap(), "my_app-1");
        for bad in ["", "../etc", "a/b", "-bad", "a b", &"a".repeat(49)] {
            assert!(validate_stack_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn source_rel_path_blocks_traversal_and_absolute() {
        assert_eq!(
            validate_rel_source_path("./src/server.js").unwrap(),
            PathBuf::from("src").join("server.js")
        );
        assert_eq!(
            validate_rel_source_path("Dockerfile").unwrap(),
            PathBuf::from("Dockerfile")
        );
        for bad in ["", "/etc/passwd", "../secret", "a/../b", "C:\\x", "a\0b"] {
            assert!(validate_rel_source_path(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn catalog_is_consistent() {
        assert!(DEFS.len() >= 15);
        let mut ids: Vec<&str> = DEFS.iter().map(|d| d.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), DEFS.len(), "duplicate template ids");

        let ctx = RenderCtx {
            port: 18080,
            port2: 18081,
            url: "https://app.example.com".into(),
            https: true,
        };
        for d in DEFS {
            assert!(
                ["website", "automation", "tools", "dev", "database"].contains(&d.category),
                "{}",
                d.id
            );
            let (compose, env) = render(d, &ctx).unwrap();
            assert!(compose.contains("services:"), "{}", d.id);
            assert!(
                !compose.contains("{{") && !env.contains("{{"),
                "{} leftover placeholder",
                d.id
            );
            assert!(
                compose.contains(&format!("\n  {}:\n", d.service)),
                "{} missing service {}",
                d.id,
                d.service
            );
            assert!(compose.contains("mem_limit"), "{} must cap RAM", d.id);
            let rep = tiny_core::compose::inspect_compose_security(&compose);
            assert!(
                rep.blockers.is_empty() && rep.warnings.is_empty() && !rep.stateless,
                "{} security check failed: {rep:?}",
                d.id
            );
            assert_eq!(d.web, !(d.category == "database"), "{}", d.id);
            assert!(validate_stack_name(d.id).is_ok(), "{}", d.id);
        }
    }

    #[test]
    fn catalog_images_are_pinned() {
        for d in DEFS {
            for image in d
                .compose
                .lines()
                .filter_map(|l| l.trim().strip_prefix("image: "))
            {
                let tag = image.rsplit_once(':').map_or("", |(_, t)| t);
                assert!(
                    !tag.is_empty()
                        && !tag.contains('/')
                        && !tag.contains("latest")
                        && !tag.contains("stable"),
                    "{}: floating image tag '{image}'",
                    d.id
                );
            }
        }
    }

    #[test]
    fn databases_only_bind_localhost() {
        let ctx = RenderCtx {
            port: 18080,
            port2: 18081,
            url: "http://localhost:18080".into(),
            https: false,
        };
        for d in DEFS.iter().filter(|d| d.category == "database") {
            let (compose, _) = render(d, &ctx).unwrap();
            assert!(compose.contains("\"127.0.0.1:18080:"), "{}", d.id);
        }
    }

    #[test]
    fn render_generates_distinct_secrets() {
        let d = find_def("wordpress").unwrap();
        let ctx = RenderCtx {
            port: 1,
            port2: 2,
            url: String::new(),
            https: false,
        };
        let (_, env1) = render(d, &ctx).unwrap();
        let (_, env2) = render(d, &ctx).unwrap();
        assert_ne!(env1, env2);
    }

    #[test]
    fn picks_distinct_ports() {
        let p = pick_ports(2);
        assert_eq!(p.len(), 2);
        assert_ne!(p[0], p[1]);
    }

    #[test]
    fn ram_preflight_levels_and_enforcement() {
        const MB: u64 = 1024 * 1024;
        let d = find_def("n8n").unwrap(); // needs 512 MB
        assert_eq!(parse_ram_mb(d.ram), Some(512));
        assert_eq!(ram_preflight(d, Some(100 * MB)).level, RamLevel::Low);
        assert_eq!(ram_preflight(d, Some(600 * MB)).level, RamLevel::Tight);
        assert_eq!(ram_preflight(d, Some(1024 * MB)).level, RamLevel::Ok);
        // Unknown RAM never blocks.
        assert_eq!(ram_preflight(d, None).level, RamLevel::Ok);

        let err = enforce_ram(d, Some(100 * MB), false, "en").unwrap_err();
        assert!(err.to_string().contains("Not enough free RAM"));
        assert!(enforce_ram(d, Some(100 * MB), false, "vi")
            .unwrap_err()
            .to_string()
            .contains("Không đủ RAM"));
        // Force and healthy hosts pass.
        assert!(enforce_ram(d, Some(100 * MB), true, "en").is_ok());
        assert!(enforce_ram(d, Some(1024 * MB), false, "en").is_ok());
        assert!(enforce_ram(d, None, false, "en").is_ok());
    }
}
