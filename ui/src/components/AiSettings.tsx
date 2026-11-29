import { useEffect, useState } from "preact/hooks";
import { CheckCircle2, ShieldAlert, Sparkles } from "lucide-preact";
import { api, ApiErr, type AiConfigView, type AiProvider } from "../api";
import { useT } from "../i18n";
import { useUi } from "./UiKit";

export function AiSettings() {
  const { lang, t } = useT();
  const ui = useUi();
  const [cfg, setCfg] = useState<AiConfigView | null>(null);
  const [provider, setProvider] = useState<AiProvider>("gemini");
  const [apiKey, setApiKey] = useState("");
  const [model, setModel] = useState("gemini-2.5-flash");
  const [baseUrl, setBaseUrl] = useState("");
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);

  const providers: { id: AiProvider; label: string; defaultModel: string; hint: string }[] = [
    {
      id: "gemini",
      label: lang === "en" ? "Google Gemini (recommended — free tier)" : "Google Gemini (gợi ý — có gói miễn phí)",
      defaultModel: "gemini-2.5-flash",
      hint: "aistudio.google.com/apikey",
    },
    {
      id: "openai",
      label: lang === "en" ? "OpenAI (or OpenAI-compatible)" : "OpenAI (hoặc tương thích OpenAI)",
      defaultModel: "gpt-4o-mini",
      hint: lang === "en" ? "Works with OpenRouter, DeepSeek, Groq via Base URL" : "Có thể đổi Base URL sang OpenRouter, DeepSeek, Groq…",
    },
    {
      id: "anthropic",
      label: "Anthropic Claude",
      defaultModel: "claude-3-5-haiku-latest",
      hint: "console.anthropic.com",
    },
    {
      id: "ollama",
      label: lang === "en" ? "Ollama (local, no key required)" : "Ollama (chạy nội bộ, không cần key)",
      defaultModel: "llama3.2",
      hint: "http://127.0.0.1:11434",
    },
  ];

  useEffect(() => {
    api<AiConfigView>("/api/settings/ai")
      .then((c) => {
        setCfg(c);
        setProvider(c.provider);
        setModel(c.model);
        setBaseUrl(c.base_url ?? "");
      })
      .catch(() => {});
  }, []);

  function selectProvider(p: AiProvider) {
    setProvider(p);
    const meta = providers.find((x) => x.id === p);
    if (meta) setModel(meta.defaultModel);
    if (p === "ollama" && !baseUrl) setBaseUrl("http://127.0.0.1:11434");
  }

  async function save(e: Event) {
    e.preventDefault();
    setSaving(true);
    try {
      const updated = await api<AiConfigView>("/api/settings/ai", {
        method: "PUT",
        body: JSON.stringify({
          provider,
          api_key: apiKey.trim() || null,
          model: model.trim() || null,
          base_url: baseUrl.trim() || null,
        }),
      });
      setCfg(updated);
      setApiKey("");
      ui.toast("ok", lang === "en" ? "AI settings saved." : "Đã lưu cấu hình AI.");
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSaving(false);
    }
  }

  async function testConn() {
    setTesting(true);
    try {
      const res = await api<{ ok: boolean; reply: string }>("/api/settings/ai/test", {
        method: "POST",
      });
      ui.toast("ok", res.reply);
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setTesting(false);
    }
  }

  const meta = providers.find((x) => x.id === provider);

  return (
    <div class="max-w-xl space-y-5">
      <div>
        <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
          <Sparkles size={16} class="text-emerald-400" /> {t.aiTitle}
        </h2>
        <p class="text-xs text-zinc-400 mt-1">{t.aiDesc}</p>
      </div>

      <div class="rounded-xl border border-emerald-500/20 bg-emerald-500/5 p-3.5 text-xs text-zinc-300 flex gap-2.5">
        <ShieldAlert size={16} class="text-emerald-400 shrink-0 mt-0.5" />
        <div>{t.aiPrivacyNote}</div>
      </div>

      <form onSubmit={save} class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-5 space-y-4">
        <div>
          <label class="block text-xs font-medium text-zinc-300 mb-1.5">{t.aiProvider}</label>
          <select
            value={provider}
            onChange={(e) => selectProvider((e.target as HTMLSelectElement).value as AiProvider)}
            class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
          >
            {providers.map((p) => (
              <option key={p.id} value={p.id}>{p.label}</option>
            ))}
          </select>
          {meta && <p class="text-[11px] text-zinc-500 mt-1">{meta.hint}</p>}
        </div>

        {provider !== "ollama" && (
          <div>
            <label class="block text-xs font-medium text-zinc-300 mb-1.5">
              API Key{" "}
              {cfg?.has_key && cfg.provider === provider && (
                <span class="text-emerald-400 font-mono font-normal">({cfg.key_preview})</span>
              )}
            </label>
            <input
              type="password"
              value={apiKey}
              onInput={(e) => setApiKey((e.target as HTMLInputElement).value)}
              placeholder={cfg?.has_key ? t.aiKeyKeep : t.aiKeyPaste}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 placeholder:text-zinc-600 focus:border-emerald-500 focus:outline-none font-mono"
            />
          </div>
        )}

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label class="block text-xs font-medium text-zinc-300 mb-1.5">Model</label>
            <input
              type="text"
              value={model}
              onInput={(e) => setModel((e.target as HTMLInputElement).value)}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none font-mono"
            />
          </div>
          <div>
            <label class="block text-xs font-medium text-zinc-300 mb-1.5">{t.aiBaseUrl}</label>
            <input
              type="text"
              value={baseUrl}
              onInput={(e) => setBaseUrl((e.target as HTMLInputElement).value)}
              placeholder={provider === "ollama" ? "http://127.0.0.1:11434" : t.aiBaseDefault}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 placeholder:text-zinc-600 focus:border-emerald-500 focus:outline-none font-mono"
            />
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2 pt-1">
          <button
            type="submit"
            disabled={saving}
            class="px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
          >
            {saving ? t.saving : t.saveConfig}
          </button>
          {cfg?.configured && (
            <button
              type="button"
              disabled={testing}
              onClick={testConn}
              class="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg border border-zinc-700 hover:bg-zinc-800 disabled:opacity-50 text-xs text-zinc-200 cursor-pointer"
            >
              <CheckCircle2 size={14} class="text-emerald-400" />
              {testing ? t.aiTesting : t.aiTestBtn}
            </button>
          )}
        </div>
      </form>
    </div>
  );
}
