import { useState, type FormEvent } from "react";
import { BrandMark } from "../components/BrandMark";
import { useAuth } from "../lib/auth";

export function LoginPage() {
  const { signIn, error } = useAuth();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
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
    <div className="auth-bg flex min-h-full flex-col">
      <main className="flex flex-1 items-center justify-center px-5 py-10 sm:px-8">
        <div className="w-full max-w-[27rem]">
          <div className="flex items-center justify-center gap-2.5">
            <BrandMark className="h-11 w-11" />
            <span className="text-[1.5rem] font-bold tracking-tight text-ink">darkotech AI</span>
          </div>

          <div className="mt-7 rounded-2xl border border-line bg-surface p-6 shadow-[0_1px_3px_rgba(15,23,42,0.06)] sm:p-8">
            <h1 className="text-center text-[1.6rem] leading-tight font-bold tracking-tight text-ink">
              Selamat datang kembali
            </h1>
            <p className="mt-2 text-center text-[0.9375rem] leading-relaxed text-muted">
              Masuk untuk bertanya tentang data Anda.
            </p>

            <form onSubmit={handleSubmit} className="mt-7 space-y-4">
              <div>
                <label
                  htmlFor="email"
                  className="mb-1.5 block text-[0.8125rem] font-semibold text-ink-soft"
                >
                  Email
                </label>
                <div className="relative">
                  <span
                    className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-faint"
                    aria-hidden="true"
                  >
                    <svg viewBox="0 0 20 20" fill="none" className="h-4 w-4">
                      <rect
                        x="2.8"
                        y="4.5"
                        width="14.4"
                        height="11"
                        rx="2"
                        stroke="currentColor"
                        strokeWidth="1.4"
                      />
                      <path
                        d="m3.5 6 6.5 5 6.5-5"
                        stroke="currentColor"
                        strokeWidth="1.4"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                      />
                    </svg>
                  </span>
                  <input
                    id="email"
                    name="email"
                    type="email"
                    autoComplete="username"
                    required
                    autoFocus
                    value={email}
                    onChange={(event) => setEmail(event.target.value)}
                    className="field h-11 pl-10"
                    placeholder="nama@perusahaan.co.id"
                  />
                </div>
              </div>

              <div>
                <div className="mb-1.5 flex items-baseline justify-between">
                  <label
                    htmlFor="password"
                    className="text-[0.8125rem] font-semibold text-ink-soft"
                  >
                    Kata sandi
                  </label>
                  <a
                    href="/forgot-password"
                    className="text-[0.8125rem] font-medium text-accent transition-colors hover:text-accent-deep"
                  >
                    Lupa kata sandi?
                  </a>
                </div>
                <div className="relative">
                  <span
                    className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-faint"
                    aria-hidden="true"
                  >
                    <svg viewBox="0 0 20 20" fill="none" className="h-4 w-4">
                      <rect
                        x="4"
                        y="8.5"
                        width="12"
                        height="8"
                        rx="2"
                        stroke="currentColor"
                        strokeWidth="1.4"
                      />
                      <path
                        d="M6.8 8.5V6.6a3.2 3.2 0 0 1 6.4 0v1.9"
                        stroke="currentColor"
                        strokeWidth="1.4"
                        strokeLinecap="round"
                      />
                    </svg>
                  </span>
                  <input
                    id="password"
                    name="password"
                    type={showPassword ? "text" : "password"}
                    autoComplete="current-password"
                    required
                    value={password}
                    onChange={(event) => setPassword(event.target.value)}
                    className="field h-11 pr-11 pl-10"
                    placeholder="••••••••"
                  />
                  <button
                    type="button"
                    onClick={() => setShowPassword((value) => !value)}
                    aria-label={showPassword ? "Sembunyikan kata sandi" : "Tampilkan kata sandi"}
                    title={showPassword ? "Sembunyikan kata sandi" : "Tampilkan kata sandi"}
                    className="absolute top-1/2 right-1.5 -translate-y-1/2 rounded-lg p-2 text-faint transition-colors hover:text-ink"
                  >
                    {showPassword ? (
                      <svg viewBox="0 0 20 20" fill="none" aria-hidden="true" className="h-4 w-4">
                        <path
                          d="M3 3l14 14M8.3 8.4a2.2 2.2 0 0 0 3.2 3.1M5.6 5.9C4 7 2.9 8.7 2.5 10c1.1 3 4 5 7.5 5 1.1 0 2.2-.2 3.2-.6M8.4 5.1c.5-.1 1-.1 1.6-.1 3.5 0 6.4 2 7.5 5-.4 1-.9 1.9-1.7 2.7"
                          stroke="currentColor"
                          strokeWidth="1.4"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        />
                      </svg>
                    ) : (
                      <svg viewBox="0 0 20 20" fill="none" aria-hidden="true" className="h-4 w-4">
                        <path
                          d="M2.5 10c1.1-3 4-5 7.5-5s6.4 2 7.5 5c-1.1 3-4 5-7.5 5s-6.4-2-7.5-5Z"
                          stroke="currentColor"
                          strokeWidth="1.4"
                          strokeLinejoin="round"
                        />
                        <circle cx="10" cy="10" r="2.2" stroke="currentColor" strokeWidth="1.4" />
                      </svg>
                    )}
                  </button>
                </div>
              </div>

              {error && (
                <p
                  role="alert"
                  className="flex items-start gap-2 rounded-xl bg-danger-soft px-3.5 py-2.5 text-[0.875rem] leading-snug text-danger"
                >
                  <svg
                    viewBox="0 0 16 16"
                    fill="none"
                    aria-hidden="true"
                    className="mt-0.5 h-4 w-4 shrink-0"
                  >
                    <circle cx="8" cy="8" r="6" stroke="currentColor" strokeWidth="1.4" />
                    <path
                      d="M8 4.8v3.6M8 11.1v.1"
                      stroke="currentColor"
                      strokeWidth="1.6"
                      strokeLinecap="round"
                    />
                  </svg>
                  <span>{error}</span>
                </p>
              )}

              <button type="submit" disabled={submitting} className="btn-primary h-11 w-full">
                {submitting ? (
                  <>
                    <span
                      className="h-4 w-4 animate-spin rounded-full border-2 border-white/40 border-t-white"
                      aria-hidden="true"
                    />
                    Memeriksa…
                  </>
                ) : (
                  "Masuk"
                )}
              </button>
            </form>

            <div className="mt-6 border-t border-line-soft pt-5">
              <p className="text-center text-[0.8125rem] leading-relaxed text-muted">
                Belum punya akun? Hubungi admin perusahaan Anda.
              </p>
            </div>
          </div>

          <p className="mt-6 text-center text-[0.75rem] text-faint">
            darkotech AI · Asisten data ERP
          </p>
        </div>
      </main>
    </div>
  );
}
