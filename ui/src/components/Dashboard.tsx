import {
  Activity,
  Bell,
  ChevronRight,
  Cpu,
  ExternalLink,
  Globe,
  HardDrive,
  LayoutGrid,
  MemoryStick,
  MessageSquare,
  Network,
  Server,
  Trash2,
} from "lucide-preact";
import type {
  AuditEntry,
  ContainerView,
  DomainRecord,
  HistoryPoint,
  HostInfo,
  Snapshot,
} from "../api";
import {
  formatBps,
  formatBytes,
  formatDuration,
  formatTime,
  percent,
  stateBadge,
} from "../format";
import { useT } from "../i18n";
import { PerformanceChart, Sparkline } from "./Sparkline";

interface Props {
  metrics: Snapshot | null;
  history: HistoryPoint[];
  containers: ContainerView[];
  dockerError: string | null;
  host: HostInfo | null;
  domains: DomainRecord[];
  recentAudit: AuditEntry[];
  onSelectContainer: (id: string) => void;
  onOpenApps: () => void;
  onOpenAssistant: () => void;
  onOpenDomains: () => void;
  onOpenClean: () => void;
  onOpenAlerts: () => void;
  onOpenAudit: () => void;
}

function MeterBar({ value, warn = 85 }: { value: number; warn?: number }) {
  const color =
    value >= 90 ? "bg-rose-500" : value >= warn ? "bg-amber-500" : "bg-emerald-500";
  return (
    <div class="h-1.5 w-full rounded-full bg-zinc-800/90 overflow-hidden">
      <div
        class={`h-full ${color} transition-all duration-300`}
        style={{ width: `${Math.min(100, value)}%` }}
      />
    </div>
  );
}

