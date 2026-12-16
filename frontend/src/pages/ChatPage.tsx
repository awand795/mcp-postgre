import { useEffect, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useChat } from "../lib/useChat";
import type { ChatMessage, SessionDetail } from "../lib/types";
import { useAuth } from "../lib/auth";
import { Composer, STARTERS } from "../components/Composer";
import type { AvailableAiModel } from "../lib/types";
import { MessageBubble } from "../components/MessageBubble";
import { SessionList } from "../components/SessionList";
import { BrandMark } from "../components/BrandMark";
import { useToast } from "../components/ToastProvider";

interface Props {
  activeSession: string | null;
  onSessionChange: (id: string | null) => void;
  canAdmin: boolean;
  onOpenAdmin: () => void;
}

function historyToMessages(detail: SessionDetail): ChatMessage[] {
  return detail.history
    .filter((item) => item.role === "user" || item.role === "assistant")
    .map((item) => {
      let toolResults: ChatMessage["toolResults"] = [];
      if (item.tool_results) {
        try {
          const parsed = JSON.parse(item.tool_results);
          if (Array.isArray(parsed)) toolResults = parsed;
        } catch {
          // riwayat lama tanpa bukti data tetap ditampilkan apa adanya
        }
      }
      return {
        id: `h${item.id}`,
        role: item.role,
        content: item.content ?? "",
        toolCalls: [],
        toolResults,
        createdAt: item.created_at,
      } satisfies ChatMessage;
    });
}

const STARTER_TONES = [
  "bg-blue-100 text-blue-600",
  "bg-amber-100 text-amber-600",
  "bg-emerald-100 text-emerald-600",
  "bg-violet-100 text-violet-600",
];

