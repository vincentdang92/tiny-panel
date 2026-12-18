//! Native Rust Model Context Protocol (MCP) server for TinyPanel (`v0.6.0`).
//!
//! Supports two zero-overhead transports:
//! 1. `tiny mcp` — JSON-RPC 2.0 over stdin/stdout (intended for `ssh root@vps tiny mcp`).
//! 2. `POST /api/mcp` — Streamable HTTP JSON-RPC guarded by scoped API tokens (`tp_...`).
//!
//! Security:
//! - Every tool call enforces [`TokenScope`] (`read` < `deploy` < `admin`).
//! - Logs/diagnostics returned to agents pass through `tiny_core::redact::redact_text`.
//! - Mutating calls are recorded in SQLite `audit_log` under `mcp:ssh` / `mcp:<token>`.
//! - No tool ever removes Docker volumes.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use tiny_core::format::{human_bytes, percent};
use tiny_core::redact::redact_text;

use crate::ai;
use crate::auth::TokenScope;
use crate::backup;
use crate::caddy;
use crate::commands;
use crate::docker::{Action, CleanOptions, DockerService};
use crate::learn::IncidentTracker;
use crate::metrics::{MetricsStore, Sampler};
use crate::stacks::{
    self, DeploySourceRequest, DeployStackRequest, QuickDeployRequest, SourceFile,
};
use crate::store::{Db, LearnedKbInput};

const PROTOCOL_VERSION: &str = "2024-11-05";

pub struct McpContext {
    pub db: Db,
    pub docker: DockerService,
    pub data_dir: PathBuf,
    pub mode: String,
    pub metrics: Option<Arc<MetricsStore>>,
    pub learner: IncidentTracker,
    pub scope: TokenScope,
    pub actor: String,
}

#[derive(Clone, Copy)]
struct ToolSpec {
    name: &'static str,
    scope: TokenScope,
    description: &'static str,
    schema: fn() -> Value,
}

