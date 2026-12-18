//! 1-Click streaming stack backup & restore.
//!
//! Security:
//! - Archive names restricted to `[a-z0-9][a-z0-9_.-]{0,95}\.tar\.gz`.
//! - Paths checked with `canonicalize()` + `starts_with(backups_root)`.
//! - No `sh -c`: invokes `tar` and `docker run --rm --network none` with explicit argv.
//! - Uploaded/restored archives have entries checked against path traversal and
//!   `compose.yml` verified via [`tiny_core::compose::inspect_compose_security`].

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::auth;
use crate::docker::DockerService;
use crate::stacks;
use crate::store::{now_unix, set_mode};

const BACKUPS_DIR: &str = "backups";
pub const MAX_BACKUP_UPLOAD_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRecord {
    pub stack: String,
    pub filename: String,
    pub size_bytes: u64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupManifest {
    stack: String,
    created_at: i64,
    volumes: Vec<String>,
}

pub fn validate_archive_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    let ok = name.ends_with(".tar.gz")
        && name.len() >= 8
        && name.len() <= 104
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'));
    if !ok {
        bail!(
            "Tên file backup không hợp lệ (chỉ dùng chữ thường, số, '.', '-', '_' và đuôi .tar.gz)"
        );
    }
    Ok(name.to_string())
}

pub fn backups_root(data_dir: &Path) -> Result<PathBuf> {
    let dir = data_dir.join(BACKUPS_DIR);
    std::fs::create_dir_all(&dir)?;
    set_mode(&dir, 0o700).ok();
    dir.canonicalize()
        .with_context(|| format!("không truy cập được {}", dir.display()))
}

fn stack_backup_dir(data_dir: &Path, stack: &str) -> Result<PathBuf> {
    let valid_stack = stacks::validate_stack_name(stack)?;
    let root = backups_root(data_dir)?;
    let dir = root.join(&valid_stack);
    std::fs::create_dir_all(&dir)?;
    set_mode(&dir, 0o700).ok();
    let canon = dir
        .canonicalize()
        .with_context(|| format!("không truy cập được {}", dir.display()))?;
    if !canon.starts_with(&root) || canon == root {
        bail!("Đường dẫn backup không hợp lệ");
    }
    Ok(canon)
}

pub fn backup_file_path(data_dir: &Path, stack: &str, filename: &str) -> Result<PathBuf> {
    let valid_file = validate_archive_name(filename)?;
    let dir = stack_backup_dir(data_dir, stack)?;
    let path = dir.join(&valid_file);
    if !path.starts_with(&dir) {
        bail!("Đường dẫn file backup không hợp lệ");
    }
    Ok(path)
}

pub fn list_backups(data_dir: &Path) -> Result<Vec<BackupRecord>> {
    let root = backups_root(data_dir)?;
    let mut out = Vec::new();
    for stack_entry in std::fs::read_dir(&root)? {
        let stack_entry = stack_entry?;
        if !stack_entry.file_type()?.is_dir() {
            continue;
        }
        let stack = stack_entry.file_name().to_string_lossy().into_owned();
        if stacks::validate_stack_name(&stack).is_err() {
            continue;
        }
        for file_entry in std::fs::read_dir(stack_entry.path())? {
            let file_entry = file_entry?;
            if !file_entry.file_type()?.is_file() {
                continue;
            }
            let filename = file_entry.file_name().to_string_lossy().into_owned();
            if validate_archive_name(&filename).is_err() {
                continue;
            }
            let meta = file_entry.metadata()?;
            let created_at = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push(BackupRecord {
                stack: stack.clone(),
                filename,
                size_bytes: meta.len(),
                created_at,
            });
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    Ok(out)
}

pub fn delete_backup(data_dir: &Path, stack: &str, filename: &str) -> Result<bool> {
    let path = backup_file_path(data_dir, stack, filename)?;
    if !path.is_file() {
        return Ok(false);
    }
    std::fs::remove_file(path)?;
    Ok(true)
}

async fn dump_volumes(vols_dir: &Path, volumes: &[String]) -> Result<()> {
    for vol in volumes {
        let out = Command::new("docker")
            .args([
                "run",
                "--rm",
                "--network",
                "none",
                "-v",
                &format!("{vol}:/vol:ro"),
                "-v",
                &format!("{}:/out", vols_dir.display()),
                "alpine:3.20",
                "tar",
                "-czf",
                &format!("/out/{vol}.tar.gz"),
                "-C",
                "/vol",
                ".",
            ])
            .output()
            .await
            .with_context(|| format!("không dump được volume '{vol}'"))?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr);
            bail!("Backup volume '{vol}' thất bại: {}", msg.trim());
        }
    }
    Ok(())
}

