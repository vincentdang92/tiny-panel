import { useState } from "preact/hooks";
import { Lock, Server } from "lucide-preact";
import { api, ApiErr } from "../api";

interface Props {
  onSuccess: () => void;
}

export function Login({ onSuccess }: Props) {
  const [username, setUsername] = useState("admin");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  async function submit(e: Event) {
    e.preventDefault();
    setError(null);
    setLoading(true);
    try {
      await api("/api/auth/login", {
        method: "POST",
        body: JSON.stringify({ username: username.trim(), password }),
      });
      onSuccess();
    } catch (err) {
      setError(err instanceof ApiErr ? err.message : "Không kết nối được tới TinyPanel");
    } finally {
      setLoading(false);
    }
  }

  return (
    <div class="min-h-screen flex items-center justify-center p-4 bg-zinc-950">
      <div class="w-full max-w-sm rounded-xl border border-zinc-800 bg-zinc-900/70 p-6 shadow-2xl">
        <div class="flex items-center gap-2.5 mb-6">
          <div class="h-9 w-9 rounded-lg bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400">
            <Server size={18} />
          </div>
          <div>
            <h1 class="text-base font-semibold tracking-tight text-zinc-100">TinyPanel</h1>
            <p class="text-xs text-zinc-400">Đăng nhập quản trị VPS</p>
          </div>
        </div>

        <form onSubmit={submit} class="space-y-4">
          <div>
            <label class="block text-xs font-medium text-zinc-400 mb-1.5">Tên đăng nhập</label>
            <input
              type="text"
              value={username}
              onInput={(e) => setUsername((e.target as HTMLInputElement).value)}
              autoComplete="username"
              required
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
          </div>
          <div>
            <label class="block text-xs font-medium text-zinc-400 mb-1.5">Mật khẩu</label>
            <input
              type="password"
              value={password}
              onInput={(e) => setPassword((e.target as HTMLInputElement).value)}
              autoComplete="current-password"
              autoFocus
              required
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
          </div>

          {error && (
            <div class="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
              {error}
            </div>
          )}

          <button
            type="submit"
            disabled={loading}
            class="w-full inline-flex items-center justify-center gap-2 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 px-4 py-2 text-sm font-medium text-white transition cursor-pointer"
          >
            <Lock size={15} />
            {loading ? "Đang kiểm tra…" : "Đăng nhập"}
          </button>
        </form>

        <p class="mt-5 text-[11px] text-zinc-500 leading-relaxed">
          Quên mật khẩu? Chạy trên VPS:{" "}
          <code class="text-zinc-300 bg-zinc-800/80 px-1 py-0.5 rounded">sudo tiny reset-password</code>
        </p>
      </div>
    </div>
  );
}
