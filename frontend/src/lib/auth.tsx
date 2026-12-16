import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { api, ApiError, clearToken, getToken, setToken } from "./api";
import type { SessionUser } from "./types";

interface AuthState {
  user: SessionUser | null;
  loading: boolean;
  error: string | null;
  signIn: (email: string, password: string) => Promise<void>;
  signOut: () => void;
}

const AuthContext = createContext<AuthState | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [user, setUser] = useState<SessionUser | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;

    async function boot() {
      // Token SSO dari ERP ditukar sekali pakai sebelum profil dimuat.
      const params = new URLSearchParams(window.location.search);
      const ssoToken = params.get("token");
      if (window.location.pathname.endsWith("/auth/sso") && ssoToken) {
        try {
          const response = await fetch(`/api/auth/sso?token=${encodeURIComponent(ssoToken)}`);
          if (!response.ok) {
            const body = await response.json().catch(() => null);
            throw new Error(
              typeof body?.error === "string" ? body.error : "Token SSO tidak valid atau kadaluarsa.",
            );
          }
          const data = (await response.json()) as { token: string; user: SessionUser };
          if (cancelled) return;
          setToken(data.token);
          setUser(data.user);
          if (window.parent !== window) {
            window.parent.postMessage({ type: "darkoai-sso-token", token: data.token }, "*");
          }
          window.history.replaceState({}, "", "/");
        } catch (err) {
          if (!cancelled) {
            setError(err instanceof Error ? err.message : "Token SSO tidak valid.");
            window.history.replaceState({}, "", "/login");
          }
        } finally {
          if (!cancelled) setLoading(false);
        }
        return;
      }

      const stored = getToken();
      if (!stored) {
        if (!cancelled) setLoading(false);
        return;
      }

      api<SessionUser>("/auth/me")
        .then((profile) => {
          if (!cancelled) setUser(profile);
        })
        .catch(() => {
          if (!cancelled) {
            clearToken();
            setUser(null);
          }
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }

    void boot();
    return () => {
      cancelled = true;
    };
  }, []);

  const signIn = useCallback(async (email: string, password: string) => {
    setError(null);
    try {
      const response = await api<{ token: string; user: SessionUser }>("/auth/login", {
        method: "POST",
        body: JSON.stringify({ email, password }),
      });
      setToken(response.token);
      setUser(response.user);
      // Di dalam iframe ERP, kirim token ke jendela induk agar tetap tersimpan.
      if (window.parent !== window) {
        window.parent.postMessage({ type: "darkoai-sso-token", token: response.token }, "*");
      }
    } catch (err) {
      const message =
        err instanceof ApiError ? err.message : "Tidak bisa menghubungi server. Coba lagi.";
      setError(message);
      throw new Error(message);
    }
  }, []);

  const signOut = useCallback(() => {
    void fetch("/api/auth/logout", { method: "POST" }).catch(() => undefined);
    clearToken();
    setUser(null);
  }, []);

  const value = useMemo<AuthState>(
    () => ({ user, loading, error, signIn, signOut }),
    [user, loading, error, signIn, signOut],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthState {
  const context = useContext(AuthContext);
  if (!context) throw new Error("useAuth harus dipakai di dalam AuthProvider");
  return context;
}
