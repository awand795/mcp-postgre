import { useState } from "react";
import { AuthProvider, useAuth } from "./lib/auth";
import { ToastProvider } from "./components/ToastProvider";
import { Toaster, TopBar } from "./components/Chrome";
import { LoginPage } from "./pages/LoginPage";
import { ChatPage } from "./pages/ChatPage";
import { AdminPage } from "./pages/AdminPage";

type View = "chat" | "admin";

function Shell() {
  const { user, loading } = useAuth();
  const [view, setView] = useState<View>("chat");
  const [activeSession, setActiveSession] = useState<string | null>(() => {
    const params = new URLSearchParams(window.location.search);
    return params.get("chat");
  });

  if (loading) {
    return (
      <div className="flex min-h-full items-center justify-center bg-mist">
        <p className="font-mono text-[11px] tracking-[0.16em] text-neutral-500 uppercase">
          memuat sesi…
        </p>
      </div>
    );
  }

  if (!user) return <LoginPage />;

  function changeSession(id: string | null) {
    setActiveSession(id);
    const url = new URL(window.location.href);
    if (id) url.searchParams.set("chat", id);
    else url.searchParams.delete("chat");
    window.history.replaceState({}, "", url);
  }

  const isAdmin = user.is_admin || user.is_super_admin;

  return (
    <div className="flex h-full flex-col">
      <TopBar />

      {isAdmin && (
        <nav
          className="flex items-center gap-1 border-b border-mist-deep bg-white px-4 sm:px-6"
          aria-label="Navigasi utama"
        >
          {(
            [
              { id: "chat", label: "Analisis" },
              { id: "admin", label: "Kendali" },
            ] as const
          ).map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => setView(item.id)}
              aria-current={view === item.id ? "page" : undefined}
              className={`-mb-px border-b-2 px-3 py-2 font-mono text-[11px] tracking-wide uppercase transition-colors ${
                view === item.id
                  ? "border-brass text-ink"
                  : "border-transparent text-neutral-500 hover:text-ink"
              }`}
            >
              {item.label}
            </button>
          ))}
        </nav>
      )}

      {view === "admin" && isAdmin ? (
        <AdminPage />
      ) : (
        <ChatPage activeSession={activeSession} onSessionChange={changeSession} />
      )}

      <Toaster />
    </div>
  );
}

export default function App() {
  return (
    <AuthProvider>
      <ToastProvider>
        <Shell />
      </ToastProvider>
    </AuthProvider>
  );
}