export function Dashboard({
  metrics,
  history,
  containers,
  dockerError,
  host,
  domains,
  recentAudit,
  onSelectContainer,
  onOpenApps,
  onOpenAssistant,
  onOpenDomains,
  onOpenClean,
  onOpenAlerts,
  onOpenAudit,
}: Props) {
  const { lang, t } = useT();
  if (!metrics) {
    return (
      <div class="tp-card p-8 text-center text-sm text-zinc-400">
        {t.collectingMetrics}
      </div>
    );
  }

  const memPct = percent(metrics.mem_used, metrics.mem_total);
  const rootDisk = metrics.disks.find((d) => d.mount === "/") ?? metrics.disks[0];
  const diskPct = rootDisk?.used_percent ?? 0;

  const recentHist = history.slice(-60);
  const cpuHist = recentHist.map((p) => p.cpu_percent);
  const memHist = recentHist.map((p) => p.mem_percent);
  const diskHist = recentHist.map((p) => p.disk_percent);
  const netHist = recentHist.map((p) => p.net_rx_bps + p.net_tx_bps);

  const domainByContainer = new Map<string, string>();
  for (const d of domains) {
    if (!domainByContainer.has(d.container_name)) {
      domainByContainer.set(d.container_name, d.domain);
    }
  }

  const topApps = [...containers]
    .sort((a, b) => {
      const ar = a.state === "running" ? 1 : 0;
      const br = b.state === "running" ? 1 : 0;
      if (ar !== br) return br - ar;
      return (b.mem_usage ?? 0) - (a.mem_usage ?? 0);
    })
    .slice(0, 7);

  const runningCount = containers.filter((c) => c.state === "running").length;
  const isStandalone = host?.mode === "standalone";

  return (
    <div class="space-y-5">
      {containers.length === 0 && !dockerError && (
        <div class="tp-card border-emerald-500/25 p-5 space-y-4">
          <div>
            <h2 class="text-sm font-semibold text-zinc-100">{t.welcomeTitle}</h2>
            <p class="text-xs text-zinc-400 mt-1">{t.welcomeDesc}</p>
          </div>
          <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
            <button
              type="button"
              onClick={onOpenApps}
              class="rounded-xl border border-zinc-800 bg-zinc-950/75 hover:border-emerald-500/40 p-4 text-left space-y-1.5 transition cursor-pointer"
            >
              <div class="flex items-center gap-2 text-xs font-semibold text-emerald-300">
                <LayoutGrid size={15} /> {t.qaInstallApp}
              </div>
              <p class="text-[11px] text-zinc-400 leading-relaxed">{t.qaInstallAppSub}</p>
            </button>
            <button
              type="button"
              onClick={onOpenAssistant}
              class="rounded-xl border border-zinc-800 bg-zinc-950/75 hover:border-emerald-500/40 p-4 text-left space-y-1.5 transition cursor-pointer"
            >
              <div class="flex items-center gap-2 text-xs font-semibold text-sky-300">
                <MessageSquare size={15} /> {t.qaAskAssistant}
              </div>
              <p class="text-[11px] text-zinc-400 leading-relaxed">{t.qaAskAssistantSub}</p>
            </button>
            <button
              type="button"
              onClick={onOpenAlerts}
              class="rounded-xl border border-zinc-800 bg-zinc-950/75 hover:border-emerald-500/40 p-4 text-left space-y-1.5 transition cursor-pointer"
            >
              <div class="flex items-center gap-2 text-xs font-semibold text-amber-300">
                <Bell size={15} /> {t.qaSetupAlerts}
              </div>
              <p class="text-[11px] text-zinc-400 leading-relaxed">{t.qaSetupAlertsSub}</p>
            </button>
          </div>
        </div>
      )}

      {/* Row 1: 4 Bento KPI Cards */}
      <div class="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-4">
        <div class="tp-card p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-2 font-medium text-zinc-300">
              <span class="h-6 w-6 rounded-lg bg-emerald-500/15 border border-emerald-500/25 flex items-center justify-center text-emerald-400">
                <Cpu size={13} />
              </span>
              CPU
            </span>
            <span class="font-mono text-[11px]">{metrics.cpu_count} {t.cores}</span>
          </div>
          <div class="flex items-baseline justify-between">
            <span class="text-2xl font-semibold tracking-tight tabular-nums text-zinc-50">
              {metrics.cpu_percent.toFixed(1)}%
            </span>
            <span class="text-[11px] text-zinc-500 font-mono">
              load {metrics.load_avg[0].toFixed(2)}
            </span>
          </div>
          <Sparkline values={cpuHist} max={100} color="#10b981" height={34} />
        </div>

        <div class="tp-card p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-2 font-medium text-zinc-300">
              <span class="h-6 w-6 rounded-lg bg-sky-500/15 border border-sky-500/25 flex items-center justify-center text-sky-400">
                <MemoryStick size={13} />
              </span>
              RAM
            </span>
            <span class="font-mono text-[11px]">{memPct.toFixed(0)}%</span>
          </div>
          <div class="flex items-baseline justify-between">
            <span class="text-2xl font-semibold tracking-tight tabular-nums text-zinc-50">
              {formatBytes(metrics.mem_used)}
            </span>
            <span class="text-xs text-zinc-400">/ {formatBytes(metrics.mem_total)}</span>
          </div>
          <Sparkline values={memHist} max={100} color="#38bdf8" height={34} />
        </div>

        <div class="tp-card p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-2 font-medium text-zinc-300">
              <span class="h-6 w-6 rounded-lg bg-amber-500/15 border border-amber-500/25 flex items-center justify-center text-amber-400">
                <HardDrive size={13} />
              </span>
              {t.diskTitle} {rootDisk?.mount ?? "/"}
            </span>
            <span class="font-mono text-[11px]">{diskPct.toFixed(0)}%</span>
          </div>
          {rootDisk ? (
            <>
              <div class="flex items-baseline justify-between">
                <span class="text-2xl font-semibold tracking-tight tabular-nums text-zinc-50">
                  {formatBytes(Math.max(0, rootDisk.total - rootDisk.available))}
                </span>
                <span class="text-xs text-zinc-400">/ {formatBytes(rootDisk.total)}</span>
              </div>
              <Sparkline values={diskHist} max={100} color="#f59e0b" height={34} />
            </>
          ) : (
            <div class="text-xs text-zinc-500">{t.noDiskInfo}</div>
          )}
        </div>

        <div class="tp-card p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-2 font-medium text-zinc-300">
              <span class="h-6 w-6 rounded-lg bg-violet-500/15 border border-violet-500/25 flex items-center justify-center text-violet-400">
                <Network size={13} />
              </span>
              {t.network}
            </span>
            <span class="inline-flex items-center gap-1 text-[10px] font-mono text-emerald-400">
              <span class="h-1.5 w-1.5 rounded-full bg-emerald-400 animate-pulse" />
              {t.live.toLowerCase()}
            </span>
          </div>
          <div class="grid grid-cols-2 gap-2">
            <div>
              <div class="text-[10px] text-zinc-500 uppercase tracking-wider">{t.netRx}</div>
              <div class="text-sm font-semibold tabular-nums text-emerald-400">
                {formatBps(metrics.net_rx_bps)}
              </div>
            </div>
            <div>
              <div class="text-[10px] text-zinc-500 uppercase tracking-wider">{t.netTx}</div>
              <div class="text-sm font-semibold tabular-nums text-sky-400">
                {formatBps(metrics.net_tx_bps)}
              </div>
            </div>
          </div>
          <Sparkline values={netHist} max={0} color="#a78bfa" height={34} />
        </div>
      </div>

      {/* Row 2: Performance Chart (2/3) + Quick Actions & Server Specs (1/3) */}
      <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
        <div class="lg:col-span-2 tp-card p-5 flex flex-col justify-between gap-4">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 class="text-sm font-semibold text-zinc-100 flex items-center gap-2">
                <Activity size={15} class="text-emerald-400" />
                {t.perfTitle}
              </h2>
              <p class="text-xs text-zinc-500 mt-0.5">{t.perfSub}</p>
            </div>
            <div class="flex items-center gap-3 text-xs font-mono">
              <span class="inline-flex items-center gap-1.5 text-zinc-300">
                <span class="h-2 w-2 rounded-full bg-emerald-500" />
                CPU {metrics.cpu_percent.toFixed(1)}%
              </span>
              <span class="inline-flex items-center gap-1.5 text-zinc-300">
                <span class="h-2 w-2 rounded-full bg-sky-400" />
                RAM {memPct.toFixed(0)}%
              </span>
            </div>
          </div>

          <PerformanceChart history={history.slice(-75)} />
        </div>

        <div class="space-y-4">
          <div class="tp-card p-4 space-y-2">
            <div class="text-[11px] font-semibold uppercase tracking-wider text-zinc-500 px-1 mb-1">
              {t.qaInstallApp} / Actions
            </div>
            {(
              [
                {
                  label: t.qaInstallApp,
                  Icon: LayoutGrid,
                  cls: "text-emerald-400 bg-emerald-500/12 border-emerald-500/25",
                  onClick: onOpenApps,
                },
                {
                  label: t.qaAskAssistant,
                  Icon: MessageSquare,
                  cls: "text-sky-400 bg-sky-500/12 border-sky-500/25",
                  onClick: onOpenAssistant,
                },
                {
                  label: t.qaAttachDomain,
                  Icon: Globe,
                  cls: "text-teal-400 bg-teal-500/12 border-teal-500/25",
                  onClick: onOpenDomains,
                },
                {
                  label: t.qaCleanDisk,
                  Icon: Trash2,
                  cls: "text-amber-400 bg-amber-500/12 border-amber-500/25",
                  onClick: onOpenClean,
                },
              ] as const
            ).map(({ label, Icon, cls, onClick }) => (
              <button
                key={label}
                type="button"
                onClick={onClick}
                class="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl border border-zinc-800/80 bg-zinc-950/60 hover:border-emerald-500/35 hover:bg-zinc-900 text-xs font-medium text-zinc-200 transition cursor-pointer"
              >
                <span class="flex items-center gap-2.5 min-w-0">
                  <span class={`h-6 w-6 rounded-lg border flex items-center justify-center shrink-0 ${cls}`}>
                    <Icon size={13} />
                  </span>
                  <span class="truncate">{label}</span>
                </span>
                <ChevronRight size={14} class="text-zinc-500 shrink-0" />
              </button>
            ))}
          </div>

          <div class="tp-card p-4 space-y-2.5">
            <h3 class="text-xs font-semibold text-zinc-200 flex items-center gap-1.5">
              <Server size={13} class="text-emerald-400" />
              {t.specsTitle}
            </h3>
            <dl class="space-y-1.5 text-xs">
              <div class="flex items-center justify-between gap-2">
                <dt class="text-zinc-500">{t.specHost}</dt>
                <dd class="font-mono text-zinc-200 truncate">{host?.hostname ?? "vps"}</dd>
              </div>
              <div class="flex items-center justify-between gap-2">
                <dt class="text-zinc-500">{t.specOs}</dt>
                <dd class="text-zinc-300 truncate max-w-[180px]">{host?.os ?? "Linux"}</dd>
              </div>
              <div class="flex items-center justify-between gap-2">
                <dt class="text-zinc-500">{t.specKernel}</dt>
                <dd class="font-mono text-zinc-400 truncate max-w-[180px]">{host?.kernel ?? "—"}</dd>
              </div>
              <div class="flex items-center justify-between gap-2">
                <dt class="text-zinc-500">Swap</dt>
                <dd class="font-mono text-zinc-300">
                  {metrics.swap_total > 0
                    ? `${formatBytes(metrics.swap_used)} / ${formatBytes(metrics.swap_total)}`
                    : t.noSwap}
                </dd>
              </div>
              <div class="flex items-center justify-between gap-2">
                <dt class="text-zinc-500">{t.specMode}</dt>
                <dd>
                  <span
                    class={`text-[10px] px-2 py-0.5 rounded-full border font-medium ${
                      isStandalone
                        ? "border-emerald-500/30 bg-emerald-500/12 text-emerald-300"
                        : "border-sky-500/30 bg-sky-500/12 text-sky-300"
                    }`}
                  >
                    {isStandalone ? t.modeStandalone : t.modeSidecar}
                  </span>
                </dd>
              </div>
              <div class="flex items-center justify-between gap-2">
                <dt class="text-zinc-500">{t.specUptime}</dt>
                <dd class="font-mono text-zinc-300">{formatDuration(metrics.uptime_secs, lang)}</dd>
              </div>
            </dl>
          </div>
        </div>
      </div>

      {/* Row 3: Applications & Containers (2/3) + Recent Activity (1/3) */}
      <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
        <div class="lg:col-span-2 tp-card p-5 space-y-3">
          <div class="flex items-center justify-between">
            <h2 class="text-sm font-semibold text-zinc-100">{t.activeAppsTitle}</h2>
            <span class="text-xs text-zinc-500 font-mono">
              {runningCount} {t.runningCount} / {containers.length} {t.totalCount}
            </span>
          </div>

          {dockerError ? (
            <div class="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-300">
              {dockerError}
            </div>
          ) : topApps.length === 0 ? (
            <p class="text-xs text-zinc-500 py-6 text-center">{t.noRunningContainers}</p>
          ) : (
            <div class="divide-y divide-zinc-800/70">
              {topApps.map((c) => {
                const badge = stateBadge(c.state, t);
                const mappedDomain = domainByContainer.get(c.name);
                const ramPct =
                  c.mem_usage != null ? percent(c.mem_usage, metrics.mem_total) : 0;
                return (
                  <div
                    key={c.id}
                    class="flex items-center justify-between gap-3 py-2.5 px-2 -mx-2 rounded-xl hover:bg-zinc-800/45 transition"
                  >
                    <button
                      type="button"
                      onClick={() => onSelectContainer(c.id)}
                      class="min-w-0 flex-1 text-left cursor-pointer"
                    >
                      <div class="flex flex-wrap items-center gap-2">
                        <span
                          class={`h-2 w-2 rounded-full shrink-0 ${
                            c.state === "running" ? "bg-emerald-400" : "bg-zinc-500"
                          }`}
                        />
                        <span class="text-sm font-medium text-zinc-100 truncate">{c.name}</span>
                        <span class={`text-[10px] px-1.5 py-0.5 rounded border ${badge.cls}`}>
                          {badge.label}
                        </span>
                        {c.compose_project && (
                          <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-zinc-800/80 text-zinc-400">
                            {c.compose_project}
                          </span>
                        )}
                        <span
                          class={`text-[10px] px-1.5 py-0.5 rounded border ${
                            c.mount_count > 0
                              ? "border-sky-500/25 bg-sky-500/10 text-sky-300"
                              : "border-amber-500/25 bg-amber-500/10 text-amber-300"
                          }`}
                        >
                          {c.mount_count > 0 ? `💾 ${c.mount_count}` : "Stateless"}
                        </span>
                      </div>
                      <div class="text-[11px] text-zinc-500 font-mono truncate pl-4 mt-0.5">
                        {c.image}
                      </div>
                    </button>

                    <div class="flex items-center gap-3 shrink-0">
                      {mappedDomain && (
                        <a
                          href={`https://${mappedDomain}`}
                          target="_blank"
                          rel="noreferrer"
                          class="hidden sm:inline-flex items-center gap-1 px-2 py-1 rounded-lg border border-emerald-500/25 bg-emerald-500/10 text-[11px] font-mono text-emerald-300 hover:bg-emerald-500/20"
                        >
                          {mappedDomain}
                          <ExternalLink size={11} />
                        </a>
                      )}
                      <div class="w-24 text-right space-y-1">
                        <div class="text-xs font-mono font-medium text-zinc-200 tabular-nums">
                          {c.mem_usage != null ? formatBytes(c.mem_usage) : "—"}
                        </div>
                        <MeterBar value={ramPct} />
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div class="tp-card p-5 space-y-3">
          <div class="flex items-center justify-between">
            <h2 class="text-sm font-semibold text-zinc-100">{t.recentActivityTitle}</h2>
            <button
              type="button"
              onClick={onOpenAudit}
              class="text-xs text-emerald-400 hover:text-emerald-300 cursor-pointer"
            >
              {t.viewAllAudit}
            </button>
          </div>

          {recentAudit.length === 0 ? (
            <p class="text-xs text-zinc-500 py-6 text-center">{t.noAuditYet}</p>
          ) : (
            <div class="space-y-3">
              {recentAudit.slice(0, 6).map((a) => (
                <div key={a.id} class="flex items-start gap-2.5 text-xs">
                  <span class="mt-1.5 h-1.5 w-1.5 rounded-full bg-emerald-400 shrink-0" />
                  <div class="min-w-0 flex-1">
                    <div class="text-zinc-200 truncate">
                      <span class="font-medium">{a.actor}</span>{" "}
                      <span class="text-zinc-400">·</span>{" "}
                      <span class="font-mono text-[11px] text-emerald-300">{a.action}</span>
                      {a.target && (
                        <>
                          {" "}
                          <span class="text-zinc-400">→ {a.target}</span>
                        </>
                      )}
                    </div>
                    <div class="text-[11px] text-zinc-500 font-mono">
                      {formatTime(a.ts, lang)}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
