import { useAuth } from "../lib/auth";
import { useToast } from "./ToastProvider";

export function Toaster() {
  const { toasts, dismiss } = useToast();

  if (toasts.length === 0) return null;

  return (
    <div
      className="fixed bottom-5 left-1/2 z-50 flex -translate-x-1/2 flex-col gap-2"
      role="status"
      aria-live="polite"
    >
      {toasts.map((toast) => (
        <button
          key={toast.id}
          type="button"
          onClick={() => dismiss(toast.id)}
          className="sheet flex items-center gap-3 px-4 py-2.5 text-left text-sm shadow-lg"
        >
          <span
            className="h-1.5 w-1.5 shrink-0 rounded-full"
            style={{
              backgroundColor:
                toast.tone === "success"
                  ? "#4a6b52"
                  : toast.tone === "error"
                    ? "#b4453a"
                    : "#5b7c8d",
            }}
          />
          <span className="text-ink">{toast.message}</span>
        </button>
      ))}
    </div>
  );
}

export function TopBar() {
  const { user, signOut } = useAuth();

  return (
    <header className="flex items-center justify-between border-b border-mist-deep bg-white px-4 py-2 sm:px-6">
      <div className="flex items-baseline gap-3">
        <span className="font-display text-[15px] font-700 tracking-tight text-ink">
          DarkoAI
        </span>
        <span className="hidden font-mono text-[11px] tracking-[0.14em] text-neutral-500 uppercase sm:inline">
          ruang analis
        </span>
      </div>

      {user && (
        <div className="flex items-center gap-3">
          <span className="hidden font-mono text-[11px] text-neutral-600 sm:inline">
            {user.email}
          </span>
          <button
            type="button"
            onClick={signOut}
            className="border border-mist-deep px-2.5 py-1 font-mono text-[11px] tracking-wide text-neutral-700 uppercase transition-colors hover:border-ink hover:text-ink"
          >
            Keluar
          </button>
        </div>
      )}
    </header>
  );
}
