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
            let safe_p = bind_port_localhost(p);
            let _ = writeln!(yml, "      - {}", yaml_str(&safe_p));
        }
    }
    if memory.is_none() {
        let _ = writeln!(yml, "    mem_limit: 256m");
    }
    let _ = writeln!(yml, "    pids_limit: 200");
    let _ = writeln!(yml, "    cap_drop:\n      - NET_RAW");
    let _ = writeln!(yml, "    security_opt:\n      - no-new-privileges:true");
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

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct SecurityReport {
    pub blockers: Vec<String>,
    pub warnings: Vec<String>,
    pub stateless: bool,
}

fn strip_quotes(s: &str) -> &str {
    let t = s.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

fn line_indent(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ').count()
}

fn is_public_port_mapping(spec: &str) -> bool {
    let s = strip_quotes(spec);
    if s.is_empty()
        || s.starts_with("127.0.0.1:")
        || s.starts_with("[::1]:")
        || s.starts_with("::1:")
    {
        return false;
    }
    let port_part = s.split('/').next().unwrap_or(s);
    if port_part.starts_with("0.0.0.0:")
        || port_part.starts_with("[::]:")
        || port_part.starts_with(":::")
    {
        return true;
    }
    let parts: Vec<&str> = port_part.split(':').collect();
    parts.len() == 2
        && parts[0].chars().all(|c| c.is_ascii_digit() || c == '-')
        && !parts[0].is_empty()
}

fn bind_port_localhost(spec: &str) -> String {
    let s = strip_quotes(spec);
    if !is_public_port_mapping(s) {
        return s.to_string();
    }
    if let Some(rest) = s
        .strip_prefix("0.0.0.0:")
        .or_else(|| s.strip_prefix("[::]:"))
        .or_else(|| s.strip_prefix(":::"))
    {
        format!("127.0.0.1:{rest}")
    } else {
        format!("127.0.0.1:{s}")
    }
}

fn extract_volume_source(raw: &str) -> Option<String> {
    let s = strip_quotes(raw.trim_start_matches('-').trim());
    if s.is_empty() {
        return None;
    }
    // Short syntax: src:dst[:opts]
    if s.starts_with('/')
        || s.starts_with('~')
        || s.starts_with("./")
        || s.starts_with("../")
        || s == "."
    {
        let src = s.split(':').next().unwrap_or(s).trim();
        return Some(src.to_string());
    }
    None
}

fn is_sensitive_host_path(src: &str) -> bool {
    let p = src.trim().trim_end_matches('/');
    if p.is_empty() {
        return true;
    }
    if p.contains("..") {
        return true;
    }
    if !(p.starts_with('/') || p.starts_with('~')) {
        return false;
    }
    if p == "/" {
        return true;
    }
    const BLOCKED_PREFIXES: &[&str] = &[
        "/etc",
        "/root",
        "/proc",
        "/sys",
        "/boot",
        "/dev",
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/var/run/docker.sock",
        "/run/docker.sock",
        "/var/lib/docker",
        "/var/lib/tinypanel",
        "/home",
        "~/.ssh",
    ];
    BLOCKED_PREFIXES
        .iter()
        .any(|pre| p == *pre || p.starts_with(&format!("{pre}/")))
}

fn is_unsafe_build_context(raw: &str) -> bool {
    let p = strip_quotes(raw);
    if p.is_empty()
        || p.starts_with('/')
        || p.starts_with('\\')
        || p.starts_with('~')
        || p.contains(':')
    {
        return true;
    }
    p.split(['/', '\\']).any(|seg| seg == "..")
}

/// Inspects a `compose.yml` string for container-escape risks and missing resource/network guards.
pub fn inspect_compose_security(compose_yml: &str) -> SecurityReport {
    let mut report = SecurityReport::default();
    let mut in_services = false;
    let mut section: Option<(&'static str, usize)> = None;
    let mut has_mem_limit = false;
    let mut has_pids_limit = false;
    let mut has_no_new_privs = false;
    let mut has_public_port = false;
    let mut has_service_volume = false;

    for raw_line in compose_yml.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line_indent(raw_line);
        if indent == 0 {
            in_services = trimmed == "services:";
            section = None;
            continue;
        }
        if let Some((_, sec_indent)) = section {
            if indent <= sec_indent && !trimmed.starts_with('-') {
                section = None;
            }
        }

        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("privileged:")
            && strip_quotes(trimmed["privileged:".len()..].trim()).eq_ignore_ascii_case("true")
        {
            report
                .blockers
                .push("Cấm `privileged: true` (cho phép chiếm toàn quyền máy chủ).".into());
        }
        for key in ["network_mode:", "pid:", "ipc:", "userns_mode:"] {
            if lower.starts_with(key) {
                let val = strip_quotes(trimmed[key.len()..].trim()).to_ascii_lowercase();
                if val == "host" {
                    report
                        .blockers
                        .push(format!("Cấm `{key} host` (phá vỡ cô lập với máy chủ)."));
                }
            }
        }

        if lower.starts_with("mem_limit:") {
            has_mem_limit = true;
        }
        if lower.starts_with("pids_limit:") {
            has_pids_limit = true;
        }
        if lower.contains("no-new-privileges:true") || lower.contains("no-new-privileges=true") {
            has_no_new_privs = true;
        }

        if lower == "build:" || lower.starts_with("build:") {
            let rest = trimmed["build:".len()..].trim();
            if rest.is_empty() {
                section = Some(("build", indent));
            } else if is_unsafe_build_context(rest) {
                let val = strip_quotes(rest);
                report.blockers.push(format!(
                    "Cấm build context trỏ ra ngoài thư mục stack ('{val}')."
                ));
            }
            continue;
        }
        if lower == "ports:" || lower.starts_with("ports:") {
            section = Some(("ports", indent));
            continue;
        }
        if lower == "volumes:" || lower.starts_with("volumes:") {
            section = Some(("volumes", indent));
            continue;
        }
        if lower == "cap_add:" || lower.starts_with("cap_add:") {
            section = Some(("cap_add", indent));
            if lower.contains("sys_admin")
                || lower.contains("sys_module")
                || lower.contains("sys_ptrace")
                || lower.contains("dac_read_search")
                || lower.contains("net_admin")
                || lower.contains("all")
            {
                report
                    .blockers
                    .push("Cấm cap_add nguy hiểm (SYS_ADMIN / NET_ADMIN / ALL...).".into());
            }
            continue;
        }

        if let Some((sec, _)) = section {
            match sec {
                "build" => {
                    if lower.starts_with("context:") {
                        let rest = trimmed["context:".len()..].trim();
                        if is_unsafe_build_context(rest) {
                            let val = strip_quotes(rest);
                            report.blockers.push(format!(
                                "Cấm build context trỏ ra ngoài thư mục stack ('{val}')."
                            ));
                        }
                    }
                }
                "ports" if trimmed.starts_with('-') => {
                    let val = trimmed.trim_start_matches('-').trim();
                    if is_public_port_mapping(val) {
                        has_public_port = true;
                    }
                }
                "volumes" => {
                    let candidate = if trimmed.starts_with('-') {
                        if in_services {
                            has_service_volume = true;
                        }
                        extract_volume_source(trimmed)
                    } else if lower.starts_with("source:") {
                        if in_services {
                            has_service_volume = true;
                        }
                        Some(strip_quotes(trimmed["source:".len()..].trim()).to_string())
                    } else {
                        None
                    };
                    if let Some(src) = candidate {
                        if is_sensitive_host_path(&src) {
                            report.blockers.push(format!(
                                "Cấm mount thư mục hệ thống nhạy cảm '{src}' vào container."
                            ));
                        }
                    }
                }
                "cap_add" if trimmed.starts_with('-') => {
                    let cap =
                        strip_quotes(trimmed.trim_start_matches('-').trim()).to_ascii_uppercase();
                    if matches!(
                        cap.as_str(),
                        "SYS_ADMIN"
                            | "SYS_MODULE"
                            | "SYS_PTRACE"
                            | "DAC_READ_SEARCH"
                            | "NET_ADMIN"
                            | "ALL"
                    ) {
                        report
                            .blockers
                            .push(format!("Cấm quyền Linux nguy hiểm `cap_add: {cap}`."));
                    }
                }
                _ => {}
            }
        }
    }

    if has_public_port {
        report.warnings.push(
            "Có port bind ra mọi IP (0.0.0.0), Docker có thể vượt qua tường lửa UFW — nên đổi sang 127.0.0.1."
                .into(),
        );
    }
    if !has_mem_limit {
        report
            .warnings
            .push("Thiếu giới hạn RAM (`mem_limit`), 1 app lỗi có thể làm treo cả VPS 1GB.".into());
    }
    if !has_pids_limit {
        report
            .warnings
            .push("Thiếu `pids_limit` chống fork-bomb / đẻ tiến trình mất kiểm soát.".into());
    }
    if !has_no_new_privs {
        report.warnings.push(
            "Thiếu `security_opt: [no-new-privileges:true]` chống leo thang quyền trong container."
                .into(),
        );
    }

    report.stateless = !has_service_volume;
    report.blockers.sort();
    report.blockers.dedup();
    report
}

fn default_data_dest(image_lower: &str) -> &'static str {
    if image_lower.contains("wordpress") || image_lower.contains("php") {
        "/var/www/html"
    } else if image_lower.contains("nginx") || image_lower.contains("httpd") {
        "/usr/share/nginx/html"
    } else if image_lower.contains("mariadb") || image_lower.contains("mysql") {
        "/var/lib/mysql"
    } else if image_lower.contains("postgres") {
        "/var/lib/postgresql/data"
    } else if image_lower.contains("mongo") {
        "/data/db"
    } else if image_lower.contains("ghost") {
        "/var/lib/ghost/content"
    } else if image_lower.contains("n8n") {
        "/home/node/.n8n"
    } else if image_lower.contains("redis")
        || image_lower.contains("vaultwarden")
        || image_lower.contains("node-red")
        || image_lower.contains("gitea")
    {
        "/data"
    } else {
        "/app/data"
    }
}

