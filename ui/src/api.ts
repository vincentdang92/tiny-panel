export interface DiskUsage {
  mount: string;
  fs: string;
  total: number;
  available: number;
  used_percent: number;
}

export interface Snapshot {
  ts: number;
  cpu_percent: number;
  cpu_count: number;
  load_avg: [number, number, number];
  mem_total: number;
  mem_used: number;
  mem_available: number;
  swap_total: number;
  swap_used: number;
  disks: DiskUsage[];
  net_rx_bps: number;
  net_tx_bps: number;
  uptime_secs: number;
}

export interface HistoryPoint {
  ts: number;
  cpu_percent: number;
  mem_percent: number;
  disk_percent: number;
  net_rx_bps: number;
  net_tx_bps: number;
}

export interface HostInfo {
  hostname: string | null;
  os: string | null;
  kernel: string | null;
  cpu_count: number | null;
  version: string;
  mode?: string;
}

export interface ContainerView {
  id: string;
  short_id: string;
  name: string;
  image: string;
  state: string;
  status: string;
  created: number;
  ports: string[];
  compose_project: string | null;
  mem_usage: number | null;
  mount_count: number;
}

export interface MountView {
  kind: string;
  name: string | null;
  source: string;
  destination: string;
  rw: boolean;
}

export interface EnvVar {
  key: string;
  value: string;
}

export interface ContainerDetail {
  id: string;
  name: string;
  image: string;
  state: string;
  health: string | null;
  exit_code: number | null;
  oom_killed: boolean;
  error: string | null;
  started_at: string | null;
  finished_at: string | null;
  restart_count: number;
  restart_policy: string | null;
  mem_limit: number | null;
  env: EnvVar[];
  ports: string[];
  networks: string[];
  mounts: MountView[];
}

export interface LogLine {
  stream: "stdout" | "stderr";
  text: string;
}

export interface AuditEntry {
  id: number;
  ts: number;
  actor: string;
  action: string;
  target: string | null;
  detail: string | null;
}

export interface AuditVerify {
  intact: boolean;
  entries?: number;
  broken_at?: number;
}

export type AiProvider = "gemini" | "openai" | "anthropic" | "deepseek" | "ollama";

export interface AiConfigView {
  configured: boolean;
  provider: AiProvider;
  model: string;
  base_url: string | null;
  has_key: boolean;
  key_preview: string | null;
  consent_given: boolean;
}

export interface DiagnosePreview {
  formatted: string;
  consent_given: boolean;
}

export interface DiagnosisRecord {
  id: number;
  ts: number;
  container_id: string;
  container_name: string;
  provider: string;
  model: string;
  exit_code: number | null;
  oom_killed: boolean;
  diagnosis: string;
}

export interface AlertsConfigView {
  telegram_enabled: boolean;
  has_bot_token: boolean;
  bot_token_preview: string | null;
  chat_id: string | null;
  has_webhook: boolean;
  webhook_preview: string | null;
  ram_threshold: number;
  disk_threshold: number;
  ai_on_crash: boolean;
}

export interface AlertRecord {
  id: number;
  ts: number;
  kind: string;
  target: string;
  message: string;
  sent: boolean;
}

export interface UsageBucket {
  total_count: number;
  active_count: number;
  total_bytes: number;
  reclaimable_bytes: number;
}

export interface OrphanVolume {
  name: string;
  size_bytes: number;
}

export interface CleanPreview {
  containers: UsageBucket;
  images: UsageBucket;
  build_cache: UsageBucket;
  volumes: UsageBucket;
  orphan_volumes: OrphanVolume[];
  reclaimable_total_bytes: number;
}

export interface CleanResult {
  containers_deleted: number;
  images_deleted: number;
  caches_deleted: number;
  reclaimed_bytes: number;
}

export interface DomainRecord {
  domain: string;
  container_name: string;
  container_port: number;
  created_at: number;
  basic_auth_user?: string | null;
}

export interface DomainsResponse {
  mode: string;
  caddy_running: boolean;
  domains: DomainRecord[];
  health?: Record<string, SiteHealth>;
}

/** Last site-watch probe for a domain (checked every minute, Standalone only). */
export interface SiteHealth {
  ok: boolean;
  status: number | null;
  error: string | null;
  cert_expires_at: number | null;
  checked_at: number;
  down_since: number | null;
}

export type AppCategory = "website" | "automation" | "tools" | "dev" | "database";

export interface AppTemplate {
  id: string;
  name: string;
  category: AppCategory;
  icon: string;
  description: string;
  description_en: string;
  default_port: number;
  service: string;
  ram_hint: string;
  web: boolean;
  compose_yml: string;
  env_text: string;
}

export interface QuickDeployRequest {
  template: string;
  name?: string;
  domain?: string;
  force_dns?: boolean;
  lang?: string;
}

