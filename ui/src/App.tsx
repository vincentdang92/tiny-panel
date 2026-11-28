import { useCallback, useEffect, useState } from "preact/hooks";
import { Activity, Bell, Box, FileClock, Globe, Heart, KeyRound, LogOut, Server, Sparkles, Trash2 } from "lucide-preact";
import {
  api,
  ApiErr,
  setUnauthorizedHandler,
  type ContainerView,
  type HistoryPoint,
  type HostInfo,
  type Snapshot,
} from "./api";
import { formatDurationVi } from "./format";
import { Login } from "./components/Login";
import { Dashboard } from "./components/Dashboard";
import { Containers } from "./components/Containers";
import { Audit } from "./components/Audit";
import { AiSettings } from "./components/AiSettings";
import { Alerts } from "./components/Alerts";
import { Clean } from "./components/Clean";
import { Domains } from "./components/Domains";
import { PasswordModal } from "./components/PasswordModal";

type Tab = "dashboard" | "containers" | "domains" | "alerts" | "clean" | "audit" | "settings";

export function App() {
  const [authed, setAuthed] = useState<boolean | null>(null);
  const [tab, setTab] = useState<Tab>("dashboard");
  const [selectedContainer, setSelectedContainer] = useState<string | null>(null);
  const [showPwModal, setShowPwModal] = useState(false);

  const [host, setHost] = useState<HostInfo | null>(null);
  const [metrics, setMetrics] = useState<Snapshot | null>(null);
  const [history, setHistory] = useState<HistoryPoint[]>([]);
  const [containers, setContainers] = useState<ContainerView[]>([]);
  const [dockerError, setDockerError] = useState<string | null>(null);
  const [liveOk, setLiveOk] = useState(false);

  useEffect(() => {
    setUnauthorizedHandler(() => setAuthed(false));
    api<{ authenticated: boolean }>("/api/auth/status")
      .then((s) => setAuthed(s.authenticated))
      .catch(() => setAuthed(false));
  }, []);

  const fetchContainers = useCallback(async () => {
    try {
      const list = await api<ContainerView[]>("/api/containers?memory=true");
      setContainers(list);
      setDockerError(null);
    } catch (e) {
      setContainers([]);
      setDockerError(e instanceof ApiErr ? e.message : "Không kết nối được Docker");
    }
  }, []);

  useEffect(() => {
    if (!authed) return;
    api<HostInfo>("/api/host").then(setHost).catch(() => {});
    api<Snapshot>("/api/metrics/live").then(setMetrics).catch(() => {});
    api<HistoryPoint[]>("/api/metrics/history").then(setHistory).catch(() => {});
    fetchContainers();

    const es = new EventSource("/api/metrics/stream");
    es.addEventListener("metrics", (ev) => {
      try {
        const snap = JSON.parse((ev as MessageEvent).data) as Snapshot;
        setMetrics(snap);
        setLiveOk(true);
      } catch {
        // ignore
      }
    });
    es.onerror = () => setLiveOk(false);

    const timer = setInterval(fetchContainers, 8000);
    return () => {
      es.close();
      clearInterval(timer);
    };
  }, [authed, fetchContainers]);

  async function logout() {
    await api("/api/auth/logout", { method: "POST" }).catch(() => {});
    setAuthed(false);
  }

  if (authed === null) {
    return (
      <div class="min-h-screen flex items-center justify-center text-sm text-zinc-500">
        Đang tải TinyPanel…
      </div>
    );
  }

  if (!authed) {
    return <Login onSuccess={() => setAuthed(true)} />;
  }

  return (
    <div class="min-h-screen flex flex-col bg-zinc-950 text-zinc-100">
      <header class="sticky top-0 z-30 border-b border-zinc-800/80 bg-zinc-950/90 backdrop-blur">
        <div class="max-w-6xl mx-auto px-4 h-14 flex items-center justify-between gap-4">
          <div class="flex items-center gap-4 min-w-0">
            <div class="flex items-center gap-2 shrink-0">
              <div class="h-7 w-7 rounded-lg bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400">
                <Server size={15} />
              </div>
              <span class="font-semibold text-sm tracking-tight">TinyPanel</span>
              {host?.version && (
                <span class="text-[10px] px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-400 font-mono">
                  v{host.version}
                </span>
              )}
            </div>

            <nav class="flex items-center gap-1">
              {(
                [
                  ["dashboard", "Tổng quan", Activity],
                  ["containers", "Container", Box],
                  ["domains", "Domain", Globe],
                  ["alerts", "Cảnh báo", Bell],
                  ["clean", "Dọn ổ đĩa", Trash2],
                  ["audit", "Nhật ký", FileClock],
                  ["settings", "Cài đặt AI", Sparkles],
                ] as const
              ).map(([k, label, Icon]) => (
                <button
                  key={k}
                  onClick={() => {
                    setTab(k);
                    if (k !== "containers") setSelectedContainer(null);
                  }}
                  class={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium transition cursor-pointer ${
                    tab === k
                      ? "bg-zinc-800 text-zinc-100"
                      : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900"
                  }`}
                >
                  <Icon size={14} />
                  {label}
                </button>
              ))}
            </nav>
          </div>

          <div class="flex items-center gap-3 shrink-0">
            <div class="hidden md:flex items-center gap-2 text-xs text-zinc-400">
              <span
                title={liveOk ? "Đang nhận số liệu realtime" : "Mất kết nối SSE"}
                class={`h-2 w-2 rounded-full ${liveOk ? "bg-emerald-400" : "bg-amber-400"}`}
              />
              <span class="font-mono text-zinc-300">{host?.hostname ?? "vps"}</span>
              {metrics && <span class="text-zinc-500">· up {formatDurationVi(metrics.uptime_secs)}</span>}
            </div>

            <button
              onClick={() => setShowPwModal(true)}
              title="Đổi mật khẩu"
              class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800 transition cursor-pointer"
            >
              <KeyRound size={15} />
            </button>
            <button
              onClick={logout}
              title="Đăng xuất"
              class="p-1.5 rounded-lg text-zinc-400 hover:text-rose-400 hover:bg-zinc-800 transition cursor-pointer"
            >
              <LogOut size={15} />
            </button>
          </div>
        </div>
      </header>

      <main class="flex-1 max-w-6xl w-full mx-auto px-4 py-6">
        {tab === "dashboard" && (
          <Dashboard
            metrics={metrics}
            history={history}
            containers={containers}
            dockerError={dockerError}
            onSelectContainer={(id) => {
              setSelectedContainer(id);
              setTab("containers");
            }}
          />
        )}
        {tab === "containers" && (
          <Containers
            containers={containers}
            dockerError={dockerError}
            selectedId={selectedContainer}
            onSelect={setSelectedContainer}
            onRefresh={fetchContainers}
            onOpenAiSettings={() => setTab("settings")}
          />
        )}
        {tab === "domains" && <Domains containers={containers} />}
        {tab === "alerts" && <Alerts />}
        {tab === "clean" && <Clean />}
        {tab === "audit" && <Audit />}
        {tab === "settings" && <AiSettings />}
      </main>

      <footer class="border-t border-zinc-900 py-3 px-4 text-xs text-zinc-500">
        <div class="max-w-6xl mx-auto flex flex-wrap items-center justify-between gap-2">
          <span>TinyPanel (Apache-2.0) — panel nhẹ cho VPS nhỏ</span>
          <div class="flex items-center gap-4">
            <a
              href="https://github.com/vincentdang92/tiny-panel/issues"
              target="_blank"
              rel="noreferrer"
              class="hover:text-zinc-300"
            >
              Báo lỗi / Góp ý
            </a>
            <a
              href="https://github.com/vincentdang92/tiny-panel#%E1%BB%A7ng-h%E1%BB%99"
              target="_blank"
              rel="noreferrer"
              class="inline-flex items-center gap-1 text-emerald-400/90 hover:text-emerald-300"
            >
              <Heart size={12} /> Ủng hộ dự án
            </a>
          </div>
        </div>
      </footer>

      {showPwModal && (
        <PasswordModal
          onClose={() => setShowPwModal(false)}
          onChanged={() => {
            setShowPwModal(false);
            setAuthed(false);
          }}
        />
      )}
    </div>
  );
}
