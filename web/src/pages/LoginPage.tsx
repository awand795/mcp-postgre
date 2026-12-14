import { useState, type FormEvent } from "react";
import { useAuth } from "../lib/auth";

export function LoginPage() {
  const { signIn, error } = useAuth();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    setLocalError(null);
    setSubmitting(true);
    try {
      await signIn(email, password);
    } catch {
      // pesan sudah diteruskan lewat auth.error
    } finally {
      setSubmitting(false);
    }
  }

  const message = localError ?? error;

  return (
    <div className="grid min-h-full lg:grid-cols-[1.05fr_1fr]">
      {/* Kolom kiri: pernyataan, bukan ilustrasi SaaS. */}
      <aside className="relative hidden flex-col justify-between bg-ink px-12 py-10 text-mist lg:flex">
        <div className="flex items-baseline gap-3">
          <span className="font-display text-lg font-700 tracking-tight text-white">DarkoAI</span>
          <span className="font-mono text-[11px] tracking-[0.18em] text-neutral-500 uppercase">
            ruang analis
          </span>
        </div>

        <div className="max-w-md">
          <p className="font-mono text-[11px] tracking-[0.18em] text-brass uppercase">
            Basis data operasional
          </p>
          <h1 className="mt-4 font-display text-[clamp(2rem,3.4vw,2.9rem)] leading-[1.08] font-600 text-white">
            Pertanyaan Anda diterjemahkan menjadi query, bukan tebakan.
          </h1>
          <p className="mt-5 max-w-sm text-[15px] leading-relaxed text-neutral-400">
            Setiap angka yang muncul membawa jejak: tabel mana yang dibaca, SQL apa yang
            dijalankan, dan berapa baris yang dikembalikan.
          </p>
        </div>

        <dl className="grid grid-cols-3 gap-6 border-t border-ink-line pt-6 font-mono text-[11px]">
          <div>
            <dt className="tracking-[0.14em] text-neutral-500 uppercase">Langkah</dt>
            <dd className="mt-1 text-sm text-mist">Skema → SQL → Bukti</dd>
          </div>
          <div>
            <dt className="tracking-[0.14em] text-neutral-500 uppercase">Akses</dt>
            <dd className="mt-1 text-sm text-mist">Per peran</dd>
          </div>
          <div>
            <dt className="tracking-[0.14em] text-neutral-500 uppercase">SQL</dt>
            <dd className="mt-1 text-sm text-mist">Baca saja</dd>
          </div>
        </dl>
      </aside>

      {/* Kolom kanan: formulir. */}
      <main className="flex items-center justify-center bg-mist px-6 py-14">
        <div className="w-full max-w-sm">
          <div className="lg:hidden">
            <span className="font-display text-lg font-700 tracking-tight">DarkoAI</span>
          </div>

          <h2 className="mt-6 font-display text-2xl font-600 tracking-tight lg:mt-0">
            Masuk ke ruang kerja
          </h2>
          <p className="mt-2 text-sm text-neutral-600">
            Gunakan akun yang diberikan administrator.
          </p>

          <form onSubmit={handleSubmit} className="mt-8 space-y-5" noValidate>
            <div>
              <label
                htmlFor="email"
                className="eyebrow block"
              >
                Email
              </label>
              <input
                id="email"
                type="email"
                autoComplete="username"
                required
                value={email}
                onChange={(event) => setEmail(event.target.value)}
                className="mt-2 w-full border border-mist-deep bg-white px-3 py-2.5 text-sm outline-none transition-colors focus:border-steel"
                placeholder="nama@perusahaan.co.id"
              />
            </div>

            <div>
              <label htmlFor="password" className="eyebrow block">
                Password
              </label>
              <input
                id="password"
                type="password"
                autoComplete="current-password"
                required
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                className="mt-2 w-full border border-mist-deep bg-white px-3 py-2.5 text-sm outline-none transition-colors focus:border-steel"
                placeholder="••••••••"
              />
            </div>

            {message && (
              <p
                role="alert"
                className="border-l-2 border-signal bg-signal/5 px-3 py-2 text-sm text-signal"
              >
                {message}
              </p>
            )}

            <button
              type="submit"
              disabled={submitting}
              className="w-full bg-ink px-4 py-2.5 font-medium text-white transition-colors hover:bg-ink-soft disabled:cursor-not-allowed disabled:opacity-60"
            >
              {submitting ? "Memeriksa akun…" : "Masuk"}
            </button>
          </form>

          <p className="mt-6 text-xs leading-relaxed text-neutral-500">
            Lupa password? Hubungi administrator sistem untuk penyetelan ulang.
          </p>
        </div>
      </main>
    </div>
  );
}
