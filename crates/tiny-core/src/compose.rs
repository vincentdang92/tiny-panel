//! Pure `docker run` -> `docker-compose.yml` converter (no I/O).

use std::fmt::Write;

/// Parsed fields from a `docker run` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedRun {
    pub service_name: String,
    pub compose_yml: String,
}

/// Splits a shell-like command (handling quotes and `\` line continuations).
pub fn split_args(input: &str) -> Result<Vec<String>, String> {
    let cleaned = input.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = cleaned.chars().peekable();

    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == '\\' && q == '"' {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    in_token = true;
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                        in_token = true;
                    }
                }
                c if c.is_whitespace() => {
                    if in_token {
                        args.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                }
                _ => {
                    cur.push(c);
                    in_token = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err("Lệnh có dấu ngoặc kép/đơn chưa đóng".into());
    }
    if in_token {
        args.push(cur);
    }
    Ok(args)
}

fn sanitize_name(raw: &str) -> String {
    let s: String = raw
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = s.trim_matches('-');
    if trimmed.is_empty() {
        "app".to_string()
    } else {
        trimmed.chars().take(40).collect()
    }
}

fn yaml_str(s: &str) -> String {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':'))
        && !s.is_empty()
    {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

pub fn docker_run_to_compose(input: &str) -> Result<ConvertedRun, String> {
    let tokens = split_args(input)?;
    let mut i = 0;
    if tokens.get(i).map(String::as_str) == Some("sudo") {
        i += 1;
    }
    if tokens.get(i).map(String::as_str) == Some("docker") {
        i += 1;
    }
    if tokens.get(i).map(String::as_str) == Some("container") {
        i += 1;
    }
    if tokens.get(i).map(String::as_str) == Some("run") {
        i += 1;
    }

    let mut name: Option<String> = None;
    let mut ports: Vec<String> = Vec::new();
    let mut envs: Vec<String> = Vec::new();
    let mut volumes: Vec<String> = Vec::new();
    let mut memory: Option<String> = None;
    let mut restart: Option<String> = None;
    let mut network: Option<String> = None;
    let mut workdir: Option<String> = None;
    let mut entrypoint: Option<String> = None;
    let mut image: Option<String> = None;
    let mut cmd: Vec<String> = Vec::new();

    // Value-taking flags we recognize.
    while i < tokens.len() {
        let tok = &tokens[i];
        if image.is_some() {
            cmd.push(tok.clone());
            i += 1;
            continue;
        }
        if !tok.starts_with('-') {
            image = Some(tok.clone());
            i += 1;
            continue;
        }

        let (flag, inline_val) = match tok.split_once('=') {
            Some((f, v)) => (f, Some(v.to_string())),
            None => (tok.as_str(), None),
        };
        let mut take_val = || -> Result<String, String> {
            if let Some(v) = inline_val.clone() {
                return Ok(v);
            }
            i += 1;
            tokens
                .get(i)
                .cloned()
                .ok_or_else(|| format!("Thiếu giá trị cho cờ {flag}"))
        };

        match flag {
            "-d" | "--detach" | "-i" | "--interactive" | "-t" | "--tty" | "-it" | "-ti"
            | "--rm" | "--init" | "--privileged" => {}
            "--name" => name = Some(take_val()?),
            "-p" | "--publish" => ports.push(take_val()?),
            "-e" | "--env" => envs.push(take_val()?),
            "-v" | "--volume" => volumes.push(take_val()?),
            "-m" | "--memory" => memory = Some(take_val()?),
            "--restart" => restart = Some(take_val()?),
            "--network" | "--net" => network = Some(take_val()?),
            "-w" | "--workdir" => workdir = Some(take_val()?),
            "--entrypoint" => entrypoint = Some(take_val()?),
            "-h" | "--hostname" | "--cpus" | "--user" | "-u" | "--log-driver" => {
                let _ = take_val()?;
            }
            other => {
                // Unknown boolean vs value flag: skip single flag safely.
                let _ = other;
            }
        }
        i += 1;
    }

    let image = image.ok_or_else(|| "Không tìm thấy tên Docker image trong lệnh".to_string())?;
    let fallback_name = image
        .rsplit('/')
        .next()
        .unwrap_or("app")
        .split(':')
        .next()
        .unwrap_or("app");
    let service = sanitize_name(name.as_deref().unwrap_or(fallback_name));

    let mut yml = String::new();
    let _ = writeln!(yml, "services:");
    let _ = writeln!(yml, "  {service}:");
    let _ = writeln!(yml, "    image: {}", yaml_str(&image));
    if let Some(n) = &name {
        let _ = writeln!(yml, "    container_name: {}", yaml_str(n));
    }
    let _ = writeln!(
        yml,
        "    restart: {}",
        restart.as_deref().unwrap_or("unless-stopped")
    );
    if let Some(m) = &memory {
        let _ = writeln!(yml, "    mem_limit: {}", yaml_str(m));
    }
    if let Some(w) = &workdir {
        let _ = writeln!(yml, "    working_dir: {}", yaml_str(w));
    }
    if let Some(ep) = &entrypoint {
        let _ = writeln!(yml, "    entrypoint: {}", yaml_str(ep));
    }
    if !ports.is_empty() {
        let _ = writeln!(yml, "    ports:");
        for p in &ports {
            let _ = writeln!(yml, "      - {}", yaml_str(p));
        }
    }
    if !envs.is_empty() {
        let _ = writeln!(yml, "    environment:");
        for e in &envs {
            let _ = writeln!(yml, "      - {}", yaml_str(e));
        }
    }
    if !volumes.is_empty() {
        let _ = writeln!(yml, "    volumes:");
        for v in &volumes {
            let _ = writeln!(yml, "      - {}", yaml_str(v));
        }
    }
    if let Some(net) = &network {
        let _ = writeln!(yml, "    networks:\n      - {}", yaml_str(net));
        let _ = writeln!(yml, "networks:\n  {net}:\n    external: true");
    }
    if !cmd.is_empty() {
        let joined: Vec<String> = cmd.iter().map(|c| yaml_str(c)).collect();
        let _ = writeln!(yml, "    command: [{}]", joined.join(", "));
    }

    Ok(ConvertedRun {
        service_name: service,
        compose_yml: yml,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_multiline_docker_run() {
        let cmd = r#"
        docker run -d --name n8n \
          -p 127.0.0.1:5678:5678 \
          -e GENERIC_TIMEZONE="Asia/Ho_Chi_Minh" \
          -v n8n_data:/home/node/.n8n \
          --memory=512m \
          docker.n8n.io/n8nio/n8n:latest
        "#;
        let out = docker_run_to_compose(cmd).unwrap();
        assert_eq!(out.service_name, "n8n");
        assert!(out
            .compose_yml
            .contains("image: docker.n8n.io/n8nio/n8n:latest"));
        assert!(out.compose_yml.contains("127.0.0.1:5678:5678"));
        assert!(out.compose_yml.contains("mem_limit: 512m"));
        assert!(out.compose_yml.contains("restart: unless-stopped"));
    }

    #[test]
    fn derives_name_from_image_when_omitted() {
        let out = docker_run_to_compose("docker run -d -p 8080:80 nginx:alpine").unwrap();
        assert_eq!(out.service_name, "nginx");
    }

    #[test]
    fn rejects_missing_image() {
        assert!(docker_run_to_compose("docker run -d").is_err());
    }
}
