import { useEffect, useRef, useState } from "preact/hooks";
import {
  AlertCircle,
  BookmarkPlus,
  CheckCircle2,
  ExternalLink,
  MessageSquare,
  Play,
  Send,
  ShieldCheck,
  Sparkles,
  Trash2,
  X,
} from "lucide-preact";
import {
  api,
  ApiErr,
  type ActionResult,
  type ChatMsg,
  type ChatReply,
  type ContainerView,
  type PlanItem,
} from "../api";
import { useT } from "../i18n";
import { useUi } from "./UiKit";

interface Props {
  open: boolean;
  onClose: () => void;
  containers: ContainerView[];
  onRefresh: () => void;
  onOpenAiSettings: () => void;
}

interface Entry {
  id: number;
  role: "user" | "assistant";
  content: string;
  actions?: PlanItem[];
  fallback?: boolean;
  running?: boolean;
  executed?: boolean;
  dismissed?: boolean;
  results?: ActionResult[];
}

function extractUrl(text: string): string | null {
  const m = text.match(/https:\/\/[^\s)]+/);
  return m ? m[0] : null;
}

export function Assistant({ open, onClose, containers, onRefresh, onOpenAiSettings }: Props) {
  const { lang, t } = useT();
  const ui = useUi();

  const [entries, setEntries] = useState<Entry[]>([]);
  const [input, setInput] = useState("");
  const [sending, setSending] = useState(false);
  const [savedEntryIds, setSavedEntryIds] = useState<Record<number, boolean>>({});
  const nextId = useRef(1);
  const bottomRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [entries, sending, open]);

  if (!open) return null;

  const unhealthy = containers.find((c) => c.state !== "running");

  const chips = [
    t.chipWordpress,
    t.chipN8n,
    t.chipUptime,
    t.chipClean,
    ...(unhealthy ? [`${t.chipDiagnosePrefix} ${unhealthy.name}`] : []),
  ];

  async function sendText(raw: string) {
    const msg = raw.trim();
    if (!msg || sending) return;

    const history: ChatMsg[] = entries.map((e) => ({
      role: e.role,
      content: e.content,
    }));

    const userEntry: Entry = {
      id: nextId.current++,
      role: "user",
      content: msg,
    };
    setEntries((prev) => [...prev, userEntry]);
    setInput("");
    setSending(true);

    try {
      const reply = await api<ChatReply>("/api/chat", {
        method: "POST",
        body: JSON.stringify({
          message: msg,
          history,
          lang,
        }),
      });
      setEntries((prev) => [
        ...prev,
        {
          id: nextId.current++,
          role: "assistant",
          content: reply.reply,
          actions: reply.actions,
          fallback: reply.fallback,
        },
      ]);
    } catch (e) {
      const errMsg = e instanceof ApiErr ? e.message : "Error";
      setEntries((prev) => [
        ...prev,
        {
          id: nextId.current++,
          role: "assistant",
          content: errMsg,
        },
      ]);
    } finally {
      setSending(false);
    }
  }

  async function executePlan(entryId: number, items: PlanItem[]) {
    setEntries((prev) =>
      prev.map((e) => (e.id === entryId ? { ...e, running: true } : e))
    );
    try {
      const res = await api<{ results: ActionResult[] }>("/api/chat/execute", {
        method: "POST",
        body: JSON.stringify({
          actions: items.map((i) => i.action),
          lang,
        }),
      });
      const allOk = res.results.every((r) => r.ok);
      ui.toast(allOk ? "ok" : "info", t.planExecutedBadge);
      setEntries((prev) =>
        prev.map((e) =>
          e.id === entryId
            ? { ...e, running: false, executed: true, results: res.results }
            : e
        )
      );
      onRefresh();
    } catch (e) {
      ui.toast("err", e instanceof ApiErr ? e.message : "Error");
      setEntries((prev) =>
        prev.map((e) => (e.id === entryId ? { ...e, running: false } : e))
      );
    }
  }

  function dismissPlan(entryId: number) {
    setEntries((prev) =>
      prev.map((e) => (e.id === entryId ? { ...e, dismissed: true } : e))
    );
  }

  async function rememberEntry(idx: number, entry: Entry) {
    if (savedEntryIds[entry.id]) return;
    const prevUser = [...entries.slice(0, idx)].reverse().find((x) => x.role === "user");
    const question = prevUser?.content?.trim() || entry.content.slice(0, 80);
    try {
      await api("/api/kb/learned", {
        method: "POST",
        body: JSON.stringify({
          title: question.slice(0, 120),
          symptom: question,
          solution: entry.content,
          app_hint: "",
          source: "chat_feedback",
          fingerprint: "",
        }),
      });
      setSavedEntryIds((prev) => ({ ...prev, [entry.id]: true }));
      ui.toast("ok", t.kbSavedOk);
    } catch (e) {
      ui.toast("err", e instanceof ApiErr ? e.message : "Error");
    }
  }

  return (
    <div
      class="fixed inset-0 z-40 flex justify-end bg-black/60 backdrop-blur-xs"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div class="w-full max-w-md h-full bg-zinc-950 border-l border-zinc-800 flex flex-col shadow-2xl">
        <div class="px-4 py-3.5 border-b border-zinc-800 flex items-center justify-between gap-2">
          <div class="flex items-center gap-2.5 min-w-0">
            <div class="h-8 w-8 rounded-lg bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400 shrink-0">
              <MessageSquare size={15} />
            </div>
            <div class="min-w-0">
              <h2 class="text-sm font-semibold text-zinc-100 truncate">{t.assistantTitle}</h2>
              <p class="text-[11px] text-zinc-400 truncate">{t.assistantSub}</p>
            </div>
          </div>

          <div class="flex items-center gap-1 shrink-0">
            {entries.length > 0 && (
              <button
                type="button"
                onClick={() => setEntries([])}
                title={t.assistantClear}
                class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 cursor-pointer"
              >
                <Trash2 size={14} />
              </button>
            )}
            <button
              type="button"
              onClick={onClose}
              class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 cursor-pointer"
            >
              <X size={16} />
            </button>
          </div>
        </div>

        <div class="px-4 py-2 border-b border-zinc-900 bg-zinc-900/40 flex flex-wrap gap-1.5">
          {chips.map((c) => (
            <button
              key={c}
              type="button"
              onClick={() => sendText(c)}
              disabled={sending}
              class="px-2.5 py-1 rounded-full border border-zinc-800 bg-zinc-900 hover:border-emerald-500/40 hover:text-emerald-300 text-[11px] text-zinc-300 transition cursor-pointer disabled:opacity-50"
            >
              {c}
            </button>
          ))}
        </div>

        <div class="flex-1 overflow-y-auto p-4 space-y-4">
          {entries.length === 0 && (
            <div class="rounded-xl border border-zinc-800/80 bg-zinc-900/40 p-4 text-xs text-zinc-400 space-y-2 leading-relaxed">
              <div class="flex items-center gap-1.5 text-emerald-400 font-medium">
                <ShieldCheck size={14} /> Approve-to-Run
              </div>
              <p>{t.assistantSub}</p>
            </div>
          )}

          {entries.map((e, idx) => (
            <div
              key={e.id}
              class={`flex flex-col ${e.role === "user" ? "items-end" : "items-start"} space-y-2`}
            >
              <div
                class={`max-w-[90%] rounded-xl px-3.5 py-2.5 text-xs leading-relaxed whitespace-pre-wrap ${
                  e.role === "user"
                    ? "bg-emerald-600 text-white"
                    : "border border-zinc-800 bg-zinc-900 text-zinc-200"
                }`}
              >
                {e.content}
              </div>

              {e.role === "assistant" && (
                <div class="flex flex-wrap items-center gap-2 text-[11px] text-zinc-500 px-1">
                  <button
                    type="button"
                    disabled={savedEntryIds[e.id]}
                    onClick={() => rememberEntry(idx, e)}
                    class={`inline-flex items-center gap-1 cursor-pointer ${
                      savedEntryIds[e.id]
                        ? "text-emerald-400"
                        : "text-zinc-400 hover:text-emerald-300"
                    }`}
                  >
                    <BookmarkPlus size={11} />
                    {savedEntryIds[e.id] ? t.savedFixDone : t.rememberAnswerBtn}
                  </button>
                  {e.fallback && (
                    <>
                      <span>· {t.assistantFallbackBadge}</span>
                      <button
                        type="button"
                        onClick={() => {
                          onClose();
                          onOpenAiSettings();
                        }}
                        class="inline-flex items-center gap-1 text-emerald-400 hover:underline cursor-pointer"
                      >
                        <Sparkles size={11} /> {t.configureAiLink}
                      </button>
                    </>
                  )}
                </div>
              )}

              {e.actions && e.actions.length > 0 && !e.dismissed && (
                <div class="w-full rounded-xl border border-emerald-500/30 bg-zinc-900/80 p-3.5 space-y-3">
                  <div class="flex items-center justify-between gap-2">
                    <span class="text-xs font-semibold text-emerald-300 flex items-center gap-1.5">
                      <ShieldCheck size={14} /> {t.planCardTitle}
                    </span>
                    {e.executed && (
                      <span class="text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                        {t.planExecutedBadge}
                      </span>
                    )}
                  </div>

                  <ul class="space-y-1.5">
                    {e.actions.map((item, idx) => (
                      <li
                        key={idx}
                        class="text-xs text-zinc-200 bg-zinc-950/70 border border-zinc-800 rounded-lg px-2.5 py-2"
                      >
                        {item.summary}
                      </li>
                    ))}
                  </ul>

                  {!e.executed && (
                    <>
                      <p class="text-[11px] text-zinc-500">{t.planSafetyNote}</p>
                      <div class="flex items-center gap-2">
                        <button
                          type="button"
                          disabled={e.running}
                          onClick={() => executePlan(e.id, e.actions!)}
                          class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
                        >
                          <Play size={12} />
                          {e.running ? t.runningPlanBtn : t.approveRunBtn}
                        </button>
                        <button
                          type="button"
                          disabled={e.running}
                          onClick={() => dismissPlan(e.id)}
                          class="px-3 py-1.5 rounded-lg border border-zinc-700 text-xs text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 cursor-pointer"
                        >
                          {t.planDismissBtn}
                        </button>
                      </div>
                    </>
                  )}

                  {e.results && e.results.length > 0 && (
                    <div class="space-y-2 pt-1 border-t border-zinc-800">
                      {e.results.map((r, idx) => {
                        const url = extractUrl(r.message);
                        return (
                          <div
                            key={idx}
                            class={`rounded-lg border p-2.5 text-xs space-y-1.5 ${
                              r.ok
                                ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-200"
                                : "border-rose-500/30 bg-rose-500/10 text-rose-200"
                            }`}
                          >
                            <div class="flex items-center gap-1.5 font-medium">
                              {r.ok ? (
                                <CheckCircle2 size={13} class="text-emerald-400 shrink-0" />
                              ) : (
                                <AlertCircle size={13} class="text-rose-400 shrink-0" />
                              )}
                              <span>{r.summary}</span>
                            </div>
                            <pre class="whitespace-pre-wrap text-[11px] font-sans opacity-90">
                              {r.message}
                            </pre>
                            {url && (
                              <a
                                href={url}
                                target="_blank"
                                rel="noreferrer"
                                class="inline-flex items-center gap-1 text-[11px] font-medium text-emerald-300 hover:underline"
                              >
                                <ExternalLink size={11} /> {url}
                              </a>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              )}
            </div>
          ))}

          {sending && (
            <div class="text-xs text-zinc-500 italic">{t.assistantThinking}</div>
          )}
          <div ref={bottomRef} />
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            sendText(input);
          }}
          class="p-3 border-t border-zinc-800 flex items-center gap-2 bg-zinc-950"
        >
          <input
            type="text"
            value={input}
            onInput={(e) => setInput((e.target as HTMLInputElement).value)}
            placeholder={t.assistantPlaceholder}
            disabled={sending}
            class="flex-1 rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500 focus:outline-none"
          />
          <button
            type="submit"
            disabled={sending || !input.trim()}
            title={t.assistantSend}
            class="inline-flex items-center justify-center h-9 w-9 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 text-white shrink-0 cursor-pointer"
          >
            <Send size={14} />
          </button>
        </form>
      </div>
    </div>
  );
}
