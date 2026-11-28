import { useEffect, useState } from "preact/hooks";
import { ExternalLink, Globe, Plus, ShieldCheck, Trash2 } from "lucide-preact";
import { api, ApiErr, type ContainerView, type DomainRecord, type DomainsResponse } from "../api";

interface Props {
  containers: ContainerView[];
}

export function Domains({ containers }: Props) {
  const [data, setData] = useState<DomainsResponse | null>(null);
  const [domain, setDomain] = useState("");
  const [container, setContainer] = useState("");
  const [port, setPort] = useState("3000");
  const [force, setForce] = useState(false);
  const [saving, setSaving] = useState(false);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const load = () => {
    api<DomainsResponse>("/api/domains")
      .then(setData)
      .catch((e) => setMsg({ kind: "err", text: e instanceof ApiErr ? e.message : "Không tải được danh sách domain" }));
  };

  useEffect(load, []);

  useEffect(() => {
    if (!container && containers.length > 0) {
      const running = containers.find((c) => c.state === "running") ?? containers[0];
      setContainer(running.name);
    }
  }, [containers, container]);

  async function add(e: Event) {
    e.preventDefault();
    setSaving(true);
    setMsg(null);
    try {
      const rec = await api<DomainRecord>("/api/domains", {
        method: "POST",
        body: JSON.stringify({
          domain: domain.trim(),
          container: container.trim(),
          port: Number(port),
          force,
        }),
      });
      setDomain("");
      setMsg({ kind: "ok", text: `Đã gắn https://${rec.domain} -> ${rec.container_name}:${rec.container_port}` });
      load();
    } catch (err) {
      setMsg({ kind: "err", text: err instanceof ApiErr ? err.message : "Gắn domain thất bại" });
    } finally {
      setSaving(false);
    }
  }

  async function remove(d: string) {
    if (!confirm(`Gỡ domain "${d}"?`)) return;
    setMsg(null);
    try {
      await api(`/api/domains/${encodeURIComponent(d)}`, { method: "DELETE" });
      setMsg({ kind: "ok", text: `Đã gỡ domain ${d}.` });
      load();
    } catch (err) {
      setMsg({ kind: "err", text: err instanceof ApiErr ? err.message : "Gỡ domain thất bại" });
    }
  }

  if (data && data.mode !== "standalone") {
    return (
      <div class="max-w-xl rounded-xl border border-zinc-800 bg-zinc-900/50 p-6 space-y-2">
        <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
          <Globe size={16} class="text-zinc-400" /> Domain &amp; SSL (chế độ Sidecar)
        </h2>
        <p class="text-xs text-zinc-400 leading-relaxed">
          TinyPanel đang chạy ở chế độ <strong>Sidecar</strong> (phát hiện VPS đã có Nginx/Caddy hoặc panel khác),
          nên tính năng gắn domain ở cổng 80/443 được tắt để tránh xung đột.
        </p>
        <p class="text-xs text-zinc-500">
          Nếu đây là VPS trắng muốn dùng Caddy tự động SSL của TinyPanel, chạy lại service với{" "}
          <code class="text-zinc-300 bg-zinc-800 px-1 py-0.5 rounded">--mode standalone</code>.
        </p>
      </div>
    );
  }

  return (
    <div class="max-w-3xl space-y-5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="text-base font-semibold text-zinc-100 flex items-center gap-2">
            <Globe size={16} class="text-emerald-400" /> Domain &amp; SSL tự động (Caddy)
          </h2>
          <p class="text-xs text-zinc-400 mt-1">
            Trỏ DNS bản ghi A về IP VPS rồi gắn vào container. Chứng chỉ Let&apos;s Encrypt tự cấp và gia hạn.
          </p>
        </div>
        {data && (
          <span
            class={`inline-flex items-center gap-1.5 text-xs px-2.5 py-1 rounded-full border ${
              data.caddy_running
                ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                : "border-rose-500/30 bg-rose-500/10 text-rose-300"
            }`}
          >
            <ShieldCheck size={13} />
            {data.caddy_running ? "Caddy đang chạy" : "Caddy chưa chạy"}
          </span>
        )}
      </div>

      <form onSubmit={add} class="rounded-xl border border-zinc-800 bg-zinc-900/50 p-4 space-y-3">
        <div class="grid grid-cols-1 sm:grid-cols-12 gap-3">
          <div class="sm:col-span-5">
            <label class="block text-xs text-zinc-400 mb-1">Tên miền</label>
            <input
              type="text"
              required
              placeholder="app.example.com"
              value={domain}
              onInput={(e) => setDomain((e.target as HTMLInputElement).value)}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-sm text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
            />
          </div>
          <div class="sm:col-span-5">
            <label class="block text-xs text-zinc-400 mb-1">Container</label>
            <select
              value={container}
              onChange={(e) => setContainer((e.target as HTMLSelectElement).value)}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            >
              {containers.map((c) => (
                <option key={c.id} value={c.name}>
                  {c.name} ({c.state})
                </option>
              ))}
            </select>
          </div>
          <div class="sm:col-span-2">
            <label class="block text-xs text-zinc-400 mb-1">Port trong</label>
            <input
              type="number"
              min={1}
              max={65535}
              required
              value={port}
              onInput={(e) => setPort((e.target as HTMLInputElement).value)}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 text-sm text-zinc-100 font-mono focus:border-emerald-500 focus:outline-none"
            />
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3 pt-1">
          <label class="inline-flex items-center gap-2 text-xs text-zinc-400 cursor-pointer">
            <input
              type="checkbox"
              checked={force}
              onChange={(e) => setForce((e.target as HTMLInputElement).checked)}
              class="accent-emerald-500"
            />
            Bỏ qua kiểm tra IP (bật nếu đang dùng Cloudflare Proxy)
          </label>
          <button
            type="submit"
            disabled={saving || !container}
            class="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white cursor-pointer"
          >
            <Plus size={14} />
            {saving ? "Đang gắn…" : "Gắn domain + SSL"}
          </button>
        </div>
      </form>

      {msg && (
        <div
          class={`rounded-lg border px-3 py-2 text-xs ${
            msg.kind === "ok"
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
              : "border-rose-500/30 bg-rose-500/10 text-rose-300"
          }`}
        >
          {msg.text}
        </div>
      )}

      <div class="rounded-xl border border-zinc-800 bg-zinc-900/40 overflow-hidden">
        {!data || data.domains.length === 0 ? (
          <div class="p-6 text-center text-xs text-zinc-500">Chưa có domain nào được gắn.</div>
        ) : (
          <table class="w-full text-left text-xs">
            <thead class="border-b border-zinc-800 text-zinc-400 bg-zinc-900/60">
              <tr>
                <th class="py-2.5 px-4 font-medium">Domain</th>
                <th class="py-2.5 px-3 font-medium">Đích</th>
                <th class="py-2.5 px-4 font-medium text-right">Xoá</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-zinc-800/70">
              {data.domains.map((d) => (
                <tr key={d.domain} class="hover:bg-zinc-900/60">
                  <td class="py-2.5 px-4">
                    <a
                      href={`https://${d.domain}`}
                      target="_blank"
                      rel="noreferrer"
                      class="inline-flex items-center gap-1.5 font-mono text-emerald-400 hover:underline"
                    >
                      https://{d.domain}
                      <ExternalLink size={12} />
                    </a>
                  </td>
                  <td class="py-2.5 px-3 font-mono text-zinc-300">
                    {d.container_name}:{d.container_port}
                  </td>
                  <td class="py-2.5 px-4 text-right">
                    <button
                      onClick={() => remove(d.domain)}
                      class="p-1.5 rounded text-rose-400 hover:bg-rose-500/15 cursor-pointer"
                      title="Gỡ domain"
                    >
                      <Trash2 size={14} />
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </div>
  );
}
