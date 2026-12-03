import { useEffect, useState } from "preact/hooks";
import { CheckCircle2, ExternalLink, Globe, Plus, ShieldCheck, Trash2, Zap } from "lucide-preact";
import { api, ApiErr, type ContainerView, type DomainRecord, type DomainsResponse } from "../api";
import { useT } from "../i18n";
import { useUi } from "./UiKit";

interface Props {
  containers: ContainerView[];
  onModeChanged?: () => void;
}

export function Domains({ containers, onModeChanged }: Props) {
  const { lang, t } = useT();
  const ui = useUi();
  const [data, setData] = useState<DomainsResponse | null>(null);
  const [domain, setDomain] = useState("");
  const [container, setContainer] = useState("");
  const [port, setPort] = useState("80");
  const [force, setForce] = useState(false);
  const [saving, setSaving] = useState(false);
  const [switchingMode, setSwitchingMode] = useState(false);

  const load = () => {
    api<DomainsResponse>("/api/domains")
      .then(setData)
      .catch((e) => ui.toast("err", e instanceof ApiErr ? e.message : "Error"));
  };

  useEffect(load, []);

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
        }),
      });
      setDomain("");
      ui.toast("ok", `https://${rec.domain} -> ${rec.container_name}:${rec.container_port}`);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSaving(false);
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

        <div>
          <button
            type="button"
            disabled={switchingMode}
            onClick={() => switchMode("standalone")}
            class="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
          >
            <Zap size={14} />
            {switchingMode ? t.switchingMode : t.enableStandaloneBtn}
          </button>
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

        <div class="flex flex-wrap items-center justify-between gap-3 pt-1">
          <label class="inline-flex items-center gap-2 text-xs text-zinc-400 cursor-pointer">
            <input
              type="checkbox"
              checked={force}
              onChange={(e) => setForce((e.target as HTMLInputElement).checked)}
              class="accent-emerald-500"
            />
            {t.skipIpCheck}
          </label>
          <button
            type="submit"
            disabled={saving || !container}
            class="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
          >
            <Plus size={14} />
            {saving ? t.attaching : t.attachDomainBtn}
          </button>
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
                <th class="py-2.5 px-4 font-medium text-right">{t.delete}</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-zinc-800/70">
              {data.domains.map((d) => (
                <tr key={d.domain} class="hover:bg-zinc-900/60">
                  <td class="py-2.5 px-4">
                    <a
                      href={`https://${d.domain}`}
                      target="_blank"
                      rel="noreferrer"
                      class="inline-flex items-center gap-1.5 font-mono text-emerald-400 hover:underline"
                    >
                      https://{d.domain}
                      <ExternalLink size={12} />
                    </a>
                  </td>
                  <td class="py-2.5 px-3 font-mono text-zinc-300">
                    {d.container_name}:{d.container_port}
                  </td>
                  <td class="py-2.5 px-4 text-right">
                    <button
                      onClick={() => remove(d.domain)}
                      class="p-1.5 rounded text-rose-400 hover:bg-rose-500/15 cursor-pointer"
                      title={t.remove}
                    >
                      <Trash2 size={14} />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </div>
  );
}
