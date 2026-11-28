# TinyPanel — Architecture (v0.1)

## 1. Components

```mermaid
flowchart LR
  subgraph VPS
    CLI["tiny CLI"] --> AG
    AG["tiny-agent (tiny serve)<br/>axum API + embedded UI<br/>watchers, AI doctor, alerts"]
    DB[("SQLite<br/>/var/lib/tinypanel")]
    DK["Docker Engine"]
    CD["Caddy (Standalone only)"]
    AG -- "bollard / unix socket" --> DK
    AG --> DB
    AG -- "admin API localhost:2019" --> CD
  end
  AG -- "HTTPS, redacted" --> LLM["LLM: Gemini / OpenAI / Anthropic (BYOK) or Ollama"]
  AG -- "HTTPS" --> TG["Telegram Bot API / Webhook"]
  USER["Browser"] -- "SSH tunnel to 127.0.0.1:7878" --> AG
```

| Component | Responsibility | Notes |
|---|---|---|
| `tiny-core` | Redaction, log slicing, diagnostic context, prompt helpers | Pure, no I/O |
| `tiny-agent` | CLI, HTTP API, UI hosting, Docker watcher, metrics sampler, alert engine, AI client | Single binary `tiny` |
| Caddy | Reverse proxy + automatic HTTPS | Standalone mode only; configured via JSON admin API, never by editing files with shell |
| SQLite | Settings, admin user, metrics (24h), alert history | `rusqlite` bundled |

There is **no cloud backend in v0.1**. Cost of operation = 0.

## 2. Install modes

| | Sidecar | Standalone |
|---|---|---|
| Detect | Docker present, or ports 80/443 already bound, or aaPanel/Coolify/Dokploy/Traefik found | Blank Ubuntu/Debian |
| Touches host config | No | Swap, Docker install + `daemon.json`, firewall, Caddy |
| Domain/SSL (F9) | Disabled | Enabled |

The mode is stored in settings and checked by every mutating code path.

## 3. Runtime loops (inside `tiny serve`)

| Loop | Interval | Output |
|---|---|---|
| Metrics sampler (`sysinfo` / `/proc`) | 2–5s live, 1 sample/min persisted | Dashboard, RAM/disk alerts |
| Docker events stream (`die`, `oom`, `restart`, `health_status`) | Push | Container alerts, auto-diagnosis |
| Disk usage scan (`docker system df` via API) | 15 min, low priority | Disk alerts, clean preview |
| Retention job | 1h | Delete metrics > 24h |

## 4. AI doctor flow (F6 / F7)

```mermaid
sequenceDiagram
  participant E as Docker event / user click
  participant A as tiny-agent
  participant C as tiny-core
  participant L as LLM
  participant T as Telegram
  E->>A: container died (exit 137, oom)
  A->>A: inspect + fetch last N log lines (bollard)
  A->>C: DiagnosticContext::builder(...).build()
  Note over C: dedup + slice 15/25 lines<br/>redact env + log<br/>exit code hint
  A->>C: wrap_untrusted(context)
  A->>L: system prompt (vi) + wrapped context
  L-->>A: diagnosis text (cause, severity, steps)
  A->>A: store in SQLite
  A->>T: alert + short diagnosis (redacted again)
```

Rules: AI output is **display-only**. First use shows the user exactly what will be sent. Alerts are deduplicated (same container + same reason ≤ 1 per 10 min).

## 5. HTTP API (initial)

| Method | Path | Feature |
|---|---|---|
| GET | `/api/health`, `/api/host` | ✅ |
| POST | `/api/auth/login`, `/api/auth/logout` | F3 |
| GET | `/api/metrics/live`, `/api/metrics/stream` (SSE), `/api/metrics/history` | ✅ F4 |
| GET | `/api/containers?memory=true`, `/api/containers/{id}` | ✅ F5 |
| POST | `/api/containers/{id}/actions/{start,stop,restart}` | ✅ F5 |
| GET | `/api/containers/{id}/logs?tail=200` | ✅ F5 |
| WS | `/api/containers/{id}/logs/ws?tail=100` | ✅ F5 |
| POST | `/api/containers/{id}/diagnose` | F6 |
| GET/PUT | `/api/settings/{ai,alerts}`, POST `/api/settings/alerts/test` | F6, F7 |
| GET/POST | `/api/clean/preview`, `/api/clean/run` | F8 |
| GET/POST/DELETE | `/api/domains` | F9 |

Every request passes the Host/Origin guard ([guard.rs](../crates/tiny-agent/src/guard.rs)): `Host` must be an allowed name (localhost, 127.0.0.1, ::1, bind IP, `--allow-host`), and any `Origin` must match too. This blocks DNS rebinding, CSRF and cross-site WebSocket hijacking.
Container refs are validated (`[A-Za-z0-9][A-Za-z0-9_.-]{0,127}`) before reaching the Docker API.
Logs shown in the local panel are not redacted (the admin owns the server); env values are.

Auth: session cookie (`HttpOnly`, `SameSite=Strict`), CSRF token on mutating requests.

## 6. Security model
- Panel listens on `127.0.0.1:7878`; remote access through SSH tunnel or (Standalone) Caddy with HTTPS.
- Single admin, argon2id hash, login rate-limit + temporary lockout. `tiny reset-password` requires root shell.
- Agent runs as root (needs Docker socket + host config). Mitigation: minimal attack surface, no shell strings, no AI execution.
- Secrets (LLM key, Telegram token) stored in SQLite with file mode `0600`.
- Release binaries published with SHA-256 checksums; installer verifies before installing.
- systemd: `MemoryMax=64M`, `OOMScoreAdjust=-500`, `Restart=always`.

## 7. Key decisions (ADR summary)

| # | Decision | Why |
|---|---|---|
| 1 | Caddy instead of custom proxy for MVP | ACME/HTTP2/WebSocket are hard; ship faster |
| 2 | No disk quota enforcement | ext4 root can't enable project quota live; alerts + clean instead |
| 3 | No malware scanner in v0.1 | yara-x breaks RAM/binary budget |
| 4 | BYOK/Ollama only, no gateway | Zero running cost for an experiment |
| 5 | `rusqlite` over `sqlx` | Lighter, no compile-time DB, easy musl |
| 6 | Apache-2.0 | Maximize adoption & contributions for an experimental OSS project |
| 7 | Agent not niced/idle-scheduled | It must survive when the host is overloaded |
