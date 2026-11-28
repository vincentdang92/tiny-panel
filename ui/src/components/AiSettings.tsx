import { useEffect, useState } from "preact/hooks";
import { CheckCircle2, ShieldAlert, Sparkles } from "lucide-preact";
import { api, ApiErr, type AiConfigView, type AiProvider } from "../api";

const PROVIDERS: { id: AiProvider; label: string; defaultModel: string; hint: string }[] = [
  {
    id: "gemini",
    label: "Google Gemini (gợi ý — có gói miễn phí)",
    defaultModel: "gemini-2.5-flash",
    hint: "Lấy key miễn phí tại aistudio.google.com/apikey",
  },
  {
    id: "openai",
    label: "OpenAI (hoặc tương thích OpenAI)",
    defaultModel: "gpt-4o-mini",
    hint: "Có thể đổi Base URL sang OpenRouter, DeepSeek, Groq…",
  },
  {
    id: "anthropic",
    label: "Anthropic Claude",
    defaultModel: "claude-3-5-haiku-latest",
    hint: "API key từ console.anthropic.com",
  },
  {
    id: "ollama",
    label: "Ollama (chạy nội bộ, không cần key)",
    defaultModel: "llama3.2",
    hint: "Mặc định kết nối http://127.0.0.1:11434",
  },
];

export function AiSettings() {
  const [cfg, setCfg] = useState<AiConfigView | null>(null);
  const [provider, setProvider] = useState<AiProvider>("gemini");
  const [apiKey, setApiKey] = useState("");
  const [model, setModel] = useState("gemini-2.5-flash");
  const [baseUrl, setBaseUrl] = useState("");
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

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
    const meta = PROVIDERS.find((x) => x.id === p);
    if (meta) setModel(meta.defaultModel);
    if (p === "ollama" && !baseUrl) setBaseUrl("http://127.0.0.1:11434");
  }

  async function save(e: Event) {
    e.preventDefault();
    setSaving(true);
    setMsg(null);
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
      setMsg({ kind: "ok", text: "Đã lưu cấu hình AI." });
    } catch (err) {
      setMsg({ kind: "err", text: err instanceof ApiErr ? err.message : "Lưu thất bại" });
    } finally {
      setSaving(false);
    }
  }

  async function testConn() {
    setTesting(true);
    setMsg(null);
    try {
      const res = await api<{ ok: boolean; reply: string }>("/api/settings/ai/test", {
        method: "POST",
      });
      setMsg({ kind: "ok", text: `Kết nối thành công: "${res.reply}"` });
    } catch (err) {
      setMsg({ kind: "err", text: err instanceof ApiErr ? err.message : "Kiểm tra thất bại" });
    } finally {
      setTesting(false);
    }
  }

  const meta = PROVIDERS.find((x) => x.id === provider);

  return (
    <div class="max-w-xl space-y-5">
      <div>
        <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
          <Sparkles size={16} class="text-emerald-400" /> Cài đặt Bác sĩ AI (BYOK)
        </h2>
        <p class="text-xs text-zinc-400 mt-1">
          TinyPanel dùng trực tiếp API key của bạn (không qua máy chủ trung gian).
        </p>
      </div>

      <div class="rounded-xl border border-emerald-500/20 bg-emerald-500/5 p-3.5 text-xs text-zinc-300 flex gap-2.5">
        <ShieldAlert size={16} class="text-emerald-400 shrink-0 mt-0.5" />
        <div>
          Mọi mật khẩu, token, JWT, chuỗi kết nối đều được tự động che thành{" "}
          <code class="text-amber-300">[REDACTED]</code> ngay trên VPS trước khi gửi đi. AI chỉ trả về
          gợi ý bằng chữ, không tự ý chạy lệnh.
        </div>
      </div>

      <form onSubmit={save} class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-5 space-y-4">
        <div>
          <label class="block text-xs font-medium text-zinc-300 mb-1.5">Nhà cung cấp AI</label>
          <select
            value={provider}
            onChange={(e) => selectProvider((e.target as HTMLSelectElement).value as AiProvider)}
            class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
          >
            {PROVIDERS.map((p) => (
              <option key={p.id} value={p.id}>
                {p.label}
              </option>
            ))}
          </select>
          {meta && <p class="text-[11px] text-zinc-500 mt-1">{meta.hint}</p>}
        </div>

        {provider !== "ollama" && (
          <div>
            <label class="block text-xs font-medium text-zinc-300 mb-1.5">
              API Key{" "}
              {cfg?.has_key && cfg.provider === provider && (
                <span class="text-emerald-400 font-mono font-normal">
                  (đã lưu: {cfg.key_preview})
                </span>
              )}
            </label>
            <input
              type="password"
              value={apiKey}
              onInput={(e) => setApiKey((e.target as HTMLInputElement).value)}
              placeholder={cfg?.has_key ? "Để trống để giữ nguyên key cũ" : "Dán API Key vào đây…"}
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
            <label class="block text-xs font-medium text-zinc-300 mb-1.5">Base URL (tuỳ chọn)</label>
            <input
              type="text"
              value={baseUrl}
              onInput={(e) => setBaseUrl((e.target as HTMLInputElement).value)}
              placeholder={provider === "ollama" ? "http://127.0.0.1:11434" : "Mặc định của hãng"}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 placeholder:text-zinc-600 focus:border-emerald-500 focus:outline-none font-mono"
            />
          </div>
        </div>

        {msg && (
          <div
            class={`rounded-lg border px-3 py-2 text-xs ${
              msg.kind === "ok"
                ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                : "border-rose-500/30 bg-rose-500/10 text-rose-300"
            }`}
          >
            {msg.text}
          </div>
        )}

        <div class="flex flex-wrap items-center gap-2 pt-1">
          <button
            type="submit"
            disabled={saving}
            class="px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
          >
            {saving ? "Đang lưu…" : "Lưu cấu hình"}
          </button>
          {cfg?.configured && (
            <button
              type="button"
              disabled={testing}
              onClick={testConn}
              class="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg border border-zinc-700 hover:bg-zinc-800 disabled:opacity-50 text-xs text-zinc-200 cursor-pointer"
            >
              <CheckCircle2 size={14} class="text-emerald-400" />
              {testing ? "Đang thử…" : "Kiểm tra kết nối"}
            </button>
          )}
        </div>
      </form>
    </div>
  );
}
