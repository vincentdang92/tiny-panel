import { useEffect, useState } from "preact/hooks";
import { RefreshCw, ShieldAlert, Trash2 } from "lucide-preact";
import { api, ApiErr, type CleanPreview, type CleanResult } from "../api";
import { formatBytes } from "../format";

export function Clean() {
  const [preview, setPreview] = useState<CleanPreview | null>(null);
  const [containers, setContainers] = useState(true);
  const [images, setImages] = useState(true);
  const [buildCache, setBuildCache] = useState(true);
  const [loading, setLoading] = useState(true);
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<CleanResult | null>(null);
  const [err, setErr] = useState<string | null>(null);

  async function load() {
    setLoading(true);
    setErr(null);
    try {
      setPreview(await api<CleanPreview>("/api/clean/preview"));
    } catch (e) {
      setErr(e instanceof ApiErr ? e.message : "Không đọc được dung lượng Docker");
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
    if (!confirm(`Dọn các mục đã chọn (dự kiến giải phóng ${formatBytes(selectedBytes)})?`)) return;
    setRunning(true);
    setErr(null);
    setResult(null);
    try {
      const res = await api<CleanResult>("/api/clean/run", {
        method: "POST",
        body: JSON.stringify({
          containers,
          images,
          build_cache: buildCache,
        }),
      });
      setResult(res);
      await load();
    } catch (e) {
      setErr(e instanceof ApiErr ? e.message : "Dọn dẹp thất bại");
    } finally {
      setRunning(false);
    }
  }

  return (
    <div class="max-w-2xl space-y-5">
      <div class="flex items-center justify-between gap-3">
        <div>
          <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
            <Trash2 size={16} class="text-emerald-400" /> Dọn ổ đĩa Docker
          </h2>
          <p class="text-xs text-zinc-400 mt-1">
            Xem trước dung lượng sẽ giải phóng trước khi xoá. Không bao giờ tự xoá volume dữ liệu.
          </p>
        </div>
        <button
          onClick={load}
          disabled={loading}
          class="p-1.5 rounded-lg border border-zinc-800 text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800/60 cursor-pointer"
          title="Quét lại"
        >
          <RefreshCw size={15} class={loading ? "animate-spin" : ""} />
        </button>
      </div>

      {err && (
        <div class="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2.5 text-xs text-amber-300">
          {err}
        </div>
      )}

      {result && (
        <div class="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2.5 text-xs text-emerald-300">
          ✅ Đã giải phóng <strong>{formatBytes(result.reclaimed_bytes)}</strong> (xoá{" "}
          {result.containers_deleted} container, {result.images_deleted} image,{" "}
          {result.caches_deleted} build cache).
        </div>
      )}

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
                  <div class="text-sm font-medium text-zinc-100">Container đã dừng</div>
                  <div class="text-xs text-zinc-500">
                    {Math.max(0, preview.containers.total_count - preview.containers.active_count)}{" "}
                    container không chạy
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
                  <div class="text-sm font-medium text-zinc-100">Image không dùng</div>
                  <div class="text-xs text-zinc-500">
                    {Math.max(0, preview.images.total_count - preview.images.active_count)} image
                    không gắn với container nào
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
                  <div class="text-sm font-medium text-zinc-100">Build cache</div>
                  <div class="text-xs text-zinc-500">
                    {preview.build_cache.total_count} mục cache build Docker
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
              Dự kiến giải phóng:{" "}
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
              {running ? "Đang dọn…" : "Dọn ngay"}
            </button>
          </div>
        </div>
      )}

      {preview && preview.orphan_volumes.length > 0 && (
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/30 p-4 space-y-2.5">
          <div class="flex items-start gap-2 text-xs text-amber-300">
            <ShieldAlert size={15} class="shrink-0 mt-0.5" />
            <span>
              Có <strong>{preview.orphan_volumes.length} volume</strong> không gắn container nào
              (TinyPanel chỉ liệt kê, <strong>không tự xoá</strong> để tránh mất dữ liệu database):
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
