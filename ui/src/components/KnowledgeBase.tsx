import { useEffect, useMemo, useState } from "preact/hooks";
import {
  BookOpen,
  Brain,
  CheckCircle2,
  Edit3,
  Lightbulb,
  Plus,
  Search,
  ShieldCheck,
  Sparkles,
  Trash2,
  Wrench,
  X,
} from "lucide-preact";
import {
  api,
  ApiErr,
  type KbCard,
  type KbResponse,
  type LearnedKbRecord,
} from "../api";
import { formatTime } from "../format";
import { useT } from "../i18n";
import { AppIcon } from "./AppIcon";
import { useUi } from "./UiKit";

type FilterKind = "all" | "playbook" | "symptom" | "learned";

function normSearch(s: string): string {
  return s
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/đ/gi, "d")
    .toLowerCase();
}

export function KnowledgeBase() {
  const { lang, t } = useT();
  const ui = useUi();

  const [data, setData] = useState<KbResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<FilterKind>("all");

  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<LearnedKbRecord | null>(null);
  const [title, setTitle] = useState("");
  const [appHint, setAppHint] = useState("");
  const [symptom, setSymptom] = useState("");
  const [solution, setSolution] = useState("");
  const [saving, setSaving] = useState(false);

  async function load() {
    try {
      const res = await api<KbResponse>(`/api/kb?lang=${lang}`);
      setData(res);
    } catch (e) {
      ui.toast("err", e instanceof ApiErr ? e.message : "Error");
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
  }, [lang]);

  function openAddModal() {
    setEditing(null);
    setTitle("");
    setAppHint("");
    setSymptom("");
    setSolution("");
    setModalOpen(true);
  }

  function openEditModal(rec: LearnedKbRecord) {
    setEditing(rec);
    setTitle(rec.title);
    setAppHint(rec.app_hint);
    setSymptom(rec.symptom);
    setSolution(rec.solution);
    setModalOpen(true);
  }

  async function submitNote(e: Event) {
    e.preventDefault();
    if (!title.trim() || !solution.trim()) return;
    setSaving(true);
    try {
      if (editing) {
        await api(`/api/kb/learned/${editing.id}`, {
          method: "PUT",
          body: JSON.stringify({
            title: title.trim(),
            app_hint: appHint.trim(),
            symptom: symptom.trim(),
            solution: solution.trim(),
          }),
        });
        ui.toast("ok", t.kbUpdatedOk);
      } else {
        await api("/api/kb/learned", {
          method: "POST",
          body: JSON.stringify({
            title: title.trim(),
            app_hint: appHint.trim(),
            symptom: symptom.trim(),
            solution: solution.trim(),
            source: "manual",
            fingerprint: "",
          }),
        });
        ui.toast("ok", t.kbSavedOk);
      }
      setModalOpen(false);
      await load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSaving(false);
    }
  }

  async function removeLearned(rec: LearnedKbRecord) {
    const ok = await ui.confirm({
      title: t.kbConfirmDeleteTitle,
      description: `${t.kbConfirmDeleteDesc}\n(${rec.title})`,
      confirmLabel: t.delete,
      danger: true,
    });
    if (!ok) return;
    try {
      await api(`/api/kb/learned/${rec.id}`, { method: "DELETE" });
      ui.toast("ok", t.kbDeletedOk);
      await load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    }
  }

  function sourceLabel(src: string): string {
    switch (src) {
      case "auto_fix":
        return t.kbSourceAuto;
      case "doctor_feedback":
        return t.kbSourceDoctor;
      case "chat_feedback":
        return t.kbSourceChat;
      default:
        return t.kbSourceManual;
    }
  }

  const tokens = useMemo(() => {
    return normSearch(query)
      .split(/\s+/)
      .filter((x) => x.length >= 2);
  }, [query]);

  const filteredLearned = useMemo(() => {
    const list = data?.learned ?? [];
    if (filter !== "all" && filter !== "learned") return [];
    if (tokens.length === 0) return list;
    return list.filter((r) => {
      const hay = normSearch(`${r.title} ${r.app_hint} ${r.symptom} ${r.solution}`);
      return tokens.every((tok) => hay.includes(tok));
    });
  }, [data, filter, tokens]);

  const filteredStatic = useMemo(() => {
    const list = data?.static_cards ?? [];
    const byKind =
      filter === "learned"
        ? []
        : filter === "all"
          ? list
          : list.filter((c) => c.kind === filter);
    if (tokens.length === 0) return byKind;
    return byKind.filter((c: KbCard) => {
      const hay = normSearch(
        `${c.id} ${c.tag} ${c.title} ${c.summary} ${c.steps.join(" ")} ${c.tips ?? ""}`
      );
      return tokens.every((tok) => hay.includes(tok));
    });
  }, [data, filter, tokens]);

  const stats = data?.stats ?? { playbooks: 18, symptoms: 42, learned: 0 };

  return (
    <div class="space-y-5">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 class="text-lg font-semibold text-zinc-100 flex items-center gap-2">
            <BookOpen size={18} class="text-emerald-400" />
            {t.kbTitle}
          </h1>
          <p class="text-xs text-zinc-400 mt-1">{t.kbDesc}</p>
        </div>

        <button
          type="button"
          onClick={openAddModal}
          class="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white shadow-sm transition cursor-pointer"
        >
          <Plus size={14} /> {t.kbTeachBtn}
        </button>
      </div>

      <div class="rounded-xl border border-emerald-500/25 bg-emerald-500/8 px-3.5 py-2.5 text-xs text-emerald-200 flex items-start gap-2.5">
        <ShieldCheck size={15} class="text-emerald-400 shrink-0 mt-0.5" />
        <span>{t.kbPrivacyBanner}</span>
      </div>

      <div class="flex flex-col sm:flex-row gap-3 sm:items-center justify-between">
        <div class="flex items-center gap-1.5 overflow-x-auto no-scrollbar pb-1 sm:pb-0">
          {(
            [
              ["all", t.kbFilterAll, stats.playbooks + stats.symptoms + stats.learned],
              ["learned", t.kbFilterLearned, stats.learned],
              ["playbook", t.kbFilterPlaybooks, stats.playbooks],
              ["symptom", t.kbFilterSymptoms, stats.symptoms],
            ] as const
          ).map(([id, label, count]) => (
            <button
              key={id}
              type="button"
              onClick={() => setFilter(id)}
              class={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-medium whitespace-nowrap transition cursor-pointer ${
                filter === id
                  ? "bg-emerald-500/15 text-emerald-300 border border-emerald-500/30"
                  : "border border-zinc-800/90 bg-zinc-900/50 text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800"
              }`}
            >
              <span>{label}</span>
              <span class="text-[10px] font-mono opacity-75">{count}</span>
            </button>
          ))}
        </div>

        <div class="relative w-full sm:w-80">
          <Search size={14} class="absolute left-3 top-1/2 -translate-y-1/2 text-zinc-500" />
          <input
            type="text"
            value={query}
            onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
            placeholder={t.kbSearchPlaceholder}
            class="w-full rounded-xl border border-zinc-800 bg-zinc-900/70 pl-8 pr-3 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500 focus:outline-none"
          />
        </div>
      </div>

      {loading ? (
        <div class="tp-card p-8 text-center text-xs text-zinc-500">{t.loading}</div>
      ) : (
        <div class="space-y-6">
          {/* Tier 2: Learned on this VPS */}
          {(filter === "all" || filter === "learned") && (
            <div class="space-y-3">
              <div class="flex items-center justify-between">
                <h2 class="text-xs font-semibold uppercase tracking-wider text-zinc-400 flex items-center gap-1.5">
                  <Brain size={14} class="text-sky-400" />
                  {t.kbFilterLearned} ({filteredLearned.length})
                </h2>
              </div>

              {filteredLearned.length === 0 ? (
                filter === "learned" && (
                  <div class="tp-card p-6 text-center text-xs text-zinc-400 leading-relaxed">
                    {tokens.length > 0 ? t.kbNoResults : t.kbNoLearnedYet}
                  </div>
                )
              ) : (
                <div class="grid grid-cols-1 md:grid-cols-2 gap-3.5">
                  {filteredLearned.map((rec) => (
                    <div
                      key={rec.id}
                      class="tp-card border-sky-500/25 p-4 flex flex-col justify-between gap-3"
                    >
                      <div class="space-y-2">
                        <div class="flex items-start justify-between gap-2">
                          <div class="min-w-0">
                            <div class="flex flex-wrap items-center gap-1.5">
                              {rec.app_hint && (
                                <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-300 border border-sky-500/30">
                                  {rec.app_hint}
                                </span>
                              )}
                              <span class="inline-flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded bg-emerald-500/12 text-emerald-300 border border-emerald-500/25">
                                <CheckCircle2 size={10} /> {t.kbVerifiedBadge} {rec.verified_count}x
                              </span>
                            </div>
                            <h3 class="text-sm font-semibold text-zinc-100 mt-1.5">{rec.title}</h3>
                          </div>

                          <div class="flex items-center gap-1 shrink-0">
                            <button
                              type="button"
                              onClick={() => openEditModal(rec)}
                              title={t.edit}
                              class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800 cursor-pointer"
                            >
                              <Edit3 size={13} />
                            </button>
                            <button
                              type="button"
                              onClick={() => removeLearned(rec)}
                              title={t.delete}
                              class="p-1.5 rounded-lg text-rose-400 hover:bg-rose-500/15 cursor-pointer"
                            >
                              <Trash2 size={13} />
                            </button>
                          </div>
                        </div>

                        {rec.symptom && (
                          <div class="text-[11px] text-zinc-400 font-mono bg-zinc-950/70 border border-zinc-800/80 rounded-lg px-2.5 py-1.5 break-words">
                            {rec.symptom}
                          </div>
                        )}

                        <p class="text-xs text-zinc-200 leading-relaxed whitespace-pre-wrap">
                          {rec.solution}
                        </p>
                      </div>

                      <div class="flex items-center justify-between text-[10px] text-zinc-500 pt-2 border-t border-zinc-800/70">
                        <span>{sourceLabel(rec.source)}</span>
                        <span>{formatTime(rec.updated_at, lang)}</span>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* Tier 1: Built-in Playbooks & Symptoms */}
          {(filter === "all" || filter === "playbook" || filter === "symptom") && (
            <div class="space-y-3">
              {filteredStatic.length === 0 ? (
                <div class="tp-card p-6 text-center text-xs text-zinc-400">{t.kbNoResults}</div>
              ) : (
                <div class="grid grid-cols-1 md:grid-cols-2 gap-3.5">
                  {filteredStatic.map((card) => (
                    <div key={`${card.kind}-${card.id}`} class="tp-card p-4 space-y-3">
                      <div class="flex items-start justify-between gap-2">
                        <div class="flex items-center gap-2.5 min-w-0">
                          {card.kind === "playbook" ? (
                            <AppIcon id={card.id} category="tools" size="sm" />
                          ) : (
                            <div class="h-8 w-8 rounded-lg bg-amber-500/12 border border-amber-500/30 flex items-center justify-center text-amber-300 shrink-0">
                              <Wrench size={14} />
                            </div>
                          )}
                          <div class="min-w-0">
                            <h3 class="text-sm font-semibold text-zinc-100 leading-snug">
                              {card.title}
                            </h3>
                            <span class="inline-block text-[10px] font-mono px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-400 mt-1">
                              {card.tag}
                            </span>
                          </div>
                        </div>
                      </div>

                      <p class="text-xs text-zinc-300 leading-relaxed">{card.summary}</p>

                      {card.steps.length > 0 && (
                        <ol class="space-y-1.5 text-xs text-zinc-400 list-decimal list-inside leading-relaxed">
                          {card.steps.map((st, idx) => (
                            <li key={idx} class="text-zinc-300">
                              {st}
                            </li>
                          ))}
                        </ol>
                      )}

                      {card.tips && (
                        <div class="rounded-lg border border-zinc-800 bg-zinc-950/70 px-2.5 py-2 text-[11px] text-zinc-400 flex items-start gap-1.5">
                          <Lightbulb size={12} class="text-amber-400 shrink-0 mt-0.5" />
                          <span>{card.tips}</span>
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      )}

      {modalOpen && (
        <div
          class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/70 backdrop-blur-xs"
          onClick={(e) => {
            if (e.target === e.currentTarget && !saving) setModalOpen(false);
          }}
        >
          <div class="w-full max-w-lg rounded-2xl border border-zinc-800 bg-zinc-950 shadow-2xl overflow-hidden">
            <div class="px-5 py-4 border-b border-zinc-800 flex items-center justify-between">
              <div class="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <Sparkles size={16} class="text-emerald-400" />
                {editing ? t.kbModalEditTitle : t.kbModalAddTitle}
              </div>
              <button
                type="button"
                disabled={saving}
                onClick={() => setModalOpen(false)}
                class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 cursor-pointer"
              >
                <X size={16} />
              </button>
            </div>

            <form onSubmit={submitNote} class="p-5 space-y-4">
              <div class="space-y-1.5">
                <label class="block text-xs font-medium text-zinc-300">{t.kbFieldTitle}</label>
                <input
                  type="text"
                  required
                  value={title}
                  onInput={(e) => setTitle((e.target as HTMLInputElement).value)}
                  placeholder="vd: Domain blog.abc.com dùng Cloudflare proxy"
                  class="w-full rounded-xl border border-zinc-800 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>

              <div class="space-y-1.5">
                <label class="block text-xs font-medium text-zinc-300">{t.kbFieldApp}</label>
                <input
                  type="text"
                  value={appHint}
                  onInput={(e) => setAppHint((e.target as HTMLInputElement).value)}
                  placeholder="wordpress, n8n, umami, caddy..."
                  class="w-full rounded-xl border border-zinc-800 bg-zinc-900 px-3 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>

              <div class="space-y-1.5">
                <label class="block text-xs font-medium text-zinc-300">{t.kbFieldSymptom}</label>
                <input
                  type="text"
                  value={symptom}
                  onInput={(e) => setSymptom((e.target as HTMLInputElement).value)}
                  placeholder="ERR_TOO_MANY_REDIRECTS hoặc exit 137"
                  class="w-full rounded-xl border border-zinc-800 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>

              <div class="space-y-1.5">
                <label class="block text-xs font-medium text-zinc-300">{t.kbFieldSolution}</label>
                <textarea
                  rows={4}
                  required
                  value={solution}
                  onInput={(e) => setSolution((e.target as HTMLTextAreaElement).value)}
                  placeholder="Bật Full (Strict) trên Cloudflare và tích 'Bỏ qua kiểm tra IP' khi gắn domain."
                  class="w-full rounded-xl border border-zinc-800 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>

              <div class="flex justify-end gap-2 pt-2">
                <button
                  type="button"
                  disabled={saving}
                  onClick={() => setModalOpen(false)}
                  class="px-3.5 py-2 rounded-xl border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                >
                  {t.cancel}
                </button>
                <button
                  type="submit"
                  disabled={saving || !title.trim() || !solution.trim()}
                  class="px-4 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
                >
                  {saving ? t.saving : t.save}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}
