import { useState, type FormEvent } from "react";
import { api } from "../lib/api";
import { BrandMark } from "../components/BrandMark";

type Stage = "email" | "otp" | "reset";

export function ForgotPasswordPage() {
  const [stage, setStage] = useState<Stage>("email");
  const [email, setEmail] = useState("");
  const [otp, setOtp] = useState("");
  const [password, setPassword] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      if (stage === "email") {
        await api("/auth/forgot-password", {
          method: "POST",
          body: JSON.stringify({ email: email.trim() }),
        });
        setMessage("Kode OTP telah dikirim ke email Anda. Periksa kotak masuk.");
        setStage("otp");
      } else if (stage === "otp") {
        await api("/auth/verify-otp", {
          method: "POST",
          body: JSON.stringify({ email: email.trim(), otp: otp.trim() }),
        });
        setMessage("Kode OTP benar. Silakan buat kata sandi baru.");
        setStage("reset");
      } else {
        await api("/auth/reset-password", {
          method: "POST",
          body: JSON.stringify({
            email: email.trim(),
            otp: otp.trim(),
            password,
            password_confirmation: confirmation,
          }),
        });
        setMessage("Kata sandi berhasil direset. Silakan masuk dengan kata sandi baru.");
        setStage("email");
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "Permintaan gagal.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="auth-bg flex min-h-full flex-col">
      <main className="flex flex-1 items-center justify-center px-5 py-12">
        <div className="w-full max-w-[26rem]">
          <div className="flex items-center justify-center gap-2.5">
            <span className="logo-tile h-11 w-11 p-2">
              <BrandMark className="h-7 w-7" />
            </span>
            <span className="text-[1.35rem] font-bold tracking-tight text-ink">darkotech AI</span>
          </div>

          <div className="sheet mt-7 p-6 shadow-[0_12px_40px_rgba(37,99,235,0.1)] sm:p-7">
          <h1 className="text-center text-[1.5rem] leading-tight font-semibold text-ink">
            Lupa kata sandi
          </h1>
          <p className="mt-2 text-center text-[0.9375rem] text-muted">
            {stage === "email" && "Masukkan email akun Anda untuk menerima kode OTP."}
            {stage === "otp" && "Masukkan 6 angka kode OTP dari email Anda."}
            {stage === "reset" && "Buat kata sandi baru untuk akun Anda."}
          </p>

          <form onSubmit={submit} className="mt-8 space-y-4">
            {stage === "email" ? (
              <div>
                <label htmlFor="forgot-email" className="mb-1.5 block text-[0.8125rem] font-medium text-ink-soft">
                  Email
                </label>
                <input
                  id="forgot-email"
                  type="email"
                  required
                  autoFocus
                  value={email}
                  onChange={(event) => setEmail(event.target.value)}
                  className="field"
                  placeholder="nama@perusahaan.co.id"
                />
              </div>
            ) : (
              <>
                <div>
                  <label className="mb-1.5 block text-[0.8125rem] font-medium text-ink-soft">Email</label>
                  <input value={email} readOnly className="field" />
                </div>
                <div>
                  <label htmlFor="forgot-otp" className="mb-1.5 block text-[0.8125rem] font-medium text-ink-soft">
                    Kode OTP
                  </label>
                  <input
                    id="forgot-otp"
                    inputMode="numeric"
                    maxLength={6}
                    required
                    value={otp}
                    onChange={(event) => setOtp(event.target.value.replace(/\D/g, ""))}
                    className="field"
                    placeholder="6 angka"
                  />
                </div>
              </>
            )}

            {stage === "reset" && (
              <>
                <div>
                  <label htmlFor="forgot-password" className="mb-1.5 block text-[0.8125rem] font-medium text-ink-soft">
                    Kata sandi baru
                  </label>
                  <input
                    id="forgot-password"
                    type="password"
                    required
                    minLength={8}
                    value={password}
                    onChange={(event) => setPassword(event.target.value)}
                    className="field"
                    autoComplete="new-password"
                    placeholder="Minimal 8 karakter"
                  />
                </div>
                <div>
                  <label htmlFor="forgot-confirm" className="mb-1.5 block text-[0.8125rem] font-medium text-ink-soft">
                    Ulangi kata sandi
                  </label>
                  <input
                    id="forgot-confirm"
                    type="password"
                    required
                    minLength={8}
                    value={confirmation}
                    onChange={(event) => setConfirmation(event.target.value)}
                    className="field"
                    autoComplete="new-password"
                  />
                </div>
              </>
            )}

            {message && (
              <p className="rounded-xl bg-accent-soft px-3.5 py-2.5 text-[0.875rem] leading-snug text-ink">
                {message}
              </p>
            )}
            {error && (
              <p role="alert" className="rounded-xl bg-danger-soft px-3.5 py-2.5 text-[0.875rem] leading-snug text-danger">
                {error}
              </p>
            )}

            <button type="submit" disabled={busy} className="btn-primary w-full">
              {busy
                ? "Memproses…"
                : stage === "email"
                  ? "Kirim kode OTP"
                  : stage === "otp"
                    ? "Verifikasi kode"
                    : "Simpan kata sandi"}
            </button>
          </form>

          <p className="mt-5 text-center text-[0.8125rem] text-muted">
            <a href="/login" className="font-medium text-accent underline-offset-2 hover:text-accent-deep hover:underline">
              Kembali ke halaman masuk
            </a>
          </p>
          </div>
        </div>
      </main>
    </div>
  );
}
