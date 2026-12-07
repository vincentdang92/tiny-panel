import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import {
  Activity,
  Archive,
  Bell,
  BookOpen,
  Box,
  Cloud,
  FileClock,
  Globe,
  Heart,
  KeyRound,
  Languages,
  LayoutGrid,
  LogOut,
  Menu,
  MessageSquare,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  Server,
  Sparkles,
  Trash2,
  X,
} from "lucide-preact";
import {
  api,
  ApiErr,
  setUnauthorizedHandler,
  type AuditEntry,
  type ContainerView,
  type DomainRecord,
  type DomainsResponse,
  type HistoryPoint,
  type HostInfo,
  type Snapshot,
} from "./api";
import { formatBytes, formatDuration, percent } from "./format";
import { BRAND } from "./config";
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
import { Backups } from "./components/Backups";
import { KnowledgeBase } from "./components/KnowledgeBase";
import { PasswordModal } from "./components/PasswordModal";
import { ConfirmDialog, ToastStack, UiContext, type ConfirmOptions, type ToastItem } from "./components/UiKit";

type Tab = "dashboard" | "apps" | "kb" | "containers" | "domains" | "backups" | "alerts" | "clean" | "audit" | "settings";

const SIDEBAR_KEY = "tiny_sidebar_collapsed";

function initialCollapsed(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_KEY) === "1";
  } catch {
    return false;
  }
}

