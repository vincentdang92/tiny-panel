import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  ArrowLeft,
  Download,
  Play,
  Plus,
  RefreshCw,
  RotateCw,
  Search,
  Square,
  Stethoscope,
  Terminal,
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
  type LogLine,
  type StackInfo,
} from "../api";
import { formatBytes, formatTime, stateBadge } from "../format";
import { DeployModal } from "./DeployModal";

interface Props {
  containers: ContainerView[];
  dockerError: string | null;
  selectedId: string | null;
  onSelect: (id: string | null) => void;
  onRefresh: () => void;
  onOpenAiSettings: () => void;
}

export function Containers({
  containers,
  dockerError,
  selectedId,
  onSelect,
  onRefresh,
  onOpenAiSettings,
}: Props) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<"all" | "running" | "stopped">("all");
  const [busyId, setBusyId] = useState<string | null>(null);
  const [toast, setToast] = useState<{ kind: "ok" | "err"; msg: string } | null>(null);
  const [showDeploy, setShowDeploy] = useState(false);
  const [editStack, setEditStack] = useState<StackInfo | null>(null);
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
    const verb = action === "start" ? "Khởi động" : action === "stop" ? "Dừng" : "Khởi động lại";
    if (action !== "start" && !confirm(`${verb} container "${c.name}"?`)) return;
    setBusyId(c.id);
    setToast(null);
    try {
      await api(`/api/containers/${encodeURIComponent(c.id)}/actions/${action}`, { method: "POST" });
      setToast({ kind: "ok", msg: `Đã ${verb.toLowerCase()} "${c.name}".` });
      onRefresh();
    } catch (err) {
      setToast({ kind: "err", msg: err instanceof ApiErr ? err.message : "Thao tác thất bại" });
    } finally {
      setBusyId(null);
    }
  }

  if (selectedId) {
    return (
      <ContainerDetailView
        id={selectedId}
        onBack={() => onSelect(null)}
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
            placeholder="Tìm theo tên, image hoặc compose project…"
            value={query}
            onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
            class="w-full rounded-lg border border-zinc-800 bg-zinc-900/70 pl-9 pr-3 py-1.5 text-sm text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500 focus:outline-none"
          />
        </div>
        <div class="flex items-center gap-2">
          {(
            [
              ["all", "Tất cả"],
              ["running", "Đang chạy"],
              ["stopped", "Đã dừng"],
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
            title="Làm mới"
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
            <Plus size={14} /> Deploy App
          </button>
        </div>
      </div>

      {toast && (
        <div
          class={`rounded-lg border px-3 py-2 text-xs ${
            toast.kind === "ok"
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
              : "border-rose-500/30 bg-rose-500/10 text-rose-300"
          }`}
        >
          {toast.msg}
        </div>
      )}

      {dockerError ? (
        <div class="rounded-xl border border-amber-500/30 bg-amber-500/10 p-4 text-sm text-amber-300">
          {dockerError}
        </div>
      ) : filtered.length === 0 ? (
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-8 text-center text-sm text-zinc-500">
          Không có container nào khớp bộ lọc.
        </div>
      ) : (
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 overflow-x-auto">
          <table class="w-full text-left text-sm">
            <thead class="border-b border-zinc-800 text-xs text-zinc-400 bg-zinc-900/60">
              <tr>
                <th class="py-2.5 px-4 font-medium">Container</th>
                <th class="py-2.5 px-3 font-medium">Trạng thái</th>
                <th class="py-2.5 px-3 font-medium text-right">RAM</th>
                <th class="py-2.5 px-3 font-medium hidden md:table-cell">Port</th>
                <th class="py-2.5 px-4 font-medium text-right">Thao tác</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-zinc-800/70">
              {filtered.map((c) => {
                const badge = stateBadge(c.state);
                const busy = busyId === c.id;
                return (
                  <tr key={c.id} class="hover:bg-zinc-900/70 transition">
                    <td class="py-3 px-4">
                      <button
                        onClick={() => onSelect(c.id)}
                        class="text-left group cursor-pointer"
                      >
                        <div class="font-medium text-zinc-100 group-hover:text-emerald-400 transition flex items-center gap-2">
                          <span>{c.name}</span>
                          {c.compose_project && (
                            <span class="text-[10px] px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-400">
                              {c.compose_project}
                            </span>
                          )}
                        </div>
                        <div class="text-xs text-zinc-500 font-mono truncate max-w-xs">{c.image}</div>
                      </button>
                    </td>
                    <td class="py-3 px-3">
                      <span class={`inline-block text-[11px] px-2 py-0.5 rounded border ${badge.cls}`}>
                        {badge.label}
                      </span>
                      <div class="text-[11px] text-zinc-500 mt-0.5">{c.status}</div>
                    </td>
                    <td class="py-3 px-3 text-right font-mono text-xs text-zinc-300 tabular-nums">
                      {c.mem_usage != null ? formatBytes(c.mem_usage) : "—"}
                    </td>
                    <td class="py-3 px-3 hidden md:table-cell">
                      <div class="flex flex-wrap gap-1 max-w-xs">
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
                      <div class="inline-flex items-center gap-1">
                        {c.state !== "running" ? (
                          <button
                            disabled={busy}
                            onClick={() => runAction(c, "start")}
                            title="Khởi động"
                            class="p-1.5 rounded-lg text-emerald-400 hover:bg-emerald-500/15 disabled:opacity-40 cursor-pointer"
                          >
                            <Play size={14} />
                          </button>
                        ) : (
                          <button
                            disabled={busy}
                            onClick={() => runAction(c, "stop")}
                            title="Dừng"
                            class="p-1.5 rounded-lg text-rose-400 hover:bg-rose-500/15 disabled:opacity-40 cursor-pointer"
                          >
                            <Square size={14} />
                          </button>
                        )}
                        <button
                          disabled={busy}
                          onClick={() => runAction(c, "restart")}
                          title="Khởi động lại"
                          class="p-1.5 rounded-lg text-zinc-300 hover:bg-zinc-800 disabled:opacity-40 cursor-pointer"
                        >
                          <RotateCw size={14} />
                        </button>
                        <button
                          onClick={() => onSelect(c.id)}
                          title="Xem log & chi tiết"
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
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/30 p-4 space-y-2.5">
          <h3 class="text-xs font-semibold text-zinc-300">Stacks đã deploy từ TinyPanel</h3>
          <div class="flex flex-wrap gap-2">
            {stacks.map((s) => (
              <div
                key={s.name}
                class="inline-flex items-center gap-2 rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs"
              >
                <span class="font-mono text-zinc-200">{s.name}</span>
                <button
                  onClick={() => {
                    setEditStack(s);
                    setShowDeploy(true);
                  }}
                  class="text-emerald-400 hover:underline cursor-pointer"
                >
                  Sửa
                </button>
                <button
                  onClick={async () => {
                    if (!confirm(`Gỡ stack "${s.name}"? (Volume dữ liệu vẫn được giữ lại)`)) return;
                    await api(`/api/stacks/${encodeURIComponent(s.name)}`, { method: "DELETE" });
                    loadStacks();
                    onRefresh();
                  }}
                  class="text-rose-400 hover:underline cursor-pointer"
                >
                  Gỡ
                </button>
              </div>
            ))}
          </div>
        </div>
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
  onBack,
  onRefresh,
  onOpenAiSettings,
}: {
  id: string;
  onBack: () => void;
  onRefresh: () => void;
  onOpenAiSettings: () => void;
}) {
  const [detail, setDetail] = useState<ContainerDetail | null>(null);
  const [tab, setTab] = useState<"logs" | "info" | "doctor">("logs");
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
        if (active) setErr(e instanceof ApiErr ? e.message : "Không tải được thông tin container");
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
        // ignore malformed frame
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
    await api(`/api/containers/${encodeURIComponent(id)}/actions/${action}`, { method: "POST" });
    const d = await api<ContainerDetail>(`/api/containers/${encodeURIComponent(id)}`);
    setDetail(d);
    onRefresh();
  }

  const badge = stateBadge(detail?.state ?? "");

  return (
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="flex items-center gap-3">
          <button
            onClick={onBack}
            class="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg border border-zinc-800 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
          >
            <ArrowLeft size={14} /> Quay lại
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
            <Stethoscope size={14} /> Tại sao app chết?
          </button>
          {detail?.state !== "running" ? (
            <button
              onClick={() => act("start")}
              class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white cursor-pointer"
            >
              <Play size={13} /> Chạy
            </button>
          ) : (
            <button
              onClick={() => act("stop")}
              class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-600/80 hover:bg-rose-600 text-xs font-medium text-white cursor-pointer"
            >
              <Square size={13} /> Dừng
            </button>
          )}
          <button
            onClick={() => act("restart")}
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-zinc-700 hover:bg-zinc-800 text-xs text-zinc-200 cursor-pointer"
          >
            <RotateCw size={13} /> Restart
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
            ["logs", "Log realtime"],
            ["doctor", "🩺 Bác sĩ AI"],
            ["info", `Thông số & Biến môi trường (${detail?.env.length ?? 0})`],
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
                placeholder="Lọc nội dung log…"
                value={logSearch}
                onInput={(e) => setLogSearch((e.target as HTMLInputElement).value)}
                class="rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 py-1 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500 focus:outline-none"
              />
              <select
                value={streamFilter}
                onChange={(e) => setStreamFilter((e.target as HTMLSelectElement).value as "all" | "stderr" | "stdout")}
                class="rounded-lg border border-zinc-800 bg-zinc-900 px-2 py-1 text-xs text-zinc-200 focus:outline-none"
              >
                <option value="all">Tất cả stream</option>
                <option value="stderr">Chỉ stderr</option>
                <option value="stdout">Chỉ stdout</option>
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
                {wsState === "live" ? "Live" : wsState === "connecting" ? "Đang nối…" : "Đã đóng"}
              </span>
              <label class="inline-flex items-center gap-1.5 text-zinc-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={follow}
                  onChange={(e) => setFollow((e.target as HTMLInputElement).checked)}
                  class="accent-emerald-500"
                />
                Theo dõi
              </label>
              <button
                onClick={() => setLines([])}
                title="Xoá màn hình"
                class="p-1.5 rounded border border-zinc-800 text-zinc-400 hover:text-zinc-100 cursor-pointer"
              >
                <Trash2 size={13} />
              </button>
              <button
                onClick={downloadLogs}
                title="Tải file log"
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
              <div class="text-zinc-600">Chưa có dòng log nào…</div>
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
        <DoctorPanel id={id} onOpenAiSettings={onOpenAiSettings} />
      ) : (
        detail && (
          <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-4 space-y-2 text-xs">
              <h3 class="text-sm font-semibold text-zinc-200 mb-2">Chi tiết</h3>
              {(
                [
                  ["ID", detail.id.slice(0, 12)],
                  ["Exit code", detail.exit_code != null ? String(detail.exit_code) : "—"],
                  ["Số lần restart", String(detail.restart_count)],
                  ["Chính sách restart", detail.restart_policy ?? "—"],
                  ["Giới hạn RAM", detail.mem_limit ? formatBytes(detail.mem_limit) : "Không giới hạn"],
                  ["Health", detail.health ?? "—"],
                  ["Network", detail.networks.join(", ") || "—"],
                  ["Port", detail.ports.join(", ") || "—"],
                ] as const
              ).map(([k, v]) => (
                <div key={k} class="flex justify-between py-1.5 border-b border-zinc-800/60 last:border-0 gap-4">
                  <span class="text-zinc-400">{k}</span>
                  <span class="font-mono text-zinc-200 text-right break-all">{v}</span>
                </div>
              ))}
            </div>

            <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-4">
              <h3 class="text-sm font-semibold text-zinc-200 mb-2">Biến môi trường (đã che bí mật)</h3>
              <div class="max-h-96 overflow-auto divide-y divide-zinc-800/60 font-mono text-xs">
                {detail.env.length === 0 ? (
                  <p class="text-zinc-500">Không có biến môi trường.</p>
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
        )
      )}
    </div>
  );
}

function DoctorPanel({
  id,
  onOpenAiSettings,
}: {
  id: string;
  onOpenAiSettings: () => void;
}) {
  const [preview, setPreview] = useState<DiagnosePreview | null>(null);
  const [showPreview, setShowPreview] = useState(false);
  const [history, setHistory] = useState<DiagnosisRecord[]>([]);
  const [running, setRunning] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    api<DiagnosePreview>(`/api/containers/${encodeURIComponent(id)}/diagnose/preview`)
      .then((p) => {
        setPreview(p);
        if (!p.consent_given) setShowPreview(true);
      })
      .catch((e) => setErr(e instanceof ApiErr ? e.message : "Không lấy được ngữ cảnh"));
    api<DiagnosisRecord[]>(`/api/containers/${encodeURIComponent(id)}/diagnoses`)
      .then(setHistory)
      .catch(() => {});
  }, [id]);

  async function run() {
    setRunning(true);
    setErr(null);
    try {
      const rec = await api<DiagnosisRecord>(`/api/containers/${encodeURIComponent(id)}/diagnose`, {
        method: "POST",
      });
      setHistory((prev) => [rec, ...prev]);
      setShowPreview(false);
    } catch (e) {
      setErr(e instanceof ApiErr ? e.message : "Chẩn đoán thất bại");
    } finally {
      setRunning(false);
    }
  }

  return (
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-800 bg-zinc-900/50 p-4">
        <div>
          <h3 class="text-sm font-semibold text-zinc-100">Chẩn đoán lỗi bằng AI</h3>
          <p class="text-xs text-zinc-400 mt-0.5">
            Tự gom exit code, biến môi trường (đã che bí mật) và log đầu/cuối đã lọc trùng.
          </p>
        </div>
        <div class="flex items-center gap-2">
          <button
            onClick={() => setShowPreview((v) => !v)}
            class="px-3 py-1.5 rounded-lg border border-zinc-700 hover:bg-zinc-800 text-xs text-zinc-300 cursor-pointer"
          >
            {showPreview ? "Ẩn dữ liệu sẽ gửi" : "Xem dữ liệu sẽ gửi"}
          </button>
          <button
            disabled={running}
            onClick={run}
            class="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
          >
            <Stethoscope size={14} />
            {running ? "Đang phân tích…" : "Gửi AI phân tích"}
          </button>
        </div>
      </div>

      {err && (
        <div class="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2.5 text-xs text-rose-300 flex flex-wrap items-center justify-between gap-2">
          <span>{err}</span>
          {err.includes("Cài đặt AI") && (
            <button
              onClick={onOpenAiSettings}
              class="px-2.5 py-1 rounded bg-zinc-800 hover:bg-zinc-700 text-zinc-100 cursor-pointer"
            >
              Mở Cài đặt AI
            </button>
          )}
        </div>
      )}

      {showPreview && preview && (
        <div class="rounded-xl border border-amber-500/30 bg-zinc-950 p-3 space-y-2">
          <div class="text-xs text-amber-300">
            Dữ liệu chính xác sẽ được gửi tới nhà cung cấp AI (mật khẩu/token đã được che):
          </div>
          <pre class="max-h-64 overflow-auto text-[11px] leading-5 text-zinc-300 font-mono whitespace-pre-wrap break-all">
            {preview.formatted}
          </pre>
        </div>
      )}

      {history.length === 0 ? (
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/30 p-6 text-center text-xs text-zinc-500">
          Chưa có kết quả chẩn đoán nào cho container này. Bấm "Gửi AI phân tích" ở trên.
        </div>
      ) : (
        <div class="space-y-3">
          {history.map((rec) => (
            <div key={rec.id} class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-2">
              <div class="flex flex-wrap items-center justify-between gap-2 text-[11px] text-zinc-400 border-b border-zinc-800 pb-2">
                <span class="font-mono text-emerald-400">
                  {rec.provider} · {rec.model}
                </span>
                <span>
                  {formatTime(rec.ts)}
                  {rec.exit_code != null ? ` · exit ${rec.exit_code}` : ""}
                  {rec.oom_killed ? " · OOMKilled" : ""}
                </span>
              </div>
              <pre class="whitespace-pre-wrap text-xs leading-relaxed text-zinc-200 font-sans">
                {rec.diagnosis}
              </pre>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
