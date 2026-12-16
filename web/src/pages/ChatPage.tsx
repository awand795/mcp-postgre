import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useChat } from "../lib/useChat";
import type { ChatMessage, SessionDetail } from "../lib/types";
import { useAuth } from "../lib/auth";
import { Composer, STARTERS } from "../components/Composer";
import { MessageBubble } from "../components/MessageBubble";
import { SessionList } from "../components/SessionList";
import { BrandMark } from "../components/BrandMark";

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

function EmptyState({ onPick }: { onPick: (text: string) => void }) {
  const { user } = useAuth();
  const firstName = user?.name?.split(/\s+/)[0] ?? "Anda";

  return (
    <div className="mx-auto flex w-full max-w-3xl flex-1 flex-col justify-center px-4 pb-6 sm:px-6">
      <h1 className="text-[1.7rem] leading-tight font-semibold tracking-tight text-ink sm:text-[2rem]">
        <span className="text-accent">Halo, {firstName}.</span> Ada yang ingin Anda ketahui?
      </h1>
      <p className="mt-2 text-[0.9375rem] text-muted">
        Tanyakan dalam bahasa sehari-hari. Jawaban disertai rincian datanya.
      </p>

      <ul className="mt-7 grid gap-2 sm:grid-cols-2">
        {STARTERS.map((text) => (
          <li key={text}>
            <button
              type="button"
              onClick={() => onPick(text)}
              className="flex h-full w-full items-start gap-2.5 rounded-xl border border-line bg-surface px-3.5 py-3 text-left text-[0.875rem] leading-snug text-ink-soft transition-colors hover:border-accent/40 hover:bg-accent-soft/30"
            >
              <span className="mt-0.5 text-accent" aria-hidden="true">
                <svg viewBox="0 0 16 16" fill="none" className="h-3.5 w-3.5">
                  <path
                    d="M3 8h10M9 4l4 4-4 4"
                    stroke="currentColor"
                    strokeWidth="1.7"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
              </span>
              {text}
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
  const [sidebarOpen, setSidebarOpen] = useState(() => window.innerWidth >= 1024);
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
    void chat.send(text);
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
        <header className="flex items-center gap-2 px-4 py-2.5 sm:px-6">
          {!sidebarOpen && (
            <>
              <button
                type="button"
                onClick={() => setSidebarOpen(true)}
                className="btn-quiet px-1.5"
                aria-label="Buka riwayat"
                title="Buka riwayat"
              >
                <svg viewBox="0 0 16 16" fill="none" className="h-4 w-4">
                  <path d="M2.5 4h11M2.5 8h11M2.5 12h11" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
                </svg>
              </button>
              <span className="flex items-center gap-1.5 text-accent">
                <BrandMark className="h-4 w-4" />
                <span className="text-[0.875rem] font-bold tracking-tight text-ink">darkotech AI</span>
              </span>
            </>
          )}

          <span className="ml-auto truncate text-[0.8125rem] text-faint">
            {detail.data?.session.title ?? ""}
          </span>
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
          onSend={(text) => void chat.send(text)}
          onStop={chat.stop}
          streaming={chat.streaming}
          stage={chat.stage}
        />
      </section>
    </div>
  );
}
