import { useState } from "react";
import { AuthProvider, useAuth } from "./lib/auth";
import { ToastProvider } from "./components/ToastProvider";
import { Toaster } from "./components/Chrome";
import { LoginPage } from "./pages/LoginPage";
import { ForgotPasswordPage } from "./pages/ForgotPasswordPage";
import { ChatPage } from "./pages/ChatPage";
import { AdminPage } from "./pages/AdminPage";

type View = "chat" | "admin";

function Loading() {
  return (
    <div className="flex min-h-full items-center justify-center bg-canvas">
      <span className="flex items-center gap-2 text-[0.875rem] text-faint">
        <span className="typing-dot" />
        <span className="typing-dot" />
        <span className="typing-dot" />
        Memuat
      </span>
    </div>
  );
}

function Shell() {
  const { user, loading } = useAuth();
  const [view, setView] = useState<View>("chat");
  const [activeSession, setActiveSession] = useState<string | null>(() => {
    const params = new URLSearchParams(window.location.search);
    return params.get("chat");
  });

  if (loading) return <Loading />;
  if (!user) {
    if (window.location.pathname.endsWith("/forgot-password")) return <ForgotPasswordPage />;
    return <LoginPage />;
  }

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
      {view === "admin" && isAdmin ? (
        <AdminPage onBack={() => setView("chat")} />
      ) : (
        <ChatPage
          activeSession={activeSession}
          onSessionChange={changeSession}
          canAdmin={isAdmin}
          onOpenAdmin={() => setView("admin")}
        />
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
