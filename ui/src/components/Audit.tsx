import { useEffect, useState } from "preact/hooks";
import { ShieldCheck } from "lucide-preact";
import { api, ApiErr, type AuditEntry, type AuditVerify } from "../api";
import { formatTime } from "../format";

export function Audit() {
  const [entries, setEntries] = useState<AuditEntry[]>([]);
  const [verify, setVerify] = useState<AuditVerify | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    api<AuditEntry[]>("/api/audit?limit=100")
      .then(setEntries)
      .catch((e) => setErr(e instanceof ApiErr ? e.message : "Không tải được nhật ký"));
  }, []);

  async function checkChain() {
    setVerify(null);
    const res = await api<AuditVerify>("/api/audit/verify");
    setVerify(res);
  }

  return (
    <div class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 class="text-sm font-semibold text-zinc-200">Nhật ký thao tác (Audit log)</h2>
          <p class="text-xs text-zinc-500">Chỉ ghi thêm (append-only) và nối chuỗi hash SHA-256.</p>
        </div>
        <button
          onClick={checkChain}
          class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-zinc-700 hover:bg-zinc-800 text-xs text-zinc-200 cursor-pointer"
        >
          <ShieldCheck size={14} class="text-emerald-400" /> Kiểm tra toàn vẹn
        </button>
      </div>

      {verify && (
        <div
          class={`rounded-lg border px-3 py-2 text-xs ${
            verify.intact
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
              : "border-rose-500/30 bg-rose-500/10 text-rose-300"
          }`}
        >
          {verify.intact
            ? `Chuỗi nhật ký nguyên vẹn (${verify.entries} bản ghi).`
            : `Phát hiện dữ liệu bị sửa tại bản ghi #${verify.broken_at}!`}
        </div>
      )}

      {err && (
        <div class="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
          {err}
        </div>
      )}

      <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 overflow-x-auto">
        <table class="w-full text-left text-xs">
          <thead class="border-b border-zinc-800 text-zinc-400 bg-zinc-900/60">
            <tr>
              <th class="py-2.5 px-4 font-medium">Thời gian</th>
              <th class="py-2.5 px-3 font-medium">Người thực hiện</th>
              <th class="py-2.5 px-3 font-medium">Hành động</th>
              <th class="py-2.5 px-3 font-medium">Đối tượng</th>
              <th class="py-2.5 px-4 font-medium">Chi tiết</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-zinc-800/70">
            {entries.map((e) => (
              <tr key={e.id} class="hover:bg-zinc-900/60">
                <td class="py-2 px-4 font-mono text-zinc-400 whitespace-nowrap">{formatTime(e.ts)}</td>
                <td class="py-2 px-3 text-zinc-200">{e.actor}</td>
                <td class="py-2 px-3 font-mono text-emerald-400">{e.action}</td>
                <td class="py-2 px-3 font-mono text-zinc-300">{e.target ?? "—"}</td>
                <td class="py-2 px-4 text-zinc-400">{e.detail ?? "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
