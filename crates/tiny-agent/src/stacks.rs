//! Compose stacks & 1-click app templates.
//!
//! Security:
//! - Stack names restricted to `[a-z0-9][a-z0-9_-]{0,47}`.
//! - All file paths verified with `canonicalize()` + `starts_with(stacks_root)`.
//! - Calls `docker compose` directly with argument array (no `sh -c`).
//! - Removing a stack runs `docker compose down` WITHOUT `-v` (never deletes volumes).

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::auth;
use crate::store::set_mode;

const STACKS_DIR: &str = "stacks";
const MAX_COMPOSE_BYTES: usize = 256 * 1024;
const MAX_ENV_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct AppTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub default_port: u16,
    pub ram_hint: &'static str,
    pub compose_yml: String,
    pub env_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StackInfo {
    pub name: String,
    pub compose_yml: String,
    pub env_text: String,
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

pub fn templates() -> Vec<AppTemplate> {
    let pw = || auth::generate_password().unwrap_or_else(|_| "ChangeMe123456".into());
    vec![
        AppTemplate {
            id: "nginx",
            name: "Nginx Web Mẫu",
            description: "Web tĩnh nhẹ để test Domain + SSL ngay lập tức",
            default_port: 80,
            ram_hint: "64 MB",
            compose_yml: "\
services:
  web:
    image: nginx:alpine
    restart: unless-stopped
    mem_limit: 64m
    ports:
      - \"127.0.0.1:8080:80\"
"
            .into(),
            env_text: String::new(),
        },
        AppTemplate {
            id: "n8n",
            name: "n8n Tự động hoá",
            description: "Workflow automation phổ biến (gợi ý VPS ≥ 1GB + Swap)",
            default_port: 5678,
            ram_hint: "384 MB",
            compose_yml: "\
services:
  n8n:
    image: docker.n8n.io/n8nio/n8n:latest
    restart: unless-stopped
    mem_limit: 384m
    ports:
      - \"127.0.0.1:5678:5678\"
    environment:
      - GENERIC_TIMEZONE=Asia/Ho_Chi_Minh
      - TZ=Asia/Ho_Chi_Minh
    volumes:
      - n8n_data:/home/node/.n8n
volumes:
  n8n_data:
"
            .into(),
            env_text: String::new(),
        },
        AppTemplate {
            id: "uptime-kuma",
            name: "Uptime Kuma",
            description: "Theo dõi uptime website & dịch vụ, giao diện đẹp",
            default_port: 3001,
            ram_hint: "192 MB",
            compose_yml: "\
services:
  uptime-kuma:
    image: louislam/uptime-kuma:1
    restart: unless-stopped
    mem_limit: 192m
    ports:
      - \"127.0.0.1:3001:3001\"
    volumes:
      - kuma_data:/app/data
volumes:
  kuma_data:
"
            .into(),
            env_text: String::new(),
        },
        AppTemplate {
            id: "wordpress",
            name: "WordPress + MariaDB",
            description: "Blog / website WordPress kèm database riêng",
            default_port: 80,
            ram_hint: "512 MB",
            compose_yml: "\
services:
  db:
    image: mariadb:11
    restart: unless-stopped
    mem_limit: 256m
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
    depends_on:
      - db
    ports:
      - \"127.0.0.1:8081:80\"
    environment:
      WORDPRESS_DB_HOST: db
      WORDPRESS_DB_USER: wp
      WORDPRESS_DB_PASSWORD: ${DB_PASSWORD}
      WORDPRESS_DB_NAME: wordpress
    volumes:
      - wp_html:/var/www/html
volumes:
  wp_db:
  wp_html:
"
            .into(),
            env_text: format!("DB_ROOT_PASSWORD={}\nDB_PASSWORD={}\n", pw(), pw()),
        },
        AppTemplate {
            id: "postgres",
            name: "PostgreSQL 16",
            description: "Database Postgres chỉ mở nội bộ 127.0.0.1:5432",
            default_port: 5432,
            ram_hint: "256 MB",
            compose_yml: "\
services:
  postgres:
    image: postgres:16-alpine
    restart: unless-stopped
    mem_limit: 256m
    ports:
      - \"127.0.0.1:5432:5432\"
    environment:
      POSTGRES_PASSWORD: ${POSTGRES_PASSWORD}
    volumes:
      - pg_data:/var/lib/postgresql/data
volumes:
  pg_data:
"
            .into(),
            env_text: format!("POSTGRES_PASSWORD={}\n", pw()),
        },
        AppTemplate {
            id: "redis",
            name: "Redis 7",
            description: "Cache / Queue nhẹ chỉ mở nội bộ 127.0.0.1:6379",
            default_port: 6379,
            ram_hint: "128 MB",
            compose_yml: "\
services:
  redis:
    image: redis:7-alpine
    restart: unless-stopped
    mem_limit: 128m
    ports:
      - \"127.0.0.1:6379:6379\"
    volumes:
      - redis_data:/data
volumes:
  redis_data:
"
            .into(),
            env_text: String::new(),
        },
    ]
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
        out.push(StackInfo {
            name,
            compose_yml,
            env_text,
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

    let dir = stack_dir(data_dir, &name)?;
    std::fs::create_dir_all(&dir)?;
    set_mode(&dir, 0o700).ok();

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
    fn templates_are_non_empty() {
        let list = templates();
        assert!(list.len() >= 5);
        assert!(list.iter().all(|t| t.compose_yml.contains("services:")));
    }
}
