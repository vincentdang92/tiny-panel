import { useEffect, useState } from "preact/hooks";
import { Bell, Send } from "lucide-preact";
import { api, ApiErr, type AlertRecord, type AlertsConfigView } from "../api";
import { formatTime } from "../format";
import { useT } from "../i18n";
import { useUi } from "./UiKit";

export function Alerts() {
  const { lang, t } = useT();
  const ui = useUi();
  const [cfg, setCfg] = useState<AlertsConfigView | null>(null);
  const [tgEnabled, setTgEnabled] = useState(false);
  const [botToken, setBotToken] = useState("");
  const [chatId, setChatId] = useState("");
  const [webhookUrl, setWebhookUrl] = useState("");
  const [clearWebhook, setClearWebhook] = useState(false);
  const [ramThreshold, setRamThreshold] = useState(90);
  const [diskThreshold, setDiskThreshold] = useState(80);
  const [aiOnCrash, setAiOnCrash] = useState(true);
  const [history, setHistory] = useState<AlertRecord[]>([]);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);

  const load = () => {
    api<AlertsConfigView>("/api/settings/alerts")
      .then((c) => {
        setCfg(c);
        setTgEnabled(c.telegram_enabled);
        setChatId(c.chat_id ?? "");
        setRamThreshold(c.ram_threshold);
        setDiskThreshold(c.disk_threshold);
        setAiOnCrash(c.ai_on_crash);
      })
      .catch(() => {});
    api<AlertRecord[]>("/api/alerts").then(setHistory).catch(() => {});
  };

  useEffect(load, []);

  async function save(e: Event) {
    e.preventDefault();
    setSaving(true);
    try {
      const updated = await api<AlertsConfigView>("/api/settings/alerts", {
        method: "PUT",
        body: JSON.stringify({
          telegram_enabled: tgEnabled,
          bot_token: botToken.trim() || null,
          chat_id: chatId.trim() || null,
          webhook_url: webhookUrl.trim() || null,
          clear_webhook: clearWebhook,
          ram_threshold: Number(ramThreshold),
          disk_threshold: Number(diskThreshold),
          ai_on_crash: aiOnCrash,
        }),
      });
      setCfg(updated);
      setBotToken("");
      setWebhookUrl("");
      setClearWebhook(false);
      ui.toast("ok", lang === "en" ? "Alert settings saved." : "Đã lưu cấu hình cảnh báo.");
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSaving(false);
    }
  }

  async function testSend() {
    setTesting(true);
    try {
      await api("/api/settings/alerts/test", { method: "POST" });
      ui.toast("ok", lang === "en" ? "Test alert sent!" : "Đã gửi tin nhắn thử!");
      api<AlertRecord[]>("/api/alerts").then(setHistory).catch(() => {});
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setTesting(false);
    }
  }

  return (
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
      <div class="space-y-4">
        <div>
          <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
            <Bell size={16} class="text-emerald-400" /> {t.alertsTitle}
          </h2>
          <p class="text-xs text-zinc-400 mt-1">{t.alertsDesc}</p>
        </div>

        <div class="rounded-xl border border-zinc-800 bg-zinc-900/30 p-3.5 text-xs text-zinc-400 space-y-1">
          <div class="font-medium text-zinc-200">{t.tgGuideTitle}</div>
          <div>{t.tgStep1}</div>
          <div>{t.tgStep2}</div>
          <div>{t.tgStep3}</div>
        </div>

        <form onSubmit={save} class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-5 space-y-4">
          <label class="flex items-center gap-2.5 text-sm font-medium text-zinc-200 cursor-pointer">
            <input
              type="checkbox"
              checked={tgEnabled}
              onChange={(e) => setTgEnabled((e.target as HTMLInputElement).checked)}
              class="accent-emerald-500 h-4 w-4"
            />
            {t.tgEnable}
          </label>

          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label class="block text-xs text-zinc-400 mb-1">
                Bot Token{" "}
                {cfg?.has_bot_token && (
                  <span class="text-emerald-400 font-mono">({cfg.bot_token_preview})</span>
                )}
              </label>
              <input
                type="password"
                value={botToken}
                onInput={(e) => setBotToken((e.target as HTMLInputElement).value)}
                placeholder={cfg?.has_bot_token ? t.tgKeepToken : "123456:ABC-DEF…"}
                class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
              />
            </div>
            <div>
              <label class="block text-xs text-zinc-400 mb-1">Chat ID</label>
              <input
                type="text"
                value={chatId}
                onInput={(e) => setChatId((e.target as HTMLInputElement).value)}
                placeholder="123456789"
                class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
              />
            </div>
          </div>

          <div>
            <div class="flex items-center justify-between mb-1">
              <label class="text-xs text-zinc-400">
                {t.webhookLabel}{" "}
                {cfg?.has_webhook && !clearWebhook && (
                  <span class="text-emerald-400 font-mono">({cfg.webhook_preview})</span>
                )}
              </label>
              {cfg?.has_webhook && (
                <button
                  type="button"
                  onClick={() => setClearWebhook((v) => !v)}
                  class="text-[11px] text-rose-400 hover:underline cursor-pointer"
                >
                  {clearWebhook ? t.keepWebhook : t.clearWebhook}
                </button>
              )}
            </div>
            <input
              type="url"
              value={webhookUrl}
              onInput={(e) => setWebhookUrl((e.target as HTMLInputElement).value)}
              placeholder={cfg?.has_webhook ? t.tgKeepToken : "https://discord.com/api/webhooks/…"}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
            />
          </div>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="block text-xs text-zinc-400 mb-1">{t.ramThresh}</label>
              <input
                type="number"
                min={0}
                max={99}
                value={ramThreshold}
                onInput={(e) => setRamThreshold(Number((e.target as HTMLInputElement).value))}
                class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
              />
            </div>
            <div>
              <label class="block text-xs text-zinc-400 mb-1">{t.diskThresh}</label>
              <input
                type="number"
                min={0}
                max={99}
                value={diskThreshold}
                onInput={(e) => setDiskThreshold(Number((e.target as HTMLInputElement).value))}
                class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
              />
            </div>
          </div>

          <label class="flex items-center gap-2.5 text-xs text-zinc-300 cursor-pointer">
            <input
              type="checkbox"
              checked={aiOnCrash}
              onChange={(e) => setAiOnCrash((e.target as HTMLInputElement).checked)}
              class="accent-emerald-500"
            />
            {t.aiOnCrash}
          </label>

          <div class="flex flex-wrap gap-2 pt-1">
            <button
              type="submit"
              disabled={saving}
              class="px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
            >
              {saving ? t.saving : t.saveConfig}
            </button>
            <button
              type="button"
              disabled={testing}
              onClick={testSend}
              class="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-lg border border-zinc-700 hover:bg-zinc-800 disabled:opacity-50 text-xs text-zinc-200 cursor-pointer"
            >
              <Send size={13} class="text-emerald-400" />
              {testing ? t.sending : t.testSend}
            </button>
          </div>
        </form>
      </div>

      <div class="space-y-3">
        <h3 class="text-sm font-semibold text-zinc-200">{t.alertsHistoryTitle}</h3>
        {history.length === 0 ? (
          <div class="rounded-xl border border-zinc-800 bg-zinc-900/30 p-6 text-center text-xs text-zinc-500">
            {t.noAlertsYet}
          </div>
        ) : (
          <div class="space-y-2.5 max-h-[70vh] overflow-auto">
            {history.map((a) => (
              <div key={a.id} class="rounded-xl border border-zinc-800 bg-zinc-900/40 p-3.5 space-y-1.5">
                <div class="flex items-center justify-between text-[11px] text-zinc-400">
                  <span class="font-mono text-zinc-200">
                    {a.kind} · {a.target}
                  </span>
                  <span class="flex items-center gap-2">
                    <span class={a.sent ? "text-emerald-400" : "text-zinc-500"}>
                      {a.sent ? t.alertSent : t.alertNotSent}
                    </span>
                    <span>{formatTime(a.ts, lang)}</span>
                  </span>
                </div>
                <pre class="whitespace-pre-wrap text-xs text-zinc-300 font-sans leading-relaxed">
                  {a.message}
                </pre>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
