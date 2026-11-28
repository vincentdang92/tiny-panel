import { useEffect, useState } from "preact/hooks";
import { FileCode2, Layers, Rocket, Terminal, X } from "lucide-preact";
import { api, ApiErr, type AppTemplate, type StackInfo } from "../api";

interface Props {
  initialStack?: StackInfo | null;
  onClose: () => void;
  onDeployed: () => void;
}

export function DeployModal({ initialStack, onClose, onDeployed }: Props) {
  const [tab, setTab] = useState<"templates" | "run" | "compose">(
    initialStack ? "compose" : "templates"
  );
  const [templates, setTemplates] = useState<AppTemplate[]>([]);
  const [name, setName] = useState(initialStack?.name ?? "");
  const [composeYml, setComposeYml] = useState(initialStack?.compose_yml ?? "");
  const [envText, setEnvText] = useState(initialStack?.env_text ?? "");
  const [runCmd, setRunCmd] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    api<AppTemplate[]>("/api/templates").then(setTemplates).catch(() => {});
  }, []);

  function pickTemplate(t: AppTemplate) {
    setName(t.id);
    setComposeYml(t.compose_yml);
    setEnvText(t.env_text);
    setErr(null);
    setTab("compose");
  }

  async function convertRun() {
    setErr(null);
    try {
      const res = await api<{ name: string; compose_yml: string }>("/api/stacks/convert-run", {
        method: "POST",
        body: JSON.stringify({ command: runCmd }),
      });
      setName(res.name);
      setComposeYml(res.compose_yml);
      setTab("compose");
    } catch (e) {
      setErr(e instanceof ApiErr ? e.message : "Không chuyển được lệnh docker run");
    }
  }

  async function deploy(e: Event) {
    e.preventDefault();
    setBusy(true);
    setErr(null);
    try {
      await api("/api/stacks", {
        method: "POST",
        body: JSON.stringify({
          name: name.trim(),
          compose_yml: composeYml,
          env_text: envText,
        }),
      });
      onDeployed();
      onClose();
    } catch (e) {
      setErr(e instanceof ApiErr ? e.message : "Deploy thất bại");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div class="w-full max-w-2xl max-h-[90vh] flex flex-col rounded-xl border border-zinc-800 bg-zinc-900 shadow-2xl">
        <div class="flex items-center justify-between px-5 py-3.5 border-b border-zinc-800">
          <div class="flex items-center gap-2 text-sm font-semibold text-zinc-100">
            <Rocket size={16} class="text-emerald-400" /> Deploy App (Docker Compose)
          </div>
          <button onClick={onClose} class="text-zinc-400 hover:text-zinc-200 cursor-pointer">
            <X size={16} />
          </button>
        </div>

        <div class="flex gap-2 px-5 pt-3 border-b border-zinc-800">
          {(
            [
              ["templates", "Template 1 click", Layers],
              ["run", "Dán docker run", Terminal],
              ["compose", "docker-compose.yml", FileCode2],
            ] as const
          ).map(([k, label, Icon]) => (
            <button
              key={k}
              onClick={() => setTab(k)}
              class={`inline-flex items-center gap-1.5 px-3 py-2 text-xs font-medium border-b-2 -mb-px transition cursor-pointer ${
                tab === k
                  ? "border-emerald-500 text-emerald-400"
                  : "border-transparent text-zinc-400 hover:text-zinc-200"
              }`}
            >
              <Icon size={13} /> {label}
            </button>
          ))}
        </div>

        <div class="p-5 overflow-auto flex-1 space-y-4">
          {err && (
            <pre class="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300 whitespace-pre-wrap font-mono">
              {err}
            </pre>
          )}

          {tab === "templates" && (
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
              {templates.map((t) => (
                <button
                  key={t.id}
                  onClick={() => pickTemplate(t)}
                  class="rounded-xl border border-zinc-800 bg-zinc-950/60 hover:border-emerald-500/50 hover:bg-zinc-900 p-4 text-left transition cursor-pointer space-y-1.5"
                >
                  <div class="flex items-center justify-between gap-2">
                    <span class="text-sm font-semibold text-zinc-100">{t.name}</span>
                    <span class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-300">
                      ~{t.ram_hint}
                    </span>
                  </div>
                  <p class="text-xs text-zinc-400 leading-relaxed">{t.description}</p>
                </button>
              ))}
            </div>
          )}

          {tab === "run" && (
            <div class="space-y-3">
              <p class="text-xs text-zinc-400">
                Dán lệnh <code class="text-zinc-200">docker run ...</code> (hỗ trợ nhiều dòng có dấu <code class="text-zinc-200">\</code>), TinyPanel sẽ chuyển thành Compose để bạn chỉnh sửa và deploy.
              </p>
              <textarea
                rows={7}
                value={runCmd}
                onInput={(e) => setRunCmd((e.target as HTMLTextAreaElement).value)}
                placeholder="docker run -d --name my-web -p 127.0.0.1:8080:80 nginx:alpine"
                class="w-full rounded-lg border border-zinc-800 bg-zinc-950 p-3 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
              />
              <button
                type="button"
                disabled={!runCmd.trim()}
                onClick={convertRun}
                class="px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 text-xs font-medium text-white cursor-pointer"
              >
                Chuyển sang Compose →
              </button>
            </div>
          )}

          {tab === "compose" && (
            <form onSubmit={deploy} class="space-y-3">
              <div>
                <label class="block text-xs text-zinc-400 mb-1">Tên stack (chữ thường, số, - hoặc _)</label>
                <input
                  type="text"
                  required
                  value={name}
                  onInput={(e) => setName((e.target as HTMLInputElement).value)}
                  placeholder="vd: web-test, n8n, blog"
                  class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-sm font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="block text-xs text-zinc-400 mb-1">compose.yml</label>
                <textarea
                  rows={10}
                  required
                  value={composeYml}
                  onInput={(e) => setComposeYml((e.target as HTMLTextAreaElement).value)}
                  class="w-full rounded-lg border border-zinc-800 bg-zinc-950 p-3 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="block text-xs text-zinc-400 mb-1">.env (tuỳ chọn)</label>
                <textarea
                  rows={3}
                  value={envText}
                  onInput={(e) => setEnvText((e.target as HTMLTextAreaElement).value)}
                  placeholder="KEY=VALUE"
                  class="w-full rounded-lg border border-zinc-800 bg-zinc-950 p-3 text-xs font-mono text-zinc-100 focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div class="flex justify-end gap-2 pt-2">
                <button
                  type="button"
                  onClick={onClose}
                  class="px-3 py-2 rounded-lg border border-zinc-700 text-xs text-zinc-300 hover:bg-zinc-800 cursor-pointer"
                >
                  Huỷ
                </button>
                <button
                  type="submit"
                  disabled={busy}
                  class="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
                >
                  <Rocket size={14} />
                  {busy ? "Đang pull & khởi chạy…" : "Deploy ngay"}
                </button>
              </div>
            </form>
          )}
        </div>
      </div>
    </div>
  );
}
