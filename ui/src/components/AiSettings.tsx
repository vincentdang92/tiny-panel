import { useEffect, useState } from "preact/hooks";
import {
  CheckCircle2,
  Copy,
  ExternalLink,
  Globe,
  KeyRound,
  Plus,
  ShieldAlert,
  Sparkles,
  Terminal,
  Trash2,
} from "lucide-preact";
import {
  api,
  ApiErr,
  type AiConfigView,
  type AiProvider,
  type ApiTokenRecord,
  type CreatedTokenResponse,
  type PanelDomainResponse,
  type TokenScope,
} from "../api";
import { formatTime } from "../format";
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

  // MCP Hub & API Tokens
  const [mcpTab, setMcpTab] = useState<"magic" | "ssh" | "http">("magic");
  const [panelInfo, setPanelInfo] = useState<PanelDomainResponse | null>(null);
  const [magicBusy, setMagicBusy] = useState(false);
  const [tokens, setTokens] = useState<ApiTokenRecord[]>([]);
  const [tokName, setTokName] = useState("");
  const [tokScope, setTokScope] = useState<TokenScope>("deploy");
  const [tokTtl, setTokTtl] = useState<number>(90);
  const [creatingTok, setCreatingTok] = useState(false);
  const [newToken, setNewToken] = useState<string | null>(null);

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
      hint: lang === "en" ? "Works with OpenRouter, Groq via Base URL" : "Có thể đổi Base URL sang OpenRouter, Groq…",
    },
    {
      id: "deepseek",
      label: lang === "en" ? "DeepSeek (low cost)" : "DeepSeek (giá rẻ)",
      defaultModel: "deepseek-flash",
      hint: "platform.deepseek.com/api_keys",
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

  async function loadTokens() {
    api<ApiTokenRecord[]>("/api/tokens").then(setTokens).catch(() => {});
  }

  async function loadPanelInfo() {
    api<PanelDomainResponse>("/api/settings/panel-domain").then(setPanelInfo).catch(() => {});
  }

  useEffect(() => {
    api<AiConfigView>("/api/settings/ai")
      .then((c) => {
        setCfg(c);
        setProvider(c.provider);
        setModel(c.model);
        setBaseUrl(c.base_url ?? "");
      })
      .catch(() => {});
    loadTokens();
    loadPanelInfo();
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

  async function createToken(e: Event) {
    e.preventDefault();
    if (!tokName.trim()) return;
    setCreatingTok(true);
    try {
      const res = await api<CreatedTokenResponse>("/api/tokens", {
        method: "POST",
        body: JSON.stringify({
          name: tokName.trim(),
          scope: tokScope,
          ttl_days: tokTtl > 0 ? tokTtl : null,
        }),
      });
      setNewToken(res.token);
      setTokName("");
      setMcpTab(panelInfo?.panel_domain ? "magic" : "http");
      await loadTokens();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setCreatingTok(false);
    }
  }

  async function quickMagicSetup() {
    setMagicBusy(true);
    try {
      let activeDomain = panelInfo?.panel_domain ?? null;
      if (!activeDomain) {
        const res = await api<{ ok: boolean; panel_domain: string; mode: string }>(
          "/api/settings/panel-domain",
          {
            method: "POST",
            body: JSON.stringify({ auto: true }),
          }
        );
        activeDomain = res.panel_domain;
        await loadPanelInfo();
      }
      const ttlDays = tokTtl > 0 ? tokTtl : 90;
      const tokRes = await api<CreatedTokenResponse>("/api/tokens", {
        method: "POST",
        body: JSON.stringify({
          name: tokName.trim() || "magic-mcp",
          scope: tokScope,
          ttl_days: ttlDays,
        }),
      });
      setNewToken(tokRes.token);
      setMcpTab("magic");
      await loadTokens();
      const snippet = JSON.stringify(
        {
          mcpServers: {
            "tinypanel-vps": {
              url: `https://${activeDomain}/api/mcp/${tokRes.token}`,
            },
          },
        },
        null,
        2
      );
      navigator.clipboard?.writeText(snippet).catch(() => {});
      ui.toast("ok", t.mcpMagicReady);
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setMagicBusy(false);
    }
  }

  async function revokeToken(rec: ApiTokenRecord) {
    const ok = await ui.confirm({
      title: t.mcpConfirmRevokeTitle,
      description: `${t.mcpConfirmRevokeDesc}\n(${rec.name} · ${rec.token_prefix})`,
      confirmLabel: t.delete,
      danger: true,
    });
    if (!ok) return;
    try {
      await api(`/api/tokens/${rec.id}`, { method: "DELETE" });
      ui.toast("ok", t.mcpTokenRevokedOk);
      await loadTokens();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    }
  }

  function copyText(text: string) {
    navigator.clipboard?.writeText(text).then(
      () => ui.toast("info", "Copied"),
      () => {}
    );
  }

  const meta = providers.find((x) => x.id === provider);
  const originUrl = typeof window !== "undefined" ? window.location.origin : "http://127.0.0.1:7878";
  const magicBaseUrl = panelInfo?.panel_domain
    ? `https://${panelInfo.panel_domain}`
    : originUrl;

  const magicSnippet = JSON.stringify(
    {
      mcpServers: {
        "tinypanel-vps": {
          url: `${magicBaseUrl}/api/mcp/${newToken ?? "<YOUR_TP_TOKEN>"}`,
        },
      },
    },
    null,
    2
  );

  const sshSnippet = JSON.stringify(
    {
      mcpServers: {
        "tinypanel-vps": {
          command: "ssh",
          args: ["root@<IP-VPS>", "tiny", "mcp"],
        },
      },
    },
    null,
    2
  );

  const httpSnippet = JSON.stringify(
    {
      mcpServers: {
        "tinypanel-vps": {
          url: `${magicBaseUrl}/api/mcp`,
          headers: {
            Authorization: `Bearer ${newToken ?? "<YOUR_TP_TOKEN>"}`,
          },
        },
      },
    },
    null,
    2
  );

  return (
    <div class="max-w-3xl space-y-6">
      <div class="space-y-4">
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

        <form onSubmit={save} class="tp-card p-5 space-y-4">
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

      {/* MCP Server & Scoped API Tokens */}
      <div class="space-y-4 pt-2 border-t border-zinc-800/80">
        <div>
          <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
            <Terminal size={16} class="text-sky-400" /> {t.mcpTitle}
          </h2>
          <p class="text-xs text-zinc-400 mt-1">{t.mcpDesc}</p>
        </div>

        <div class="tp-card p-5 space-y-4">
          <div class="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={() => setMcpTab("magic")}
              class={`px-3 py-1.5 rounded-xl text-xs font-medium border cursor-pointer transition ${
                mcpTab === "magic"
                  ? "bg-emerald-500/15 border-emerald-500/35 text-emerald-300"
                  : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {t.mcpModeMagic}
            </button>
            <button
              type="button"
              onClick={() => setMcpTab("ssh")}
              class={`px-3 py-1.5 rounded-xl text-xs font-medium border cursor-pointer transition ${
                mcpTab === "ssh"
                  ? "bg-sky-500/15 border-sky-500/35 text-sky-300"
                  : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {t.mcpModeSsh}
            </button>
            <button
              type="button"
              onClick={() => setMcpTab("http")}
              class={`px-3 py-1.5 rounded-xl text-xs font-medium border cursor-pointer transition ${
                mcpTab === "http"
                  ? "bg-sky-500/15 border-sky-500/35 text-sky-300"
                  : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {t.mcpModeHttp}
            </button>
          </div>

          <p class="text-xs text-zinc-400">
            {mcpTab === "magic"
              ? t.mcpMagicHint
              : mcpTab === "ssh"
                ? t.mcpSshHint
                : t.mcpHttpHint}
          </p>

          {mcpTab === "magic" && (
            <div class="space-y-3">
              {panelInfo?.panel_domain && (
                <div class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs">
                  <span class="inline-flex items-center gap-1.5 text-emerald-200">
                    <Globe size={13} class="text-emerald-400 shrink-0" />
                    <span>{t.mcpPanelHttpsActive}</span>
                    <a
                      href={panelInfo.entrance_url ?? `https://${panelInfo.panel_domain}`}
                      target="_blank"
                      rel="noreferrer"
                      class="font-mono underline hover:text-white inline-flex items-center gap-1"
                    >
                      {panelInfo.entrance_url ?? `https://${panelInfo.panel_domain}`}
                      <ExternalLink size={11} />
                    </a>
                  </span>
                </div>
              )}

              {panelInfo && !panelInfo.caddy_running && !panelInfo.panel_domain && (
                <div class="rounded-xl border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-200">
                  {t.mcpMagicNeedsStandalone}
                </div>
              )}

              <div class="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={magicBusy || (!!panelInfo && !panelInfo.caddy_running && !panelInfo.panel_domain)}
                  onClick={quickMagicSetup}
                  class="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
                >
                  <Sparkles size={14} />
                  {magicBusy
                    ? t.mcpEnablingMagic
                    : panelInfo?.panel_domain
                      ? t.mcpCreateMagicBtn
                      : t.mcpEnableAutoHttpsBtn}
                </button>
              </div>
            </div>
          )}

          <div class="relative rounded-xl border border-zinc-800 bg-zinc-950 p-3.5">
            <button
              type="button"
              onClick={() =>
                copyText(
                  mcpTab === "magic"
                    ? magicSnippet
                    : mcpTab === "ssh"
                      ? sshSnippet
                      : httpSnippet
                )
              }
              class="absolute right-2.5 top-2.5 inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-zinc-800 hover:bg-zinc-700 text-[11px] text-zinc-200 cursor-pointer"
            >
              <Copy size={12} /> {t.mcpCopyConfig}
            </button>
            <pre class="text-[11px] font-mono text-emerald-300 overflow-x-auto pr-28">
              {mcpTab === "magic"
                ? magicSnippet
                : mcpTab === "ssh"
                  ? sshSnippet
                  : httpSnippet}
            </pre>
          </div>

          {/* Scoped API Token Manager */}
          <div class="pt-3 border-t border-zinc-800/80 space-y-3">
            <div class="text-xs font-semibold text-zinc-200 flex items-center gap-1.5">
              <KeyRound size={14} class="text-amber-400" /> {t.mcpTokenTitle}
            </div>

            {newToken && (
              <div class="rounded-xl border border-emerald-500/40 bg-emerald-500/10 p-3.5 space-y-2 text-xs">
                <div class="text-emerald-300 font-medium">{t.mcpTokenRevealNotice}</div>
                <div class="flex items-center justify-between gap-2 rounded-lg bg-zinc-950 border border-zinc-800 px-3 py-2 font-mono text-emerald-200 break-all">
                  <span>{newToken}</span>
                  <button
                    type="button"
                    onClick={() => copyText(newToken)}
                    class="inline-flex items-center gap-1 px-2 py-1 rounded bg-zinc-800 hover:bg-zinc-700 text-[11px] text-zinc-200 shrink-0 cursor-pointer"
                  >
                    <Copy size={12} /> Copy
                  </button>
                </div>
              </div>
            )}

            <form onSubmit={createToken} class="grid grid-cols-1 sm:grid-cols-12 gap-2.5">
              <input
                type="text"
                required
                value={tokName}
                onInput={(e) => setTokName((e.target as HTMLInputElement).value)}
                placeholder={t.mcpTokenName}
                class="sm:col-span-5 rounded-xl border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500 focus:outline-none"
              />
              <select
                value={tokScope}
                onChange={(e) => setTokScope((e.target as HTMLSelectElement).value as TokenScope)}
                class="sm:col-span-3 rounded-xl border border-zinc-800 bg-zinc-950 px-2.5 py-2 text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
              >
                <option value="read">{t.mcpScopeRead}</option>
                <option value="deploy">{t.mcpScopeDeploy}</option>
                <option value="admin">{t.mcpScopeAdmin}</option>
              </select>
              <select
                value={String(tokTtl)}
                onChange={(e) => setTokTtl(Number((e.target as HTMLSelectElement).value))}
                class="sm:col-span-2 rounded-xl border border-zinc-800 bg-zinc-950 px-2.5 py-2 text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
              >
                <option value="0">{t.mcpTtlUnlimited}</option>
                <option value="30">{t.mcpTtl30}</option>
                <option value="90">{t.mcpTtl90}</option>
              </select>
              <button
                type="submit"
                disabled={creatingTok || !tokName.trim()}
                class="sm:col-span-2 inline-flex items-center justify-center gap-1 px-3 py-2 rounded-xl bg-sky-600 hover:bg-sky-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
              >
                <Plus size={13} />
                {creatingTok ? t.mcpCreatingToken : t.mcpCreateToken}
              </button>
            </form>

            {tokens.length === 0 ? (
              <div class="text-xs text-zinc-500 rounded-xl border border-zinc-800/80 bg-zinc-950/60 p-3">
                {t.mcpNoTokens}
              </div>
            ) : (
              <div class="divide-y divide-zinc-800/70 rounded-xl border border-zinc-800 bg-zinc-950/60">
                {tokens.map((rec) => (
                  <div
                    key={rec.id}
                    class="px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs"
                  >
                    <div class="min-w-0 space-y-0.5">
                      <div class="flex items-center gap-2">
                        <span class="font-medium text-zinc-100">{rec.name}</span>
                        <span class="font-mono text-[11px] text-zinc-400">{rec.token_prefix}</span>
                        <span
                          class={`text-[10px] font-mono px-1.5 py-0.5 rounded uppercase border ${
                            rec.scope === "admin"
                              ? "border-rose-500/30 bg-rose-500/10 text-rose-300"
                              : rec.scope === "deploy"
                                ? "border-sky-500/30 bg-sky-500/10 text-sky-300"
                                : "border-zinc-700 bg-zinc-800 text-zinc-300"
                          }`}
                        >
                          {rec.scope}
                        </span>
                      </div>
                      <div class="text-[10px] text-zinc-500">
                        {formatTime(rec.created_at, lang)}
                        {rec.last_used_at
                          ? ` · ${t.mcpLastUsed} ${formatTime(rec.last_used_at, lang)}`
                          : ""}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => revokeToken(rec)}
                      title={t.delete}
                      class="p-1.5 rounded-lg text-rose-400 hover:bg-rose-500/15 cursor-pointer"
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
