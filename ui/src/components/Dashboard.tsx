import {
  Bell,
  Cpu,
  Globe,
  HardDrive,
  LayoutGrid,
  MemoryStick,
  MessageSquare,
  Network,
  Trash2,
} from "lucide-preact";
import type { ContainerView, HistoryPoint, Snapshot } from "../api";
import { formatBps, formatBytes, percent, stateBadge } from "../format";
import { useT } from "../i18n";
import { Sparkline } from "./Sparkline";

interface Props {
  metrics: Snapshot | null;
  history: HistoryPoint[];
  containers: ContainerView[];
  dockerError: string | null;
  onSelectContainer: (id: string) => void;
  onOpenApps: () => void;
  onOpenAssistant: () => void;
  onOpenDomains: () => void;
  onOpenClean: () => void;
  onOpenAlerts: () => void;
}

function MeterBar({ value, warn = 85 }: { value: number; warn?: number }) {
  const color =
    value >= 90 ? "bg-rose-500" : value >= warn ? "bg-amber-500" : "bg-emerald-500";
  return (
    <div class="h-1.5 w-full rounded-full bg-zinc-800 overflow-hidden">
      <div class={`h-full ${color} transition-all duration-300`} style={{ width: `${Math.min(100, value)}%` }} />
    </div>
  );
}

