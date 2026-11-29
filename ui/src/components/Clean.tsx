import { useEffect, useState } from "preact/hooks";
import { RefreshCw, ShieldAlert, Trash2 } from "lucide-preact";
import { api, ApiErr, type CleanPreview, type CleanResult } from "../api";
import { formatBytes } from "../format";
import { useT } from "../i18n";
import { useUi } from "./UiKit";

export function Clean() {
  const { lang, t } = useT();
  const ui = useUi();
  const [preview, setPreview] = useState<CleanPreview | null>(null);
  const [containers, setContainers] = useState(true);
  const [images, setImages] = useState(true);
  const [buildCache, setBuildCache] = useState(true);
  const [loading, setLoading] = useState(true);
  const [running, setRunning] = useState(false);

  async function load() {
    setLoading(true);
    try {
      setPreview(await api<CleanPreview>("/api/clean/preview"));
    } catch (e) {
      ui.toast("err", e instanceof ApiErr ? e.message : "Error");
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
  }, []);

  const selectedBytes = preview
    ? (containers ? preview.containers.reclaimable_bytes : 0) +
      (images ? preview.images.reclaimable_bytes : 0) +
      (buildCache ? preview.build_cache.reclaimable_bytes : 0)
    : 0;

  async function runClean() {
    const ok = await ui.confirm({
      title: t.confirmCleanTitle,
      description: `${t.confirmCleanDesc} (${formatBytes(selectedBytes)})`,
      confirmLabel: t.cleanBtn,
      danger: true,
    });
    if (!ok) return;
    setRunning(true);
    try {
      const res = await api<CleanResult>("/api/clean/run", {
        method: "POST",
        body: JSON.stringify({
          containers,
          images,
          build_cache: buildCache,
        }),
      });
      ui.toast(
        "ok",
        lang === "en"
          ? `Reclaimed ${formatBytes(res.reclaimed_bytes)} (${res.containers_deleted} containers, ${res.images_deleted} images, ${res.caches_deleted} caches).`
          : `Đã giải phóng ${formatBytes(res.reclaimed_bytes)} (${res.containers_deleted} container, ${res.images_deleted} image, ${res.caches_deleted} cache).`
      );
      await load();
    } catch (e) {
      ui.toast("err", e instanceof ApiErr ? e.message : "Error");
    } finally {
      setRunning(false);
    }
  }

  return (
    <div class="max-w-2xl space-y-5">
      <div class="flex items-center justify-between gap-3">
        <div>
          <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
            <Trash2 size={16} class="text-emerald-400" /> {t.cleanTitle}
          </h2>
          <p class="text-xs text-zinc-400 mt-1">{t.cleanDesc}</p>
        </div>
        <button
          onClick={load}
          disabled={loading}
          class="p-1.5 rounded-lg border border-zinc-800 text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800/60 cursor-pointer"
          title={t.refresh}
        >
          <RefreshCw size={15} class={loading ? "animate-spin" : ""} />
        </button>
      </div>

      {preview && (
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-5 space-y-4">
          <div class="divide-y divide-zinc-800/70">
            <label class="flex items-center justify-between py-3 cursor-pointer">
              <div class="flex items-center gap-3">
                <input
                  type="checkbox"
                  checked={containers}
                  onChange={(e) => setContainers((e.target as HTMLInputElement).checked)}
                  class="accent-emerald-500 h-4 w-4"
                />
                <div>
                  <div class="text-sm font-medium text-zinc-100">{t.cleanStoppedContainers}</div>
                  <div class="text-xs text-zinc-500">
                    {Math.max(0, preview.containers.total_count - preview.containers.active_count)}{" "}
                    {t.cleanStoppedSub}
                  </div>
                </div>
              </div>
              <span class="font-mono text-sm text-zinc-200">
                {formatBytes(preview.containers.reclaimable_bytes)}
              </span>
            </label>

            <label class="flex items-center justify-between py-3 cursor-pointer">
              <div class="flex items-center gap-3">
                <input
                  type="checkbox"
                  checked={images}
                  onChange={(e) => setImages((e.target as HTMLInputElement).checked)}
                  class="accent-emerald-500 h-4 w-4"
                />
                <div>
                  <div class="text-sm font-medium text-zinc-100">{t.cleanUnusedImages}</div>
                  <div class="text-xs text-zinc-500">
                    {Math.max(0, preview.images.total_count - preview.images.active_count)}{" "}
                    {t.cleanUnusedSub}
                  </div>
                </div>
              </div>
              <span class="font-mono text-sm text-zinc-200">
                {formatBytes(preview.images.reclaimable_bytes)}
              </span>
            </label>

            <label class="flex items-center justify-between py-3 cursor-pointer">
              <div class="flex items-center gap-3">
                <input
                  type="checkbox"
                  checked={buildCache}
                  onChange={(e) => setBuildCache((e.target as HTMLInputElement).checked)}
                  class="accent-emerald-500 h-4 w-4"
                />
                <div>
                  <div class="text-sm font-medium text-zinc-100">{t.cleanBuildCache}</div>
                  <div class="text-xs text-zinc-500">
                    {preview.build_cache.total_count} {t.cleanBuildSub}
                  </div>
                </div>
              </div>
              <span class="font-mono text-sm text-zinc-200">
                {formatBytes(preview.build_cache.reclaimable_bytes)}
              </span>
            </label>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-3 border-t border-zinc-800 pt-4">
            <div class="text-xs text-zinc-400">
              {t.cleanExpected}{" "}
              <span class="text-base font-semibold text-emerald-400 font-mono">
                {formatBytes(selectedBytes)}
              </span>
            </div>
            <button
              disabled={running || selectedBytes === 0}
              onClick={runClean}
              class="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 text-xs font-medium text-white cursor-pointer"
            >
              <Trash2 size={14} />
              {running ? t.cleaning : t.cleanBtn}
            </button>
          </div>
        </div>
      )}

      {preview && preview.orphan_volumes.length > 0 && (
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/30 p-4 space-y-2.5">
          <div class="flex items-start gap-2 text-xs text-amber-300">
            <ShieldAlert size={15} class="shrink-0 mt-0.5" />
            <span>
              <strong>{preview.orphan_volumes.length}</strong> {t.orphanVolumesNote}
            </span>
          </div>
          <div class="divide-y divide-zinc-800/60 font-mono text-xs max-h-48 overflow-auto">
            {preview.orphan_volumes.map((v) => (
              <div key={v.name} class="py-1.5 flex justify-between gap-3 text-zinc-400">
                <span class="truncate text-zinc-300">{v.name}</span>
                <span class="shrink-0">{formatBytes(v.size_bytes)}</span>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
