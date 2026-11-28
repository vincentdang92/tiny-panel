//! Diagnostics context: smart log slicing + the data bundle sent to the AI doctor.

use serde::Serialize;

use crate::redact::{redact_env_value, redact_text};

pub const DEFAULT_HEAD: usize = 15;
pub const DEFAULT_TAIL: usize = 25;

/// A compact view of a (possibly huge) container log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogSlice {
    pub head: Vec<String>,
    pub tail: Vec<String>,
    /// Number of (deduplicated) lines dropped between head and tail.
    pub omitted: usize,
}

/// Collapses runs of identical consecutive lines into one line plus a marker.
pub fn dedup_consecutive<'a, I>(lines: I) -> Vec<String>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut out: Vec<String> = Vec::new();
    let mut last: Option<&str> = None;
    let mut repeat = 0usize;

    let flush = |out: &mut Vec<String>, repeat: usize| {
        if repeat > 0 {
            out.push(format!("... (lặp lại {repeat} lần)"));
        }
    };

    for line in lines {
        if Some(line) == last {
            repeat += 1;
            continue;
        }
        flush(&mut out, repeat);
        repeat = 0;
        out.push(line.to_string());
        last = Some(line);
    }
    flush(&mut out, repeat);
    out
}

/// Deduplicates, redacts and slices a log into head + tail.
pub fn slice_log(text: &str, head: usize, tail: usize) -> LogSlice {
    let lines: Vec<String> = dedup_consecutive(text.lines())
        .into_iter()
        .map(|l| redact_text(&l))
        .collect();

    if lines.len() <= head + tail {
        return LogSlice {
            head: lines,
            tail: Vec::new(),
            omitted: 0,
        };
    }
    let omitted = lines.len() - head - tail;
    LogSlice {
        head: lines[..head].to_vec(),
        tail: lines[lines.len() - tail..].to_vec(),
        omitted,
    }
}

/// Human hint (Vietnamese) for common container exit codes.
pub fn exit_code_hint(code: i64) -> Option<&'static str> {
    Some(match code {
        0 => "Thoát bình thường (tiến trình chính kết thúc)",
        1 => "Lỗi chung của ứng dụng (xem log để biết chi tiết)",
        125 => "Docker không chạy được container (sai tham số/cấu hình)",
        126 => "Lệnh khởi động không có quyền thực thi",
        127 => "Không tìm thấy lệnh/file khởi động",
        134 => "Ứng dụng bị abort (SIGABRT)",
        137 => "Bị kill (SIGKILL) — thường do hết RAM (OOM) hoặc docker kill",
        139 => "Segmentation fault (SIGSEGV)",
        143 => "Bị dừng bởi SIGTERM (docker stop / restart)",
        _ => return None,
    })
}

/// Everything the AI doctor needs about one failing container.
/// All string fields must already be redacted; use [`DiagnosticContext::builder`].
#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticContext {
    pub container: String,
    pub image: String,
    pub exit_code: Option<i64>,
    pub exit_hint: Option<&'static str>,
    pub oom_killed: bool,
    pub restart_count: u64,
    pub mem_limit_bytes: Option<u64>,
    pub mem_usage_bytes: Option<u64>,
    /// Env var names only, plus redacted values for non-sensitive keys.
    pub env: Vec<(String, String)>,
    pub ports: Vec<String>,
    pub networks: Vec<String>,
    pub log: LogSlice,
}

#[derive(Debug, Default)]
pub struct DiagnosticContextBuilder {
    container: String,
    image: String,
    exit_code: Option<i64>,
    oom_killed: bool,
    restart_count: u64,
    mem_limit_bytes: Option<u64>,
    mem_usage_bytes: Option<u64>,
    env: Vec<(String, String)>,
    ports: Vec<String>,
    networks: Vec<String>,
    raw_log: String,
}

impl DiagnosticContext {
    pub fn builder(
        container: impl Into<String>,
        image: impl Into<String>,
    ) -> DiagnosticContextBuilder {
        DiagnosticContextBuilder {
            container: container.into(),
            image: image.into(),
            ..Default::default()
        }
    }
}

impl DiagnosticContextBuilder {
    pub fn exit_code(mut self, code: i64) -> Self {
        self.exit_code = Some(code);
        self
    }
    pub fn oom_killed(mut self, v: bool) -> Self {
        self.oom_killed = v;
        self
    }
    pub fn restart_count(mut self, n: u64) -> Self {
        self.restart_count = n;
        self
    }
    pub fn memory(mut self, limit: Option<u64>, usage: Option<u64>) -> Self {
        self.mem_limit_bytes = limit;
        self.mem_usage_bytes = usage;
        self
    }
    /// Accepts raw `KEY=VALUE` strings as returned by Docker inspect.
    pub fn env_raw<'a, I: IntoIterator<Item = &'a str>>(mut self, vars: I) -> Self {
        self.env = vars
            .into_iter()
            .map(|kv| match kv.split_once('=') {
                Some((k, v)) => (k.to_string(), redact_env_value(k, v)),
                None => (kv.to_string(), String::new()),
            })
            .collect();
        self
    }
    pub fn ports(mut self, ports: Vec<String>) -> Self {
        self.ports = ports;
        self
    }
    pub fn networks(mut self, networks: Vec<String>) -> Self {
        self.networks = networks;
        self
    }
    pub fn log(mut self, raw: impl Into<String>) -> Self {
        self.raw_log = raw.into();
        self
    }
    pub fn build(self) -> DiagnosticContext {
        DiagnosticContext {
            exit_hint: self.exit_code.and_then(exit_code_hint),
            log: slice_log(&self.raw_log, DEFAULT_HEAD, DEFAULT_TAIL),
            container: self.container,
            image: self.image,
            exit_code: self.exit_code,
            oom_killed: self.oom_killed,
            restart_count: self.restart_count,
            mem_limit_bytes: self.mem_limit_bytes,
            mem_usage_bytes: self.mem_usage_bytes,
            env: self.env,
            ports: self.ports,
            networks: self.networks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_collapses_runs() {
        let out = dedup_consecutive(["a", "b", "b", "b", "c", "c"]);
        assert_eq!(
            out,
            vec!["a", "b", "... (lặp lại 2 lần)", "c", "... (lặp lại 1 lần)"]
        );
    }

    #[test]
    fn slice_short_log_keeps_everything() {
        let s = slice_log("l1\nl2\nl3", 15, 25);
        assert_eq!(s.head.len(), 3);
        assert!(s.tail.is_empty());
        assert_eq!(s.omitted, 0);
    }

    #[test]
    fn slice_long_log() {
        let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let s = slice_log(&text, 15, 25);
        assert_eq!(s.head.len(), 15);
        assert_eq!(s.tail.len(), 25);
        assert_eq!(s.omitted, 60);
        assert_eq!(s.head[0], "line 0");
        assert_eq!(s.tail[24], "line 99");
    }

    #[test]
    fn slice_redacts() {
        let s = slice_log("boot\npassword=hunter2", 15, 25);
        assert_eq!(s.head[1], "password=[REDACTED]");
    }

    #[test]
    fn builder_redacts_env_and_hints_exit() {
        let ctx = DiagnosticContext::builder("api", "node:20")
            .exit_code(137)
            .oom_killed(true)
            .env_raw(["DB_PASSWORD=x", "PORT=3000"])
            .log("Killed")
            .build();
        assert_eq!(ctx.env[0].1, crate::redact::REDACTED);
        assert_eq!(ctx.env[1].1, "3000");
        assert!(ctx.exit_hint.is_some_and(|h| h.contains("OOM")));
    }
}
