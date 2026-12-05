import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  AlertTriangle,
  Archive,
  ArrowLeft,
  CheckCircle2,
  Copy,
  Download,
  ExternalLink,
  HardDrive,
  Play,
  Plus,
  RefreshCw,
  RotateCw,
  Search,
  SlidersHorizontal,
  Square,
  Stethoscope,
  Terminal,
  ThumbsUp,
  Trash2,
} from "lucide-preact";
import {
  api,
  ApiErr,
  wsUrl,
  type ContainerDetail,
  type ContainerView,
  type DiagnosePreview,
  type DiagnosisRecord,
  type DomainRecord,
  type LogLine,
  type StackInfo,
} from "../api";
import { formatBytes, formatTime, percent, stateBadge } from "../format";
import { useT } from "../i18n";
import { DeployModal } from "./DeployModal";
import { StackDrawer } from "./StackDrawer";
import { useUi } from "./UiKit";

interface Props {
  containers: ContainerView[];
  dockerError: string | null;
  selectedId: string | null;
  domains?: DomainRecord[];
  memTotal?: number | null;
  onSelect: (id: string | null) => void;
  onRefresh: () => void;
  onOpenAiSettings: () => void;
}

export function Containers({
  containers,
  dockerError,
  selectedId,
  domains = [],
  memTotal = null,
  onSelect,
  onRefresh,
  onOpenAiSettings,
}: Props) {
  const { t } = useT();
  const ui = useUi();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<"all" | "running" | "stopped">("all");
  const [busyId, setBusyId] = useState<string | null>(null);
  const [showDeploy, setShowDeploy] = useState(false);
  const [editStack, setEditStack] = useState<StackInfo | null>(null);
  const [manageStack, setManageStack] = useState<StackInfo | null>(null);
  const [detailTab, setDetailTab] = useState<"logs" | "info" | "doctor">("logs");
  const [stacks, setStacks] = useState<StackInfo[]>([]);

  const loadStacks = () => {
    api<StackInfo[]>("/api/stacks").then(setStacks).catch(() => {});
  };
  useEffect(loadStacks, []);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return containers.filter((c) => {
      if (filter === "running" && c.state !== "running") return false;
      if (filter === "stopped" && c.state === "running") return false;
      if (!q) return true;
      return (
        c.name.toLowerCase().includes(q) ||
        c.image.toLowerCase().includes(q) ||
        (c.compose_project?.toLowerCase().includes(q) ?? false)
      );
    });
  }, [containers, query, filter]);

  async function runAction(c: ContainerView, action: "start" | "stop" | "restart") {
    if (action !== "start") {
      const ok = await ui.confirm({
        title: `${action === "stop" ? t.confirmStopTitle : t.confirmRestartTitle} (${c.name})`,
        description: action === "stop" ? t.confirmStopDesc : t.confirmRestartDesc,
        confirmLabel: action === "stop" ? t.actStop : t.actRestart,
        danger: action === "stop",
      });
      if (!ok) return;
    }
    setBusyId(c.id);
    try {
      await api(`/api/containers/${encodeURIComponent(c.id)}/actions/${action}`, { method: "POST" });
      ui.toast("ok", `${c.name}: ${action} OK`);
      onRefresh();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setBusyId(null);
    }
  }

  async function removeStack(s: StackInfo) {
    const ok = await ui.confirm({
      title: `${t.confirmRemoveStackTitle} (${s.name})`,
      description: t.confirmRemoveStackDesc,
      confirmLabel: t.remove,
      danger: true,
    });
    if (!ok) return;
    try {
      await api(`/api/stacks/${encodeURIComponent(s.name)}`, { method: "DELETE" });
      ui.toast("ok", `${t.stackRemoved} (${s.name})`);
      loadStacks();
      onRefresh();
    } catch (e) {
      ui.toast("err", e instanceof ApiErr ? e.message : "Error");
    }
  }

  if (selectedId) {
    return (
      <ContainerDetailView
        id={selectedId}
        initialTab={detailTab}
        onBack={() => {
          setDetailTab("logs");
          onSelect(null);
        }}
        onRefresh={onRefresh}
        onOpenAiSettings={onOpenAiSettings}
      />
    );
  }

  return (
    <div class="space-y-4">
      <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div class="relative flex-1 max-w-md">
          <Search size={15} class="absolute left-3 top-1/2 -translate-y-1/2 text-zinc-500" />
          <input
            type="text"
            placeholder={t.searchContainers}
            value={query}
            onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
            class="w-full rounded-lg border border-zinc-800 bg-zinc-900/70 pl-9 pr-3 py-1.5 text-sm text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500 focus:outline-none"
          />
        </div>
        <div class="flex items-center gap-2">
          {(
            [
              ["all", t.filterAll],
              ["running", t.filterRunning],
              ["stopped", t.filterStopped],
            ] as const
          ).map(([k, label]) => (
            <button
              key={k}
              onClick={() => setFilter(k)}
              class={`px-3 py-1.5 rounded-lg text-xs font-medium border transition cursor-pointer ${
                filter === k
                  ? "bg-zinc-800 border-zinc-700 text-zinc-100"
                  : "border-transparent text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {label}
            </button>
          ))}
          <button
            onClick={onRefresh}
            title={t.refresh}
            class="p-1.5 rounded-lg border border-zinc-800 text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800/60 transition cursor-pointer"
          >
            <RefreshCw size={15} />
          </button>
          <button
            onClick={() => {
              setEditStack(null);
              setShowDeploy(true);
            }}
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white cursor-pointer"
          >
            <Plus size={14} /> {t.deployApp}
          </button>
        </div>
      </div>

      {dockerError ? (
        <div class="rounded-xl border border-amber-500/30 bg-amber-500/10 p-4 text-sm text-amber-300">
          {dockerError}
        </div>
      ) : filtered.length === 0 ? (
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-8 text-center text-sm text-zinc-500">
          {t.noContainersMatch}
        </div>
      ) : (
        <div class="tp-card overflow-x-auto">
          <table class="w-full text-left text-sm">
            <thead class="border-b border-zinc-800 text-xs text-zinc-400 bg-zinc-900/70">
              <tr>
                <th class="py-3 px-4 font-medium">{t.colContainer}</th>
                <th class="py-3 px-3 font-medium">{t.colStatus}</th>
                <th class="py-3 px-3 font-medium text-right">{t.colRam}</th>
                <th class="py-3 px-3 font-medium hidden md:table-cell">{t.colPort}</th>
                <th class="py-3 px-4 font-medium text-right">{t.colActions}</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-zinc-800/70">
              {filtered.map((c) => {
                const badge = stateBadge(c.state, t);
                const busy = busyId === c.id;
                const mapped = domains.find((d) => d.container_name === c.name);
                const ramPct =
                  c.mem_usage != null && memTotal ? percent(c.mem_usage, memTotal) : 0;
                return (
                  <tr key={c.id} class="hover:bg-zinc-900/70 transition">
                    <td class="py-3 px-4">
                      <button
                        onClick={() => onSelect(c.id)}
                        class="text-left group cursor-pointer"
                      >
                        <div class="font-medium text-zinc-100 group-hover:text-emerald-400 transition flex items-center gap-2">
                          <span
                            class={`h-2 w-2 rounded-full shrink-0 ${
                              c.state === "running" ? "bg-emerald-400" : "bg-zinc-500"
                            }`}
                          />
                          <span>{c.name}</span>
                          {c.compose_project && (
                            <span class="text-[10px] px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-400">
                              {c.compose_project}
                            </span>
                          )}
                        </div>
                        <div class="text-xs text-zinc-500 font-mono truncate max-w-xs pl-4">
                          {c.image}
                        </div>
                      </button>
                    </td>
                    <td class="py-3 px-3">
                      <div class="flex flex-wrap items-center gap-1.5">
                        <span
                          class={`inline-flex items-center gap-1.5 text-[11px] px-2 py-0.5 rounded-full border ${badge.cls}`}
                        >
                          <span
                            class={`h-1.5 w-1.5 rounded-full ${
                              c.state === "running"
                                ? "bg-emerald-400"
                                : c.state === "dead"
                                  ? "bg-rose-400"
                                  : "bg-zinc-400"
                            }`}
                          />
                          {badge.label}
                        </span>
                        <button
                          type="button"
                          onClick={() => {
                            setDetailTab("info");
                            onSelect(c.id);
                          }}
                          class={`inline-flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded-md border cursor-pointer transition ${
                            c.mount_count > 0
                              ? "border-sky-500/25 bg-sky-500/10 text-sky-300 hover:bg-sky-500/20"
                              : "border-amber-500/30 bg-amber-500/10 text-amber-300 hover:bg-amber-500/20"
                          }`}
                        >
                          {c.mount_count > 0 ? (
                            <>
                              <HardDrive size={10} />
                              {t.persistentBadge} ({c.mount_count})
                            </>
                          ) : (
                            <>
                              <AlertTriangle size={10} />
                              {t.statelessBadge}
                            </>
                          )}
                        </button>
                      </div>
                      <div class="text-[11px] text-zinc-500 mt-0.5">{c.status}</div>
                    </td>
                    <td class="py-3 px-3 text-right font-mono text-xs text-zinc-300 tabular-nums">
                      <div>{c.mem_usage != null ? formatBytes(c.mem_usage) : "—"}</div>
                      {c.mem_usage != null && memTotal != null && (
                        <div class="mt-1 ml-auto w-20 h-1 rounded-full bg-zinc-800 overflow-hidden">
                          <div
                            class="h-full bg-emerald-500"
                            style={{ width: `${Math.min(100, ramPct)}%` }}
                          />
                        </div>
                      )}
                    </td>
                    <td class="py-3 px-3 hidden md:table-cell">
                      <div class="flex flex-wrap gap-1 max-w-xs">
                        {mapped && (
                          <a
                            href={`https://${mapped.domain}`}
                            target="_blank"
                            rel="noreferrer"
                            class="inline-flex items-center gap-1 text-[11px] font-mono px-2 py-0.5 rounded bg-emerald-500/12 border border-emerald-500/25 text-emerald-300 hover:bg-emerald-500/20"
                          >
                            {mapped.domain}
                            <ExternalLink size={10} />
                          </a>
                        )}
                        {c.ports.slice(0, 3).map((p) => (
                          <span key={p} class="text-[11px] font-mono px-1.5 py-0.5 rounded bg-zinc-800/80 text-zinc-300">
                            {p}
                          </span>
                        ))}
                        {c.ports.length > 3 && (
                          <span class="text-[11px] text-zinc-500">+{c.ports.length - 3}</span>
                        )}
                      </div>
                    </td>
                    <td class="py-3 px-4 text-right whitespace-nowrap">
                      <div class="inline-flex items-center rounded-xl border border-zinc-800 bg-zinc-950/70 p-0.5 gap-0.5">
                        {c.state !== "running" ? (
                          <button
                            disabled={busy}
                            onClick={() => runAction(c, "start")}
                            title={t.actStart}
                            class="p-1.5 rounded-lg text-emerald-400 hover:bg-emerald-500/15 disabled:opacity-40 cursor-pointer"
                          >
                            <Play size={14} />
                          </button>
                        ) : (
                          <button
                            disabled={busy}
                            onClick={() => runAction(c, "stop")}
                            title={t.actStop}
                            class="p-1.5 rounded-lg text-rose-400 hover:bg-rose-500/15 disabled:opacity-40 cursor-pointer"
                          >
                            <Square size={14} />
                          </button>
                        )}
                        <button
                          disabled={busy}
                          onClick={() => runAction(c, "restart")}
                          title={t.actRestart}
                          class="p-1.5 rounded-lg text-zinc-300 hover:bg-zinc-800 disabled:opacity-40 cursor-pointer"
                        >
                          <RotateCw size={14} />
                        </button>
                        <button
                          onClick={() => onSelect(c.id)}
                          title={t.actLogs}
                          class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800 cursor-pointer"
                        >
                          <Terminal size={14} />
                        </button>
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}

      {stacks.length > 0 && (
        <div class="tp-card p-4 space-y-3">
          <h3 class="text-xs font-semibold text-zinc-200">{t.stacksTitle}</h3>
          <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
            {stacks.map((s) => (
              <div
                key={s.name}
                class="rounded-xl border border-zinc-800 bg-zinc-950/70 p-3 flex items-center justify-between gap-2"
              >
                <div class="min-w-0">
                  <div class="flex items-center gap-1.5">
                    <span class="font-mono text-xs font-semibold text-zinc-100 truncate">
                      {s.name}
                    </span>
                    {s.mem_limit && (
                      <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-400">
                        {s.mem_limit}
                      </span>
                    )}
                  </div>
                  <div class="flex items-center gap-2 mt-1 text-[10px] text-zinc-500">
                    <span>{s.env_items.length} env</span>
                    {s.has_rollback && (
                      <span class="text-amber-300">· {t.rollbackReadyBadge}</span>
                    )}
                  </div>
                </div>
                <div class="flex items-center gap-1 shrink-0">
                  <button
                    type="button"
                    onClick={() => setManageStack(s)}
                    class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-emerald-500/15 hover:bg-emerald-500/25 border border-emerald-500/30 text-[11px] font-medium text-emerald-300 cursor-pointer"
                  >
                    <SlidersHorizontal size={11} /> {t.manageStack}
                  </button>
                  <button
                    type="button"
                    onClick={async () => {
                      try {
                        const rec = await api<{ filename: string }>(
                          `/api/stacks/${encodeURIComponent(s.name)}/backups`,
                          { method: "POST" }
                        );
                        ui.toast("ok", `${t.backupCreatedOk} (${rec.filename})`);
                      } catch (e) {
                        ui.toast("err", e instanceof ApiErr ? e.message : "Error");
                      }
                    }}
                    title={t.quickBackupBtn}
                    class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800 cursor-pointer"
                  >
                    <Archive size={13} />
                  </button>
                  <button
                    type="button"
                    onClick={() => removeStack(s)}
                    title={t.remove}
                    class="p-1.5 rounded-lg text-rose-400 hover:bg-rose-500/15 cursor-pointer"
                  >
                    <Trash2 size={13} />
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {manageStack && (
        <StackDrawer
          stack={manageStack}
          onClose={() => setManageStack(null)}
          onUpdated={() => {
            loadStacks();
            onRefresh();
          }}
          onEditYaml={() => {
            const s = manageStack;
            setManageStack(null);
            setEditStack(s);
            setShowDeploy(true);
          }}
        />
      )}

      {showDeploy && (
        <DeployModal
          initialStack={editStack}
          onClose={() => setShowDeploy(false)}
          onDeployed={() => {
            loadStacks();
            onRefresh();
          }}
        />
      )}
    </div>
  );
}

function ContainerDetailView({
  id,
  initialTab = "logs",
  onBack,
  onRefresh,
  onOpenAiSettings,
}: {
  id: string;
  initialTab?: "logs" | "info" | "doctor";
  onBack: () => void;
  onRefresh: () => void;
  onOpenAiSettings: () => void;
}) {
  const { lang, t } = useT();
  const ui = useUi();
  const [detail, setDetail] = useState<ContainerDetail | null>(null);
  const [tab, setTab] = useState<"logs" | "info" | "doctor">(initialTab);
  const [lines, setLines] = useState<LogLine[]>([]);
  const [streamFilter, setStreamFilter] = useState<"all" | "stderr" | "stdout">("all");
  const [logSearch, setLogSearch] = useState("");
  const [follow, setFollow] = useState(true);
  const [wsState, setWsState] = useState<"connecting" | "live" | "closed">("connecting");
  const [err, setErr] = useState<string | null>(null);
  const logBoxRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let active = true;
    api<ContainerDetail>(`/api/containers/${encodeURIComponent(id)}`)
      .then((d) => {
        if (active) setDetail(d);
      })
      .catch((e) => {
        if (active) setErr(e instanceof ApiErr ? e.message : "Error");
      });
    return () => {
      active = false;
    };
  }, [id]);

  useEffect(() => {
    setLines([]);
    setWsState("connecting");
    const ws = new WebSocket(wsUrl(`/api/containers/${encodeURIComponent(id)}/logs/ws?tail=200`));
    ws.onopen = () => setWsState("live");
    ws.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data) as LogLine | { error: string };
        if ("error" in msg) {
          setErr(msg.error);
          return;
        }
        setLines((prev) => {
          const next = [...prev, msg];
          return next.length > 2000 ? next.slice(-2000) : next;
        });
      } catch {
        // ignore
      }
    };
    ws.onclose = () => setWsState("closed");
    ws.onerror = () => setWsState("closed");
    return () => ws.close();
  }, [id]);

  useEffect(() => {
    if (follow && logBoxRef.current) {
      logBoxRef.current.scrollTop = logBoxRef.current.scrollHeight;
    }
  }, [lines, follow]);

  const visibleLines = useMemo(() => {
    const q = logSearch.trim().toLowerCase();
    return lines.filter((l) => {
      if (streamFilter !== "all" && l.stream !== streamFilter) return false;
      if (q && !l.text.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [lines, streamFilter, logSearch]);

  function downloadLogs() {
    const text = visibleLines.map((l) => `[${l.stream}] ${l.text}`).join("\n");
    const blob = new Blob([text], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${detail?.name ?? id}.log`;
    a.click();
    URL.revokeObjectURL(url);
  }

  async function act(action: "start" | "stop" | "restart") {
    try {
      await api(`/api/containers/${encodeURIComponent(id)}/actions/${action}`, { method: "POST" });
      const d = await api<ContainerDetail>(`/api/containers/${encodeURIComponent(id)}`);
      setDetail(d);
      ui.toast("ok", `${d.name}: ${action} OK`);
      onRefresh();
    } catch (e) {
      ui.toast("err", e instanceof ApiErr ? e.message : "Error");
    }
  }

  const badge = stateBadge(detail?.state ?? "", t);

  return (
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="flex items-center gap-3">
          <button
            onClick={onBack}
            class="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border border-zinc-800 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
          >
            <ArrowLeft size={14} /> {t.back}
          </button>
          <div>
            <div class="flex items-center gap-2">
              <h2 class="text-base font-semibold text-zinc-100">{detail?.name ?? id}</h2>
              {detail && (
                <span class={`text-[11px] px-2 py-0.5 rounded border ${badge.cls}`}>{badge.label}</span>
              )}
              {detail?.oom_killed && (
                <span class="text-[11px] px-2 py-0.5 rounded border border-rose-500/40 bg-rose-500/15 text-rose-300">
                  OOMKilled
                </span>
              )}
            </div>
            {detail && <p class="text-xs text-zinc-500 font-mono">{detail.image}</p>}
          </div>
        </div>

        <div class="flex items-center gap-2">
          <button
            onClick={() => setTab("doctor")}
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-emerald-500/40 bg-emerald-500/15 hover:bg-emerald-500/25 text-xs font-medium text-emerald-300 cursor-pointer"
          >
            <Stethoscope size={14} /> {t.askDoctor}
          </button>
          {detail?.state !== "running" ? (
            <button
              onClick={() => act("start")}
              class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white cursor-pointer"
            >
              <Play size={13} /> {t.actStart}
            </button>
          ) : (
            <button
              onClick={() => act("stop")}
              class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-600/80 hover:bg-rose-600 text-xs font-medium text-white cursor-pointer"
            >
              <Square size={13} /> {t.actStop}
            </button>
          )}
          <button
            onClick={() => act("restart")}
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-zinc-700 hover:bg-zinc-800 text-xs text-zinc-200 cursor-pointer"
          >
            <RotateCw size={13} /> {t.actRestart}
          </button>
        </div>
      </div>

      {err && (
        <div class="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
          {err}
        </div>
      )}

      <div class="flex gap-2 border-b border-zinc-800">
        {(
          [
            ["logs", t.tabLogs],
            ["doctor", t.tabDoctor],
            ["info", `${t.tabInfo} (${detail?.env.length ?? 0})`],
          ] as const
        ).map(([k, label]) => (
          <button
            key={k}
            onClick={() => setTab(k)}
            class={`px-3 py-2 text-xs font-medium border-b-2 -mb-px transition cursor-pointer ${
              tab === k
                ? "border-emerald-500 text-emerald-400"
                : "border-transparent text-zinc-400 hover:text-zinc-200"
            }`}
          >
            {label}
          </button>
        ))}
      </div>

      {tab === "logs" ? (
        <div class="space-y-2.5">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <input
                type="text"
                placeholder={t.filterLogsPlaceholder}
                value={logSearch}
                onInput={(e) => setLogSearch((e.target as HTMLInputElement).value)}
                class="rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 py-1 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500 focus:outline-none"
              />
              <select
                value={streamFilter}
                onChange={(e) => setStreamFilter((e.target as HTMLSelectElement).value as "all" | "stderr" | "stdout")}
                class="rounded-lg border border-zinc-800 bg-zinc-900 px-2 py-1 text-xs text-zinc-200 focus:outline-none"
              >
                <option value="all">{t.allStreams}</option>
                <option value="stderr">{t.onlyStderr}</option>
                <option value="stdout">{t.onlyStdout}</option>
              </select>
            </div>
            <div class="flex items-center gap-2 text-xs">
              <span class="flex items-center gap-1.5 text-zinc-400 mr-1">
                <span
                  class={`h-2 w-2 rounded-full ${
                    wsState === "live"
                      ? "bg-emerald-400"
                      : wsState === "connecting"
                        ? "bg-amber-400"
                        : "bg-zinc-600"
                  }`}
                />
                {wsState === "live" ? t.live : wsState === "connecting" ? t.connecting : t.closed}
              </span>
              <label class="inline-flex items-center gap-1.5 text-zinc-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={follow}
                  onChange={(e) => setFollow((e.target as HTMLInputElement).checked)}
                  class="accent-emerald-500"
                />
                {t.follow}
              </label>
              <button
                onClick={() => setLines([])}
                title={t.clearScreen}
                class="p-1.5 rounded border border-zinc-800 text-zinc-400 hover:text-zinc-100 cursor-pointer"
              >
                <Trash2 size={13} />
              </button>
              <button
                onClick={downloadLogs}
                title={t.downloadLogs}
                class="p-1.5 rounded border border-zinc-800 text-zinc-400 hover:text-zinc-100 cursor-pointer"
              >
                <Download size={13} />
              </button>
            </div>
          </div>

          <div
            ref={logBoxRef}
            class="h-[58vh] overflow-auto rounded-xl border border-zinc-800 bg-zinc-950 p-3 font-mono text-xs leading-5"
          >
            {visibleLines.length === 0 ? (
              <div class="text-zinc-600">{t.noLogsYet}</div>
            ) : (
              visibleLines.map((l, idx) => (
                <div
                  key={idx}
                  class={`whitespace-pre-wrap break-all ${
                    l.stream === "stderr" ? "text-rose-300" : "text-zinc-300"
                  }`}
                >
                  {l.text}
                </div>
              ))
            )}
          </div>
        </div>
      ) : tab === "doctor" ? (
        <DoctorPanel id={id} lang={lang} onOpenAiSettings={onOpenAiSettings} />
      ) : (
        detail && (
          <div class="space-y-4">
            <div class="tp-card p-4 space-y-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <h3 class="text-sm font-semibold text-zinc-100 flex items-center gap-2">
                  <HardDrive size={15} class="text-sky-400" />
                  {t.storageTitle}
                </h3>
                <span
                  class={`text-[11px] px-2 py-0.5 rounded-full border ${
                    detail.mounts.length > 0
                      ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                      : "border-amber-500/30 bg-amber-500/10 text-amber-300"
                  }`}
                >
                  {detail.mounts.length > 0
                    ? `${t.persistentBadge} (${detail.mounts.length})`
                    : t.statelessBadge}
                </span>
              </div>

              {detail.mounts.length === 0 ? (
                <div class="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-200 flex items-start gap-2">
                  <AlertTriangle size={15} class="shrink-0 mt-0.5 text-amber-400" />
                  <span>{t.storageStatelessWarn}</span>
                </div>
              ) : (
                <>
                  <div class="rounded-xl border border-emerald-500/25 bg-emerald-500/8 px-3 py-2 text-xs text-emerald-200">
                    {t.storageSafeNote}
                  </div>
                  <div class="overflow-x-auto">
                    <table class="w-full text-left text-xs">
                      <thead class="border-b border-zinc-800 text-zinc-400">
                        <tr>
                          <th class="py-2 pr-3 font-medium">Type</th>
                          <th class="py-2 px-3 font-medium">{t.colContainerPath}</th>
                          <th class="py-2 pl-3 font-medium">{t.colHostPath}</th>
                        </tr>
                      </thead>
                      <tbody class="divide-y divide-zinc-800/60 font-mono">
                        {detail.mounts.map((m, idx) => (
                          <tr key={idx}>
                            <td class="py-2 pr-3 whitespace-nowrap">
                              <span class="px-1.5 py-0.5 rounded bg-zinc-800 text-[10px] text-zinc-300 uppercase">
                                {m.kind}
                              </span>{" "}
                              <span class="text-[10px] text-zinc-500">{m.rw ? "RW" : "RO"}</span>
                            </td>
                            <td class="py-2 px-3 text-emerald-300 break-all">{m.destination}</td>
                            <td class="py-2 pl-3 text-zinc-300 break-all">
                              <div class="flex items-center justify-between gap-2">
                                <span>{m.source}</span>
                                <button
                                  type="button"
                                  onClick={() => {
                                    navigator.clipboard?.writeText(m.source).then(
                                      () => ui.toast("info", "Copied"),
                                      () => {}
                                    );
                                  }}
                                  class="p-1 rounded text-zinc-500 hover:text-zinc-200 hover:bg-zinc-800 shrink-0 cursor-pointer"
                                >
                                  <Copy size={12} />
                                </button>
                              </div>
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </>
              )}
            </div>

            <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-4 space-y-2 text-xs">
              <h3 class="text-sm font-semibold text-zinc-200 mb-2">{t.detailTitle}</h3>
              {(
                [
                  ["ID", detail.id.slice(0, 12)],
                  ["Exit code", detail.exit_code != null ? String(detail.exit_code) : t.none],
                  ["Restart count", String(detail.restart_count)],
                  ["Restart policy", detail.restart_policy ?? t.none],
                  ["RAM limit", detail.mem_limit ? formatBytes(detail.mem_limit) : t.noMemLimit],
                  ["Health", detail.health ?? t.none],
                  ["Network", detail.networks.join(", ") || t.none],
                  ["Port", detail.ports.join(", ") || t.none],
                ] as const
              ).map(([k, v]) => (
                <div key={k} class="flex justify-between py-1.5 border-b border-zinc-800/60 last:border-0 gap-4">
                  <span class="text-zinc-400">{k}</span>
                  <span class="font-mono text-zinc-200 text-right break-all">{v}</span>
                </div>
              ))}
            </div>

            <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-4">
              <h3 class="text-sm font-semibold text-zinc-200 mb-2">{t.envTitle}</h3>
              <div class="max-h-96 overflow-auto divide-y divide-zinc-800/60 font-mono text-xs">
                {detail.env.length === 0 ? (
                  <p class="text-zinc-500">{t.noEnv}</p>
                ) : (
                  detail.env.map((e) => (
                    <div key={e.key} class="py-1.5 flex justify-between gap-3">
                      <span class="text-emerald-400 shrink-0">{e.key}</span>
                      <span
                        class={`break-all text-right ${
                          e.value === "[REDACTED]" ? "text-amber-400/80" : "text-zinc-300"
                        }`}
                      >
                        {e.value}
                      </span>
                    </div>
                  ))
                )}
              </div>
            </div>
            </div>
          </div>
        )
      )}
    </div>
  );
}

function DoctorPanel({
  id,
  lang,
  onOpenAiSettings,
}: {
  id: string;
  lang: "vi" | "en";
  onOpenAiSettings: () => void;
}) {
  const { t } = useT();
  const ui = useUi();
  const [preview, setPreview] = useState<DiagnosePreview | null>(null);
  const [showPreview, setShowPreview] = useState(false);
  const [history, setHistory] = useState<DiagnosisRecord[]>([]);
  const [running, setRunning] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [savedIds, setSavedIds] = useState<Record<number, boolean>>({});

  useEffect(() => {
    api<DiagnosePreview>(`/api/containers/${encodeURIComponent(id)}/diagnose/preview`)
      .then((p) => {
        setPreview(p);
        if (!p.consent_given) setShowPreview(true);
      })
      .catch((e) => setErr(e instanceof ApiErr ? e.message : "Error"));
    api<DiagnosisRecord[]>(`/api/containers/${encodeURIComponent(id)}/diagnoses`)
      .then(setHistory)
      .catch(() => {});
  }, [id]);

  async function run() {
    setRunning(true);
    setErr(null);
    try {
      const rec = await api<DiagnosisRecord>(
        `/api/containers/${encodeURIComponent(id)}/diagnose?lang=${lang}`,
        {
          method: "POST",
        }
      );
      setHistory((prev) => [rec, ...prev]);
      setShowPreview(false);
    } catch (e) {
      setErr(e instanceof ApiErr ? e.message : "Error");
    } finally {
      setRunning(false);
    }
  }

  async function rememberFix(rec: DiagnosisRecord) {
    if (savedIds[rec.id]) return;
    try {
      await api("/api/kb/learned", {
        method: "POST",
        body: JSON.stringify({
          title: `Fix ${rec.container_name}${rec.exit_code != null ? ` (exit ${rec.exit_code})` : ""}`,
          app_hint: rec.container_name,
          symptom: `exit=${rec.exit_code ?? "-"} oom=${rec.oom_killed}`,
          solution: rec.diagnosis,
          source: "doctor_feedback",
          fingerprint: `doctor:${rec.container_name}:${rec.exit_code ?? 0}:${rec.id}`,
        }),
      });
      setSavedIds((prev) => ({ ...prev, [rec.id]: true }));
      ui.toast("ok", t.kbSavedOk);
    } catch (e) {
      ui.toast("err", e instanceof ApiErr ? e.message : "Error");
    }
  }

  return (
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-800 bg-zinc-900/50 p-4">
        <div>
          <h3 class="text-sm font-semibold text-zinc-100">{t.doctorTitle}</h3>
          <p class="text-xs text-zinc-400 mt-0.5">{t.doctorDesc}</p>
        </div>
        <div class="flex items-center gap-2">
          <button
            onClick={() => setShowPreview((v) => !v)}
            class="px-3 py-1.5 rounded-lg border border-zinc-700 hover:bg-zinc-800 text-xs text-zinc-300 cursor-pointer"
          >
            {showPreview ? t.hidePayload : t.showPayload}
          </button>
          <button
            disabled={running}
            onClick={run}
            class="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
          >
            <Stethoscope size={14} />
            {running ? t.analyzing : t.runDoctor}
          </button>
        </div>
      </div>

      {err && (
        <div class="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2.5 text-xs text-rose-300 flex flex-wrap items-center justify-between gap-2">
          <span>{err}</span>
          {(err.includes("Cài đặt AI") || err.includes("AI")) && (
            <button
              onClick={onOpenAiSettings}
              class="px-2.5 py-1 rounded bg-zinc-800 hover:bg-zinc-700 text-zinc-100 cursor-pointer"
            >
              {t.openAiSettings}
            </button>
          )}
        </div>
      )}

      {showPreview && preview && (
        <div class="rounded-xl border border-amber-500/30 bg-zinc-950 p-3 space-y-2">
          <div class="text-xs text-amber-300">{t.payloadNotice}</div>
          <pre class="max-h-64 overflow-auto text-[11px] leading-5 text-zinc-300 font-mono whitespace-pre-wrap break-all">
            {preview.formatted}
          </pre>
        </div>
      )}

      {history.length === 0 ? (
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/30 p-6 text-center text-xs text-zinc-500">
          {t.noDiagnosesYet}
        </div>
      ) : (
        <div class="space-y-3">
          {history.map((rec) => (
            <div key={rec.id} class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-2.5">
              <div class="flex flex-wrap items-center justify-between gap-2 text-[11px] text-zinc-400 border-b border-zinc-800 pb-2">
                <span class="font-mono text-emerald-400">
                  {rec.provider === "local-kb" ? `⚡ ${t.offlineKbBadge}` : `${rec.provider} · ${rec.model}`}
                </span>
                <span>
                  {formatTime(rec.ts, lang)}
                  {rec.exit_code != null ? ` · exit ${rec.exit_code}` : ""}
                  {rec.oom_killed ? " · OOMKilled" : ""}
                </span>
              </div>
              <pre class="whitespace-pre-wrap text-xs leading-relaxed text-zinc-200 font-sans">
                {rec.diagnosis}
              </pre>
              <div class="flex items-center justify-end pt-1">
                <button
                  type="button"
                  disabled={savedIds[rec.id]}
                  onClick={() => rememberFix(rec)}
                  class={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-[11px] border transition cursor-pointer ${
                    savedIds[rec.id]
                      ? "border-emerald-500/30 bg-emerald-500/15 text-emerald-300"
                      : "border-zinc-700 bg-zinc-900 text-zinc-300 hover:border-emerald-500/40 hover:text-emerald-300"
                  }`}
                >
                  {savedIds[rec.id] ? <CheckCircle2 size={12} /> : <ThumbsUp size={12} />}
                  {savedIds[rec.id] ? t.savedFixDone : t.saveFixBtn}
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
