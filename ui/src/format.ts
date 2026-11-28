export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  if (bytes < 1024) return `${bytes} B`;
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(1)} ${units[i]}`;
}

export function formatBps(bps: number): string {
  return `${formatBytes(bps)}/s`;
}

export function formatDurationVi(secs: number): string {
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  if (d > 0) return `${d} ngày ${h} giờ`;
  if (h > 0) return `${h} giờ ${m} phút`;
  if (m > 0) return `${m} phút`;
  return `${secs} giây`;
}

export function formatTime(unixSecs: number): string {
  if (!unixSecs) return "—";
  return new Date(unixSecs * 1000).toLocaleString("vi-VN", {
    hour12: false,
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export function percent(used: number, total: number): number {
  if (total <= 0) return 0;
  return Math.min(100, Math.max(0, (used / total) * 100));
}

export function stateBadge(state: string): { label: string; cls: string } {
  switch (state) {
    case "running":
      return { label: "Đang chạy", cls: "bg-emerald-500/15 text-emerald-400 border-emerald-500/30" };
    case "restarting":
      return { label: "Đang khởi động lại", cls: "bg-amber-500/15 text-amber-400 border-amber-500/30" };
    case "paused":
      return { label: "Tạm dừng", cls: "bg-sky-500/15 text-sky-400 border-sky-500/30" };
    case "exited":
      return { label: "Đã dừng", cls: "bg-zinc-800 text-zinc-400 border-zinc-700" };
    case "dead":
      return { label: "Chết", cls: "bg-rose-500/15 text-rose-400 border-rose-500/30" };
    default:
      return { label: state || "Không rõ", cls: "bg-zinc-800 text-zinc-400 border-zinc-700" };
  }
}