fn s_vps_status() -> Value {
    json!({ "type": "object", "properties": {} })
}
fn s_templates() -> Value {
    json!({
        "type": "object",
        "properties": {
            "lang": { "type": "string", "enum": ["vi", "en"], "default": "vi" }
        }
    })
}
fn s_search_kb() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "Error text, app name, or keyword (accent-insensitive)." },
            "lang": { "type": "string", "enum": ["vi", "en"], "default": "vi" }
        },
        "required": ["query"]
    })
}
fn s_logs() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": { "type": "string" },
            "tail": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 }
        },
        "required": ["container"]
    })
}
fn s_diagnose() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": { "type": "string" },
            "lang": { "type": "string", "enum": ["vi", "en"], "default": "vi" }
        },
        "required": ["container"]
    })
}
fn s_save_kb() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string" },
            "solution": { "type": "string" },
            "symptom": { "type": "string" },
            "app_hint": { "type": "string" }
        },
        "required": ["title", "solution"]
    })
}
fn s_quick_deploy() -> Value {
    json!({
        "type": "object",
        "properties": {
            "template": { "type": "string", "description": "Catalog app id, e.g. wordpress, n8n, ghost, postgres" },
            "name": { "type": "string" },
            "domain": { "type": "string" },
            "force_dns": { "type": "boolean", "default": false },
            "lang": { "type": "string", "enum": ["vi", "en"], "default": "vi" }
        },
        "required": ["template"]
    })
}
fn s_deploy_compose() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" },
            "compose_yml": { "type": "string" },
            "env_text": { "type": "string" },
            "auto_harden": { "type": "boolean", "default": true },
            "domain": { "type": "string" },
            "container": { "type": "string" },
            "port": { "type": "integer", "minimum": 1, "maximum": 65535 },
            "force_dns": { "type": "boolean", "default": false }
        },
        "required": ["name", "compose_yml"]
    })
}
fn s_deploy_source() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "Lowercase stack name (1-48 chars)." },
            "files": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "content": { "type": "string" }
                    },
                    "required": ["path", "content"]
                }
            },
            "archive_base64": { "type": "string", "description": "Base64-encoded .tar.gz source archive (max 32 MiB)." },
            "compose_yml": { "type": "string", "description": "Optional custom Compose YAML (uses ./src build context)." },
            "env_text": { "type": "string" },
            "port": { "type": "integer", "default": 3000 },
            "mem_limit": { "type": "string", "default": "384m" },
            "volume_mount": { "type": "string", "description": "Optional container data path to persist (e.g. /app/data)." },
            "domain": { "type": "string", "description": "Optional HTTPS domain to attach via Caddy (Standalone mode)." },
            "force_dns": { "type": "boolean", "default": false }
        },
        "required": ["name"]
    })
}
fn s_attach_domain() -> Value {
    json!({
        "type": "object",
        "properties": {
            "domain": { "type": "string" },
            "container": { "type": "string" },
            "port": { "type": "integer", "minimum": 1, "maximum": 65535 },
            "force_dns": { "type": "boolean", "default": false },
            "basic_auth_user": { "type": "string" },
            "basic_auth_password": { "type": "string" }
        },
        "required": ["domain", "container", "port"]
    })
}
fn s_lifecycle() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": ["start", "stop", "restart", "backup", "rollback", "down", "clean_docker"]
            },
            "target": { "type": "string", "description": "Container or stack name (omitted for clean_docker)." }
        },
        "required": ["action"]
    })
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "tiny_vps_status",
        scope: TokenScope::Read,
        description: "Inspect live VPS CPU, RAM, Disk, mode (standalone/sidecar), containers, stacks, attached HTTPS domains, and per-domain site health (HTTP errors, downtime, TLS certificate expiry; checked every minute).",
        schema: s_vps_status,
    },
    ToolSpec {
        name: "tiny_list_templates",
        scope: TokenScope::Read,
        description: "List the 21 1-click app templates with RAM requirements and post-install Playbooks.",
        schema: s_templates,
    },
    ToolSpec {
        name: "tiny_search_kb",
        scope: TokenScope::Read,
        description: "Search TinyPanel's 0-RAM Knowledge Base (18 app guides, 42 Docker/SSL/DB fixes, and VPS learned memories).",
        schema: s_search_kb,
    },
    ToolSpec {
        name: "tiny_container_logs",
        scope: TokenScope::Read,
        description: "Fetch deduplicated container logs (secrets automatically redacted).",
        schema: s_logs,
    },
    ToolSpec {
        name: "tiny_diagnose",
        scope: TokenScope::Read,
        description: "Diagnose a crashing or failing container using TinyPanel's instant Knowledge Base or configured AI Doctor.",
        schema: s_diagnose,
    },
    ToolSpec {
        name: "tiny_save_kb_note",
        scope: TokenScope::Deploy,
        description: "Save an operational note or verified fix into the VPS self-learning memory (secrets auto-redacted).",
        schema: s_save_kb,
    },
    ToolSpec {
        name: "tiny_quick_deploy",
        scope: TokenScope::Deploy,
        description: "Deploy any of the 21 catalog apps in one step with optional automatic Caddy HTTPS domain.",
        schema: s_quick_deploy,
    },
    ToolSpec {
        name: "tiny_deploy_compose",
        scope: TokenScope::Deploy,
        description: "Deploy or update a stack from docker-compose.yml + .env with Security Shield enforcement and rollback snapshot.",
        schema: s_deploy_compose,
    },
    ToolSpec {
        name: "tiny_deploy_source",
        scope: TokenScope::Deploy,
        description: "Upload inline source files or a base64 .tar.gz bundle, build via docker compose --build with Security Shield, and attach Caddy HTTPS.",
        schema: s_deploy_source,
    },
    ToolSpec {
        name: "tiny_attach_domain",
        scope: TokenScope::Deploy,
        description: "Attach an automatic Let's Encrypt HTTPS domain (and optional Basic Auth) to a running container.",
        schema: s_attach_domain,
    },
    ToolSpec {
        name: "tiny_stack_lifecycle",
        scope: TokenScope::Deploy,
        description: "Start/stop/restart container, backup or rollback stack (deploy scope); remove stack keeping volumes or prune Docker disk (admin scope).",
        schema: s_lifecycle,
    },
];

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_err(id: Value, code: i64, msg: impl Into<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg.into() } })
}

