import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import {
  Activity,
  Bell,
  Box,
  FileClock,
  Globe,
  Heart,
  KeyRound,
  Languages,
  LayoutGrid,
  LogOut,
  MessageSquare,
  Server,
  Sparkles,
  Trash2,
} from "lucide-preact";
import {
  api,
  ApiErr,
  setUnauthorizedHandler,
  type ContainerView,
  type HistoryPoint,
  type HostInfo,
  type Snapshot,
} from "./api";
import { formatDuration } from "./format";
import { I18nContext, useI18nState } from "./i18n";
import { Login } from "./components/Login";
import { Dashboard } from "./components/Dashboard";
import { AppStore } from "./components/AppStore";
import { Assistant } from "./components/Assistant";
import { Containers } from "./components/Containers";
import { Domains } from "./components/Domains";
import { Audit } from "./components/Audit";
import { AiSettings } from "./components/AiSettings";
import { Alerts } from "./components/Alerts";
import { Clean } from "./components/Clean";
import { PasswordModal } from "./components/PasswordModal";
import { ConfirmDialog, ToastStack, UiContext, type ConfirmOptions, type ToastItem } from "./components/UiKit";

type Tab = "dashboard" | "apps" | "containers" | "domains" | "alerts" | "clean" | "audit" | "settings";