/// Attaches a named persistent volume to the first service when a Compose file has no volumes.
pub fn attach_default_volume(compose_yml: &str) -> String {
    if !inspect_compose_security(compose_yml).stateless {
        return compose_yml.to_string();
    }
    let lines: Vec<&str> = compose_yml.lines().collect();
    let mut in_services = false;
    let mut first_svc: Option<String> = None;
    let mut insert_after_idx: Option<usize> = None;
    let mut pad_str = String::from("    ");
    let mut dest = "/app/data";

    for (idx, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let indent = line_indent(line);
        if indent == 0 {
            in_services = t == "services:";
            if !in_services && first_svc.is_some() {
                break;
            }
            continue;
        }
        if in_services && indent == 2 && t.ends_with(':') && !t.starts_with('-') {
            if first_svc.is_some() {
                break;
            }
            first_svc = Some(t.trim_end_matches(':').to_string());
            continue;
        }
        if first_svc.is_some() && t.to_ascii_lowercase().starts_with("image:") {
            let img = t["image:".len()..].trim().to_ascii_lowercase();
            dest = default_data_dest(&img);
            pad_str = " ".repeat(indent);
            insert_after_idx = Some(idx);
            break;
        }
    }

    let (Some(svc), Some(after_idx)) = (first_svc, insert_after_idx) else {
        return compose_yml.to_string();
    };
    let vol_name = format!("{}_data", sanitize_name(&svc).replace('-', "_"));

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 6);
    let mut has_top_volumes = false;
    for (idx, line) in lines.iter().enumerate() {
        out.push((*line).to_string());
        if idx == after_idx {
            out.push(format!("{pad_str}volumes:"));
            out.push(format!("{pad_str}  - {vol_name}:{dest}"));
        }
        if line_indent(line) == 0 && line.trim() == "volumes:" {
            has_top_volumes = true;
            out.push(format!("  {vol_name}:"));
        }
    }
    if !has_top_volumes {
        out.push("volumes:".to_string());
        out.push(format!("  {vol_name}:"));
    }

    let mut res = out.join("\n");
    if compose_yml.ends_with('\n') {
        res.push('\n');
    }
    res
}

