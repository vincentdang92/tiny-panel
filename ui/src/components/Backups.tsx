import { useEffect, useState } from "preact/hooks";
import { Archive, Download, Loader2, RotateCcw, Trash2, Upload } from "lucide-preact";
import { api, ApiErr, type BackupRecord, type StackInfo } from "../api";
import { formatBytes, formatTime } from "../format";
import { useT } from "../i18n";
import { useUi } from "./UiKit";

export function Backups() {
  const { lang, t } = useT();
  const ui = useUi();

  const [stacks, setStacks] = useState<StackInfo[]>([]);
  const [backups, setBackups] = useState<BackupRecord[]>([]);
  const [selectedStack, setSelectedStack] = useState("");
  const [creating, setCreating] = useState(false);

  const [uploadStack, setUploadStack] = useState("");
  const [uploadFile, setUploadFile] = useState<File | null>(null);
  const [restoreOnUpload, setRestoreOnUpload] = useState(true);
  const [uploading, setUploading] = useState(false);
  const [busyKey, setBusyKey] = useState<string | null>(null);

  const load = () => {
    api<BackupRecord[]>("/api/backups")
      .then(setBackups)
      .catch((e) => ui.toast("err", e instanceof ApiErr ? e.message : "Error"));
    api<StackInfo[]>("/api/stacks")
      .then((list) => {
        setStacks(list);
        if (list.length > 0) {
          setSelectedStack((prev) => prev || list[0].name);
          setUploadStack((prev) => prev || list[0].name);
        }
      })
      .catch(() => {});
  };

  useEffect(load, []);

  async function createBackup(e: Event) {
    e.preventDefault();
    if (!selectedStack) return;
    setCreating(true);
    try {
      const rec = await api<BackupRecord>(
        `/api/stacks/${encodeURIComponent(selectedStack)}/backups`,
        { method: "POST" }
      );
      ui.toast("ok", `${t.backupCreatedOk} (${rec.filename})`);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setCreating(false);
    }
  }

  async function handleUpload(e: Event) {
    e.preventDefault();
    if (!uploadFile || !uploadStack.trim()) return;
    setUploading(true);
    try {
      const url = `/api/backups/upload?stack=${encodeURIComponent(uploadStack.trim())}&restore=${restoreOnUpload ? "true" : "false"}`;
      const res = await fetch(url, {
        method: "POST",
        credentials: "same-origin",
        body: uploadFile,
      });
      const text = await res.text();
      let data: { error?: string } | null = null;
      try {
        data = text ? JSON.parse(text) : null;
      } catch {
        data = null;
      }
      if (!res.ok) {
        throw new Error(data?.error || `HTTP ${res.status}`);
      }
      ui.toast("ok", restoreOnUpload ? t.restoreOk : t.backupCreatedOk);
      setUploadFile(null);
      load();
    } catch (err) {
      ui.toast("err", err instanceof Error ? err.message : "Error");
    } finally {
      setUploading(false);
    }
  }

  async function restore(b: BackupRecord) {
    const ok = await ui.confirm({
      title: `${t.confirmRestoreTitle} (${b.stack})`,
      description: t.confirmRestoreDesc,
      confirmLabel: t.restoreBtn,
      danger: true,
    });
    if (!ok) return;
    const key = `${b.stack}/${b.filename}`;
    setBusyKey(key);
    try {
      await api(
        `/api/backups/${encodeURIComponent(b.stack)}/${encodeURIComponent(b.filename)}/restore`,
        { method: "POST" }
      );
      ui.toast("ok", t.restoreOk);
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setBusyKey(null);
    }
  }

  async function remove(b: BackupRecord) {
    const ok = await ui.confirm({
      title: `${t.confirmDeleteBackupTitle} (${b.filename})`,
      description: t.confirmDeleteBackupDesc,
      confirmLabel: t.delete,
      danger: true,
    });
    if (!ok) return;
    const key = `${b.stack}/${b.filename}`;
    setBusyKey(key);
    try {
      await api(
        `/api/backups/${encodeURIComponent(b.stack)}/${encodeURIComponent(b.filename)}`,
        { method: "DELETE" }
      );
      ui.toast("ok", t.backupDeletedOk);
      load();
    } catch (err) {
      ui.toast("err", err instanceof ApiErr ? err.message : "Error");
    } finally {
      setBusyKey(null);
    }
  }

  return (
    <div class="max-w-4xl space-y-5">
      <div>
        <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
          <Archive size={16} class="text-emerald-400" />
          {t.backupsTitle}
        </h2>
        <p class="text-xs text-zinc-400 mt-1">{t.backupsDesc}</p>
      </div>

      <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
        <form onSubmit={createBackup} class="tp-card p-4 space-y-3">
          <div class="text-xs font-semibold text-zinc-200">{t.selectStackLabel}</div>
          <div class="flex gap-2">
            <select
              value={selectedStack}
              onChange={(e) => setSelectedStack((e.target as HTMLSelectElement).value)}
              class="flex-1 rounded-xl border border-zinc-800 bg-zinc-950 px-3 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
            >
              {stacks.map((s) => (
                <option key={s.name} value={s.name}>
                  {s.name}
                </option>
              ))}
            </select>
            <button
              type="submit"
              disabled={creating || !selectedStack}
              class="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
            >
              {creating ? <Loader2 size={13} class="animate-spin" /> : <Archive size={13} />}
              {creating ? t.creatingBackupBtn : t.createBackupBtn}
            </button>
          </div>
        </form>

        <form onSubmit={handleUpload} class="tp-card p-4 space-y-3">
          <div class="text-xs font-semibold text-zinc-200">{t.uploadRestoreTitle}</div>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <input
              type="text"
              required
              value={uploadStack}
              onInput={(e) => setUploadStack((e.target as HTMLInputElement).value)}
              placeholder="wordpress"
              class="rounded-xl border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
            <input
              type="file"
              accept=".tar.gz,.tgz,application/gzip"
              onChange={(e) =>
                setUploadFile((e.target as HTMLInputElement).files?.[0] ?? null)
              }
              class="text-[11px] text-zinc-400 file:mr-2 file:py-1 file:px-2.5 file:rounded-lg file:border-0 file:bg-zinc-800 file:text-zinc-200 file:text-[11px] cursor-pointer"
            />
          </div>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <label class="inline-flex items-center gap-2 text-[11px] text-zinc-400 cursor-pointer">
              <input
                type="checkbox"
                checked={restoreOnUpload}
                onChange={(e) =>
                  setRestoreOnUpload((e.target as HTMLInputElement).checked)
                }
                class="accent-emerald-500"
              />
              {t.restoreAfterUpload}
            </label>
            <button
              type="submit"
              disabled={uploading || !uploadFile || !uploadStack.trim()}
              class="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-xl border border-zinc-700 bg-zinc-900 hover:bg-zinc-800 disabled:opacity-40 text-xs font-medium text-zinc-100 cursor-pointer"
            >
              {uploading ? <Loader2 size={13} class="animate-spin" /> : <Upload size={13} />}
              {uploading ? t.uploadingBtn : t.uploadBtn}
            </button>
          </div>
        </form>
      </div>

      <div class="tp-card overflow-hidden">
        {backups.length === 0 ? (
          <div class="p-8 text-center text-xs text-zinc-500">{t.noBackupsYet}</div>
        ) : (
          <table class="w-full text-left text-xs">
            <thead class="border-b border-zinc-800 text-zinc-400 bg-zinc-900/70">
              <tr>
                <th class="py-2.5 px-4 font-medium">Stack</th>
                <th class="py-2.5 px-3 font-medium">{t.colFilename}</th>
                <th class="py-2.5 px-3 font-medium hidden sm:table-cell">{t.colTime}</th>
                <th class="py-2.5 px-3 font-medium text-right">{t.colSize}</th>
                <th class="py-2.5 px-4 font-medium text-right">{t.colActions}</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-zinc-800/70">
              {backups.map((b) => {
                const key = `${b.stack}/${b.filename}`;
                const busy = busyKey === key;
                const dlUrl = `/api/backups/${encodeURIComponent(b.stack)}/${encodeURIComponent(b.filename)}`;
                return (
                  <tr key={key} class="hover:bg-zinc-900/60">
                    <td class="py-2.5 px-4 font-mono text-zinc-200">{b.stack}</td>
                    <td class="py-2.5 px-3 font-mono text-zinc-300 truncate max-w-[200px]">
                      {b.filename}
                    </td>
                    <td class="py-2.5 px-3 font-mono text-zinc-500 hidden sm:table-cell">
                      {formatTime(b.created_at, lang)}
                    </td>
                    <td class="py-2.5 px-3 text-right font-mono text-zinc-300 tabular-nums">
                      {formatBytes(b.size_bytes)}
                    </td>
                    <td class="py-2.5 px-4 text-right whitespace-nowrap">
                      <div class="inline-flex items-center gap-1">
                        <a
                          href={dlUrl}
                          download={b.filename}
                          title={t.downloadBtn}
                          class="p-1.5 rounded-lg text-emerald-400 hover:bg-emerald-500/15"
                        >
                          <Download size={14} />
                        </a>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => restore(b)}
                          title={t.restoreBtn}
                          class="p-1.5 rounded-lg text-sky-400 hover:bg-sky-500/15 disabled:opacity-40 cursor-pointer"
                        >
                          {busy ? <Loader2 size={14} class="animate-spin" /> : <RotateCcw size={14} />}
                        </button>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => remove(b)}
                          title={t.delete}
                          class="p-1.5 rounded-lg text-rose-400 hover:bg-rose-500/15 disabled:opacity-40 cursor-pointer"
                        >
                          <Trash2 size={14} />
                        </button>
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </div>
    </div>
  );
}