function EmptyState({ onPick }: { onPick: (text: string) => void }) {
  const { user } = useAuth();
  const firstName = user?.name?.split(/\s+/)[0] ?? "Anda";

  return (
    <div className="mx-auto flex w-full max-w-3xl flex-1 flex-col justify-center px-4 pb-6 sm:px-6">
      <span className="logo-tile h-14 w-14 p-2.5">
        <BrandMark className="h-9 w-9" />
      </span>
      <h1 className="mt-5 text-[1.7rem] leading-tight font-semibold tracking-tight text-ink sm:text-[2rem]">
        Halo, {firstName}. Ada yang ingin Anda ketahui?
      </h1>
      <p className="mt-2 text-[0.9375rem] text-muted">
        Tanyakan dalam bahasa sehari-hari. Jawaban disertai rincian datanya.
      </p>

      <ul className="mt-7 grid gap-2.5 sm:grid-cols-2">
        {STARTERS.map((text, index) => (
          <li key={text}>
            <button
              type="button"
              onClick={() => onPick(text)}
              className="flex h-full w-full items-start gap-3 rounded-xl border border-line bg-surface px-3.5 py-3 text-left text-[0.875rem] leading-snug text-ink-soft shadow-[0_1px_2px_rgba(20,32,51,0.04)] transition-[transform,border-color,box-shadow] duration-150 hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-[0_6px_16px_rgba(37,99,235,0.12)]"
            >
              <span
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg ${
                  STARTER_TONES[index % STARTER_TONES.length]
                }`}
                aria-hidden="true"
              >
                <svg viewBox="0 0 16 16" fill="none" className="h-3.5 w-3.5">
                  <path
                    d="M3 8h10M9 4l4 4-4 4"
                    stroke="currentColor"
                    strokeWidth="1.8"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
              </span>
              <span className="pt-1">{text}</span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function ChatPage({ activeSession, onSessionChange, canAdmin, onOpenAdmin }: Props) {
  const { user, signOut } = useAuth();
  const chat = useChat();
  const queryClient = useQueryClient();
  const { push } = useToast();

  const clearChat = useMutation({
    mutationFn: (id: string) => api(`/sessions/${id}`, { method: "DELETE" }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["sessions"] });
      onSessionChange(null);
      chat.reset();
      push("Riwayat obrolan dihapus.", "success");
    },
    onError: (err: Error) => push(err.message, "error"),
  });

  function handleClear() {
    if (chat.streaming) return;
    if (activeSession) clearChat.mutate(activeSession);
    else chat.reset();
  }
  const [modelId, setModelId] = useState<number | null>(() => {
    const stored = window.localStorage.getItem("darkoai:model");
    return stored ? Number(stored) : null;
  });
  const [sidebarOpen, setSidebarOpen] = useState(() => window.innerWidth >= 1024);

  const models = useQuery({
    queryKey: ["models"],
    queryFn: () => api<AvailableAiModel[]>("/models"),
  });

  useEffect(() => {
    const list = models.data ?? [];
    if (list.length === 0) return;
    if (!modelId || !list.some((item) => item.id === modelId)) {
      setModelId(list[0].id);
      window.localStorage.setItem("darkoai:model", String(list[0].id));
    }
  }, [models.data, modelId]);
  const bottomRef = useRef<HTMLDivElement>(null);
  const wasStreaming = useRef(false);

  const detail = useQuery({
    queryKey: ["session", activeSession],
    queryFn: () => api<SessionDetail>(`/sessions/${activeSession}`),
    enabled: Boolean(activeSession),
  });

  useEffect(() => {
    if (!activeSession) return;
    if (detail.data) chat.hydrate(activeSession, historyToMessages(detail.data));
  }, [activeSession, detail.data, chat.hydrate]);

  useEffect(() => {
    if (!activeSession) chat.reset();
  }, [activeSession, chat.reset]);

  useEffect(() => {
    if (wasStreaming.current && !chat.streaming && chat.sessionId) {
      onSessionChange(chat.sessionId);
    }
    wasStreaming.current = chat.streaming;
  }, [chat.streaming, chat.sessionId, onSessionChange]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ block: "end" });
  }, [chat.messages]);

  function pick(text: string) {
    void chat.send(text, modelId);
  }

  const isEmpty = chat.messages.length === 0;

  return (
    <div className="flex h-full min-h-0">
      {/* Sidebar riwayat */}
      <div
        className={`shrink-0 overflow-hidden transition-[width] duration-200 ${
          sidebarOpen ? "w-[16.5rem]" : "w-0"
        }`}
      >
        <div className="flex h-full w-[16.5rem] flex-col border-r border-line">
          <div className="flex items-center justify-between px-3 py-3">
            <span className="flex items-center gap-1.5 text-accent">
              <BrandMark className="h-5 w-5" />
              <span className="text-[0.9375rem] font-bold tracking-tight text-ink">darkotech AI</span>
            </span>
            <button
              type="button"
              onClick={() => setSidebarOpen(false)}
              className="btn-quiet px-1.5"
              aria-label="Tutup riwayat"
              title="Tutup riwayat"
            >
              <svg viewBox="0 0 16 16" fill="none" className="h-4 w-4">
                <rect x="2.5" y="3" width="11" height="10" rx="2" stroke="currentColor" strokeWidth="1.4" />
                <path d="M6.5 3v10" stroke="currentColor" strokeWidth="1.4" />
              </svg>
            </button>
          </div>

          <SessionList
            activeId={activeSession}
            onSelect={onSessionChange}
            onNew={() => onSessionChange(null)}
          />

          <div className="border-t border-line px-2 py-2">
            {canAdmin && (
              <button
                type="button"
                onClick={onOpenAdmin}
                className="btn-quiet w-full justify-start"
              >
                <svg viewBox="0 0 16 16" fill="none" className="h-4 w-4" aria-hidden="true">
                  <path
                    d="M8 1.8 13 3.6v4.03c0 3.13-2.1 5.47-5 6.57-2.9-1.1-5-3.44-5-6.57V3.6L8 1.8Z"
                    stroke="currentColor"
                    strokeWidth="1.4"
                    strokeLinejoin="round"
                  />
                </svg>
                Pengaturan
              </button>
            )}

            <div className="mt-1 flex items-center gap-2 rounded-lg px-2 py-1.5">
              <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-accent text-[0.6875rem] font-bold text-white">
                {(user?.name ?? "A").slice(0, 1).toUpperCase()}
              </span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-[0.8125rem] font-medium text-ink">
                  {user?.name}
                </span>
                <span className="block truncate text-[0.6875rem] text-faint">{user?.role ?? "Pengguna"}</span>
              </span>
              <button
                type="button"
                onClick={signOut}
                className="btn-quiet px-1.5 text-[0.75rem]"
                aria-label="Keluar"
                title="Keluar"
              >
                Keluar
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Percakapan */}
      <section className="flex min-w-0 flex-1 flex-col bg-canvas">
        <header className="flex items-center gap-2 border-b border-line bg-surface/70 px-4 py-2.5 backdrop-blur-sm sm:px-6">
          <button
            type="button"
            onClick={() => setSidebarOpen((open) => !open)}
            className="btn-quiet px-1.5"
            aria-label={sidebarOpen ? "Tutup riwayat" : "Buka riwayat"}
            title={sidebarOpen ? "Tutup riwayat" : "Buka riwayat"}
          >
            <svg viewBox="0 0 16 16" fill="none" className="h-4 w-4">
              <path d="M2.5 4h11M2.5 8h11M2.5 12h11" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
            </svg>
          </button>
          <span className="flex min-w-0 items-center gap-2">
            <span className="logo-tile h-8 w-8 p-1">
              <BrandMark className="h-6 w-6" />
            </span>
            <span className="min-w-0">
              <span className="block truncate text-[0.9375rem] leading-tight font-bold tracking-tight text-ink">
                darkotech AI
              </span>
              <span className="flex items-center gap-1 text-[0.6875rem] leading-tight text-muted">
                <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                Online
              </span>
            </span>
          </span>

          <div className="ml-auto flex min-w-0 items-center gap-1.5 sm:gap-2">
            {(models.data?.length ?? 0) > 1 && (
              <label className="hidden shrink-0 items-center gap-1.5 text-[0.75rem] text-faint sm:flex">
                <span className="hidden md:inline">Asisten</span>
                <select
                  aria-label="Pilih asisten AI"
                  value={modelId ?? ""}
                  onChange={(event) => {
                    const next = Number(event.target.value);
                    setModelId(next);
                    window.localStorage.setItem("darkoai:model", String(next));
                  }}
                  className="rounded-lg border border-line bg-surface px-2 py-1 text-[0.8125rem] text-ink-soft outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                >
                  {(models.data ?? []).map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.display_name}
                    </option>
                  ))}
                </select>
              </label>
            )}

            {canAdmin && (
              <button
                type="button"
                onClick={onOpenAdmin}
                title="Admin Dashboard"
                className="header-btn header-btn-admin"
              >
                <svg viewBox="0 0 16 16" fill="none" aria-hidden="true" className="h-3.5 w-3.5">
                  <path
                    d="M8 1.8 13 3.6v4.03c0 3.13-2.1 5.47-5 6.57-2.9-1.1-5-3.44-5-6.57V3.6L8 1.8Z"
                    stroke="currentColor"
                    strokeWidth="1.5"
                    strokeLinejoin="round"
                  />
                </svg>
                <span className="hidden sm:inline">Admin Dashboard</span>
              </button>
            )}

            <button
              type="button"
              onClick={handleClear}
              disabled={clearChat.isPending}
              title="Hapus riwayat obrolan ini"
              className="header-btn header-btn-danger"
            >
              <svg viewBox="0 0 16 16" fill="none" aria-hidden="true" className="h-3.5 w-3.5">
                <path
                  d="M2.8 4.5h10.4M6.2 4.5V3.2c0-.5.4-.9.9-.9h1.8c.5 0 .9.4.9.9v1.3m-6 0 .6 8.1c0 .5.4.9.9.9h3.4c.5 0 .9-.4.9-.9l.6-8.1"
                  stroke="currentColor"
                  strokeWidth="1.4"
                  strokeLinecap="round"
                />
              </svg>
              <span className="hidden md:inline">Hapus Riwayat</span>
            </button>

            <button
              type="button"
              onClick={signOut}
              title="Keluar"
              className="header-btn"
            >
              <svg viewBox="0 0 16 16" fill="none" aria-hidden="true" className="h-3.5 w-3.5">
                <path
                  d="M6 2.5H4a1.5 1.5 0 0 0-1.5 1.5v8A1.5 1.5 0 0 0 4 13.5h2M10.5 5 13.5 8l-3 3M13.5 8h-8"
                  stroke="currentColor"
                  strokeWidth="1.5"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
              <span className="hidden sm:inline">Logout</span>
            </button>
          </div>
        </header>

        <div className="scroll-thin flex min-h-0 flex-1 flex-col overflow-y-auto">
          {isEmpty ? (
            <EmptyState onPick={pick} />
          ) : (
            <div className="mx-auto w-full max-w-3xl px-4 pb-4 sm:px-6">
              <div className="space-y-6 pt-4">
                {chat.messages.map((message, index) => (
                  <MessageBubble
                    key={message.id}
                    message={message}
                    streaming={chat.streaming && index === chat.messages.length - 1}
                  />
                ))}
              </div>

              {chat.error && (
                <p
                  role="alert"
                  className="mt-4 rounded-xl bg-danger-soft px-3.5 py-2.5 text-[0.875rem] text-danger"
                >
                  {chat.error}
                </p>
              )}

              <div ref={bottomRef} />
            </div>
          )}
        </div>

        <Composer
          onSend={(text) => void chat.send(text, modelId)}
          onStop={chat.stop}
          streaming={chat.streaming}
          stage={chat.stage}
        />
      </section>
    </div>
  );
}
