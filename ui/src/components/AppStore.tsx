import { useEffect, useMemo, useState } from "preact/hooks";
import {
  AlertTriangle,
  BookOpen,
  CheckCircle2,
  ExternalLink,
  FileCode2,
  Globe,
  Loader2,
  Rocket,
  Search,
  ShieldCheck,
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
import { formatBytes } from "../format";
import { useT } from "../i18n";
import { AppIcon } from "./AppIcon";
import { DeployModal } from "./DeployModal";
import { useUi } from "./UiKit";

interface Props {
  mode: string;
  containers: ContainerView[];
  memAvailableBytes: number | null;
  memTotalBytes: number | null;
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

function parseRamMb(hint: string): number {
  const m = hint.match(/(\d+)/);
  return m ? Number(m[1]) : 128;
}

export function AppStore({
  mode,
  containers,
  memAvailableBytes,
  memTotalBytes,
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
  const [stepIdx, setStepIdx] = useState(0);
  const [err, setErr] = useState<string | null>(null);
  const [ramConflict, setRamConflict] = useState(false);
  const [result, setResult] = useState<QuickDeployResult | null>(null);

  const loadData = () => {
    api<AppTemplate[]>("/api/templates").then(setTemplates).catch(() => {});
    api<StackInfo[]>("/api/stacks").then(setStacks).catch(() => {});
  };

  useEffect(loadData, []);

  useEffect(() => {
    if (!selectedTpl) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !busy) {
        setSelectedTpl(null);
        setResult(null);
        setErr(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selectedTpl, busy]);

  useEffect(() => {
    if (!busy) {
      setStepIdx(0);
      return;
    }
    setStepIdx(0);
    const t1 = setTimeout(() => setStepIdx(1), 1200);
    const t2 = setTimeout(() => setStepIdx(2), 4500);
    return () => {
      clearTimeout(t1);
      clearTimeout(t2);
    };
  }, [busy]);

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
    setRamConflict(false);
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
    await runQuickDeploy(false);
  }

  async function runQuickDeploy(forceRam: boolean) {
    if (!selectedTpl) return;
    setBusy(true);
    setErr(null);
    setRamConflict(false);
    try {
      const res = await api<QuickDeployResult>("/api/stacks/quick", {
        method: "POST",
        body: JSON.stringify({
          template: selectedTpl.id,
          name: stackName.trim() || undefined,
          domain: domain.trim() || undefined,
          force_dns: forceDns,
          force_ram: forceRam,
          lang,
        }),
      });
      setResult(res);
      ui.toast("ok", `${t.installDoneTitle} (${res.stack})`);
      loadData();
      onDeployed();
    } catch (e) {
      if (e instanceof ApiErr && e.status === 409) setRamConflict(true);
      setErr(e instanceof ApiErr ? e.message : "Error");
    } finally {
      setBusy(false);
    }
  }

  const capacity = useMemo(() => {
    if (!selectedTpl || memTotalBytes == null || memAvailableBytes == null || memTotalBytes <= 0) {
      return null;
    }
    const appBytes = parseRamMb(selectedTpl.ram_hint) * 1024 * 1024;
    const usedBytes = Math.max(0, memTotalBytes - memAvailableBytes);
    const usedPct = Math.min(100, (usedBytes / memTotalBytes) * 100);
    const appPct = Math.min(100 - usedPct, (appBytes / memTotalBytes) * 100);
    const tight = appBytes > memAvailableBytes * 0.85 || memAvailableBytes < 220 * 1024 * 1024;
    return { appBytes, usedPct, appPct, tight };
  }, [selectedTpl, memTotalBytes, memAvailableBytes]);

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
          class="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl border border-zinc-700/80 bg-zinc-900/80 hover:bg-zinc-800 text-xs font-medium text-zinc-200 transition cursor-pointer"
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
              class={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-medium whitespace-nowrap transition cursor-pointer ${
                cat === c
                  ? "bg-emerald-500/15 text-emerald-300 border border-emerald-500/30"
                  : "border border-zinc-800/90 bg-zinc-900/50 text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800"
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
            class="w-full rounded-xl border border-zinc-800 bg-zinc-900/70 pl-8 pr-3 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500 focus:outline-none"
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
              class="group tp-card hover:border-emerald-500/45 hover:bg-zinc-900/90 p-4 flex flex-col justify-between gap-3.5 transition cursor-pointer"
            >
              <div class="space-y-3">
                <div class="flex items-start justify-between gap-2">
                  <div class="flex items-center gap-3 min-w-0">
                    <AppIcon id={tpl.id} category={tpl.category} size="md" />
                    <div class="min-w-0">
                      <h3 class="text-sm font-semibold text-zinc-100 truncate group-hover:text-emerald-300 transition">
                        {tpl.name}
                      </h3>
                      <div class="text-[11px] text-zinc-500 font-mono">~{tpl.ram_hint} RAM</div>
                    </div>
                  </div>
                  {isInstalled && (
                    <span class="shrink-0 text-[10px] px-2 py-0.5 rounded-full bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                      {t.installedBadge}
                    </span>
                  )}
                </div>
                <p class="text-xs text-zinc-400 leading-relaxed">{desc}</p>
              </div>

              <div class="flex items-center justify-between gap-2 pt-2.5 border-t border-zinc-800/70">
                <div class="flex items-center gap-1.5">
                  <span class="text-[10px] px-2 py-0.5 rounded-md bg-zinc-800/80 text-zinc-300 border border-zinc-700/60">
                    {t.tagOneClick}
                  </span>
                  <span class="text-[10px] px-2 py-0.5 rounded-md bg-zinc-950/70 text-zinc-400 border border-zinc-800">
                    {catLabel(tpl.category)}
                  </span>
                </div>
                <span class="inline-flex items-center gap-1 text-xs font-medium text-emerald-400 group-hover:text-emerald-300 shrink-0">
                  <Rocket size={13} /> {t.quickInstallBtn}
                </span>
              </div>
            </div>
          );
        })}
      </div>

      {/* Right Slide-Over Deploy Drawer */}
      {selectedTpl && (
        <div
          class="fixed inset-0 z-50 flex justify-end bg-black/65 backdrop-blur-xs"
          onClick={(e) => {
            if (e.target === e.currentTarget) closeQuickModal();
          }}
        >
          <div class="w-full max-w-md h-full bg-zinc-950 border-l border-zinc-800 shadow-2xl flex flex-col">
            <div class="flex items-center justify-between px-5 py-4 border-b border-zinc-800">
              <div class="flex items-center gap-3 min-w-0">
                <AppIcon id={selectedTpl.id} category={selectedTpl.category} size="lg" />
                <div class="min-w-0">
                  <div class="text-sm font-semibold text-zinc-100 truncate">
                    {selectedTpl.name}
                  </div>
                  <div class="text-[11px] text-zinc-400">
                    {catLabel(selectedTpl.category)} · ~{selectedTpl.ram_hint} RAM
                  </div>
                </div>
              </div>
              <button
                type="button"
                onClick={closeQuickModal}
                disabled={busy}
                class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 disabled:opacity-40 cursor-pointer"
              >
                <X size={16} />
              </button>
            </div>

            {result ? (
              <div class="flex-1 overflow-y-auto p-5 space-y-5">
                <div class="flex items-start gap-3">
                  <div class="h-10 w-10 rounded-xl bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400 shrink-0">
                    <CheckCircle2 size={20} />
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
                    class="w-full inline-flex items-center justify-center gap-2 px-4 py-2.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white transition"
                  >
                    <ExternalLink size={14} />
                    {t.openWebsiteBtn} ({result.url})
                  </a>
                )}

                {result.domain_error && (
                  <div class="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3.5 space-y-2 text-xs text-amber-200">
                    <p>{t.domainRetryHint}</p>
                    <p class="font-mono text-amber-300">{result.domain_error}</p>
                    <button
                      type="button"
                      onClick={() => {
                        setSelectedTpl(null);
                        onOpenDomains();
                      }}
                      class="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-amber-500/20 hover:bg-amber-500/30 text-amber-100 font-medium cursor-pointer"
                    >
                      <Globe size={12} /> {t.openDomainsTab}
                    </button>
                  </div>
                )}

                {!result.url && !result.domain_error && (
                  <div class="rounded-xl border border-zinc-800 bg-zinc-900/70 p-3.5 space-y-2 text-xs text-zinc-300">
                    <p class="text-zinc-400">{t.localAccessHint}</p>
                    <pre class="font-mono text-[11px] text-emerald-300 overflow-x-auto">
                      {`ssh -L ${result.local_port}:127.0.0.1:${result.local_port} root@<IP-VPS>`}
                    </pre>
                    <p class="font-mono text-[11px] text-zinc-400">
                      → http://localhost:{result.local_port}
                    </p>
                  </div>
                )}

                {result.playbook && (
                  <div class="rounded-xl border border-sky-500/25 bg-sky-500/8 p-4 space-y-2.5 text-xs">
                    <div class="font-semibold text-sky-300 flex items-center gap-1.5">
                      <BookOpen size={14} /> {t.quickStartTitle}
                    </div>
                    <p class="text-zinc-200 leading-relaxed">
                      <span class="text-zinc-400">{t.defaultLoginLabel}</span>{" "}
                      {result.playbook.default_login}
                    </p>
                    <ol class="space-y-1 text-zinc-300 list-decimal list-inside leading-relaxed">
                      {result.playbook.quick_steps.map((st, idx) => (
                        <li key={idx}>{st}</li>
                      ))}
                    </ol>
                    <p class="text-[11px] text-zinc-400 pt-1 border-t border-sky-500/20">
                      <span class="text-amber-300 font-medium">{t.proTipLabel}</span>{" "}
                      {result.playbook.tips}
                    </p>
                  </div>
                )}

                <div class="flex justify-end gap-2 pt-2">
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedTpl(null);
                      onOpenContainers();
                    }}
                    class="px-3.5 py-2 rounded-xl border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                  >
                    {t.viewContainersBtn}
                  </button>
                  <button
                    type="button"
                    onClick={closeQuickModal}
                    class="px-4 py-2 rounded-xl bg-zinc-100 hover:bg-white text-xs font-medium text-zinc-950 cursor-pointer"
                  >
                    {t.doneBtn}
                  </button>
                </div>
              </div>
            ) : (
              <form onSubmit={submitQuickDeploy} class="flex-1 flex flex-col min-h-0">
                <div class="flex-1 overflow-y-auto p-5 space-y-4">
                  <p class="text-xs text-zinc-400 leading-relaxed">
                    {lang === "en" ? selectedTpl.description_en : selectedTpl.description}
                  </p>

                  {/* VPS Capacity Check */}
                  {capacity && memAvailableBytes !== null && (
                    <div
                      class={`rounded-xl border p-3.5 space-y-2.5 ${
                        capacity.tight
                          ? "border-amber-500/30 bg-amber-500/8"
                          : "border-zinc-800 bg-zinc-900/70"
                      }`}
                    >
                      <div class="flex items-center justify-between text-xs">
                        <span class="font-medium text-zinc-200 flex items-center gap-1.5">
                          {capacity.tight ? (
                            <AlertTriangle size={13} class="text-amber-400" />
                          ) : (
                            <ShieldCheck size={13} class="text-emerald-400" />
                          )}
                          {t.capacityTitle}
                        </span>
                        <span
                          class={`text-[11px] font-medium ${
                            capacity.tight ? "text-amber-300" : "text-emerald-300"
                          }`}
                        >
                          {capacity.tight ? t.capacityTight : t.capacityOk}
                        </span>
                      </div>

                      <div class="h-2 w-full rounded-full bg-zinc-800 overflow-hidden flex">
                        <div
                          class="h-full bg-sky-500/80"
                          style={{ width: `${capacity.usedPct.toFixed(1)}%` }}
                        />
                        <div
                          class={`h-full ${capacity.tight ? "bg-amber-400" : "bg-emerald-400"}`}
                          style={{ width: `${capacity.appPct.toFixed(1)}%` }}
                        />
                      </div>

                      <div class="flex justify-between text-[11px] text-zinc-400 font-mono">
                        <span>
                          {t.capacityDetail} {selectedTpl.ram_hint}
                        </span>
                        <span>
                          {t.capacityFree}: {formatBytes(memAvailableBytes)}
                        </span>
                      </div>
                    </div>
                  )}

                  {err && (
                    <pre class="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300 whitespace-pre-wrap font-mono">
                      {err}
                    </pre>
                  )}
                  {ramConflict && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => runQuickDeploy(true)}
                      class="w-full rounded-xl border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs font-medium text-amber-300 hover:bg-amber-500/20 disabled:opacity-50"
                    >
                      {t.installAnywayLowRam}
                    </button>
                  )}

                  <div>
                    <label class="block text-xs font-medium text-zinc-300 mb-1.5">
                      {t.appNameLabel}
                    </label>
                    <input
                      type="text"
                      value={stackName}
                      disabled={busy}
                      onInput={(e) => setStackName((e.target as HTMLInputElement).value)}
                      placeholder={selectedTpl.id}
                      class="w-full rounded-xl border border-zinc-800 bg-zinc-900/70 px-3.5 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none disabled:opacity-60"
                    />
                    <p class="text-[11px] text-zinc-500 mt-1">{t.appNameHint}</p>
                  </div>

                  {selectedTpl.web &&
                    (mode === "standalone" ? (
                      <div class="space-y-2">
                        <label class="block text-xs font-medium text-zinc-300">
                          {t.domainOptionalLabel}
                        </label>
                        <input
                          type="text"
                          value={domain}
                          disabled={busy}
                          onInput={(e) => setDomain((e.target as HTMLInputElement).value)}
                          placeholder={t.domainOptionalPlaceholder}
                          class="w-full rounded-xl border border-zinc-800 bg-zinc-900/70 px-3.5 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none disabled:opacity-60"
                        />
                        <p class="text-[11px] text-zinc-500 leading-relaxed">
                          {t.domainAutoSslHint}
                        </p>
                        {domain.trim() && (
                          <label class="flex items-center gap-2 text-xs text-zinc-300 cursor-pointer pt-0.5">
                            <input
                              type="checkbox"
                              checked={forceDns}
                              disabled={busy}
                              onChange={(e) => setForceDns((e.target as HTMLInputElement).checked)}
                              class="rounded border-zinc-700 bg-zinc-950 text-emerald-500"
                            />
                            <span>{t.skipIpCheck}</span>
                          </label>
                        )}
                      </div>
                    ) : (
                      <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3 text-[11px] text-zinc-400 leading-relaxed">
                        {t.sidecarNoDomainHint}
                      </div>
                    ))}

                  {busy && (
                    <div class="rounded-xl border border-emerald-500/30 bg-emerald-500/8 p-3.5 space-y-2">
                      {[t.step1Config, t.step2Pull, t.step3Ssl].map((label, idx) => {
                        const done = idx < stepIdx;
                        const active = idx === stepIdx;
                        return (
                          <div key={label} class="flex items-center gap-2 text-xs">
                            {done ? (
                              <CheckCircle2 size={14} class="text-emerald-400 shrink-0" />
                            ) : active ? (
                              <Loader2 size={14} class="text-emerald-400 animate-spin shrink-0" />
                            ) : (
                              <span class="h-3.5 w-3.5 rounded-full border border-zinc-700 shrink-0" />
                            )}
                            <span
                              class={
                                done
                                  ? "text-emerald-300"
                                  : active
                                    ? "text-zinc-100 font-medium"
                                    : "text-zinc-500"
                              }
                            >
                              {label}
                            </span>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>

                <div class="px-5 py-3.5 border-t border-zinc-800 bg-zinc-950 flex items-center justify-between gap-2">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => {
                      const tpl = selectedTpl;
                      setSelectedTpl(null);
                      setCustomInitialTpl(tpl);
                      setCustomDeployOpen(true);
                    }}
                    class="text-[11px] text-zinc-400 hover:text-emerald-400 cursor-pointer disabled:opacity-40"
                  >
                    {t.advancedEditYaml}
                  </button>

                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={closeQuickModal}
                      disabled={busy}
                      class="px-3 py-2 rounded-xl border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer disabled:opacity-40"
                    >
                      {t.cancel}
                    </button>
                    <button
                      type="submit"
                      disabled={busy}
                      class="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
                    >
                      {busy ? (
                        <Loader2 size={13} class="animate-spin" />
                      ) : (
                        <Rocket size={13} />
                      )}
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