/// Hardens a `compose.yml` by binding public ports to `127.0.0.1` and injecting
/// `mem_limit`, `pids_limit`, and `no-new-privileges:true` on services that lack them.
pub fn harden_compose(compose_yml: &str) -> String {
    let lines: Vec<&str> = compose_yml.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 8);
    let mut in_services = false;
    let mut in_ports = false;
    let mut ports_indent = 0usize;

    // Collect per-service metadata so we know what each service block already defines.
    let mut svc_ranges: Vec<(usize, usize)> = Vec::new();
    let mut cur_start: Option<usize> = None;
    let mut top_services = false;
    for (idx, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let indent = line_indent(line);
        if indent == 0 {
            if let Some(s) = cur_start.take() {
                svc_ranges.push((s, idx));
            }
            top_services = t == "services:";
            continue;
        }
        if top_services && indent == 2 && t.ends_with(':') && !t.starts_with('-') {
            if let Some(s) = cur_start.take() {
                svc_ranges.push((s, idx));
            }
            cur_start = Some(idx);
        }
    }
    if let Some(s) = cur_start {
        svc_ranges.push((s, lines.len()));
    }

    let svc_flags = |line_idx: usize| -> Option<(bool, bool, bool)> {
        for &(s, e) in &svc_ranges {
            if line_idx >= s && line_idx < e {
                let slice = &lines[s..e];
                let has_mem = slice
                    .iter()
                    .any(|l| l.trim().to_ascii_lowercase().starts_with("mem_limit:"));
                let has_pids = slice
                    .iter()
                    .any(|l| l.trim().to_ascii_lowercase().starts_with("pids_limit:"));
                let has_nnp = slice.iter().any(|l| {
                    let tl = l.trim().to_ascii_lowercase();
                    tl.contains("no-new-privileges:true") || tl.contains("no-new-privileges=true")
                });
                return Some((has_mem, has_pids, has_nnp));
            }
        }
        None
    };

    let mut injected_svc: Vec<usize> = Vec::new();

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let indent = line_indent(line);
        if indent == 0 && !trimmed.is_empty() && !trimmed.starts_with('#') {
            in_services = trimmed == "services:";
            in_ports = false;
        }
        if in_ports
            && !trimmed.is_empty()
            && !trimmed.starts_with('#')
            && indent <= ports_indent
            && !trimmed.starts_with('-')
        {
            in_ports = false;
        }
        if in_services && trimmed == "ports:" {
            in_ports = true;
            ports_indent = indent;
            out.push((*line).to_string());
            continue;
        }
        if in_ports && trimmed.starts_with('-') {
            let raw_spec = trimmed.trim_start_matches('-').trim();
            if is_public_port_mapping(raw_spec) {
                let prefix_spaces = " ".repeat(indent);
                out.push(format!(
                    "{prefix_spaces}- \"{}\"",
                    bind_port_localhost(raw_spec)
                ));
                continue;
            }
        }

        out.push((*line).to_string());

        if in_services {
            if let Some(&(s, e)) = svc_ranges.iter().find(|&&(s, e)| idx >= s && idx < e) {
                let svc_has_image = lines[s..e]
                    .iter()
                    .any(|l| l.trim().to_ascii_lowercase().starts_with("image:"));
                let trigger = if svc_has_image {
                    trimmed.to_ascii_lowercase().starts_with("image:")
                } else {
                    idx == s
                };
                if trigger && !injected_svc.contains(&s) {
                    injected_svc.push(s);
                    if let Some((has_mem, has_pids, has_nnp)) = svc_flags(idx) {
                        let pad = if svc_has_image {
                            " ".repeat(indent)
                        } else {
                            " ".repeat(indent + 2)
                        };
                        if !has_mem {
                            out.push(format!("{pad}mem_limit: 256m"));
                        }
                        if !has_pids {
                            out.push(format!("{pad}pids_limit: 200"));
                        }
                        if !has_nnp {
                            out.push(format!("{pad}security_opt:"));
                            out.push(format!("{pad}  - no-new-privileges:true"));
                        }
                    }
                }
            }
        }
    }

    let mut result = out.join("\n");
    if compose_yml.ends_with('\n') {
        result.push('\n');
    }
    result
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
        assert!(out.compose_yml.contains("pids_limit: 200"));
        assert!(out.compose_yml.contains("no-new-privileges:true"));
        assert!(out.compose_yml.contains("restart: unless-stopped"));
    }

    #[test]
    fn derives_name_from_image_when_omitted() {
        let out = docker_run_to_compose("docker run -d -p 8080:80 nginx:alpine").unwrap();
        assert_eq!(out.service_name, "nginx");
        assert!(out.compose_yml.contains("127.0.0.1:8080:80"));
        let rep = inspect_compose_security(&out.compose_yml);
        assert!(
            rep.blockers.is_empty() && rep.warnings.is_empty(),
            "{rep:?}"
        );
    }

    #[test]
    fn rejects_missing_image() {
        assert!(docker_run_to_compose("docker run -d").is_err());
    }

    #[test]
    fn security_inspector_catches_blockers_and_hardens_warnings() {
        let bad = r#"services:
  app:
    image: nginx:alpine
    privileged: true
    network_mode: host
    volumes:
      - /var/run/docker.sock:/var/run/docker.sock
      - /etc:/host-etc
"#;
        let rep = inspect_compose_security(bad);
        assert!(rep.blockers.len() >= 4, "{rep:?}");

        let warn_only = r#"services:
  web:
    image: nginx:alpine
    ports:
      - "8080:80"
    volumes:
      - web_data:/usr/share/nginx/html
"#;
        let rep1 = inspect_compose_security(warn_only);
        assert!(rep1.blockers.is_empty());
        assert_eq!(rep1.warnings.len(), 4, "{rep1:?}");

        let hardened = harden_compose(warn_only);
        assert!(hardened.contains("\"127.0.0.1:8080:80\""), "{hardened}");
        let rep2 = inspect_compose_security(&hardened);
        assert!(
            rep2.blockers.is_empty() && rep2.warnings.is_empty() && !rep2.stateless,
            "{rep2:?}"
        );
    }

    #[test]
    fn stateless_detection_and_auto_volume_attach() {
        let out = docker_run_to_compose("docker run -d -p 8080:80 wordpress:latest").unwrap();
        let rep = inspect_compose_security(&out.compose_yml);
        assert!(rep.stateless);

        let fixed = attach_default_volume(&out.compose_yml);
        assert!(fixed.contains("wordpress_data:/var/www/html"), "{fixed}");
        assert!(fixed.contains("\nvolumes:\n  wordpress_data:"), "{fixed}");
        let rep2 = inspect_compose_security(&fixed);
        assert!(!rep2.stateless, "{rep2:?}");

        let custom_bind = "services:\n  web:\n    image: nginx:alpine\n    mem_limit: 64m\n    pids_limit: 200\n    security_opt:\n      - no-new-privileges:true\n    volumes:\n      - /srv/site:/var/www/html\n";
        let rep3 = inspect_compose_security(custom_bind);
        assert!(rep3.blockers.is_empty() && !rep3.stateless, "{rep3:?}");
    }

    #[test]
    fn build_context_security_and_hardening_without_image() {
        for bad in [
            "services:\n  app:\n    build: /etc\n",
            "services:\n  app:\n    build: ../secret\n",
            "services:\n  app:\n    build:\n      context: /var/lib/tinypanel\n",
        ] {
            let rep = inspect_compose_security(bad);
            assert!(!rep.blockers.is_empty(), "{bad}");
        }

        let safe_build = r#"services:
  app:
    build: ./src
    ports:
      - "3000:3000"
    volumes:
      - app_data:/data
volumes:
  app_data:
"#;
        let rep = inspect_compose_security(safe_build);
        assert!(rep.blockers.is_empty(), "{rep:?}");
        let hardened = harden_compose(safe_build);
        assert!(hardened.contains("\"127.0.0.1:3000:3000\""), "{hardened}");
        assert!(hardened.contains("mem_limit: 256m"), "{hardened}");
        assert!(hardened.contains("pids_limit: 200"), "{hardened}");
        assert!(hardened.contains("no-new-privileges:true"), "{hardened}");
        let rep2 = inspect_compose_security(&hardened);
        assert!(
            rep2.blockers.is_empty() && rep2.warnings.is_empty(),
            "{rep2:?}"
        );
    }
}