fn tool_ok(text: String) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
}

fn tool_err(text: impl Into<String>) -> Value {
    json!({ "content": [{ "type": "text", "text": text.into() }], "isError": true })
}

async fn status_payload(ctx: &McpContext) -> Result<Value> {
    let snap = ctx
        .metrics
        .as_ref()
        .and_then(|m| m.latest())
        .unwrap_or_else(|| Sampler::new().sample());
    let containers = ctx.docker.list(false).await.unwrap_or_default();
    let domains = ctx.db.list_domains().unwrap_or_default();
    let stacks = stacks::list_stacks(&ctx.data_dir)
        .unwrap_or_default()
        .into_iter()
        .map(
            |s| json!({ "name": s.name, "mem_limit": s.mem_limit, "has_rollback": s.has_rollback }),
        )
        .collect::<Vec<_>>();
    Ok(json!({
        "version": tiny_core::VERSION,
        "mode": ctx.mode,
        "cpu_percent": snap.cpu_percent,
        "cpu_count": snap.cpu_count,
        "mem_used": human_bytes(snap.mem_used),
        "mem_total": human_bytes(snap.mem_total),
        "mem_available": human_bytes(snap.mem_available),
        "mem_percent": format!("{:.1}%", percent(snap.mem_used, snap.mem_total)),
        "disks": snap.disks.iter().map(|d| json!({
            "mount": d.mount,
            "available": human_bytes(d.available),
            "used_percent": d.used_percent,
        })).collect::<Vec<_>>(),
        "containers": containers,
        "stacks": stacks,
        "domains": domains,
        "site_health": crate::sitewatch::load_health(&ctx.db),
    }))
}

async fn call_tool(ctx: &McpContext, name: &str, args: Value) -> Value {
    match call_tool_inner(ctx, name, args).await {
        Ok(text) => tool_ok(text),
        Err(e) => tool_err(e.to_string()),
    }
}

