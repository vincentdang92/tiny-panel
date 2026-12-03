import { useId, useState } from "preact/hooks";
import type { HistoryPoint } from "../api";
import { useT } from "../i18n";

interface Point {
  x: number;
  y: number;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

function buildSmoothPath(pts: Point[], minY: number, maxY: number): string {
  if (pts.length === 0) return "";
  if (pts.length === 1) return `M ${pts[0].x.toFixed(1)},${pts[0].y.toFixed(1)}`;
  let d = `M ${pts[0].x.toFixed(1)},${pts[0].y.toFixed(1)}`;
  for (let i = 0; i < pts.length - 1; i++) {
    const p0 = pts[i === 0 ? i : i - 1];
    const p1 = pts[i];
    const p2 = pts[i + 1];
    const p3 = pts[i + 2 < pts.length ? i + 2 : i + 1];
    const c1x = p1.x + (p2.x - p0.x) / 6;
    const c1y = clamp(p1.y + (p2.y - p0.y) / 6, minY, maxY);
    const c2x = p2.x - (p3.x - p1.x) / 6;
    const c2y = clamp(p2.y - (p3.y - p1.y) / 6, minY, maxY);
    d += ` C ${c1x.toFixed(1)},${c1y.toFixed(1)} ${c2x.toFixed(1)},${c2y.toFixed(1)} ${p2.x.toFixed(1)},${p2.y.toFixed(1)}`;
  }
  return d;
}

interface SparkProps {
  values: number[];
  max?: number;
  color?: string;
  height?: number;
}

export function Sparkline({ values, max = 100, color = "#10b981", height = 38 }: SparkProps) {
  const { t } = useT();
  const uid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const gradId = `sp-${uid}`;

  if (values.length < 2) {
    return (
      <div
        style={{ height: `${height}px` }}
        class="flex items-center text-[11px] text-zinc-600"
      >
        {t.collectingShort}
      </div>
    );
  }

  const w = 220;
  const h = height;
  const ceiling = max > 0 ? max : Math.max(1, ...values);
  const pts: Point[] = values.map((v, i) => {
    const x = (i / (values.length - 1)) * w;
    const clamped = clamp(v, 0, ceiling);
    const y = h - (clamped / ceiling) * (h - 6) - 3;
    return { x, y };
  });

  const line = buildSmoothPath(pts, 2, h - 2);
  const last = pts[pts.length - 1];
  const area = `${line} L ${w},${h} L 0,${h} Z`;

  return (
    <svg
      viewBox={`0 0 ${w} ${h}`}
      class="w-full overflow-visible"
      style={{ height: `${height}px` }}
      preserveAspectRatio="none"
    >
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color={color} stop-opacity="0.32" />
          <stop offset="100%" stop-color={color} stop-opacity="0" />
        </linearGradient>
      </defs>
      <path d={area} fill={`url(#${gradId})`} />
      <path
        d={line}
        fill="none"
        stroke={color}
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      <circle cx={last.x} cy={last.y} r="2.75" fill={color} />
    </svg>
  );
}

export function PerformanceChart({ history }: { history: HistoryPoint[] }) {
  const { t } = useT();
  const uid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const cpuGrad = `perf-cpu-${uid}`;
  const memGrad = `perf-mem-${uid}`;
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);

  if (history.length < 2) {
    return (
      <div class="h-[190px] flex items-center justify-center rounded-xl border border-dashed border-zinc-800/80 text-xs text-zinc-500">
        {t.collectingShort}
      </div>
    );
  }

  const w = 640;
  const h = 190;
  const padTop = 10;
  const padBottom = 18;
  const plotH = h - padTop - padBottom;

  const toPts = (vals: number[]): Point[] =>
    vals.map((v, i) => {
      const x = (i / (vals.length - 1)) * w;
      const y = padTop + plotH - (clamp(v, 0, 100) / 100) * plotH;
      return { x, y };
    });

  const cpuPts = toPts(history.map((p) => p.cpu_percent));
  const memPts = toPts(history.map((p) => p.mem_percent));