export function App() {
  const i18n = useI18nState();
  const { lang, t, setLang } = i18n;

  const [authed, setAuthed] = useState<boolean | null>(null);
  const [tab, setTab] = useState<Tab>("dashboard");
  const [selectedContainer, setSelectedContainer] = useState<string | null>(null);
  const [showPwModal, setShowPwModal] = useState(false);
  const [assistantOpen, setAssistantOpen] = useState(false);

  const [confirmState, setConfirmState] = useState<{
    opts: ConfirmOptions;
    resolve: (ok: boolean) => void;
  } | null>(null);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const toastIdRef = useRef(1);

  const toast = useCallback((kind: "ok" | "err" | "info", text: string) => {
    const id = toastIdRef.current++;
    setToasts((prev) => [...prev.slice(-3), { id, kind, text }]);
    setTimeout(() => {
      setToasts((prev) => prev.filter((x) => x.id !== id));
    }, 4500);
  }, []);

  const confirm = useCallback((opts: ConfirmOptions) => {
    return new Promise<boolean>((resolve) => {
      setConfirmState({ opts, resolve });
    });
  }, []);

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
      setDockerError(e instanceof ApiErr ? e.message : "Docker error");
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

  return (
    <I18nContext.Provider value={i18n}>
      <UiContext.Provider value={{ confirm, toast }}>
        {authed === null ? (
          <div class="min-h-screen flex items-center justify-center text-sm text-zinc-500">
            {t.loading}
          </div>
        ) : !authed ? (
          <Login onSuccess={() => setAuthed(true)} />
        ) : (
          <div class="min-h-screen flex flex-col bg-zinc-950 text-zinc-100">
            <header class="sticky top-0 z-30 border-b border-zinc-800/80 bg-zinc-950/90 backdrop-blur">
              <div class="max-w-6xl mx-auto px-4 h-14 flex items-center justify-between gap-3">
                <div class="flex items-center gap-3 min-w-0">
                  <div class="flex items-center gap-2 shrink-0">
                    <div class="h-7 w-7 rounded-lg bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400">
                      <Server size={15} />
                    </div>
                    <span class="font-semibold text-sm tracking-tight">TinyPanel</span>
                    {host?.version && (
                      <span class="hidden sm:inline text-[10px] px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-400 font-mono">
                        v{host.version}
                      </span>
                    )}
                  </div>

                  <nav class="flex items-center gap-0.5 overflow-x-auto no-scrollbar">
                    {(
                      [
                        ["dashboard", t.navDashboard, Activity],
                        ["apps", t.navApps, LayoutGrid],
                        ["containers", t.navContainers, Box],
                        ["domains", t.navDomains, Globe],
                        ["alerts", t.navAlerts, Bell],
                        ["clean", t.navClean, Trash2],
                        ["audit", t.navAudit, FileClock],
                        ["settings", t.navAi, Sparkles],
                      ] as const
                    ).map(([k, label, Icon]) => (
                      <button
                        key={k}
                        onClick={() => {
                          setTab(k);
                          if (k !== "containers") setSelectedContainer(null);
                        }}
                        class={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-xs font-medium whitespace-nowrap transition cursor-pointer ${
                          tab === k
                            ? "bg-zinc-800 text-zinc-100"
                            : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900"
                        }`}
                      >
                        <Icon size={13} />
                        {label}
                      </button>
                    ))}
                  </nav>
                </div>

                <div class="flex items-center gap-2 shrink-0">
                  <div class="hidden lg:flex items-center gap-2 text-xs text-zinc-400 mr-1">
                    <span
                      class={`h-2 w-2 rounded-full ${liveOk ? "bg-emerald-400" : "bg-amber-400"}`}
                    />
                    <span class="font-mono text-zinc-300">{host?.hostname ?? "vps"}</span>
                    {metrics && (
                      <span class="text-zinc-500">· up {formatDuration(metrics.uptime_secs, lang)}</span>
                    )}
                  </div>

                  <button
                    onClick={() => setAssistantOpen(true)}
                    class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-emerald-500/15 border border-emerald-500/30 text-xs font-medium text-emerald-300 hover:bg-emerald-500/25 transition cursor-pointer"
                  >
                    <MessageSquare size={13} />
                    <span class="hidden sm:inline">{t.navAssistant}</span>
                  </button>

                  <button
                    onClick={() => setLang(lang === "vi" ? "en" : "vi")}
                    title="Tiếng Việt / English"
                    class="inline-flex items-center gap-1 px-2 py-1 rounded-lg border border-zinc-800 text-[11px] font-mono text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                  >
                    <Languages size={13} /> {lang.toUpperCase()}
                  </button>
                  <button
                    onClick={() => setShowPwModal(true)}
                    title={t.changePassword}
                    class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800 transition cursor-pointer"
                  >
                    <KeyRound size={15} />
                  </button>
                  <button
                    onClick={logout}
                    title={t.logout}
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
                  onOpenApps={() => setTab("apps")}
                  onOpenAssistant={() => setAssistantOpen(true)}
                  onOpenDomains={() => setTab("domains")}
                  onOpenClean={() => setTab("clean")}
                  onOpenAlerts={() => setTab("alerts")}
                />
              )}
              {tab === "apps" && (
                <AppStore
                  mode={host?.mode ?? "standalone"}
                  containers={containers}
                  memAvailableBytes={metrics?.mem_available ?? null}
                  onDeployed={fetchContainers}
                  onOpenDomains={() => setTab("domains")}
                  onOpenContainers={() => setTab("containers")}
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
                <span>TinyPanel (Apache-2.0) — {t.appTagline}</span>
                <div class="flex items-center gap-4">
                  <a
                    href="https://github.com/vincentdang92/tiny-panel/issues"
                    target="_blank"
                    rel="noreferrer"
                    class="hover:text-zinc-300"
                  >
                    {t.reportIssue}
                  </a>
                  <a
                    href="https://github.com/vincentdang92/tiny-panel#%E1%BB%A7ng-h%E1%BB%99"
                    target="_blank"
                    rel="noreferrer"
                    class="inline-flex items-center gap-1 text-emerald-400/90 hover:text-emerald-300"
                  >
                    <Heart size={12} /> {t.donate}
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

            <Assistant
              open={assistantOpen}
              onClose={() => setAssistantOpen(false)}
              containers={containers}
              onRefresh={fetchContainers}
              onOpenAiSettings={() => setTab("settings")}
            />

            {!assistantOpen && (
              <button
                type="button"
                onClick={() => setAssistantOpen(true)}
                class="fixed bottom-5 right-5 z-30 inline-flex items-center gap-2 px-3.5 py-2.5 rounded-full bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white shadow-xl transition cursor-pointer"
              >
                <MessageSquare size={15} />
                <span>{t.navAssistant}</span>
              </button>
            )}
          </div>
        )}

        {confirmState && (
          <ConfirmDialog
            options={confirmState.opts}
            onConfirm={() => {
              confirmState.resolve(true);
              setConfirmState(null);
            }}
            onCancel={() => {
              confirmState.resolve(false);
              setConfirmState(null);
            }}
          />
        )}
        <ToastStack
          items={toasts}
          onDismiss={(id) => setToasts((prev) => prev.filter((x) => x.id !== id))}
        />
      </UiContext.Provider>
    </I18nContext.Provider>
  );
}