export function Dashboard({
  metrics,
  history,
  containers,
  dockerError,
  onSelectContainer,
  onOpenApps,
  onOpenAssistant,
  onOpenDomains,
  onOpenClean,
  onOpenAlerts,
}: Props) {
  const { t } = useT();
  if (!metrics) {
    return (
      <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-8 text-center text-sm text-zinc-400">
        {t.collectingMetrics}
      </div>
    );
  }

  const memPct = percent(metrics.mem_used, metrics.mem_total);
  const rootDisk = metrics.disks.find((d) => d.mount === "/") ?? metrics.disks[0];
  const diskPct = rootDisk?.used_percent ?? 0;
  const cpuHist = history.slice(-60).map((p) => p.cpu_percent);
  const memHist = history.slice(-60).map((p) => p.mem_percent);
  const netHist = history.slice(-60).map((p) => p.net_rx_bps + p.net_tx_bps);

  const topMem = [...containers]
    .filter((c) => c.state === "running")
    .sort((a, b) => (b.mem_usage ?? 0) - (a.mem_usage ?? 0))
    .slice(0, 6);

  return (
    <div class="space-y-6">
      {containers.length === 0 && !dockerError ? (
        <div class="rounded-xl border border-emerald-500/25 bg-zinc-900/60 p-5 space-y-4">
          <div>
            <h2 class="text-sm font-semibold text-zinc-100">{t.welcomeTitle}</h2>
            <p class="text-xs text-zinc-400 mt-1">{t.welcomeDesc}</p>
          </div>
          <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
            <button
              type="button"
              onClick={onOpenApps}
              class="rounded-xl border border-zinc-800 bg-zinc-950/70 hover:border-emerald-500/40 p-4 text-left space-y-1.5 transition cursor-pointer"
            >
              <div class="flex items-center gap-2 text-xs font-semibold text-emerald-300">
                <LayoutGrid size={15} /> {t.qaInstallApp}
              </div>
              <p class="text-[11px] text-zinc-400 leading-relaxed">{t.qaInstallAppSub}</p>
            </button>
            <button
              type="button"
              onClick={onOpenAssistant}
              class="rounded-xl border border-zinc-800 bg-zinc-950/70 hover:border-emerald-500/40 p-4 text-left space-y-1.5 transition cursor-pointer"
            >
              <div class="flex items-center gap-2 text-xs font-semibold text-sky-300">
                <MessageSquare size={15} /> {t.qaAskAssistant}
              </div>
              <p class="text-[11px] text-zinc-400 leading-relaxed">{t.qaAskAssistantSub}</p>
            </button>
            <button
              type="button"
              onClick={onOpenAlerts}
              class="rounded-xl border border-zinc-800 bg-zinc-950/70 hover:border-emerald-500/40 p-4 text-left space-y-1.5 transition cursor-pointer"
            >
              <div class="flex items-center gap-2 text-xs font-semibold text-amber-300">
                <Bell size={15} /> {t.qaSetupAlerts}
              </div>
              <p class="text-[11px] text-zinc-400 leading-relaxed">{t.qaSetupAlertsSub}</p>
            </button>
          </div>
        </div>
      ) : (
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onOpenApps}
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white cursor-pointer"
          >
            <LayoutGrid size={13} /> {t.qaInstallApp}
          </button>
          <button
            type="button"
            onClick={onOpenAssistant}
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-zinc-700 bg-zinc-900 hover:bg-zinc-800 text-xs font-medium text-zinc-200 cursor-pointer"
          >
            <MessageSquare size={13} class="text-emerald-400" /> {t.qaAskAssistant}
          </button>
          <button
            type="button"
            onClick={onOpenDomains}
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-zinc-800 bg-zinc-900/60 hover:bg-zinc-800 text-xs text-zinc-300 cursor-pointer"
          >
            <Globe size={13} /> {t.qaAttachDomain}
          </button>
          <button
            type="button"
            onClick={onOpenClean}
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-zinc-800 bg-zinc-900/60 hover:bg-zinc-800 text-xs text-zinc-300 cursor-pointer"
          >
            <Trash2 size={13} /> {t.qaCleanDisk}
          </button>
        </div>
      )}

      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-1.5 font-medium"><Cpu size={14} class="text-emerald-400" /> CPU</span>
            <span>{metrics.cpu_count} {t.cores}</span>
          </div>
          <div class="flex items-baseline justify-between">
            <span class="text-2xl font-semibold tabular-nums">{metrics.cpu_percent.toFixed(1)}%</span>
            <span class="text-[11px] text-zinc-500 font-mono">
              load {metrics.load_avg.map((l) => l.toFixed(2)).join(" ")}
            </span>
          </div>
          <MeterBar value={metrics.cpu_percent} />
          <Sparkline values={cpuHist} max={100} color="#10b981" />
        </div>

        <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-1.5 font-medium"><MemoryStick size={14} class="text-sky-400" /> RAM</span>
            <span>{memPct.toFixed(0)}%</span>
          </div>
          <div class="flex items-baseline justify-between">
            <span class="text-2xl font-semibold tabular-nums">{formatBytes(metrics.mem_used)}</span>
            <span class="text-xs text-zinc-400">/ {formatBytes(metrics.mem_total)}</span>
          </div>
          <MeterBar value={memPct} />
          <div class="flex items-center justify-between text-[11px] text-zinc-500">
            <span>
              Swap:{" "}
              {metrics.swap_total > 0
                ? `${formatBytes(metrics.swap_used)} / ${formatBytes(metrics.swap_total)}`
                : t.noSwap}
            </span>
          </div>
          <Sparkline values={memHist} max={100} color="#38bdf8" height={24} />
        </div>

        <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-1.5 font-medium"><HardDrive size={14} class="text-amber-400" /> {t.diskTitle} {rootDisk?.mount ?? "/"}</span>
            <span>{diskPct.toFixed(0)}%</span>
          </div>
          {rootDisk ? (
            <>
              <div class="flex items-baseline justify-between">
                <span class="text-2xl font-semibold tabular-nums">
                  {formatBytes(Math.max(0, rootDisk.total - rootDisk.available))}
                </span>
                <span class="text-xs text-zinc-400">/ {formatBytes(rootDisk.total)}</span>
              </div>
              <MeterBar value={diskPct} warn={80} />
              <div class="text-[11px] text-zinc-500">
                {t.diskFree} {formatBytes(rootDisk.available)} ({rootDisk.fs})
              </div>
            </>
          ) : (
            <div class="text-xs text-zinc-500">{t.noDiskInfo}</div>
          )}
        </div>

        <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-1.5 font-medium"><Network size={14} class="text-violet-400" /> {t.network}</span>
            <span>{t.live.toLowerCase()}</span>
          </div>
          <div class="grid grid-cols-2 gap-2 pt-0.5">
            <div>
              <div class="text-[11px] text-zinc-500">{t.netRx}</div>
              <div class="text-base font-semibold tabular-nums text-emerald-400">{formatBps(metrics.net_rx_bps)}</div>
            </div>
            <div>
              <div class="text-[11px] text-zinc-500">{t.netTx}</div>
              <div class="text-base font-semibold tabular-nums text-sky-400">{formatBps(metrics.net_tx_bps)}</div>
            </div>
          </div>
          <Sparkline values={netHist} max={0} color="#a78bfa" />
        </div>
      </div>

      <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
        <div class="lg:col-span-2 rounded-xl border border-zinc-800 bg-zinc-900/50 p-4">
          <div class="flex items-center justify-between mb-3">
            <h2 class="text-sm font-semibold text-zinc-200">{t.topMemTitle}</h2>
            <span class="text-xs text-zinc-500">
              {containers.filter((c) => c.state === "running").length} {t.runningCount} / {containers.length} {t.totalCount}
            </span>
          </div>
          {dockerError ? (
            <div class="rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-300">
              {dockerError}
            </div>
          ) : topMem.length === 0 ? (
            <p class="text-xs text-zinc-500 py-4">{t.noRunningContainers}</p>
          ) : (
            <div class="divide-y divide-zinc-800/70">
              {topMem.map((c) => {
                const badge = stateBadge(c.state, t);
                return (
                  <button
                    key={c.id}
                    onClick={() => onSelectContainer(c.id)}
                    class="w-full flex items-center justify-between py-2.5 px-2 -mx-2 rounded-lg hover:bg-zinc-800/50 text-left transition cursor-pointer"
                  >
                    <div class="min-w-0 pr-3">
                      <div class="flex items-center gap-2">
                        <span class="text-sm font-medium text-zinc-100 truncate">{c.name}</span>
                        <span class={`text-[10px] px-1.5 py-0.5 rounded border ${badge.cls}`}>
                          {badge.label}
                        </span>
                      </div>
                      <div class="text-xs text-zinc-500 truncate">{c.image}</div>
                    </div>
                    <div class="text-right shrink-0">
                      <div class="text-sm font-mono font-medium text-zinc-200">
                        {c.mem_usage != null ? formatBytes(c.mem_usage) : "—"}
                      </div>
                      <div class="text-[11px] text-zinc-500">{c.status}</div>
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4">
          <h2 class="text-sm font-semibold text-zinc-200 mb-3">{t.partitionsTitle}</h2>
          <div class="space-y-3">
            {metrics.disks.map((d) => (
              <div key={d.mount} class="space-y-1.5">
                <div class="flex items-center justify-between text-xs">
                  <span class="font-mono text-zinc-200 truncate">{d.mount}</span>
                  <span class="text-zinc-400 tabular-nums">{d.used_percent.toFixed(0)}%</span>
                </div>
                <MeterBar value={d.used_percent} warn={80} />
                <div class="flex justify-between text-[11px] text-zinc-500">
                  <span>{d.fs}</span>
                  <span>
                    {formatBytes(Math.max(0, d.total - d.available))} / {formatBytes(d.total)}
                  </span>
                </div>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