  const cpuLine = buildSmoothPath(cpuPts, padTop, padTop + plotH);
  const memLine = buildSmoothPath(memPts, padTop, padTop + plotH);
  const cpuArea = `${cpuLine} L ${w},${padTop + plotH} L 0,${padTop + plotH} Z`;
  const memArea = `${memLine} L ${w},${padTop + plotH} L 0,${padTop + plotH} Z`;

  const activeIdx =
    hoverIdx !== null && hoverIdx >= 0 && hoverIdx < history.length ? hoverIdx : null;
  const active = activeIdx !== null ? history[activeIdx] : null;
  const activeCpu = activeIdx !== null ? cpuPts[activeIdx] : null;
  const activeMem = activeIdx !== null ? memPts[activeIdx] : null;

  const fmtClock = (ts: number) => {
    const d = new Date(ts * 1000);
    return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  };

  return (
    <div class="relative select-none">
      {active && (
        <div class="mb-2 inline-flex flex-wrap items-center gap-3 rounded-lg border border-zinc-800 bg-zinc-950/90 px-3 py-1 text-[11px] font-mono">
          <span class="text-zinc-400">{fmtClock(active.ts)}</span>
          <span class="text-emerald-400">CPU {active.cpu_percent.toFixed(1)}%</span>
          <span class="text-sky-400">RAM {active.mem_percent.toFixed(1)}%</span>
          <span class="text-amber-400">Disk {active.disk_percent.toFixed(0)}%</span>
        </div>
      )}

      <svg
        viewBox={`0 0 ${w} ${h}`}
        class="w-full h-[190px] overflow-visible cursor-crosshair"
        onMouseMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          const ratio = clamp((e.clientX - rect.left) / rect.width, 0, 1);
          setHoverIdx(Math.round(ratio * (history.length - 1)));
        }}
        onMouseLeave={() => setHoverIdx(null)}
      >
        <defs>
          <linearGradient id={cpuGrad} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stop-color="#10b981" stop-opacity="0.28" />
            <stop offset="100%" stop-color="#10b981" stop-opacity="0" />
          </linearGradient>
          <linearGradient id={memGrad} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stop-color="#38bdf8" stop-opacity="0.24" />
            <stop offset="100%" stop-color="#38bdf8" stop-opacity="0" />
          </linearGradient>
        </defs>

        {[25, 50, 75, 100].map((pct) => {
          const y = padTop + plotH - (pct / 100) * plotH;
          return (
            <g key={pct}>
              <line
                x1="0"
                y1={y}
                x2={w}
                y2={y}
                stroke="rgba(255,255,255,0.06)"
                stroke-dasharray="3 4"
              />
              <text
                x="4"
                y={y - 3}
                fill="rgba(161,161,170,0.65)"
                font-size="9"
                font-family="monospace"
              >
                {pct}%
              </text>
            </g>
          );
        })}

        <path d={memArea} fill={`url(#${memGrad})`} />
        <path d={cpuArea} fill={`url(#${cpuGrad})`} />

        <path
          d={memLine}
          fill="none"
          stroke="#38bdf8"
          stroke-width="2"
          stroke-linecap="round"
        />
        <path
          d={cpuLine}
          fill="none"
          stroke="#10b981"
          stroke-width="2.2"
          stroke-linecap="round"
        />

        {activeCpu && activeMem && (
          <>
            <line
              x1={activeCpu.x}
              y1={padTop}
              x2={activeCpu.x}
              y2={padTop + plotH}
              stroke="rgba(255,255,255,0.22)"
              stroke-dasharray="3 3"
            />
            <circle cx={activeMem.x} cy={activeMem.y} r="4" fill="#38bdf8" stroke="#09090b" stroke-width="1.5" />
            <circle cx={activeCpu.x} cy={activeCpu.y} r="4.5" fill="#10b981" stroke="#09090b" stroke-width="1.5" />
          </>
        )}

        <text x="0" y={h - 2} fill="rgba(161,161,170,0.65)" font-size="9" font-family="monospace">
          {fmtClock(history[0].ts)}
        </text>
        <text
          x={w}
          y={h - 2}
          text-anchor="end"
          fill="rgba(161,161,170,0.65)"
          font-size="9"
          font-family="monospace"
        >
          {fmtClock(history[history.length - 1].ts)}
        </text>
      </svg>
    </div>
  );
}
