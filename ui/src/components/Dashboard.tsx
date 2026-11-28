import { Cpu, HardDrive, MemoryStick, Network } from "lucide-preact";
import type { ContainerView, HistoryPoint, Snapshot } from "../api";
import { formatBps, formatBytes, percent, stateBadge } from "../format";
import { Sparkline } from "./Sparkline";

interface Props {
  metrics: Snapshot | null;
  history: HistoryPoint[];
  containers: ContainerView[];
  dockerError: string | null;
  onSelectContainer: (id: string) => void;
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

export function Dashboard({ metrics, history, containers, dockerError, onSelectContainer }: Props) {
  if (!metrics) {
    return (
      <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-8 text-center text-sm text-zinc-400">
        Đang thu thập số liệu hệ thống…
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
      {/* 4 Metric Cards */}
      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        {/* CPU */}
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-1.5 font-medium"><Cpu size={14} class="text-emerald-400" /> CPU</span>
            <span>{metrics.cpu_count} nhân</span>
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

        {/* RAM */}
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
                : "không có"}
            </span>
          </div>
          <Sparkline values={memHist} max={100} color="#38bdf8" height={24} />
        </div>

        {/* Disk */}
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-1.5 font-medium"><HardDrive size={14} class="text-amber-400" /> Ổ đĩa {rootDisk?.mount ?? "/"}</span>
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
                Còn trống {formatBytes(rootDisk.available)} ({rootDisk.fs})
              </div>
            </>
          ) : (
            <div class="text-xs text-zinc-500">Không có thông tin ổ đĩa</div>
          )}
        </div>

        {/* Network */}
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-3">
          <div class="flex items-center justify-between text-xs text-zinc-400">
            <span class="flex items-center gap-1.5 font-medium"><Network size={14} class="text-violet-400" /> Mạng</span>
            <span>realtime</span>
          </div>
          <div class="grid grid-cols-2 gap-2 pt-0.5">
            <div>
              <div class="text-[11px] text-zinc-500">Nhận (RX)</div>
              <div class="text-base font-semibold tabular-nums text-emerald-400">{formatBps(metrics.net_rx_bps)}</div>
            </div>
            <div>
              <div class="text-[11px] text-zinc-500">Gửi (TX)</div>
              <div class="text-base font-semibold tabular-nums text-sky-400">{formatBps(metrics.net_tx_bps)}</div>
            </div>
          </div>
          <Sparkline values={netHist} max={0} color="#a78bfa" />
        </div>
      </div>

      {/* Disks + Top Containers */}
      <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
        <div class="lg:col-span-2 rounded-xl border border-zinc-800 bg-zinc-900/50 p-4">
          <div class="flex items-center justify-between mb-3">
            <h2 class="text-sm font-semibold text-zinc-200">Container tốn RAM nhiều nhất</h2>
            <span class="text-xs text-zinc-500">
              {containers.filter((c) => c.state === "running").length} đang chạy / {containers.length} tổng
            </span>
          </div>
          {dockerError ? (
            <div class="rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-300">
              {dockerError}
            </div>
          ) : topMem.length === 0 ? (
            <p class="text-xs text-zinc-500 py-4">Không có container nào đang chạy.</p>
          ) : (
            <div class="divide-y divide-zinc-800/70">
              {topMem.map((c) => {
                const badge = stateBadge(c.state);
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
          <h2 class="text-sm font-semibold text-zinc-200 mb-3">Phân vùng ổ đĩa</h2>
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
