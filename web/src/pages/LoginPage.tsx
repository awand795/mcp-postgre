import { useState, type FormEvent } from "react";
import { useAuth } from "../lib/auth";

/**
 * Tanda merek: satu garis yang naik lalu mendatar — pertanyaan yang berakhir
 * pada angka. Dipakai hemat, hanya di halaman masuk dan kepala percakapan.
 */
export function BrandMark({ className = "h-6 w-6" }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="none" aria-hidden="true" className={className}>
      <path
        d="M3 19.5 9.2 11l4.1 4.6L21 4.5"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="9.2" cy="11" r="1.9" fill="currentColor" />
    </svg>
  );
}

export function LoginPage() {
  const { signIn, error } = useAuth();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [submitting, setSubmitting] = useState(false);

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (submitting) return;
    setSubmitting(true);
    try {
      await signIn(email, password);
    } catch {
      // pesan kegagalan sudah disiapkan oleh auth.error
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="flex min-h-full flex-col bg-canvas">
      <main className="flex flex-1 items-center justify-center px-5 py-12">
        <div className="w-full max-w-[26rem]">
          <div className="flex items-center justify-center gap-2 text-accent">
            <BrandMark className="h-7 w-7" />
            <span className="text-[1.35rem] font-bold tracking-tight text-ink">DarkoAI</span>
          </div>

          <h1 className="mt-8 text-center text-[1.6rem] leading-tight font-semibold text-ink">
            Selamat datang kembali
          </h1>
          <p className="mt-2 text-center text-[0.9375rem] text-muted">
            Masuk untuk bertanya tentang data Anda.
          </p>

          <form onSubmit={handleSubmit} className="mt-8 space-y-4">
            <div>
              <label htmlFor="email" className="mb-1.5 block text-[0.8125rem] font-medium text-ink-soft">
                Email
              </label>
              <input
                id="email"
                name="email"
                type="email"
                autoComplete="username"
                required
                autoFocus
                value={email}
                onChange={(event) => setEmail(event.target.value)}
                className="field"
                placeholder="nama@perusahaan.co.id"
              />
            </div>

            <div>
              <div className="mb-1.5 flex items-baseline justify-between">
                <label htmlFor="password" className="text-[0.8125rem] font-medium text-ink-soft">
                  Kata sandi
                </label>
                <a
                  href="/forgot-password"
                  className="text-[0.8125rem] text-muted underline-offset-2 hover:text-accent hover:underline"
                >
                  Lupa?
                </a>
              </div>
              <input
                id="password"
                name="password"
                type="password"
                autoComplete="current-password"
                required
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                className="field"
                placeholder="••••••••"
              />
            </div>

            {error && (
              <p
                role="alert"
                className="rounded-xl bg-danger-soft px-3.5 py-2.5 text-[0.875rem] leading-snug text-danger"
              >
                {error}
              </p>
            )}

            <button type="submit" disabled={submitting} className="btn-primary w-full">
              {submitting ? "Memeriksa…" : "Masuk"}
            </button>
          </form>

          <p className="mt-6 text-center text-[0.8125rem] leading-relaxed text-faint">
            Belum punya akun? Hubungi admin perusahaan Anda.
          </p>
        </div>
      </main>
    </div>
  );
}
