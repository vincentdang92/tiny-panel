import { useT } from "../i18n";

interface Props {
  values: number[];
  max?: number;
  color?: string;
  height?: number;
}

export function Sparkline({ values, max = 100, color = "#10b981", height = 36 }: Props) {
  const { t } = useT();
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
  const w = 200;
  const h = height;
  const ceiling = max > 0 ? max : Math.max(1, ...values);
  const pts = values.map((v, i) => {
    const x = (i / (values.length - 1)) * w;
    const clamped = Math.min(ceiling, Math.max(0, v));
    const y = h - (clamped / ceiling) * (h - 4) - 2;
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const line = `M ${pts.join(" L ")}`;
  const area = `${line} L ${w},${h} L 0,${h} Z`;

  return (
    <svg viewBox={`0 0 ${w} ${h}`} class="w-full overflow-visible" style={{ height: `${height}px` }} preserveAspectRatio="none">
      <path d={area} fill={color} fill-opacity="0.14" />
      <path d={line} fill="none" stroke={color} stroke-width="1.75" stroke-linejoin="round" />
    </svg>
  );
}
