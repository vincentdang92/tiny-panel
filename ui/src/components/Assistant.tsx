import { useEffect, useRef, useState } from "preact/hooks";
import {
  AlertCircle,
  AlertTriangle,
  BookmarkPlus,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Cpu,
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
  type ChatHistoryRecord,
  type ChatMsg,
  type ChatReply,
  type ContainerView,
  type PlanItem,
  type RiskLevel,
  type ToolTraceStep,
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
  lane?: string;
  trace?: ToolTraceStep[];
  actions?: PlanItem[];
  selected?: boolean[];
  followups?: string[];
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

function riskBadgeClass(r: RiskLevel): string {
  switch (r) {
    case "high":
      return "border-rose-500/40 bg-rose-500/15 text-rose-300";
    case "medium":
      return "border-amber-500/40 bg-amber-500/15 text-amber-300";
    default:
      return "border-emerald-500/35 bg-emerald-500/10 text-emerald-300";
  }
}

export function Assistant({ open, onClose, containers, onRefresh, onOpenAiSettings }: Props) {
  const { lang, t } = useT();
  const ui = useUi();

  const [entries, setEntries] = useState<Entry[]>([]);
  const [input, setInput] = useState("");
  const [sending, setSending] = useState(false);
  const [liveSteps, setLiveSteps] = useState<ToolTraceStep[]>([]);
  const [openTraces, setOpenTraces] = useState<Record<number, boolean>>({});
  const [savedEntryIds, setSavedEntryIds] = useState<Record<number, boolean>>({});
  const historyLoaded = useRef(false);
  const nextId = useRef(1);
  const bottomRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    if (!historyLoaded.current) {
      historyLoaded.current = true;
      api<ChatHistoryRecord[]>("/api/chat/history")
        .then((rows) => {
          if (!rows.length) return;
          const mapped: Entry[] = rows.map((r) => ({
            id: nextId.current++,
            role: r.role,
            content: r.content,
            lane: r.lane || undefined,
            trace: r.tool_trace?.length ? r.tool_trace : undefined,
            actions: r.actions?.length ? r.actions : undefined,
            selected: r.actions?.length ? r.actions.map(() => true) : undefined,
            followups: r.followups?.length ? r.followups : undefined,
            executed: r.lane === "execute" ? true : undefined,
          }));
          setEntries(mapped);
        })
        .catch(() => {});
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [entries, sending, liveSteps, open]);

  if (!open) return null;

  const unhealthy = containers.find((c) => c.state !== "running");

  const chips = [
    t.chipWordpress,
    t.chipN8n,
    t.chipUptime,
    t.chipClean,
    ...(unhealthy ? [`${t.chipDiagnosePrefix} ${unhealthy.name}`] : []),
  ];

  function riskLabel(r: RiskLevel): string {
    if (r === "high") return t.riskHigh;
    if (r === "medium") return t.riskMedium;
    return t.riskLow;
  }

  function laneLabel(lane?: string): string | null {
    if (!lane) return null;
    if (lane === "kb_fast") return t.laneKbFast;
    if (lane === "offline_tools") return t.laneOfflineTools;
    if (lane === "react_llm") return t.laneReactLlm;
    return null;
  }

  function appendAssistantReply(reply: ChatReply) {
    setEntries((prev) => [
      ...prev,
      {
        id: nextId.current++,
        role: "assistant",
        content: reply.reply,
        lane: reply.lane,
        trace: reply.tool_trace,
        actions: reply.actions,
        selected: reply.actions.map(() => true),
        followups: reply.followups,
        fallback: reply.fallback,
      },
    ]);
  }

  async function sendText(raw: string) {
    const msg = raw.trim();
    if (!msg || sending) return;

    const history: ChatMsg[] = entries.slice(-10).map((e) => ({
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
    setLiveSteps([]);
    setSending(true);

    try {
      const res = await fetch("/api/chat/stream", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ message: msg, history, lang }),
      });
      const ct = res.headers.get("content-type") ?? "";
      if (!res.ok || !ct.includes("text/event-stream") || !res.body) {
        const reply = await api<ChatReply>("/api/chat", {
          method: "POST",
          body: JSON.stringify({ message: msg, history, lang }),
        });
        appendAssistantReply(reply);
        return;
      }

      const reader = res.body.getReader();
      const dec = new TextDecoder();
      let buf = "";
      let doneReceived = false;

      const handleEventBlock = (block: string) => {
        let evName = "message";
        const dataLines: string[] = [];
        for (const line of block.split(/\r?\n/)) {
          if (line.startsWith("event:")) {
            evName = line.slice(6).trim();
          } else if (line.startsWith("data:")) {
            dataLines.push(line.slice(5).trim());
          }
        }
        if (dataLines.length === 0) return;
        const payload = dataLines.join("\n");
        if (evName === "step") {
          try {
            const step = JSON.parse(payload) as ToolTraceStep;
            setLiveSteps((prev) => [...prev, step]);
          } catch {
            // ignore
          }
        } else if (evName === "done") {
          doneReceived = true;
          const reply = JSON.parse(payload) as ChatReply;
          appendAssistantReply(reply);
        } else if (evName === "error") {
          const parsed = JSON.parse(payload) as { error?: string };
          throw new Error(parsed.error || "Stream error");
        }
      };

      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buf += dec.decode(value, { stream: true });
        let sep = buf.indexOf("\n\n");
        while (sep !== -1) {
          const block = buf.slice(0, sep);
          buf = buf.slice(sep + 2);
          handleEventBlock(block);
          sep = buf.indexOf("\n\n");
        }
      }
      if (buf.trim()) handleEventBlock(buf);
      if (!doneReceived) {
        throw new Error("Stream ended unexpectedly");
      }
    } catch (e) {
      const errMsg = e instanceof ApiErr || e instanceof Error ? e.message : "Error";
      setEntries((prev) => [
        ...prev,
        {
          id: nextId.current++,
          role: "assistant",
          content: errMsg,
        },
      ]);
    } finally {
      setLiveSteps([]);
      setSending(false);
    }
  }

  function toggleAction(entryId: number, idx: number) {
    setEntries((prev) =>
      prev.map((e) => {
        if (e.id !== entryId || !e.selected) return e;
        const next = [...e.selected];
        next[idx] = !next[idx];
        return { ...e, selected: next };
      })
    );
  }

  async function executePlan(entry: Entry) {
    const items = entry.actions ?? [];
    const chosen = items.filter((_, i) => entry.selected?.[i] ?? true);
    if (chosen.length === 0) return;

    setEntries((prev) =>
      prev.map((e) => (e.id === entry.id ? { ...e, running: true } : e))
    );
    try {
      const res = await api<{ results: ActionResult[]; followups?: string[] }>("/api/chat/execute", {
        method: "POST",
        body: JSON.stringify({
          actions: chosen.map((i) => i.action),
          lang,
        }),
      });
      const allOk = res.results.every((r) => r.ok && r.verified !== false);
      ui.toast(allOk ? "ok" : "info", t.planExecutedBadge);
      setEntries((prev) =>
        prev.map((e) =>
          e.id === entry.id
            ? {
                ...e,
                running: false,
                executed: true,
                results: res.results,
                followups: res.followups?.length ? res.followups : e.followups,
              }
            : e
        )
      );
      onRefresh();
    } catch (e) {
      ui.toast("err", e instanceof ApiErr ? e.message : "Error");
      setEntries((prev) =>
        prev.map((e) => (e.id === entry.id ? { ...e, running: false } : e))
      );
    }
  }

  function dismissPlan(entryId: number) {
    setEntries((prev) =>
      prev.map((e) => (e.id === entryId ? { ...e, dismissed: true } : e))
    );
  }

  async function clearHistory() {
    await api("/api/chat/history", { method: "DELETE" }).catch(() => {});
    setEntries([]);
    ui.toast("info", t.clearHistoryOk);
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
                onClick={clearHistory}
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
                <ShieldCheck size={14} /> Approve-to-Run · SafeRead ReAct
              </div>
              <p>{t.assistantSub}</p>
            </div>
          )}

          {entries.map((e, idx) => {
            const lBadge = laneLabel(e.lane);
            const traceOpen = !!openTraces[e.id];
            const isLast = idx === entries.length - 1;
            const anySelected = e.selected?.some(Boolean) ?? true;

            return (
              <div
                key={e.id}
                class={`flex flex-col ${e.role === "user" ? "items-end" : "items-start"} space-y-2`}
              >
                {e.role === "assistant" && e.trace && e.trace.length > 0 && (
                  <div class="w-full rounded-xl border border-zinc-800/90 bg-zinc-900/50 text-[11px]">
                    <button
                      type="button"
                      onClick={() =>
                        setOpenTraces((prev) => ({ ...prev, [e.id]: !prev[e.id] }))
                      }
                      class="w-full px-3 py-1.5 flex items-center justify-between text-zinc-400 hover:text-zinc-200 cursor-pointer"
                    >
                      <span class="inline-flex items-center gap-1.5 font-medium">
                        {traceOpen ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                        <Cpu size={12} class="text-sky-400" />
                        {t.traceToggle} ({e.trace.length})
                      </span>
                      <span class="font-mono text-[10px] text-zinc-500">
                        {e.trace.reduce((acc, s) => acc + s.duration_ms, 0)} ms
                      </span>
                    </button>
                    {traceOpen && (
                      <div class="px-3 pb-2.5 pt-1 space-y-1.5 border-t border-zinc-800/70">
                        {e.trace.map((st, sIdx) => (
                          <div key={sIdx} class="flex items-start justify-between gap-2">
                            <span class={st.ok ? "text-emerald-300" : "text-rose-300"}>
                              {st.ok ? "✓" : "✗"} <code class="font-mono">{st.tool}</code>{" "}
                              <span class="text-zinc-400">({st.target})</span>: {st.summary}
                            </span>
                            <span class="font-mono text-[10px] text-zinc-500 shrink-0">
                              {st.duration_ms}ms
                            </span>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                )}

                <div
                  class={`max-w-[92%] rounded-xl px-3.5 py-2.5 text-xs leading-relaxed whitespace-pre-wrap ${
                    e.role === "user"
                      ? "bg-emerald-600 text-white"
                      : "border border-zinc-800 bg-zinc-900 text-zinc-200"
                  }`}
                >
                  {e.content}
                </div>

                {e.role === "assistant" && (
                  <div class="flex flex-wrap items-center gap-2 text-[11px] text-zinc-500 px-1">
                    {lBadge && (
                      <span class="px-1.5 py-0.5 rounded bg-zinc-900 border border-zinc-800 text-[10px] text-zinc-400">
                        {lBadge}
                      </span>
                    )}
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

                    {!e.executed && (
                      <p class="text-[11px] text-zinc-400">{t.selectActionsHint}</p>
                    )}

                    <ul class="space-y-2">
                      {e.actions.map((item, aIdx) => (
                        <li
                          key={aIdx}
                          class="text-xs text-zinc-200 bg-zinc-950/70 border border-zinc-800 rounded-lg px-2.5 py-2 space-y-1.5"
                        >
                          <div class="flex items-start justify-between gap-2">
                            <label class="flex items-start gap-2 cursor-pointer flex-1">
                              {!e.executed && (
                                <input
                                  type="checkbox"
                                  checked={e.selected?.[aIdx] ?? true}
                                  disabled={e.running}
                                  onChange={() => toggleAction(e.id, aIdx)}
                                  class="mt-0.5 accent-emerald-500"
                                />
                              )}
                              <span>{item.summary}</span>
                            </label>
                            <span
                              class={`text-[10px] px-1.5 py-0.5 rounded border shrink-0 ${riskBadgeClass(
                                item.risk
                              )}`}
                            >
                              {riskLabel(item.risk)}
                            </span>
                          </div>
                          {item.warnings && item.warnings.length > 0 && (
                            <div class="space-y-1 pl-1">
                              {item.warnings.map((w, wIdx) => (
                                <div
                                  key={wIdx}
                                  class="flex items-start gap-1.5 text-[11px] text-amber-300"
                                >
                                  <AlertTriangle size={12} class="shrink-0 mt-0.5" />
                                  <span>{w}</span>
                                </div>
                              ))}
                            </div>
                          )}
                        </li>
                      ))}
                    </ul>

                    {!e.executed && (
                      <>
                        <p class="text-[11px] text-zinc-500">{t.planSafetyNote}</p>
                        <div class="flex items-center gap-2">
                          <button
                            type="button"
                            disabled={e.running || !anySelected}
                            onClick={() => executePlan(e)}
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
                        {e.results.map((r, rIdx) => {
                          const url = extractUrl(r.message);
                          return (
                            <div
                              key={rIdx}
                              class={`rounded-lg border p-2.5 text-xs space-y-1.5 ${
                                r.ok
                                  ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-200"
                                  : "border-rose-500/30 bg-rose-500/10 text-rose-200"
                              }`}
                            >
                              <div class="flex flex-wrap items-center justify-between gap-1.5 font-medium">
                                <span class="inline-flex items-center gap-1.5">
                                  {r.ok ? (
                                    <CheckCircle2 size={13} class="text-emerald-400 shrink-0" />
                                  ) : (
                                    <AlertCircle size={13} class="text-rose-400 shrink-0" />
                                  )}
                                  <span>{r.summary}</span>
                                </span>
                                {r.verified !== null && r.verified !== undefined && (
                                  <span
                                    class={`text-[10px] px-1.5 py-0.5 rounded border ${
                                      r.verified
                                        ? "border-emerald-400/35 bg-emerald-500/20 text-emerald-200"
                                        : "border-amber-400/35 bg-amber-500/20 text-amber-200"
                                    }`}
                                  >
                                    {r.verified ? t.verifiedOk : t.verifiedWarn}
                                  </span>
                                )}
                              </div>
                              <pre class="whitespace-pre-wrap text-[11px] font-sans opacity-90">
                                {r.message}
                              </pre>
                              {r.verify_note && (
                                <p class="text-[11px] opacity-85">↳ {r.verify_note}</p>
                              )}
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

                {isLast && e.role === "assistant" && e.followups && e.followups.length > 0 && !sending && (
                  <div class="flex flex-wrap gap-1.5 pt-0.5">
                    {e.followups.map((f) => (
                      <button
                        key={f}
                        type="button"
                        onClick={() => sendText(f)}
                        class="px-2.5 py-1 rounded-full border border-emerald-500/30 bg-emerald-500/10 hover:bg-emerald-500/20 text-[11px] text-emerald-200 cursor-pointer"
                      >
                        ↳ {f}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            );
          })}

          {sending && (
            <div class="space-y-1.5 rounded-xl border border-zinc-800/80 bg-zinc-900/40 p-3 text-[11px] text-zinc-400">
              <div class="flex items-center gap-1.5 text-sky-300 font-medium">
                <Cpu size={12} class="animate-pulse" />
                {t.traceRunning}
              </div>
              {liveSteps.map((s, idx) => (
                <div key={idx} class="text-zinc-300">
                  {s.ok ? "✓" : "✗"} <code class="font-mono text-sky-300">{s.tool}</code>{" "}
                  ({s.target}): {s.summary}
                </div>
              ))}
            </div>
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
