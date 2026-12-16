import { useToast } from "./ToastProvider";

export function Toaster() {
  const { toasts, dismiss } = useToast();

  if (toasts.length === 0) return null;

  return (
    <div
      className="fixed bottom-5 left-1/2 z-50 flex -translate-x-1/2 flex-col gap-2 px-4"
      role="status"
      aria-live="polite"
    >
      {toasts.map((toast) => (
        <button
          key={toast.id}
          type="button"
          onClick={() => dismiss(toast.id)}
          className="flex items-center gap-2.5 rounded-xl border border-line bg-surface px-4 py-2.5 text-left text-[0.875rem] shadow-[0_6px_24px_rgba(26,32,28,0.1)]"
        >
          <span
            className={`h-2 w-2 shrink-0 rounded-full ${
              toast.tone === "success"
                ? "bg-accent"
                : toast.tone === "error"
                  ? "bg-danger"
                  : "bg-muted"
            }`}
          />
          <span className="text-ink">{toast.message}</span>
        </button>
      ))}
    </div>
  );
}