pub async fn create_backup(
    data_dir: &Path,
    docker: &DockerService,
    stack: &str,
) -> Result<BackupRecord> {
    let stack = stacks::validate_stack_name(stack)?;
    let src_dir = stacks::stack_dir_for(data_dir, &stack)?;
    let compose_src = src_dir.join("compose.yml");
    if !compose_src.is_file() {
        bail!("Không tìm thấy stack '{stack}'");
    }

    let root = backups_root(data_dir)?;
    let rand = auth::hex(&auth::random_bytes::<6>()?);
    let work_dir = root.join(format!(".work-{rand}"));
    std::fs::create_dir_all(work_dir.join("stack"))?;
    std::fs::create_dir_all(work_dir.join("volumes"))?;
    set_mode(&work_dir, 0o700).ok();

    let res = create_backup_inner(data_dir, docker, &stack, &src_dir, &work_dir).await;
    let _ = std::fs::remove_dir_all(&work_dir);
    res
}

async fn create_backup_inner(
    data_dir: &Path,
    docker: &DockerService,
    stack: &str,
    src_dir: &Path,
    work_dir: &Path,
) -> Result<BackupRecord> {
    std::fs::copy(
        src_dir.join("compose.yml"),
        work_dir.join("stack").join("compose.yml"),
    )?;
    let env_src = src_dir.join(".env");
    if env_src.is_file() {
        let env_dst = work_dir.join("stack").join(".env");
        std::fs::copy(&env_src, &env_dst)?;
        set_mode(&env_dst, 0o600).ok();
    }

    // Never fall back to "no volumes": that would report success for a backup without data.
    let volumes = docker
        .stack_volumes(stack)
        .await
        .map_err(|e| anyhow!("Không đọc được danh sách volume của stack '{stack}': {e}"))?;
    if !volumes.is_empty() {
        let paused = docker.pause_stack(stack).await;
        let dump_res = dump_volumes(&work_dir.join("volumes"), &volumes).await;
        docker.unpause_containers(&paused).await;
        dump_res?;
    }

    let ts = now_unix();
    let manifest = BackupManifest {
        stack: stack.to_string(),
        created_at: ts,
        volumes,
    };
    std::fs::write(
        work_dir.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;

    let filename = format!("{stack}-{ts}.tar.gz");
    let dest = backup_file_path(data_dir, stack, &filename)?;
    let dest_str = dest
        .to_str()
        .ok_or_else(|| anyhow!("Đường dẫn backup không hợp lệ"))?;

    let out = Command::new("tar")
        .args(["-czf", dest_str, "-C"])
        .arg(work_dir)
        .arg(".")
        .output()
        .await
        .context("không chạy được lệnh tar")?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        bail!("Nén file backup thất bại: {}", msg.trim());
    }
    set_mode(&dest, 0o600).ok();
    let size_bytes = std::fs::metadata(&dest)?.len();

    Ok(BackupRecord {
        stack: stack.to_string(),
        filename,
        size_bytes,
        created_at: ts,
    })
}

/// Checks archive entries via `tar -tzf` to prevent ZipSlip / path traversal.
pub async fn verify_archive_safe(archive: &Path) -> Result<()> {
    let out = Command::new("tar")
        .arg("-tzf")
        .arg(archive)
        .output()
        .await
        .context("không đọc được file .tar.gz")?;
    if !out.status.success() {
        bail!("File không phải định dạng .tar.gz hợp lệ");
    }
    let listing = String::from_utf8_lossy(&out.stdout);
    let mut has_compose = false;
    for entry in listing.lines() {
        let clean = entry.trim().trim_start_matches("./");
        if clean.is_empty() || clean == "." {
            continue;
        }
        if clean.starts_with('/') || clean.starts_with('\\') || clean.split('/').any(|s| s == "..")
        {
            bail!("File backup chứa đường dẫn không an toàn: {clean}");
        }
        if clean == "stack/compose.yml" || clean == "compose.yml" {
            has_compose = true;
        }
    }
    if !has_compose {
        bail!("File backup thiếu stack/compose.yml");
    }
    Ok(())
}

pub async fn restore_backup(
    data_dir: &Path,
    docker: &DockerService,
    stack: &str,
    filename: &str,
) -> Result<String> {
    let stack = stacks::validate_stack_name(stack)?;
    let archive = backup_file_path(data_dir, &stack, filename)?;
    if !archive.is_file() {
        bail!("Không tìm thấy bản backup '{filename}'");
    }
    verify_archive_safe(&archive).await?;

    let root = backups_root(data_dir)?;
    let rand = auth::hex(&auth::random_bytes::<6>()?);
    let work_dir = root.join(format!(".restore-{rand}"));
    std::fs::create_dir_all(&work_dir)?;
    set_mode(&work_dir, 0o700).ok();

    let res = restore_backup_inner(data_dir, docker, &stack, &archive, &work_dir).await;
    let _ = std::fs::remove_dir_all(&work_dir);
    res
}

