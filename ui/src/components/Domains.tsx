import { useEffect, useState } from "preact/hooks";
import {
  CheckCircle2,
  Cloud,
  Copy,
  ExternalLink,
  Globe,
  Lock,
  Pencil,
  Plus,
  RefreshCw,
  ShieldCheck,
  Trash2,
  Unlock,
  X,
  Zap,
} from "lucide-preact";
import {
  api,
  ApiErr,
  type ContainerView,
  type DomainRecord,
  type DomainsResponse,
  type PanelDomainResponse,
  type SiteHealth,
} from "../api";
import { BRAND } from "../config";
import { useT } from "../i18n";
import { useUi } from "./UiKit";

interface Props {
  containers: ContainerView[];
  onModeChanged?: () => void;
}

function shortDuration(secs: number, lang: string): string {
  const s = Math.max(0, Math.floor(secs));
  const vi = lang !== "en";
  if (s < 60) return vi ? `${s} giây` : `${s}s`;
  if (s < 3600) return vi ? `${Math.floor(s / 60)} phút` : `${Math.floor(s / 60)}m`;
  if (s < 86400) return vi ? `${Math.floor(s / 3600)} giờ` : `${Math.floor(s / 3600)}h`;
  return vi ? `${Math.floor(s / 86400)} ngày` : `${Math.floor(s / 86400)}d`;
}

function SiteBadge({ health }: { health?: SiteHealth }) {
  const { lang, t } = useT();
  if (!health) {
    return (
      <span class="inline-flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded border border-zinc-700 text-zinc-500">
        <span class="w-1.5 h-1.5 rounded-full bg-zinc-600" />
        {t.siteUnchecked}
      </span>
    );
  }
  const now = Date.now() / 1000;
  const certDays =
    health.cert_expires_at != null ? Math.floor((health.cert_expires_at - now) / 86400) : null;
  const checked = t.siteCheckedAgo.replace("{t}", shortDuration(now - health.checked_at, lang));
  return (
    <span class="inline-flex flex-wrap items-center gap-1.5">
      <span
        title={health.error ? `${health.error} · ${checked}` : checked}
        class={`inline-flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded border ${
          health.ok
            ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
            : "border-rose-500/35 bg-rose-500/10 text-rose-300"
        }`}
      >
        <span class={`w-1.5 h-1.5 rounded-full ${health.ok ? "bg-emerald-400" : "bg-rose-400"}`} />
        {health.ok ? t.siteUp : t.siteDown}
        {!health.ok && health.down_since != null && (
          <> · {t.siteDownFor.replace("{t}", shortDuration(now - health.down_since, lang))}</>
        )}
      </span>
      {certDays != null && (
        <span
          class={`text-[10px] px-1.5 py-0.5 rounded border ${
            certDays <= 14
              ? "border-amber-500/35 bg-amber-500/10 text-amber-300"
              : "border-zinc-700 text-zinc-400"
          }`}
        >
          {t.siteCertDays.replace("{n}", String(certDays))}
        </span>
      )}
      {!health.ok && health.error && (
        <span class="basis-full text-[10px] text-rose-300/90 leading-snug">{health.error}</span>
      )}
    </span>
  );
}

