import { useState } from "preact/hooks";
import { Copy, Globe, Lock, Server, ShieldCheck, Sparkles } from "lucide-preact";
import { api, ApiErr } from "../api";
import { useT } from "../i18n";

interface Props {
  onSuccess: () => void;
  onboarding?: boolean;
  entranceUrl?: string | null;
}

export function Login({ onSuccess, onboarding = false, entranceUrl = null }: Props) {
  const { lang, t, setLang } = useT();
  const [username, setUsername] = useState("admin");
  const [password, setPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [copiedEntrance, setCopiedEntrance] = useState(false);

  async function submit(e: Event) {
    e.preventDefault();
    setError(null);
    if (onboarding && password !== confirmPassword) {
      setError(t.pwMismatch);
      return;
    }
    setLoading(true);
    try {
      if (onboarding) {
        await api("/api/auth/onboarding", {
          method: "POST",
          body: JSON.stringify({ username: username.trim(), new_password: password }),
        });
      } else {
        await api("/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ username: username.trim(), password }),
        });
      }
      onSuccess();
    } catch (err) {
      setError(err instanceof ApiErr ? err.message : t.loginErrConn);
    } finally {
      setLoading(false);
    }
  }

  return (
    <div class="min-h-screen tp-canvas relative overflow-hidden flex items-center justify-center p-4">
      <div
        class="pointer-events-none absolute -top-24 left-1/2 -translate-x-1/2 h-80 w-[34rem] rounded-full bg-emerald-500/12 blur-3xl"
        aria-hidden="true"
      />

      <div class="relative w-full max-w-sm tp-card p-7 shadow-2xl space-y-6">
        <div class="flex items-start justify-between gap-2">
          <div class="flex items-center gap-3">
            <div class="h-10 w-10 rounded-xl bg-emerald-500/15 border border-emerald-500/35 shadow-[0_0_24px_rgba(16,185,129,0.2)] flex items-center justify-center text-emerald-400">
              <Server size={19} />
            </div>
            <div>
              <h1 class="text-base font-semibold tracking-tight text-zinc-100">
                {onboarding ? t.onboardTitle : "TinyPanel"}
              </h1>
              <p class="text-xs text-zinc-400">
                {onboarding ? t.onboardSubtitle : t.loginSubtitle}
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={() => setLang(lang === "vi" ? "en" : "vi")}
            class="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg border border-zinc-800 bg-zinc-950/90 text-[11px] font-mono text-zinc-300 hover:border-zinc-700 cursor-pointer shrink-0"
          >
            <Globe size={12} /> {lang.toUpperCase()}
          </button>
        </div>

        <div class="inline-flex items-center gap-1.5 rounded-full border border-emerald-500/20 bg-emerald-500/8 px-3 py-1 text-[11px] text-emerald-300">
          <Sparkles size={12} />
          <span>Lightweight · {t.appTagline}</span>
        </div>

        {onboarding && entranceUrl && (
          <div class="rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3 space-y-1.5 text-xs">
            <div class="flex items-center gap-1.5 font-medium text-emerald-300">
              <ShieldCheck size={14} /> {t.stealthBadge}
            </div>
            <p class="text-[11px] text-emerald-100/80 leading-relaxed">{t.onboardEntranceHint}</p>
            <div class="flex items-center justify-between gap-2 rounded-lg border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 font-mono text-[11px] text-emerald-200 break-all">
              <span>{entranceUrl}</span>
              <button
                type="button"
                onClick={() => {
                  navigator.clipboard?.writeText(entranceUrl).then(
                    () => setCopiedEntrance(true),
                    () => {}
                  );
                }}
                class="inline-flex items-center gap-1 px-2 py-1 rounded bg-zinc-800 hover:bg-zinc-700 text-[10px] text-zinc-200 shrink-0 cursor-pointer"
              >
                <Copy size={11} /> {copiedEntrance ? "OK" : "Copy"}
              </button>
            </div>
          </div>
        )}

        <form onSubmit={submit} class="space-y-4">
          <div>
            <label class="block text-xs font-medium text-zinc-400 mb-1.5">{t.username}</label>
            <input
              type="text"
              value={username}
              onInput={(e) => setUsername((e.target as HTMLInputElement).value)}
              autoComplete="username"
              required
              class="w-full rounded-xl border border-zinc-800 bg-zinc-950/85 px-3.5 py-2.5 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
          </div>
          <div>
            <label class="block text-xs font-medium text-zinc-400 mb-1.5">
              {onboarding ? t.pwNew : t.password}
            </label>
            <input
              type="password"
              value={password}
              onInput={(e) => setPassword((e.target as HTMLInputElement).value)}
              autoComplete={onboarding ? "new-password" : "current-password"}
              autoFocus
              required
              minLength={onboarding ? 10 : undefined}
              class="w-full rounded-xl border border-zinc-800 bg-zinc-950/85 px-3.5 py-2.5 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
            />
          </div>

          {onboarding && (
            <div>
              <label class="block text-xs font-medium text-zinc-400 mb-1.5">
                {t.onboardConfirmPw}
              </label>
              <input
                type="password"
                value={confirmPassword}
                onInput={(e) => setConfirmPassword((e.target as HTMLInputElement).value)}
                autoComplete="new-password"
                required
                minLength={10}
                class="w-full rounded-xl border border-zinc-800 bg-zinc-950/85 px-3.5 py-2.5 text-sm text-zinc-100 focus:border-emerald-500 focus:outline-none"
              />
            </div>
          )}

          {error && (
            <div class="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2.5 text-xs text-rose-300">
              {error}
            </div>
          )}

          <button
            type="submit"
            disabled={loading}
            class="w-full inline-flex items-center justify-center gap-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 px-4 py-2.5 text-sm font-medium text-white shadow-lg shadow-emerald-950/50 transition cursor-pointer"
          >
            <Lock size={15} />
            {loading
              ? onboarding
                ? t.onboardSaving
                : t.loginChecking
              : onboarding
                ? t.onboardBtn
                : t.loginBtn}
          </button>
        </form>

        <p class="text-[11px] text-zinc-500 leading-relaxed pt-1 border-t border-zinc-800/70">
          {t.forgotPwHint}{" "}
          <code class="text-zinc-300 bg-zinc-800/80 px-1.5 py-0.5 rounded">sudo tiny reset-password</code>
        </p>
      </div>
    </div>
  );
}
