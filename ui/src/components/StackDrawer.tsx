import { useEffect, useState } from "preact/hooks";
import {
  Archive,
  ArrowUpCircle,
  Copy,
  Eye,
  EyeOff,
  FileCode2,
  Loader2,
  Plus,
  RotateCcw,
  Save,
  Trash2,
  X,
} from "lucide-preact";
import {
  api,
  ApiErr,
  type BackupRecord,
  type StackEnvItem,
  type StackInfo,
  type StackUpdateResult,
} from "../api";
import { useT } from "../i18n";
import { useUi } from "./UiKit";

interface Props {
  stack: StackInfo;
  onClose: () => void;
  onUpdated: () => void;
  onEditYaml: () => void;
}

const RAM_PRESETS = ["128m", "256m", "384m", "512m", "768m", "1024m"];

export function StackDrawer({ stack, onClose, onUpdated, onEditYaml }: Props) {
  const { t } = useT();
  const ui = useUi();

  const [envItems, setEnvItems] = useState<StackEnvItem[]>(stack.env_items);
  const [memLimit, setMemLimit] = useState<string>(stack.mem_limit ?? "256m");
  const [revealed, setRevealed] = useState<Record<number, boolean>>({});
  const [saving, setSaving] = useState(false);
  const [updating, setUpdating] = useState(false);
  const [rollingBack, setRollingBack] = useState(false);
  const [backingUp, setBackingUp] = useState(false);
  const [hasRollback, setHasRollback] = useState(stack.has_rollback);

  useEffect(() => {
    setEnvItems(stack.env_items);
    setMemLimit(stack.mem_limit ?? "256m");
    setHasRollback(stack.has_rollback);
  }, [stack]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !saving && !updating && !rollingBack && !backingUp) {
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, saving, updating, rollingBack, backingUp]);

  async function saveConfig(e: Event) {
    e.preventDefault();
    setSaving(true);
    try {
      await api(`/api/stacks/${encodeURIComponent(stack.name)}/config`, {
        method: "PUT",
        body: JSON.stringify({
          env_items: envItems.filter((item) => item.key.trim() !== ""),
          mem_limit: memLimit,
        }),
      });
      ui.toast("ok", t.configSavedOk);
      onUpdated();
      onClose();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setSaving(false);
    }
  }

  async function pullAndUpdate() {
    setUpdating(true);
    try {
      const res = await api<StackUpdateResult>(
        `/api/stacks/${encodeURIComponent(stack.name)}/update`,
        { method: "POST" }
      );
      setHasRollback(res.can_rollback);
      ui.toast(res.healthy ? "ok" : "info", res.healthy ? t.updateHealthyOk : t.updateUnhealthyWarn);
      onUpdated();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setUpdating(false);
    }
  }

  async function doRollback() {
    setRollingBack(true);
    try {
      await api(`/api/stacks/${encodeURIComponent(stack.name)}/rollback`, { method: "POST" });
      ui.toast("ok", t.rollbackSuccess);
      onUpdated();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setRollingBack(false);
    }
  }

  async function doBackup() {
    setBackingUp(true);
    try {
      const rec = await api<BackupRecord>(
        `/api/stacks/${encodeURIComponent(stack.name)}/backups`,
        { method: "POST" }
      );
      ui.toast("ok", `${t.backupCreatedOk} (${rec.filename})`);
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setBackingUp(false);
    }
  }

  function copyVal(v: string) {
    navigator.clipboard?.writeText(v).then(
      () => ui.toast("info", "Copied"),
      () => {}
    );
  }

  const busy = saving || updating || rollingBack || backingUp;

  return (
    <div
      class="fixed inset-0 z-50 flex justify-end bg-black/65 backdrop-blur-xs"
      onClick={(e) => {
        if (e.target === e.currentTarget && !busy) onClose();
      }}
    >
      <div class="w-full max-w-lg h-full bg-zinc-950 border-l border-zinc-800 shadow-2xl flex flex-col">
        <div class="px-5 py-4 border-b border-zinc-800 flex items-center justify-between">
          <div>
            <h2 class="text-sm font-semibold text-zinc-100 font-mono">{stack.name}</h2>
            <p class="text-[11px] text-zinc-400">{t.stackConfigTitle}</p>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={onClose}
            class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 cursor-pointer"
          >
            <X size={16} />
          </button>
        </div>

        <form onSubmit={saveConfig} class="flex-1 flex flex-col min-h-0">
          <div class="flex-1 overflow-y-auto p-5 space-y-5">
            {/* Update, Rollback & Backup card */}
            <div class="tp-card p-4 space-y-3">
              <div class="text-xs font-semibold text-zinc-200">{t.updateRollbackTitle}</div>
              <div class="flex flex-wrap gap-2">
                <button
                  type="button"
                  disabled={busy}
                  onClick={pullAndUpdate}
                  class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-emerald-600/20 hover:bg-emerald-600/30 border border-emerald-500/35 text-xs font-medium text-emerald-300 cursor-pointer disabled:opacity-50"
                >
                  {updating ? (
                    <Loader2 size={13} class="animate-spin" />
                  ) : (
                    <ArrowUpCircle size={13} />
                  )}
                  {updating ? t.updatingBtn : t.updatePullBtn}
                </button>

                {hasRollback && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={doRollback}
                    class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl bg-amber-500/15 hover:bg-amber-500/25 border border-amber-500/35 text-xs font-medium text-amber-300 cursor-pointer disabled:opacity-50"
                  >
                    {rollingBack ? (
                      <Loader2 size={13} class="animate-spin" />
                    ) : (
                      <RotateCcw size={13} />
                    )}
                    {rollingBack ? t.rollingBackBtn : t.rollbackBtn}
                  </button>
                )}

                <button
                  type="button"
                  disabled={busy}
                  onClick={doBackup}
                  class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl border border-zinc-700 bg-zinc-900 hover:bg-zinc-800 text-xs font-medium text-zinc-200 cursor-pointer disabled:opacity-50"
                >
                  {backingUp ? <Loader2 size={13} class="animate-spin" /> : <Archive size={13} />}
                  {backingUp ? t.backingUpBtn : t.quickBackupBtn}
                </button>
              </div>
            </div>

            {/* RAM Limit selector */}
            <div class="space-y-2">
              <label class="block text-xs font-medium text-zinc-300">{t.ramLimitLabel}</label>
              <div class="flex flex-wrap gap-1.5">
                {RAM_PRESETS.map((p) => (
                  <button
                    key={p}
                    type="button"
                    onClick={() => setMemLimit(p)}
                    class={`px-2.5 py-1 rounded-lg text-xs font-mono border cursor-pointer transition ${
                      memLimit.toLowerCase() === p
                        ? "bg-emerald-500/15 border-emerald-500/40 text-emerald-300"
                        : "border-zinc-800 bg-zinc-900/60 text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    {p}
                  </button>
                ))}
              </div>
            </div>

            {/* Visual .env variables */}
            <div class="space-y-2.5">
              <div class="flex items-center justify-between">
                <label class="text-xs font-medium text-zinc-300">{t.envVarsTitle}</label>
                <button
                  type="button"
                  onClick={() =>
                    setEnvItems((prev) => [...prev, { key: "", value: "", secret: false }])
                  }
                  class="inline-flex items-center gap-1 text-[11px] text-emerald-400 hover:underline cursor-pointer"
                >
                  <Plus size={12} /> {t.addEnvBtn}
                </button>
              </div>

              {envItems.length === 0 ? (
                <div class="text-xs text-zinc-500 rounded-xl border border-zinc-800/80 bg-zinc-900/40 p-3">
                  {t.noEnv}
                </div>
              ) : (
                <div class="space-y-2">
                  {envItems.map((item, idx) => {
                    const show = !item.secret || Boolean(revealed[idx]);
                    return (
                      <div
                        key={idx}
                        class="flex items-center gap-1.5 rounded-xl border border-zinc-800 bg-zinc-900/50 p-2"
                      >
                        <input
                          type="text"
                          value={item.key}
                          placeholder="KEY"
                          onInput={(e) => {
                            const val = (e.target as HTMLInputElement).value;
                            setEnvItems((prev) =>
                              prev.map((x, i) => (i === idx ? { ...x, key: val } : x))
                            );
                          }}
                          class="w-36 shrink-0 rounded-lg border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-[11px] font-mono text-zinc-200 focus:border-emerald-500 focus:outline-none"
                        />
                        <input
                          type={show ? "text" : "password"}
                          value={item.value}
                          placeholder="value"
                          onInput={(e) => {
                            const val = (e.target as HTMLInputElement).value;
                            setEnvItems((prev) =>
                              prev.map((x, i) => (i === idx ? { ...x, value: val } : x))
                            );
                          }}
                          class="flex-1 min-w-0 rounded-lg border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-[11px] font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                        />
                        {item.secret && (
                          <button
                            type="button"
                            onClick={() =>
                              setRevealed((prev) => ({ ...prev, [idx]: !prev[idx] }))
                            }
                            class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 cursor-pointer"
                          >
                            {show ? <EyeOff size={13} /> : <Eye size={13} />}
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => copyVal(item.value)}
                          class="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-200 hover:bg-zinc-800 cursor-pointer"
                        >
                          <Copy size={13} />
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            setEnvItems((prev) => prev.filter((_, i) => i !== idx))
                          }
                          class="p-1.5 rounded-lg text-zinc-500 hover:text-rose-400 hover:bg-zinc-800 cursor-pointer"
                        >
                          <Trash2 size={13} />
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>

          <div class="px-5 py-3.5 border-t border-zinc-800 bg-zinc-950 flex items-center justify-between gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={onEditYaml}
              class="inline-flex items-center gap-1 text-[11px] text-zinc-400 hover:text-emerald-400 cursor-pointer"
            >
              <FileCode2 size={12} /> {t.openYamlEditorBtn}
            </button>

            <div class="flex items-center gap-2">
              <button
                type="button"
                disabled={busy}
                onClick={onClose}
                class="px-3 py-2 rounded-xl border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
              >
                {t.cancel}
              </button>
              <button
                type="submit"
                disabled={busy}
                class="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
              >
                {saving ? <Loader2 size={13} class="animate-spin" /> : <Save size={13} />}
                {saving ? t.savingApplyBtn : t.saveApplyBtn}
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
}