export interface KbPlaybookView {
  id: string;
  name: string;
  default_login: string;
  volumes: string;
  quick_steps: string[];
  tips: string;
}

export interface KbCard {
  id: string;
  kind: "playbook" | "symptom" | string;
  tag: string;
  title: string;
  summary: string;
  steps: string[];
  tips: string | null;
  suggest_clean: boolean;
}

export interface LearnedKbRecord {
  id: number;
  fingerprint: string;
  app_hint: string;
  title: string;
  symptom: string;
  solution: string;
  source: string;
  verified_count: number;
  created_at: number;
  updated_at: number;
  last_hit_at: number;
}

export interface KbResponse {
  static_cards: KbCard[];
  playbooks: KbPlaybookView[];
  learned: LearnedKbRecord[];
  stats: {
    playbooks: number;
    symptoms: number;
    learned: number;
  };
}

export interface QuickDeployResult {
  stack: string;
  template: string;
  container: string | null;
  url: string | null;
  local_port: number;
  domain_error: string | null;
  playbook?: KbPlaybookView | null;
}

export type RiskLevel = "low" | "medium" | "high";

export interface ToolTraceStep {
  tool: string;
  target: string;
  summary: string;
  duration_ms: number;
  ok: boolean;
}

export interface ChatMsg {
  role: "user" | "assistant";
  content: string;
}

export type PlannedAction =
  | { type: "deploy_template"; template: string; name?: string | null; domain?: string | null }
  | { type: "container_action"; container: string; action: string }
  | { type: "attach_domain"; domain: string; container: string; port: number }
  | { type: "backup_stack"; stack: string }
  | { type: "update_stack"; stack: string }
  | { type: "rollback_stack"; stack: string }
  | { type: "clean_docker" }
  | { type: "diagnose"; container: string };

export interface PlanItem {
  action: PlannedAction;
  summary: string;
  risk: RiskLevel;
  warnings: string[];
}

export interface ChatReply {
  reply: string;
  actions: PlanItem[];
  fallback: boolean;
  lane: string;
  tool_trace: ToolTraceStep[];
  followups: string[];
}

export interface ChatHistoryRecord {
  id: number;
  ts: number;
  role: "user" | "assistant";
  content: string;
  lane: string;
  tool_trace: ToolTraceStep[];
  actions: PlanItem[];
  followups: string[];
}

export interface ActionResult {
  summary: string;
  ok: boolean;
  message: string;
  verified?: boolean | null;
  verify_note?: string | null;
}

export interface StackEnvItem {
  key: string;
  value: string;
  secret: boolean;
}

export interface StackInfo {
  name: string;
  compose_yml: string;
  env_text: string;
  env_items: StackEnvItem[];
  mem_limit: string | null;
  has_rollback: boolean;
}

export interface SecurityCheckResult {
  blockers: string[];
  warnings: string[];
  stateless: boolean;
  hardened_yml: string;
  with_volume_yml: string;
}

export interface StackUpdateResult {
  ok: boolean;
  healthy: boolean;
  can_rollback: boolean;
  output: string;
  backup?: string | null;
  rolled_back?: boolean;
}

export interface BackupRecord {
  stack: string;
  filename: string;
  size_bytes: number;
  created_at: number;
}

export type TokenScope = "read" | "deploy" | "admin";

export interface ApiTokenRecord {
  id: number;
  name: string;
  token_prefix: string;
  scope: TokenScope;
  created_at: number;
  last_used_at: number | null;
  expires_at: number | null;
}

export interface CreatedTokenResponse {
  token: string;
  record: ApiTokenRecord;
}

export interface PanelDomainResponse {
  panel_domain: string | null;
  caddy_running: boolean;
  mode: string;
  public_ip: string | null;
  entrance_slug: string | null;
  entrance_url: string | null;
  onboarding_pending: boolean;
}

export class ApiErr extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

let onUnauthorized: (() => void) | null = null;
export function setUnauthorizedHandler(fn: () => void) {
  onUnauthorized = fn;
}

export async function api<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    ...init,
    credentials: "same-origin",
    headers: {
      ...(init?.body ? { "Content-Type": "application/json" } : {}),
      ...init?.headers,
    },
  });
  if (res.status === 401 && path !== "/api/auth/login") {
    onUnauthorized?.();
  }
  const text = await res.text();
  let data: unknown = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = null;
  }
  if (!res.ok) {
    const msg =
      (data && typeof data === "object" && "error" in data && typeof (data as { error: unknown }).error === "string"
        ? (data as { error: string }).error
        : null) || `Lỗi HTTP ${res.status}`;
    throw new ApiErr(res.status, msg);
  }
  return data as T;
}

export function wsUrl(path: string): string {
  const proto = location.protocol === "https:" ? "wss:" : "ws:";
  return `${proto}//${location.host}${path}`;
}