export function App() {
  const i18n = useI18nState();
  const { lang, t, setLang } = i18n;

  const [authed, setAuthed] = useState<boolean | null>(null);
  const [onboarding, setOnboarding] = useState(false);
  const [entranceUrl, setEntranceUrl] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("dashboard");
  const [selectedContainer, setSelectedContainer] = useState<string | null>(null);
  const [showPwModal, setShowPwModal] = useState(false);
  const [assistantOpen, setAssistantOpen] = useState(false);
  const [collapsed, setCollapsed] = useState<boolean>(initialCollapsed);
  const [mobileNavOpen, setMobileNavOpen] = useState(false);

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
  const [domains, setDomains] = useState<DomainRecord[]>([]);
  const [recentAudit, setRecentAudit] = useState<AuditEntry[]>([]);
  const [dockerError, setDockerError] = useState<string | null>(null);
  const [liveOk, setLiveOk] = useState(false);
  const lastHistTsRef = useRef<number>(0);

  useEffect(() => {
    setUnauthorizedHandler(() => setAuthed(false));
    api<{ authenticated: boolean; onboarding?: boolean; entrance_url?: string | null }>(
      "/api/auth/status"
    )
      .then((s) => {
        setAuthed(s.authenticated);
        setOnboarding(!!s.onboarding);
        setEntranceUrl(s.entrance_url ?? null);
      })
      .catch(() => setAuthed(false));
  }, []);

  const refreshSideData = useCallback(() => {
    api<DomainsResponse>("/api/domains")
      .then((d) => setDomains(d.domains))
      .catch(() => {});
    api<AuditEntry[]>("/api/audit?limit=8")
      .then(setRecentAudit)
      .catch(() => {});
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
    refreshSideData();
  }, [refreshSideData]);

  useEffect(() => {
    if (!authed) return;
    api<HostInfo>("/api/host").then(setHost).catch(() => {});
    api<Snapshot>("/api/metrics/live").then(setMetrics).catch(() => {});
    api<HistoryPoint[]>("/api/metrics/history")
      .then((pts) => {
        setHistory(pts);
        if (pts.length > 0) {
          lastHistTsRef.current = pts[pts.length - 1].ts;
        }
      })
      .catch(() => {});
    fetchContainers();

    const es = new EventSource("/api/metrics/stream");
    es.addEventListener("metrics", (ev) => {
      try {
        const snap = JSON.parse((ev as MessageEvent).data) as Snapshot;
        setMetrics(snap);
        setLiveOk(true);
        if (snap.ts - lastHistTsRef.current >= 5) {
          lastHistTsRef.current = snap.ts;
          const rootDisk = snap.disks.find((d) => d.mount === "/") ?? snap.disks[0];
          const pt: HistoryPoint = {
            ts: snap.ts,
            cpu_percent: snap.cpu_percent,
            mem_percent: percent(snap.mem_used, snap.mem_total),
            disk_percent: rootDisk?.used_percent ?? 0,
            net_rx_bps: snap.net_rx_bps,
            net_tx_bps: snap.net_tx_bps,
          };
          setHistory((prev) => [...prev.slice(-89), pt]);
        }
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

  function toggleCollapse() {
    setCollapsed((prev) => {
      const next = !prev;
      try {
        localStorage.setItem(SIDEBAR_KEY, next ? "1" : "0");
      } catch {
        // ignore
      }
      return next;
    });
  }

  function selectTab(next: Tab) {
    setTab(next);
    if (next !== "containers") setSelectedContainer(null);
    setMobileNavOpen(false);
  }

  const runningCount = containers.filter((c) => c.state === "running").length;
  const memPct = metrics ? percent(metrics.mem_used, metrics.mem_total) : 0;
  const rootDisk = metrics ? (metrics.disks.find((d) => d.mount === "/") ?? metrics.disks[0]) : null;
  const diskPct = rootDisk?.used_percent ?? 0;

  const navGroups: {
    title: string;
    items: { id: Tab; label: string; Icon: typeof Activity; badge: string | null }[];
  }[] = [
    {
      title: t.grpLaunch,
      items: [
        { id: "dashboard", label: t.navDashboard, Icon: Activity, badge: null },
        { id: "apps", label: t.navApps, Icon: LayoutGrid, badge: "18" },
        { id: "kb", label: t.navKb, Icon: BookOpen, badge: null },
      ],
    },
    {
      title: t.grpOperate,
      items: [
        {
          id: "containers",
          label: t.navContainers,
          Icon: Box,
          badge: containers.length > 0 ? String(runningCount) : null,
        },
        {
          id: "domains",
          label: t.navDomains,
          Icon: Globe,
          badge: domains.length > 0 ? String(domains.length) : null,
        },
        { id: "backups", label: t.navBackups, Icon: Archive, badge: null },
        { id: "clean", label: t.navClean, Icon: Trash2, badge: null },
      ],
    },
    {
      title: t.grpGuard,
      items: [
        { id: "alerts", label: t.navAlerts, Icon: Bell, badge: null },
        { id: "audit", label: t.navAudit, Icon: FileClock, badge: null },
        { id: "settings", label: t.navAi, Icon: Sparkles, badge: null },
      ],
    },
  ];

  const activeTitle =
    navGroups.flatMap((g) => g.items).find((i) => i.id === tab)?.label ?? t.navDashboard;

  function SidebarBody({ isMobile = false }: { isMobile?: boolean }) {
    const compact = collapsed && !isMobile;
    return (
      <div class="flex flex-col h-full bg-zinc-950/95 border-r border-zinc-800/80 select-none">
        <div class={`h-14 px-3.5 border-b border-zinc-800/80 flex items-center ${compact ? "justify-center" : "justify-between"}`}>
          <div class="flex items-center gap-2.5 min-w-0">
            <div class="h-8 w-8 rounded-xl bg-emerald-500/15 border border-emerald-500/35 flex items-center justify-center text-emerald-400 shrink-0">
              <Server size={16} />
            </div>
            {!compact && (
              <div class="min-w-0">
                <div class="flex items-center gap-1.5">
                  <span class="font-semibold text-sm tracking-tight text-zinc-100">TinyPanel</span>
                  {host?.version && (
                    <span class="text-[10px] px-1.5 py-0.5 rounded bg-zinc-800/90 text-zinc-400 font-mono">
                      v{host.version}
                    </span>
                  )}
                </div>
              </div>
            )}
          </div>

          {isMobile && (
            <button
              type="button"
              onClick={() => setMobileNavOpen(false)}
              class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800 cursor-pointer"
            >
              <X size={16} />
            </button>
          )}
        </div>

        <div class="flex-1 overflow-y-auto px-2.5 py-4 space-y-5">
          {navGroups.map((group) => (
            <div key={group.title} class="space-y-1">
              {!compact && (
                <div class="px-2.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                  {group.title}
                </div>
              )}
              {group.items.map(({ id, label, Icon, badge }) => {
                const active = tab === id;
                return (
                  <button
                    key={id}
                    type="button"
                    title={compact ? label : undefined}
                    onClick={() => selectTab(id)}
                    class={`relative w-full flex items-center ${
                      compact ? "justify-center px-2" : "justify-between px-2.5"
                    } py-2 rounded-xl text-xs font-medium transition cursor-pointer ${
                      active
                        ? "bg-emerald-500/12 text-emerald-300 border border-emerald-500/25"
                        : "border border-transparent text-zinc-400 hover:text-zinc-100 hover:bg-zinc-900"
                    }`}
                  >
                    {active && !compact && (
                      <span class="absolute left-0 top-2 bottom-2 w-0.5 rounded-r bg-emerald-400" />
                    )}
                    <span class="flex items-center gap-2.5 min-w-0">
                      <Icon size={15} class={active ? "text-emerald-400 shrink-0" : "shrink-0"} />
                      {!compact && <span class="truncate">{label}</span>}
                    </span>
                    {!compact && badge && (
                      <span
                        class={`text-[10px] font-mono px-1.5 py-0.5 rounded-md ${
                          active
                            ? "bg-emerald-500/20 text-emerald-300"
                            : "bg-zinc-800/80 text-zinc-400"
                        }`}
                      >
                        {badge}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          ))}
        </div>

        <div class="p-2.5 border-t border-zinc-800/80 space-y-2.5">
          {metrics && !compact && (
            <div class="rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-3 space-y-2">
              <div class="flex items-center justify-between text-[11px]">
                <span class="flex items-center gap-1.5 font-medium text-zinc-300">
                  <span
                    class={`h-2 w-2 rounded-full ${liveOk ? "bg-emerald-400" : "bg-amber-400"}`}
                  />
                  {t.vpsHealth}
                </span>
                <span class="font-mono text-[10px] text-zinc-500">
                  {formatBytes(metrics.mem_used)} / {formatBytes(metrics.mem_total)}
                </span>
              </div>
              <div class="space-y-1.5">
                <div class="flex items-center gap-2 text-[10px] text-zinc-400">
                  <span class="w-7 font-mono">RAM</span>
                  <div class="flex-1 h-1 rounded-full bg-zinc-800 overflow-hidden">
                    <div class="h-full bg-sky-400" style={{ width: `${Math.min(100, memPct)}%` }} />
                  </div>
                  <span class="w-8 text-right font-mono">{memPct.toFixed(0)}%</span>
                </div>
                <div class="flex items-center gap-2 text-[10px] text-zinc-400">
                  <span class="w-7 font-mono">DSK</span>
                  <div class="flex-1 h-1 rounded-full bg-zinc-800 overflow-hidden">
                    <div
                      class="h-full bg-amber-400"
                      style={{ width: `${Math.min(100, diskPct)}%` }}
                    />
                  </div>
                  <span class="w-8 text-right font-mono">{diskPct.toFixed(0)}%</span>
                </div>
              </div>
            </div>
          )}

          <div
            class={`flex items-center ${
              compact ? "flex-col gap-1" : "justify-between gap-1"
            }`}
          >
            <button
              type="button"
              onClick={() => setLang(lang === "vi" ? "en" : "vi")}
              title="Tiếng Việt / English"
              class="inline-flex items-center justify-center gap-1 px-2 py-1.5 rounded-lg border border-zinc-800 text-[11px] font-mono text-zinc-300 hover:bg-zinc-800 cursor-pointer"
            >
              <Languages size={13} />
              {!compact && <span>{lang.toUpperCase()}</span>}
            </button>

            <div class={`flex items-center ${compact ? "flex-col" : ""} gap-1`}>
              <button
                type="button"
                onClick={() => setShowPwModal(true)}
                title={t.changePassword}
                class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800 transition cursor-pointer"
              >
                <KeyRound size={15} />
              </button>
              <button
                type="button"
                onClick={logout}
                title={t.logout}
                class="p-1.5 rounded-lg text-zinc-400 hover:text-rose-400 hover:bg-zinc-800 transition cursor-pointer"
              >
                <LogOut size={15} />
              </button>
              {!isMobile && (
                <button
                  type="button"
                  onClick={toggleCollapse}
                  title={compact ? t.expandSidebar : t.collapseSidebar}
                  class="hidden lg:inline-flex p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800 transition cursor-pointer"
                >
                  {compact ? <PanelLeftOpen size={15} /> : <PanelLeftClose size={15} />}
                </button>
              )}
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <I18nContext.Provider value={i18n}>
      <UiContext.Provider value={{ confirm, toast }}>
        {authed === null ? (
          <div class="min-h-screen tp-canvas flex items-center justify-center text-sm text-zinc-500">
            {t.loading}
          </div>
        ) : !authed ? (
          <Login
            onboarding={onboarding}
            entranceUrl={entranceUrl}
            onSuccess={() => {
              setOnboarding(false);
              setAuthed(true);
              if (typeof window !== "undefined" && window.location.search.includes("onboarding")) {
                window.history.replaceState({}, "", "/");
              }
            }}
          />
        ) : (
          <div class="min-h-screen flex tp-canvas text-zinc-100">
            {/* Desktop Sidebar */}
            <aside
              class={`hidden lg:block shrink-0 sticky top-0 h-screen transition-all duration-200 ${
                collapsed ? "w-16" : "w-60"
              }`}
            >
              <SidebarBody />
            </aside>

            {/* Mobile Sidebar Drawer */}
            {mobileNavOpen && (
              <div
                class="fixed inset-0 z-50 flex lg:hidden bg-black/70 backdrop-blur-xs"
                onClick={(e) => {
                  if (e.target === e.currentTarget) setMobileNavOpen(false);
                }}
              >
                <div class="w-64 h-full">
                  <SidebarBody isMobile />
                </div>
              </div>
            )}

            <div class="flex-1 min-w-0 flex flex-col min-h-screen">
              <header class="sticky top-0 z-30 h-14 border-b border-zinc-800/80 bg-zinc-950/80 backdrop-blur">
                <div class="max-w-6xl mx-auto px-4 sm:px-6 h-full flex items-center justify-between gap-3">
                  <div class="flex items-center gap-3 min-w-0">
                    <button
                      type="button"
                      onClick={() => setMobileNavOpen(true)}
                      class="lg:hidden p-1.5 rounded-lg border border-zinc-800 text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                    >
                      <Menu size={17} />
                    </button>
                    <h1 class="text-sm font-semibold text-zinc-100 truncate">{activeTitle}</h1>

                    <div class="hidden md:flex items-center gap-2 text-xs text-zinc-400 pl-2 border-l border-zinc-800">
                      <span
                        class={`h-2 w-2 rounded-full ${liveOk ? "bg-emerald-400" : "bg-amber-400"}`}
                      />
                      <span class="font-mono text-zinc-300">{host?.hostname ?? "vps"}</span>
                      {metrics && (
                        <span class="text-zinc-500">
                          · up {formatDuration(metrics.uptime_secs, lang)}
                        </span>
                      )}
                    </div>
                  </div>

                  <div class="flex items-center gap-2 shrink-0">
                    {tab !== "apps" && (
                      <button
                        type="button"
                        onClick={() => selectTab("apps")}
                        class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl border border-zinc-700/80 bg-zinc-900/90 hover:bg-zinc-800 text-xs font-medium text-zinc-100 transition cursor-pointer"
                      >
                        <Plus size={13} class="text-emerald-400" />
                        <span class="hidden sm:inline">{t.quickDeployBtn}</span>
                      </button>
                    )}

                    <button
                      type="button"
                      onClick={() => setAssistantOpen(true)}
                      class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white shadow-sm transition cursor-pointer"
                    >
                      <MessageSquare size={13} />
                      <span>{t.navAssistant}</span>
                    </button>
                  </div>
                </div>
              </header>

              <main class="flex-1 max-w-6xl w-full mx-auto px-4 sm:px-6 py-6">
                {tab === "dashboard" && (
                  <Dashboard
                    metrics={metrics}
                    history={history}
                    containers={containers}
                    dockerError={dockerError}
                    host={host}
                    domains={domains}
                    recentAudit={recentAudit}
                    onSelectContainer={(id) => {
                      setSelectedContainer(id);
                      setTab("containers");
                    }}
                    onOpenApps={() => selectTab("apps")}
                    onOpenAssistant={() => setAssistantOpen(true)}
                    onOpenDomains={() => selectTab("domains")}
                    onOpenClean={() => selectTab("clean")}
                    onOpenAlerts={() => selectTab("alerts")}
                    onOpenAudit={() => selectTab("audit")}
                  />
                )}
                {tab === "apps" && (
                  <AppStore
                    mode={host?.mode ?? "standalone"}
                    containers={containers}
                    memAvailableBytes={metrics?.mem_available ?? null}
                    memTotalBytes={metrics?.mem_total ?? null}
                    onDeployed={fetchContainers}
                    onOpenDomains={() => selectTab("domains")}
                    onOpenContainers={() => selectTab("containers")}
                  />
                )}
                {tab === "kb" && <KnowledgeBase />}
                {tab === "containers" && (
                  <Containers
                    containers={containers}
                    dockerError={dockerError}
                    selectedId={selectedContainer}
                    domains={domains}
                    memTotal={metrics?.mem_total ?? null}
                    onSelect={setSelectedContainer}
                    onRefresh={fetchContainers}
                    onOpenAiSettings={() => selectTab("settings")}
                  />
                )}
                {tab === "domains" && (
                  <Domains
                    containers={containers}
                    onModeChanged={() => {
                      api<HostInfo>("/api/host").then(setHost).catch(() => {});
                      refreshSideData();
                    }}
                  />
                )}
                {tab === "backups" && <Backups />}
                {tab === "alerts" && <Alerts />}
                {tab === "clean" && <Clean />}
                {tab === "audit" && <Audit />}
                {tab === "settings" && <AiSettings />}
              </main>

              <footer class="border-t border-zinc-900/90 py-3 px-4 sm:px-6 text-xs text-zinc-500">
                <div class="max-w-6xl mx-auto flex flex-wrap items-center justify-between gap-2">
                  <span>TinyPanel (Apache-2.0) — {t.appTagline}</span>
                  <div class="flex flex-wrap items-center gap-4">
                    <a
                      href={BRAND.cloudWaitlistUrl}
                      target="_blank"
                      rel="noreferrer"
                      class="inline-flex items-center gap-1 text-sky-400/90 hover:text-sky-300"
                    >
                      <Cloud size={12} /> {t.cloudWaitlistFooter}
                    </a>
                    <a
                      href={BRAND.issuesUrl}
                      target="_blank"
                      rel="noreferrer"
                      class="hover:text-zinc-300"
                    >
                      {t.reportIssue}
                    </a>
                    <a
                      href={BRAND.sponsorUrl}
                      target="_blank"
                      rel="noreferrer"
                      class="inline-flex items-center gap-1 text-emerald-400/90 hover:text-emerald-300"
                    >
                      <Heart size={12} /> {t.donate}
                    </a>
                  </div>
                </div>
              </footer>
            </div>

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
              onOpenAiSettings={() => selectTab("settings")}
            />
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