export function Domains({ containers, onModeChanged }: Props) {
  const { lang, t } = useT();
  const ui = useUi();
  const [data, setData] = useState<DomainsResponse | null>(null);
  const [domain, setDomain] = useState("");
  const [container, setContainer] = useState("");
  const [port, setPort] = useState("80");
  const [force, setForce] = useState(false);
  const [addAuth, setAddAuth] = useState(false);
  const [addUser, setAddUser] = useState("admin");
  const [addPass, setAddPass] = useState("");
  const [saving, setSaving] = useState(false);
  const [switchingMode, setSwitchingMode] = useState(false);

  const [lockDomain, setLockDomain] = useState<DomainRecord | null>(null);
  const [lockUser, setLockUser] = useState("admin");
  const [lockPass, setLockPass] = useState("");
  const [savingLock, setSavingLock] = useState(false);

  const [editDomain, setEditDomain] = useState<DomainRecord | null>(null);
  const [editName, setEditName] = useState("");
  const [editContainer, setEditContainer] = useState("");
  const [editPort, setEditPort] = useState("80");
  const [editForce, setEditForce] = useState(false);
  const [savingEdit, setSavingEdit] = useState(false);

  const [panelInfo, setPanelInfo] = useState<PanelDomainResponse | null>(null);
  const [panelDomainInput, setPanelDomainInput] = useState("");
  const [panelForce, setPanelForce] = useState(false);
  const [panelBusy, setPanelBusy] = useState(false);

  const load = () => {
    api<DomainsResponse>("/api/domains")
      .then(setData)
      .catch((e) => ui.toast("err", e instanceof ApiErr ? e.message : "Error"));
    api<PanelDomainResponse>("/api/settings/panel-domain")
      .then(setPanelInfo)
      .catch(() => {});
  };

  useEffect(() => {
    load();
    // Site health is re-checked every minute by the agent.
    const id = window.setInterval(() => {
      api<DomainsResponse>("/api/domains")
        .then(setData)
        .catch(() => {});
    }, 60_000);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    if (!container && containers.length > 0) {
      const running = containers.find((c) => c.state === "running") ?? containers[0];
      setContainer(running.name);
    }
  }, [containers, container]);

  async function add(e: Event) {
    e.preventDefault();
    setSaving(true);
    try {
      const rec = await api<DomainRecord>("/api/domains", {
        method: "POST",
        body: JSON.stringify({
          domain: domain.trim(),
          container: container.trim(),
          port: Number(port),
          force,
          ...(addAuth
            ? {
                basic_auth_user: addUser.trim(),
                basic_auth_password: addPass,
              }
            : {}),
        }),
      });
      setDomain("");
      setAddAuth(false);
      setAddPass("");
      ui.toast("ok", `https://${rec.domain} -> ${rec.container_name}:${rec.container_port}`);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSaving(false);
    }
  }

  function openEdit(d: DomainRecord) {
    setEditDomain(d);
    setEditName(d.domain);
    setEditContainer(d.container_name);
    setEditPort(String(d.container_port));
    setEditForce(false);
  }

  async function saveEdit(e: Event) {
    e.preventDefault();
    if (!editDomain) return;
    setSavingEdit(true);
    try {
      const rec = await api<DomainRecord>(`/api/domains/${encodeURIComponent(editDomain.domain)}`, {
        method: "PUT",
        body: JSON.stringify({
          domain: editName.trim(),
          container: editContainer.trim(),
          port: Number(editPort),
          force: editForce,
        }),
      });
      ui.toast(
        "ok",
        `${t.domainUpdatedOk}: https://${rec.domain} -> ${rec.container_name}:${rec.container_port}`
      );
      setEditDomain(null);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSavingEdit(false);
    }
  }

  async function saveLock(e: Event) {
    e.preventDefault();
    if (!lockDomain) return;
    setSavingLock(true);
    try {
      await api(`/api/domains/${encodeURIComponent(lockDomain.domain)}/auth`, {
        method: "PUT",
        body: JSON.stringify({
          enabled: true,
          username: lockUser.trim(),
          password: lockPass,
        }),
      });
      ui.toast("ok", t.lockSavedOk);
      setLockDomain(null);
      setLockPass("");
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSavingLock(false);
    }
  }

  async function clearLock(d: DomainRecord) {
    setSavingLock(true);
    try {
      await api(`/api/domains/${encodeURIComponent(d.domain)}/auth`, {
        method: "PUT",
        body: JSON.stringify({ enabled: false }),
      });
      ui.toast("ok", t.lockRemovedOk);
      setLockDomain(null);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSavingLock(false);
    }
  }

  async function remove(d: string) {
    const ok = await ui.confirm({
      title: `${t.confirmRemoveDomainTitle} (${d})`,
      description: t.confirmRemoveDomainDesc,
      confirmLabel: t.remove,
      danger: true,
    });
    if (!ok) return;
    try {
      await api(`/api/domains/${encodeURIComponent(d)}`, { method: "DELETE" });
      ui.toast("ok", lang === "en" ? `Removed ${d}` : `Đã gỡ domain ${d}`);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    }
  }

  async function switchMode(next: "standalone" | "sidecar") {
    if (next === "sidecar") {
      const ok = await ui.confirm({
        title: t.confirmSidecarTitle,
        description: t.confirmSidecarDesc,
        confirmLabel: t.switchToSidecarBtn,
      });
      if (!ok) return;
    }
    setSwitchingMode(true);
    try {
      await api("/api/settings/mode", {
        method: "PUT",
        body: JSON.stringify({ mode: next }),
      });
      ui.toast("ok", next === "standalone" ? t.switchedStandaloneOk : t.switchedSidecarOk);
      load();
      onModeChanged?.();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSwitchingMode(false);
    }
  }

  async function enableAutoPanelDomain() {
    setPanelBusy(true);
    try {
      const res = await api<{ ok: boolean; panel_domain: string }>("/api/settings/panel-domain", {
        method: "POST",
        body: JSON.stringify({ auto: true }),
      });
      ui.toast("ok", `${t.panelDomainSavedOk} https://${res.panel_domain}`);
      load();
      onModeChanged?.();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setPanelBusy(false);
    }
  }

  async function saveCustomPanelDomain(e: Event) {
    e.preventDefault();
    if (!panelDomainInput.trim()) return;
    setPanelBusy(true);
    try {
      const res = await api<{ ok: boolean; panel_domain: string }>("/api/settings/panel-domain", {
        method: "POST",
        body: JSON.stringify({
          domain: panelDomainInput.trim(),
          force: panelForce,
        }),
      });
      setPanelDomainInput("");
      ui.toast("ok", `${t.panelDomainSavedOk} https://${res.panel_domain}`);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setPanelBusy(false);
    }
  }

  async function disablePanelDomain() {
    const ok = await ui.confirm({
      title: t.panelDomainConfirmDisableTitle,
      description: t.panelDomainConfirmDisableDesc,
      confirmLabel: t.panelDomainDisableBtn,
      danger: true,
    });
    if (!ok) return;
    setPanelBusy(true);
    try {
      await api("/api/settings/panel-domain", { method: "DELETE" });
      ui.toast("ok", t.panelDomainRemovedOk);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setPanelBusy(false);
    }
  }

  async function rotateEntrance() {
    const ok = await ui.confirm({
      title: t.confirmRotateTitle,
      description: t.confirmRotateDesc,
      confirmLabel: t.rotateEntranceBtn,
      danger: true,
    });
    if (!ok) return;
    setPanelBusy(true);
    try {
      await api<{ ok: boolean; entrance_slug: string; entrance_url: string | null }>(
        "/api/settings/entrance/rotate",
        { method: "POST" }
      );
      ui.toast("ok", t.rotatedEntranceOk);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setPanelBusy(false);
    }
  }

  if (data && data.mode !== "standalone") {
    return (
      <div class="max-w-xl tp-card p-6 space-y-4">
        <div class="space-y-2">
          <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
            <Globe size={16} class="text-zinc-400" /> {t.domainsSidecarTitle}
          </h2>
          <p class="text-xs text-zinc-400 leading-relaxed">{t.domainsSidecarDesc}</p>
          <p class="text-xs text-zinc-500">{t.domainsSidecarHint}</p>
        </div>

        {data.caddy_running && (
          <div class="rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3 flex items-start gap-2.5 text-xs text-emerald-200">
            <CheckCircle2 size={15} class="text-emerald-400 shrink-0 mt-0.5" />
            <span>{t.caddyDetectedReady}</span>
          </div>
        )}

        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={switchingMode}
            onClick={() => switchMode("standalone")}
            class="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
          >
            <Zap size={14} />
            {switchingMode ? t.switchingMode : t.enableStandaloneBtn}
          </button>
          {data.caddy_running && (
            <button
              type="button"
              disabled={panelBusy}
              onClick={enableAutoPanelDomain}
              class="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl border border-emerald-500/40 bg-emerald-500/10 hover:bg-emerald-500/20 disabled:opacity-50 text-xs font-medium text-emerald-200 cursor-pointer"
            >
              <ShieldCheck size={14} />
              {t.panelDomainEnableAuto}
            </button>
          )}
        </div>

        <div class="rounded-xl border border-sky-500/25 bg-sky-500/5 p-3.5 flex flex-wrap items-center justify-between gap-3">
          <div class="space-y-0.5 max-w-md">
            <div class="text-xs font-medium text-sky-200 flex items-center gap-1.5">
              <Cloud size={14} class="text-sky-400 shrink-0" />
              {t.cloudWaitlistTitle}
            </div>
            <p class="text-[11px] text-zinc-400 leading-relaxed">{t.cloudWaitlistDesc}</p>
          </div>
          <a
            href={BRAND.cloudWaitlistUrl}
            target="_blank"
            rel="noreferrer"
            class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-sky-500/35 bg-sky-500/15 hover:bg-sky-500/25 text-xs font-medium text-sky-200 shrink-0"
          >
            {t.cloudWaitlistBtn}
            <ExternalLink size={12} />
          </a>
        </div>
      </div>
    );
  }

  return (
    <div class="max-w-3xl space-y-5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
            <Globe size={16} class="text-emerald-400" /> {t.domainsTitle}
          </h2>
          <p class="text-xs text-zinc-400 mt-1">{t.domainsDesc}</p>
        </div>
        {data && (
          <div class="flex items-center gap-2">
            <span class="hidden sm:inline-flex items-center gap-1 text-[11px] px-2 py-1 rounded-full border border-emerald-500/25 bg-emerald-500/10 text-emerald-300">
              <ShieldCheck size={12} />
              {t.secHeadersActive}
            </span>
            <span
              class={`inline-flex items-center gap-1.5 text-xs px-2.5 py-1 rounded-full border ${
                data.caddy_running
                  ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                  : "border-rose-500/30 bg-rose-500/10 text-rose-300"
              }`}
            >
              <ShieldCheck size={13} />
              {data.caddy_running ? t.caddyRunning : t.caddyStopped}
            </span>
            <button
              type="button"
              disabled={switchingMode}
              onClick={() => switchMode("sidecar")}
              class="px-2.5 py-1 rounded-lg border border-zinc-800 text-[11px] text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 cursor-pointer disabled:opacity-50"
            >
              {t.switchToSidecarBtn}
            </button>
          </div>
        )}
      </div>

      <div class="tp-card p-4 space-y-3 border-emerald-500/25">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 class="text-sm font-semibold text-zinc-100 flex items-center gap-1.5">
              <ShieldCheck size={15} class="text-emerald-400" />
              {t.panelDomainTitle}
            </h3>
            <p class="text-xs text-zinc-400 mt-0.5">{t.panelDomainDesc}</p>
          </div>
          {!panelInfo?.panel_domain && (
            <button
              type="button"
              disabled={panelBusy || !data?.caddy_running}
              onClick={enableAutoPanelDomain}
              class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
            >
              <Zap size={13} />
              {t.panelDomainEnableAuto}
            </button>
          )}
        </div>

        {panelInfo?.panel_domain ? (
          <div class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs">
            <div class="flex flex-wrap items-center gap-2 min-w-0">
              {panelInfo.entrance_slug && (
                <span class="inline-flex items-center gap-1 text-[10px] px-2 py-0.5 rounded-full border border-emerald-400/30 bg-emerald-500/20 text-emerald-200 font-medium shrink-0">
                  <ShieldCheck size={11} />
                  {t.stealthBadge}
                </span>
              )}
              <a
                href={panelInfo.entrance_url ?? `https://${panelInfo.panel_domain}`}
                target="_blank"
                rel="noreferrer"
                class="font-mono text-emerald-200 underline hover:text-white inline-flex items-center gap-1.5 break-all"
              >
                {panelInfo.entrance_url ?? `https://${panelInfo.panel_domain}`}
                <ExternalLink size={12} />
              </a>
              <SiteBadge health={data?.health?.[panelInfo.panel_domain]} />
            </div>
            <div class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => {
                  const targetUrl = panelInfo.entrance_url ?? `https://${panelInfo.panel_domain}`;
                  navigator.clipboard?.writeText(targetUrl).then(
                    () => ui.toast("info", "Copied"),
                    () => {}
                  );
                }}
                class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-zinc-900 hover:bg-zinc-800 text-zinc-200 cursor-pointer"
              >
                <Copy size={12} /> Copy
              </button>
              <button
                type="button"
                disabled={panelBusy}
                onClick={rotateEntrance}
                class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg border border-amber-500/30 text-amber-200 hover:bg-amber-500/15 disabled:opacity-50 cursor-pointer"
              >
                <RefreshCw size={12} /> {t.rotateEntranceBtn}
              </button>
              <button
                type="button"
                disabled={panelBusy}
                onClick={disablePanelDomain}
                class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg border border-rose-500/30 text-rose-300 hover:bg-rose-500/15 disabled:opacity-50 cursor-pointer"
              >
                <Trash2 size={12} /> {t.panelDomainDisableBtn}
              </button>
            </div>
          </div>
        ) : (
          <form onSubmit={saveCustomPanelDomain} class="flex flex-wrap items-center gap-2">
            <input
              type="text"
              placeholder={t.panelDomainCustomPlaceholder}
              value={panelDomainInput}
              onInput={(e) => setPanelDomainInput((e.target as HTMLInputElement).value)}
              class="flex-1 min-w-[200px] rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
            />
            <label class="inline-flex items-center gap-1.5 text-[11px] text-zinc-400 cursor-pointer">
              <input
                type="checkbox"
                checked={panelForce}
                onChange={(e) => setPanelForce((e.target as HTMLInputElement).checked)}
                class="accent-emerald-500"
              />
              Cloudflare Proxy
            </label>
            <button
              type="submit"
              disabled={panelBusy || !panelDomainInput.trim()}
              class="px-3 py-1.5 rounded-lg border border-zinc-700 hover:bg-zinc-800 disabled:opacity-50 text-xs text-zinc-200 cursor-pointer"
            >
              {t.panelDomainSetBtn}
            </button>
          </form>
        )}
      </div>

      <form onSubmit={add} class="tp-card p-4 space-y-3">
        <div class="grid grid-cols-1 sm:grid-cols-12 gap-3">
          <div class="sm:col-span-5">
            <label class="block text-xs text-zinc-400 mb-1">{t.domainName}</label>
            <input
              type="text"
              required
              placeholder="app.example.com"
              value={domain}
              onInput={(e) => setDomain((e.target as HTMLInputElement).value)}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-sm text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
            />
          </div>
          <div class="sm:col-span-5">
            <label class="block text-xs text-zinc-400 mb-1">{t.colContainer}</label>
            <select
              value={container}
              onChange={(e) => setContainer((e.target as HTMLSelectElement).value)}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            >
              {containers.map((c) => (
                <option key={c.id} value={c.name}>
                  {c.name} ({c.state})
                </option>
              ))}
            </select>
          </div>
          <div class="sm:col-span-2">
            <label class="block text-xs text-zinc-400 mb-1">{t.containerPort}</label>
            <input
              type="number"
              min={1}
              max={65535}
              required
              value={port}
              onInput={(e) => setPort((e.target as HTMLInputElement).value)}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-sm text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
            />
          </div>
        </div>

        <div class="space-y-2.5 pt-1">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="flex flex-col gap-1.5">
              <label class="inline-flex items-center gap-2 text-xs text-zinc-400 cursor-pointer">
                <input
                  type="checkbox"
                  checked={force}
                  onChange={(e) => setForce((e.target as HTMLInputElement).checked)}
                  class="accent-emerald-500"
                />
                {t.skipIpCheck}
              </label>
              <label class="inline-flex items-center gap-2 text-xs text-zinc-400 cursor-pointer">
                <input
                  type="checkbox"
                  checked={addAuth}
                  onChange={(e) => setAddAuth((e.target as HTMLInputElement).checked)}
                  class="accent-emerald-500"
                />
                <Lock size={12} class="text-emerald-400" />
                {t.basicAuthOptional}
              </label>
            </div>
            <button
              type="submit"
              disabled={saving || !container}
              class="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
            >
              <Plus size={14} />
              {saving ? t.attaching : t.attachDomainBtn}
            </button>
          </div>

          {addAuth && (
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-2 border-t border-zinc-800/80">
              <div>
                <label class="block text-[11px] text-zinc-400 mb-1">{t.basicAuthUser}</label>
                <input
                  type="text"
                  required
                  value={addUser}
                  onInput={(e) => setAddUser((e.target as HTMLInputElement).value)}
                  class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="block text-[11px] text-zinc-400 mb-1">{t.basicAuthPass}</label>
                <input
                  type="password"
                  required
                  minLength={6}
                  value={addPass}
                  onInput={(e) => setAddPass((e.target as HTMLInputElement).value)}
                  class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
            </div>
          )}
        </div>
      </form>

      <div class="tp-card overflow-hidden">
        {!data || data.domains.length === 0 ? (
          <div class="p-6 text-center text-xs text-zinc-500">{t.noDomains}</div>
        ) : (
          <table class="w-full text-left text-xs">
            <thead class="border-b border-zinc-800 text-zinc-400 bg-zinc-900/60">
              <tr>
                <th class="py-2.5 px-4 font-medium">{t.colDomain}</th>
                <th class="py-2.5 px-3 font-medium">{t.colTarget}</th>
                <th class="py-2.5 px-4 font-medium text-right">{t.colActions}</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-zinc-800/70">
              {data.domains.map((d) => (
                <tr key={d.domain} class="hover:bg-zinc-900/60">
                  <td class="py-2.5 px-4">
                    <div class="flex flex-wrap items-center gap-2">
                      <a
                        href={`https://${d.domain}`}
                        target="_blank"
                        rel="noreferrer"
                        class="inline-flex items-center gap-1.5 font-mono text-emerald-400 hover:underline"
                      >
                        https://{d.domain}
                        <ExternalLink size={12} />
                      </a>
                      {d.basic_auth_user && (
                        <span class="inline-flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/30 text-emerald-300">
                          <Lock size={10} /> {t.domainLockedBadge} ({d.basic_auth_user})
                        </span>
                      )}
                    </div>
                    <div class="mt-1">
                      <SiteBadge health={data.health?.[d.domain]} />
                    </div>
                  </td>
                  <td class="py-2.5 px-3 font-mono text-zinc-300">
                    {d.container_name}:{d.container_port}
                  </td>
                  <td class="py-2.5 px-4 text-right whitespace-nowrap">
                    <div class="inline-flex items-center gap-1">
                      <button
                        type="button"
                        onClick={() => openEdit(d)}
                        class="p-1.5 rounded text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 cursor-pointer"
                        title={t.editDomainBtn}
                      >
                        <Pencil size={14} />
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setLockDomain(d);
                          setLockUser(d.basic_auth_user ?? "admin");
                          setLockPass("");
                        }}
                        class={`p-1.5 rounded cursor-pointer ${
                          d.basic_auth_user
                            ? "text-emerald-400 hover:bg-emerald-500/15"
                            : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800"
                        }`}
                        title={t.domainLockBtn}
                      >
                        {d.basic_auth_user ? <Lock size={14} /> : <Unlock size={14} />}
                      </button>
                      <button
                        onClick={() => remove(d.domain)}
                        class="p-1.5 rounded text-rose-400 hover:bg-rose-500/15 cursor-pointer"
                        title={t.remove}
                      >
                        <Trash2 size={14} />
                      </button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
      <p class="text-[11px] text-zinc-500 leading-relaxed">{t.siteWatchNote}</p>

      {editDomain && (
        <div
          class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-xs p-4"
          onClick={(e) => {
            if (e.target === e.currentTarget && !savingEdit) setEditDomain(null);
          }}
        >
          <form onSubmit={saveEdit} class="w-full max-w-md tp-card p-5 space-y-4 shadow-2xl">
            <div class="flex items-center justify-between">
              <div class="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <Pencil size={15} class="text-emerald-400" /> {t.editDomainTitle}
              </div>
              <button
                type="button"
                disabled={savingEdit}
                onClick={() => setEditDomain(null)}
                class="text-zinc-400 hover:text-zinc-200 cursor-pointer"
              >
                <X size={15} />
              </button>
            </div>
            <p class="text-xs text-zinc-400">{t.editDomainDesc}</p>
            <div class="space-y-2.5">
              <div>
                <label class="block text-xs text-zinc-400 mb-1">{t.domainName}</label>
                <input
                  type="text"
                  required
                  value={editName}
                  onInput={(e) => setEditName((e.target as HTMLInputElement).value)}
                  class="w-full rounded-xl border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div class="grid grid-cols-3 gap-2.5">
                <div class="col-span-2">
                  <label class="block text-xs text-zinc-400 mb-1">{t.colContainer}</label>
                  <select
                    value={editContainer}
                    onChange={(e) => setEditContainer((e.target as HTMLSelectElement).value)}
                    class="w-full rounded-xl border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
                  >
                    {!containers.some((c) => c.name === editDomain.container_name) && (
                      <option value={editDomain.container_name}>{editDomain.container_name}</option>
                    )}
                    {containers.map((c) => (
                      <option key={c.id} value={c.name}>
                        {c.name} ({c.state})
                      </option>
                    ))}
                  </select>
                </div>
                <div>
                  <label class="block text-xs text-zinc-400 mb-1">{t.containerPort}</label>
                  <input
                    type="number"
                    min={1}
                    max={65535}
                    required
                    value={editPort}
                    onInput={(e) => setEditPort((e.target as HTMLInputElement).value)}
                    class="w-full rounded-xl border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                  />
                </div>
              </div>
              {editName.trim().toLowerCase() !== editDomain.domain && (
                <label class="inline-flex items-center gap-2 text-xs text-zinc-400 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={editForce}
                    onChange={(e) => setEditForce((e.target as HTMLInputElement).checked)}
                    class="accent-emerald-500"
                  />
                  {t.skipIpCheck}
                </label>
              )}
            </div>
            <div class="flex items-center justify-end gap-2 pt-1">
              <button
                type="button"
                disabled={savingEdit}
                onClick={() => setEditDomain(null)}
                class="px-3 py-1.5 rounded-xl border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
              >
                {t.cancel}
              </button>
              <button
                type="submit"
                disabled={savingEdit || !editContainer}
                class="px-4 py-1.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
              >
                {savingEdit ? t.editDomainSaving : t.editDomainSaveBtn}
              </button>
            </div>
          </form>
        </div>
      )}

      {lockDomain && (
        <div
          class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-xs p-4"
          onClick={(e) => {
            if (e.target === e.currentTarget && !savingLock) setLockDomain(null);
          }}
        >
          <form onSubmit={saveLock} class="w-full max-w-sm tp-card p-5 space-y-4 shadow-2xl">
            <div class="flex items-center justify-between">
              <div class="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <Lock size={15} class="text-emerald-400" /> {t.lockModalTitle}
              </div>
              <button
                type="button"
                disabled={savingLock}
                onClick={() => setLockDomain(null)}
                class="text-zinc-400 hover:text-zinc-200 cursor-pointer"
              >
                <X size={15} />
              </button>
            </div>
            <p class="text-xs text-zinc-400">
              <span class="font-mono text-emerald-300">{lockDomain.domain}</span> — {t.lockModalDesc}
            </p>
            <div class="space-y-2.5">
              <div>
                <label class="block text-xs text-zinc-400 mb-1">{t.basicAuthUser}</label>
                <input
                  type="text"
                  required
                  value={lockUser}
                  onInput={(e) => setLockUser((e.target as HTMLInputElement).value)}
                  class="w-full rounded-xl border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="block text-xs text-zinc-400 mb-1">{t.basicAuthPass}</label>
                <input
                  type="password"
                  required
                  minLength={6}
                  value={lockPass}
                  onInput={(e) => setLockPass((e.target as HTMLInputElement).value)}
                  class="w-full rounded-xl border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
            </div>
            <div class="flex items-center justify-between gap-2 pt-1">
              {lockDomain.basic_auth_user ? (
                <button
                  type="button"
                  disabled={savingLock}
                  onClick={() => clearLock(lockDomain)}
                  class="px-3 py-1.5 rounded-xl border border-rose-500/35 text-xs text-rose-300 hover:bg-rose-500/15 cursor-pointer"
                >
                  {t.removeLockBtn}
                </button>
              ) : (
                <span />
              )}
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  disabled={savingLock}
                  onClick={() => setLockDomain(null)}
                  class="px-3 py-1.5 rounded-xl border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                >
                  {t.cancel}
                </button>
                <button
                  type="submit"
                  disabled={savingLock}
                  class="px-4 py-1.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white cursor-pointer"
                >
                  {t.saveLockBtn}
                </button>
              </div>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}