async fn call_tool_inner(ctx: &McpContext, name: &str, args: Value) -> Result<String> {
    let Some(spec) = TOOLS.iter().find(|t| t.name == name) else {
        bail!("Unknown tool: {name}");
    };
    if !ctx.scope.allows(spec.scope) {
        bail!(
            "Token scope '{}' cannot call '{name}' (requires '{}')",
            ctx.scope.as_str(),
            spec.scope.as_str()
        );
    }

    match name {
        "tiny_vps_status" => status_payload(ctx)
            .await
            .map(|v| serde_json::to_string_pretty(&v).unwrap_or_default()),

        "tiny_list_templates" => {
            let lang = args["lang"].as_str().unwrap_or("vi");
            let list: Vec<Value> = stacks::DEFS
                .iter()
                .map(|d| {
                    json!({
                        "id": d.id,
                        "name": d.name,
                        "category": d.category,
                        "ram": d.ram,
                        "port": d.port,
                        "web": d.web,
                        "playbook": tiny_core::kb::playbook_view(d.id, lang),
                    })
                })
                .collect();
            Ok(serde_json::to_string_pretty(&list).unwrap_or_default())
        }

        "tiny_search_kb" => {
            let q = args["query"].as_str().unwrap_or("").trim();
            if q.is_empty() {
                bail!("Missing `query`");
            }
            let lang = args["lang"].as_str().unwrap_or("vi");
            let cards = tiny_core::kb::search_static(q, lang, 5);
            let learned = ctx.db.search_kb_learned(q, None, 5).unwrap_or_default();
            Ok(serde_json::to_string_pretty(&json!({
                "static": cards,
                "learned_on_vps": learned,
            }))
            .unwrap_or_default())
        }

        "tiny_container_logs" => {
            let Some(c) = args["container"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                bail!("Missing `container`");
            };
            let tail = args["tail"].as_u64().unwrap_or(100).clamp(1, 500) as usize;
            match ctx.docker.tail_logs(c, tail).await {
                Ok(lines) => {
                    let joined = lines
                        .into_iter()
                        .map(|l| format!("[{}] {}", l.stream, redact_text(&l.text)))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let sliced = tiny_core::diagnose::slice_log(&joined, 30, 80);
                    let mut out = sliced.head;
                    if sliced.omitted > 0 {
                        out.push(format!("... ({} omitted) ...", sliced.omitted));
                    }
                    out.extend(sliced.tail);
                    Ok(out.join("\n"))
                }
                Err(e) => Err(anyhow!(e)),
            }
        }

        "tiny_diagnose" => {
            let Some(c) = args["container"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                bail!("Missing `container`");
            };
            let lang = args["lang"].as_str().unwrap_or("vi");
            match ctx.docker.diagnostic_context(c).await {
                Ok(dctx) => {
                    ctx.learner.record_incident_from_ctx(&dctx);
                    let query = format!(
                        "{} {} {}",
                        dctx.image,
                        dctx.exit_code.unwrap_or_default(),
                        dctx.log.tail.join(" ")
                    );
                    let learned: Vec<tiny_core::kb::LearnedHit> = ctx
                        .db
                        .search_kb_learned(&query, Some(&dctx.image), 2)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|r| tiny_core::kb::LearnedHit {
                            title: r.title,
                            symptom: r.symptom,
                            solution: r.solution,
                            verified_count: r.verified_count,
                        })
                        .collect();
                    let usable_ai = ai::load_config(&ctx.db).ok().flatten().filter(|cfg| {
                        !cfg.provider.needs_key()
                            || cfg.api_key.as_deref().is_some_and(|k| !k.trim().is_empty())
                    });
                    if let Some(cfg) = usable_ai {
                        let rag = tiny_core::kb::micro_rag_block(
                            &query,
                            Some(&dctx.image),
                            &learned,
                            lang,
                        );
                        match ai::diagnose_with_rag(&cfg, &dctx, &rag, lang).await {
                            Ok(reply) => {
                                let _ = ctx.db.save_diagnosis(
                                    c,
                                    &dctx.container,
                                    cfg.provider.as_str(),
                                    &cfg.model,
                                    dctx.exit_code,
                                    dctx.oom_killed,
                                    &reply,
                                );
                                Ok(reply)
                            }
                            Err(_) => {
                                Ok(tiny_core::kb::format_local_diagnosis(&dctx, lang, &learned))
                            }
                        }
                    } else {
                        Ok(tiny_core::kb::format_local_diagnosis(&dctx, lang, &learned))
                    }
                }
                Err(e) => Err(anyhow!(e)),
            }
        }

        "tiny_save_kb_note" => {
            let title = args["title"].as_str().unwrap_or("").to_string();
            let solution = args["solution"].as_str().unwrap_or("").to_string();
            let symptom = args["symptom"].as_str().unwrap_or("").to_string();
            let app_hint = args["app_hint"].as_str().unwrap_or("").to_string();
            ctx.db
                .upsert_kb_learned(&LearnedKbInput {
                    fingerprint: String::new(),
                    app_hint,
                    title,
                    symptom,
                    solution,
                    source: "manual".into(),
                })
                .map(|r| {
                    ctx.db
                        .audit_best_effort(&ctx.actor, "mcp_save_kb_note", Some(&r.title), None);
                    serde_json::to_string_pretty(&r).unwrap_or_default()
                })
        }

        "tiny_quick_deploy" => {
            let template = args["template"].as_str().unwrap_or("").to_string();
            let req = QuickDeployRequest {
                template: template.clone(),
                name: args["name"].as_str().map(str::to_string),
                domain: args["domain"].as_str().map(str::to_string),
                force_dns: args["force_dns"].as_bool().unwrap_or(false),
                lang: args["lang"].as_str().map(str::to_string),
                force_ram: args["force_ram"].as_bool().unwrap_or(false),
            };
            if let Some(def) = stacks::find_def(&req.template) {
                let avail = ctx
                    .metrics
                    .as_ref()
                    .and_then(|m| m.latest())
                    .map(|m| m.mem_available);
                stacks::enforce_ram(
                    def,
                    avail,
                    req.force_ram,
                    req.lang.as_deref().unwrap_or("vi"),
                )?;
            }
            stacks::quick_deploy(&ctx.db, &ctx.docker, &ctx.data_dir, &ctx.mode, req)
                .await
                .map(|r| {
                    ctx.db.audit_best_effort(
                        &ctx.actor,
                        "mcp_quick_deploy",
                        Some(&r.stack),
                        Some(&template),
                    );
                    serde_json::to_string_pretty(&r).unwrap_or_default()
                })
        }

        "tiny_deploy_compose" => {
            let name = args["name"].as_str().unwrap_or("").to_string();
            let raw_yml = args["compose_yml"].as_str().unwrap_or("");
            let auto_harden = args["auto_harden"].as_bool().unwrap_or(true);
            let compose_yml = if auto_harden {
                tiny_core::compose::harden_compose(raw_yml)
            } else {
                raw_yml.to_string()
            };
            let env_text = args["env_text"].as_str().unwrap_or("").to_string();
            let sec = tiny_core::compose::inspect_compose_security(&compose_yml);
            match stacks::deploy_stack(
                &ctx.data_dir,
                DeployStackRequest {
                    name: name.clone(),
                    compose_yml,
                    env_text,
                },
            )
            .await
            {
                Ok(output) => {
                    ctx.learner.spawn_verify_resolution(
                        ctx.db.clone(),
                        ctx.docker.clone(),
                        name.clone(),
                        "Deploy/cập nhật compose qua MCP Agent",
                    );
                    let mut url: Option<String> = None;
                    let mut domain_err: Option<String> = None;
                    if let Some(d) = args["domain"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let c_name = args["container"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        let port = args["port"].as_u64().unwrap_or(80).clamp(1, 65535) as u16;
                        if ctx.mode != "standalone" {
                            domain_err = Some("Domain requires Standalone mode".into());
                        } else {
                            let target = match c_name {
                                Some(n) => Some(n),
                                None => ctx.docker.list(false).await.ok().and_then(|list| {
                                    list.into_iter()
                                        .find(|c| {
                                            c.compose_project.as_deref() == Some(name.as_str())
                                        })
                                        .map(|c| c.name)
                                }),
                            };
                            match target {
                                Some(cname) => {
                                    let force = args["force_dns"].as_bool().unwrap_or(false);
                                    match caddy::add_domain(
                                        caddy::DEFAULT_ADMIN_URL,
                                        &ctx.db,
                                        &ctx.docker,
                                        d,
                                        &cname,
                                        port,
                                        force,
                                    )
                                    .await
                                    {
                                        Ok(rec) => url = Some(format!("https://{}", rec.domain)),
                                        Err(e) => domain_err = Some(e.to_string()),
                                    }
                                }
                                None => {
                                    domain_err =
                                        Some("Container not found yet to attach domain".into())
                                }
                            }
                        }
                    }
                    ctx.db
                        .audit_best_effort(&ctx.actor, "mcp_deploy_compose", Some(&name), None);
                    Ok(serde_json::to_string_pretty(&json!({
                        "stack": name,
                        "url": url,
                        "domain_error": domain_err,
                        "warnings": sec.warnings,
                        "stateless": sec.stateless,
                        "output": output,
                    }))
                    .unwrap_or_default())
                }
                Err(e) => Err(e),
            }
        }

        "tiny_deploy_source" => {
            #[derive(Deserialize)]
            struct Args {
                name: String,
                #[serde(default)]
                files: Vec<SourceFile>,
                #[serde(default)]
                archive_base64: Option<String>,
                #[serde(default)]
                compose_yml: Option<String>,
                #[serde(default)]
                env_text: Option<String>,
                #[serde(default)]
                port: Option<u16>,
                #[serde(default)]
                mem_limit: Option<String>,
                #[serde(default)]
                volume_mount: Option<String>,
                #[serde(default)]
                domain: Option<String>,
                #[serde(default)]
                force_dns: bool,
            }
            match serde_json::from_value::<Args>(args) {
                Ok(a) => {
                    let sname = a.name.clone();
                    stacks::deploy_source(
                        &ctx.db,
                        &ctx.docker,
                        &ctx.data_dir,
                        &ctx.mode,
                        DeploySourceRequest {
                            name: a.name,
                            files: a.files,
                            archive_base64: a.archive_base64,
                            compose_yml: a.compose_yml,
                            env_text: a.env_text,
                            port: a.port,
                            mem_limit: a.mem_limit,
                            volume_mount: a.volume_mount,
                            domain: a.domain,
                            force_dns: a.force_dns,
                        },
                    )
                    .await
                    .map(|r| {
                        ctx.learner.spawn_verify_resolution(
                            ctx.db.clone(),
                            ctx.docker.clone(),
                            sname,
                            "Build & deploy mã nguồn qua MCP",
                        );
                        ctx.db.audit_best_effort(
                            &ctx.actor,
                            "mcp_deploy_source",
                            Some(&r.stack),
                            r.url.as_deref(),
                        );
                        serde_json::to_string_pretty(&r).unwrap_or_default()
                    })
                }
                Err(e) => Err(anyhow!("Tham số tiny_deploy_source không hợp lệ: {e}")),
            }
        }

        "tiny_attach_domain" => {
            if ctx.mode != "standalone" {
                bail!("Gắn domain SSL chỉ khả dụng ở chế độ Standalone");
            }
            let domain = args["domain"].as_str().unwrap_or("");
            let container = args["container"].as_str().unwrap_or("");
            let port = args["port"].as_u64().unwrap_or(0) as u16;
            let force = args["force_dns"].as_bool().unwrap_or(false);
            let mut rec = caddy::add_domain(
                caddy::DEFAULT_ADMIN_URL,
                &ctx.db,
                &ctx.docker,
                domain,
                container,
                port,
                force,
            )
            .await?;
            if let (Some(u), Some(p)) = (
                args["basic_auth_user"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                args["basic_auth_password"]
                    .as_str()
                    .filter(|s| !s.is_empty()),
            ) {
                let user = caddy::validate_basic_user(u)?;
                let pw = p.to_string();
                let hash = tokio::task::spawn_blocking(move || caddy::hash_basic_password(&pw))
                    .await
                    .map_err(|e| anyhow!("{e}"))??;
                caddy::update_domain_auth(
                    caddy::DEFAULT_ADMIN_URL,
                    &ctx.db,
                    &ctx.docker,
                    &rec.domain,
                    Some((user.clone(), hash)),
                )
                .await?;
                rec.basic_auth_user = Some(user);
            }
            ctx.db.audit_best_effort(
                &ctx.actor,
                "mcp_attach_domain",
                Some(&rec.domain),
                Some(&format!("{}:{}", rec.container_name, rec.container_port)),
            );
            Ok(serde_json::to_string_pretty(&rec).unwrap_or_default())
        }

        "tiny_stack_lifecycle" => {
            let act = args["action"].as_str().unwrap_or("");
            let target = args["target"].as_str().unwrap_or("").trim();
            if matches!(act, "down" | "clean_docker") && !ctx.scope.allows(TokenScope::Admin) {
                bail!("Hành động '{act}' yêu cầu token quyền 'admin'");
            }
            match act {
                "start" | "stop" | "restart" => {
                    let parsed: Action = act.parse().map_err(|e: String| anyhow!(e))?;
                    ctx.docker.action(target, parsed).await?;
                    ctx.db
                        .audit_best_effort(&ctx.actor, &format!("mcp_{act}"), Some(target), None);
                    Ok(format!("OK: {act} {target}"))
                }
                "backup" => {
                    let rec = backup::create_backup(&ctx.data_dir, &ctx.docker, target).await?;
                    ctx.db.audit_best_effort(
                        &ctx.actor,
                        "mcp_backup",
                        Some(&rec.stack),
                        Some(&rec.filename),
                    );
                    Ok(serde_json::to_string_pretty(&rec).unwrap_or_default())
                }
                "rollback" => {
                    let out = stacks::rollback_stack(&ctx.data_dir, target).await?;
                    ctx.learner.spawn_verify_resolution(
                        ctx.db.clone(),
                        ctx.docker.clone(),
                        target,
                        "Rollback stack qua MCP",
                    );
                    ctx.db
                        .audit_best_effort(&ctx.actor, "mcp_rollback", Some(target), None);
                    Ok(out)
                }
                "down" => {
                    let out = stacks::remove_stack(&ctx.data_dir, target).await?;
                    ctx.db
                        .audit_best_effort(&ctx.actor, "mcp_stack_down", Some(target), None);
                    Ok(out)
                }
                "clean_docker" => {
                    let res = ctx.docker.clean_run(CleanOptions::default()).await?;
                    let reclaimed = human_bytes(res.reclaimed_bytes);
                    ctx.learner.spawn_verify_resolution(
                        ctx.db.clone(),
                        ctx.docker.clone(),
                        "*",
                        format!("Dọn rác Docker qua MCP ({reclaimed})"),
                    );
                    ctx.db.audit_best_effort(
                        &ctx.actor,
                        "mcp_clean_docker",
                        Some("docker"),
                        Some(&reclaimed),
                    );
                    Ok(serde_json::to_string_pretty(&res).unwrap_or_default())
                }
                _ => bail!("Action không hỗ trợ: '{act}'"),
            }
        }

        _ => bail!("Tool chưa hỗ trợ"),
    }
}

async fn handle_one(ctx: &McpContext, req: Value) -> Option<Value> {
    let obj = match req.as_object() {
        Some(o) => o,
        None => return Some(rpc_err(Value::Null, -32600, "Invalid JSON-RPC request")),
    };
    let id = obj.get("id").cloned();
    let method = match obj.get("method").and_then(|v| v.as_str()) {
        Some(m) => m,
        None => {
            return id.map(|i| rpc_err(i, -32600, "Missing `method`"));
        }
    };
    let params = obj.get("params").cloned().unwrap_or(Value::Null);

    // JSON-RPC notifications have no `id` and expect no reply body.
    let id = id?;

    let resp = match method {
        "initialize" => {
            let negotiated = match params.get("protocolVersion").and_then(|v| v.as_str()) {
                Some("2025-03-26") => "2025-03-26",
                _ => PROTOCOL_VERSION,
            };
            rpc_ok(
                id,
                json!({
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "tinypanel",
                        "version": tiny_core::VERSION
                    }
                }),
            )
        }
        "ping" => rpc_ok(id, json!({})),
        "prompts/list" => rpc_ok(id, json!({ "prompts": [] })),
        "tools/list" => {
            let tools: Vec<Value> = TOOLS
                .iter()
                .filter(|t| ctx.scope.allows(t.scope))
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": (t.schema)(),
                    })
                })
                .collect();
            rpc_ok(id, json!({ "tools": tools }))
        }
        "tools/call" => {
            let Some(tname) = params.get("name").and_then(|v| v.as_str()) else {
                return Some(rpc_err(id, -32602, "Missing tool `name`"));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            rpc_ok(id, call_tool(ctx, tname, args).await)
        }
        "resources/list" => rpc_ok(
            id,
            json!({
                "resources": [
                    {
                        "uri": "tinypanel://vps/status",
                        "name": "VPS Status & Containers",
                        "mimeType": "application/json"
                    },
                    {
                        "uri": "tinypanel://kb/learned",
                        "name": "VPS Learned Knowledge Base",
                        "mimeType": "application/json"
                    }
                ]
            }),
        ),
        "resources/read" => {
            let Some(uri) = params.get("uri").and_then(|v| v.as_str()) else {
                return Some(rpc_err(id, -32602, "Missing resource `uri`"));
            };
            match uri {
                "tinypanel://vps/status" => match status_payload(ctx).await {
                    Ok(v) => rpc_ok(
                        id,
                        json!({
                            "contents": [{
                                "uri": uri,
                                "mimeType": "application/json",
                                "text": serde_json::to_string_pretty(&v).unwrap_or_default(),
                            }]
                        }),
                    ),
                    Err(e) => rpc_err(id, -32603, e.to_string()),
                },
                "tinypanel://kb/learned" => match ctx.db.list_kb_learned(200) {
                    Ok(list) => rpc_ok(
                        id,
                        json!({
                            "contents": [{
                                "uri": uri,
                                "mimeType": "application/json",
                                "text": serde_json::to_string_pretty(&list).unwrap_or_default(),
                            }]
                        }),
                    ),
                    Err(e) => rpc_err(id, -32603, e.to_string()),
                },
                _ => rpc_err(id, -32602, format!("Unknown resource URI: {uri}")),
            }
        }
        _ => rpc_err(id, -32601, format!("Method not found: {method}")),
    };
    Some(resp)
}