async fn restore_backup_inner(
    data_dir: &Path,
    docker: &DockerService,
    stack: &str,
    archive: &Path,
    work_dir: &Path,
) -> Result<String> {
    let out = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(work_dir)
        .output()
        .await
        .context("không giải nén được file backup")?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        bail!("Giải nén backup thất bại: {}", msg.trim());
    }

    let compose_path = if work_dir.join("stack").join("compose.yml").is_file() {
        work_dir.join("stack").join("compose.yml")
    } else {
        work_dir.join("compose.yml")
    };
    let compose_yml = std::fs::read_to_string(&compose_path)?;
    let sec = tiny_core::compose::inspect_compose_security(&compose_yml);
    if !sec.blockers.is_empty() {
        bail!(
            "Chặn khôi phục vì compose.yml chứa cấu hình nguy hiểm:\n- {}",
            sec.blockers.join("\n- ")
        );
    }

    let env_path = if work_dir.join("stack").join(".env").is_file() {
        Some(work_dir.join("stack").join(".env"))
    } else if work_dir.join(".env").is_file() {
        Some(work_dir.join(".env"))
    } else {
        None
    };
    let env_text = env_path
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();

    // Decide which volumes to restore BEFORE stopping anything. Volume names come from the
    // archive (possibly uploaded), so each must belong to this stack: never overwrite another
    // stack's volume.
    let vols_dir = work_dir.join("volumes");
    let mut restore_vols: Vec<(String, String)> = Vec::new();
    if vols_dir.is_dir() {
        let existing = docker
            .volume_projects()
            .await
            .map_err(|e| anyhow!("Không đọc được danh sách volume: {e}"))?;
        for entry in std::fs::read_dir(&vols_dir)? {
            let fname = entry?.file_name().to_string_lossy().into_owned();
            if validate_archive_name(&fname).is_err() {
                continue;
            }
            let vol = fname.trim_end_matches(".tar.gz").to_string();
            if crate::docker::validate_ref(&vol).is_err() {
                continue;
            }
            let project = existing.get(&vol).cloned().flatten();
            if !crate::docker::volume_belongs_to_stack(&vol, project.as_deref(), stack) {
                bail!(
                    "Chặn khôi phục: volume '{vol}' trong file backup không thuộc stack '{stack}'"
                );
            }
            restore_vols.push((vol, fname));
        }
    }

    // Stop current stack cleanly (without -v) before restoring volumes.
    if stacks::stack_exists(data_dir, stack) {
        let dir = stacks::stack_dir_for(data_dir, stack)?;
        let _ = Command::new("docker")
            .args(["compose", "-f", "compose.yml", "-p", stack, "down"])
            .current_dir(&dir)
            .output()
            .await;
    }

    {
        for (vol, fname) in &restore_vols {
            let vol = vol.as_str();
            let _ = Command::new("docker")
                .args(["volume", "create", vol])
                .output()
                .await;
            let restore_out = Command::new("docker")
                .args([
                    "run",
                    "--rm",
                    "--network",
                    "none",
                    "-v",
                    &format!("{vol}:/vol"),
                    "-v",
                    &format!("{}:/in:ro", vols_dir.display()),
                    "alpine:3.20",
                    "tar",
                    "-xzf",
                    &format!("/in/{fname}"),
                    "-C",
                    "/vol",
                ])
                .output()
                .await
                .with_context(|| format!("không khôi phục được volume '{vol}'"))?;
            if !restore_out.status.success() {
                let msg = String::from_utf8_lossy(&restore_out.stderr);
                bail!("Khôi phục volume '{vol}' thất bại: {}", msg.trim());
            }
        }
    }

    stacks::deploy_stack(
        data_dir,
        stacks::DeployStackRequest {
            name: stack.to_string(),
            compose_yml,
            env_text,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_name_validation() {
        assert!(validate_archive_name("wordpress-1700000000.tar.gz").is_ok());
        for bad in [
            "",
            "../x.tar.gz",
            "a/b.tar.gz",
            "WordPress.tar.gz",
            "bad.zip",
            ".tar.gz",
        ] {
            assert!(validate_archive_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn backup_path_is_confined_to_stack_dir() {
        let base = std::env::temp_dir().join(format!("tiny-bak-test-{}", std::process::id()));
        let p = backup_file_path(&base, "wp", "wp-1.tar.gz").unwrap();
        assert!(p.ends_with("wp-1.tar.gz"));
        assert!(backup_file_path(&base, "../etc", "wp-1.tar.gz").is_err());
        assert!(backup_file_path(&base, "wp", "../x.tar.gz").is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
