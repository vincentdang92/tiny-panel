import { useEffect, useState } from "preact/hooks";
import { AlertTriangle, FileCode2, HardDrive, Layers, Rocket, ShieldAlert, ShieldCheck, Terminal, X } from "lucide-preact";
import { api, ApiErr, type AppTemplate, type SecurityCheckResult, type StackInfo } from "../api";
import { useT } from "../i18n";
import { AppIcon } from "./AppIcon";
import { useUi } from "./UiKit";

interface Props {
  initialStack?: StackInfo | null;
  initialTemplate?: AppTemplate | null;
  onClose: () => void;
  onDeployed: () => void;
}

export function DeployModal({ initialStack, initialTemplate, onClose, onDeployed }: Props) {
  const { lang, t } = useT();
  const ui = useUi();
  const [tab, setTab] = useState<"templates" | "run" | "compose">(
    initialStack || initialTemplate ? "compose" : "templates"
  );
  const [templates, setTemplates] = useState<AppTemplate[]>([]);
  const [name, setName] = useState(initialStack?.name ?? initialTemplate?.id ?? "");
  const [composeYml, setComposeYml] = useState(
    initialStack?.compose_yml ?? initialTemplate?.compose_yml ?? ""
  );
  const [envText, setEnvText] = useState(initialStack?.env_text ?? initialTemplate?.env_text ?? "");
  const [runCmd, setRunCmd] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [sec, setSec] = useState<SecurityCheckResult | null>(null);

  useEffect(() => {
    api<AppTemplate[]>("/api/templates").then(setTemplates).catch(() => {});
  }, []);

  useEffect(() => {
    if (tab !== "compose" || !composeYml.trim()) {
      setSec(null);
      return;
    }
    const timer = setTimeout(() => {
      api<SecurityCheckResult>("/api/stacks/security-check", {
        method: "POST",
        body: JSON.stringify({ compose_yml: composeYml }),
      })
        .then(setSec)
        .catch(() => {});
    }, 300);
    return () => clearTimeout(timer);
  }, [tab, composeYml]);

  function pickTemplate(tpl: AppTemplate) {
    setName(tpl.id);
    setComposeYml(tpl.compose_yml);
    setEnvText(tpl.env_text);
    setErr(null);
    setTab("compose");
  }

  async function convertRun() {
    setErr(null);
    try {
      const res = await api<{ name: string; compose_yml: string }>("/api/stacks/convert-run", {
        method: "POST",
        body: JSON.stringify({ command: runCmd }),
      });
      setName(res.name);
      setComposeYml(res.compose_yml);
      setTab("compose");
    } catch (e) {
      setErr(e instanceof ApiErr ? e.message : "Error");
    }
  }

  async function deploy(e: Event) {
    e.preventDefault();
    setBusy(true);
    setErr(null);
    try {
      await api("/api/stacks", {
        method: "POST",
        body: JSON.stringify({
          name: name.trim(),
          compose_yml: composeYml,
          env_text: envText,
        }),
      });
      ui.toast("ok", `${t.deploySuccess} (${name.trim()})`);
      onDeployed();
      onClose();
    } catch (e) {
      setErr(e instanceof ApiErr ? e.message : "Error");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-xs p-4">
      <div class="w-full max-w-2xl max-h-[90vh] flex flex-col rounded-xl border border-zinc-800 bg-zinc-900 shadow-2xl">
        <div class="flex items-center justify-between px-5 py-3.5 border-b border-zinc-800">
          <div class="flex items-center gap-2 text-sm font-semibold text-zinc-100">
            <Rocket size={16} class="text-emerald-400" /> {t.deployTitle}
          </div>
          <button onClick={onClose} class="text-zinc-400 hover:text-zinc-200 cursor-pointer">
            <X size={16} />
          </button>
        </div>

        <div class="flex gap-2 px-5 pt-3 border-b border-zinc-800">
          {(
            [
              ["templates", t.tabTemplates, Layers],
              ["run", t.tabRun, Terminal],
              ["compose", t.tabCompose, FileCode2],
            ] as const
          ).map(([k, label, Icon]) => (
            <button
              key={k}
              onClick={() => setTab(k)}
              class={`inline-flex items-center gap-1.5 px-3 py-2 text-xs font-medium border-b-2 -mb-px transition cursor-pointer ${
                tab === k
                  ? "border-emerald-500 text-emerald-400"
                  : "border-transparent text-zinc-400 hover:text-zinc-200"
              }`}
            >
              <Icon size={13} /> {label}
            </button>
          ))}
        </div>

        <div class="p-5 overflow-auto flex-1 space-y-4">
          {err && (
            <pre class="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300 whitespace-pre-wrap font-mono">
              {err}
            </pre>
          )}

          {tab === "templates" && (
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
              {templates.map((tpl) => (
                <button
                  key={tpl.id}
                  onClick={() => pickTemplate(tpl)}
                  class="rounded-xl border border-zinc-800 bg-zinc-950/60 hover:border-emerald-500/50 hover:bg-zinc-900 p-4 text-left transition cursor-pointer space-y-1.5"
                >
                  <div class="flex items-center justify-between gap-2">
                    <span class="flex items-center gap-2 text-sm font-semibold text-zinc-100 min-w-0">
                      <AppIcon id={tpl.id} category={tpl.category} size="sm" />
                      <span class="truncate">{tpl.name}</span>
                    </span>
                    <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-300 shrink-0">
                      ~{tpl.ram_hint}
                    </span>
                  </div>
                  <p class="text-xs text-zinc-400 leading-relaxed">
                    {lang === "en" ? tpl.description_en : tpl.description}
                  </p>
                </button>
              ))}
            </div>
          )}

          {tab === "run" && (
            <div class="space-y-3">
              <p class="text-xs text-zinc-400">{t.runHint}</p>
              <textarea
                rows={7}
                value={runCmd}
                onInput={(e) => setRunCmd((e.target as HTMLTextAreaElement).value)}
                placeholder="docker run -d --name my-web -p 127.0.0.1:8080:80 nginx:alpine"
                class="w-full rounded-lg border border-zinc-800 bg-zinc-950 p-3 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
              />
              <button
                type="button"
                disabled={!runCmd.trim()}
                onClick={convertRun}
                class="px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 text-xs font-medium text-white cursor-pointer"
              >
                {t.convertBtn}
              </button>
            </div>
          )}

          {tab === "compose" && (
            <form onSubmit={deploy} class="space-y-3">
              <div>
                <label class="block text-xs text-zinc-400 mb-1">{t.stackNameLabel}</label>
                <input
                  type="text"
                  required
                  value={name}
                  onInput={(e) => setName((e.target as HTMLInputElement).value)}
                  placeholder="web-test, n8n, blog"
                  class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-sm font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="block text-xs text-zinc-400 mb-1">compose.yml</label>
                <textarea
                  rows={10}
                  required
                  value={composeYml}
                  onInput={(e) => setComposeYml((e.target as HTMLTextAreaElement).value)}
                  class="w-full rounded-lg border border-zinc-800 bg-zinc-950 p-3 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="block text-xs text-zinc-400 mb-1">{t.envOptional}</label>
                <textarea
                  rows={3}
                  value={envText}
                  onInput={(e) => setEnvText((e.target as HTMLTextAreaElement).value)}
                  placeholder="KEY=VALUE"
                  class="w-full rounded-lg border border-zinc-800 bg-zinc-950 p-3 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>

              {sec && sec.blockers.length > 0 && (
                <div class="rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 space-y-1.5 text-xs text-rose-200">
                  <div class="font-semibold flex items-center gap-1.5 text-rose-300">
                    <ShieldAlert size={14} /> {t.secBlockerTitle}
                  </div>
                  <ul class="list-disc list-inside space-y-0.5 text-[11px]">
                    {sec.blockers.map((b) => (
                      <li key={b}>{b}</li>
                    ))}
                  </ul>
                </div>
              )}

              {sec && sec.blockers.length === 0 && sec.warnings.length > 0 && (
                <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 space-y-2 text-xs text-amber-200">
                  <div class="flex items-center justify-between gap-2">
                    <span class="font-semibold flex items-center gap-1.5 text-amber-300">
                      <AlertTriangle size={14} /> {t.secWarningTitle}
                    </span>
                    <button
                      type="button"
                      onClick={() => setComposeYml(sec.hardened_yml)}
                      class="px-2.5 py-1 rounded-lg bg-amber-500/20 hover:bg-amber-500/30 text-amber-100 text-[11px] font-medium cursor-pointer"
                    >
                      🛡 {t.autoHardenBtn}
                    </button>
                  </div>
                  <ul class="list-disc list-inside space-y-0.5 text-[11px]">
                    {sec.warnings.map((w) => (
                      <li key={w}>{w}</li>
                    ))}
                  </ul>
                </div>
              )}

              {sec && sec.blockers.length === 0 && sec.warnings.length === 0 && (
                <div class="rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-[11px] text-emerald-300 flex items-center gap-1.5">
                  <ShieldCheck size={14} /> {t.secCleanBadge}
                </div>
              )}

              {sec && sec.blockers.length === 0 && sec.stateless && (
                <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 space-y-1.5 text-xs text-amber-200">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="font-semibold flex items-center gap-1.5 text-amber-300">
                      <HardDrive size={14} /> {t.statelessComposeTitle}
                    </span>
                    <button
                      type="button"
                      onClick={() => setComposeYml(sec.with_volume_yml)}
                      class="px-2.5 py-1 rounded-lg bg-amber-500/20 hover:bg-amber-500/30 text-amber-100 text-[11px] font-medium cursor-pointer"
                    >
                      💾 {t.attachVolumeBtn}
                    </button>
                  </div>
                  <p class="text-[11px] text-amber-200/90 leading-relaxed">
                    {t.statelessComposeDesc}
                  </p>
                </div>
              )}

              <div class="flex justify-end gap-2 pt-2">
                <button
                  type="button"
                  onClick={onClose}
                  class="px-3 py-2 rounded-lg border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                >
                  {t.cancel}
                </button>
                <button
                  type="submit"
                  disabled={busy || Boolean(sec && sec.blockers.length > 0)}
                  class="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
                >
                  <Rocket size={14} />
                  {busy ? t.deploying : t.deployNow}
                </button>
              </div>
            </form>
          )}
        </div>
      </div>
    </div>
  );
}