/// Handles either a single JSON-RPC request or a batch array.
pub async fn handle_rpc(ctx: &McpContext, req: Value) -> Option<Value> {
    if let Some(arr) = req.as_array() {
        let mut replies = Vec::new();
        for item in arr {
            if let Some(r) = handle_one(ctx, item.clone()).await {
                replies.push(r);
            }
        }
        if replies.is_empty() {
            None
        } else {
            Some(Value::Array(replies))
        }
    } else {
        handle_one(ctx, req).await
    }
}

/// Runs MCP over stdin/stdout (newline-delimited JSON-RPC 2.0) for `ssh root@vps tiny mcp`.
pub async fn run_stdio(data_dir: PathBuf, mode_arg: String) -> Result<()> {
    let db = Db::open_in_dir(&data_dir)?;
    let mode = commands::effective_mode(&db, &mode_arg);
    let docker = DockerService::connect();
    let ctx = McpContext {
        db,
        docker,
        data_dir,
        mode,
        metrics: None,
        learner: IncidentTracker::default(),
        scope: TokenScope::Admin,
        actor: "mcp:ssh".to_string(),
    };

    use std::io::{BufRead, Write};

    loop {
        let line_opt = tokio::task::spawn_blocking(|| -> Result<Option<String>> {
            let mut line = String::new();
            let stdin = std::io::stdin();
            let mut guard = stdin.lock();
            let n = guard.read_line(&mut line)?;
            if n == 0 {
                Ok(None)
            } else {
                Ok(Some(line))
            }
        })
        .await??;

        let Some(line) = line_opt else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(trimmed) {
            Ok(val) => handle_rpc(&ctx, val).await,
            Err(e) => Some(rpc_err(Value::Null, -32700, format!("Parse error: {e}"))),
        };
        if let Some(resp) = reply {
            let out = serde_json::to_string(&resp)?;
            let mut stdout = std::io::stdout().lock();
            stdout.write_all(out.as_bytes())?;
            stdout.write_all(b"\n")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx(scope: TokenScope) -> McpContext {
        let db = Db::open_in_memory().unwrap();
        McpContext {
            db,
            docker: DockerService::unavailable("test"),
            data_dir: std::env::temp_dir(),
            mode: "sidecar".into(),
            metrics: None,
            learner: IncidentTracker::default(),
            scope,
            actor: "mcp:test".into(),
        }
    }

    #[tokio::test]
    async fn stdio_rpc_enforces_scopes_and_kb() {
        let ctx = test_ctx(TokenScope::Read);
        let init = handle_rpc(
            &ctx,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
        )
        .await
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "tinypanel");

        // Notification has no id -> no reply.
        assert!(handle_rpc(
            &ctx,
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
        )
        .await
        .is_none());

        let list = handle_rpc(
            &ctx,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        )
        .await
        .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(names.contains(&"tiny_search_kb"));
        assert!(!names.contains(&"tiny_quick_deploy"));

        // Calling a deploy tool with read scope must return an error result.
        let denied = handle_rpc(
            &ctx,
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "tiny_quick_deploy", "arguments": { "template": "n8n" } }
            }),
        )
        .await
        .unwrap();
        assert_eq!(denied["result"]["isError"], true);

        let kb = handle_rpc(
            &ctx,
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "tiny_search_kb", "arguments": { "query": "umami", "lang": "vi" } }
            }),
        )
        .await
        .unwrap();
        assert_eq!(kb["result"]["isError"], false);
        assert!(kb["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Umami"));
    }
}
