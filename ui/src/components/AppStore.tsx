import { useEffect, useMemo, useState } from "preact/hooks";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  FileCode2,
  Globe,
  Rocket,
  Search,
  Sparkles,
  X,
} from "lucide-preact";
import {
  api,
  ApiErr,
  type AppCategory,
  type AppTemplate,
  type ContainerView,
  type QuickDeployResult,
  type StackInfo,
} from "../api";
import { useT } from "../i18n";
import { DeployModal } from "./DeployModal";
import { useUi } from "./UiKit";

interface Props {
  mode: string;
  containers: ContainerView[];
  memAvailableBytes: number | null;
  onDeployed: () => void;
  onOpenDomains: () => void;
  onOpenContainers: () => void;
}

const CATEGORIES: ("all" | AppCategory)[] = [
  "all",
  "website",
  "automation",
  "tools",
  "dev",
  "database",
];

export function AppStore({
  mode,
  containers,
  memAvailableBytes,
  onDeployed,
  onOpenDomains,
  onOpenContainers,
}: Props) {
  const { lang, t } = useT();
  const ui = useUi();

  const [templates, setTemplates] = useState<AppTemplate[]>([]);
  const [stacks, setStacks] = useState<StackInfo[]>([]);
  const [query, setQuery] = useState("");
  const [cat, setCat] = useState<"all" | AppCategory>("all");

  const [selectedTpl, setSelectedTpl] = useState<AppTemplate | null>(null);
  const [customDeployOpen, setCustomDeployOpen] = useState(false);
  const [customInitialTpl, setCustomInitialTpl] = useState<AppTemplate | null>(null);

  const [stackName, setStackName] = useState("");
  const [domain, setDomain] = useState("");
  const [forceDns, setForceDns] = useState(false);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [result, setResult] = useState<QuickDeployResult | null>(null);

  const loadData = () => {
    api<AppTemplate[]>("/api/templates").then(setTemplates).catch(() => {});
    api<StackInfo[]>("/api/stacks").then(setStacks).catch(() => {});
  };

  useEffect(loadData, []);

  const installedNames = useMemo(() => {
    const s = new Set<string>();
    for (const st of stacks) s.add(st.name);
    for (const c of containers) {
      if (c.compose_project) s.add(c.compose_project);
    }
    return s;
  }, [stacks, containers]);

  const catLabel = (c: "all" | AppCategory) => {
    switch (c) {
      case "all":
        return t.catAll;
      case "website":
        return t.catWebsite;
      case "automation":
        return t.catAutomation;
      case "tools":
        return t.catTools;
      case "dev":
        return t.catDev;
      case "database":
        return t.catDatabase;
    }
  };

  const catCounts = useMemo(() => {
    const counts: Record<string, number> = { all: templates.length };
    for (const tpl of templates) {
      counts[tpl.category] = (counts[tpl.category] ?? 0) + 1;
    }
    return counts;
  }, [templates]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return templates.filter((tpl) => {
      if (cat !== "all" && tpl.category !== cat) return false;
      if (!q) return true;
      const desc = lang === "en" ? tpl.description_en : tpl.description;
      return (
        tpl.name.toLowerCase().includes(q) ||
        tpl.id.toLowerCase().includes(q) ||
        desc.toLowerCase().includes(q)
      );
    });
  }, [templates, cat, query, lang]);

  function openQuickModal(tpl: AppTemplate) {
    let defaultName = tpl.id;
    let idx = 2;
    while (installedNames.has(defaultName)) {
      defaultName = `${tpl.id}-${idx++}`;
    }
    setSelectedTpl(tpl);
    setStackName(defaultName);
    setDomain("");
    setForceDns(false);
    setErr(null);
    setResult(null);
  }

  function closeQuickModal() {
    if (busy) return;
    setSelectedTpl(null);
    setResult(null);
    setErr(null);
  }

  async function submitQuickDeploy(e: Event) {
    e.preventDefault();
    if (!selectedTpl) return;
    setBusy(true);
    setErr(null);
    try {
      const res = await api<QuickDeployResult>("/api/stacks/quick", {
        method: "POST",
        body: JSON.stringify({
          template: selectedTpl.id,
          name: stackName.trim() || undefined,
          domain: domain.trim() || undefined,
          force_dns: forceDns,
        }),
      });
      setResult(res);
      ui.toast("ok", `${t.installDoneTitle} (${res.stack})`);
      loadData();
      onDeployed();
    } catch (e) {
      setErr(e instanceof ApiErr ? e.message : "Error");
    } finally {
      setBusy(false);
    }
  }

  const lowRam = memAvailableBytes !== null && memAvailableBytes < 220 * 1024 * 1024;

  return (
    <div class="space-y-5">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 class="text-lg font-semibold text-zinc-100 flex items-center gap-2">
            <Sparkles size={18} class="text-emerald-400" />
            {t.storeTitle}
          </h1>
          <p class="text-xs text-zinc-400 mt-1">{t.storeSubtitle}</p>
        </div>
        <button
          type="button"
          onClick={() => {
            setCustomInitialTpl(null);
            setCustomDeployOpen(true);
          }}
          class="inline-flex items-center gap-1.5 px-3 py-2 rounded-lg border border-zinc-700 bg-zinc-900 hover:bg-zinc-800 text-xs font-medium text-zinc-200 transition cursor-pointer"
        >
          <FileCode2 size={14} /> {t.storeCustomDeploy}
        </button>
      </div>

      <div class="flex flex-col sm:flex-row gap-3 sm:items-center justify-between">
        <div class="flex items-center gap-1.5 overflow-x-auto no-scrollbar pb-1 sm:pb-0">
          {CATEGORIES.map((c) => (
            <button
              key={c}
              type="button"
              onClick={() => setCat(c)}
              class={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium whitespace-nowrap transition cursor-pointer ${
                cat === c
                  ? "bg-emerald-500/15 text-emerald-300 border border-emerald-500/30"
                  : "border border-zinc-800 bg-zinc-900/50 text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800"
              }`}
            >
              <span>{catLabel(c)}</span>
              <span class="text-[10px] font-mono opacity-75">{catCounts[c] ?? 0}</span>
            </button>
          ))}
        </div>

        <div class="relative w-full sm:w-72">
          <Search size={14} class="absolute left-3 top-1/2 -translate-y-1/2 text-zinc-500" />
          <input
            type="text"
            value={query}
            onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
            placeholder={t.storeSearch}
            class="w-full rounded-lg border border-zinc-800 bg-zinc-900/60 pl-8 pr-3 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500 focus:outline-none"
          />
        </div>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3.5">
        {filtered.map((tpl) => {
          const isInstalled = installedNames.has(tpl.id);
          const desc = lang === "en" ? tpl.description_en : tpl.description;
          return (
            <div
              key={tpl.id}
              onClick={() => openQuickModal(tpl)}
              class="group rounded-xl border border-zinc-800 bg-zinc-900/50 hover:border-emerald-500/40 hover:bg-zinc-900 p-4 flex flex-col justify-between gap-3 transition cursor-pointer"
            >
              <div class="space-y-2">
                <div class="flex items-start justify-between gap-2">
                  <div class="flex items-center gap-2.5 min-w-0">
                    <span class="h-9 w-9 rounded-lg bg-zinc-800/80 border border-zinc-700/60 flex items-center justify-center text-lg shrink-0">
                      {tpl.icon}
                    </span>
                    <div class="min-w-0">
                      <h3 class="text-sm font-semibold text-zinc-100 truncate group-hover:text-emerald-300 transition">
                        {tpl.name}
                      </h3>
                      <div class="flex items-center gap-1.5 mt-0.5">
                        <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-400">
                          ~{tpl.ram_hint}
                        </span>
                        {isInstalled && (
                          <span class="text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                            {t.installedBadge}
                          </span>
                        )}
                      </div>
                    </div>
                  </div>
                </div>
                <p class="text-xs text-zinc-400 leading-relaxed">{desc}</p>
              </div>

              <div class="flex items-center justify-between pt-2 border-t border-zinc-800/70">
                <span class="text-[11px] text-zinc-500">{catLabel(tpl.category)}</span>
                <span class="inline-flex items-center gap-1 text-xs font-medium text-emerald-400 group-hover:text-emerald-300">
                  <Rocket size={13} /> {t.quickInstallBtn}
                </span>
              </div>
            </div>
          );
        })}
      </div>

      {selectedTpl && (
        <div
          class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-xs p-4"
          onClick={(e) => {
            if (e.target === e.currentTarget) closeQuickModal();
          }}
        >
          <div class="w-full max-w-md rounded-xl border border-zinc-800 bg-zinc-900 shadow-2xl overflow-hidden">
            <div class="flex items-center justify-between px-5 py-3.5 border-b border-zinc-800">
              <div class="flex items-center gap-2.5 min-w-0">
                <span class="text-lg">{selectedTpl.icon}</span>
                <div class="min-w-0">
                  <div class="text-sm font-semibold text-zinc-100 truncate">
                    {selectedTpl.name}
                  </div>
                  <div class="text-[11px] text-zinc-400">~{selectedTpl.ram_hint} RAM</div>
                </div>
              </div>
              <button
                type="button"
                onClick={closeQuickModal}
                class="text-zinc-400 hover:text-zinc-200 cursor-pointer"
              >
                <X size={16} />
              </button>
            </div>

            {result ? (
              <div class="p-5 space-y-4">
                <div class="flex items-start gap-3">
                  <div class="h-9 w-9 rounded-lg bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400 shrink-0">
                    <CheckCircle2 size={18} />
                  </div>
                  <div class="space-y-1 min-w-0">
                    <h3 class="text-sm font-semibold text-zinc-100">{t.installDoneTitle}</h3>
                    <p class="text-xs text-zinc-400 font-mono">
                      stack: {result.stack}
                      {result.container ? ` · ${result.container}` : ""}
                    </p>
                  </div>
                </div>

                {result.url && (
                  <a
                    href={result.url}
                    target="_blank"
                    rel="noreferrer"
                    class="w-full inline-flex items-center justify-center gap-2 px-4 py-2.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white transition"
                  >
                    <ExternalLink size={14} />
                    {t.openWebsiteBtn} ({result.url})
                  </a>
                )}

                {result.domain_error && (
                  <div class="rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 space-y-2 text-xs text-amber-200">
                    <p>{t.domainRetryHint}</p>
                    <p class="font-mono text-amber-300">{result.domain_error}</p>
                    <button
                      type="button"
                      onClick={() => {
                        setSelectedTpl(null);
                        onOpenDomains();
                      }}
                      class="inline-flex items-center gap-1 px-2.5 py-1 rounded bg-amber-500/20 hover:bg-amber-500/30 text-amber-100 font-medium cursor-pointer"
                    >
                      <Globe size={12} /> {t.openDomainsTab}
                    </button>
                  </div>
                )}

                {!result.url && !result.domain_error && (
                  <div class="rounded-lg border border-zinc-800 bg-zinc-950 p-3 space-y-2 text-xs text-zinc-300">
                    <p class="text-zinc-400">{t.localAccessHint}</p>
                    <pre class="font-mono text-[11px] text-emerald-300 overflow-x-auto">
                      {`ssh -L ${result.local_port}:127.0.0.1:${result.local_port} root@<IP-VPS>`}
                    </pre>
                    <p class="font-mono text-[11px] text-zinc-400">
                      → http://localhost:{result.local_port}
                    </p>
                  </div>
                )}

                <div class="flex justify-end gap-2 pt-1">
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedTpl(null);
                      onOpenContainers();
                    }}
                    class="px-3.5 py-1.5 rounded-lg border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                  >
                    {t.viewContainersBtn}
                  </button>
                  <button
                    type="button"
                    onClick={closeQuickModal}
                    class="px-4 py-1.5 rounded-lg bg-zinc-100 hover:bg-white text-xs font-medium text-zinc-950 cursor-pointer"
                  >
                    {t.doneBtn}
                  </button>
                </div>
              </div>
            ) : (
              <form onSubmit={submitQuickDeploy} class="p-5 space-y-4">
                <p class="text-xs text-zinc-400">{t.quickModalSub}</p>

                {lowRam && (
                  <div class="rounded-lg border border-amber-500/30 bg-amber-500/10 p-2.5 flex items-start gap-2 text-xs text-amber-200">
                    <AlertTriangle size={14} class="shrink-0 mt-0.5 text-amber-400" />
                    <span>{t.lowRamWarn}</span>
                  </div>
                )}

                {err && (
                  <pre class="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300 whitespace-pre-wrap font-mono">
                    {err}
                  </pre>
                )}

                <div>
                  <label class="block text-xs text-zinc-300 mb-1">{t.appNameLabel}</label>
                  <input
                    type="text"
                    value={stackName}
                    onInput={(e) => setStackName((e.target as HTMLInputElement).value)}
                    placeholder={selectedTpl.id}
                    class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                  />
                  <p class="text-[11px] text-zinc-500 mt-1">{t.appNameHint}</p>
                </div>

                {selectedTpl.web &&
                  (mode === "standalone" ? (
                    <div class="space-y-2">
                      <label class="block text-xs text-zinc-300">{t.domainOptionalLabel}</label>
                      <input
                        type="text"
                        value={domain}
                        onInput={(e) => setDomain((e.target as HTMLInputElement).value)}
                        placeholder={t.domainOptionalPlaceholder}
                        class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                      />
                      <p class="text-[11px] text-zinc-500 leading-relaxed">
                        {t.domainAutoSslHint}
                      </p>
                      {domain.trim() && (
                        <label class="flex items-center gap-2 text-xs text-zinc-300 cursor-pointer pt-0.5">
                          <input
                            type="checkbox"
                            checked={forceDns}
                            onChange={(e) => setForceDns((e.target as HTMLInputElement).checked)}
                            class="rounded border-zinc-700 bg-zinc-950 text-emerald-500"
                          />
                          <span>{t.skipIpCheck}</span>
                        </label>
                      )}
                    </div>
                  ) : (
                    <div class="rounded-lg border border-zinc-800 bg-zinc-950/60 p-3 text-[11px] text-zinc-400 leading-relaxed">
                      {t.sidecarNoDomainHint}
                    </div>
                  ))}

                <div class="flex items-center justify-between pt-2 border-t border-zinc-800/80">
                  <button
                    type="button"
                    onClick={() => {
                      const tpl = selectedTpl;
                      setSelectedTpl(null);
                      setCustomInitialTpl(tpl);
                      setCustomDeployOpen(true);
                    }}
                    class="text-[11px] text-zinc-400 hover:text-emerald-400 cursor-pointer"
                  >
                    {t.advancedEditYaml}
                  </button>

                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={closeQuickModal}
                      disabled={busy}
                      class="px-3 py-2 rounded-lg border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                    >
                      {t.cancel}
                    </button>
                    <button
                      type="submit"
                      disabled={busy}
                      class="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
                    >
                      <Rocket size={13} />
                      {busy ? t.installingBtn : t.installNowBtn}
                    </button>
                  </div>
                </div>
              </form>
            )}
          </div>
        </div>
      )}

      {customDeployOpen && (
        <DeployModal
          initialTemplate={customInitialTpl}
          onClose={() => {
            setCustomDeployOpen(false);
            setCustomInitialTpl(null);
          }}
          onDeployed={() => {
            loadData();
            onDeployed();
          }}
        />
      )}
    </div>
  );
}
