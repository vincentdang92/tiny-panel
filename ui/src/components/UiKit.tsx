import { createContext } from "preact";
import { useContext, useEffect } from "preact/hooks";
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from "lucide-preact";
import { useT } from "../i18n";

export interface ConfirmOptions {
  title: string;
  description: string;
  confirmLabel?: string;
  danger?: boolean;
}

export interface UiApi {
  confirm: (opts: ConfirmOptions) => Promise<boolean>;
  toast: (kind: "ok" | "err" | "info", text: string) => void;
}

export const UiContext = createContext<UiApi>({
  confirm: async () => false,
  toast: () => {},
});

export function useUi() {
  return useContext(UiContext);
}

export function ConfirmDialog({
  options,
  onConfirm,
  onCancel,
}: {
  options: ConfirmOptions;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useT();

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCancel();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onCancel]);

  return (
    <div
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-xs p-4"
      onClick={(e) => {
        if (e.target === e.currentTarget) onCancel();
      }}
    >
      <div class="w-full max-w-sm rounded-xl border border-zinc-800 bg-zinc-900 p-5 shadow-2xl space-y-4">
        <div class="flex items-start gap-3">
          <div
            class={`h-9 w-9 rounded-lg flex items-center justify-center shrink-0 ${
              options.danger
                ? "bg-rose-500/15 text-rose-400 border border-rose-500/30"
                : "bg-amber-500/15 text-amber-400 border border-amber-500/30"
            }`}
          >
            <AlertTriangle size={18} />
          </div>
          <div class="space-y-1 min-w-0">
            <h3 class="text-sm font-semibold text-zinc-100">{options.title}</h3>
            <p class="text-xs text-zinc-400 leading-relaxed">{options.description}</p>
          </div>
        </div>
        <div class="flex justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={onCancel}
            class="px-3.5 py-1.5 rounded-lg border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
          >
            {t.cancel}
          </button>
          <button
            type="button"
            onClick={onConfirm}
            class={`px-3.5 py-1.5 rounded-lg text-xs font-medium text-white cursor-pointer ${
              options.danger
                ? "bg-rose-600 hover:bg-rose-500"
                : "bg-emerald-600 hover:bg-emerald-500"
            }`}
          >
            {options.confirmLabel ?? t.confirm}
          </button>
        </div>
      </div>
    </div>
  );
}

export interface ToastItem {
  id: number;
  kind: "ok" | "err" | "info";
  text: string;
}

export function ToastStack({
  items,
  onDismiss,
}: {
  items: ToastItem[];
  onDismiss: (id: number) => void;
}) {
  if (items.length === 0) return null;
  return (
    <div class="fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-sm w-[calc(100vw-2rem)]">
      {items.map((item) => (
        <div
          key={item.id}
          class={`flex items-start gap-2.5 rounded-xl border px-3.5 py-2.5 text-xs shadow-xl backdrop-blur ${
            item.kind === "ok"
              ? "border-emerald-500/30 bg-zinc-900/95 text-emerald-300"
              : item.kind === "err"
                ? "border-rose-500/30 bg-zinc-900/95 text-rose-300"
                : "border-zinc-700 bg-zinc-900/95 text-zinc-200"
          }`}
        >
          {item.kind === "ok" ? (
            <CheckCircle2 size={15} class="shrink-0 mt-0.5 text-emerald-400" />
          ) : item.kind === "err" ? (
            <XCircle size={15} class="shrink-0 mt-0.5 text-rose-400" />
          ) : (
            <Info size={15} class="shrink-0 mt-0.5 text-sky-400" />
          )}
          <span class="flex-1 leading-relaxed">{item.text}</span>
          <button
            onClick={() => onDismiss(item.id)}
            class="text-zinc-500 hover:text-zinc-200 cursor-pointer shrink-0"
          >
            <X size={13} />
          </button>
        </div>
      ))}
    </div>
  );
}
